//! Finds the touch panel in sysfs and reconnects it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use cf31_calib::{USB_PRODUCT, USB_PRODUCT_MOUSE, USB_VENDOR};

const DRIVER: &str = "/sys/bus/usb/drivers/usbhid";
pub const USB_DEVICES: &str = "/sys/bus/usb/devices";

/// USB interface of the panel, for example `3-1.6:1.0`.
#[derive(Clone, Debug, PartialEq)]
pub struct Interface {
    name: String,
    path: PathBuf,
}

fn attr(path: &Path, name: &str) -> String {
    fs::read_to_string(path.join(name))
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn is_product(device: &Path, product: &str) -> bool {
    attr(device, "idVendor") == USB_VENDOR && attr(device, "idProduct") == product
}

/// Requires exactly one HID interface with the ID of the panel.
pub fn find(usb_devices: &Path) -> io::Result<Interface> {
    let mut found = Vec::new();
    let mut mouse_mode = false;
    for entry in fs::read_dir(usb_devices)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        // Interfaces are called <device>:<config>.<interface>.
        let Some((device, _)) = name.split_once(':') else {
            continue;
        };
        let device = usb_devices.join(device);
        mouse_mode |= is_product(&device, USB_PRODUCT_MOUSE);
        if is_product(&device, USB_PRODUCT) && attr(&entry.path(), "bInterfaceClass") == "03" {
            found.push(Interface {
                name,
                path: entry.path(),
            });
        }
    }
    match (found.len(), mouse_mode) {
        (1, _) => Ok(found.remove(0)),
        (0, true) => Err(io::Error::other(
            "the panel works as a mouse, set \"Touchscreen Mode\" to \"Tablet Mode\" in the BIOS",
        )),
        (0, false) => Err(io::Error::other("touch panel not found")),
        _ => Err(io::Error::other("more than one touch panel found")),
    }
}

impl Interface {
    /// sysfs path of the event node, if the panel is connected and has X and Y.
    pub fn event_node(&self) -> Option<PathBuf> {
        let children = |path: &Path| -> Vec<PathBuf> {
            fs::read_dir(path)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .collect()
        };
        let starts = |path: &Path, prefix: &str| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix))
        };
        children(&self.path)
            .iter()
            .flat_map(|hid| children(&hid.join("input")))
            .filter(|input| starts(input, "input") && has_xy(&attr(input, "capabilities/abs")))
            .flat_map(|input| children(&input))
            .find(|node| starts(node, "event"))
    }

    /// Unbinds and binds the driver, then waits for the new event node.
    pub fn reconnect(&self) -> io::Result<()> {
        // The name may belong to another device by now.
        if find(Path::new(USB_DEVICES))? != *self {
            return Err(io::Error::other("the touch panel has changed"));
        }
        if self.path.join("driver").exists() {
            fs::write(Path::new(DRIVER).join("unbind"), &self.name)?;
            sleep(Duration::from_millis(300));
        }
        let mut result = Ok(());
        for _ in 0..3 {
            result = fs::write(Path::new(DRIVER).join("bind"), &self.name);
            if result.is_ok() || self.path.join("driver").exists() {
                break;
            }
            sleep(Duration::from_millis(500));
        }
        if !self.path.join("driver").exists() {
            result?;
        }
        let start = Instant::now();
        while self.event_node().is_none() {
            if start.elapsed() > Duration::from_secs(5) {
                return Err(io::Error::other("the touch panel did not come back"));
            }
            sleep(Duration::from_millis(50));
        }
        Ok(())
    }
}

/// `abs` is the hexadecimal capability mask, lowest word last.
fn has_xy(abs: &str) -> bool {
    abs.split_whitespace()
        .last()
        .and_then(|word| u64::from_str_radix(word, 16).ok())
        .is_some_and(|word| word & 0b11 == 0b11)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tempdir;

    fn add(root: &Path, device: &str, product: &str, class: &str) {
        let dev = root.join(device);
        let iface = root.join(format!("{device}:1.0"));
        let input = iface.join("0003:0430:056A.0001/input/input8");
        fs::create_dir_all(&dev).unwrap();
        fs::create_dir_all(input.join("capabilities")).unwrap();
        fs::create_dir_all(input.join("event4")).unwrap();
        fs::write(dev.join("idVendor"), "0430\n").unwrap();
        fs::write(dev.join("idProduct"), format!("{product}\n")).unwrap();
        fs::write(iface.join("bInterfaceClass"), format!("{class}\n")).unwrap();
        fs::write(input.join("capabilities/abs"), "10000000003\n").unwrap();
    }

    #[test]
    fn finds_exactly_one_panel() {
        let root = tempdir("device");
        assert!(find(&root).unwrap_err().to_string().contains("not found"));
        add(&root, "3-1.5", "0502", "03");
        assert!(find(&root).unwrap_err().to_string().contains("Tablet Mode"));
        add(&root, "3-1.4", "056a", "08");
        assert!(find(&root).is_err());
        add(&root, "3-1.6", "056a", "03");
        let panel = find(&root).unwrap();
        assert_eq!(panel.name, "3-1.6:1.0");
        assert!(panel.event_node().unwrap().ends_with("input8/event4"));
        add(&root, "3-1.7", "056a", "03");
        assert!(
            find(&root)
                .unwrap_err()
                .to_string()
                .contains("more than one")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn event_node_needs_x_and_y() {
        assert!(has_xy("10000000003"));
        assert!(has_xy("1 3"));
        assert!(!has_xy("3 0"));
        assert!(!has_xy("1"));
        assert!(!has_xy(""));
    }
}
