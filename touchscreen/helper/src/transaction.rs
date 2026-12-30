//! Stores a calibration and activates it, or restores the previous state.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

use cf31_calib::panel::find;
use cf31_calib::{Matrix, PROPERTY};

use crate::{device, store};

#[derive(Debug)]
pub enum Failure {
    /// Failed before anything was written.
    Unchanged(io::Error),
    /// Failed later, the previous calibration is active again.
    RolledBack(io::Error),
    /// Failed later, and restoring failed as well (second error).
    Broken(io::Error, io::Error),
}

/// The parts that need the real machine.
pub trait Host {
    /// Fails if the panel cannot be identified.
    fn check(&self) -> io::Result<()>;
    /// Makes udev read the rules again and reconnects the panel.
    fn activate(&self) -> io::Result<()>;
    /// Value of the calibration property on the connected panel.
    fn active_value(&self) -> io::Result<Option<String>>;
}

/// Stores `wanted`, or removes the calibration for `None`.
pub fn run(host: &impl Host, path: &Path, wanted: Option<&Matrix>) -> Result<(), Failure> {
    host.check().map_err(Failure::Unchanged)?;
    let previous = store::read(path).map_err(Failure::Unchanged)?;
    // Unknown if the panel is disconnected right now, which a new attempt may fix.
    let active_before = host.active_value().ok();
    let content = wanted.map(store::rule);

    let result = store::write(path, content.as_deref().map(str::as_bytes))
        .and_then(|()| host.activate())
        .and_then(|()| verify(host, wanted));
    let Err(error) = result else { return Ok(()) };

    let undo = store::write(path, previous.as_deref())
        .and_then(|()| host.activate())
        .and_then(|()| host.active_value())
        .and_then(|active| match active_before {
            Some(before) if before != active => {
                Err(io::Error::other("the previous value is not active again"))
            }
            Some(_) => Ok(()),
            None => Err(io::Error::other("the previous value is unknown")),
        });
    match undo {
        Ok(()) => Err(Failure::RolledBack(error)),
        Err(undo) => Err(Failure::Broken(error, undo)),
    }
}

fn verify(host: &impl Host, wanted: Option<&Matrix>) -> io::Result<()> {
    let active = host.active_value()?;
    match wanted {
        Some(matrix) if active.as_deref() != Some(&matrix.to_string()) => {
            Err(io::Error::other(format!(
                "udev reports {} instead of the new value",
                active.as_deref().unwrap_or("nothing")
            )))
        }
        // After a reset another rule of the administrator may still set a value.
        _ => Ok(()),
    }
}

pub struct SystemHost;

