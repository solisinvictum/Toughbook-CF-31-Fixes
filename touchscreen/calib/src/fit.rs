use crate::{Matrix, MatrixError};

/// One tapped target, both points normalised to 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// Uncalibrated position reported by the panel.
    pub raw: (f64, f64),
    /// Position of the target on the screen.
    pub target: (f64, f64),
}

/// Accepted calibration. Errors are fractions of the screen width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub matrix: Matrix,
    pub mean_error: f64,
    pub max_error: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Good(Fit),
    /// Indices of the taps that missed their target.
    Repeat(Vec<usize>),
    /// The taps contradict each other, but the wrong ones cannot be told apart.
    RepeatAll,
    /// The taps agree with each other, but no working panel looks like this.
    Implausible(MatrixError),
}

/// Screen height divided by its width (1024x768).
const ASPECT: f64 = 0.75;
/// A tap this far from where the other taps predict it is a miss (about 1 cm).
const MISS: f64 = 0.04;

/// Least squares fit of the six affine values, `None` if the points are
/// too few or (nearly) on one line.
pub fn fit(samples: &[Sample]) -> Option<[f64; 6]> {
    if samples.len() < 3 {
        return None;
    }
    let n = samples.len() as f64;
    let mean = |get: fn(&Sample) -> f64| samples.iter().map(get).sum::<f64>() / n;
    let (mx, my) = (mean(|s| s.raw.0), mean(|s| s.raw.1));
    let (mu, mv) = (mean(|s| s.target.0), mean(|s| s.target.1));

    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    let (mut xu, mut yu, mut xv, mut yv) = (0.0, 0.0, 0.0, 0.0);
    for s in samples {
        let (x, y) = (s.raw.0 - mx, s.raw.1 - my);
        let (u, v) = (s.target.0 - mu, s.target.1 - mv);
        xx += x * x;
        xy += x * y;
        yy += y * y;
        xu += x * u;
        yu += y * u;
        xv += x * v;
        yv += y * v;
    }
    let det = xx * yy - xy * xy;
    if det.is_nan() || det <= 1e-6 {
        return None;
    }
    let a = (xu * yy - yu * xy) / det;
    let b = (yu * xx - xu * xy) / det;
    let d = (xv * yy - yv * xy) / det;
    let e = (yv * xx - xv * xy) / det;
    Some([a, b, mu - a * mx - b * my, d, e, mv - d * mx - e * my])
}

fn error(m: &[f64; 6], s: &Sample) -> f64 {
    let (x, y) = s.raw;
    let dx = m[0] * x + m[1] * y + m[2] - s.target.0;
    let dy = m[3] * x + m[4] * y + m[5] - s.target.1;
    dx.hypot(dy * ASPECT)
}

/// Fits without `skip` and returns the error of the skipped tap together with
/// the squared error sum of the remaining ones.
fn leave_out(samples: &[Sample], skip: usize) -> Option<(f64, f64)> {
    let mut rest = samples.to_vec();
    let skipped = rest.remove(skip);
    let m = fit(&rest)?;
    Some((
        error(&m, &skipped),
        rest.iter().map(|s| error(&m, s).powi(2)).sum(),
    ))
}

