//! cosmic-ext-characters: an emoji and symbols picker for COSMIC.
//!
//!   cosmic-ext-characters serve    the resident service (started with the session)
//!   cosmic-ext-characters toggle   show the popup, or hide it if shown (bind to Super+;)
//!   cosmic-ext-characters show | hide | quit
//!   cosmic-ext-characters viewer [--search TEXT]   the character viewer window
//!   cosmic-ext-characters keys install | remove | status
//!   cosmic-ext-characters --version | --help

#![cfg_attr(not(test), warn(clippy::print_stderr, clippy::print_stdout))]

#[macro_use]
mod say;
mod app;
mod caret;
mod clip;
mod drawable;
mod fl;
mod focus;
mod hold;
mod ipc;
mod keymap;
mod keys;
mod keys_offer;
mod layout;
mod leave;
mod memory;
mod menus;
mod model;
mod recents;
mod settings;
mod view;
mod viewer;

use std::io::Write;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::time::{Duration, Instant};

use ipc::{Command, now_us};

/// The display name, in one place: the window title, the toast and the messages.
pub const NAME: &str = "Characters";
pub const APP_ID: &str = "io.github.prestonbrown.cosmic-ext-characters";

const USAGE: &str = "usage: cosmic-ext-characters serve | toggle | show | hide | quit | viewer [--search TEXT] | keys install|remove|status | --version";

/// A log line on stderr, stamped with CLOCK_REALTIME microseconds so it lines up with the client's
/// send time. Lines hold timings and errors, never what was typed or picked.
pub fn log(what: &str) {
    say!("[{}] {what}", now_us());
}

