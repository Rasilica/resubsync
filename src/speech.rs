//! Decodes a video's audio on every core and scores each moment for speech.
use crate::{
    align::{self, STEP},
    container::{self, Container},
};
use oxideav_dts::{AudioCodingHeader, CoreStreamDecoder};
use std::{
    fs::File,
    io, mem,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};
use symphonia::core::{
    codecs::audio::{
        AudioCodecParameters, AudioDecoder,
        well_known::{
            CODEC_ID_AAC, CODEC_ID_AC3, CODEC_ID_DCA, CODEC_ID_EAC3, CODEC_ID_OPUS, CODEC_ID_TRUEHD,
        },
    },
    io::MediaSource,
    packet::Packet,
};
use symphonia_opus::OpusDecoder;
use truehd::process::stream::StreamDecoder;

/// Input rate and samples per score of the voice detector. Their quotient is [`STEP`].
const RATE: u32 = 16_000;
const FRAME: usize = 256;
/// Seconds of audio each unit of work covers.
const WINDOW: f64 = 20.;
/// Windows are visited in passes of every sixth one, starting at these.
const PASSES: [usize; 6] = [0, 3, 1, 4, 2, 5];
/// Seconds to seek ahead of a window, as containers store audio early and decoders need to settle.
const WARM_UP: f64 = 2.;
/// Longest supported file, so that a broken header cannot exhaust memory.
const MAX_SECONDS: f64 = 24. * 3600.;

/// Speech likelihood of a video, read a sixth at a time.
pub struct Speech {
    /// One value per [`STEP`], or NaN where it is not known yet.
    pub scores: Vec<f32>,
    /// What a subtitle inside the video says about it.
    pub inside: Option<Box<Speech>>,
    path: PathBuf,
    passes: &'static [usize],
    backend: Backend,
}

#[derive(Clone, Copy)]
enum Backend {
    Native,
    Ffmpeg,
}

impl Speech {
    pub fn open(path: &Path) -> Result<Self, String> {
        let (backend, seconds, subtitle) = match Source::open(path) {
            Ok(source) => (Backend::Native, source.seconds, source.subtitle()),
            // Formats without a decoder here, such as WMA, still work when FFmpeg is installed.
            Err(reason) => {
                let seconds = ffmpeg_duration(path).map_err(|e| format!("{reason}, {e}"))?;
                (Backend::Ffmpeg, seconds, Vec::new())
            }
        };
        Ok(Self { path: path.into(), backend, ..Self::unread(seconds, &subtitle)? })
    }

    /// Speech of a file that is read elsewhere, one pass of [`Speech::next_pass`] at a time.
    /// `subtitle` holds the cues of one inside the file.
    pub fn unread(seconds: f64, subtitle: &[(f64, f64)]) -> Result<Self, String> {
        if !(STEP..=MAX_SECONDS).contains(&seconds) {
            return Err("unsupported duration".into());
        }
        let scores = vec![f32::NAN; (seconds / STEP) as usize + 1];
        let inside = (!subtitle.is_empty()).then(|| Box::new(Self::shown(subtitle)));
        Ok(Self { inside, passes: &PASSES, ..Self::known(scores) })
    }

    /// Speech that is known in full.
    pub fn known(scores: Vec<f32>) -> Self {
        Self { scores, inside: None, path: PathBuf::new(), passes: &[], backend: Backend::Native }
    }

    /// Speech as the cues of a subtitle have it.
    pub fn shown(cues: &[(f64, f64)]) -> Self {
        let last = cues.iter().map(|c| c.1).fold(0., f64::max).min(MAX_SECONDS);
        Self::known(align::signal(cues, 1., (last / STEP) as usize + 1))
    }

    /// Whether any part has been read.
    pub fn has_begun(&self) -> bool {
        self.passes.len() < PASSES.len()
    }

    /// Whether any part has not been read yet.
    pub fn has_more(&self) -> bool {
        !self.passes.is_empty()
    }

    /// The windows that make up the next sixth.
    pub fn next_pass(&mut self) -> Vec<usize> {
        let Some((&pass, rest)) = self.passes.split_first() else { return Vec::new() };
        self.passes = rest;
        let count = (self.scores.len() as f64 * STEP / WINDOW).ceil() as usize;
        (pass..count).step_by(PASSES.len()).collect()
    }

