//! Runs as root through pkexec. Two commands: `set` with six numbers, `reset`.

mod device;
mod store;
mod transaction;

use std::process::ExitCode;

use cf31_calib::{Matrix, RULE_PATH};
use transaction::{Failure, SystemHost};

const USAGE: &str = "usage: cf31-touchscreen-helper set A B C D E F | reset";

// Exit codes the application tells apart. pkexec itself uses 126 and 127.
const EXIT_USAGE: u8 = 2;
const EXIT_UNCHANGED: u8 = 3;
const EXIT_ROLLED_BACK: u8 = 4;
const EXIT_BROKEN: u8 = 5;

fn parse(args: &[String]) -> Result<Option<Matrix>, String> {
    match args {
        [cmd] if cmd == "reset" => Ok(None),
        [cmd, values @ ..] if cmd == "set" => {
            Matrix::parse(values).map(Some).map_err(|e| e.to_string())
        }
        _ => Err(USAGE.into()),
    }
}

/// Reports without panicking when the caller has closed the pipe.
fn fail(code: u8, message: &str) -> ExitCode {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "{message}");
    ExitCode::from(code)
}

fn main() -> ExitCode {
    let args: Option<Vec<String>> = std::env::args_os()
        .skip(1)
        .map(|a| a.into_string().ok())
        .collect();
    let wanted = match args
        .ok_or_else(|| USAGE.to_string())
        .and_then(|a| parse(&a))
    {
        Ok(wanted) => wanted,
        Err(e) => return fail(EXIT_USAGE, &e),
    };
    // SAFETY: plain libc calls without pointers to our memory. The signals are
    // ignored so that the terminal cannot stop or pause us halfway.
    let root = unsafe {
        for signal in [
            libc::SIGHUP,
            libc::SIGINT,
            libc::SIGQUIT,
            libc::SIGTERM,
            libc::SIGTSTP,
        ] {
            libc::signal(signal, libc::SIG_IGN);
        }
        libc::geteuid() == 0
    };
    if !root {
        return fail(EXIT_USAGE, "must run as root");
    }
    let _lock = match store::lock() {
        Ok(lock) => lock,
        Err(e) => return fail(EXIT_UNCHANGED, &format!("already running: {e}")),
    };
    match transaction::run(&SystemHost, RULE_PATH.as_ref(), wanted.as_ref()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Unchanged(e)) => fail(EXIT_UNCHANGED, &format!("nothing changed: {e}")),
        Err(Failure::RolledBack(e)) => fail(
            EXIT_ROLLED_BACK,
            &format!("previous calibration restored: {e}"),
        ),
        Err(Failure::Broken(e, undo)) => {
            fail(EXIT_BROKEN, &format!("{e}; restoring failed too: {undo}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &str) -> Vec<String> {
        text.split_whitespace().map(Into::into).collect()
    }

    #[test]
    fn accepts_only_the_two_commands() {
        assert_eq!(parse(&args("reset")), Ok(None));
        assert_eq!(parse(&args("set 1 0 0 0 1 0")), Ok(Some(Matrix::IDENTITY)));
        for bad in [
            "",
            "reset now",
            "set",
            "set 1 0 0 0 1",
            "set 1 0 0 0 1 0 0",
            "set 9 0 0 0 1 0",
            "set 1 0 0 0 1 x",
            "--help",
            "SET 1 0 0 0 1 0",
        ] {
            assert!(parse(&args(bad)).is_err(), "{bad:?}");
        }
    }
}
