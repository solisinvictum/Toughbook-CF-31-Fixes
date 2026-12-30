//! KWin prefers a calibration from its own settings over the one from udev.

use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

use cf31_calib::Matrix;

use crate::save::{Calibration, KwinDiffers};
use crate::touch;

const SERVICE: &str = "org.kde.KWin";
const INTERFACE: &str = "org.kde.KWin.InputDevice";

fn busctl(args: &[&str]) -> Option<String> {
    let output = Command::new("/usr/bin/busctl")
        .args(["--user", "--timeout=5"])
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Turns `s "1,0,0,0,..."` into the 16 numbers.
fn parse(reply: &str) -> Option<Vec<f64>> {
    let text = reply.trim().strip_prefix("s \"")?.strip_suffix('"')?;
    let values: Vec<f64> = text
        .split(',')
        .map(|v| v.parse().ok())
        .collect::<Option<_>>()?;
    (values.len() == 16).then_some(values)
}

/// KWin prints six significant digits.
fn same(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4)
}

fn expected(calibration: &Calibration) -> [f64; 16] {
    let [a, b, c, d, e, f] = calibration.unwrap_or(Matrix::IDENTITY).values();
    [
        a, b, c, 0.0, d, e, f, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]
}

fn property(name: &str) -> Option<Vec<f64>> {
    let node = touch::node().ok()?;
    let path = format!("/org/kde/KWin/InputDevice/{}", node.file_name()?.to_str()?);
    parse(&busctl(&["get-property", SERVICE, &path, INTERFACE, name])?)
}

/// Resets a differing value in KWin to the one from udev, with a single write.
/// Does nothing on other desktops.
pub fn sync(wanted: &Calibration) -> Result<(), KwinDiffers> {
    if busctl(&["status", SERVICE]).is_none() {
        // Not running is fine elsewhere, but on KDE the value stays unchecked.
        let kde =
            std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|v| v.split(':').any(|d| d == "KDE"));
        return if kde { Err(KwinDiffers) } else { Ok(()) };
    }
    let expected = expected(wanted);
    // KWin needs a moment to pick up the reconnected panel.
    let mut default = None;
    for _ in 0..30 {
        default = property("defaultCalibrationMatrix");
        if default.as_ref().is_some_and(|d| same(d, &expected)) {
            break;
        }
        sleep(Duration::from_millis(100));
    }
    let default = default.ok_or(KwinDiffers)?;
    if !same(&default, &expected) {
        return Err(KwinDiffers);
    }
    let active = || property("calibrationMatrix").is_some_and(|a| same(&a, &default));
    if active() {
        return Ok(());
    }
    let node = touch::node().map_err(|_| KwinDiffers)?;
    let name = node.file_name().unwrap_or_default().to_string_lossy();
    let text: Vec<String> = default.iter().map(f64::to_string).collect();
    busctl(&[
        "set-property",
        SERVICE,
        &format!("/org/kde/KWin/InputDevice/{name}"),
        INTERFACE,
        "calibrationMatrix",
        "s",
        &text.join(","),
    ]);
    if active() { Ok(()) } else { Err(KwinDiffers) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_text_seen_on_the_device() {
        let m = Matrix::new([1.01, 0.0, 0.02, 0.0, 0.99, 0.0]).unwrap();
        let seen = parse("s \"1.01,0,0.02,0,0,0.99,0,0,0,0,1,0,0,0,0,1\"\n").unwrap();
        assert!(same(&seen, &expected(&Some(m))));
        assert!(!same(&seen, &expected(&None)));
        assert_eq!(parse("s \"1,2\""), None);
        assert_eq!(parse(""), None);
    }
}
