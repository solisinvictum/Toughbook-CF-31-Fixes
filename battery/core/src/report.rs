//! The texts that the window and the command show.

use std::time::Duration;

use crate::{Battery, Charge, Date, Entry, Lang, Reading, Unit, history};

pub struct Row {
    pub label: &'static str,
    pub value: String,
}

/// Capacity in Wh or mAh.
pub fn capacity(l: Lang, unit: Unit, value: u32) -> String {
    match unit {
        Unit::Energy => format!("{} Wh", l.number(f64::from(value) / 1000.0, 2)),
        Unit::Charge => format!("{value} mAh"),
    }
}

fn unknown(l: Lang, value: Option<String>) -> String {
    value.unwrap_or_else(|| l.t("unbekannt", "unknown").to_string())
}

pub fn title(l: Lang, index: usize, battery: &Battery) -> String {
    format!("{} {}: {}", l.t("Akku", "Battery"), index + 1, battery.model)
}

pub fn status(l: Lang, power_supply: bool, battery: &Battery) -> String {
    let mut text = match (battery.charge, power_supply) {
        (Charge::Charging, _) => l.t("lädt", "charging"),
        (Charge::Discharging, _) => l.t("entlädt", "discharging"),
        (Charge::Idle, true) => l.t("lädt nicht, Netzteil angeschlossen", "not charging, plugged in"),
        (Charge::Idle, false) => l.t("in Ruhe", "idle"),
    }
    .to_string();
    if battery.critical {
        text += l.t(", fast leer", ", almost empty");
    }
    text
}

pub fn age(l: Lang, made: Date, today: Date) -> Option<String> {
    let months = made.months_until(today)?;
    let part = |n: u32, one: &str, many: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {many}")),
    };
    let parts: Vec<String> = [
        part(months / 12, l.t("Jahr", "year"), l.t("Jahre", "years")),
        part(months % 12, l.t("Monat", "month"), l.t("Monate", "months")),
    ]
    .into_iter()
    .flatten()
    .collect();
    Some(if parts.is_empty() {
        l.t("unter 1 Monat", "less than 1 month").to_string()
    } else {
        parts.join(l.t(" und ", " and "))
    })
}

fn duration(minutes: u32) -> String {
    format!("{}:{:02} h", minutes / 60, minutes % 60)
}

pub fn rows(l: Lang, power_supply: bool, b: &Battery, today: Option<Date>) -> Vec<Row> {
    let cap = |v: Option<u32>| unknown(l, v.map(|v| capacity(l, b.unit, v)));
    let percent = |v: Option<u32>| unknown(l, v.map(|v| format!("{v} %")));
    let mut rows = Vec::new();
    let mut add = |label, value| rows.push(Row { label, value });
    add(l.t("Status", "Status"), status(l, power_supply, b));
    add(l.t("Ladestand", "Charge"), percent(b.level()));
    if let Some(minutes) = b.minutes_left() {
        let label = match b.charge {
            Charge::Charging => l.t("Voll in etwa", "Full in about"),
            _ => l.t("Leer in etwa", "Empty in about"),
        };
        add(label, duration(minutes));
    }
    add(l.t("Zustand", "Health"), percent(b.health()));
    add(
        l.t("Ladezyklen (vermutlich)", "Charge cycles (probably)"),
        unknown(l, b.cycles.map(|c| c.to_string())),
    );
    add(l.t("Kapazität jetzt", "Capacity now"), cap(b.remaining));
    add(l.t("Kapazität voll", "Capacity full"), cap(b.full_capacity));
    add(l.t("Kapazität neu", "Capacity new"), cap(b.design_capacity));
    add(l.t("Hergestellt", "Made on"), unknown(l, b.made.map(|d| l.date(d))));
    let old = b.made.zip(today).and_then(|(made, today)| age(l, made, today));
    add(l.t("Alter", "Age"), unknown(l, old));
    add(
        l.t("Temperatur", "Temperature"),
        unknown(l, b.temperature_c.map(|t| format!("{} °C", l.number(t, 1)))),
    );
    let volts = |v: u16| format!("{} V", l.number(f64::from(v) / 1000.0, 2));
    let mut voltage = unknown(l, b.voltage_mv.map(volts));
    if let Some(design) = b.design_voltage_mv {
        voltage += &format!(" ({} {})", l.t("Nennwert", "nominal"), volts(design));
    }
    add(l.t("Spannung", "Voltage"), voltage);
    let (label, rate) = match b.unit {
        Unit::Energy => (
            l.t("Leistung", "Power"),
            b.rate.map(|r| format!("{} W", l.number(f64::from(r) / 1000.0, 1))),
        ),
        Unit::Charge => (l.t("Strom", "Current"), b.rate.map(|r| format!("{r} mA"))),
    };
    add(label, unknown(l, rate));
    add(l.t("Modell", "Model"), b.model.clone());
    add(l.t("Seriennummer", "Serial number"), format!("{:05}", b.serial));
    add(l.t("Akku-ID (wie bei Panasonic)", "Battery ID (as shown by Panasonic)"), b.id());
    add(l.t("Zelltyp", "Cell type"), b.cells.clone());
    rows
}

