//! Finds and rewrites cue times in SRT, WebVTT and ASS/SSA files. Everything else, including the
//! text encoding, is copied byte for byte.
use std::ops::Range;

pub struct Subtitles {
    bytes: Vec<u8>,
    times: Vec<Time>,
}

struct Time {
    at: Range<usize>,
    ms: i64,
}

impl Subtitles {
    pub fn parse(bytes: Vec<u8>) -> Result<Self, String> {
        let bytes = utf8(bytes);
        let mut times = Vec::new();
        let mut start = 0;
        for line in bytes.split_inclusive(|&b| b == b'\n') {
            times.extend(
                cue(line)
                    .into_iter()
                    .flatten()
                    .map(|(at, ms)| Time { at: at.start + start..at.end + start, ms }),
            );
            start += line.len();
        }
        if times.is_empty() {
            return Err("no cues found, expected SRT, VTT or ASS".into());
        }
        Ok(Self { bytes, times })
    }

    /// Start and end of each cue in seconds.
    pub fn spans(&self) -> Vec<(f64, f64)> {
        let seconds = |t: &Time| t.ms as f64 / 1000.;
        let pairs = self.times.as_chunks::<2>().0;
        pairs.iter().map(|[a, b]| (seconds(a), seconds(b))).collect()
    }

    /// Moves every time `t` to `t * ratio + offset` seconds, but not before zero. `offsets` holds
    /// the start from which each offset applies, in order. Cues without one stay in the file but
    /// last a millisecond, as players show empty ones until the next.
    pub fn retimed(&self, ratio: f64, offsets: &[(f64, Option<f64>)]) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.bytes.len() + 16);
        let mut copied = 0;
        for (i, time) in self.times.iter().enumerate() {
            // The end of a cue moves with its start.
            let start = self.times[i / 2 * 2].ms as f64 / 1000.;
            let part = offsets.partition_point(|o| o.0 <= start).max(1) - 1;
            let next = offsets.get(part + 1);
            let ms = match (offsets[part].1, next) {
                (Some(offset), _) => time.ms as f64 * ratio + offset * 1000.,
                (None, Some((from, offset))) => {
                    (from * ratio + offset.unwrap_or(0.)) * 1000. + (i % 2) as f64
                }
                (None, None) => time.ms as f64 * ratio,
            };
            let ms = ms.round().max(0.) as i64;
            let old = &self.bytes[time.at.clone()];
            out.extend_from_slice(&self.bytes[copied..time.at.start]);
            out.extend_from_slice(format(ms, old).as_bytes());
            copied = time.at.end;
        }
        out.extend_from_slice(&self.bytes[copied..]);
        out
    }
}

/// UTF-16 is the one common encoding whose digits are not ASCII bytes.
fn utf8(bytes: Vec<u8>) -> Vec<u8> {
    let unit: fn([u8; 2]) -> u16 = match bytes.get(..2) {
        Some([0xff, 0xfe]) => u16::from_le_bytes,
        Some([0xfe, 0xff]) => u16::from_be_bytes,
        _ => return bytes,
    };
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|&b| unit(b)).collect();
    String::from_utf16_lossy(&units).into_bytes()
}

/// The start and end time on a cue's timing line, with their positions in the line.
fn cue(line: &[u8]) -> Option<[(Range<usize>, i64); 2]> {
    let find = |from: usize, needle: &[u8]| {
        let found = line[from..].windows(needle.len()).position(|w| w == needle);
        found.map(|i| i + from)
    };
    let (first, second) = if let Some(arrow) = find(0, b"-->") {
        (0, arrow + 3)
    } else if line.starts_with(b"Dialogue:") || line.starts_with(b"Comment:") {
        let first = find(0, b",")? + 1;
        (first, find(first, b",")? + 1)
    } else {
        return None;
    };
    Some([time(line, first)?, time(line, second)?])
}

/// Parses `[[H:]M:]S[.,]fraction` after optional spaces.
fn time(line: &[u8], from: usize) -> Option<(Range<usize>, i64)> {
    let start = from + line[from..].iter().position(|b| *b != b' ' && *b != b'\t')?;
    let text = &line[start..];
    let length = text
        .iter()
        .position(|b| !matches!(b, b'0'..=b'9' | b':' | b'.' | b','))
        .unwrap_or(text.len());
    let mut split = text[..length].splitn(2, |b| matches!(b, b'.' | b','));
    let clock = std::str::from_utf8(split.next()?).ok()?;
    let digits = split.next()?;
    // ASS separates the next field with a comma as well.
    let count = digits.iter().take_while(|b| b.is_ascii_digit()).count();
    let fraction = std::str::from_utf8(&digits[..count]).ok()?;
    if !clock.contains(':') || !(1..=3).contains(&count) {
        return None;
    }
    let mut seconds = 0i64;
    for part in clock.split(':') {
        seconds = seconds.checked_mul(60)?.checked_add(part.parse().ok()?)?;
    }
    let ms = fraction.parse::<i64>().ok()? * 10i64.pow(3 - count as u32);
    let end = start + clock.len() + 1 + count;
    Some((start..end, seconds.checked_mul(1000)?.checked_add(ms)?))
}

