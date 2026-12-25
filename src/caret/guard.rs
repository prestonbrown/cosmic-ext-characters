//! Ends the keyboard grab from outside when this whole process has stopped.
//!
//! The panel's thread watches the main loop, and nothing inside a stopped process can watch the
//! thread. So a small process holds a second descriptor of the panel's Wayland connection and
//! waits for a sign of life. Without one it shuts the connection down, for both holders, and the
//! compositor gives the keyboard back as it does for any client that has gone.

use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::os::unix::process::CommandExt;
use std::process::{ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

/// The subcommand that runs the watching process.
pub const COMMAND: &str = "guard-panel";
/// How long the panel's process may be silent.
const SILENCE_LIMIT: Duration = Duration::from_millis(1500);
/// How often the panel's thread says that it runs.
const BEAT: Duration = Duration::from_millis(400);

/// The panel's end. Dropping it ends the watching process, and the connection with it.
pub struct Guard {
    beats: ChildStdin,
    next: Instant,
}

impl Guard {
    /// Starts the process that watches over `connection`. Returns once it is on its own, so the
    /// keyboard may be grabbed from here on.
    pub fn start(connection: BorrowedFd<'_>) -> io::Result<Guard> {
        // The link to the running program holds even after an update replaced the file.
        let mut child = Command::new("/proc/self/exe")
            .arg(COMMAND)
            .stdin(Stdio::piped())
            .stdout(connection.try_clone_to_owned()?)
            // A stop sent to the service's process group must not reach it.
            .process_group(0)
            .spawn()?;
        let beats = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        Ok(Guard {
            beats,
            next: Instant::now() + BEAT,
        })
    }

    /// Says that this process runs, when it is time to. Fails when the watching process has gone.
    pub fn beat(&mut self, now: Instant) -> io::Result<()> {
        if now >= self.next {
            self.beats.write_all(&[0])?;
            self.next = now + BEAT;
        }
        Ok(())
    }

    /// When the next `beat` is due.
    pub fn next(&self) -> Instant {
        self.next
    }
}

/// The watching process: signs of life arrive on stdin, stdout is the connection.
pub fn run() {
    watch(io::stdin(), io::stdout().as_fd(), SILENCE_LIMIT);
}

/// Shuts `connection` down when `beats` ends or has been silent for `limit`.
fn watch(mut beats: impl Read + AsFd, connection: BorrowedFd<'_>, limit: Duration) {
    let mut beat = [0; 16];
    loop {
        match readable(beats.as_fd(), limit) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Ok(true) => {}
            Ok(false) | Err(_) => break,
        }
        if !matches!(beats.read(&mut beat), Ok(1..)) {
            break;
        }
    }
    // SAFETY: a plain call on a descriptor that is open for as long as it is borrowed.
    unsafe { libc::shutdown(connection.as_raw_fd(), libc::SHUT_RDWR) };
}

fn readable(fd: BorrowedFd<'_>, limit: Duration) -> io::Result<bool> {
    let mut poll = libc::pollfd {
        fd: fd.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: one valid pollfd for the duration of the call.
    match unsafe { libc::poll(&mut poll, 1, limit.as_millis() as i32) } {
        -1 => Err(io::Error::last_os_error()),
        n => Ok(n > 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;

    /// Runs `watch` with a limit of 200 ms while `life` has the other end of the beats, and
    /// returns how long the connection stayed up.
    fn lasts(life: impl FnOnce(UnixStream)) -> Duration {
        let (ours, beats) = UnixStream::pair().unwrap();
        let (held, mut compositor) = UnixStream::pair().unwrap();
        // The panel's process keeps its own descriptor open, as a stopped one does.
        let second = held.try_clone().unwrap();
        let start = Instant::now();
        let guard = std::thread::spawn(move || {
            watch(beats, second.as_fd(), Duration::from_millis(200));
        });
        let seen = std::thread::spawn(move || {
            assert_eq!(compositor.read(&mut [0; 1]).unwrap(), 0, "hung up");
            start.elapsed()
        });
        life(ours);
        guard.join().unwrap();
        let lasted = seen.join().unwrap();
        drop(held);
        lasted
    }

    #[test]
    fn silence_ends_the_connection_though_the_other_holder_keeps_it_open() {
        let mut kept = None;
        let lasted = lasts(|ours| kept = Some(ours));
        assert!(lasted >= Duration::from_millis(190), "{lasted:?}");
        assert!(lasted < Duration::from_millis(1000), "{lasted:?}");
    }

    #[test]
    fn beats_keep_it_up_and_the_end_of_them_ends_it_at_once() {
        let lasted = lasts(|mut ours| {
            for _ in 0..8 {
                std::thread::sleep(Duration::from_millis(50));
                ours.write_all(&[0]).unwrap();
            }
        });
        assert!(lasted >= Duration::from_millis(390), "{lasted:?}");
        assert!(lasted < Duration::from_millis(590), "{lasted:?}");
    }
}
