//! History of the wear: at most one entry per day and battery.

use crate::{Battery, Date, Unit};

pub const HEADER: &str = "date,model,made,serial,cycles,full,design,unit";

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub date: Date,
    pub model: String,
    pub made: Option<Date>,
    pub serial: u16,
    pub cycles: Option<u16>,
    pub full: u32,
    pub design: u32,
    pub unit: Unit,
}

impl Entry {
    /// `None` while the battery does not report its capacity.
    pub fn new(date: Date, battery: &Battery) -> Option<Self> {
        Some(Self {
            date,
            model: battery.model.replace(',', " "),
            made: battery.made,
            serial: battery.serial,
            cycles: battery.cycles,
            full: battery.full_capacity?,
            design: battery.design_capacity?,
            unit: battery.unit,
        })
    }

    pub fn same_battery(&self, other: &Self) -> bool {
        (&self.model, self.made, self.serial) == (&other.model, other.made, other.serial)
    }

    fn parse(line: &str) -> Option<Self> {
        let f: Vec<&str> = line.split(',').collect();
        let [date, model, made, serial, cycles, full, design, unit] = f[..] else { return None };
        Some(Self {
            date: date.parse().ok()?,
            model: model.to_string(),
            made: if made.is_empty() { None } else { Some(made.parse().ok()?) },
            serial: serial.parse().ok()?,
            cycles: if cycles.is_empty() { None } else { Some(cycles.parse().ok()?) },
            full: full.parse().ok()?,
            design: design.parse().ok()?,
            unit: match unit {
                "mWh" => Unit::Energy,
                "mAh" => Unit::Charge,
                _ => return None,
            },
        })
    }

    fn line(&self) -> String {
        let made = self.made.map(|d| d.to_string()).unwrap_or_default();
        let cycles = self.cycles.map(|c| c.to_string()).unwrap_or_default();
        let unit = match self.unit {
            Unit::Energy => "mWh",
            Unit::Charge => "mAh",
        };
        format!(
            "{},{},{made},{},{cycles},{},{},{unit}",
            self.date, self.model, self.serial, self.full, self.design
        )
    }
}

/// Lines that cannot be read are skipped.
pub fn parse(text: &str) -> Vec<Entry> {
    text.lines().filter_map(Entry::parse).collect()
}

pub fn format(entries: &[Entry]) -> String {
    let mut text = format!("{HEADER}\n");
    for entry in entries {
        text += &entry.line();
        text.push('\n');
    }
    text
}

/// Adds the entry or replaces the one of the same day. Returns whether anything changed.
pub fn record(entries: &mut Vec<Entry>, new: Entry) -> bool {
    match entries.iter_mut().find(|e| e.date == new.date && e.same_battery(&new)) {
        Some(old) if *old == new => false,
        Some(old) => {
            *old = new;
            true
        }
        None => {
            entries.push(new);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Snapshot;

    fn entry(date: &str) -> Entry {
        let snapshot = Snapshot::parse(include_bytes!("../testdata/ec.bin")).unwrap();
        Entry::new(date.parse().unwrap(), snapshot.batteries[0].as_ref().unwrap()).unwrap()
    }

    #[test]
    fn survives_writing_and_reading() {
        let mut unknown = entry("2026-12-31");
        (unknown.made, unknown.cycles, unknown.unit) = (None, None, Unit::Charge);
        let entries = vec![entry("2026-12-30"), unknown];
        let text = format(&entries);
        assert_eq!(
            text.lines().nth(1),
            Some("2026-12-30,CF-VZSU46,2024-05-02,250,501,72840,72840,mWh")
        );
        assert_eq!(parse(&text), entries);
        assert_eq!(parse("broken\n2026-12-30,a,b\n"), []);
    }

    #[test]
    fn keeps_one_entry_per_day_and_battery() {
        let mut entries = Vec::new();
        assert!(record(&mut entries, entry("2026-12-30")));
        assert!(!record(&mut entries, entry("2026-12-30")));
        let mut changed = entry("2026-12-30");
        changed.cycles = Some(502);
        assert!(record(&mut entries, changed.clone()));
        assert_eq!(entries, [changed]);
        let mut other = entry("2026-12-30");
        other.serial = 7;
        assert!(record(&mut entries, other));
        assert!(record(&mut entries, entry("2026-12-31")));
        assert_eq!(entries.len(), 3);
    }
}