/// Computes the calibration, or tells which taps have to be repeated.
pub fn evaluate(samples: &[Sample]) -> Verdict {
    let mut kept: Vec<usize> = (0..samples.len()).collect();
    let mut missed = Vec::new();
    loop {
        let current: Vec<Sample> = kept.iter().map(|&i| samples[i]).collect();
        let mut suspicious = false;
        let mut worst: Option<(usize, f64)> = None;
        for i in 0..current.len() {
            let Some((own, rest)) = leave_out(&current, i) else {
                return Verdict::RepeatAll;
            };
            suspicious |= own > MISS;
            // The real culprit is the tap whose removal makes the rest agree.
            if worst.is_none_or(|(_, best)| rest < best) {
                worst = Some((i, rest));
            }
        }
        if !suspicious {
            break;
        }
        // With four taps every one of them could be the wrong one.
        let (true, Some((i, _))) = (current.len() > 4, worst) else {
            return Verdict::RepeatAll;
        };
        missed.push(kept.remove(i));
        if missed.len() * 3 > samples.len() {
            return Verdict::RepeatAll;
        }
    }
    if !missed.is_empty() {
        missed.sort_unstable();
        return Verdict::Repeat(missed);
    }

    let Some(values) = fit(samples) else {
        return Verdict::RepeatAll;
    };
    match Matrix::new(values) {
        Err(e) => Verdict::Implausible(e),
        Ok(matrix) => {
            let errors: Vec<f64> = samples.iter().map(|s| error(&matrix.values(), s)).collect();
            Verdict::Good(Fit {
                matrix,
                mean_error: errors.iter().sum::<f64>() / errors.len() as f64,
                max_error: errors.iter().copied().fold(0.0, f64::max),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRUTH: [f64; 6] = [1.05, 0.01, -0.03, -0.008, 0.96, 0.02];

    /// side x side targets, `raw` is what the panel reports for TRUTH.
    fn grid(side: usize) -> Vec<Sample> {
        let [a, b, c, d, e, f] = TRUTH;
        let det = a * e - b * d;
        let step = |i: usize| 0.1 + 0.8 * i as f64 / (side - 1) as f64;
        (0..side * side)
            .map(|i| {
                let (u, v) = (step(i % side), step(i / side));
                let raw = (
                    (e * (u - c) - b * (v - f)) / det,
                    (a * (v - f) - d * (u - c)) / det,
                );
                Sample {
                    raw,
                    target: (u, v),
                }
            })
            .collect()
    }

    /// Deterministic finger wobble of up to `size`.
    fn wobble(samples: &mut [Sample], size: f64) {
        for (i, s) in samples.iter_mut().enumerate() {
            s.raw.0 += size * (i as f64 * 2.3).sin();
            s.raw.1 += size * (i as f64 * 3.7).cos();
        }
    }

    #[test]
    fn recovers_the_exact_matrix() {
        for side in 2..=5 {
            let Verdict::Good(fit) = evaluate(&grid(side)) else {
                panic!("side {side}")
            };
            for (got, want) in fit.matrix.values().iter().zip(TRUTH) {
                assert!((got - want).abs() < 2e-6, "side {side}: {got} != {want}");
            }
            assert!(fit.max_error < 1e-5);
        }
    }

    #[test]
    fn accepts_normal_finger_wobble() {
        for side in 2..=5 {
            let mut samples = grid(side);
            wobble(&mut samples, 0.006);
            let Verdict::Good(fit) = evaluate(&samples) else {
                panic!("side {side}")
            };
            assert!(fit.mean_error <= fit.max_error && fit.max_error < 0.02);
        }
    }

    #[test]
    fn finds_any_single_miss() {
        for side in 3..=5 {
            for i in 0..side * side {
                for (dx, dy) in [
                    (0.1, 0.0),
                    (-0.1, 0.0),
                    (0.0, 0.12),
                    (0.0, -0.12),
                    (0.3, 0.3),
                ] {
                    let mut samples = grid(side);
                    wobble(&mut samples, 0.004);
                    samples[i].raw.0 += dx;
                    samples[i].raw.1 += dy;
                    assert_eq!(evaluate(&samples), Verdict::Repeat(vec![i]), "side {side}");
                }
            }
        }
    }

    #[test]
    fn finds_two_misses() {
        let mut samples = grid(4);
        samples[0].raw.0 += 0.2;
        samples[10].raw.1 -= 0.2;
        assert_eq!(evaluate(&samples), Verdict::Repeat(vec![0, 10]));
    }

    #[test]
    fn four_points_repeat_everything_on_a_miss() {
        for i in 0..4 {
            let mut samples = grid(2);
            samples[i].raw.0 += 0.1;
            assert_eq!(evaluate(&samples), Verdict::RepeatAll);
        }
    }

    #[test]
    fn rejects_useless_input() {
        assert_eq!(evaluate(&[]), Verdict::RepeatAll);
        assert_eq!(evaluate(&grid(3)[..3]), Verdict::RepeatAll);
        let mut same = grid(3);
        same.iter_mut().for_each(|s| s.raw = (0.5, 0.5));
        assert_eq!(evaluate(&same), Verdict::RepeatAll);
        let mut nan = grid(3);
        nan[4].raw.0 = f64::NAN;
        assert_eq!(evaluate(&nan), Verdict::RepeatAll);
    }

    #[test]
    fn mirrored_panel_is_implausible() {
        let mut samples = grid(3);
        samples.iter_mut().for_each(|s| s.raw.0 = 1.0 - s.raw.0);
        assert_eq!(
            evaluate(&samples),
            Verdict::Implausible(MatrixError::Implausible)
        );
    }
}
