//! Follows the shift through a film that had scenes cut or added.
use crate::align::{JUMP, STEP};
use std::ops::RangeInclusive;

/// What a change of shift has to gain, in standard deviations of one cue's score. The first is
/// enough for suspicion, the last for certainty.
const PENALTIES: [f32; 3] = [15., 20., 30.];
/// How far a part has to stand out on its own, in standard deviations, to be believed earlier.
const STANDS_OUT: f64 = 7.;

/// Shifts, each with the first cue it applies to.
type Parts<T> = Vec<(usize, T)>;

/// Finds the shift of every part, as the first cue it applies to and the shift itself. Cues of a
/// scene that the film lacks have none. Then come the shifts that lesser evidence
/// speaks for, and how many times better the first ones are than moving everything by `single`.
///
/// `speech` is levelled. `cues` are in order and do not overlap. With `more` speech to come, any
/// suspicion is reported.
pub fn split(
    speech: &[f32],
    cues: &[(usize, usize)],
    shifts: RangeInclusive<isize>,
    single: isize,
    more: bool,
) -> (Parts<Option<isize>>, Parts<isize>, f64) {
    let (low, count) = (*shifts.start(), shifts.count());
    let sums = Sums::new(speech, cues.last().map_or(0, |c| c.1), low, count);
    // Neighbouring shifts are alike, so a few are enough.
    let spread = |&cue: &(usize, usize)| {
        let (from, to) = sums.at(cue);
        deviation(from.iter().zip(to).step_by(64).map(|(a, b)| f64::from(b - a))).1.powi(2)
    };
    let unit = (cues.iter().map(spread).sum::<f64>() / cues.len() as f64).sqrt() as f32;

    let (mut parts, mut total) = path(&sums, cues, PENALTIES[0] * unit);
    let loose = parts.iter().map(|p| (p.0, p.1 as isize + low)).collect();
    for penalty in &PENALTIES[1..] {
        let ends = parts.iter().skip(1).map(|p| p.0).chain([cues.len()]);
        let mut each = parts.iter().zip(ends);
        let jump = |w: &[(usize, usize)]| w[0].1.abs_diff(w[1].1) as f64 * STEP;
        let clear = parts.windows(2).all(|w| jump(w) >= JUMP)
            && each.all(|(part, end)| stands_out(&sums, &cues[part.0..end], part.1));
        if more || clear {
            break;
        }
        (parts, total) = path(&sums, cues, penalty * unit);
    }
    let alone: f32 = cues.iter().map(|&c| sums.score(c, (single - low) as usize)).sum();
    (without_missing(&sums, cues, &parts, low), loose, total / f64::from(alone))
}

/// The best sequence of shifts when each change costs `penalty`, and its total score.
fn path(sums: &Sums, cues: &[(usize, usize)], penalty: f32) -> (Vec<(usize, usize)>, f64) {
    // The best total so far for each shift, and the cue from which that shift has been kept.
    let mut best = vec![0f32; sums.count];
    let mut since = vec![0u32; sums.count];
    // For each cue, the shift worth leaving there and the cue from which it had been kept.
    let mut left = Vec::with_capacity(cues.len());
    for (i, &cue) in cues.iter().enumerate() {
        let top = highest(&best);
        left.push((top, since[top]));
        let floor = if i == 0 { f32::MIN } else { best[top] - penalty };
        let (from, to) = sums.at(cue);
        for (((best, since), a), b) in best.iter_mut().zip(&mut since).zip(from).zip(to) {
            *since = if *best < floor { i as u32 } else { *since };
            *best = best.max(floor) + (b - a);
        }
    }

    let mut shift = highest(&best);
    let total = f64::from(best[shift]);
    let mut first = since[shift];
    let mut parts = vec![(first as usize, shift)];
    while first > 0 {
        (shift, first) = left[first as usize];
        parts.push((first as usize, shift));
    }
    parts.reverse();
    (parts, total)
}

