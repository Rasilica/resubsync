//! Finds the audio in the containers that people keep films in.
use filmcraft_aac::AdtsHeader;
use filmcraft_avi::{AviFile, StreamKind};
use filmcraft_matroska::{self as matroska, Demuxer, TrackKind};
use filmcraft_mpegts::{self as mpeg, Kind, StreamId};
use std::{
    cell::RefCell,
    io::{self, Read, Seek, SeekFrom},
};
use symphonia::core::{
    audio::Channels,
    codecs::audio::{AudioCodecId, AudioCodecParameters, CODEC_ID_NULL_AUDIO, well_known::*},
    formats::{FormatReader, SeekMode, SeekTo, Track, TrackType, probe::Hint},
    io::{MediaSource, MediaSourceStream},
    packet::Packet,
    units::{Duration, Time, Timestamp},
};

/// The audio of an open file.
pub trait Container {
    /// Codecs of the audio tracks, starting with the one to prefer.
    fn tracks(&self) -> Vec<AudioCodecParameters>;

    fn seconds(&self) -> Option<f64>;

    /// Start and end of each cue of the fullest subtitle inside, where the file lists them.
    fn subtitle(&self) -> Vec<(f64, f64)> {
        Vec::new()
    }

    /// Packets of a track between two times in seconds, each with its own time.
    fn read(&mut self, track: usize, from: f64, to: f64) -> Vec<(f64, Packet)>;
}

/// Opens a file that `source` can open any number of times.
pub fn open(
    source: &dyn Fn() -> io::Result<Box<dyn MediaSource>>,
    extension: &str,
) -> Result<Box<dyn Container>, String> {
    let source = || source().map_err(|e| e.to_string());
    let mut head = Vec::new();
    source()?.take(1 << 16).read_to_end(&mut head).map_err(|e| e.to_string())?;
    if filmcraft_avi::sniff(&head) {
        return Ok(Box::new(Avi::open(Bytes::new(source()?))?));
    }
    if mpeg::sniff(&head).is_some() {
        return Ok(Box::new(Stream::open(Bytes::new(source()?))?));
    }
    if head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        return Ok(Box::new(Matroska::open(Bytes::new(source()?))?));
    }
    let mut other = Other::open(source()?, extension)?;
    if other.seconds.is_none_or(|s| s <= 0.) {
        other.seconds = last_fragment(&Bytes::new(source()?), &other.tracks[0]);
    }
    Ok(Box::new(other))
}

/// A file as each of the demuxers wants it.
struct Bytes {
    file: RefCell<Box<dyn MediaSource>>,
    length: u64,
}

impl Bytes {
    fn new(file: Box<dyn MediaSource>) -> Self {
        Self { length: file.byte_len().unwrap_or(0), file: RefCell::new(file) }
    }

    fn read(&self, offset: u64, to: &mut [u8]) -> io::Result<()> {
        let mut file = self.file.borrow_mut();
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(to)
    }
}

/// Part of a file.
struct Part<'a> {
    bytes: &'a Bytes,
    from: u64,
    length: u64,
}

impl mpeg::ByteSource for Part<'_> {
    fn len(&self) -> u64 {
        self.length
    }
    fn read_at(&self, offset: u64, to: &mut [u8]) -> io::Result<()> {
        self.bytes.read(self.from + offset, to)
    }
}

impl filmcraft_avi::ByteSource for Bytes {
    fn len(&self) -> u64 {
        self.length
    }
    fn read_at(&self, offset: u64, to: &mut [u8]) -> io::Result<()> {
        self.read(offset, to)
    }
}

impl matroska::ByteSource for Bytes {
    fn len(&self) -> u64 {
        self.length
    }
    fn read_at(&self, offset: u64, to: &mut [u8]) -> io::Result<()> {
        self.read(offset, to)
    }
}

fn codec(id: AudioCodecId, rate: u32, extra: Option<Vec<u8>>) -> AudioCodecParameters {
    let mut params = AudioCodecParameters::new();
    params.for_codec(id).with_sample_rate(rate);
    params.extra_data = extra.map(Vec::into_boxed_slice);
    params
}

fn packet(data: Vec<u8>) -> Packet {
    Packet::new(0, Timestamp::ZERO, Duration::ZERO, data)
}

/// Whatever Symphonia reads.
struct Other {
    format: Box<dyn FormatReader>,
    tracks: Vec<Track>,
    seconds: Option<f64>,
}