pub fn doubt(l: Lang) -> &'static str {
    l.t(
        "Der Zustand ist bei so vielen Ladezyklen kaum glaubhaft. Der Akku hat seine volle Kapazität wohl lange nicht neu gemessen. Einmal leer fahren und ganz laden kann helfen.",
        "This health is hard to believe after so many charge cycles. The battery has probably not measured its full capacity for a long time. Running it empty and charging it fully may help.",
    )
}

pub fn no_battery(l: Lang) -> &'static str {
    l.t("Kein Akku eingesetzt.", "No battery inserted.")
}

pub fn read_ago(l: Lang, age: Duration) -> String {
    let seconds = age.as_secs();
    let (n, unit) = match seconds {
        0..120 => (seconds, "s"),
        120..7200 => (seconds / 60, "min"),
        _ => (seconds / 3600, "h"),
    };
    match l {
        Lang::De => format!("Gelesen vor {n} {unit}"),
        Lang::En => format!("Read {n} {unit} ago"),
    }
}

pub fn old_data(l: Lang) -> &'static str {
    l.t(
        "Die Daten sind veraltet. Nachsehen mit: systemctl status cf31-battery",
        "The data is out of date. Check with: systemctl status cf31-battery",
    )
}

/// One line about the wear since the first entry, `None` with less than two days.
pub fn wear(l: Lang, entries: &[Entry], of: &Entry) -> Option<String> {
    let mut same = entries.iter().filter(|e| e.same_battery(of));
    let first = same.next()?;
    let last = same.next_back()?;
    let cycles = match (first.cycles, last.cycles) {
        (Some(a), Some(b)) => format!("{:+}", i32::from(b) - i32::from(a)),
        _ => "?".to_string(),
    };
    // mWh and mAh cannot be compared.
    let full = if first.unit == last.unit {
        let sign = if last.full < first.full { "-" } else { "+" };
        format!("{sign}{}", capacity(l, last.unit, last.full.abs_diff(first.full)))
    } else {
        "?".to_string()
    };
    Some(format!(
        "{} {}: {} {cycles}, {} {full}",
        l.t("Seit", "Since"),
        l.date(first.date),
        l.t("Ladezyklen", "charge cycles"),
        l.t("volle Kapazität", "full capacity"),
    ))
}

pub struct HistoryRow {
    pub date: String,
    pub cycles: String,
    pub full: String,
    pub health: String,
}

pub fn history_head(l: Lang) -> HistoryRow {
    HistoryRow {
        date: l.t("Datum", "Date").into(),
        cycles: l.t("Zyklen", "Cycles").into(),
        full: l.t("Voll", "Full").into(),
        health: l.t("Zustand", "Health").into(),
    }
}

/// The days on which something changed, oldest first.
pub fn history_rows(l: Lang, entries: &[Entry], of: &Entry) -> Vec<HistoryRow> {
    history::changes(entries, of)
        .into_iter()
        .map(|e| HistoryRow {
            date: l.date(e.date),
            cycles: e.cycles.map_or("?".into(), |c| c.to_string()),
            full: capacity(l, e.unit, e.full),
            health: match e.design {
                0 => "?".into(),
                d => format!("{} %", (u64::from(e.full) * 100 / u64::from(d)).min(100)),
            },
        })
        .collect()
}