    /// Takes in the scores of a whole pass.
    pub fn learn(&mut self, runs: impl IntoIterator<Item = Run>) -> Result<(), String> {
        for run in runs {
            let known = self.scores.iter_mut().skip(run.first).zip(run.scores);
            known.for_each(|(score, new)| *score = new);
        }
        if self.passes.is_empty() && self.scores.iter().all(|s| s.is_nan()) {
            return Err("no audio could be decoded".into());
        }
        Ok(())
    }

    /// Reads the next sixth on every core.
    pub fn read_more(&mut self) -> Result<(), String> {
        let windows = self.next_pass();
        let next = AtomicUsize::new(0);
        let work = || {
            let mut source = match self.backend {
                Backend::Native => Some(Source::open(&self.path)?),
                Backend::Ffmpeg => None,
            };
            let mut runs = Vec::new();
            while let Some(&window) = windows.get(next.fetch_add(1, Ordering::Relaxed)) {
                runs.extend(match &mut source {
                    Some(source) => source.window(window),
                    None => ffmpeg_window(&self.path, window as f64 * WINDOW),
                });
            }
            Ok(runs)
        };
        let workers = thread::available_parallelism().map_or(1, usize::from).min(windows.len());
        let runs = thread::scope(|scope| {
            let workers: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
            let join = |w: thread::ScopedJoinHandle<'_, Result<Vec<Run>, String>>| {
                w.join().map_err(|_| "audio decoder crashed".to_string())?
            };
            workers.into_iter().map(join).collect::<Result<Vec<_>, _>>()
        })?;
        self.learn(runs.into_iter().flatten())
    }
}

/// Consecutive scores starting at step `first`.
pub struct Run {
    pub first: usize,
    pub scores: Vec<f32>,
}

/// The audio of an open file.
pub struct Source {
    container: Box<dyn Container>,
    track: usize,
    decoder: Decoder,
    pub seconds: f64,
}

impl Source {
    fn open(path: &Path) -> Result<Self, String> {
        let file = || Ok(Box::new(File::open(path)?) as Box<dyn MediaSource>);
        Self::new(&file, path.extension().and_then(|e| e.to_str()).unwrap_or_default())
    }

    /// Takes the first audio track that can be decoded from a file that `open` opens.
    pub fn new(
        open: &dyn Fn() -> io::Result<Box<dyn MediaSource>>,
        extension: &str,
    ) -> Result<Self, String> {
        let container = container::open(open, extension)?;
        let mut reason = "no audio track".to_string();
        for (track, params) in container.tracks().iter().enumerate() {
            match Decoder::new(params) {
                Ok(decoder) => {
                    let seconds = container.seconds().ok_or("unknown duration")?;
                    return Ok(Self { container, track, decoder, seconds });
                }
                Err(e) => reason = e,
            }
        }
        Err(reason)
    }

    /// The cues of a subtitle inside the file.
    pub fn subtitle(&self) -> Vec<(f64, f64)> {
        self.container.subtitle()
    }

    /// Scores one window. They have to come in order, as readers do not return from the end of a
    /// file. Damaged parts are left out.
    pub fn window(&mut self, index: usize) -> Vec<Run> {
        let start = index as f64 * WINDOW;
        let mut detector = Detector::new(start);
        self.decoder.reset();
        for (time, packet) in
            self.container.read(self.track, (start - WARM_UP).max(0.), start + WINDOW)
        {
            self.decoder.decode(&packet, |rate, mono| detector.push(time, rate, mono));
        }
        detector.runs
    }
}

enum Decoder {
    Symphonia(Box<dyn AudioDecoder>),
    Dolby(Box<filmcraft_ac3::Decoder>),
    /// More than two channels of AAC.
    Surround(Box<filmcraft_aac::Decoder>),
    Dts(Dts),
    TrueHd(Box<StreamDecoder>),
}