impl Other {
    fn open(file: Box<dyn MediaSource>, extension: &str) -> Result<Self, String> {
        let mut hint = Hint::new();
        if !extension.is_empty() {
            hint.with_extension(extension);
        }
        let stream = MediaSourceStream::new(file, Default::default());
        let format = symphonia::default::get_probe()
            .probe(&hint, stream, Default::default(), Default::default())
            .map_err(|e| format!("unsupported container: {e}"))?;
        let first = format.default_track(TrackType::Audio).ok_or("no audio track")?;
        let others = format.tracks().iter().filter(|t| t.id != first.id);
        let tracks: Vec<_> = std::iter::once(first).chain(others).cloned().collect();
        let seconds = duration(&*format, first);
        Ok(Self { tracks, seconds, format })
    }
}

fn duration(format: &dyn FormatReader, track: &Track) -> Option<f64> {
    let clock = track.time_base?;
    let own = track.duration.map(|d| clock.calc_duration_saturating(d).as_secs_f64());
    let info = format.media_info();
    let whole = || Some(info.time_base?.calc_duration_saturating(info.duration?).as_secs_f64());
    own.filter(|&s| s > 0.).or_else(whole)
}

/// When the last fragment of an MP4 track starts, as a file that was meant for streaming does not
/// tell its length.
fn last_fragment(bytes: &Bytes, track: &Track) -> Option<f64> {
    let fragments = atoms(bytes, 0, bytes.length).into_iter().filter(|a| a.0 == *b"moof");
    let start = fragments.rev().find_map(|(_, from, to)| {
        let parts = atoms(bytes, from, to).into_iter().filter(|a| a.0 == *b"traf");
        parts.into_iter().find_map(|(_, from, to)| {
            let field = |name: &[u8; 4], length: usize| {
                let (_, from, _) = atoms(bytes, from, to).into_iter().find(|a| a.0 == *name)?;
                let mut data = vec![0; length];
                bytes.read(from, &mut data).ok()?;
                Some(data)
            };
            let number = |data: &[u8]| data.iter().fold(0, |sum, &b| sum << 8 | u64::from(b));
            if number(&field(b"tfhd", 8)?[4..]) != u64::from(track.id) {
                return None;
            }
            let time = field(b"tfdt", 12)?;
            Some(number(if time[0] == 1 { &time[4..] } else { &time[4..8] }))
        })
    })?;
    Some(track.time_base?.calc_duration_saturating(Duration::new(start)).as_secs_f64())
}

/// Names, starts and ends of the MP4 atoms between two places.
fn atoms(bytes: &Bytes, mut from: u64, to: u64) -> Vec<([u8; 4], u64, u64)> {
    let mut atoms = Vec::new();
    let mut head = [0; 8];
    while from + 8 <= to && bytes.read(from, &mut head).is_ok() {
        let [a, b, c, d, name @ ..] = head;
        let (start, size) = match u32::from_be_bytes([a, b, c, d]) {
            0 => (from + 8, to - from),
            1 if bytes.read(from + 8, &mut head).is_ok() => (from + 16, u64::from_be_bytes(head)),
            size => (from + 8, u64::from(size)),
        };
        if size < start - from {
            break;
        }
        from = from.saturating_add(size).min(to);
        atoms.push((name, start, from));
    }
    atoms
}

impl Container for Other {
    fn tracks(&self) -> Vec<AudioCodecParameters> {
        let params = |t: &Track| t.codec_params.as_ref()?.audio().cloned();
        self.tracks.iter().map(|t| params(t).unwrap_or_default()).collect()
    }

    fn seconds(&self) -> Option<f64> {
        self.seconds
    }

    fn read(&mut self, track: usize, from: f64, to: f64) -> Vec<(f64, Packet)> {
        let Some(Track { id, time_base: Some(clock), .. }) = self.tracks.get(track) else {
            return Vec::new();
        };
        if from > 0. {
            let Some(time) = Time::try_from_secs_f64(from) else { return Vec::new() };
            let start = SeekTo::Time { time, track_id: Some(*id) };
            // Audio may end before the container does.
            if self.format.seek(SeekMode::Accurate, start).is_err() {
                return Vec::new();
            }
        }
        let mut packets = Vec::new();
        while let Ok(Some(packet)) = self.format.next_packet() {
            if packet.track_id != *id {
                continue;
            }
            let time = clock.calc_time_saturating(packet.pts).as_secs_f64();
            if time >= to {
                break;
            }
            packets.push((time, packet));
        }
        packets
    }
}

struct Matroska {
    demuxer: Demuxer<Bytes>,
    /// Indices of the audio tracks.
    tracks: Vec<usize>,
    /// A track that the index of the file covers.
    guide: Option<usize>,
}

