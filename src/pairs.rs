//! Matches subtitle files to the videos beside them.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

const VIDEOS: [&str; 14] = [
    "mkv", "mp4", "m4v", "mov", "webm", "avi", "ts", "m2ts", "mts", "tp", "mpg", "mpeg", "vob",
    "wmv",
];
const SUBTITLES: [&str; 6] = ["srt", "vtt", "ass", "ssa", "smi", "sami"];
/// Marks files this program wrote, which are never inputs.
pub const SYNCED: &str = "synced";

pub fn is_subtitle(path: &Path) -> bool {
    has_extension(path, &SUBTITLES)
}

fn has_extension(path: &Path, known: &[&str]) -> bool {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
    known.iter().any(|k| k.eq_ignore_ascii_case(extension))
}

/// Every video below `folder` that has subtitles, with those subtitles.
pub fn find(folder: &Path) -> io::Result<BTreeMap<PathBuf, Vec<PathBuf>>> {
    let (mut videos, mut subtitles) = (Vec::new(), Vec::new());
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        if name(&path).starts_with('.') {
            continue;
        }
        // Links are not followed, so a loop cannot trap the search.
        if entry.file_type()?.is_dir() {
            // One locked folder must not stop the rest of a library.
            match find(&path) {
                Ok(mut inner) => found.append(&mut inner),
                Err(e) => eprintln!("{}: {e}", path.display()),
            }
        } else if has_extension(&path, &VIDEOS) {
            videos.push(path);
        } else if is_subtitle(&path) && !stem(&path).ends_with(&format!(".{SYNCED}")) {
            subtitles.push(path);
        }
    }
    subtitles.sort();
    for subtitle in subtitles {
        if let Some(video) = owner(&subtitle, &videos) {
            found.entry(video.clone()).or_insert_with(Vec::new).push(subtitle);
        }
    }
    Ok(found)
}

/// Which of the videos a subtitle belongs to. Those in its own folder come first.
pub fn choose(subtitle: &Path, videos: &[PathBuf]) -> Option<usize> {
    let is_near = |v: &&PathBuf| v.parent() == subtitle.parent();
    let near: Vec<_> = videos.iter().filter(is_near).cloned().collect();
    let found = owner(subtitle, if near.is_empty() { videos } else { &near })?;
    videos.iter().position(|v| v == found)
}

/// The video whose name the subtitle extends, else the one with the same episode number, else the
/// only video in the folder.
fn owner<'a>(subtitle: &Path, videos: &'a [PathBuf]) -> Option<&'a PathBuf> {
    let own = stem(subtitle);
    let extends = |video: &&PathBuf| {
        let rest = own.strip_prefix(&stem(video));
        rest.is_some_and(|r| r.is_empty() || r.starts_with(['.', '-', '_', ' ']))
    };
    if let Some(video) = videos.iter().filter(extends).max_by_key(|v| stem(v).len()) {
        return Some(video);
    }
    let only = |is_right: &dyn Fn(&str) -> bool| {
        let mut right = videos.iter().filter(|v| is_right(&stem(v)));
        right.next().filter(|_| right.next().is_none())
    };
    if let Some(number) = episode(&own) {
        return only(&|video| episode(video) == Some(number));
    }
    if videos.len() == 1 {
        return videos.first();
    }
    let own = numbers(&own);
    let shared = || only(&|video| !own.is_empty() && numbers(video).is_superset(&own));
    only(&|video| !own.is_empty() && numbers(video) == own).or_else(shared)
}

/// The numbers that could count episodes in names like `Show - 02 [1080p]` or `2화`.
fn numbers(name: &str) -> BTreeSet<u32> {
    let words = name.split(|c: char| !c.is_alphanumeric());
    let words =
        words.map(|word| word.trim_start_matches("ep").trim_end_matches(['화', '회', '話']));
    let numbers = words.filter(|word| word.len() <= 3).filter_map(|word| word.parse().ok());
    numbers.chain(episode(name).map(|e| e.1)).collect()
}

fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// Season and episode from names like `Show S01E02` or `show 1x02`.
fn episode(name: &str) -> Option<(u32, u32)> {
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    name.char_indices().find_map(|(at, c)| {
        let before = name[..at].chars().next_back();
        if before.is_some_and(char::is_alphanumeric) {
            return None;
        }
        let (season, separator) = match c {
            's' => (&name[at + 1..], 'e'),
            '0'..='9' => (&name[at..], 'x'),
            _ => return None,
        };
        let length = digits(season);
        let episode = season[length..].strip_prefix(separator)?;
        let count = digits(episode);
        // Longer numbers are picture sizes such as 1920x1080.
        if !(1..=3).contains(&length) || !(1..=3).contains(&count) {
            return None;
        }
        Some((season[..length].parse().ok()?, episode[..count].parse().ok()?))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn match_up(subtitle: &str, videos: &[&str]) -> Option<String> {
        let videos: Vec<_> = videos.iter().map(PathBuf::from).collect();
        owner(Path::new(subtitle), &videos).map(|v| name(v))
    }

    #[test]
    fn prefers_the_longest_matching_name() {
        let videos = ["Up.mkv", "Up 2.mkv", "Upside.mkv"];
        assert_eq!(match_up("Up.en.srt", &videos).unwrap(), "Up.mkv");
        assert_eq!(match_up("up 2.srt", &videos).unwrap(), "Up 2.mkv");
        assert_eq!(match_up("Down.srt", &videos), None);
    }

    #[test]
    fn falls_back_to_episode_numbers() {
        let videos = ["Show.S01E01.1080p.mkv", "Show.S01E02.1080p.mkv"];
        assert_eq!(match_up("show 1x02 [web].srt", &videos).unwrap(), videos[1]);
        assert_eq!(match_up("show s1e3.srt", &videos), None);
        assert_eq!(match_up("s01e01.srt", &["a.s01e01.mkv", "b.s01e01.mkv"]), None);
    }

    #[test]
    fn falls_back_to_lone_numbers() {
        let videos = [
            "[Sub] Show 2 - 01 (AAC 5.1).mkv",
            "[Sub] Show 2 - 11 (AAC 5.1).mkv",
            "Show 2.S01E03.mkv",
        ];
        assert_eq!(match_up("show 2 - 11.smi", &videos).unwrap(), videos[1]);
        assert_eq!(match_up("쇼 11화.smi", &videos).unwrap(), videos[1]);
        assert_eq!(match_up("03.smi", &videos).unwrap(), videos[2]);
        assert_eq!(match_up("show 2.smi", &videos), None);
        assert_eq!(match_up("show.smi", &videos), None);
        assert_eq!(match_up("04.smi", &videos), None);
    }

    #[test]
    fn prefers_videos_of_the_same_folder() {
        let videos = ["a/1.mkv", "a/2.mkv", "b/1.mkv", "b/2.mkv"].map(PathBuf::from);
        assert_eq!(choose(Path::new("b/1.srt"), &videos), Some(2));
        assert_eq!(choose(Path::new("a/2.en.srt"), &videos), Some(1));
        assert_eq!(choose(Path::new("c/2.srt"), &videos[..2]), Some(1));
        assert_eq!(choose(Path::new("b/3.srt"), &videos), None);
    }

    #[test]
    fn a_lone_video_takes_every_unnumbered_subtitle() {
        assert_eq!(match_up("2_English.srt", &["Film (1963).mkv"]).unwrap(), "Film (1963).mkv");
        assert_eq!(match_up("s02e05.srt", &["Show S01E01.mkv"]), None);
    }

    #[test]
    fn reads_episode_numbers() {
        assert_eq!(episode("show s10e007 x"), Some((10, 7)));
        assert_eq!(episode("영화 2x03"), Some((2, 3)));
        for name in ["1920x1080", "news5e4", "s01", "", "x264-3x"] {
            assert_eq!(episode(name), None, "{name}");
        }
    }
}
