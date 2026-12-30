//! Battery data of the Toughbook CF-31, read from the registers of the
//! embedded controller. Nothing in here writes to the controller.

pub mod battery;
pub mod date;
pub mod history;
pub mod lang;
pub mod reading;
pub mod report;

pub use battery::{Battery, Charge, Snapshot, Unit};
pub use date::Date;
pub use history::Entry;
pub use lang::Lang;
pub use reading::{Problem, Reading};

/// The registers the service copies. Everything about the batteries is in here.
pub const REGISTERS: usize = 0x80;

/// Copy of the registers. The time of the last change of the file is the time of the reading.
pub const SNAPSHOT_FILE: &str = "/run/cf31-battery/registers";
pub const HISTORY_FILE: &str = "/var/lib/cf31-battery/history.csv";
/// Seconds between two readings.
pub const INTERVAL: u64 = 60;
