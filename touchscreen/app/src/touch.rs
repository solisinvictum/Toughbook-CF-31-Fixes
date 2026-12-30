//! Reads uncalibrated taps straight from the panel.

use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{JoinHandle, sleep, spawn};
use std::time::Duration;

use cf31_calib::panel::{FindError, USB_DEVICES, find};

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;
const SYN_DROPPED: u16 = 3;
const BTN_TOUCH: u16 = 0x14a;

// From linux/input.h, the same on every architecture with the generic ioctls.
const EVIOCGRAB: libc::c_ulong = 0x4004_4590;
const EVIOCGABS: libc::c_ulong = 0x8018_4540;
const KEY_BYTES: usize = 96;
const EVIOCGKEY: libc::c_ulong = 0x8000_4518 | (KEY_BYTES as libc::c_ulong) << 16;

/// Shorter touches are not measured reliably.
const MIN_MILLIS: i64 = 50;
/// Largest movement of the finger during a tap, as a fraction of the panel.
const MAX_MOVE: f64 = 0.03;
const MAX_SAMPLES: usize = 10_000;

#[derive(Debug)]
pub enum Error {
    Panel(FindError),
    /// No read access to the event node.
    Denied,
    Io(io::Error),
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        if e.kind() == io::ErrorKind::PermissionDenied {
            Self::Denied
        } else {
            Self::Io(e)
        }
    }
}

#[derive(Debug)]
pub enum Event {
    /// Position normalised to 0..1.
    Tap((f64, f64)),
    /// Too short or the finger moved.
    Unsteady,
    Failed(Error),
}

/// `/dev/input/eventN` of the panel.
pub fn node() -> Result<PathBuf, Error> {
    let panel = find(USB_DEVICES.as_ref()).map_err(Error::Panel)?;
    let node = panel
        .event_node()
        .ok_or(Error::Panel(FindError::NotFound))?;
    Ok(Path::new("/dev/input").join(node.file_name().unwrap_or_default()))
}