/// Puts SIGCHLD back to its default. An ignored disposition survives `exec`, and a process that
/// inherits it can never wait for its own children: `Command::output()` fails with ECHILD.
pub fn restore_default_sigchld() {
    // SAFETY: resets one signal disposition; no handler is installed.
    unsafe { libc::signal(libc::SIGCHLD, libc::SIG_DFL) };
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result: Result<(), Box<dyn std::error::Error>> = match args.first().map(String::as_str) {
        Some("serve") => serve(),
        Some("toggle") => send(Command::Toggle { sent_us: now_us() }, true).map_err(Into::into),
        Some("show") => send(Command::Show { sent_us: now_us() }, true).map_err(Into::into),
        Some("hide") => send(Command::Hide, false).map_err(Into::into),
        Some("quit") => quit(),
        Some("hold-clipboard") => hold::run(),
        Some(caret::GUARD_COMMAND) => {
            caret::guard();
            return;
        }
        Some(drawable::COMMAND) => std::process::exit(i32::from(!drawable::print_missing())),
        Some(keys_offer::COMMAND) => {
            restore_default_sigchld();
            keys_offer::run();
            return;
        }
        Some("viewer") => {
            restore_default_sigchld();
            viewer::run(&args[1..])
        }
        Some("keys") => {
            let rest: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
            std::process::exit(keys::run(&rest));
        }
        Some("--version" | "-V") => {
            answer!("cosmic-ext-characters {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some("--help" | "-h") => {
            answer!("{USAGE}");
            return;
        }
        _ => {
            say!("{USAGE}");
            std::process::exit(2);
        }
    };
    if let Err(e) = result {
        log(&format!("error: {e}"));
        std::process::exit(1);
    }
}

/// Exits with one plain sentence when there is no Wayland compositor to draw on.
fn require_compositor() {
    if let Err(e) = wayland_client::Connection::connect_to_env() {
        say!(
            "cosmic-ext-characters: no Wayland desktop to show the picker on ({e}). Run it inside a COSMIC session."
        );
        std::process::exit(1);
    }
}

const MMAP_THRESHOLD: i32 = 64 * 1024;
const TRIM_THRESHOLD: i32 = 128 * 1024;

/// libcosmic's daemon starts a tokio runtime with one worker per core, whatever executor the app
/// names. Two workers are plenty for a socket and a timer, and each thread costs memory while the
/// popup is hidden. Must run before any thread starts.
fn limit_threads() {
    // SAFETY: called first thing in `serve`, while the process is still single-threaded.
    unsafe {
        std::env::set_var("TOKIO_WORKER_THREADS", "2");
        libc::mallopt(libc::M_ARENA_MAX, 2);
        // A fixed threshold keeps big buffers (surface frames, text layouts) in their own
        // mappings, which go back to the system on free, instead of growing the heap.
        libc::mallopt(libc::M_MMAP_THRESHOLD, MMAP_THRESHOLD);
        libc::mallopt(libc::M_TRIM_THRESHOLD, TRIM_THRESHOLD);
    }
}

fn serve() -> Result<(), Box<dyn std::error::Error>> {
    limit_threads();
    require_compositor();
    // Claim the socket before the UI starts: a second `serve` (autostart and a key press racing at
    // login) exits here instead of orphaning the first.
    let Some((_claim, listener)) = ipc::claim(&ipc::socket_path())? else {
        log("a service is already running");
        return Ok(());
    };
    log_to_file_unless_terminal();
    ipc::set_listener(listener);
    keys_offer::start();
    // The viewer is started as a separate process and never waited for.
    // SAFETY: setting a signal disposition before any thread exists.
    unsafe { libc::signal(libc::SIGCHLD, libc::SIG_IGN) };
    focus::watch();
    drawable::start();
    let settings = cosmic::app::Settings::default()
        .no_main_window(true)
        .exit_on_close(false);
    let result = cosmic::app::run::<app::Characters>(settings, ());
    let _ = std::fs::remove_file(ipc::socket_path());
    result?;
    Ok(())
}

/// How long `quit` waits for the service to go away.
const QUIT_TIMEOUT: Duration = Duration::from_secs(3);

fn quit() -> Result<(), Box<dyn std::error::Error>> {
    let path = ipc::socket_path();
    if UnixStream::connect(&path).is_err() {
        answer!("{NAME} is not running.");
        return Ok(());
    }
    send(Command::Quit, false)?;
    let deadline = Instant::now() + QUIT_TIMEOUT;
    while UnixStream::connect(&path).is_ok() {
        if Instant::now() > deadline {
            return Err("the service did not stop".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    answer!("{NAME} stopped.");
    Ok(())
}

/// Sends one command. With `start`, a missing service is started and the command retried for up
/// to three seconds, unless CHARACTERS_NO_START is set (test runs, where a fresh service would use
/// the real home folders).
fn send(cmd: Command, start: bool) -> std::io::Result<()> {
    let path = ipc::socket_path();
    let start = start && std::env::var_os("CHARACTERS_NO_START").is_none();
    let mut stream = match UnixStream::connect(&path) {
        Ok(s) => s,
        Err(_) if start => {
            require_compositor();
            start_service()?;
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                match UnixStream::connect(&path) {
                    Ok(s) => break s,
                    Err(e) if Instant::now() > deadline => return Err(e),
                    Err(_) => std::thread::sleep(Duration::from_millis(20)),
                }
            }
        }
        Err(e) => return Err(e),
    };
    stream.write_all(cmd.to_line().as_bytes())
}

fn start_service() -> std::io::Result<()> {
    log("no service running; starting one");
    let exe = std::env::current_exe()?;
    std::process::Command::new(exe)
        .arg("serve")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()?;
    Ok(())
}

/// Sends the service's stdout and stderr to the log beside the socket, however it was started,
/// unless a terminal is watching.
fn log_to_file_unless_terminal() {
    use std::io::IsTerminal;
    use std::os::fd::AsRawFd;
    if std::io::stderr().is_terminal() {
        return;
    }
    let path = ipc::socket_path().with_extension("log");
    // A new service starts a new log: the file lives in memory (tmpfs) and would only grow.
    match std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&path)
    {
        Ok(file) => unsafe {
            libc::dup2(file.as_raw_fd(), libc::STDOUT_FILENO);
            libc::dup2(file.as_raw_fd(), libc::STDERR_FILENO);
        },
        Err(e) => log(&format!("can't open {}: {e}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn children_can_be_waited_for_after_the_reset() {
        let waits = || std::process::Command::new("true").output().is_ok();
        // SAFETY: the disposition is restored below; no other test in this binary spawns children.
        unsafe { libc::signal(libc::SIGCHLD, libc::SIG_IGN) };
        assert!(!waits(), "an ignored SIGCHLD must make waiting fail");
        restore_default_sigchld();
        assert!(waits());
    }
}