/// Writes `ms` with the separators and digit counts of `like`.
fn format(ms: i64, like: &[u8]) -> String {
    let mark = like.iter().position(|b| matches!(b, b'.' | b',')).unwrap_or(0);
    let digits = like.len() - mark - 1;
    let unit = 10i64.pow(3 - digits as u32);
    let ticks = (ms + unit / 2) / unit;
    let per_second = 1000 / unit;
    let seconds = ticks / per_second;
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    let colons = like.iter().filter(|b| **b == b':').count();
    let clock = if colons == 1 && hours == 0 {
        format!("{minutes:02}")
    } else {
        let width = if colons == 1 { 2 } else { like.iter().position(|b| *b == b':').unwrap_or(2) };
        format!("{hours:0width$}:{minutes:02}")
    };
    let (mark, fraction) = (char::from(like[mark]), ticks % per_second);
    format!("{clock}:{:02}{mark}{fraction:0digits$}", seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shift(text: &[u8], ratio: f64, offset: f64) -> Vec<u8> {
        Subtitles::parse(text.to_vec()).unwrap().retimed(ratio, &[(0., Some(offset))])
    }

    #[test]
    fn srt_keeps_everything_but_the_times() {
        // CP949 text, CRLF line ends and a position tag.
        let srt = b"1\r\n00:00:01,500 --> 00:00:02,000 X1:10\r\n\xb0\xa1\xb3\xaa --> <i>5:00.1</i>\r\n\r\n";
        let moved = shift(srt, 1., 3600.25);
        let expected = b"1\r\n01:00:01,750 --> 01:00:02,250 X1:10\r\n\xb0\xa1\xb3\xaa --> <i>5:00.1</i>\r\n\r\n";
        assert_eq!(moved, expected);
        assert_eq!(shift(srt, 1., 0.), srt);
    }

    #[test]
    fn vtt_grows_an_hour_field_when_needed() {
        let vtt = b"WEBVTT\n\n59:59.900 --> 1:00:01.000 line:0\nhi\n";
        assert_eq!(shift(vtt, 1., 0.), vtt);
        assert_eq!(shift(vtt, 1., 0.2), b"WEBVTT\n\n01:00:00.100 --> 1:00:01.200 line:0\nhi\n");
    }

    #[test]
    fn ass_rounds_to_centiseconds() {
        let ass = b"[Events]\nDialogue: 0,0:00:01.00,0:00:59.99,Default,,0,0,0,,a, b\n";
        assert_eq!(shift(ass, 1., 0.), ass);
        let moved = shift(ass, 1., 0.006);
        assert_eq!(moved, b"[Events]\nDialogue: 0,0:00:01.01,0:01:00.00,Default,,0,0,0,,a, b\n");
    }

    #[test]
    fn scales_and_stops_at_zero() {
        let srt = b"00:00:10,000 --> 00:00:20,000\n";
        assert_eq!(shift(srt, 1.5, -20.), b"00:00:00,000 --> 00:00:10,000\n");
        assert_eq!(Subtitles::parse(srt.to_vec()).unwrap().spans(), [(10., 20.)]);
    }

    #[test]
    fn hides_cues_without_an_offset() {
        let srt = b"00:00:01,000 --> 00:00:02,000\n00:00:05,000 --> 00:00:09,000\n00:00:10,000 --> 00:00:11,000\n";
        let offsets = [(0., Some(0.)), (5., None), (10., Some(-6.))];
        let expected = b"00:00:01,000 --> 00:00:02,000\n00:00:04,000 --> 00:00:04,001\n00:00:04,000 --> 00:00:05,000\n";
        assert_eq!(Subtitles::parse(srt.to_vec()).unwrap().retimed(1., &offsets), expected);
    }

    #[test]
    fn utf16_becomes_utf8() {
        let text = "\u{feff}1\n00:00:01,000 --> 00:00:02,000\n가";
        let utf16: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(shift(&utf16, 1., 0.), text.as_bytes());
    }

    #[test]
    fn rejects_files_without_cues() {
        for bytes in
            [&b""[..], b"hello --> world", b"-->", b"Dialogue: 0", b"1:2 --> 3:4", b"\xff\xfe\x00"]
        {
            assert!(Subtitles::parse(bytes.to_vec()).is_err());
        }
        let huge = b"99999999999999999:00:00,000 --> 00:00:01,000\n";
        assert!(Subtitles::parse(huge.to_vec()).is_err());
    }
}
