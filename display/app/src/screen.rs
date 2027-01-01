//! Reads and sets the scale of the built-in screen through KScreen.

use std::thread::sleep;
use std::time::Duration;

use serde_json::Value;

use crate::command::run;

const TOOL: &str = "/usr/bin/kscreen-doctor";

/// Scale in steps of 1/120, the unit Wayland uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd)]
pub struct Scale(pub u32);

impl Scale {
    pub const FULL: Self = Self(120);
    pub const MIN: Self = Self(60);
    /// Steps where 1024x768 has a virtual size without rounding.
    pub const EVEN: [Self; 5] = [Self(120), Self(96), Self(80), Self(64), Self(60)];

    pub fn factor(self) -> f64 {
        f64::from(self.0) / 120.0
    }

    pub fn percent(self) -> f64 {
        self.factor() * 100.0
    }

    /// Size of the desktop, KWin rounds up.
    pub fn virtual_size(self, (width, height): (u32, u32)) -> (u32, u32) {
        let scaled = |v: u32| (v * 120).div_ceil(self.0);
        (scaled(width), scaled(height))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub name: String,
    /// Pixels of the panel, already rotated.
    pub size: (u32, u32),
    pub scale: Scale,
}

fn parse(json: &str) -> Option<Screen> {
    let root: Value = serde_json::from_str(json).ok()?;
    let mut outputs = root["outputs"]
        .as_array()?
        .iter()
        .filter(|o| o["enabled"] == true && o["connected"] == true);
    let output = outputs.find(|o| {
        o["name"]
            .as_str()
            .is_some_and(|n| n.starts_with("LVDS") || n.starts_with("eDP"))
    })?;
    let mode = output["modes"]
        .as_array()?
        .iter()
        .find(|m| m["id"] == output["currentModeId"])?;
    let side = |name: &str| u32::try_from(mode["size"][name].as_u64()?).ok();
    let mut size = (side("width")?, side("height")?);
    // 2 and 8 are the quarter turns.
    if matches!(output["rotation"].as_u64(), Some(2 | 8)) {
        size = (size.1, size.0);
    }
    let scale = (output["scale"].as_f64()? * 120.0).round();
    if size.0 == 0 || size.1 == 0 || !(12.0..=1200.0).contains(&scale) {
        return None;
    }
    Some(Screen {
        name: output["name"].as_str()?.into(),
        size,
        scale: Scale(scale as u32),
    })
}

pub fn read() -> Result<Screen, String> {
    parse(&run(TOOL, &["-j"])?).ok_or_else(|| "LVDS/eDP: ?".into())
}

/// Sets the scale and waits until KWin reports it.
pub fn set(screen: &Screen, scale: Scale) -> Result<(), String> {
    let setting = format!("output.{}.scale.{:.6}", screen.name, scale.factor());
    run(TOOL, &[&setting])?;
    let mut last = Err(String::new());
    for _ in 0..10 {
        last = read();
        if last
            .as_ref()
            .is_ok_and(|s| s.name == screen.name && s.scale == scale)
        {
            return Ok(());
        }
        sleep(Duration::from_millis(100));
    }
    Err(match last {
        Ok(other) => format!("KWin: {} {:.1} %", other.name, other.scale.percent()),
        Err(e) => e,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANEL: (u32, u32) = (1024, 768);

    #[test]
    fn sizes_match_those_seen_on_the_device() {
        let sizes = Scale::EVEN.map(|s| s.virtual_size(PANEL));
        assert_eq!(
            sizes,
            [
                (1024, 768),
                (1280, 960),
                (1536, 1152),
                (1920, 1440),
                (2048, 1536)
            ]
        );
        assert_eq!(Scale(90).virtual_size(PANEL), (1366, 1024));
    }

    #[test]
    fn even_steps_are_complete() {
        let even: Vec<_> = (60..=120)
            .rev()
            .filter(|n| 1024 * 120 % n == 0 && 768 * 120 % n == 0)
            .map(Scale)
            .collect();
        assert_eq!(even, Scale::EVEN);
    }

    #[test]
    fn finds_the_builtin_screen() {
        let output = |name: &str, enabled: bool, rotation: u32| {
            format!(
                r#"{{"name":"{name}","enabled":{enabled},"connected":true,"currentModeId":"1",
                "rotation":{rotation},"scale":0.8,
                "modes":[{{"id":"1","size":{{"width":1024,"height":768}}}}]}}"#
            )
        };
        let all = |list: &[String]| parse(&format!(r#"{{"outputs":[{}]}}"#, list.join(",")));
        let screen = all(&[output("HDMI-A-1", true, 1), output("LVDS-1", true, 1)]).unwrap();
        assert_eq!(screen.name, "LVDS-1");
        assert_eq!(screen.size, PANEL);
        assert_eq!(screen.scale, Scale(96));
        let turned = all(&[output("LVDS-1", true, 2)]).unwrap();
        assert_eq!(turned.size, (768, 1024));
        assert_eq!(all(&[output("LVDS-1", false, 1)]), None);
        assert_eq!(all(&[output("HDMI-A-1", true, 1)]), None);
        assert_eq!(parse("{}"), None);
    }
}