fn udevadm(args: &[&str]) -> io::Result<String> {
    let output = Command::new("/usr/bin/udevadm")
        .args(args)
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null())
        .output()?;
    if !output.status.success() {
        let text = String::from_utf8_lossy(&output.stderr);
        return Err(io::Error::other(format!(
            "udevadm {}: {}",
            args[0],
            text.trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

impl Host for SystemHost {
    fn check(&self) -> io::Result<()> {
        find(device::USB_DEVICES.as_ref())?;
        Ok(())
    }

    fn activate(&self) -> io::Result<()> {
        udevadm(&["control", "--reload"])?;
        device::reconnect(&find(device::USB_DEVICES.as_ref())?)?;
        udevadm(&["settle", "--timeout=10"]).map(drop)
    }

    fn active_value(&self) -> io::Result<Option<String>> {
        let node = find(device::USB_DEVICES.as_ref())?
            .event_node()
            .and_then(|p| p.file_name()?.to_str().map(|n| format!("/dev/input/{n}")))
            .ok_or_else(|| io::Error::other("the touch panel has no event node"))?;
        let properties = udevadm(&["info", "--query=property", "--name", &node])?;
        Ok(properties
            .lines()
            .find_map(|l| l.strip_prefix(PROPERTY)?.strip_prefix('=').map(Into::into)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tempdir;
    use std::cell::Cell;
    use std::path::PathBuf;

    /// Applies the rule file like udev would. Activations listed in `broken` fail.
    struct Fake {
        path: PathBuf,
        missing: bool,
        ignores_rule: bool,
        sticks: bool,
        broken: &'static [usize],
        activations: Cell<usize>,
    }

    impl Host for Fake {
        fn check(&self) -> io::Result<()> {
            if self.missing {
                Err(io::Error::other("no panel"))
            } else {
                Ok(())
            }
        }
        fn activate(&self) -> io::Result<()> {
            let n = self.activations.get();
            self.activations.set(n + 1);
            if self.broken.contains(&n) {
                Err(io::Error::other("bind"))
            } else {
                Ok(())
            }
        }
        fn active_value(&self) -> io::Result<Option<String>> {
            if self.sticks && self.activations.get() > 0 {
                return Ok(Some("stale".into()));
            }
            if self.ignores_rule {
                return Ok(None);
            }
            let content = store::read(&self.path)?.unwrap_or_default();
            let text = String::from_utf8(content).unwrap();
            Ok(text
                .split(&format!("{PROPERTY}}}=\""))
                .nth(1)
                .map(|t| t.split('"').next().unwrap().into()))
        }
    }

    fn fake(name: &str) -> Fake {
        let path = tempdir(name).join("99-test.rules");
        Fake {
            path,
            missing: false,
            ignores_rule: false,
            sticks: false,
            broken: &[],
            activations: Cell::new(0),
        }
    }

    fn matrix(offset: f64) -> Matrix {
        Matrix::new([1.0, 0.0, offset, 0.0, 1.0, 0.0]).unwrap()
    }

    #[test]
    fn set_and_reset() {
        let host = fake("ok");
        run(&host, &host.path, Some(&matrix(0.1))).unwrap();
        assert_eq!(
            store::read(&host.path).unwrap().unwrap(),
            store::rule(&matrix(0.1)).as_bytes()
        );
        run(&host, &host.path, None).unwrap();
        assert_eq!(store::read(&host.path).unwrap(), None);
    }

    #[test]
    fn missing_panel_changes_nothing() {
        let host = Fake {
            missing: true,
            ..fake("missing")
        };
        assert!(matches!(
            run(&host, &host.path, Some(&matrix(0.1))),
            Err(Failure::Unchanged(_))
        ));
        assert_eq!(store::read(&host.path).unwrap(), None);
        assert_eq!(host.activations.get(), 0);
    }

    #[test]
    fn failed_activation_restores_the_previous_rule() {
        let host = Fake {
            broken: &[0],
            ..fake("rollback")
        };
        store::write(&host.path, Some(b"previous")).unwrap();
        assert!(matches!(
            run(&host, &host.path, Some(&matrix(0.1))),
            Err(Failure::RolledBack(_))
        ));
        assert_eq!(store::read(&host.path).unwrap().unwrap(), b"previous");
        assert_eq!(host.activations.get(), 2);
    }

    #[test]
    fn failed_reset_restores_the_previous_rule() {
        let host = Fake {
            broken: &[0],
            ..fake("reset")
        };
        store::write(&host.path, Some(b"previous")).unwrap();
        assert!(matches!(
            run(&host, &host.path, None),
            Err(Failure::RolledBack(_))
        ));
        assert_eq!(store::read(&host.path).unwrap().unwrap(), b"previous");
    }

    #[test]
    fn ignored_rule_is_rolled_back_to_no_file() {
        let host = Fake {
            ignores_rule: true,
            ..fake("ignored")
        };
        assert!(matches!(
            run(&host, &host.path, Some(&matrix(0.1))),
            Err(Failure::RolledBack(_))
        ));
        assert_eq!(store::read(&host.path).unwrap(), None);
    }

    #[test]
    fn failed_rollback_is_reported() {
        let host = Fake {
            broken: &[0, 1],
            ..fake("broken")
        };
        assert!(matches!(
            run(&host, &host.path, Some(&matrix(0.1))),
            Err(Failure::Broken(..))
        ));
        assert_eq!(store::read(&host.path).unwrap(), None);
    }

    #[test]
    fn rollback_without_effect_is_reported() {
        let host = Fake {
            sticks: true,
            ..fake("sticks")
        };
        assert!(matches!(
            run(&host, &host.path, Some(&matrix(0.1))),
            Err(Failure::Broken(..))
        ));
        assert_eq!(store::read(&host.path).unwrap(), None);
    }
}