impl Matroska {
    fn open(bytes: Bytes) -> Result<Self, String> {
        let options = matroska::OpenOptions { index: false, verify_crc: false };
        let mut demuxer = Demuxer::with_options(bytes, options)
            .map_err(|e| format!("unsupported container: {e}"))?;
        let file = demuxer.file();
        let cued = file.cues.iter().flat_map(|c| &c.positions).next().map(|p| p.track);
        let guide = cued.and_then(|number| file.track_by_number(number));
        if file.duration_ns().is_none() || guide.is_none() {
            // A recording that was cut off or never finished. shortcut: this visits the header of
            // every packet and keeps them, some 50 MB for two hours, so look for clusters instead
            // if such files turn out to be common.
            demuxer.build_index().map_err(|e| e.to_string())?;
        }
        let all = demuxer.tracks().iter().enumerate();
        let mut tracks: Vec<_> = all.filter(|(_, t)| t.kind == TrackKind::Audio).collect();
        tracks.sort_by_key(|(_, t)| !t.default);
        let tracks = tracks.into_iter().map(|(i, _)| i).collect();
        Ok(Self { demuxer, tracks, guide })
    }
}

impl Container for Matroska {
    fn tracks(&self) -> Vec<AudioCodecParameters> {
        self.tracks.iter().map(|&i| matroska_codec(&self.demuxer.tracks()[i])).collect()
    }

    fn seconds(&self) -> Option<f64> {
        self.demuxer.duration_ns().map(|ns| ns as f64 / 1e9)
    }

    fn subtitle(&self) -> Vec<(f64, f64)> {
        let file = self.demuxer.file();
        let seconds = |ticks: u64| ticks as f64 * file.info.timestamp_scale as f64 / 1e9;
        let subtitles = file.tracks.iter().filter(|t| t.kind == TrackKind::Subtitle);
        let cues = |track: &matroska::Track| {
            let places = file.cues.iter().flat_map(|c| c.positions.iter().map(move |p| (c, p)));
            let own = places.filter(|(_, p)| p.track == track.number);
            let spans = own.filter_map(|(c, p)| Some((c.time, c.time + p.duration?)));
            spans.map(|(start, end)| (seconds(start), seconds(end))).collect::<Vec<_>>()
        };
        subtitles.map(cues).max_by_key(Vec::len).unwrap_or_default()
    }

    fn read(&mut self, track: usize, from: f64, to: f64) -> Vec<(f64, Packet)> {
        let Some(&track) = self.tracks.get(track) else { return Vec::new() };
        self.demuxer.rewind();
        if from > 0. && self.demuxer.seek(self.guide.unwrap_or(track), (from * 1e9) as i64).is_err()
        {
            return Vec::new();
        }
        let mut packets = Vec::new();
        while let Ok(Some(next)) = self.demuxer.next_packet() {
            let time = next.pts_ns as f64 / 1e9;
            if next.track != track {
                continue;
            }
            if time >= to {
                break;
            }
            if time <= from {
                packets.clear();
            }
            packets.push((time, packet(next.data)));
        }
        packets
    }
}

fn matroska_codec(track: &matroska::Track) -> AudioCodecParameters {
    use matroska::Codec::*;
    let rate = track.audio.as_ref().map_or(0., |a| a.sampling_frequency) as u32;
    let private = || Some(track.codec_private.clone());
    let (id, extra) = match &track.codec {
        _ if !track.frames_readable() => (CODEC_ID_NULL_AUDIO, None),
        Aac { asc } => (CODEC_ID_AAC, Some(asc.clone())),
        Opus { head } => (CODEC_ID_OPUS, Some(head.clone())),
        Vorbis { headers } => {
            // The identification and the setup, without the comments between them.
            (CODEC_ID_VORBIS, Some(headers.iter().step_by(2).flatten().copied().collect()))
        }
        // The stream information, without the marker and the block header before it.
        Flac { private } => (CODEC_ID_FLAC, private.get(8..42).map(<[u8]>::to_vec)),
        Pcm { float: false, big_endian: false, bits: 16 } => (CODEC_ID_PCM_S16LE, None),
        Pcm { float: false, big_endian: false, bits: 24 } => (CODEC_ID_PCM_S24LE, None),
        Pcm { float: false, big_endian: false, bits: 32 } => (CODEC_ID_PCM_S32LE, None),
        Pcm { float: false, big_endian: true, bits: 16 } => (CODEC_ID_PCM_S16BE, None),
        Pcm { float: true, big_endian: false, bits: 32 } => (CODEC_ID_PCM_F32LE, None),
        Ac3 => (CODEC_ID_AC3, None),
        Eac3 => (CODEC_ID_EAC3, None),
        Mp3 => (CODEC_ID_MP3, None),
        Mp2 => (CODEC_ID_MP2, None),
        Other(id) if id == "A_ALAC" => (CODEC_ID_ALAC, private()),
        Other(id) if id.starts_with("A_DTS") => (CODEC_ID_DCA, None),
        Other(id) if id == "A_TRUEHD" => (CODEC_ID_TRUEHD, None),
        _ => (CODEC_ID_NULL_AUDIO, None),
    };
    let mut params = codec(id, rate, extra);
    let channels = track.audio.as_ref().map_or(0, |a| a.channels);
    params.with_channels(Channels::Discrete(channels as u16));
    params
}

