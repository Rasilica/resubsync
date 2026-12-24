//! Decodes a video's audio on every core and scores each moment for speech.
use crate::align::STEP;
use std::{
    fs::File,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};
use symphonia::core::{
    codecs::audio::{
        AudioCodecParameters, AudioDecoder,
        well_known::{CODEC_ID_AAC, CODEC_ID_AC3, CODEC_ID_EAC3, CODEC_ID_OPUS},
    },
    formats::{FormatReader, SeekMode, SeekTo, Track, TrackType, probe::Hint},
    io::{MediaSource, MediaSourceStream},
    packet::Packet,
    units::{Time, TimeBase},
};
use symphonia_opus::OpusDecoder;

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
        let (backend, seconds) = match Source::open(path) {
            Ok(source) => (Backend::Native, source.seconds),
            // Formats without a decoder here, such as DTS, still work when FFmpeg is installed.
            Err(reason) => {
                (Backend::Ffmpeg, ffmpeg_duration(path).map_err(|e| format!("{reason}, {e}"))?)
            }
        };
        Ok(Self { path: path.into(), backend, ..Self::unread(seconds)? })
    }

    /// Speech of a file that is read elsewhere, one pass of [`Speech::next_pass`] at a time.
    pub fn unread(seconds: f64) -> Result<Self, String> {
        if !(STEP..=MAX_SECONDS).contains(&seconds) {
            return Err("unsupported duration".into());
        }
        let scores = vec![f32::NAN; (seconds / STEP) as usize + 1];
        Ok(Self { scores, path: PathBuf::new(), passes: &PASSES, backend: Backend::Native })
    }

    /// Speech that is known in full.
    pub fn known(scores: Vec<f32>) -> Self {
        Self { scores, path: PathBuf::new(), passes: &[], backend: Backend::Native }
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
    format: Box<dyn FormatReader>,
    track: u32,
    clock: TimeBase,
    decoder: Decoder,
    pub seconds: f64,
}

impl Source {
    fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        Self::new(Box::new(file), path.extension().and_then(|e| e.to_str()).unwrap_or_default())
    }

    pub fn new(file: Box<dyn MediaSource>, extension: &str) -> Result<Self, String> {
        let mut hint = Hint::new();
        if !extension.is_empty() {
            hint.with_extension(extension);
        }
        let stream = MediaSourceStream::new(file, Default::default());
        let format = symphonia::default::get_probe()
            .probe(&hint, stream, Default::default(), Default::default())
            .map_err(|e| format!("unsupported container: {e}"))?;
        let track = format.default_track(TrackType::Audio).ok_or("no audio track")?;
        let clock = track.time_base.ok_or("audio track has no clock")?;
        let seconds = duration(&*format, track, clock).ok_or("unknown duration")?;
        Ok(Self { decoder: Decoder::new(track)?, track: track.id, clock, seconds, format })
    }

    /// Scores one window. They have to come in order, as readers do not return from the end of a
    /// file. Damaged parts are left out.
    pub fn window(&mut self, index: usize) -> Vec<Run> {
        let start = index as f64 * WINDOW;
        let mut detector = Detector::new(start);
        if start > 0. {
            let Some(time) = Time::try_from_secs_f64(start - WARM_UP) else { return Vec::new() };
            let to = SeekTo::Time { time, track_id: Some(self.track) };
            // Audio may end before the container does.
            if self.format.seek(SeekMode::Accurate, to).is_err() {
                return Vec::new();
            }
        }
        self.decoder.reset();
        while let Ok(Some(packet)) = self.format.next_packet() {
            if packet.track_id != self.track {
                continue;
            }
            let time = self.clock.calc_time_saturating(packet.pts).as_secs_f64();
            if time >= start + WINDOW {
                break;
            }
            self.decoder.decode(&packet, |rate, mono| detector.push(time, rate, mono));
        }
        detector.runs
    }
}

fn duration(format: &dyn FormatReader, track: &Track, clock: TimeBase) -> Option<f64> {
    let own = track.duration.map(|d| clock.calc_duration_saturating(d).as_secs_f64());
    let info = format.media_info();
    let whole = || Some(info.time_base?.calc_duration_saturating(info.duration?).as_secs_f64());
    own.filter(|&s| s > 0.).or_else(whole)
}

enum Decoder {
    Symphonia(Box<dyn AudioDecoder>),
    Dolby(Box<filmcraft_ac3::Decoder>),
}

impl Decoder {
    fn new(track: &Track) -> Result<Self, String> {
        let params = track.codec_params.as_ref().and_then(|p| p.audio());
        let params = params.ok_or("unknown audio codec")?;
        if [CODEC_ID_AC3, CODEC_ID_EAC3].contains(&params.codec) {
            return Ok(Self::Dolby(Box::new(filmcraft_ac3::Decoder::new())));
        }
        if params.codec == CODEC_ID_OPUS {
            let decoder = OpusDecoder::try_new(params, &Default::default());
            return Ok(Self::Symphonia(Box::new(decoder.map_err(|e| e.to_string())?)));
        }
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(&without_sbr(params), &Default::default())
            .map_err(|_| "unsupported audio codec")?;
        Ok(Self::Symphonia(decoder))
    }

    fn reset(&mut self) {
        match self {
            Self::Symphonia(decoder) => decoder.reset(),
            Self::Dolby(decoder) => decoder.reset(),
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
                while let Ok(header) = filmcraft_ac3::parse_header(data) {
                    if let Ok(frame) = decoder.decode(data)
                        && header.is_primary()
                    {
                        emit(header.sample_rate, &mono(&frame.channels));
                    }
                    data = data.get(header.frame_bytes.max(1)..).unwrap_or_default();
                }
            }
        }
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
