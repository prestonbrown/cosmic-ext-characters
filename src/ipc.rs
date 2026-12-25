//! The control socket between `cosmic-ext-characters toggle` and the resident service.
//!
//! One line per command: `toggle <µs>`, `show <µs>`, `hide` or `quit`. The number is the client's
//! CLOCK_REALTIME send time in microseconds, so the service can log how long a show took from the
//! key press that caused it.

use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Toggle {
        sent_us: u128,
    },
    Show {
        sent_us: u128,
    },
    Hide,
    /// Stops the service.
    Quit,
}

impl Command {
    pub fn parse(line: &str) -> Option<Command> {
        let mut parts = line.split_whitespace();
        let verb = parts.next()?;
        let sent_us = parts.next().and_then(|t| t.parse().ok()).unwrap_or(0);
        Some(match verb {
            "toggle" => Command::Toggle { sent_us },
            "show" => Command::Show { sent_us },
            "hide" => Command::Hide,
            "quit" => Command::Quit,
            _ => return None,
        })
    }

    pub fn to_line(self) -> String {
        match self {
            Command::Toggle { sent_us } => format!("toggle {sent_us}\n"),
            Command::Show { sent_us } => format!("show {sent_us}\n"),
            Command::Hide => "hide\n".to_string(),
            Command::Quit => "quit\n".to_string(),
        }
    }
}

/// Gives a test instance its own control socket.
pub const SOCKET_VAR: &str = "CHARACTERS_SOCKET";

/// `$CHARACTERS_SOCKET` if set (tests and vdesk runs use their own), otherwise
/// `$XDG_RUNTIME_DIR/cosmic-ext-characters.sock`. Without a runtime directory the socket, lock and
/// log go in a private per-user folder under `/tmp`, never in `/tmp` itself.
pub fn socket_path() -> PathBuf {
    if let Some(p) = std::env::var_os(SOCKET_VAR) {
        return PathBuf::from(p);
    }
    let dir = match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => {
            // SAFETY: getuid has no failure mode and no arguments.
            let uid = unsafe { libc::getuid() };
            let base = Path::new("/tmp");
            private_dir(base, uid).unwrap_or_else(|e| {
                crate::log(&format!("no private folder for the socket: {e}"));
                base.join(format!("cosmic-ext-characters-{uid}"))
            })
        }
    };
    dir.join("cosmic-ext-characters.sock")
}

/// `<base>/cosmic-ext-characters-<uid>`, made with mode 0700 when missing. An existing folder
/// must belong to `uid` and be closed to others, so nobody else can plant the lock or the socket.
fn private_dir(base: &Path, uid: u32) -> std::io::Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let dir = base.join(format!("cosmic-ext-characters-{uid}"));
    match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => return Ok(dir),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let meta = std::fs::symlink_metadata(&dir)?;
    if meta.is_dir() && meta.uid() == uid && meta.mode() & 0o077 == 0 {
        Ok(dir)
    } else {
        Err(std::io::Error::other(format!(
            "{} is not a private folder of this user",
            dir.display()
        )))
    }
}

/// The socket of the running viewer window, next to the service's.
pub fn viewer_socket_path() -> PathBuf {
    socket_path().with_file_name("cosmic-ext-characters-viewer.sock")
}

/// The line that asks a running viewer to come forward showing `query`.
pub fn raise_line(query: &str) -> String {
    format!("raise {}\n", query.replace(['\n', '\r'], " "))
}

/// The query in a raise line, or None when the line is something else.
pub fn parse_raise(line: &str) -> Option<String> {
    let rest = line.strip_prefix("raise")?;
    if !(rest.is_empty() || rest.starts_with(' ')) {
        return None;
    }
    Some(rest.trim().to_owned())
}

/// Asks the viewer listening on `socket` to come forward showing `query`.
pub fn raise_viewer(socket: &Path, query: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut stream = std::os::unix::net::UnixStream::connect(socket)?;
    stream.write_all(raise_line(query).as_bytes())
}

/// Proof that this process is the service: the lock it holds for its lifetime.
pub struct Claim {
    _lock: std::fs::File,
}

/// The socket bound by [`claim`], for the UI's control subscription to take.
static LISTENER: Mutex<Option<UnixListener>> = Mutex::new(None);

/// The socket this process claimed.
static CLAIMED: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

/// Removes the socket this process claimed, if it claimed one.
pub fn remove_claimed_socket() {
    if let Some(socket) = CLAIMED.lock().unwrap().take() {
        let _ = std::fs::remove_file(socket);
    }
}

/// Makes this process the service at `socket`: takes an exclusive lock on `<socket>.lock`, then
/// replaces any stale socket and binds it. None when another live service holds the lock, so two
/// can never run at once.
pub fn claim(socket: &Path) -> std::io::Result<Option<(Claim, UnixListener)>> {
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(socket.with_extension("lock"))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
        Err(std::fs::TryLockError::Error(e)) => return Err(e),
    }
    let _ = std::fs::remove_file(socket);
    let listener = UnixListener::bind(socket)?;
    *CLAIMED.lock().unwrap() = Some(socket.to_owned());
    Ok(Some((Claim { _lock: lock }, listener)))
}