struct Avi {
    bytes: Bytes,
    file: AviFile,
    /// Indices of the audio streams.
    tracks: Vec<usize>,
}

impl Avi {
    fn open(bytes: Bytes) -> Result<Self, String> {
        let file =
            filmcraft_avi::open(&bytes).map_err(|e| format!("unsupported container: {e}"))?;
        let streams = file.streams.iter().enumerate();
        let tracks = streams.filter(|(_, s)| s.kind == StreamKind::Audio).map(|(i, _)| i).collect();
        Ok(Self { bytes, file, tracks })
    }
}

/// The codec of an AVI stream, and how to find its frames where chunks do not follow them.
fn avi_codec(format: &filmcraft_avi::WaveFormat) -> (AudioCodecId, Option<mpeg::Codec>) {
    match (format.format_tag, format.bits_per_sample) {
        (0x55, _) => (CODEC_ID_MP3, Some(mpeg::Codec::MpegAudio)),
        (0x50, _) => (CODEC_ID_MP2, Some(mpeg::Codec::MpegAudio)),
        (0x2000, _) => (CODEC_ID_AC3, Some(mpeg::Codec::Ac3)),
        (0x2001, _) => (CODEC_ID_DCA, None),
        (0xff, _) => (CODEC_ID_AAC, None),
        (1, 8) => (CODEC_ID_PCM_U8, None),
        (1, 16) => (CODEC_ID_PCM_S16LE, None),
        (1, 24) => (CODEC_ID_PCM_S24LE, None),
        _ => (CODEC_ID_NULL_AUDIO, None),
    }
}

impl Container for Avi {
    fn tracks(&self) -> Vec<AudioCodecParameters> {
        let params = |&i: &usize| {
            let Some(format) = &self.file.streams[i].audio else { return Default::default() };
            let extra = Some(format.extra.clone());
            let mut params = codec(avi_codec(format).0, format.sample_rate, extra);
            params.with_channels(Channels::Discrete(format.channels));
            params
        };
        self.tracks.iter().map(params).collect()
    }

    fn seconds(&self) -> Option<f64> {
        let length = |s: &filmcraft_avi::Stream| {
            f64::from(s.length) * f64::from(s.scale) / f64::from(s.rate.max(1))
        };
        self.file.streams.iter().map(length).max_by(f64::total_cmp)
    }

    fn read(&mut self, track: usize, from: f64, to: f64) -> Vec<(f64, Packet)> {
        let Some(&index) = self.tracks.get(track) else { return Vec::new() };
        let stream = &self.file.streams[index];
        let Some(format) = &stream.audio else { return Vec::new() };
        // The clock counts samples of a fixed size, or else blocks of up to a fixed size.
        let units = |size: u32| match (stream.sample_size, u32::from(format.block_align)) {
            (0, 0) => 1,
            (0, block) => size.div_ceil(block),
            (sample, _) => size / sample,
        };
        let unit = f64::from(stream.scale) / f64::from(stream.rate.max(1));
        let mut clock = f64::from(stream.start) * unit;
        let mut data = Vec::new();
        // Time and place of each chunk within the data.
        let mut chunks = Vec::new();
        for (i, chunk) in stream.chunks.iter().enumerate() {
            let next = clock + f64::from(units(chunk.size)) * unit;
            if next > from
                && let Ok(bytes) = self.file.read_chunk(&self.bytes, index, i)
            {
                chunks.push((clock, data.len()));
                data.extend(bytes);
            }
            clock = next;
            // The last frame can end in a later chunk.
            if clock >= to + 0.1 {
                break;
            }
        }
        chunks.push((clock, data.len()));
        let time = |at: usize| {
            let after = chunks.partition_point(|c| c.1 <= at).clamp(1, chunks.len() - 1);
            let ((time, start), (next, end)) = (chunks[after - 1], chunks[after]);
            time + (next - time) * (at - start) as f64 / (end - start).max(1) as f64
        };
        let pieces = match avi_codec(format).1 {
            Some(codec) => frames(&codec, &data),
            None => chunks.windows(2).map(|c| (c[0].1, &data[c[0].1..c[1].1])).collect(),
        };
        let pieces = pieces.into_iter().map(|(at, bytes)| (time(at), bytes));
        pieces.filter(|p| p.0 < to).map(|(time, bytes)| (time, packet(bytes.to_vec()))).collect()
    }
}

