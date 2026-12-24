//! Finds the shift and speed change that best line cues up with speech.
use crate::{speech::Speech, split::split};
use realfft::{RealFftPlanner, num_complex::Complex};

/// Seconds covered by one entry of the speech signal.
pub const STEP: f64 = 256. / 16000.;

/// Largest shift to consider, in seconds, unless the user knows better.
pub const MAX_OFFSET: f64 = 600.;
/// Below this the best shift does not stand out from chance.
const MIN_CONFIDENCE: f64 = 7.;
/// From here on, reading more of the video would not change the result.
const ENOUGH_CONFIDENCE: f64 = 10.;
/// Smaller corrections, in seconds, are within the accuracy of the method.
const TOLERANCE: f64 = 0.25;

/// Frame rate conversions that leave subtitles running fast or slow.
const RATIOS: [f64; 7] = [
    1.,
    24. / (24000. / 1001.),
    (24000. / 1001.) / 24.,
    25. / (24000. / 1001.),
    (24000. / 1001.) / 25.,
    25. / 24.,
    24. / 25.,
];

/// Seconds a cue counts as speech. Longer cues linger after the line has been spoken.
const CUE: f64 = 3.;
/// Seconds over which the density of dialogue is levelled out, so that only its rhythm counts.
const LEVEL: f64 = 60.;
/// Seconds of audio below which any match is down to chance.
const LEAST: f64 = 120.;
/// A speed change has to beat plain shifting by this factor, as the two look alike in short films.
const PLAIN_ADVANTAGE: f32 = 1.1;
/// Seconds that cut or added scenes may move the subtitles away from the overall shift.
const DRIFT: f64 = 600.;
/// Shorter jumps, in seconds, are not worth telling apart from imprecise subtitles.
pub const JUMP: f64 = 1.;
/// Average seconds between cuts below which they are down to chance.
const PART: f64 = 180.;
/// Seconds for which another offset has to seem better to be worth a warning.
const DOUBT: f64 = 120.;

#[derive(Debug, Clone)]
pub struct Fit {
    pub ratio: f64,
    /// Seconds to add after scaling by `ratio`, each for the cues that start at or after a time.
    /// Cues of a scene that the film lacks have none.
    pub offsets: Vec<(f64, Option<f64>)>,
    /// Spans of the video, in seconds, whose cues seem to fit better at another offset, though not
    /// clearly enough to move them.
    pub doubts: Vec<(f64, f64)>,
    /// How far the best match stands out from every other shift, in standard deviations.
    pub confidence: f64,
    /// Whether a subtitle inside the video was the measure rather than its sound.
    pub by_subtitle: bool,
}

impl Fit {
    pub fn is_in_sync(&self) -> bool {
        self.ratio == 1. && self.offsets.iter().all(|o| o.1.is_some_and(|s| s.abs() < TOLERANCE))
    }

    /// Whether both have some shift in common.
    fn agrees(&self, other: &Fit) -> bool {
        let shifts = |fit: &Fit| fit.offsets.iter().filter_map(|o| o.1).collect::<Vec<_>>();
        let theirs = shifts(other);
        let is_shared = |s: &f64| theirs.iter().any(|t| (s - t).abs() < JUMP);
        self.ratio == other.ratio && shifts(self).iter().any(is_shared)
    }
}

/// The match for `cues`, or nothing while it takes more speech to tell.
pub fn decide(
    speech: &Speech,
    cues: &[(f64, f64)],
    max_offset: f64,
) -> Option<Result<Fit, String>> {
    let fit = fit(&speech.scores, cues, max_offset, speech.has_more());
    // Locating a cut takes all of the audio.
    let enough = |f: &Fit| f.confidence >= ENOUGH_CONFIDENCE && f.offsets.len() == 1;
    let is_done = !speech.has_more() || fit.as_ref().is_some_and(enough);
    let sure = fit.filter(|f| f.confidence >= MIN_CONFIDENCE);
    // Where little is said, a subtitle inside the video is the better measure, unless the sound
    // speaks against it.
    if speech.has_begun()
        && (!is_done || sure.is_none())
        && let Some(inside) = &speech.inside
        && let Some(Ok(shown)) = decide(inside, cues, max_offset)
        && sure.as_ref().is_none_or(|heard| heard.agrees(&shown))
    {
        return Some(Ok(Fit { by_subtitle: true, ..shown }));
    }
    is_done.then(|| sure.ok_or("no reliable match, left unchanged".into()))
}

