//! Watches whether KWin keeps the calibration of the touchscreen.

use crate::command::run;

const KWIN: &str = "org.kde.KWin";
const ROOT: &str = "/org/kde/KWin/InputDevice";

fn get(path: &str, interface: &str, name: &str) -> Option<String> {
    let args = [
        "--user",
        "--timeout=5",
        "get-property",
        KWIN,
        path,
        interface,
        name,
    ];
    run("/usr/bin/busctl", &args).ok()
}

/// Names from `as 2 "event3" "event7"`.
fn names(reply: &str) -> Vec<&str> {
    reply.split('"').skip(1).step_by(2).collect()
}

/// Name and calibration of every touchscreen.
pub type Calibrations = Vec<(String, String)>;

/// `None` if KWin does not answer.
pub fn calibrations() -> Option<Calibrations> {
    let list = get(ROOT, "org.kde.KWin.InputDeviceManager", "devicesSysNames")?;
    let mut found = Vec::new();
    for name in names(&list) {
        let path = format!("{ROOT}/{name}");
        let property = |name| get(&path, "org.kde.KWin.InputDevice", name);
        if property("touch")?.trim() == "b true" {
            found.push((name.into(), property("calibrationMatrix")?));
        }
    }
    found.sort();
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_device_list() {
        assert_eq!(names("as 2 \"event3\" \"event7\"\n"), ["event3", "event7"]);
        assert!(names("as 0\n").is_empty());
        assert!(names("").is_empty());
    }
}
