use std::fmt;

/// Affine 2x3 matrix in libinput order: `x' = a*x + b*y + c`, `y' = d*x + e*y + f`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix([f64; 6]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatrixError {
    /// Not exactly six plain decimal numbers.
    Syntax,
    /// NaN or infinite.
    NotFinite,
    /// Outside of what a working panel can need.
    Implausible,
}

impl fmt::Display for MatrixError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Syntax => "expected six decimal numbers",
            Self::NotFinite => "values must be finite",
            Self::Implausible => "values are outside the plausible range",
        })
    }
}

impl std::error::Error for MatrixError {}

const SCALE: std::ops::RangeInclusive<f64> = 0.5..=2.0;
const MAX_SHEAR: f64 = 0.25;
const MAX_OFFSET: f64 = 0.5;

impl Matrix {
    pub const IDENTITY: Self = Self([1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);

    /// Rounds to the six decimals that get stored and checks the result.
    ///
    /// The panel is built in and never mirrored or rotated, so the scale must
    /// be positive and the shear small.
    pub fn new(values: [f64; 6]) -> Result<Self, MatrixError> {
        if values.iter().any(|v| !v.is_finite()) {
            return Err(MatrixError::NotFinite);
        }
        // Adding 0.0 turns -0.0 into 0.0.
        let [a, b, c, d, e, f] = values.map(|v| (v * 1e6).round() / 1e6 + 0.0);
        let plausible = SCALE.contains(&a)
            && SCALE.contains(&e)
            && b.abs() <= MAX_SHEAR
            && d.abs() <= MAX_SHEAR
            && c.abs() <= MAX_OFFSET
            && f.abs() <= MAX_OFFSET;
        if plausible {
            Ok(Self([a, b, c, d, e, f]))
        } else {
            Err(MatrixError::Implausible)
        }
    }

    /// Parses exactly six numbers such as `0.98` or `-0.01`.
    pub fn parse<S: AsRef<str>>(parts: &[S]) -> Result<Self, MatrixError> {
        if parts.len() != 6 {
            return Err(MatrixError::Syntax);
        }
        let mut values = [0.0; 6];
        for (value, part) in values.iter_mut().zip(parts) {
            let part = part.as_ref();
            let plain = part
                .bytes()
                .all(|b| b.is_ascii_digit() || b == b'.' || b == b'-');
            if part.len() > 32 || !plain {
                return Err(MatrixError::Syntax);
            }
            *value = part.parse().map_err(|_| MatrixError::Syntax)?;
        }
        Self::new(values)
    }

    pub fn values(&self) -> [f64; 6] {
        self.0
    }

    pub fn apply(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + b * y + c, d * x + e * y + f)
    }
}

/// Six decimals separated by spaces, the format libinput expects.
impl fmt::Display for Matrix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, value) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(" ")?;
            }
            write!(f, "{value:.6}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_and_parse_round_trip() {
        let m = Matrix::new([1.0234567, -0.01, 0.02, 0.003, 0.97, -0.05]).unwrap();
        let text = m.to_string();
        assert_eq!(
            text,
            "1.023457 -0.010000 0.020000 0.003000 0.970000 -0.050000"
        );
        let parts: Vec<_> = text.split(' ').collect();
        assert_eq!(Matrix::parse(&parts), Ok(m));
    }

    #[test]
    fn negative_zero_is_normalised() {
        let m = Matrix::new([1.0, -0.0, -1e-9, 0.0, 1.0, 0.0]).unwrap();
        assert!(!m.to_string().contains('-'));
    }

    #[test]
    fn rejects_bad_syntax() {
        for bad in [
            "", "nan", "inf", "1e3", "+1", "1,0", " 1", "1\n", "\"", "--1", "1.2.3",
        ] {
            let parts = [bad, "0", "0", "0", "1", "0"];
            assert_eq!(Matrix::parse(&parts), Err(MatrixError::Syntax), "{bad:?}");
        }
        assert_eq!(Matrix::parse(&["1"; 5]), Err(MatrixError::Syntax));
        assert_eq!(Matrix::parse(&["1"; 7]), Err(MatrixError::Syntax));
        let long = "1".repeat(33);
        assert_eq!(Matrix::parse(&[long.as_str(); 6]), Err(MatrixError::Syntax));
    }

    #[test]
    fn rejects_implausible_values() {
        for bad in [
            [0.4, 0.0, 0.0, 0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0, 0.0, 2.1, 0.0],
            [-1.0, 0.0, 1.0, 0.0, 1.0, 0.0],
            [1.0, 0.3, 0.0, 0.0, 1.0, 0.0],
            [1.0, 0.0, 0.6, 0.0, 1.0, 0.0],
            [0.0; 6],
        ] {
            assert_eq!(Matrix::new(bad), Err(MatrixError::Implausible), "{bad:?}");
        }
        assert_eq!(
            Matrix::new([f64::NAN, 0.0, 0.0, 0.0, 1.0, 0.0]),
            Err(MatrixError::NotFinite)
        );
    }
}