/// `speech` holds a likelihood per [`STEP`], or NaN where it is unknown. With `more` of it to come,
/// the slightest sign of a cut is reported.
fn fit(speech: &[f32], cues: &[(f64, f64)], max_offset: f64, more: bool) -> Option<Fit> {
    let first = cues.iter().map(|c| c.0).fold(f64::INFINITY, f64::min);
    let last = cues.iter().map(|c| c.1).fold(0., f64::max);
    let longest = RATIOS.iter().copied().fold(0., f64::max);
    let reach = (max_offset / STEP) as usize;
    let cue_steps = (last * longest / STEP) as usize + 1;
    // Beyond this the signals cannot overlap, and the shifts must not wrap around.
    let size = (speech.len().max(cue_steps) + reach + 1).checked_next_power_of_two()?;
    if size > 1 << 26 {
        return None;
    }
    // Broken files hold less audio than they claim.
    if speech.iter().filter(|s| !s.is_nan()).count() < (LEAST / STEP) as usize {
        return None;
    }
    let begin = speech.iter().position(|s| !s.is_nan())? as isize;
    let end = speech.iter().rposition(|s| !s.is_nan())? as isize + 1;
    let mut planner = RealFftPlanner::<f32>::new();
    let (forward, inverse) = (planner.plan_fft_forward(size), planner.plan_fft_inverse(size));
    let spectrum = |mut signal: Vec<f32>| {
        level(&mut signal);
        let energy: f32 = signal.iter().map(|v| v * v).sum();
        signal.resize(size, 0.);
        let mut out = forward.make_output_vec();
        forward.process(&mut signal, &mut out).ok()?;
        Some((out, energy.sqrt()))
    };
    let (heard, heard_energy) = spectrum(speech.to_vec())?;
    let mut best: Option<(f32, f64, isize, f64)> = None;
    for ratio in RATIOS {
        let (shown, energy) = spectrum(signal(cues, ratio, cue_steps))?;
        let mut product: Vec<Complex<f32>> =
            heard.iter().zip(&shown).map(|(a, b)| a * b.conj()).collect();
        let mut scores = inverse.make_output_vec();
        inverse.process(&mut product, &mut scores).ok()?;
        // Negative shifts wrap to the end of the buffer.
        let at = |shift: isize| scores[shift.rem_euclid(size as isize) as usize];
        // Shifts that leave less than half of the shorter side matched say nothing.
        let (first, last) = ((first * ratio / STEP) as isize, (last * ratio / STEP) as isize);
        let (reach, half) = (reach as isize, (end - begin).min(last - first) / 2);
        let shifts = || (begin + half - last).max(-reach)..=(end - half - first).min(reach);
        let (shift, peak) = shifts().map(|s| (s, at(s))).max_by(|a, b| a.1.total_cmp(&b.1))?;
        let advantage = if ratio == 1. { PLAIN_ADVANTAGE } else { 1. };
        let merit = peak * advantage / (heard_energy * energy);
        if best.as_ref().is_none_or(|b| merit > b.0) && peak > 0. {
            let count = shifts().count() as f64;
            let mean = shifts().map(|s| f64::from(at(s))).sum::<f64>() / count;
            let variance = shifts().map(|s| (f64::from(at(s)) - mean).powi(2)).sum::<f64>() / count;
            let confidence = (f64::from(peak) - mean) / variance.sqrt();
            best = Some((merit, ratio, shift, confidence));
        }
    }
    let (_, ratio, shift, confidence) = best?;
    let whole = Fit {
        ratio,
        offsets: vec![(first, Some(shift as f64 * STEP))],
        doubts: Vec::new(),
        confidence,
        by_subtitle: false,
    };

    let mut order: Vec<_> = cues.iter().map(|c| (steps(c, ratio), c.0)).collect();
    order.sort_by_key(|c| c.0);
    // Cues shown at once, such as signs over dialogue, count as one.
    order.dedup_by(|next, kept| {
        let joins = next.0.0 < kept.0.1;
        kept.0.1 = if joins { kept.0.1.max(next.0.1) } else { kept.0.1 };
        joins
    });
    let spoken: Vec<_> = order.iter().map(|c| c.0).collect();
    let mut levelled = speech.to_vec();
    level(&mut levelled);
    let (reach, drift) = (reach as isize, (DRIFT / STEP) as isize);
    let near = (shift - drift).max(-reach)..=(shift + drift).min(reach);
    let (parts, loose, gain) = split(&levelled, &spoken, near, shift, more);
    let seconds = |s: Option<isize>| s.map(|s| s as f64 * STEP);
    let offsets: Vec<_> = parts.iter().map(|&(i, s)| (order[i].1, seconds(s))).collect();
    let shifts: Vec<_> = offsets.iter().filter_map(|o| o.1).collect();
    let steady = shifts.windows(2).all(|w| (w[1] - w[0]).abs() < JUMP);
    let shorter = (last - first).min((end - begin) as f64 * STEP);
    let brief = shifts.len() as f64 * PART > shorter;
    let fit = if steady || brief && !more {
        whole
    } else {
        Fit { offsets, confidence: confidence * gain, ..whole }
    };
    Some(Fit { doubts: doubts(&order, &fit.offsets, &loose), ..fit })
}