/// Finds the audio frames in `data`, each with its place.
fn frames<'a>(codec: &mpeg::Codec, data: &'a [u8]) -> Vec<(usize, &'a [u8])> {
    let length = |at: usize| mpeg::frame_bytes(codec, data.get(at..)?);
    let mut frames = Vec::new();
    let mut at = 0;
    while at < data.len() {
        // What looks like a header can be a coincidence, unless another one follows the frame.
        match length(at).map(|length| at + length) {
            Some(end) if end == data.len() || end < data.len() && length(end).is_some() => {
                frames.push((at, &data[at..end]));
                at = end;
            }
            _ => at += 1,
        }
    }
    frames
}

/// An MPEG transport or program stream. These have no index, so times are found by trying.
struct Stream {
    bytes: Bytes,
    is_program: bool,
    tracks: Vec<(StreamId, AudioCodecParameters)>,
    /// The first timestamp.
    zero: i64,
    seconds: f64,
    /// Places in the file and their times, both ascending, from the start to the end.
    known: Vec<(u64, f64)>,
}

/// Timestamps have 33 bits and tick at 90 kHz.
const WRAP: i64 = 1 << 33;
/// How much of a stream to look at in one go.
const LOOK: u64 = 1 << 18;
/// How much of a packet to have at hand to find its timestamp.
const HEADER: usize = 32;
/// How far to look for a timestamp.
const FAR: u64 = 1 << 25;

impl Stream {
    fn open(bytes: Bytes) -> Result<Self, String> {
        let mut size = 1 << 20;
        let (file, tracks) = loop {
            let head = Part { bytes: &bytes, from: 0, length: size.min(bytes.length) };
            let file = mpeg::open(&head).map_err(|e| format!("unsupported container: {e}"))?;
            let tracks: Vec<_> = (0..file.streams.len())
                .filter(|&i| file.streams[i].kind() == Kind::Audio)
                .filter_map(|i| Some((file.streams[i].id, stream_codec(&file, &head, i)?)))
                .collect();
            if !tracks.is_empty() || size >= FAR.min(bytes.length) {
                break (file, tracks);
            }
            size *= 4;
        };
        let main = |s: &&mpeg::Stream| matches!(s.kind(), Kind::Audio | Kind::Video);
        let first = file.streams.iter().filter(main).filter_map(|s| Some(s.pts_range()?.0)).min();
        let is_program = matches!(file.format, mpeg::Format::Ps { .. });
        let mut stream = Self {
            zero: first.unwrap_or(0),
            seconds: 0.,
            known: Vec::new(),
            is_program,
            tracks,
            bytes,
        };
        let mut back = LOOK;
        while stream.seconds <= 0. && back <= FAR {
            let tail = stream.bytes.length.saturating_sub(back);
            let mut times: Vec<_> = stream.stamps(tail, true).into_iter().map(|s| s.1).collect();
            times.sort_by(f64::total_cmp);
            // What looks like a timestamp by accident is nowhere near the others.
            let middle = times.get(times.len() / 2).copied().unwrap_or(0.);
            stream.seconds = times.into_iter().filter(|t| t - middle < 60.).fold(0., f64::max);
            back *= 4;
        }
        stream.known = vec![(0, 0.), (stream.bytes.length, stream.seconds)];
        Ok(stream)
    }

    fn time(&self, stamp: i64) -> f64 {
        let ticks = (stamp - self.zero).rem_euclid(WRAP);
        // Slightly before the first one.
        (if ticks > WRAP / 2 { ticks - WRAP } else { ticks }) as f64 / 90_000.
    }