impl Decoder {
    fn new(params: &AudioCodecParameters) -> Result<Self, String> {
        if [CODEC_ID_AC3, CODEC_ID_EAC3].contains(&params.codec) {
            return Ok(Self::Dolby(Box::new(filmcraft_ac3::Decoder::new())));
        }
        if params.codec == CODEC_ID_DCA {
            return Ok(Self::Dts(Dts::default()));
        }
        if params.codec == CODEC_ID_TRUEHD {
            // The mix for up to six channels.
            let decoder = StreamDecoder::for_presentation(1).map_err(|e| e.to_string())?;
            return Ok(Self::TrueHd(Box::new(decoder)));
        }
        if params.codec == CODEC_ID_OPUS {
            let decoder = OpusDecoder::try_new(params, &Default::default());
            return Ok(Self::Symphonia(Box::new(decoder.map_err(|e| e.to_string())?)));
        }
        let params = without_sbr(params);
        if let Ok(decoder) =
            symphonia::default::get_codecs().make_audio_decoder(&params, &Default::default())
        {
            return Ok(Self::Symphonia(decoder));
        }
        let config = params.extra_data.filter(|_| params.codec == CODEC_ID_AAC);
        let decoder = config.and_then(|c| filmcraft_aac::Decoder::new(&c).ok());
        Ok(Self::Surround(Box::new(decoder.ok_or("unsupported audio codec")?)))
    }

    fn reset(&mut self) {
        match self {
            Self::Symphonia(decoder) => decoder.reset(),
            Self::Dolby(decoder) => decoder.reset(),
            Self::Surround(decoder) => decoder.reset(),
            Self::Dts(decoder) => *decoder = Dts::default(),
            Self::TrueHd(decoder) => decoder.reset(),
        }
    }

    /// Passes the rate and mono samples to `emit`. Damaged packets are skipped.
    fn decode(&mut self, packet: &Packet, mut emit: impl FnMut(u32, &[f32])) {
        match self {
            Self::Symphonia(decoder) => {
                let is_opus = decoder.codec_params().codec == CODEC_ID_OPUS;
                let Ok(buffer) = decoder.decode(packet) else { return };
                let mut planes: Vec<Vec<f32>> = Vec::new();
                buffer.copy_to_vecs_planar(&mut planes);
                let count = planes.len();
                // Opus stores the centre second and the bass last.
                if is_opus && count > 2 {
                    planes.swap(1, 2);
                }
                if is_opus && count > 5 {
                    planes.swap(3, count - 1);
                }
                emit(buffer.spec().rate(), &mono(&planes));
            }
            Self::Dolby(decoder) => {
                let mut data = &packet.data[..];
                let (mut rate, mut samples) = (0, Vec::new());
                while let Ok(header) = filmcraft_ac3::parse_header(data) {
                    if let Ok(frame) = decoder.decode(data)
                        && header.is_primary()
                    {
                        rate = header.sample_rate;
                        samples.extend(mono(&frame.channels));
                    }
                    data = data.get(header.frame_bytes.max(1)..).unwrap_or_default();
                }
                emit(rate, &samples);
            }
            Self::Surround(decoder) => {
                let Ok(mut planes) = decoder.decode(&packet.data) else { return };
                let count = planes.len();
                // AAC stores the centre first and the bass last.
                if count > 2 {
                    planes.swap(0, 2);
                }
                if count > 5 {
                    planes.swap(3, count - 1);
                }
                emit(decoder.sample_rate(), &mono(&planes));
            }
            Self::Dts(decoder) => {
                let (rate, samples) = decoder.decode(&packet.data);
                emit(rate, &samples);
            }
            Self::TrueHd(decoder) => {
                let Ok(frames) = decoder.push_bytes(&packet.data) else { return decoder.reset() };
                for unit in frames.iter().flat_map(|f| f.presentations.iter()) {
                    let unit = unit.decoded;
                    let samples = &unit.pcm_data[..unit.sample_length];
                    let plane =
                        |c: usize| samples.iter().map(|s| s[c] as f32 / 8_388_608.).collect();
                    let planes: Vec<Vec<f32>> = (0..unit.channel_count).map(plane).collect();
                    emit(unit.sampling_frequency, &mono(&planes));
                }
            }
        }
    }
}

