//! Switches the changed Qt library on and off.

use std::path::Path;
use std::process::{Command, Stdio};

const HELPER: &str = "/usr/lib/cf31-display/helper";
const DIR: &str = "/var/lib/cf31-display/qt";
const LIBRARY: &str = "/var/lib/cf31-display/qt/libQt6WaylandClient.so.6";
const ENABLED: &str = "/var/lib/cf31-display/enabled";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    /// Switched on by the user.
    pub enabled: bool,
    /// The library exists, it is missing if Qt has changed too much.
    pub ready: bool,
    /// This session was started with it.
    pub session: bool,
}

pub fn state() -> State {
    let paths = std::env::var_os("LD_LIBRARY_PATH").unwrap_or_default();
    State {
        enabled: Path::new(ENABLED).exists(),
        ready: Path::new(LIBRARY).exists(),
        session: std::env::split_paths(&paths).any(|p| p == Path::new(DIR)),
    }
}

#[derive(Debug, PartialEq)]
pub enum Failure {
    NotAuthorised,
    NotInstalled,
    Other(String),
}

/// Asks for the password, blocks until the user has answered.
pub fn switch(on: bool) -> Result<(), Failure> {
    if !Path::new(HELPER).is_file() {
        return Err(Failure::NotInstalled);
    }
    let output = Command::new("/usr/bin/pkexec")
        .args([
            "--disable-internal-agent",
            HELPER,
            if on { "on" } else { "off" },
        ])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Failure::Other(format!("pkexec: {e}")))?;
    match output.status.code() {
        Some(0) => Ok(()),
        Some(126 | 127) => Err(Failure::NotAuthorised),
        _ => Err(Failure::Other(
            String::from_utf8_lossy(&output.stderr).trim().into(),
        )),
    }
}