    /// Places and times of the timestamps in the next [`LOOK`] bytes. Neither audio nor video can
    /// contain the start code of a packet by accident, or hardly ever.
    fn stamps(&self, from: u64, with_video: bool) -> Vec<(u64, f64)> {
        let mut data = vec![0; LOOK.min(self.bytes.length.saturating_sub(from)) as usize];
        if self.bytes.read(from, &mut data).is_err() {
            return Vec::new();
        }
        let stamp = |at: usize| {
            let head = &data[at..];
            let is_audio = matches!(head[3], 0xbd | 0xc0..=0xdf | 0xfd);
            let is_video = with_video && matches!(head[3], 0xe0..=0xef);
            if !head.starts_with(&[0, 0, 1]) || !(is_audio || is_video) {
                return None;
            }
            let stamp = match head[6] >> 6 {
                2 if head[7] & 0x80 != 0 => &head[9..],
                2 => return None,
                // MPEG-1 has padding and the size of a buffer there, both optional.
                _ => {
                    let padding = head[6..].iter().take_while(|&&b| b == 0xff).count().min(16);
                    let rest = &head[6 + padding..];
                    if rest[0] >> 6 == 1 { &rest[2..] } else { rest }
                }
            };
            let is_stamp = matches!(stamp[0] >> 4, 2 | 3);
            if !is_stamp || stamp[0] & stamp[2] & stamp[4] & 1 == 0 {
                return None;
            }
            let [a, b, c, d, e] = [0, 1, 2, 3, 4].map(|i| i64::from(stamp[i]));
            let ticks = (a >> 1 & 7) << 30 | b << 22 | (c >> 1) << 15 | d << 7 | e >> 1;
            Some((from + at as u64, self.time(ticks)))
        };
        (0..data.len().saturating_sub(HEADER)).filter_map(stamp).collect()
    }

    /// A place where the audio is at most a second earlier than `time`.
    fn locate(&mut self, time: f64) -> u64 {
        const TRIES: usize = 50;
        for _ in 0..TRIES {
            let next = self.known.partition_point(|k| k.1 <= time);
            let Some(&(end, end_time)) = self.known.get(next) else { return self.bytes.length };
            let (start, start_time) = self.known[next - 1];
            if time - start_time < 1. || end - start <= LOOK {
                return start;
            }
            let share = (time - 0.5 - start_time) / (end_time - start_time);
            let middle = start + ((end - start) as f64 * share.clamp(0.02, 0.98)) as u64;
            let mut at = middle;
            let mut found = None;
            while found.is_none() && at < end.min(middle + FAR) {
                found = self.stamps(at, false).first().copied();
                // Overlaps, so as not to miss a timestamp in between.
                at += LOOK - HEADER as u64;
            }
            let found = found.filter(|f| f.0 < end).map_or(end_time, |f| f.1);
            self.known.insert(next, (middle, found.clamp(start_time, end_time)));
        }
        self.known[self.known.partition_point(|k| k.1 <= time) - 1].0
    }

    /// The next place where a program stream can be read from.
    fn pack(&self, from: u64) -> u64 {
        let mut data = vec![0; LOOK.min(self.bytes.length.saturating_sub(from)) as usize];
        let at = match self.bytes.read(from, &mut data) {
            Ok(()) => data.windows(4).position(|w| w == [0, 0, 1, 0xba]),
            Err(_) => None,
        };
        from + at.unwrap_or(0) as u64
    }
}

fn stream_codec(file: &mpeg::File, head: &Part, index: usize) -> Option<AudioCodecParameters> {
    let stream = &file.streams[index];
    let frame = file.read_unit(head, index, 0).ok()?;
    let info = mpeg::frame_info(&stream.codec, &frame);
    let (id, extra) = match (&stream.codec, info.map_or(0, |i| i.variant)) {
        (mpeg::Codec::MpegAudio, 1) => (CODEC_ID_MP1, None),
        (mpeg::Codec::MpegAudio, 2) => (CODEC_ID_MP2, None),
        (mpeg::Codec::MpegAudio, 3) => (CODEC_ID_MP3, None),
        (mpeg::Codec::AacAdts, _) => {
            (CODEC_ID_AAC, Some(AdtsHeader::parse(&frame).ok()?.to_asc().to_bytes()))
        }
        (mpeg::Codec::Ac3, _) => (CODEC_ID_AC3, None),
        (mpeg::Codec::Eac3, _) => (CODEC_ID_EAC3, None),
        (mpeg::Codec::Dts, _) => (CODEC_ID_DCA, None),
        (mpeg::Codec::TrueHd, _) => (CODEC_ID_TRUEHD, None),
        _ => (CODEC_ID_NULL_AUDIO, None),
    };
    Some(codec(id, info.map_or(0, |i| i.sample_rate), extra))
}

impl Container for Stream {
    fn tracks(&self) -> Vec<AudioCodecParameters> {
        self.tracks.iter().map(|t| t.1.clone()).collect()
    }

