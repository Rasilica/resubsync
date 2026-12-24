//! The functions that `web/engine.js` calls. Whatever is not a number goes in and out through one
//! buffer. A call that returns false leaves its error message there.
use crate::{
    align::{self, Fit},
    cues::Subtitles,
    pairs,
    speech::{Run, Source, Speech},
};
use std::{
    cell::RefCell,
    io::{self, Read, Seek, SeekFrom},
    path::PathBuf,
};
use symphonia::core::io::MediaSource;

#[link(wasm_import_module = "page")]
unsafe extern "C" {
    /// Copies up to `length` bytes of the video at `offset` to `to` and returns their number.
    fn read(offset: f64, to: *mut u8, length: usize) -> usize;
}

/// The video that the user picked.
struct Video {
    at: u64,
    size: u64,
}

impl Read for Video {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        // SAFETY: the page writes no more than `length` bytes.
        let count = unsafe { read(self.at as f64, to.as_mut_ptr(), to.len()) };
        self.at += count as u64;
        Ok(count)
    }
}

impl Seek for Video {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.size.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };
        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

impl MediaSource for Video {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.size)
    }
}

#[derive(Default)]
struct State {
    buffer: Vec<u8>,
    source: Option<Source>,
    speech: Option<Speech>,
    subtitles: Option<Subtitles>,
    fit: Option<Fit>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// Replaces the buffer by the result of `work`, which receives what the page has put there.
fn call(work: impl FnOnce(&mut State, Vec<u8>) -> Result<Vec<u8>, String>) -> bool {
    STATE.with_borrow_mut(|state| {
        let input = std::mem::take(&mut state.buffer);
        let result = work(state, input);
        let is_ok = result.is_ok();
        state.buffer = result.unwrap_or_else(String::into_bytes);
        is_ok
    })
}

/// Makes room for `length` bytes of input.
#[unsafe(no_mangle)]
extern "C" fn room(length: usize) -> *mut u8 {
    STATE.with_borrow_mut(|state| {
        state.buffer = vec![0; length];
        state.buffer.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
extern "C" fn output() -> *const u8 {
    STATE.with_borrow(|state| state.buffer.as_ptr())
}

#[unsafe(no_mangle)]
extern "C" fn output_length() -> usize {
    STATE.with_borrow(|state| state.buffer.len())
}

/// Takes the paths of videos and those of subtitles, all ended by a zero byte, and with an empty one
/// in between. Returns the index of the video for each subtitle as an `i32`, or -1.
#[unsafe(no_mangle)]
extern "C" fn pair() -> bool {
    call(|_, input| {
        let input = String::from_utf8_lossy(&input);
        let paths = |list: &str| list.split_terminator('\0').map(PathBuf::from).collect::<Vec<_>>();
        let (videos, subtitles) = input.split_once("\0\0").ok_or("nothing to pair")?;
        let videos = paths(videos);
        let index = |path: &PathBuf| pairs::choose(path, &videos).map_or(-1, |i| i as i32);
        Ok(paths(subtitles).iter().map(index).flat_map(i32::to_le_bytes).collect())
    })
}

/// Takes the extension of a video of `size` bytes and returns its seconds as an `f64`, followed by
/// the start and end of each cue of a subtitle inside.
#[unsafe(no_mangle)]
extern "C" fn open(size: f64) -> bool {
    call(|state, extension| {
        let video = || Ok(Box::new(Video { at: 0, size: size as u64 }) as Box<dyn MediaSource>);
        let source = Source::new(&video, &String::from_utf8_lossy(&extension))?;
        let source = state.source.insert(source);
        let cues = source.subtitle().into_iter().flat_map(|c| [c.0, c.1]);
        Ok([source.seconds].into_iter().chain(cues).flat_map(f64::to_le_bytes).collect())
    })
}

/// Returns the runs of a window as `f32`: the first step, the number of scores and the scores.
#[unsafe(no_mangle)]
extern "C" fn listen(window: usize) -> bool {
    call(|state, _| {
        let runs = state.source.as_mut().ok_or("no video")?.window(window);
        // Steps stay far below 2^24, up to which `f32` is exact.
        let values = runs.iter().flat_map(|run| {
            [run.first as f32, run.scores.len() as f32].into_iter().chain(run.scores.clone())
        });
        Ok(values.flat_map(f32::to_le_bytes).collect())
    })
}

/// Begins a video of `seconds` and takes the cues that [`open`] returned.
#[unsafe(no_mangle)]
extern "C" fn begin(seconds: f64) -> bool {
    call(|state, input| {
        let cues = input.as_chunks::<16>().0.iter().map(|b| {
            let [start, end] = [0, 8].map(|i| f64::from_le_bytes(b[i..i + 8].try_into().unwrap()));
            (start, end)
        });
        state.speech = Some(Speech::unread(seconds, &cues.collect::<Vec<_>>())?);
        Ok(Vec::new())
    })
}

/// Returns the windows to listen to next as `u32`.
#[unsafe(no_mangle)]
extern "C" fn next_pass() -> bool {
    call(|state, _| {
        let windows = state.speech.as_mut().ok_or("no video")?.next_pass();
        Ok(windows.iter().flat_map(|&w| (w as u32).to_le_bytes()).collect())
    })
}

/// Takes what [`listen`] returned for each window of the pass, one after the other.
#[unsafe(no_mangle)]
extern "C" fn learn() -> bool {
    call(|state, input| {
        let mut values = input.as_chunks::<4>().0.iter().map(|&b| f32::from_le_bytes(b));
        let mut runs = Vec::new();
        while let (Some(first), Some(count)) = (values.next(), values.next()) {
            let scores = values.by_ref().take(count as usize).collect();
            runs.push(Run { first: first as usize, scores });
        }
        state.speech.as_mut().ok_or("no video")?.learn(runs)?;
        Ok(Vec::new())
    })
}

/// Takes a subtitle file and returns the start and end of each cue in seconds as `f64`.
#[unsafe(no_mangle)]
extern "C" fn subtitle() -> bool {
    call(|state, input| {
        let spans = state.subtitles.insert(Subtitles::parse(input)?).spans();
        Ok(spans.iter().flat_map(|s| [s.0, s.1]).flat_map(f64::to_le_bytes).collect())
    })
}

/// Returns the match as JSON, or nothing while it takes another pass to tell.
#[unsafe(no_mangle)]
extern "C" fn decide() -> bool {
    call(|state, _| {
        let speech = state.speech.as_ref().ok_or("no video")?;
        let spans = state.subtitles.as_ref().ok_or("no subtitle")?.spans();
        let Some(fit) = align::decide(speech, &spans, align::MAX_OFFSET) else {
            return Ok(Vec::new());
        };
        let fit = state.fit.insert(fit?);
        let list = |items: Vec<String>| items.join(",");
        let offsets = fit.offsets.iter().map(|&(start, offset)| {
            format!("[{start},{}]", offset.map_or("null".into(), |o| o.to_string()))
        });
        let doubts = fit.doubts.iter().map(|d| format!("[{},{}]", d.0, d.1));
        let json = format!(
            r#"{{"inSync":{},"bySubtitle":{},"ratio":{},"offsets":[{}],"doubts":[{}]}}"#,
            fit.is_in_sync(),
            fit.by_subtitle,
            fit.ratio,
            list(offsets.collect()),
            list(doubts.collect()),
        );
        Ok(json.into_bytes())
    })
}

/// Returns the subtitle file with the times of the last match.
#[unsafe(no_mangle)]
extern "C" fn rewrite() -> bool {
    call(|state, _| {
        let fit = state.fit.as_ref().ok_or("no match")?;
        Ok(state.subtitles.as_ref().ok_or("no subtitle")?.retimed(fit.ratio, &fit.offsets))
    })
}
