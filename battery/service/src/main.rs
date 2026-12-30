//! Copies the battery registers of the embedded controller to a file that
//! every user can read and keeps the history. It only reads from the controller.

use cf31_battery_core::{Date, Entry, HISTORY_FILE, INTERVAL, REGISTERS, SNAPSHOT_FILE, Snapshot, history};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

const CONTROLLER: &str = "/sys/kernel/debug/ec/ec0/io";
const VENDOR: &str = "/sys/class/dmi/id/sys_vendor";
const PRODUCT: &str = "/sys/class/dmi/id/product_name";

type Registers = [u8; REGISTERS];

fn main() {
    if let Err(error) = check_model() {
        eprintln!("{error}");
        std::process::exit(1);
    }
    let mut last_error = String::new();
    loop {
        // The same error is reported only once.
        let error = update().err().map(|e| e.to_string()).unwrap_or_default();
        if error != last_error {
            if error.is_empty() {
                eprintln!("reading works again");
            } else {
                eprintln!("{error}");
            }
            last_error = error;
        }
        sleep(Duration::from_secs(INTERVAL));
    }
}

/// The registers have a different meaning on other devices.
fn check_model() -> Result<(), String> {
    let read = |path| fs::read_to_string(path).unwrap_or_default();
    let (vendor, product) = (read(VENDOR), read(PRODUCT));
    if is_cf31(&vendor, &product) {
        Ok(())
    } else {
        Err(format!("not a Toughbook CF-31: {} {}", vendor.trim(), product.trim()))
    }
}

fn is_cf31(vendor: &str, product: &str) -> bool {
    vendor.starts_with("Panasonic") && product.starts_with("CF-31")
}

fn update() -> io::Result<()> {
    let registers = stable(read_controller, || sleep(Duration::from_millis(200)))?;
    let snapshot = Snapshot::parse(&registers)
        .ok_or_else(|| io::Error::other("the controller returned no valid data"))?;
    replace(Path::new(SNAPSHOT_FILE), &registers)?;
    update_history(Path::new(HISTORY_FILE), &snapshot, today()?)
}

fn read_controller() -> io::Result<Registers> {
    let mut registers = [0; REGISTERS];
    File::open(CONTROLLER)
        .and_then(|mut f| f.read_exact(&mut registers))
        .map_err(|e| io::Error::new(e.kind(), format!("{CONTROLLER}: {e}")))?;
    Ok(registers)
}

/// The controller may change a value between its two bytes, so two readings have to match.
fn stable(
    mut read: impl FnMut() -> io::Result<Registers>,
    mut pause: impl FnMut(),
) -> io::Result<Registers> {
    let mut last = read()?;
    for _ in 0..10 {
        pause();
        let next = read()?;
        // Only the flags and the batteries count.
        if next[0x08] == last[0x08] && next[0x10..] == last[0x10..] {
            return Ok(next);
        }
        last = next;
    }
    Err(io::Error::other("the values of the controller keep changing"))
}

fn update_history(path: &Path, snapshot: &Snapshot, today: Date) -> io::Result<()> {
    let mut entries = match fs::read_to_string(path) {
        Ok(text) => history::parse(&text),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    let mut changed = false;
    for battery in snapshot.batteries.iter().flatten() {
        if let Some(entry) = Entry::new(today, battery) {
            changed |= history::record(&mut entries, entry);
        }
    }
    if changed { replace(path, history::format(&entries).as_bytes()) } else { Ok(()) }
}

/// Readers see either the old or the new file, also after a power failure.
fn replace(path: &Path, data: &[u8]) -> io::Result<()> {
    let new = path.with_extension("new");
    let write = || {
        let mut file = File::create(&new)?;
        file.set_permissions(fs::Permissions::from_mode(0o644))?;
        file.write_all(data)?;
        file.sync_all()?;
        fs::rename(&new, path)
    };
    write().map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))
}

/// The local date.
fn today() -> io::Result<Date> {
    // SAFETY: both calls only access the given values, and tm may be all zero.
    let tm = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return Err(io::Error::last_os_error());
        }
        tm
    };
    u16::try_from(tm.tm_year + 1900)
        .ok()
        .and_then(|year| Date::new(year, tm.tm_mon as u8 + 1, tm.tm_mday as u8))
        .ok_or_else(|| io::Error::other("the system date is invalid"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL: &Registers = include_bytes!("../../core/testdata/ec.bin");

    #[test]
    fn accepts_only_the_cf31() {
        assert!(is_cf31("Panasonic Corporation\n", "CF-31WBLEHMG\n"));
        assert!(!is_cf31("Panasonic Corporation\n", "CF-19\n"));
        assert!(!is_cf31("LENOVO\n", "CF-31\n"));
    }

    #[test]
    fn waits_for_two_equal_readings() {
        let mut count = 0;
        let changing = |until: u8| {
            move || {
                count += 1;
                let mut r = *REAL;
                r[0x38] = count.min(until);
                // Not about the battery, may change all the time.
                r[0x04] = count;
                Ok(r)
            }
        };
        assert_eq!(stable(changing(3), || ()).unwrap()[0x38], 3);
        assert!(stable(changing(99), || ()).is_err());
    }

    #[test]
    fn writes_the_history_once_per_day() {
        let dir = std::env::temp_dir().join(format!("cf31-battery-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.csv");
        let snapshot = Snapshot::parse(REAL).unwrap();
        let day = |d| Date::new(2026, 12, d).unwrap();
        for d in [30, 30, 31] {
            update_history(&path, &snapshot, day(d)).unwrap();
        }
        assert_eq!(history::parse(&fs::read_to_string(&path).unwrap()).len(), 2);
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o644);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn knows_the_date() {
        assert!(today().unwrap().year >= 2026);
    }
}