    fn seconds(&self) -> Option<f64> {
        Some(self.seconds)
    }

    fn read(&mut self, track: usize, from: f64, to: f64) -> Vec<(f64, Packet)> {
        // Up to a second passes before the tables of a transport stream come around.
        let start = self.locate((from - 1.).max(0.));
        let start = if self.is_program { self.pack(start) } else { start };
        let end = self.locate(to + 2.);
        let part = Part { bytes: &self.bytes, from: start, length: end.saturating_sub(start) };
        let (Some((id, _)), Ok(file)) = (self.tracks.get(track), mpeg::open(&part)) else {
            return Vec::new();
        };
        let Some(index) = file.streams.iter().position(|s| s.id == *id) else { return Vec::new() };
        let stream = &file.streams[index];
        let mut clock = None;
        let mut packets = Vec::new();
        for (i, unit) in stream.units.iter().enumerate() {
            let Some(time) = unit.pts.map(|stamp| self.time(stamp)).or(clock) else { continue };
            if time >= to {
                break;
            }
            let Ok(mut data) = file.read_unit(&part, index, i) else { continue };
            let info = mpeg::frame_info(&stream.codec, &data);
            clock = info.map(|i| time + f64::from(i.samples) / f64::from(i.sample_rate.max(1)));
            if stream.codec == mpeg::Codec::AacAdts
                && let Ok(header) = AdtsHeader::parse(&data)
            {
                data.drain(..header.header_length.min(data.len()));
            }
            if time >= from {
                packets.push((time, packet(data)));
            }
        }
        packets
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds of an AC-3 frame at 48 kHz.
    const FRAME: f64 = 0.032;
    const COUNT: u32 = 20_000;

    /// An AC-3 frame of 256 bytes with nothing but its number inside.
    fn frame(number: u32) -> Vec<u8> {
        let mut frame = vec![0x55; 256];
        frame[..8].copy_from_slice(&[0x0b, 0x77, 0, 0, 8, 8 << 3, 2 << 5, 0]);
        frame[8..12].copy_from_slice(&number.to_be_bytes());
        frame
    }

    /// Reads windows from everywhere in `file` and expects every frame at its time.
    fn check(file: Vec<u8>) {
        let source = || Ok(Box::new(io::Cursor::new(file.clone())) as Box<dyn MediaSource>);
        let mut container = open(&source, "").unwrap();
        assert_eq!(container.tracks().len(), 1);
        assert_eq!(container.tracks()[0].codec, CODEC_ID_AC3);
        let length = f64::from(COUNT) * FRAME;
        assert!((container.seconds().unwrap() - length).abs() < 1., "{:?}", container.seconds());
        for from in [0., 340., 98., 600., 18., 620.] {
            let to = from + 22.;
            let packets = container.read(0, from, to);
            let numbers: Vec<_> = packets
                .iter()
                .map(|(time, packet)| {
                    let number = u32::from_be_bytes(packet.data[8..12].try_into().unwrap());
                    assert_eq!(packet.data[..], frame(number)[..]);
                    assert!((time - f64::from(number) * FRAME).abs() < 0.002, "{number} at {time}");
                    number
                })
                .collect();
            let first = (from / FRAME).ceil() as u32;
            let last = ((to / FRAME).ceil() as u32).min(COUNT) - 1;
            assert!(numbers[0] <= first + 1, "{} at {from}", numbers[0]);
            assert!(numbers[numbers.len() - 1].abs_diff(last) <= 1, "until {to}");
            assert!(numbers.windows(2).all(|n| n[1] == n[0] + 1), "gap after {from}");
        }
    }

    /// A packet of an elementary stream that is `time` seconds after a start just before the
    /// timestamps wrap around.
    fn pes(id: u8, time: f64, data: &[u8]) -> Vec<u8> {
        let stamp = (WRAP - 9_000_000 + (time * 90_000.).round() as i64).rem_euclid(WRAP);
        let part = |shift: i64| (stamp >> shift) as u8;
        let stamp = [part(30) << 1 | 0x21, part(22), part(15) << 1 | 1, part(7), part(0) << 1 | 1];
        let length = ((data.len() + 8) as u16).to_be_bytes();
        [&[0, 0, 1, id, length[0], length[1], 0x80, 0x80, 5], &stamp[..], data].concat()
    }

    /// Audio and video packets as they come in a film: the second half of the video takes much
    /// more space, and the sound comes half a second behind the picture.
    fn packets(audio: impl Fn(&[u8]) -> Vec<u8>) -> Vec<(u16, Vec<u8>)> {
        let mut packets = Vec::new();
        for i in (0..COUNT).step_by(4) {
            let time = f64::from(i) * FRAME;
            let size = if i < COUNT / 2 { 500 } else { 1900 + i as usize % 97 };
            packets.push((time, 0x100, pes(0xe0, time, &vec![0x33; size])));
            let frames: Vec<u8> = (i..i + 4).flat_map(frame).collect();
            packets.push((time + 0.5, 0x101, pes(0xbd, time, &audio(&frames))));
        }
        packets.sort_by(|a, b| a.0.total_cmp(&b.0));
        packets.into_iter().map(|(_, pid, packet)| (pid, packet)).collect()
    }

    #[test]
    fn finds_times_in_a_transport_stream() {
        let table = |id: u8, body: &[u8]| {
            let length = body.len() as u8 + 9;
            let mut table = [&[id, 0xb0, length, 0, 1, 0xc1, 0, 0], body].concat();
            let crc = table.iter().fold(!0u32, |crc, &byte| {
                (0..8).fold(crc ^ u32::from(byte) << 24, |crc, _| {
                    crc << 1 ^ if crc >> 31 == 1 { 0x04c1_1db7 } else { 0 }
                })
            });
            table.extend(crc.to_be_bytes());
            [&[0][..], &table].concat()
        };
        let programs = table(0, &[0, 1, 0xf0, 0]);
        let streams = table(2, &[0xe1, 0, 0xf0, 0, 0x1b, 0xe1, 0, 0xf0, 0, 0x81, 0xe1, 1, 0xf0, 0]);
        let mut file = Vec::new();
        let mut counters = [0u8; 0x1001];
        let mut write = |pid: u16, data: &[u8]| {
            for (i, part) in data.chunks(184).enumerate() {
                let counter = &mut counters[usize::from(pid)];
                let start = if i == 0 { 0x40 } else { 0 };
                let padding = 184 - part.len();
                let control = if padding > 0 { 0x30 } else { 0x10 } | *counter & 15;
                *counter = counter.wrapping_add(1);
                file.extend([0x47, start | (pid >> 8) as u8, pid as u8, control]);
                if padding > 0 {
                    file.push(padding as u8 - 1);
                    file.extend([0].iter().chain(&[0xff; 184]).take(padding - 1));
                }
                file.extend(part);
            }
        };
        for (i, (pid, packet)) in packets(<[u8]>::to_vec).into_iter().enumerate() {
            if i % 8 == 0 {
                write(0, &programs);
                write(0x1000, &streams);
            }
            write(pid, &packet);
        }
        check(file);
    }

    #[test]
    fn finds_times_in_a_program_stream() {
        let pack = [0, 0, 1, 0xba, 0x44, 0, 4, 0, 4, 1, 0, 0, 3, 0xf8];
        let packets = packets(|frames| [&[0x80, 4, 0, 1], frames].concat());
        check(packets.into_iter().flat_map(|(_, packet)| [&pack, &packet[..]].concat()).collect());
    }

    #[test]
    fn finds_frames_across_the_chunks_of_an_avi() {
        let chunk = |name: &[u8; 4], data: &[u8]| {
            let length = (data.len() as u32).to_le_bytes();
            [&name[..], &length, data, &[0; 1][..data.len() % 2]].concat()
        };
        let sound: Vec<u8> = (0..COUNT).flat_map(frame).collect();
        let numbers = |numbers: &[u32]| numbers.iter().flat_map(|n| n.to_le_bytes()).collect();
        let main: Vec<u8> = numbers(&[40_000, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        let times: Vec<u8> = numbers(&[0, 0, 0, 1, 8000, 0, sound.len() as u32, 0, 0, 1, 0, 0]);
        let header = [b"auds\0\0\0\0", &times[..]].concat();
        let format = [0x2000u16, 2, 48_000, 0, 8000, 0, 1, 0, 0].map(u16::to_le_bytes).concat();
        let stream = [b"strl", &chunk(b"strh", &header)[..], &chunk(b"strf", &format)].concat();
        let headers = [b"hdrl", &chunk(b"avih", &main)[..], &chunk(b"LIST", &stream)].concat();
        let data: Vec<u8> = sound.chunks(1001).flat_map(|c| chunk(b"00wb", c)).collect();
        let body = [b"movi", &data[..]].concat();
        let file = [b"AVI ", &chunk(b"LIST", &headers)[..], &chunk(b"LIST", &body)].concat();
        check(chunk(b"RIFF", &file));
    }
}
