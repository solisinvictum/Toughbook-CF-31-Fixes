//! Font smoothing for Qt, GTK and everything else that uses fontconfig.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::command::run;

const KDE: [&str; 3] = ["XftAntialias", "XftSubPixel", "XftHintStyle"];
const GTK: [&str; 3] = ["font-antialiasing", "font-rgba-order", "font-hinting"];
const GTK_SCHEMA: &str = "org.gnome.desktop.interface";
const GTK_PATH: &str = "/org/gnome/desktop/interface";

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

fn config() -> Option<PathBuf> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    absolute("XDG_CONFIG_HOME").or_else(|| Some(absolute("HOME")?.join(".config")))
}

fn rules(config: &Path) -> PathBuf {
    config.join("fontconfig/conf.d/90-cf31-display.conf")
}

/// The settings of the user from before the first change.
fn backup(config: &Path) -> PathBuf {
    config.join("cf31-display/fonts-before.json")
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
    decode(&fs::read_to_string(rules(&config()?)).ok()?)
}

/// Replaces a file atomically.
fn write_file(path: &Path, content: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    // Two open windows must not share the file.
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = fs::write(&temp, content).and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn remove_file(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Value in the group General. `kreadconfig6` would also return the defaults
/// of the system, which must not become settings of the user.
fn kde_value(kdeglobals: &str, key: &str) -> Option<String> {
    kdeglobals
        .lines()
        .map(str::trim)
        .skip_while(|l| *l != "[General]")
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().into())
}

/// What the user has set, keys without a value are missing.
fn current(config: &Path) -> io::Result<Map<String, Value>> {
    let kdeglobals = match fs::read_to_string(config.join("kdeglobals")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        other => other?,
    };
    let kde = KDE.map(|key| (key, kde_value(&kdeglobals, key)));
    // Empty for a default. Without dconf there are no settings to keep.
    let gtk = GTK.map(|key| {
        let value = run("/usr/bin/dconf", &["read", &format!("{GTK_PATH}/{key}")]);
        let value = value.ok().map(|v| v.trim().to_string());
        (key, value.filter(|v| !v.is_empty()))
    });
    Ok(kde
        .into_iter()
        .chain(gtk)
        .filter_map(|(key, value)| Some((key.into(), value?.into())))
        .collect())
}

fn values((smoothing, hinting): (Smoothing, Hinting)) -> Map<String, Value> {
    let hint = hinting.name();
    let grey = smoothing == Smoothing::Grey;
    let order = if smoothing == Smoothing::Bgr {
        "bgr"
    } else {
        "rgb"
    };
    let kde = [
        "true".into(),
        smoothing.name().into(),
        format!("hint{hint}"),
    ];
    let gtk = [if grey { "grayscale" } else { "rgba" }, order, hint].map(String::from);
    let keys = KDE.into_iter().chain(GTK).map(String::from);
    keys.zip(kde.into_iter().chain(gtk).map(Value::from))
        .collect()
}

/// Sets all keys, those without a value go back to the default.
fn set(values: &Map<String, Value>) -> Result<(), String> {
    let value = |key| values.get(key).and_then(Value::as_str);
    let mut result = Ok(());
    for key in KDE {
        let mut args = vec!["--file", "kdeglobals", "--group", "General", "--key", key];
        args.push(value(key).unwrap_or("--delete"));
        if let Err(e) = run("/usr/bin/kwriteconfig6", &args) {
            result = Err(e);
        }
    }
    // Only GTK programs need this, gsettings may be missing.
    for key in GTK {
        let done = match value(key) {
            Some(value) => run("/usr/bin/gsettings", &["set", GTK_SCHEMA, key, value]),
            None => run("/usr/bin/gsettings", &["reset", GTK_SCHEMA, key]),
        };
        if let Err(e) = done {
            eprintln!("{e}");
        }
    }
    result
}

/// Applies to programs started afterwards.
pub fn write(fonts: Fonts) -> Result<(), String> {
    write_in(&config().ok_or("no home directory")?, fonts)
}

fn write_in(config: &Path, fonts: Fonts) -> Result<(), String> {
    let text = |e: io::Error| e.to_string();
    let (rules, backup) = (rules(config), backup(config));
    // The app shows what the rules say, so they only change after the rest worked.
    if let Some(fonts) = fonts {
        // With rules, the values are already those of this app.
        if !rules.exists() && !backup.exists() {
            let before = Value::from(current(config).map_err(text)?);
            write_file(&backup, &before.to_string()).map_err(text)?;
        }
        set(&values(fonts))?;
        write_file(&rules, &encode(fonts)).map_err(text)
    } else {
        // Missing if the settings come from version 1.0.0-1.
        let before = match fs::read_to_string(&backup) {
            Ok(json) => serde_json::from_str(&json).map_err(|e| e.to_string())?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Map::new(),
            Err(e) => return Err(text(e)),
        };
        set(&before)?;
        remove_file(&rules).map_err(text)?;
        remove_file(&backup).map_err(text)
    }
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
    #[test]
    fn finds_only_keys_of_the_user() {
        let file = "[Other]\nXftSubPixel=bgr\n\n[General]\nXftHintStyle=hintfull\n[KDE]\nXftAntialias=false\n";
        assert_eq!(kde_value(file, "XftHintStyle"), Some("hintfull".into()));
        assert_eq!(kde_value(file, "XftSubPixel"), None);
        assert_eq!(kde_value(file, "XftAntialias"), None);
        assert_eq!(kde_value("", "XftAntialias"), None);
    }

    /// Changes the settings of the user who runs it, only for a container.
    #[test]
    #[ignore = "needs kwriteconfig6, gsettings, dconf and a D-Bus session"]
    fn gives_back_the_settings_of_the_user() {
        let config = config().unwrap();
        let gtk = |value| run("/usr/bin/gsettings", &["set", GTK_SCHEMA, GTK[2], value]).unwrap();
        fs::create_dir_all(&config).unwrap();
        fs::write(
            config.join("kdeglobals"),
            "[General]\nXftHintStyle=hintfull\n",
        )
        .unwrap();
        gtk("full");
        let before = current(&config).unwrap();
        assert_eq!(before.len(), 2);

        write(Some((Smoothing::Rgb, Hinting::Slight))).unwrap();
        assert_eq!(read(), Some((Smoothing::Rgb, Hinting::Slight)));
        write(Some((Smoothing::Grey, Hinting::None))).unwrap();
        assert_eq!(current(&config).unwrap().len(), 6);

        write(None).unwrap();
        assert_eq!(current(&config).unwrap(), before);
        assert!(!rules(&config).exists() && !backup(&config).exists());
    }
}
