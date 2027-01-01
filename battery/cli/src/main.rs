//! Shows the battery data of the Toughbook CF-31 in the terminal.

use std::io::{self, IsTerminal, Write};
use std::process::ExitCode;
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use cf31_battery_core::reading::load_history;
use cf31_battery_core::{Battery, Charge, Date, Entry, INTERVAL, Lang, Reading, SNAPSHOT_FILE, Unit, report};
use serde_json::{Value, json};

#[derive(Debug, Default, PartialEq)]
struct Options {
    history: bool,
    json: bool,
    watch: bool,
    help: bool,
    version: bool,
}

impl Options {
    fn parse(args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut o = Self::default();
        for arg in args {
            match arg.as_str() {
                "history" => o.history = true,
                "--json" | "-j" => o.json = true,
                "--watch" | "-w" => o.watch = true,
                "--help" | "-h" => o.help = true,
                "--version" | "-V" => o.version = true,
                _ => return Err(arg),
            }
        }
        if o.history && o.watch { Err("history --watch".into()) } else { Ok(o) }
    }
}

fn main() -> ExitCode {
    let l = Lang::detect();
    let options = match Options::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(arg) => {
            complain(&format!("{} {arg}\n\n{}", l.t("Ungültig:", "Invalid:"), help(l)));
            return ExitCode::from(2);
        }
    };
    match run(l, &options) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        // For example: cf31-battery | head -1
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            complain(&e.to_string());
            ExitCode::FAILURE
        }
    }
}

/// Unlike `eprintln!` this does not panic when nobody reads the errors.
fn complain(text: &str) {
    let _ = writeln!(io::stderr(), "{text}");
}

fn help(l: Lang) -> &'static str {
    l.t(
        "Akkudaten des Panasonic Toughbook CF-31

Aufruf: cf31-battery [history] [Optionen]

  history        Verlauf von Ladezyklen und voller Kapazität
  -j, --json     Ausgabe als JSON (Kapazitäten in mWh oder mAh, siehe unit)
  -w, --watch    laufend anzeigen, neue Werte kommen jede Minute
  -h, --help     diese Hilfe
  -V, --version  Version",
        "Battery data of the Panasonic Toughbook CF-31

Usage: cf31-battery [history] [options]

  history        history of charge cycles and full capacity
  -j, --json     print JSON (capacities in mWh or mAh, see unit)
  -w, --watch    keep showing, new values arrive every minute
  -h, --help     this help
  -V, --version  version",
    )
}

/// Returns whether there was something to show.
fn run(l: Lang, options: &Options) -> io::Result<bool> {
    let mut out = io::stdout();
    if options.help {
        writeln!(out, "{}", help(l))?;
        return Ok(true);
    }
    if options.version {
        writeln!(out, "cf31-battery {}", env!("CARGO_PKG_VERSION"))?;
        return Ok(true);
    }
    if options.history {
        return show_history(l, options.json, &mut out);
    }
    if !options.watch {
        return show(l, options.json, &mut out);
    }
    let changed = || std::fs::metadata(SNAPSHOT_FILE).and_then(|m| m.modified()).ok();
    let mut last: Option<Option<SystemTime>> = None;
    let mut shown = Instant::now();
    loop {
        let now = changed();
        // Without new values the age and the warning about old data still have to change.
        if last != Some(now) || shown.elapsed() > Duration::from_secs(INTERVAL + 10) {
            last = Some(now);
            shown = Instant::now();
            if !options.json && out.is_terminal() {
                // Clears the screen.
                write!(out, "\x1b[H\x1b[2J")?;
            }
            show(l, options.json, &mut out)?;
            out.flush()?;
        }
        sleep(Duration::from_secs(1));
    }
}

fn show(l: Lang, as_json: bool, out: &mut impl Write) -> io::Result<bool> {
    let reading = match Reading::load() {
        Ok(reading) => reading,
        Err(problem) => {
            complain(&problem.text(l));
            return Ok(false);
        }
    };
    if as_json {
        writeln!(out, "{}", reading_json(&reading))?;
        if reading.is_old() {
            complain(report::old_data(l));
        }
    } else {
        write!(out, "{}", report::text(l, &reading, Date::today().ok()))?;
    }
    Ok(true)
}

