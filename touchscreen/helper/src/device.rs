//! Reconnects the touch panel.

use std::fs;
use std::io;
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use cf31_calib::panel::{Interface, find};

const DRIVER: &str = "/sys/bus/usb/drivers/usbhid";
pub const USB_DEVICES: &str = cf31_calib::panel::USB_DEVICES;

/// Unbinds and binds the driver, then waits for the new event node.
pub fn reconnect(panel: &Interface) -> io::Result<()> {
    // The name may belong to another device by now.
    if find(Path::new(USB_DEVICES))? != *panel {
        return Err(io::Error::other("the touch panel has changed"));
    }
    if panel.path().join("driver").exists() {
        fs::write(Path::new(DRIVER).join("unbind"), panel.name())?;
        sleep(Duration::from_millis(300));
    }
    let mut result = Ok(());
    for _ in 0..3 {
        result = fs::write(Path::new(DRIVER).join("bind"), panel.name());
        if result.is_ok() || panel.path().join("driver").exists() {
            break;
        }
        sleep(Duration::from_millis(500));
    }
    if !panel.path().join("driver").exists() {
        result?;
    }
    let start = Instant::now();
    while panel.event_node().is_none() {
        if start.elapsed() > Duration::from_secs(5) {
            return Err(io::Error::other("the touch panel did not come back"));
        }
        sleep(Duration::from_millis(50));
    }
    Ok(())
}
