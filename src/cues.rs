//! Finds and rewrites cue times in SRT, WebVTT, ASS/SSA and SMI files. Everything else, including the
//! text encoding, is copied byte for byte.
use std::ops::Range;

pub struct Subtitles {
    bytes: Vec<u8>,
    times: Vec<Time>,
    /// Start and end of each cue in milliseconds.
    cues: Vec<(i64, i64)>,
    /// Whether every time also ends the cue before it, as in SMI.
    chained: bool,
}

struct Time {
    at: Range<usize>,
    ms: i64,
    /// Start of the cue that this time belongs to.
    start: i64,
}

impl Subtitles {
    pub fn parse(bytes: Vec<u8>) -> Result<Self, String> {
        let bytes = utf8(bytes);
        let (mut times, mut cues) = (Vec::new(), Vec::new());
        let mut begin = 0;
        for line in bytes.split_inclusive(|&b| b == b'\n') {
            if let Some([(from, start), (to, end)]) = cue(line) {
                let time = |at: Range<usize>, ms| Time { at: shifted(at, begin), ms, start };
                times.extend([time(from, start), time(to, end)]);
                cues.push((start, end));
            }
            begin += line.len();
        }
        let chained = cues.is_empty();
        if chained {
            (times, cues) = smi(&bytes);
        }
        if cues.is_empty() {
            return Err("no cues found, expected SRT, VTT, ASS or SMI".into());
        }
        Ok(Self { bytes, times, cues, chained })
    }

    /// Start and end of each cue in seconds.
    pub fn spans(&self) -> Vec<(f64, f64)> {
        self.cues.iter().map(|c| (c.0 as f64 / 1000., c.1 as f64 / 1000.)).collect()
    }

    /// Moves every time `t` to `t * ratio + offset` seconds, but not before zero. `offsets` holds
    /// the start from which each offset applies, in order. Cues without one stay in the file but
    /// last a millisecond, as players show empty ones until the next.
    pub fn retimed(&self, ratio: f64, offsets: &[(f64, Option<f64>)]) -> Vec<u8> {
        let mut moved: Vec<_> =
            (0..self.times.len()).map(|i| self.moved(i, ratio, offsets)).collect();
        if self.chained {
            // A time that falls behind the next would cut that cue short.
            for i in (1..moved.len()).rev() {
                if self.times[i - 1].ms <= self.times[i].ms {
                    moved[i - 1] = moved[i - 1].min(moved[i]);
                }
            }
        }
        let mut out = Vec::with_capacity(self.bytes.len() + 16);
        let mut copied = 0;
        for (time, ms) in self.times.iter().zip(moved) {
            let old = &self.bytes[time.at.clone()];
            out.extend_from_slice(&self.bytes[copied..time.at.start]);
            out.extend_from_slice(format(ms, old).as_bytes());
            copied = time.at.end;
        }
        out.extend_from_slice(&self.bytes[copied..]);
        out
    }

    fn moved(&self, i: usize, ratio: f64, offsets: &[(f64, Option<f64>)]) -> i64 {
        let time = &self.times[i];
        // The end of a cue moves with its start.
        let start = time.start as f64 / 1000.;
        let part = offsets.partition_point(|o| o.0 <= start).max(1) - 1;
        let ms = match (offsets[part].1, offsets.get(part + 1)) {
            (Some(offset), _) => time.ms as f64 * ratio + offset * 1000.,
            (None, Some((from, offset))) => {
                // Chained cues are over before the next one, so that players cannot join them.
                let after = if self.chained { -1. } else { (i % 2) as f64 };
                (from * ratio + offset.unwrap_or(0.)) * 1000. + after
            }
            (None, None) => time.ms as f64 * ratio,
        };
        ms.round().max(0.) as i64
    }
}