/// Decodes the core that every kind of DTS but the rare bare Express contains.
#[derive(Default)]
struct Dts {
    decoder: Option<CoreStreamDecoder>,
    /// The start of a frame that goes on in the next packet, as on DVDs.
    rest: Vec<u8>,
}

impl Dts {
    fn decode(&mut self, data: &[u8]) -> (u32, Vec<f32>) {
        let (mut rate, mut samples) = (0, Vec::new());
        self.rest.extend_from_slice(data);
        let data = mem::take(&mut self.rest);
        let mut at = 0;
        while let Some(sync) = oxideav_dts::find_next_sync(&data, at) {
            let frame = &data[sync.offset..];
            at = sync.offset + 1;
            let Ok(header) = oxideav_dts::parse_frame_header(frame) else { continue };
            let size = usize::from(header.frame_size_bytes);
            let Some(frame) = frame.get(..size) else {
                self.rest = frame.to_vec();
                break;
            };
            let start = header.header_bit_length() as usize;
            let audio =
                oxideav_dts::decode_audio_coding_header_at(frame, start, header.crc_present);
            let Ok((AudioCodingHeader { n_pchs: count, .. }, _)) = audio else { continue };
            at = sync.offset + size;
            let decoder = match &mut self.decoder {
                Some(decoder) if decoder.channel_count() == count => decoder,
                other => other.insert(CoreStreamDecoder::new(count)),
            };
            let Ok(planes) = decoder.decode_frame(frame, &header) else { continue };
            let scale = |&s: &i32| s as f32 / 2_147_483_648.;
            let mut planes: Vec<Vec<f32>> =
                planes.iter().map(|p| p.iter().map(scale).collect()).collect();
            // Layouts with a centre have it first.
            if matches!(header.amode, 5 | 7 | 9) {
                planes.swap(0, 2);
            }
            rate = header.sample_rate_hz().unwrap_or(0);
            samples.extend(mono(&planes));
        }
        (rate, samples)
    }
}

/// Speech lives below the band that HE-AAC reconstructs, so its plain AAC-LC core is enough.
fn without_sbr(params: &AudioCodecParameters) -> AudioCodecParameters {
    let mut params = params.clone();
    if params.codec == CODEC_ID_AAC
        && let Some(&[a, b, ..]) = params.extra_data.as_deref()
        && matches!(a >> 3, 2 | 5 | 29)
    {
        // Object type 2, then the core's own rate index and channel layout.
        params.extra_data = Some(Box::new([2 << 3 | a & 7, b & 0xf8]));
    }
    params
}

/// Favours the centre channel, which carries film dialogue.
fn mono(planes: &[Vec<f32>]) -> Vec<f32> {
    let Some(first) = planes.first() else { return Vec::new() };
    let weight = |channel: usize| if planes.len() > 2 && channel == 2 { 1. } else { 0.25 };
    let mut out = vec![0.; first.len()];
    for (channel, plane) in planes.iter().enumerate() {
        // The fourth of six or more channels only carries bass.
        if planes.len() >= 6 && channel == 3 {
            continue;
        }
        let gain = if planes.len() <= 2 { 1. / planes.len() as f32 } else { weight(channel) };
        for (sum, sample) in out.iter_mut().zip(plane) {
            *sum += sample * gain;
        }
    }
    out
}

/// Resamples to [`RATE`] and scores whole frames.
struct Detector {
    vad: earshot::Detector,
    runs: Vec<Run>,
    from: usize,
    frame: Vec<f32>,
    /// Time after the last sample, to notice gaps.
    clock: f64,
    sum: f32,
    count: u32,
    phase: u32,
}

impl Detector {
    /// Drops scores before `start` seconds.
    fn new(start: f64) -> Self {
        Self {
            vad: earshot::Detector::default(),
            runs: Vec::new(),
            from: (start / STEP).round() as usize,
            frame: Vec::with_capacity(FRAME),
            clock: f64::NEG_INFINITY,
            sum: 0.,
            count: 0,
            phase: 0,
        }
    }