pub fn set_listener(listener: UnixListener) {
    *LISTENER.lock().unwrap() = Some(listener);
}

pub fn take_listener() -> Option<UnixListener> {
    LISTENER.lock().unwrap().take()
}

pub fn now_us() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_micros())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fallback_folder_is_private_and_a_looser_one_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let base = tempfile::tempdir().unwrap();
        // SAFETY: getuid has no arguments and cannot fail.
        let uid = unsafe { libc::getuid() };
        let dir = private_dir(base.path(), uid).unwrap();
        assert_eq!(
            dir,
            base.path().join(format!("cosmic-ext-characters-{uid}"))
        );
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        assert_eq!(private_dir(base.path(), uid).unwrap(), dir, "reusable");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(private_dir(base.path(), uid).is_err(), "open to others");
    }

    #[test]
    fn a_folder_owned_by_someone_else_is_refused() {
        let base = tempfile::tempdir().unwrap();
        // The folder is made by this user, but the caller says it must belong to another uid.
        // SAFETY: getuid has no arguments and cannot fail.
        let mine = unsafe { libc::getuid() };
        let theirs = mine + 1;
        std::fs::create_dir(base.path().join(format!("cosmic-ext-characters-{theirs}"))).unwrap();
        assert!(private_dir(base.path(), theirs).is_err());
    }

    #[test]
    fn parses_each_command() {
        assert_eq!(
            Command::parse("toggle 1734490000123456"),
            Some(Command::Toggle {
                sent_us: 1734490000123456
            })
        );
        assert_eq!(
            Command::parse("show 42\n"),
            Some(Command::Show { sent_us: 42 })
        );
        assert_eq!(Command::parse("hide"), Some(Command::Hide));
        assert_eq!(Command::parse("quit\n"), Some(Command::Quit));
    }

    #[test]
    fn a_missing_or_bad_time_is_zero_not_an_error() {
        assert_eq!(
            Command::parse("toggle"),
            Some(Command::Toggle { sent_us: 0 })
        );
        assert_eq!(
            Command::parse("show soon"),
            Some(Command::Show { sent_us: 0 })
        );
    }

    #[test]
    fn rejects_unknown_and_empty_lines() {
        assert_eq!(Command::parse("frobnicate"), None);
        assert_eq!(Command::parse(""), None);
    }

    #[test]
    fn a_line_round_trips() {
        for c in [
            Command::Toggle { sent_us: 7 },
            Command::Show { sent_us: 9 },
            Command::Hide,
            Command::Quit,
        ] {
            assert_eq!(Command::parse(&c.to_line()), Some(c));
        }
    }

    #[test]
    fn a_raise_line_round_trips_its_query() {
        assert_eq!(parse_raise(&raise_line("arrow")), Some("arrow".to_owned()));
        assert_eq!(parse_raise(&raise_line("")), Some(String::new()));
        assert_eq!(parse_raise("raise"), Some(String::new()));
    }

    #[test]
    fn a_newline_in_the_query_cannot_end_the_line_early() {
        let line = raise_line("a\nhide");
        assert_eq!(line.matches('\n').count(), 1);
        assert_eq!(parse_raise(line.trim_end()), Some("a hide".to_owned()));
    }

    #[test]
    fn other_lines_are_not_raise_lines() {
        assert_eq!(parse_raise("raised"), None);
        assert_eq!(parse_raise("toggle 5"), None);
    }

    #[test]
    fn the_viewer_socket_is_not_the_services() {
        let s = socket_path();
        let v = viewer_socket_path();
        assert_ne!(s, v);
        assert_ne!(s.with_extension("lock"), v.with_extension("lock"));
        assert_eq!(s.parent(), v.parent());
    }

    #[test]
    fn a_raise_reaches_the_viewer_that_holds_the_socket() {
        use std::io::Read;
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("v.sock");
        let (_claim, listener) = claim(&sock).unwrap().unwrap();
        raise_viewer(&sock, "snow").unwrap();
        let (mut stream, _) = listener.accept().unwrap();
        let mut got = String::new();
        stream.read_to_string(&mut got).unwrap();
        assert_eq!(parse_raise(got.trim_end()), Some("snow".to_owned()));
    }

    #[test]
    fn a_second_claim_on_the_same_socket_is_refused_until_the_first_ends() {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("s.sock");
        let first = claim(&sock).unwrap();
        assert!(first.is_some());
        assert!(claim(&sock).unwrap().is_none(), "two services at once");
        drop(first);
        assert!(
            claim(&sock).unwrap().is_some(),
            "the lock is released with the first service"
        );
    }
}
