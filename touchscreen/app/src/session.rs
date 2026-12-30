//! Order of the targets and what happens after each tap.

use cf31_calib::{Fit, Sample, Verdict, evaluate};

/// Distance of the outer targets from the screen edge.
const MARGIN: f64 = 0.1;

pub const GRIDS: [usize; 4] = [2, 3, 4, 5];

#[derive(Debug, PartialEq)]
pub enum Step {
    Next,
    /// So many taps missed and are asked for again.
    Repeat(usize),
    RepeatAll,
    /// The result cannot be right, all targets are asked for again.
    Implausible,
    Done(Fit),
}

pub struct Session {
    grid: usize,
    samples: Vec<Sample>,
    /// Indices of the targets still to be tapped, next one last.
    open: Vec<usize>,
    round: usize,
}

impl Session {
    pub fn new(grid: usize) -> Self {
        let at = |i: usize| MARGIN + (1.0 - 2.0 * MARGIN) * i as f64 / (grid - 1) as f64;
        let samples: Vec<Sample> = (0..grid * grid)
            .map(|i| Sample {
                raw: (0.0, 0.0),
                target: (at(i % grid), at(i / grid)),
            })
            .collect();
        let mut session = Self {
            grid,
            samples,
            open: Vec::new(),
            round: 0,
        };
        session.ask((0..grid * grid).collect());
        session
    }

    fn ask(&mut self, mut targets: Vec<usize>) {
        targets.sort_unstable_by(|a, b| b.cmp(a));
        self.round = targets.len();
        self.open = targets;
    }

    pub fn grid(&self) -> usize {
        self.grid
    }

    /// Position of the target to tap now.
    pub fn target(&self) -> Option<(f64, f64)> {
        self.open.last().map(|&i| self.samples[i].target)
    }

    /// Number of the current target and how many there are in this round.
    pub fn progress(&self) -> (usize, usize) {
        (self.round - self.open.len() + 1, self.round)
    }

    pub fn tap(&mut self, raw: (f64, f64)) -> Step {
        let Some(i) = self.open.pop() else {
            return Step::Next;
        };
        self.samples[i].raw = raw;
        if !self.open.is_empty() {
            return Step::Next;
        }
        let all = (0..self.samples.len()).collect();
        match evaluate(&self.samples) {
            Verdict::Good(fit) => Step::Done(fit),
            Verdict::Repeat(missed) => {
                let count = missed.len();
                self.ask(missed);
                Step::Repeat(count)
            }
            Verdict::RepeatAll => {
                self.ask(all);
                Step::RepeatAll
            }
            Verdict::Implausible(_) => {
                self.ask(all);
                Step::Implausible
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw((x, y): (f64, f64)) -> (f64, f64) {
        (0.95 * x + 0.02, 0.9 * y + 0.04)
    }

    #[test]
    fn all_grids_finish() {
        for grid in GRIDS {
            let mut s = Session::new(grid);
            let n = grid * grid;
            for i in 0..n {
                assert_eq!(s.progress(), (i + 1, n));
                let step = s.tap(raw(s.target().unwrap()));
                if i + 1 < n {
                    assert_eq!(step, Step::Next);
                } else {
                    let Step::Done(fit) = step else {
                        panic!("{step:?}")
                    };
                    assert!(fit.max_error < 1e-5);
                }
            }
            assert_eq!(s.target(), None);
        }
    }

    #[test]
    fn only_the_missed_target_is_repeated() {
        let mut s = Session::new(3);
        let mut last = Step::Next;
        for i in 0..9 {
            let (x, y) = raw(s.target().unwrap());
            last = s.tap(if i == 4 { (x + 0.2, y) } else { (x, y) });
        }
        assert_eq!(last, Step::Repeat(1));
        assert_eq!(s.progress(), (1, 1));
        assert_eq!(s.target(), Some((0.5, 0.5)));
        assert!(matches!(s.tap(raw((0.5, 0.5))), Step::Done(_)));
    }

    #[test]
    fn four_points_with_a_miss_start_over() {
        let mut s = Session::new(2);
        let mut last = Step::Next;
        for i in 0..4 {
            let (x, y) = raw(s.target().unwrap());
            last = s.tap(if i == 0 { (x + 0.3, y) } else { (x, y) });
        }
        assert_eq!(last, Step::RepeatAll);
        assert_eq!(s.progress(), (1, 4));
    }
}