    fn push(&mut self, time: f64, rate: u32, samples: &[f32]) {
        const GAP: f64 = 0.05;
        if rate == 0 || samples.is_empty() {
            return;
        }
        if (time - self.clock).abs() > GAP {
            self.vad.reset();
            self.frame.clear();
            let first = (time.max(0.) / STEP).round() as usize;
            self.runs.push(Run { first, scores: Vec::new() });
            self.clock = time;
        }
        self.clock += samples.len() as f64 / f64::from(rate);
        for sample in samples {
            // Averages the input samples that fall into each output sample.
            self.sum += sample;
            self.count += 1;
            self.phase += RATE;
            while self.phase >= rate {
                self.phase -= rate;
                self.frame.push(self.sum / self.count.max(1) as f32);
                if self.phase < rate {
                    (self.sum, self.count) = (0., 0);
                }
                if self.frame.len() == FRAME {
                    self.score();
                }
            }
        }
    }

    fn score(&mut self) {
        for sample in &mut self.frame {
            *sample = sample.clamp(-1., 1.);
        }
        // Music and effects often score halfway. The power leaves only clear speech.
        let score = self.vad.predict(&self.frame[..]).as_f32().powi(8);
        self.frame.clear();
        if let Some(run) = self.runs.last_mut() {
            if run.scores.is_empty() && run.first < self.from {
                run.first += 1;
            } else {
                run.scores.push(score);
            }
        }
    }
}

fn ffmpeg_duration(path: &Path) -> Result<f64, String> {
    let output = Command::new("ffmpeg").args(["-nostdin", "-hide_banner", "-i"]).arg(path).output();
    let output = output.map_err(|_| "installing ffmpeg may help")?;
    let text = String::from_utf8_lossy(&output.stderr);
    let clock = text.split("Duration: ").nth(1).and_then(|t| t.split(',').next());
    let seconds = clock.and_then(|clock| {
        clock.split(':').try_fold(0., |sum, part| Some(sum * 60. + part.parse::<f64>().ok()?))
    });
    seconds.ok_or_else(|| "and ffmpeg cannot read it".into())
}

fn ffmpeg_window(path: &Path, start: f64) -> Vec<Run> {
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-ss", &start.to_string(), "-i"])
        .arg(path)
        .args(["-t", &WINDOW.to_string(), "-map", "0:a:0", "-ac", "1"])
        .args(["-ar", &RATE.to_string(), "-f", "s16le", "-"])
        .output();
    let Ok(output) = output else { return Vec::new() };
    let samples = output.stdout.as_chunks::<2>().0.iter();
    let samples: Vec<_> = samples.map(|&s| f32::from(i16::from_le_bytes(s)) / 32768.).collect();
    let mut detector = Detector::new(start);
    detector.push(start, RATE, &samples);
    detector.runs
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same eight seconds of speech in every container.
    #[test]
    fn hears_the_same_in_every_container() {
        let listen = |name: &str| {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/clips").join(name);
            let mut source = Source::open(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!((5.9..8.3).contains(&source.seconds), "{name}: {} s", source.seconds);
            let runs = source.window(0);
            assert_eq!(runs.len(), 1, "{name} has gaps");
            let mut scores = vec![0.; runs[0].first];
            scores.extend(&runs[0].scores);
            scores
        };
        let truth = listen("plain.m4a");
        let dts = ["dts.mkv", "dts.vob"];
        let names = ["mp3.avi", "aac.ts", "mp2.mpg", "surround.mp4", "extras.mkv", "truehd.mkv"];
        for name in names.into_iter().chain(dts) {
            let scores = listen(name);
            assert!(scores.len().abs_diff(truth.len()) < 12, "{name}: {}", scores.len());
            let apart: f32 = truth.iter().zip(&scores).map(|(a, b)| (a - b).abs()).sum();
            let apart = apart / truth.len() as f32;
            println!("{name} {apart}");
            assert!(apart < 0.1, "{name} differs by {apart}");
        }
    }
    #[test]
    fn finds_the_subtitle_inside() {
        let clips = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/clips");
        let cues = Source::open(&clips.join("extras.mkv")).unwrap().subtitle();
        assert_eq!(cues, [(0.5, 1.75), (2., 5.25), (5.8, 7.)]);
        assert!(Source::open(&clips.join("plain.m4a")).unwrap().subtitle().is_empty());
    }
}
