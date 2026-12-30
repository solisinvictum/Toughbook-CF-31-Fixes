//! What the service has stored last.

use std::fs;
use std::io::{ErrorKind, Read};
use std::time::Duration;

use crate::{Entry, HISTORY_FILE, INTERVAL, Lang, SNAPSHOT_FILE, Snapshot, history};

#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub snapshot: Snapshot,
    pub age: Duration,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// There is no file, so the service is not running or cannot read.
    NoData,
    Other(String),
}

impl Reading {
    pub fn load() -> Result<Self, Problem> {
        let mut file = fs::File::open(SNAPSHOT_FILE).map_err(|e| match e.kind() {
            ErrorKind::NotFound => Problem::NoData,
            _ => Problem::Other(format!("{SNAPSHOT_FILE}: {e}")),
        })?;
        let other = |e| Problem::Other(format!("{SNAPSHOT_FILE}: {e}"));
        let mut registers = Vec::new();
        file.read_to_end(&mut registers).map_err(other)?;
        // A time in the future happens when the clock is changed.
        let age = file.metadata().and_then(|m| m.modified()).map_err(other)?;
        let age = age.elapsed().unwrap_or_default();
        let snapshot = Snapshot::parse(&registers)
            .ok_or_else(|| Problem::Other(format!("{SNAPSHOT_FILE}: invalid data")))?;
        Ok(Self { snapshot, age })
    }

    /// The service has missed several readings.
    pub fn is_old(&self) -> bool {
        self.age.as_secs() > 3 * INTERVAL
    }
}

impl Problem {
    pub fn text(&self, l: Lang) -> String {
        match self {
            Self::NoData => l
                .t(
                    "Keine Akkudaten. Der Lesedienst läuft nicht oder kann nicht lesen. Nachsehen mit: systemctl status cf31-battery",
                    "No battery data. The service is not running or cannot read. Check with: systemctl status cf31-battery",
                )
                .to_string(),
            Self::Other(e) => format!("{} {e}", l.t("Fehler:", "Error:")),
        }
    }
}

/// Sorted by date. Empty as long as the service has not written a history.
pub fn load_history() -> Vec<Entry> {
    let data = fs::read(HISTORY_FILE).unwrap_or_default();
    let mut entries = history::parse(&String::from_utf8_lossy(&data));
    // A clock that was wrong for a while leaves them out of order.
    entries.sort_by_key(|e| e.date);
    entries
}