/// Whether `cues` fit much better at `shift` than elsewhere in the film.
fn stands_out(sums: &Sums, cues: &[(usize, usize)], shift: usize) -> bool {
    let mut totals = vec![0f32; sums.count];
    for &cue in cues {
        let (from, to) = sums.at(cue);
        for ((total, a), b) in totals.iter_mut().zip(from).zip(to) {
            *total += b - a;
        }
    }
    // Half of the part has to stay in the film for a shift to count.
    let (first, last) = (cues[0].0, cues[cues.len() - 1].1);
    let middle = (first + last) / 2;
    let (from, to) = (sums.start.saturating_sub(middle), sums.end.saturating_sub(middle));
    let inside = totals.iter().take(to).skip(from).map(|&t| f64::from(t));
    let (mean, deviation) = deviation(inside);
    f64::from(totals[shift]) - mean >= STANDS_OUT * deviation
}

/// Takes out the cues of scenes that the film lacks. Such a scene is as long as the step from one
/// shift to a lower one, so only its place has to be found.
fn without_missing(
    sums: &Sums,
    cues: &[(usize, usize)],
    parts: &[(usize, usize)],
    low: isize,
) -> Vec<(usize, Option<isize>)> {
    let shift = |s: usize| Some(s as isize + low);
    let mut out = vec![(parts[0].0, shift(parts[0].1))];
    for (i, pair) in parts.windows(2).enumerate() {
        let (before, (first, after)) = (pair[0].1, pair[1]);
        if after > before {
            out.push((first, shift(after)));
            continue;
        }
        let begin = out.last().map_or(0, |part| part.0);
        let end = parts.get(i + 2).map_or(cues.len(), |part| part.0);
        let scene = missing(sums, &cues[begin..end], before, after);
        let (gone, back) = scene.map_or((first, first), |s| (begin + s.0, begin + s.1));
        if gone < back {
            out.push((gone, None));
        }
        out.push((back, shift(after)));
    }
    out
}

/// The first cue of a missing scene and the first one after it, where the shift drops from `before`
/// to `after`.
fn missing(
    sums: &Sums,
    cues: &[(usize, usize)],
    before: usize,
    after: usize,
) -> Option<(usize, usize)> {
    let length = before - after;
    // The score of the cues ahead of each one.
    let ahead = |shift: usize| {
        let mut total = 0.;
        let mut add = |&cue: &(usize, usize)| {
            total += sums.score(cue, shift);
            total
        };
        [0.].into_iter().chain(cues.iter().map(&mut add)).collect::<Vec<f32>>()
    };
    let (old, new) = (ahead(before), ahead(after));
    // The scene may as well begin or end right at a cue, but not while the last one is spoken.
    let begins = cues.iter().flat_map(|c| [Some(c.0), c.0.checked_sub(length)]).flatten();
    let spoken = |gone: usize, t: usize| gone > 0 && (cues[gone - 1].0 + cues[gone - 1].1) / 2 <= t;
    begins
        .map(|t| (t, [t, t + length].map(|t| cues.partition_point(|c| c.0 < t))))
        .filter(|&(t, [gone, back])| spoken(gone, t) && back < cues.len())
        .map(|found| found.1)
        .max_by(|a, b| (old[a[0]] - new[a[1]]).total_cmp(&(old[b[0]] - new[b[1]])))
        .map(|[gone, back]| (gone, back))
}

/// Running sums of speech, extended so that every shift of every cue stays inside.
struct Sums {
    sums: Vec<f32>,
    count: usize,
    /// Where the film begins and ends in `sums`.
    start: usize,
    end: usize,
}

