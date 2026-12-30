//! Meaning of the registers. Sources: the ACPI tables of the CF-31 mk4 and
//! the behaviour of Panasonic's PC Information Viewer.

use crate::{Date, REGISTERS};

/// Start of the registers of battery 1 and battery 2.
const STARTS: [usize; 2] = [0x10, 0x48];
/// An unknown value.
const UNKNOWN: u16 = 0xffff;
/// Zero degrees Celsius in tenths of a kelvin.
const FREEZING: f64 = 2731.5;

/// All readings from one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub power_supply: bool,
    /// Battery 1 and battery 2, `None` if not inserted.
    pub batteries: [Option<Battery>; 2],
}

/// Unit of the capacities and of the rate, as reported by the battery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// mWh and mW
    Energy,
    /// mAh and mA
    Charge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charge {
    Charging,
    Discharging,
    Idle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Battery {
    pub unit: Unit,
    pub model: String,
    pub serial: u16,
    /// Cell type, for example LION.
    pub cells: String,
    pub made: Option<Date>,
    pub design_capacity: Option<u32>,
    pub full_capacity: Option<u32>,
    pub remaining: Option<u32>,
    /// Power or current, see `unit`.
    pub rate: Option<u32>,
    pub design_voltage_mv: Option<u16>,
    pub voltage_mv: Option<u16>,
    /// Most likely the charge cycles: position and size fit, but there is no proof.
    pub cycles: Option<u16>,
    pub temperature_c: Option<f64>,
    pub charge: Charge,
    pub critical: bool,
}

impl Snapshot {
    /// `None` if there are not enough registers.
    pub fn parse(registers: &[u8]) -> Option<Self> {
        let registers = registers.get(..REGISTERS)?;
        let flags = registers[0x08];
        // 0xff is what a failed reading looks like.
        if flags == 0xff {
            return None;
        }
        let battery = |i: usize| {
            (flags & 2 << i != 0).then(|| Battery::parse(&registers[STARTS[i]..STARTS[i] + 0x30]))
        };
        Some(Self { power_supply: flags & 1 != 0, batteries: [battery(0), battery(1)] })
    }
}

impl Battery {
    /// Offsets are relative to the start of the battery.
    fn parse(r: &[u8]) -> Self {
        let word = |at: usize| u16::from_le_bytes([r[at], r[at + 1]]);
        let known = |at: usize| Some(word(at)).filter(|v| *v != UNKNOWN);
        let nonzero = |at: usize| known(at).filter(|v| *v != 0);
        let unit = if r[0] == 0 { Unit::Energy } else { Unit::Charge };
        let scale = |v: u16| u32::from(v) * if unit == Unit::Energy { 10 } else { 1 };
        let status = word(0x22);
        Self {
            unit,
            model: text(&r[0x0c..0x18]),
            serial: word(0x1a),
            cells: text(&r[0x1c..0x20]),
            made: Date::from_smart_battery(word(0x20)),
            design_capacity: nonzero(0x02).map(scale),
            full_capacity: nonzero(0x0a).map(scale),
            remaining: known(0x28).map(scale),
            rate: known(0x24).map(scale),
            design_voltage_mv: nonzero(0x04),
            voltage_mv: nonzero(0x26),
            cycles: known(0x2c),
            temperature_c: nonzero(0x2e).map(|v| (f64::from(v) - FREEZING) / 10.0),
            charge: match status & 3 {
                1 => Charge::Discharging,
                2 => Charge::Charging,
                _ => Charge::Idle,
            },
            critical: status & 4 != 0,
        }
    }

    /// Full capacity compared to a new battery in percent, at most 100, like Panasonic.
    pub fn health(&self) -> Option<u32> {
        Some((self.full_capacity? * 100 / self.design_capacity?).min(100))
    }

    /// Charge in percent, at most 100.
    pub fn level(&self) -> Option<u32> {
        Some((self.remaining? * 100 / self.full_capacity?).min(100))
    }

    /// Minutes until empty or full at the present rate.
    pub fn minutes_left(&self) -> Option<u32> {
        let rate = self.rate.filter(|r| *r > 0)?;
        let amount = match self.charge {
            Charge::Discharging => self.remaining?,
            Charge::Charging => self.full_capacity?.saturating_sub(self.remaining?),
            Charge::Idle => return None,
        };
        Some(amount * 60 / rate)
    }

    /// The Battery ID as shown by Panasonic: model, date and serial number.
    pub fn id(&self) -> String {
        let (y, m, d) = self.made.map_or((0, 0, 0), |d| (d.year % 100, d.month, d.day));
        format!("{:<14}{y:02}{m:02}{d:02}{:05}", self.model, self.serial)
    }

    /// Many cycles without any loss: the battery has probably not measured
    /// its full capacity for a long time.
    pub fn health_doubtful(&self) -> bool {
        self.cycles.is_some_and(|c| c >= 200) && self.health().is_some_and(|h| h >= 98)
    }
}

/// Printable ASCII without padding.
fn text(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    let text: String = bytes[..end]
        .iter()
        .map(|b| if (0x20..0x7f).contains(b) { char::from(*b) } else { '?' })
        .collect();
    text.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Registers of a real CF-31 mk4 with one battery.
    const REAL: &[u8] = include_bytes!("../testdata/ec.bin");

    fn real() -> Battery {
        Snapshot::parse(REAL).unwrap().batteries[0].clone().unwrap()
    }

    #[test]
    fn reads_the_real_battery() {
        let snapshot = Snapshot::parse(REAL).unwrap();
        assert!(snapshot.power_supply);
        assert_eq!(snapshot.batteries[1], None);
        let b = real();
        assert_eq!(b.unit, Unit::Energy);
        assert_eq!((b.model.as_str(), b.serial, b.cells.as_str()), ("CF-VZSU46", 250, "LION"));
        assert_eq!(b.made, Date::new(2024, 5, 2));
        assert_eq!((b.design_capacity, b.full_capacity), (Some(72840), Some(72840)));
        assert_eq!((b.remaining, b.rate), (Some(70860), Some(0)));
        assert_eq!((b.design_voltage_mv, b.voltage_mv), (Some(10650), Some(11598)));
        assert_eq!(b.cycles, Some(501));
        assert!((b.temperature_c.unwrap() - 25.65).abs() < 0.001);
        assert_eq!((b.charge, b.critical), (Charge::Idle, false));
        assert_eq!((b.health(), b.level(), b.minutes_left()), (Some(100), Some(97), None));
        assert_eq!(b.id(), "CF-VZSU46     24050200250");
        assert!(b.health_doubtful());
    }

    #[test]
    fn reads_the_second_battery() {
        let mut r = REAL.to_vec();
        r[0x08] = 0x06;
        r.copy_within(0x10..0x40, 0x48);
        r[0x48 + 0x1a] = 7;
        let snapshot = Snapshot::parse(&r).unwrap();
        assert!(!snapshot.power_supply);
        let second = snapshot.batteries[1].clone().unwrap();
        assert_eq!((second.serial, second.cycles), (7, Some(501)));
    }

    #[test]
    fn unknown_values_stay_unknown() {
        let mut r = REAL.to_vec();
        for at in [0x1a, 0x34, 0x36, 0x38, 0x3c, 0x3e] {
            r[at] = 0xff;
            r[at + 1] = 0xff;
        }
        r[0x30] = 0;
        r[0x31] = 0;
        let b = Snapshot::parse(&r).unwrap().batteries[0].clone().unwrap();
        assert_eq!((b.full_capacity, b.rate, b.voltage_mv), (None, None, None));
        assert_eq!((b.remaining, b.cycles, b.temperature_c), (None, None, None));
        assert_eq!((b.health(), b.level(), b.made), (None, None, None));
        assert_eq!(b.id(), "CF-VZSU46     00000000250");
        assert!(!b.health_doubtful());
    }

    #[test]
    fn calculates_the_time() {
        let mut b = real();
        b.rate = Some(20000);
        b.remaining = Some(36420);
        b.charge = Charge::Discharging;
        assert_eq!(b.minutes_left(), Some(109));
        b.charge = Charge::Charging;
        assert_eq!(b.minutes_left(), Some(109));
        b.rate = Some(0);
        assert_eq!(b.minutes_left(), None);
    }

    #[test]
    fn rejects_bad_data() {
        assert_eq!(Snapshot::parse(&REAL[..0x7f]), None);
        assert_eq!(Snapshot::parse(&[0xff; REGISTERS]), None);
        assert_eq!(text(b"AB\x01C  \0xx"), "AB?C");
    }
}
