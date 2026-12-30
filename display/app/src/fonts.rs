//! Font smoothing for Qt, GTK and everything else that uses fontconfig.

use std::fs;
use std::io;
use std::path::PathBuf;

use crate::command::run;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Smoothing {
    Grey,
    Rgb,
    Bgr,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hinting {
    None,
    Slight,
    Full,
}

/// `None` keeps the settings of the system.
pub type Fonts = Option<(Smoothing, Hinting)>;

impl Smoothing {
    pub const ALL: [Self; 3] = [Self::Grey, Self::Rgb, Self::Bgr];

    fn name(self) -> &'static str {
        match self {
            Self::Grey => "none",
            Self::Rgb => "rgb",
            Self::Bgr => "bgr",
        }
    }
}

impl Hinting {
    pub const ALL: [Self; 3] = [Self::None, Self::Slight, Self::Full];

    fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Slight => "slight",
            Self::Full => "full",
        }
    }
}

fn path() -> Option<PathBuf> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let config = absolute("XDG_CONFIG_HOME").or_else(|| Some(absolute("HOME")?.join(".config")))?;
    Some(config.join("fontconfig/conf.d/90-cf31-display.conf"))
}

fn encode((smoothing, hinting): (Smoothing, Hinting)) -> String {
    let (rgba, hint) = (smoothing.name(), hinting.name());
    format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<!-- Written by cf31-display, changes will be overwritten. -->
<fontconfig>
  <match target="font">
    <edit name="antialias" mode="assign"><bool>true</bool></edit>
    <edit name="rgba" mode="assign"><const>{rgba}</const></edit>
    <edit name="hinting" mode="assign"><bool>{}</bool></edit>
    <edit name="hintstyle" mode="assign"><const>hint{hint}</const></edit>
  </match>
  <match target="pattern">
    <edit name="rgba" mode="assign"><const>{rgba}</const></edit>
    <edit name="hintstyle" mode="assign"><const>hint{hint}</const></edit>
  </match>
</fontconfig>
"#,
        hinting != Hinting::None
    )
}

fn decode(text: &str) -> Fonts {
    Smoothing::ALL
        .into_iter()
        .flat_map(|s| Hinting::ALL.map(|h| (s, h)))
        .find(|&fonts| encode(fonts) == text)
}

pub fn read() -> Fonts {
    decode(&fs::read_to_string(path()?).ok()?)
}

fn write_file(fonts: Fonts) -> io::Result<()> {
    let path = path().ok_or_else(|| io::Error::other("no home directory"))?;
    match fonts {
        Some(fonts) => {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            let temp = path.with_extension("tmp");
            fs::write(&temp, encode(fonts))?;
            fs::rename(temp, path)
        }
        None => match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

/// Applies to programs started afterwards.
pub fn write(fonts: Fonts) -> Result<(), String> {
    let mut result = Ok(());
    let mut kde = |key: &str, value: Option<&str>| {
        let mut args = vec!["--file", "kdeglobals", "--group", "General", "--key", key];
        args.push(value.unwrap_or("--delete"));
        if let Err(e) = run("/usr/bin/kwriteconfig6", &args) {
            result = Err(e);
        }
    };
    kde("XftAntialias", fonts.map(|_| "true"));
    kde("XftSubPixel", fonts.map(|(s, _)| s.name()));
    kde(
        "XftHintStyle",
        fonts.map(|(_, h)| match h {
            Hinting::None => "hintnone",
            Hinting::Slight => "hintslight",
            Hinting::Full => "hintfull",
        }),
    );
    // Only GTK programs need this, gsettings may be missing.
    let gtk = |key: &str, value: Option<&str>| {
        let schema = "org.gnome.desktop.interface";
        let result = match value {
            Some(value) => run("/usr/bin/gsettings", &["set", schema, key, value]),
            None => run("/usr/bin/gsettings", &["reset", schema, key]),
        };
        if let Err(e) = result {
            eprintln!("{e}");
        }
    };
    gtk(
        "font-antialiasing",
        fonts.map(|(s, _)| match s {
            Smoothing::Grey => "grayscale",
            _ => "rgba",
        }),
    );
    gtk(
        "font-rgba-order",
        fonts.map(|(s, _)| match s {
            Smoothing::Bgr => "bgr",
            _ => "rgb",
        }),
    );
    gtk("font-hinting", fonts.map(|(_, h)| h.name()));
    // The app shows what this file says, so it only changes after the rest worked.
    result.and_then(|()| write_file(fonts).map_err(|e| e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        for s in Smoothing::ALL {
            for h in Hinting::ALL {
                assert_eq!(decode(&encode((s, h))), Some((s, h)));
            }
        }
        assert_eq!(decode("<fontconfig/>"), None);
    }
}
