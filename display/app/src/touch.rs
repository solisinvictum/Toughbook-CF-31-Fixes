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

/// Calibration of every touchscreen, empty if there is none.
pub fn calibrations() -> Vec<String> {
    let list = get(ROOT, "org.kde.KWin.InputDeviceManager", "devicesSysNames").unwrap_or_default();
    let mut found: Vec<String> = names(&list)
        .into_iter()
        .filter_map(|name| {
            let path = format!("{ROOT}/{name}");
            let property = |name| get(&path, "org.kde.KWin.InputDevice", name);
            (property("touch")?.trim() == "b true").then(|| property("calibrationMatrix"))?
        })
        .collect();
    found.sort();
    found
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
