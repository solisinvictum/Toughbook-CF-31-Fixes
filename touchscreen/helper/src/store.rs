//! The rule file with the stored calibration.

use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

use cf31_calib::{Matrix, PROPERTY, USB_PRODUCT, USB_VENDOR};

const LOCK_PATH: &str = "/run/cf31-touchscreen.lock";
const MAX_SIZE: u64 = 64 * 1024;

/// Held until the process ends, so two calls cannot interleave.
pub fn lock() -> io::Result<File> {
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(LOCK_PATH)?;
    file.try_lock()?;
    Ok(file)
}

pub fn rule(matrix: &Matrix) -> String {
    format!(
        "# Written by cf31-touchscreen, changes will be overwritten.\n\
         ACTION!=\"remove\", SUBSYSTEM==\"input\", KERNEL==\"event*\", \
         ATTRS{{idVendor}}==\"{USB_VENDOR}\", ATTRS{{idProduct}}==\"{USB_PRODUCT}\", \
         ENV{{{PROPERTY}}}=\"{matrix}\"\n"
    )
}

/// Current content, `None` if there is no calibration.
pub fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("rule path is not a regular file"));
    }
    let mut content = Vec::new();
    file.take(MAX_SIZE + 1).read_to_end(&mut content)?;
    if content.len() as u64 > MAX_SIZE {
        return Err(io::Error::other("rule file is too large"));
    }
    Ok(Some(content))
}

/// Replaces the file atomically, or removes it for `None`.
pub fn write(path: &Path, content: Option<&[u8]>) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("rule path has no parent"))?;
    match content {
        None => remove_if_exists(path)?,
        Some(content) => {
            // udev ignores the name because it does not end in .rules.
            let temp = path.with_extension("tmp");
            remove_if_exists(&temp)?;
            let result = write_new(&temp, content).and_then(|()| fs::rename(&temp, path));
            if result.is_err() {
                let _ = fs::remove_file(&temp);
            }
            result?;
        }
    }
    File::open(dir)?.sync_all()
}

fn write_new(path: &Path, content: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(path)?;
    file.write_all(content)?;
    // The mode above is subject to the umask.
    file.set_permissions(Permissions::from_mode(0o644))?;
    file.sync_all()
}

fn remove_if_exists(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
pub use tests::tempdir;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_matches_the_format_tested_on_the_device() {
        let m = Matrix::new([1.0, 0.0, 0.15, 0.0, 1.0, 0.0]).unwrap();
        assert_eq!(
            rule(&m).lines().nth(1).unwrap(),
            "ACTION!=\"remove\", SUBSYSTEM==\"input\", KERNEL==\"event*\", \
             ATTRS{idVendor}==\"0430\", ATTRS{idProduct}==\"056a\", \
             ENV{LIBINPUT_CALIBRATION_MATRIX}=\"1.000000 0.000000 0.150000 0.000000 1.000000 0.000000\""
        );
    }

    #[test]
    fn rule_can_be_read_back() {
        let m = Matrix::new([1.01, -0.01, 0.15, 0.0, 0.98, -0.02]).unwrap();
        assert_eq!(cf31_calib::parse_rule(&rule(&m)), Some(m));
        assert_eq!(cf31_calib::parse_rule("# nothing"), None);
    }

    #[test]
    fn write_read_remove() {
        let dir = tempdir("store");
        let path = dir.join("99-test.rules");
        assert_eq!(read(&path).unwrap(), None);
        fs::write(path.with_extension("tmp"), "stale").unwrap();
        write(&path, Some(b"one")).unwrap();
        write(&path, Some(b"two")).unwrap();
        assert_eq!(read(&path).unwrap().as_deref(), Some(&b"two"[..]));
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o644
        );
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        write(&path, None).unwrap();
        write(&path, None).unwrap();
        assert_eq!(read(&path).unwrap(), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn does_not_follow_a_symlink() {
        let dir = tempdir("symlink");
        let (path, other) = (dir.join("99-test.rules"), dir.join("other"));
        fs::write(&other, "keep").unwrap();
        std::os::unix::fs::symlink(&other, &path).unwrap();
        assert!(read(&path).is_err());
        write(&path, Some(b"new")).unwrap();
        assert_eq!(fs::read(&other).unwrap(), b"keep");
        fs::remove_dir_all(dir).unwrap();
    }

    pub fn tempdir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("cf31-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}
