//! Runs as root, through pkexec or the pacman hook.
//!
//! `on` creates the changed copy of the Qt library, `off` removes it and
//! `sync` recreates it after an update of Qt if it was switched on.

mod patch;

use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: cf31-display-helper on | off | sync";
const SOURCE: &str = "/usr/lib/libQt6WaylandClient.so.6";
/// Only root can write here. The app and the session script know the path too.
const STATE: &str = "/var/lib/cf31-display";
const LIBRARY: &str = "qt/libQt6WaylandClient.so.6";
const ENABLED: &str = "enabled";
const LOCK: &str = "/run/cf31-display.lock";

/// Held until the process ends, waits for a call that is still running.
fn lock() -> io::Result<File> {
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(LOCK)?;
    file.lock()?;
    Ok(file)
}

/// Also on the disk, so that an old copy does not return after a power loss.
fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => path.parent().map_or(Ok(()), |p| File::open(p)?.sync_all()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Replaces a file atomically. Running programs keep the old one.
fn write(path: &Path, content: &[u8], mode: u32) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("no parent directory"))?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o755)
        .create(dir)?;
    let temp = path.with_extension("new");
    remove(&temp)?;
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&temp)?;
        file.write_all(content)?;
        file.set_permissions(Permissions::from_mode(mode))?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result?;
    File::open(dir)?.sync_all()
}

fn install(source: &Path, state: &Path) -> Result<(), String> {
    let original = fs::read(source).map_err(|e| format!("{}: {e}", source.display()))?;
    let patched = patch::patch(&original)?;
    write(&state.join(LIBRARY), &patched, 0o755).map_err(|e| e.to_string())
}

fn run(command: &str, source: &Path, state: &Path) -> Result<(), String> {
    let text = |e: io::Error| e.to_string();
    let enabled = state.join(ENABLED);
    match command {
        "on" => {
            // The session only uses the library while the marker exists.
            install(source, state)?;
            write(&enabled, b"", 0o644).map_err(text)
        }
        "off" => {
            remove(&enabled).map_err(text)?;
            remove(&state.join(LIBRARY)).map_err(text)
        }
        "sync" if enabled.exists() => install(source, state).map_err(|e| {
            // A copy of an older Qt must not be used with the new one.
            match remove(&state.join(LIBRARY)) {
                Ok(()) => format!("{e}. KDE draws softer below 100 % until this is fixed"),
                Err(r) => format!("{e}, and the old copy cannot be removed: {r}"),
            }
        }),
        "sync" => remove(&state.join(LIBRARY)).map_err(text),
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let command = match args.as_slice() {
        [one] => one.to_str().unwrap_or_default(),
        _ => "",
    };
    // SAFETY: no arguments and no memory involved.
    let root = unsafe { libc::geteuid() } == 0;
    let result = if root {
        lock()
            .map_err(|e| format!("{LOCK}: {e}"))
            .and_then(|_lock| run(command, SOURCE.as_ref(), STATE.as_ref()))
    } else {
        Err("must run as root".into())
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let _ = writeln!(io::stderr(), "cf31-display: {e}");
            ExitCode::from(3)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_removes_an_outdated_copy() {
        let dir = std::env::temp_dir().join(format!("cf31-display-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let library = dir.join(LIBRARY);
        let source = dir.join("unknown.so");
        write(&source, b"something else", 0o644).unwrap();

        assert!(run("on", &source, &dir).is_err());
        assert!(!dir.join(ENABLED).exists() && !library.exists());

        write(&library, b"old", 0o755).unwrap();
        run("sync", &source, &dir).unwrap();
        assert!(!library.exists(), "not switched on, a leftover goes away");

        write(&library, b"old", 0o755).unwrap();
        write(&dir.join(ENABLED), b"", 0o644).unwrap();
        assert!(run("sync", &source, &dir).is_err());
        assert!(!library.exists());
        assert!(dir.join(ENABLED).exists(), "the next update may fit again");

        run("off", &source, &dir).unwrap();
        run("off", &source, &dir).unwrap();
        assert!(!dir.join(ENABLED).exists());
        assert!(run("", &source, &dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