fn show_history(l: Lang, as_json: bool, out: &mut impl Write) -> io::Result<bool> {
    let entries = load_history();
    if as_json {
        let list: Vec<Value> = entries.iter().map(entry_json).collect();
        writeln!(out, "{}", Value::from(list))?;
        return Ok(!entries.is_empty());
    }
    if entries.is_empty() {
        complain(l.t("Es gibt noch keinen Verlauf.", "There is no history yet."));
        return Ok(false);
    }
    let mut batteries: Vec<&Entry> = Vec::new();
    for entry in &entries {
        if !batteries.iter().any(|b| b.same_battery(entry)) {
            batteries.push(entry);
        }
    }
    for battery in batteries {
        writeln!(out, "{} {:05}", battery.model, battery.serial)?;
        let rows = report::history_rows(l, &entries, battery);
        for r in std::iter::once(report::history_head(l)).chain(rows) {
            writeln!(out, "  {:<10}  {:>6}  {:>10}  {:>7}", r.date, r.cycles, r.full, r.health)?;
        }
        if let Some(wear) = report::wear(l, &entries, battery) {
            writeln!(out, "  {wear}")?;
        }
        writeln!(out)?;
    }
    Ok(true)
}

fn unit(unit: Unit) -> &'static str {
    match unit {
        Unit::Energy => "mWh",
        Unit::Charge => "mAh",
    }
}

fn reading_json(reading: &Reading) -> Value {
    let batteries: Vec<Value> = reading
        .snapshot
        .batteries
        .iter()
        .enumerate()
        .filter_map(|(i, b)| Some(battery_json(i + 1, b.as_ref()?)))
        .collect();
    json!({
        "age_seconds": reading.age.as_secs(),
        "old": reading.is_old(),
        "power_supply": reading.snapshot.power_supply,
        "batteries": batteries,
    })
}

fn battery_json(slot: usize, b: &Battery) -> Value {
    json!({
        "slot": slot,
        "id": b.id(),
        "model": b.model,
        "serial": b.serial,
        "cell_type": b.cells,
        "made": b.made.map(|d| d.to_string()),
        "status": match b.charge {
            Charge::Charging => "charging",
            Charge::Discharging => "discharging",
            Charge::Idle => "idle",
        },
        "critical": b.critical,
        "level_percent": b.level(),
        "health_percent": b.health(),
        "health_doubtful": b.health_doubtful(),
        "cycles_probable": b.cycles,
        "unit": unit(b.unit),
        "remaining": b.remaining,
        "full": b.full_capacity,
        "design": b.design_capacity,
        "rate": b.rate,
        "minutes_left": b.minutes_left(),
        "voltage_mv": b.voltage_mv,
        "design_voltage_mv": b.design_voltage_mv,
        "temperature_c": b.temperature_c.map(|t| (t * 100.0).round() / 100.0),
    })
}

fn entry_json(e: &Entry) -> Value {
    json!({
        "date": e.date.to_string(),
        "model": e.model,
        "made": e.made.map(|d| d.to_string()),
        "serial": e.serial,
        "cycles_probable": e.cycles,
        "unit": unit(e.unit),
        "full": e.full,
        "design": e.design,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cf31_battery_core::Snapshot;

    #[test]
    fn reads_the_arguments() {
        let parse = |s: &str| Options::parse(s.split_whitespace().map(String::from));
        assert_eq!(parse(""), Ok(Options::default()));
        assert_eq!(
            parse("history --json"),
            Ok(Options { history: true, json: true, ..Default::default() })
        );
        assert!(parse("history -w").is_err());
        assert!(parse("--nonsense").is_err());
    }

    #[test]
    fn prints_json() {
        let snapshot = Snapshot::parse(include_bytes!("../../core/testdata/ec.bin")).unwrap();
        let value = reading_json(&Reading { snapshot, age: Duration::from_secs(5) });
        assert_eq!(value["batteries"].as_array().unwrap().len(), 1);
        let b = &value["batteries"][0];
        assert_eq!((b["cycles_probable"].as_u64(), b["full"].as_u64()), (Some(501), Some(72840)));
        assert_eq!((b["made"].as_str(), b["temperature_c"].as_f64()), (Some("2024-05-02"), Some(25.65)));
        assert!(b["minutes_left"].is_null());
    }
}