/// Everything as plain text.
pub fn text(l: Lang, reading: &Reading, today: Option<Date>) -> String {
    let mut text = String::new();
    let batteries = &reading.snapshot.batteries;
    for (i, b) in batteries.iter().enumerate().filter_map(|(i, b)| Some((i, b.as_ref()?))) {
        text += &format!("{}\n", title(l, i, b));
        let rows = rows(l, reading.snapshot.power_supply, b, today);
        let width = rows.iter().map(|r| r.label.chars().count()).max().unwrap_or(0) + 1;
        for row in rows {
            text += &format!("  {:<width$} {}\n", format!("{}:", row.label), row.value);
        }
        if b.health_doubtful() {
            text += &format!("  {}\n", doubt(l));
        }
        text.push('\n');
    }
    if batteries.iter().all(Option::is_none) {
        text += &format!("{}\n\n", no_battery(l));
    }
    text += &format!("{}\n", read_ago(l, reading.age));
    if reading.is_old() {
        text += &format!("{}\n", old_data(l));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Snapshot;

    fn reading() -> Reading {
        let snapshot = Snapshot::parse(include_bytes!("../testdata/ec.bin")).unwrap();
        Reading { snapshot, age: Duration::from_secs(12) }
    }

    #[test]
    fn shows_the_real_battery() {
        let text = text(Lang::De, &reading(), Date::new(2026, 12, 31));
        for part in [
            "Akku 1: CF-VZSU46\n",
            "lädt nicht, Netzteil angeschlossen\n",
            " 72,84 Wh\n",
            " 02.05.2024\n",
            " 2 Jahre und 7 Monate\n",
            " 11,60 V (Nennwert 10,65 V)\n",
            " 501\n",
            " 00250\n",
            "kaum glaubhaft",
            "Gelesen vor 12 s\n",
        ] {
            assert!(text.contains(part), "{part:?} is missing in\n{text}");
        }
        assert!(!text.contains("Akku 2"));
    }

    #[test]
    fn reports_missing_batteries() {
        let mut reading = reading();
        reading.snapshot.batteries = [None, None];
        assert!(text(Lang::En, &reading, None).starts_with("No battery inserted."));
    }

    #[test]
    fn warns_about_old_data() {
        let mut reading = reading();
        assert!(!text(Lang::En, &reading, None).contains("out of date"));
        reading.age = Duration::from_secs(3600);
        assert!(text(Lang::En, &reading, None).contains("out of date"));
    }

    #[test]
    fn describes_the_age() {
        let age = |a: &str, b: &str| age(Lang::En, a.parse().unwrap(), b.parse().unwrap());
        assert_eq!(age("2024-05-02", "2025-06-02").as_deref(), Some("1 year and 1 month"));
        assert_eq!(age("2024-05-02", "2026-05-02").as_deref(), Some("2 years"));
        assert_eq!(age("2024-05-02", "2024-05-03").as_deref(), Some("less than 1 month"));
        assert_eq!(age("2024-05-02", "2024-05-01"), None);
    }

    #[test]
    fn describes_the_wear() {
        let entry = |date: &str, cycles, full| {
            let battery = reading().snapshot.batteries[0].clone().unwrap();
            let mut e = Entry::new(date.parse().unwrap(), &battery).unwrap();
            (e.cycles, e.full) = (Some(cycles), full);
            e
        };
        let entries = [entry("2026-12-30", 501, 72840), entry("2027-01-30", 512, 72000)];
        assert_eq!(wear(Lang::En, &entries[..1], &entries[0]), None);
        assert_eq!(
            wear(Lang::En, &entries, &entries[0]).as_deref(),
            Some("Since 2026-12-30: charge cycles +11, full capacity -0.84 Wh")
        );
        let mut mixed = entries.clone();
        mixed[1].unit = Unit::Charge;
        assert_eq!(
            wear(Lang::En, &mixed, &mixed[0]).as_deref(),
            Some("Since 2026-12-30: charge cycles +11, full capacity ?")
        );
        let rows = history_rows(Lang::De, &entries, &entries[0]);
        assert_eq!((rows.len(), rows[1].full.as_str(), rows[1].health.as_str()), (2, "72,00 Wh", "98 %"));
    }
}
