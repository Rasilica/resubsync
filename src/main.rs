mod align;
mod cues;
mod pairs;
mod speech;
mod split;

use align::Fit;
use cues::Subtitles;
use speech::Speech;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

const USAGE: &str = "\
Snap out-of-sync subtitles to the speech in a video.

usage: resubsync [options] VIDEO SUBTITLE...
       resubsync [options] FOLDER...

A subtitle that is already in sync can stand in for VIDEO. In a FOLDER, each subtitle
is matched to the video with the same name or episode number.

  -o FILE           write here instead of NAME.synced.srt (one subtitle only)
  --in-place        replace the subtitle and keep the original as NAME.srt.bak
  --dry-run         report without writing
  --max-offset SEC  largest shift to consider (default 600)
  -h, --help        show this help
  -V, --version     show the version";

/// Below this the best shift does not stand out from chance.
const MIN_CONFIDENCE: f64 = 7.;
/// From here on, reading more of the video would not change the result.
const ENOUGH_CONFIDENCE: f64 = 10.;
/// Smaller corrections, in seconds, are within the accuracy of the method.
const TOLERANCE: f64 = 0.25;

struct Options {
    output: Option<PathBuf>,
    in_place: bool,
    dry_run: bool,
    max_offset: f64,
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("resubsync {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let (options, jobs) = match parse(args).and_then(|(options, paths)| {
        let jobs = jobs(paths)?;
        let count: usize = jobs.iter().map(|job| job.1.len()).sum();
        if options.output.is_some() && count != 1 {
            return Err("-o needs exactly one subtitle".into());
        }
        Ok((options, jobs))
    }) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("resubsync: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let mut failed = false;
    for (video, subtitles) in jobs {
        let mut speech = reference(&video);
        for path in subtitles {
            let result = speech.as_mut().map_err(|e| e.clone());
            match result.and_then(|speech| sync(speech, &path, &options)) {
                Ok(report) => println!("{}: {report}", path.display()),
                Err(reason) => {
                    failed = true;
                    eprintln!("{}: {reason}", path.display());
                }
            }
        }
    }
    ExitCode::from(u8::from(failed))
}

fn parse(args: Vec<String>) -> Result<(Options, Vec<PathBuf>), String> {
    let mut options = Options { output: None, in_place: false, dry_run: false, max_offset: 600. };
    let mut paths = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "-o" => options.output = Some(value()?.into()),
            "--in-place" => options.in_place = true,
            "--dry-run" => options.dry_run = true,
            "--max-offset" => {
                let seconds = value()?.parse().ok().filter(|s| (1. ..=36000.).contains(s));
                options.max_offset = seconds.ok_or("--max-offset takes 1 to 36000 seconds")?;
            }
            _ if arg.starts_with('-') => return Err(format!("unknown option {arg}")),
            _ => paths.push(arg.into()),
        }
    }
    if options.in_place && options.output.is_some() {
        return Err("-o and --in-place exclude each other".into());
    }
    Ok((options, paths))
}

type Job = (PathBuf, Vec<PathBuf>);

fn jobs(paths: Vec<PathBuf>) -> Result<Vec<Job>, String> {
    let Some((first, rest)) = paths.split_first() else {
        return Err("nothing to do".into());
    };
    if !first.is_dir() {
        if rest.is_empty() {
            return Err("no subtitle given".into());
        }
        return Ok(vec![(first.clone(), rest.to_vec())]);
    }
    let mut jobs = Vec::new();
    for folder in &paths {
        let found = pairs::find(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        jobs.extend(found);
    }
    if jobs.is_empty() {
        return Err("no subtitle matches a video in this folder".into());
    }
    Ok(jobs)
}

/// The speech signal of a video, or of a subtitle that is in sync with it.
fn reference(path: &Path) -> Result<Speech, String> {
    if !pairs::is_subtitle(path) {
        return Speech::open(path).map_err(|e| format!("{}: {e}", path.display()));
    }
    let spans = load(path).map_err(|e| format!("{}: {e}", path.display()))?.spans();
    let last = spans.iter().map(|s| s.1).fold(0., f64::max);
    Ok(Speech::known(align::signal(&spans, 1., (last / align::STEP) as usize + 1)))
}

fn load(path: &Path) -> Result<Subtitles, String> {
    Subtitles::parse(fs::read(path).map_err(|e| e.to_string())?)
}

fn sync(speech: &mut Speech, path: &Path, options: &Options) -> Result<String, String> {
    let subtitles = load(path)?;
    let spans = subtitles.spans();
    let fit = loop {
        let fit = align::fit(&speech.scores, &spans, options.max_offset, speech.has_more());
        // Locating a cut takes all of the audio.
        let enough = |f: &Fit| f.confidence >= ENOUGH_CONFIDENCE && f.offsets.len() == 1;
        if fit.as_ref().is_some_and(enough) || !speech.has_more() {
            break fit.filter(|f| f.confidence >= MIN_CONFIDENCE);
        }
        speech.read_more()?;
    };
    let fit = fit.ok_or("no reliable match, left unchanged")?;
    let in_sync =
        fit.ratio == 1. && fit.offsets.iter().all(|o| o.1.is_some_and(|s| s.abs() < TOLERANCE));
    let clock = |t: f64| {
        let t = t.max(0.) as u64;
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    };
    let check = |d: &(f64, f64)| format!(", check {} to {}", clock(d.0), clock(d.1));
    let checks: String = fit.doubts.iter().map(check).collect();
    if in_sync && options.output.is_none() {
        return Ok(format!("already in sync{checks}"));
    }
    let mut report = String::from("shifted");
    for (i, &(start, offset)) in fit.offsets.iter().enumerate() {
        let end = fit.offsets.get(i + 1).map_or(f64::INFINITY, |o| o.0);
        let Some(offset) = offset else {
            let lines = spans.iter().filter(|s| (start..end).contains(&s.0)).count();
            report += &format!(", {lines} lines of a missing scene hidden");
            continue;
        };
        // Avoids "-0.00".
        report += &format!("{} {:+.2} s", if i == 0 { "" } else { "," }, offset + 0.);
        if i > 0 {
            report += &format!(" from {}", clock(start * fit.ratio + offset));
        }
    }
    if fit.ratio != 1. {
        report += &format!(", stretched {:+.2}%", (fit.ratio - 1.) * 100.);
    }
    report += &checks;
    if options.dry_run {
        return Ok(report);
    }
    let output = options.output.clone().unwrap_or_else(|| {
        let extension = path.extension().unwrap_or_default().to_string_lossy();
        if options.in_place {
            path.into()
        } else {
            path.with_extension(format!("{}.{extension}", pairs::SYNCED))
        }
    });
    save(&output, &subtitles.retimed(fit.ratio, &fit.offsets), options.in_place)
        .map_err(|e| format!("{}: {e}", output.display()))?;
    Ok(format!("{report} -> {}", output.display()))
}

/// Never leaves a half-written file at `path`. The first backup is the original, so it stays.
fn save(path: &Path, bytes: &[u8], backup: bool) -> std::io::Result<()> {
    let beside = |suffix: &str| {
        let mut name = path.file_name().unwrap_or_default().to_owned();
        name.push(suffix);
        path.with_file_name(name)
    };
    if backup && !beside(".bak").exists() {
        fs::copy(path, beside(".bak"))?;
    }
    let partial = beside(".partial");
    fs::write(&partial, bytes)?;
    fs::rename(&partial, path)
}