/// Holds the panel exclusively until dropped.
pub struct Reader {
    events: Receiver<Event>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Reader {
    /// `wake` is called after every event.
    pub fn start(wake: impl Fn() + Send + 'static) -> Self {
        let (sender, events) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let thread = spawn({
            let stop = stop.clone();
            move || {
                if let Err(e) = run(&sender, &stop, &wake) {
                    let _ = sender.send(Event::Failed(e));
                    wake();
                }
            }
        });
        Self {
            events,
            stop,
            thread: Some(thread),
        }
    }

    pub fn next(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Clone, Copy)]
struct Axis {
    value: i32,
    min: i32,
    max: i32,
}

fn check(result: libc::c_int) -> io::Result<()> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn axis(file: &File, code: u16) -> io::Result<Axis> {
    // SAFETY: input_absinfo is plain data and exactly what this ioctl writes.
    let info = unsafe {
        let mut info: libc::input_absinfo = std::mem::zeroed();
        check(libc::ioctl(
            file.as_raw_fd(),
            EVIOCGABS + libc::c_ulong::from(code),
            &mut info,
        ))?;
        info
    };
    if info.maximum <= info.minimum {
        return Err(io::Error::other("the touch panel reports no range"));
    }
    Ok(Axis {
        value: info.value,
        min: info.minimum,
        max: info.maximum,
    })
}

fn is_touched(file: &File) -> io::Result<bool> {
    let mut keys = [0u8; KEY_BYTES];
    // SAFETY: the length is part of the request and matches the buffer.
    check(unsafe { libc::ioctl(file.as_raw_fd(), EVIOCGKEY, keys.as_mut_ptr()) })?;
    Ok(keys[usize::from(BTN_TOUCH / 8)] & (1 << (BTN_TOUCH % 8)) != 0)
}

fn grab(file: &File) -> io::Result<()> {
    // Debug builds can leave the panel shared, so that a test can inject touches.
    if cfg!(debug_assertions) && std::env::var_os("CF31_NO_GRAB").is_some() {
        return Ok(());
    }
    // SAFETY: takes an integer, no pointer. Closing the file releases the grab.
    check(unsafe { libc::ioctl(file.as_raw_fd(), EVIOCGRAB, 1 as libc::c_int) })
}

fn run(sender: &Sender<Event>, stop: &AtomicBool, wake: &impl Fn()) -> Result<(), Error> {
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(node()?)?;
    // The desktop must see the finger leave before the panel is taken away.
    while is_touched(&file)? {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        sleep(Duration::from_millis(20));
    }
    grab(&file)?;
    let mut dropped = false;
    let mut decoder = Decoder::new(axis(&file, 0)?, axis(&file, 1)?);

    const SIZE: usize = size_of::<libc::input_event>();
    let mut buffer = [0u8; SIZE * 64];
    while !stop.load(Ordering::Relaxed) {
        let mut poll = libc::pollfd {
            fd: file.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid pollfd.
        let ready = unsafe { libc::poll(&mut poll, 1, 50) };
        if ready == 0 {
            continue;
        }
        let length = match file.read(&mut buffer) {
            Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into()),
            Ok(length) => length,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                ) =>
            {
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        for chunk in buffer[..length].as_chunks::<SIZE>().0 {
            // SAFETY: the kernel writes whole input_event structs, any bit
            // pattern is valid, and the read does not need alignment.
            let event: libc::input_event =
                unsafe { std::ptr::read_unaligned(chunk.as_ptr().cast()) };
            let millis = event.time.tv_sec * 1000 + event.time.tv_usec / 1000;
            if event.type_ == EV_SYN && event.code == SYN_DROPPED {
                dropped = true;
            } else if dropped {
                // Everything up to the next report is incomplete. A touch in
                // progress is lost, the state is read again from the device.
                if event.type_ == EV_SYN && event.code == SYN_REPORT {
                    dropped = false;
                    decoder = Decoder::new(axis(&file, 0)?, axis(&file, 1)?);
                }
            } else if let Some(event) = decoder.feed(event.type_, event.code, event.value, millis) {
                if sender.send(event).is_err() {
                    return Ok(());
                }
                wake();
            }
        }
    }
    Ok(())
}

/// Turns the event stream into taps.
struct Decoder {
    x: Axis,
    y: Axis,
    /// Time of the first contact.
    since: Option<i64>,
    lifted: bool,
    samples: Vec<(f64, f64)>,
}

impl Decoder {
    fn new(x: Axis, y: Axis) -> Self {
        Self {
            x,
            y,
            since: None,
            lifted: false,
            samples: Vec::new(),
        }
    }

    fn feed(&mut self, kind: u16, code: u16, value: i32, millis: i64) -> Option<Event> {
        match (kind, code) {
            (EV_ABS, 0) => self.x.value = value,
            (EV_ABS, 1) => self.y.value = value,
            (EV_KEY, BTN_TOUCH) if value == 0 => self.lifted = self.since.is_some(),
            (EV_KEY, BTN_TOUCH) if value == 1 => {
                self.since = Some(millis);
                self.lifted = false;
                self.samples.clear();
            }
            (EV_SYN, SYN_REPORT) => return self.end_frame(millis),
            _ => {}
        }
        None
    }

    fn end_frame(&mut self, millis: i64) -> Option<Event> {
        let since = self.since?;
        if !self.lifted {
            if self.samples.len() < MAX_SAMPLES {
                let norm = |a: Axis| {
                    (f64::from(a.value) - f64::from(a.min)) / (f64::from(a.max) - f64::from(a.min))
                };
                self.samples.push((norm(self.x), norm(self.y)));
            }
            return None;
        }
        self.since = None;
        self.lifted = false;
        if millis - since < MIN_MILLIS || self.samples.is_empty() {
            return Some(Event::Unsteady);
        }
        let (x, move_x) = middle(self.samples.iter().map(|s| s.0).collect());
        let (y, move_y) = middle(self.samples.iter().map(|s| s.1).collect());
        Some(if move_x.max(move_y) > MAX_MOVE {
            Event::Unsteady
        } else {
            Event::Tap((x, y))
        })
    }
}

/// Median, and the spread without the outer tenths (contact and lift).
fn middle(mut values: Vec<f64>) -> (f64, f64) {
    values.sort_by(f64::total_cmp);
    let last = values.len() - 1;
    let cut = values.len() / 10;
    (values[last / 2], values[last - cut] - values[cut])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decoder() -> Decoder {
        let axis = Axis {
            value: 0,
            min: 0,
            max: 1000,
        };
        Decoder::new(axis, axis)
    }

    /// One touch with the given positions, 10 ms apart.
    fn touch(d: &mut Decoder, points: &[(i32, i32)]) -> Option<Event> {
        let mut time = 0;
        for (i, &(x, y)) in points.iter().enumerate() {
            time += 10;
            assert!(d.feed(EV_ABS, 0, x, time).is_none());
            assert!(d.feed(EV_ABS, 1, y, time).is_none());
            if i == 0 {
                assert!(d.feed(EV_KEY, BTN_TOUCH, 1, time).is_none());
            }
            assert!(d.feed(EV_SYN, SYN_REPORT, 0, time).is_none());
        }
        time += 10;
        assert!(d.feed(EV_KEY, BTN_TOUCH, 0, time).is_none());
        d.feed(EV_SYN, SYN_REPORT, 0, time)
    }

    #[test]
    fn steady_tap_gives_the_median() {
        let mut d = decoder();
        let mut points = vec![(500, 250); 12];
        points[0] = (420, 250);
        let Some(Event::Tap(p)) = touch(&mut d, &points) else {
            panic!()
        };
        assert_eq!(p, (0.5, 0.25));
        // The state is clean for the next tap.
        assert!(matches!(
            touch(&mut d, &[(100, 100); 8]),
            Some(Event::Tap((0.1, 0.1)))
        ));
    }

    #[test]
    fn short_or_moving_touches_are_refused() {
        let mut d = decoder();
        assert!(matches!(touch(&mut d, &[(5, 5); 2]), Some(Event::Unsteady)));
        let line: Vec<_> = (0..20).map(|i| (i * 20, 100)).collect();
        assert!(matches!(touch(&mut d, &line), Some(Event::Unsteady)));
    }

    #[test]
    fn unchanged_position_comes_from_the_start_value() {
        let mut d = decoder();
        d.x.value = 300;
        d.y.value = 400;
        d.feed(EV_KEY, BTN_TOUCH, 1, 0);
        d.feed(EV_SYN, SYN_REPORT, 0, 0);
        d.feed(EV_KEY, BTN_TOUCH, 0, 100);
        assert!(matches!(
            d.feed(EV_SYN, SYN_REPORT, 0, 100),
            Some(Event::Tap((0.3, 0.4)))
        ));
    }

    #[test]
    fn lift_without_contact_is_ignored() {
        let mut d = decoder();
        d.feed(EV_KEY, BTN_TOUCH, 0, 0);
        assert!(d.feed(EV_SYN, SYN_REPORT, 0, 0).is_none());
    }
}