impl Sums {
    fn new(speech: &[f32], last: usize, low: isize, count: usize) -> Self {
        let mut sum = 0f64;
        let mut add = |v: &f32| {
            sum += f64::from(*v);
            sum as f32
        };
        // Entry `t` holds the speech before step `t + low`.
        let mut sums = vec![0.; low.min(0).unsigned_abs() + 1];
        sums.extend(speech.iter().map(&mut add));
        sums.drain(..low.max(0).unsigned_abs().min(sums.len() - 1));
        let (start, end) = (low.min(0).unsigned_abs(), sums.len());
        sums.resize(end.max(last + count + 1), sums[end - 1]);
        Self { sums, count, start, end }
    }

    /// The sums at the start and end of a cue for every shift. Their difference is its score.
    fn at(&self, cue: (usize, usize)) -> (&[f32], &[f32]) {
        (&self.sums[cue.0..][..self.count], &self.sums[cue.1..][..self.count])
    }

    fn score(&self, cue: (usize, usize), shift: usize) -> f32 {
        self.sums[cue.1 + shift] - self.sums[cue.0 + shift]
    }
}

/// The mean and standard deviation.
fn deviation(values: impl Iterator<Item = f64> + Clone) -> (f64, f64) {
    let count = values.clone().count().max(1) as f64;
    let mean = values.clone().sum::<f64>() / count;
    (mean, (values.map(|v| (v - mean).powi(2)).sum::<f64>() / count).sqrt())
}

fn highest(values: &[f32]) -> usize {
    let top = values.iter().copied().fold(f32::MIN, f32::max);
    values.iter().position(|&v| v == top).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Speech at irregular steps, and the cues that match it.
    fn film() -> (Vec<f32>, Vec<(usize, usize)>) {
        let mut seed = 1u32;
        let mut gap = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as usize / 4
        };
        let starts = (0..400).scan(0, |t, _| {
            *t += 10 + gap();
            Some(*t)
        });
        let cues: Vec<_> = starts.map(|t| (t, t + 9)).collect();
        let mut speech = vec![-0.2; 30_000];
        cues.iter().for_each(|c| speech[c.0..c.1].fill(0.8));
        (speech, cues)
    }

    #[test]
    fn keeps_one_shift_for_an_intact_film() {
        let (speech, cues) = film();
        let (parts, _, gain) = split(&speech, &cues, -3000..=3000, 0, false);
        assert_eq!(parts, [(0, Some(0))]);
        assert!((gain - 1.).abs() < 1e-3, "{gain}");
    }

    #[test]
    fn follows_added_and_removed_scenes() {
        let (speech, cues) = film();
        // The subtitles know nothing of 700 steps before cue 150 and of a cut before cue 300.
        let moved: Vec<_> = cues
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let late = [500, 1200, 200][usize::from(i >= 150) + usize::from(i >= 300)];
                (c.0 + 2000 - late, c.1 + 2000 - late)
            })
            .collect();
        let (parts, _, gain) = split(&speech, &moved, -3000..=3000, -1500, false);
        assert_eq!(parts, [(0, Some(-1500)), (150, Some(-800)), (300, Some(-1800))]);
        assert!(gain > 2., "{gain}");
    }

    #[test]
    fn takes_out_cues_of_a_missing_scene() {
        let (mut speech, cues) = film();
        // The film lacks what is spoken from cue 180 up to cue 200.
        speech.drain(cues[180].0..cues[200].0);
        let gone = (cues[200].0 - cues[180].0) as isize;
        let (parts, ..) = split(&speech, &cues, -3000..=3000, 0, false);
        // Cue 180 at the old shift and cue 200 at the new one land on the same speech.
        let [(0, Some(0)), (from @ 180..=181, None), (to, Some(shift))] = parts[..] else {
            panic!("{parts:?}")
        };
        assert_eq!((to - from, shift), (20, -gone));
    }

    #[test]
    fn stays_inside_when_shifts_leave_the_film() {
        for (shifts, more) in
            [(-50..=-40, true), (-9000..=-8000, false), (0..=0, false), (90..=200, false)]
        {
            let single = *shifts.start();
            split(&[1.; 30], &[(0, 5), (10, 10), (900, 990)], shifts, single, more);
        }
    }
}