/// Finds the longer spans of the video whose cues would rather have the offset in `loose`.
fn doubts(
    cues: &[((usize, usize), f64)],
    offsets: &[(f64, Option<f64>)],
    loose: &[(usize, isize)],
) -> Vec<(f64, f64)> {
    let doubted = |(i, &((start, end), time)): (usize, &((usize, usize), f64))| {
        let used = offsets[offsets.partition_point(|o| o.0 <= time).max(1) - 1].1?;
        let other = loose[loose.partition_point(|p| p.0 <= i).max(1) - 1].1 as f64 * STEP;
        let span = (start as f64 * STEP + used, end as f64 * STEP + used);
        ((used - other).abs() >= JUMP).then_some(span)
    };
    let spans: Vec<_> = cues.iter().enumerate().map(doubted).collect();
    let whole = |run: &[Option<(f64, f64)>]| Some(((*run.first()?)?.0, (*run.last()?)?.1));
    let runs = spans.split(Option::is_none).filter_map(whole);
    runs.filter(|span| span.1 - span.0 >= DOUBT).collect()
}

/// The steps in which a cue is likely spoken.
fn steps(cue: &(f64, f64), ratio: f64) -> (usize, usize) {
    let step = |t: f64| (t * ratio / STEP).round() as usize;
    let start = step(cue.0);
    (start, step(cue.1.min(cue.0 + CUE)).max(start))
}

/// One while a cue is likely spoken, zero otherwise.
pub fn signal(cues: &[(f64, f64)], ratio: f64, length: usize) -> Vec<f32> {
    let mut signal = vec![0.; length];
    for cue in cues {
        let (start, end) = steps(cue, ratio);
        signal[start.min(length)..end.min(length)].fill(1.);
    }
    signal
}

