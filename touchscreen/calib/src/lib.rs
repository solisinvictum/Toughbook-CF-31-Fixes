//! Calibration math for the CF-31 touch panel.
//!
//! All coordinates are normalised to 0..1, the space in which libinput
//! applies `LIBINPUT_CALIBRATION_MATRIX`.

mod fit;
mod matrix;
pub mod panel;

pub use fit::{Fit, Sample, Verdict, evaluate, fit};
pub use matrix::{Matrix, MatrixError};

/// USB vendor ID of the Fujitsu Component touch panel.
pub const USB_VENDOR: &str = "0430";
/// Product ID when the BIOS option "Touchscreen Mode" is set to "Tablet Mode".
pub const USB_PRODUCT: &str = "056a";
/// Product ID in the BIOS mode "Touchscreen Mode", where the panel is a mouse.
pub const USB_PRODUCT_MOUSE: &str = "0502";
/// udev property read by libinput when the device is added.
pub const PROPERTY: &str = "LIBINPUT_CALIBRATION_MATRIX";
/// File that holds the stored calibration.
pub const RULE_PATH: &str = "/etc/udev/rules.d/99-cf31-touchscreen-calibration.rules";

/// Reads the matrix back from the text of the stored rule file.
pub fn parse_rule(text: &str) -> Option<Matrix> {
    let key = format!("ENV{{{PROPERTY}}}=\"");
    let line = text
        .lines()
        .find(|line| !line.starts_with('#') && line.contains(&key))?;
    let (_, value) = line.split_once(&key)?;
    let (value, _) = value.split_once('"')?;
    Matrix::parse(&value.split_whitespace().collect::<Vec<_>>()).ok()
}