fn shifted(range: Range<usize>, by: usize) -> Range<usize> {
    range.start + by..range.end + by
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

/// The times and cues of an SMI file. A cue lasts until the next `<SYNC Start=milliseconds>`, which
/// is often blank, unless it has an `End` of its own.
fn smi(bytes: &[u8]) -> (Vec<Time>, Vec<(i64, i64)>) {
    let tags: Vec<_> = (0..bytes.len()).filter(|&i| starts_with(&bytes[i..], b"<sync")).collect();
    let mut syncs = Vec::new();
    for (i, &tag) in tags.iter().enumerate() {
        let sync = &bytes[tag..tags.get(i + 1).copied().unwrap_or(bytes.len())];
        let close = sync[1..].iter().position(|b| matches!(b, b'<' | b'>'));
        let (head, text) = sync.split_at(close.map_or(sync.len(), |i| i + 1));
        if let Some((at, start)) = attribute(head, b"start") {
            let end = attribute(head, b"end").map(|(at, end)| (shifted(at, tag), end));
            let text = text.strip_prefix(b">").unwrap_or(text);
            syncs.push((shifted(at, tag), start, end, is_blank(text)));
        }
    }
    let (mut times, mut cues) = (Vec::new(), Vec::new());
    let mut shown = 0;
    for (i, (at, ms, end, blank)) in syncs.iter().enumerate() {
        // A blank belongs to the cue it ends.
        if !blank || *ms < shown {
            shown = *ms;
        }
        times.push(Time { at: at.clone(), ms: *ms, start: shown });
        if let Some((at, end)) = end {
            times.push(Time { at: at.clone(), ms: *end, start: shown });
        }
        if !blank {
            // Cues in several languages may start at once.
            let next = || syncs[i + 1..].iter().map(|s| s.1).find(|next| next > ms);
            cues.push((*ms, end.as_ref().map(|e| e.1).or_else(next).unwrap_or(*ms)));
        }
    }
    (times, cues)
}

fn starts_with(text: &[u8], lowercase: &[u8]) -> bool {
    text.get(..lowercase.len()).is_some_and(|t| t.eq_ignore_ascii_case(lowercase))
}

/// The number in ` name="number"`, with or without quotes, and its position in the tag.
fn attribute(tag: &[u8], name: &[u8]) -> Option<(Range<usize>, i64)> {
    let found = (1..tag.len())
        .find(|&i| tag[i - 1].is_ascii_whitespace() && starts_with(&tag[i..], name))?;
    let value = found + name.len();
    let skipped = |b: &u8| b.is_ascii_whitespace() || matches!(b, b'=' | b'"' | b'\'');
    let start = value + tag[value..].iter().take_while(|b| skipped(b)).count();
    let end = start + tag[start..].iter().take_while(|b| b.is_ascii_digit()).count();
    Some((start..end, std::str::from_utf8(&tag[start..end]).ok()?.parse().ok()?))
}

/// Whether nothing but tags and spaces is left to show.
fn is_blank(text: &[u8]) -> bool {
    let mut in_tag = false;
    let shown = text.iter().copied().filter(|b| {
        let tag = in_tag || *b == b'<';
        in_tag = tag && *b != b'>';
        !tag && !b.is_ascii_whitespace()
    });
    let shown = String::from_utf8_lossy(&shown.collect::<Vec<_>>()).to_ascii_lowercase();
    shown.replace("&nbsp", "").chars().all(|c| c == ';')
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

/// Writes `ms` with the separators and digit counts of `like`, if it has any.
fn format(ms: i64, like: &[u8]) -> String {
    let Some(mark) = like.iter().position(|b| matches!(b, b'.' | b',')) else {
        return ms.to_string();
    };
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
    fn smi_cues_last_until_the_next_sync() {
        // CP949 text, a comment in the header, two cues on a line and each way to end a cue.
        let smi = b"<SAMI><!-- P {} -->\r\n<SYNC Start=0><P Class=KRCC>&nbsp;\r\n\
            <SYNC Start=1000><P Class=KRCC>\xb0\xa1 start=7<br>\r\n<SYNC Start=2000><P Class=KRCC>&nbsp;\r\n\
            <sync start=\"3000\"><p>a</p></sync><sync start=\"4000\"><p>&NBSP</p></sync>\n\
            <Sync Start = 5000 End='6000' >b<SYNC START=9000><P>c</BODY></SAMI>";
        let expected = b"<SAMI><!-- P {} -->\r\n<SYNC Start=500><P Class=KRCC>&nbsp;\r\n\
            <SYNC Start=1500><P Class=KRCC>\xb0\xa1 start=7<br>\r\n<SYNC Start=2500><P Class=KRCC>&nbsp;\r\n\
            <sync start=\"3500\"><p>a</p></sync><sync start=\"4500\"><p>&NBSP</p></sync>\n\
            <Sync Start = 5500 End='6500' >b<SYNC START=9500><P>c</BODY></SAMI>";
        assert_eq!(shift(smi, 1., 0.), smi);
        assert_eq!(shift(smi, 1., 0.5), expected);
        let spans = Subtitles::parse(smi.to_vec()).unwrap().spans();
        assert_eq!(spans, [(1., 2.), (3., 4.), (5., 6.), (9., 9.)]);
    }

    #[test]
    fn smi_languages_share_or_repeat_the_times() {
        let smi =
            b"<SYNC Start=1000>a<SYNC Start=1000>A<SYNC Start=2000>&nbsp;<SYNC Start=2000>&nbsp;\
            <SYNC Start=0>&nbsp;<SYNC Start=1000>x<SYNC Start=2000>&nbsp;";
        let spans = Subtitles::parse(smi.to_vec()).unwrap().spans();
        assert_eq!(spans, [(1., 2.), (1., 2.), (1., 2.)]);
    }

    #[test]
    fn smi_cues_never_clear_later_ones() {
        let moved = |smi: &[u8], offsets: &[(f64, Option<f64>)]| {
            let moved = Subtitles::parse(smi.to_vec()).unwrap().retimed(1., offsets);
            String::from_utf8(moved).unwrap()
        };
        let smi = b"<SYNC Start=1000>a<SYNC Start=4500>&nbsp;<SYNC Start=5000>gone<SYNC Start=9000>&nbsp;\
            <SYNC Start=10000>b<SYNC Start=11000>&nbsp;";
        assert_eq!(
            moved(smi, &[(0., Some(0.)), (5., None), (10., Some(-6.))]),
            "<SYNC Start=1000>a<SYNC Start=3999>&nbsp;<SYNC Start=3999>gone<SYNC Start=3999>&nbsp;\
            <SYNC Start=4000>b<SYNC Start=5000>&nbsp;"
        );
        // The text of the first cue ends with its own scene, not with the next.
        assert_eq!(
            moved(smi, &[(0., Some(0.)), (5., Some(20.))]),
            "<SYNC Start=1000>a<SYNC Start=4500>&nbsp;<SYNC Start=25000>gone<SYNC Start=29000>&nbsp;\
            <SYNC Start=30000>b<SYNC Start=31000>&nbsp;"
        );
    }

    #[test]
    fn rejects_files_without_cues() {
        for bytes in [
            &b""[..],
            b"hello --> world",
            b"-->",
            b"Dialogue: 0",
            b"1:2 --> 3:4",
            b"\xff\xfe\x00",
            b"<SYNC",
            b"<SYNC Start=>a",
            b"<SYNC Start=1000>&nbsp;",
        ] {
            assert!(Subtitles::parse(bytes.to_vec()).is_err());
        }
        let huge = b"99999999999999999:00:00,000 --> 00:00:01,000\n";
        assert!(Subtitles::parse(huge.to_vec()).is_err());
    }
}