/// Subtracts the average of the surrounding known values. Unknown values become zero.
fn level(signal: &mut [f32]) {
    let reach = (LEVEL / STEP / 2.) as usize;
    let mut sums = Vec::with_capacity(signal.len() + 1);
    let mut sum = (0f64, 0u32);
    sums.push(sum);
    for v in signal.iter() {
        if !v.is_nan() {
            sum = (sum.0 + f64::from(*v), sum.1 + 1);
        }
        sums.push(sum);
    }
    for (i, v) in signal.iter_mut().enumerate() {
        let (from, to) = (sums[i.saturating_sub(reach)], sums[(i + reach + 1).min(sums.len() - 1)]);
        let mean = (to.0 - from.0) / f64::from((to.1 - from.1).max(1));
        *v = if v.is_nan() { 0. } else { *v - mean as f32 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::Run;

    /// Irregular cues over `minutes`.
    fn cues(minutes: f64, mut seed: u64) -> Vec<(f64, f64)> {
        let mut next = |low: f64, high: f64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            low + (seed >> 40) as f64 / (1u64 << 24) as f64 * (high - low)
        };
        let (mut cues, mut t) = (Vec::new(), 5.);
        while t < minutes * 60. {
            let end = t + next(0.8, 5.);
            cues.push((t, end));
            t = end + next(0.1, 9.);
        }
        cues
    }

    fn heard(cues: &[(f64, f64)]) -> Vec<f32> {
        let steps = (cues[cues.len() - 1].1 / STEP) as usize + 100;
        signal(cues, 1., steps)
    }

    #[test]
    fn recovers_shift_and_frame_rate() {
        let truth = cues(40., 1);
        let speech = heard(&truth);
        for ratio in RATIOS {
            for offset in [-31.4, 0., 250.] {
                let late: Vec<_> = truth
                    .iter()
                    .map(|c| ((c.0 - offset) / ratio, (c.1 - offset) / ratio))
                    .filter(|c| c.0 >= 0.)
                    .collect();
                let fit = fit(&speech, &late, 600., false).unwrap();
                assert_eq!(fit.ratio, ratio);
                assert!((fit.offsets[0].1.unwrap() - offset).abs() < 2. * STEP, "{fit:?} {offset}");
                assert!(fit.confidence > 15., "{fit:?}");
            }
        }
    }

    #[test]
    fn unrelated_cues_have_low_confidence() {
        let fit = fit(&heard(&cues(40., 1)), &cues(40., 2), 600., false).unwrap();
        assert!(fit.confidence < 7., "{fit:?}");
    }

    #[test]
    fn unrelated_short_clips_have_low_confidence() {
        for seed in 1..40 {
            // As in a broken file, the known part is shorter than the whole.
            let mut speech = heard(&cues(3., seed));
            speech.resize(100_000, f32::NAN);
            let fit = fit(&speech, &cues(3., seed + 100), 600., false).unwrap();
            assert!(fit.confidence < 7., "{seed} {fit:?}");
        }
    }

    #[test]
    fn doubts_long_spans_that_fit_better_elsewhere() {
        // A cue of one second every ten. The first 30 use one offset and the others another.
        let step = |t: usize| (t as f64 / STEP) as usize;
        let cues: Vec<_> = (0..90).map(|i| ((step(i * 10), step(i * 10 + 1)), i as f64)).collect();
        let offsets = [(0., Some(5.)), (30., Some(20.))];
        let shift = |t: f64| (t / STEP) as isize;
        // From cue 25 is too short to matter, from cue 60 is not.
        let loose = [(0, shift(5.)), (25, shift(20.)), (60, shift(-40.))];
        let found = doubts(&cues, &offsets, &loose);
        assert!(matches!(found[..], [(a, b)] if (a - 620.).abs() < 0.1 && (b - 911.).abs() < 0.1));
        assert!(doubts(&cues, &offsets[..1], &loose[..1]).is_empty());
    }

    #[test]
    fn unknown_speech_is_ignored() {
        let truth = cues(40., 3);
        let mut speech = heard(&truth);
        for (i, v) in speech.iter_mut().enumerate() {
            if i / 2000 % 4 != 0 {
                *v = f32::NAN;
            }
        }
        let fit = fit(&speech, &truth, 600., false).unwrap();
        assert_eq!((fit.ratio, &fit.offsets[..]), (1., &[(truth[0].0, Some(0.))][..]));
    }

    #[test]
    fn does_not_cut_a_film_to_pieces_for_a_clip() {
        for seed in 0..8 {
            let speech = Speech::known(heard(&cues(8., seed)));
            let fit = decide(&speech, &cues(110., seed + 100), MAX_OFFSET);
            assert!(fit.unwrap().is_err(), "{seed}");
        }
    }

    #[test]
    fn goes_by_the_subtitle_inside_unless_the_sound_disagrees() {
        let truth = cues(40., 1);
        let late: Vec<_> = truth.iter().map(|c| (c.0 + 9., c.1 + 9.)).collect();
        // What the sound of the first part says.
        let heard = |cues: &[(f64, f64)]| {
            let mut speech = Speech::unread(2400., &truth).unwrap();
            assert!(decide(&speech, &late, MAX_OFFSET).is_none());
            let windows = speech.next_pass();
            let all = signal(cues, 1., 160_000);
            let window = |w: &usize| {
                let first = w * 1250;
                Run { first, scores: all[first..first + 1250].to_vec() }
            };
            speech.learn(windows.iter().map(window)).unwrap();
            decide(&speech, &late, MAX_OFFSET).map(Result::unwrap)
        };
        let shift = |fit: &Fit| fit.offsets[0].1.unwrap().round();
        let silent = heard(&[]).unwrap();
        assert!(silent.by_subtitle && shift(&silent) == -9., "{silent:?}");
        // The subtitle inside is five seconds late itself.
        let early: Vec<_> = truth.iter().map(|c| (c.0 - 5., c.1 - 5.)).collect();
        let sound = heard(&early).unwrap();
        assert!(!sound.by_subtitle && shift(&sound) == -14., "{sound:?}");
    }

    #[test]
    fn degenerate_input_never_panics() {
        const LONG: usize = 10_000;
        assert!(fit(&[], &[(0., 1.)], 60., false).is_none());
        assert!(fit(&[0., 1., 0.], &[(0., 1.)], 60., false).is_none());
        assert!(fit(&[0.5; LONG], &[], 60., false).is_none());
        assert!(fit(&[f32::NAN; LONG], &[(0., 1.)], 60., false).is_none());
        assert!(fit(&[1.; LONG], &[(9e12, 9e13)], 60., false).is_none());
        assert!(fit(&[0.5; LONG], &[(5., 1.)], 60., false).is_none());
    }
}
