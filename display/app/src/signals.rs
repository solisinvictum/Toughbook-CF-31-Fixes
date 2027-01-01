//! Takes back an unconfirmed scale when the app is told to end by a signal.

use std::io::{self, Read};
use std::os::fd::IntoRawFd;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, PoisonError};

use crate::screen::{self, Screen};

/// The screen before a change that is not confirmed yet.
static BEFORE: Mutex<Option<Screen>> = Mutex::new(None);
/// Write end of the pipe that wakes the thread, open until the app ends.
static WAKE: AtomicI32 = AtomicI32::new(-1);

pub fn set_trial(before: Option<Screen>) {
    *BEFORE.lock().unwrap_or_else(PoisonError::into_inner) = before;
}

extern "C" fn on_signal(signal: libc::c_int) {
    let byte = signal as u8;
    // SAFETY: write is allowed in a signal handler, the byte is valid.
    unsafe { libc::write(WAKE.load(Ordering::Relaxed), (&raw const byte).cast(), 1) };
}

/// The handlers end with an exec, so started programs are not affected.
fn catch() -> io::Result<io::PipeReader> {
    let (reader, writer) = io::pipe()?;
    WAKE.store(writer.into_raw_fd(), Ordering::Relaxed);
    let handler: extern "C" fn(libc::c_int) = on_signal;
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: the handler only uses what is allowed in one.
        unsafe { libc::signal(signal, handler as libc::sighandler_t) };
    }
    Ok(reader)
}

/// The work is done in a thread, a signal handler must not do it.
pub fn watch() -> io::Result<()> {
    let mut reader = catch()?;
    std::thread::spawn(move || {
        let mut signal = [0];
        if reader.read_exact(&mut signal).is_err() {
            return;
        }
        let before = BEFORE.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(before) = before
            && let Err(e) = screen::set(&before, before.scale)
        {
            eprintln!("{e}");
        }
        std::process::exit(128 + i32::from(signal[0]));
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_signals_but_started_programs_do_not() {
        let mut reader = catch().unwrap();
        // SAFETY: the handler is installed.
        unsafe { libc::raise(libc::SIGTERM) };
        let mut signal = [0];
        reader.read_exact(&mut signal).unwrap();
        assert_eq!(i32::from(signal[0]), libc::SIGTERM);

        let status = crate::command::run("/bin/cat", &["/proc/self/status"]).unwrap();
        for name in ["SigBlk:", "SigCgt:"] {
            let mask = status.lines().find_map(|l| l.strip_prefix(name)).unwrap();
            assert_eq!(u64::from_str_radix(mask.trim(), 16), Ok(0), "{name}");
        }
    }
}
