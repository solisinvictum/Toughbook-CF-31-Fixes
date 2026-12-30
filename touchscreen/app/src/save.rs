//! Stores a calibration through the privileged helper and keeps the previous one.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use cf31_calib::{Matrix, RULE_PATH, parse_rule};

use crate::kwin;

const HELPER: &str = "/usr/lib/cf31-touchscreen/helper";
const FACTORY: &str = "factory";

/// `None` is the factory state without a calibration.
pub type Calibration = Option<Matrix>;

#[derive(Debug, PartialEq)]
pub enum Failure {
    /// Dialog closed or wrong password, the desktops report both alike.
    NotAuthorised,
    /// The helper is missing.
    NotInstalled,
    Unchanged(String),
    RolledBack(String),
    Broken(String),
}

/// The calibration is stored and active, but KWin uses a value of its own.
pub struct KwinDiffers;

/// Currently stored calibration, `None` if the file cannot be understood.
fn read_current() -> Option<Calibration> {
    match fs::read_to_string(RULE_PATH) {
        Ok(text) => parse_rule(&text).map(Some),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Some(None),
        Err(_) => None,
    }
}

/// Stored calibration for the display, an unreadable one counts as none.
pub fn current() -> Calibration {
    read_current().flatten()
}

fn previous_path() -> Option<PathBuf> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let state =
        absolute("XDG_STATE_HOME").or_else(|| Some(absolute("HOME")?.join(".local/state")))?;
    Some(state.join("cf31-touchscreen/previous"))
}

fn encode(calibration: &Calibration) -> String {
    calibration.map_or(FACTORY.into(), |m| m.to_string())
}

fn decode(text: &str) -> Option<Calibration> {
    match text.trim() {
        FACTORY => Some(None),
        text => Matrix::parse(&text.split_whitespace().collect::<Vec<_>>())
            .ok()
            .map(Some),
    }
}

/// Calibration before the last change, if there was one.
pub fn previous() -> Option<Calibration> {
    decode(&fs::read_to_string(previous_path()?).ok()?)
}

fn remember(calibration: &Calibration) -> io::Result<()> {
    let path = previous_path().ok_or_else(|| io::Error::other("no home directory"))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("tmp");
    fs::write(&temp, encode(calibration))?;
    fs::rename(temp, path)
}

fn classify(code: Option<i32>, message: String) -> Result<(), Failure> {
    match code {
        Some(0) => Ok(()),
        Some(126 | 127) => Err(Failure::NotAuthorised),
        Some(2 | 3) => Err(Failure::Unchanged(message)),
        Some(4) => Err(Failure::RolledBack(message)),
        _ => Err(Failure::Broken(message)),
    }
}

/// Asks for the password, stores the calibration and makes KWin use it.
/// Blocks until the user has answered.
pub fn store(wanted: &Calibration) -> Result<Result<(), KwinDiffers>, Failure> {
    if !Path::new(HELPER).is_file() {
        return Err(Failure::NotInstalled);
    }
    let before = read_current();
    let mut command = Command::new("/usr/bin/pkexec");
    command.arg("--disable-internal-agent").arg(HELPER);
    match wanted {
        Some(matrix) => command
            .arg("set")
            .args(matrix.to_string().split_whitespace()),
        None => command.arg("reset"),
    };
    let output = command
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Failure::Unchanged(format!("pkexec: {e}")))?;
    let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
    classify(output.status.code(), message)?;

    // Repeating a calibration must not overwrite the one before it.
    if let Some(before) = before
        && before != *wanted
        && let Err(e) = remember(&before)
    {
        eprintln!("cannot remember the previous calibration: {e}");
    }
    Ok(kwin::sync(wanted))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previous_calibration_round_trip() {
        let m = Matrix::new([1.01, 0.0, -0.02, 0.0, 0.98, 0.01]).unwrap();
        for calibration in [None, Some(m)] {
            assert_eq!(decode(&encode(&calibration)), Some(calibration));
        }
        assert_eq!(decode(""), None);
        assert_eq!(decode("9 0 0 0 1 0"), None);
    }

    #[test]
    fn exit_codes() {
        let run = |code| classify(code, "x".into());
        assert_eq!(run(Some(0)), Ok(()));
        assert_eq!(run(Some(126)), Err(Failure::NotAuthorised));
        assert_eq!(run(Some(127)), Err(Failure::NotAuthorised));
        assert_eq!(run(Some(3)), Err(Failure::Unchanged("x".into())));
        assert_eq!(run(Some(4)), Err(Failure::RolledBack("x".into())));
        assert_eq!(run(None), Err(Failure::Broken("x".into())));
    }
}
