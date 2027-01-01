//! Runs the tools of the desktop.

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

/// A tool that hangs must not block the way back to the old scale.
const LIMIT: Duration = Duration::from_secs(10);

/// Output of a successful call, otherwise the error text.
pub fn run(program: &str, args: &[&str]) -> Result<String, String> {
    run_for(program, args, LIMIT)
}

/// Reads in a thread, a full pipe would stop the program.
fn collect(mut pipe: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (sender, receiver) = channel();
    spawn(move || {
        let mut data = Vec::new();
        let _ = pipe.read_to_end(&mut data);
        let _ = sender.send(data);
    });
    receiver
}

fn run_for(program: &str, args: &[&str], limit: Duration) -> Result<String, String> {
    let fail = |e: &dyn std::fmt::Display| format!("{program}: {e}");
    let end = Instant::now() + limit;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| fail(&e))?;
    let stdout = child.stdout.take().map(collect);
    let stderr = child.stderr.take().map(collect);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < end => sleep(Duration::from_millis(5)),
            other => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(match other {
                    Err(e) => fail(&e),
                    Ok(_) => fail(&"timeout"),
                });
            }
        }
    };
    // A child of the program may keep the pipe open.
    let text = |pipe: Option<Receiver<Vec<u8>>>| {
        let data = pipe.and_then(|p| p.recv_timeout(Duration::from_secs(1)).ok());
        String::from_utf8_lossy(&data.unwrap_or_default()).into_owned()
    };
    if status.success() {
        Ok(text(stdout))
    } else {
        Err(fail(&text(stderr).trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_output_or_error() {
        let sh = |script| run("/bin/sh", &["-c", script]);
        assert_eq!(sh("echo yes"), Ok("yes\n".into()));
        assert_eq!(sh("echo no >&2; exit 1"), Err("/bin/sh: no".into()));
        // More than fits into a pipe.
        assert_eq!(sh("head -c 300000 /dev/zero").unwrap().len(), 300_000);
    }

    #[test]
    fn stops_a_program_that_hangs() {
        let start = Instant::now();
        let limit = Duration::from_millis(200);
        let result = run_for("/bin/sh", &["-c", "sleep 30 & sleep 30"], limit);
        assert_eq!(result, Err("/bin/sh: timeout".into()));
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}
