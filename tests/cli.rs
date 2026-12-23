//! Runs the program on real speech and on a folder of files.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const AUDIO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/tears-of-steel.m4a");
/// The same sound as Opus.
const OPUS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/tears-of-steel.webm");
const SUBTITLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/tears-of-steel.srt");

/// A new empty folder for one test.
fn folder(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

/// Runs the program where it cannot find FFmpeg.
fn run(args: &[&dyn AsRef<Path>]) -> Output {
    let args = args.iter().map(|a| a.as_ref());
    Command::new(env!("CARGO_BIN_EXE_resubsync")).args(args).env("PATH", "").output().unwrap()
}

/// Start of every cue in seconds.
fn starts(path: &Path) -> Vec<f64> {
    let text = fs::read_to_string(path).unwrap();
    let lines = text.lines().filter_map(|line| line.split_once(" --> "));
    let seconds = |stamp: &str| {
        stamp.replace(',', ".").split(':').fold(0., |sum, p| sum * 60. + p.parse::<f64>().unwrap())
    };
    lines.map(|(start, _)| seconds(start)).collect()
}

/// Writes the published subtitle `delay` seconds late.
fn write_late(path: &Path, delay: f64) {
    write_moved(path, |start| start + delay);
}

/// Writes the published subtitle with every start changed by `moved`.
fn write_moved(path: &Path, moved: impl Fn(f64) -> f64) {
    let stamp = |s: f64| {
        let ms = (s * 1000.).round() as u64;
        format!("{:02}:{:02}:{:02},{:03}", ms / 3600000, ms / 60000 % 60, ms / 1000 % 60, ms % 1000)
    };
    let cue = |(i, s): (usize, f64)| {
        format!("{}\n{} --> {}\nLine\n\n", i + 1, stamp(moved(s)), stamp(moved(s) + 2.))
    };
    let text: String = starts(Path::new(SUBTITLE)).into_iter().enumerate().map(cue).collect();
    fs::write(path, text).unwrap();
}

fn assert_in_sync(path: &Path) {
    let truth = starts(Path::new(SUBTITLE));
    let fixed = starts(path);
    assert_eq!(fixed.len(), truth.len());
    for (a, b) in fixed.iter().zip(&truth) {
        assert!((a - b).abs() < 0.3, "{a} {b}");
    }
}

#[test]
fn syncs_to_speech() {
    let folder = folder("speech");
    let (late, fixed) = (folder.join("late.srt"), folder.join("fixed.srt"));
    write_late(&late, 7.3);
    for video in [AUDIO, OPUS] {
        let output = run(&[&video, &late, &"-o", &fixed]);
        assert!(output.status.success(), "{output:?}");
        assert_in_sync(&fixed);
        fs::remove_file(&fixed).unwrap();
    }
}

#[test]
fn syncs_smi_to_speech() {
    let folder = folder("smi");
    let (late, fixed) = (folder.join("late.smi"), folder.join("late.synced.smi"));
    let sync = |s: &f64| {
        let ms = (s * 1000.).round() as u64 + 7300;
        format!(
            "<SYNC Start={ms}><P Class=KRCC>Line<SYNC Start={}><P Class=KRCC>&nbsp;\n",
            ms + 1900
        )
    };
    let truth = starts(Path::new(SUBTITLE));
    fs::write(&late, truth.iter().map(sync).collect::<String>()).unwrap();
    let output = run(&[&AUDIO, &late]);
    assert!(output.status.success(), "{output:?}");
    let text = fs::read_to_string(&fixed).unwrap();
    let times = text.lines().map(|line| line[12..line.find('>').unwrap()].parse::<f64>().unwrap());
    assert_eq!(times.clone().count(), truth.len());
    for (a, b) in times.zip(&truth) {
        assert!((a / 1000. - b).abs() < 0.3, "{a} {b}");
    }
}

#[test]
fn follows_a_scene_missing_from_the_subtitle() {
    let folder = folder("cut");
    let (cut, fixed) = (folder.join("cut.srt"), folder.join("fixed.srt"));
    // Nobody speaks from 4:08 to 4:52, so 40 seconds can go.
    write_moved(&cut, |start| if start < 250. { start } else { start - 40. });
    let output = run(&[&SUBTITLE, &cut, &"-o", &fixed]);
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains(" s from 0:04:5"), "{output:?}");
    assert_in_sync(&fixed);
}

#[test]
fn refuses_what_it_cannot_match() {
    let folder = folder("refuses");
    let other = folder.join("other.srt");
    let cue = |i: u32| {
        let s = i * 7 + i * i % 5;
        format!("{i}\n00:{:02}:{:02},000 --> 00:{0:02}:{1:02},900\nLine\n\n", s / 60, s % 60)
    };
    fs::write(&other, (1..70).map(cue).collect::<String>()).unwrap();
    let output = run(&[&AUDIO, &other]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("no reliable match"));
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
}

#[test]
fn syncs_to_another_subtitle_in_place_and_keeps_the_first_original() {
    let folder = folder("in-place");
    let (late, backup) = (folder.join("late.srt"), folder.join("late.srt.bak"));
    write_late(&late, 12.);
    let original = fs::read(&late).unwrap();

    let output = run(&[&"--dry-run", &"--in-place", &SUBTITLE, &late]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(fs::read(&late).unwrap(), original);
    assert!(!backup.exists());

    assert!(run(&[&"--in-place", &SUBTITLE, &late]).status.success());
    assert_in_sync(&late);
    assert_eq!(fs::read(&backup).unwrap(), original);

    write_late(&late, 3.);
    assert!(run(&[&"--in-place", &SUBTITLE, &late]).status.success());
    assert_in_sync(&late);
    assert_eq!(fs::read(&backup).unwrap(), original);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
}

#[test]
fn syncs_a_folder_and_reports_failures() {
    let folder = folder("library");
    let season = folder.join("Show/Season 1");
    fs::create_dir_all(&season).unwrap();
    // Named like a video, as the content decides how it is read.
    fs::copy(AUDIO, season.join("Show.S01E01.1080p.mp4")).unwrap();
    fs::write(season.join("Show.S01E02.1080p.mp4"), "damaged").unwrap();
    write_late(&season.join("show 1x01 english.srt"), 7.3);
    write_late(&season.join("show 1x02 english.srt"), 7.3);

    let output = run(&[&folder]);

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_in_sync(&season.join("show 1x01 english.synced.srt"));
    assert!(!season.join("show 1x02 english.synced.srt").exists());
    assert!(String::from_utf8_lossy(&output.stderr).contains("1x02"));
}

#[test]
fn rejects_wrong_usage() {
    let nothing = folder("empty");
    let cases: [&[&dyn AsRef<Path>]; 6] = [
        &[],
        &[&AUDIO],
        &[&"--unknown", &AUDIO, &SUBTITLE],
        &[&"--max-offset", &"NaN", &AUDIO, &SUBTITLE],
        &[&AUDIO, &SUBTITLE, &SUBTITLE, &"-o", &"x.srt"],
        &[&nothing],
    ];
    for case in cases {
        let output = run(case);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
    }
    assert!(run(&[&"--help"]).status.success());
}
