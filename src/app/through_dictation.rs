//! Inserting through Prattle. Only one program can be the desktop's input method at a time, and
//! Prattle stays connected while it runs, so it puts text into the focused field for others.
//!
//! One JSON line each way on `$XDG_RUNTIME_DIR/cosmic-ext-prattle.sock`:
//! `{"insert":"text"}`, answered with `{"inserted":{"inserted":true,"sensitive":false}}`.

use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use text_insert::{Outcome, Report, Why};

use crate::focus;

const SOCKET: &str = "cosmic-ext-prattle.sock";
/// Prattle waits up to half a second for a text field.
const ANSWER_LIMIT: Duration = Duration::from_secs(1);

#[derive(serde::Deserialize)]
struct Line {
    inserted: Answer,
}
#[derive(serde::Deserialize)]
struct Answer {
    inserted: bool,
    sensitive: bool,
}

fn socket() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|dir| PathBuf::from(dir).join(SOCKET))
}

/// Hands `text` to Prattle when `report` says that another input method holds the seat.
/// Without Prattle the report stays as it is.
pub fn retry(report: Report, text: &str, may_send: impl Fn() -> bool) -> Report {
    match socket() {
        Some(socket)
            if report.outcome == Outcome::NotInserted(Why::Unavailable) && socket.exists() =>
        {
            // Until the keyboard has moved, Prattle's field is still the popup's own.
            std::thread::sleep(focus::KEYBOARD_BACK);
            insert_at(&socket, text, may_send).unwrap_or(report)
        }
        _ => report,
    }
}

/// None when no Prattle listens at `socket`.
fn insert_at(socket: &Path, text: &str, may_send: impl Fn() -> bool) -> Option<Report> {
    let stream = UnixStream::connect(socket).ok()?;
    if !may_send() {
        return Some(Outcome::NotInserted(Why::OtherWindow).into());
    }
    // From here the text may arrive even when the answer does not.
    Some(ask(&stream, text).unwrap_or_else(|e| Outcome::Unknown(e.to_string()).into()))
}

fn ask(mut stream: &UnixStream, text: &str) -> io::Result<Report> {
    stream.set_read_timeout(Some(ANSWER_LIMIT))?;
    let mut line = serde_json::to_vec(&serde_json::json!({ "insert": text }))?;
    line.push(b'\n');
    stream.write_all(&line)?;
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer)?;
    let Line { inserted } = serde_json::from_str(&answer)?;
    Ok(Report {
        outcome: if inserted.inserted {
            Outcome::Inserted
        } else {
            Outcome::NotInserted(Why::NoTextField)
        },
        sensitive: inserted.sensitive,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    /// A Prattle that gives `answer`, and what it was asked.
    fn dictation(
        answer: &'static str,
    ) -> (tempfile::TempDir, PathBuf, std::thread::JoinHandle<String>) {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("s");
        let listener = UnixListener::bind(&socket).unwrap();
        let asked = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            (&stream).write_all(answer.as_bytes()).unwrap();
            line
        });
        (dir, socket, asked)
    }

    #[test]
    fn dictation_inserts_the_text() {
        let (_dir, socket, asked) =
            dictation("{\"inserted\":{\"inserted\":true,\"sensitive\":true}}\n");
        let report = insert_at(&socket, "\u{1f600}", || true).unwrap();
        assert_eq!(report.outcome, Outcome::Inserted);
        assert!(report.sensitive);
        assert_eq!(asked.join().unwrap(), "{\"insert\":\"\u{1f600}\"}\n");
    }

    #[test]
    fn no_text_field_is_reported_as_such() {
        let (_dir, socket, _asked) =
            dictation("{\"inserted\":{\"inserted\":false,\"sensitive\":false}}\n");
        let report = insert_at(&socket, "x", || true).unwrap();
        assert_eq!(report.outcome, Outcome::NotInserted(Why::NoTextField));
    }

    #[test]
    fn an_answer_that_says_nothing_counts_as_unknown() {
        let (_dir, socket, _asked) = dictation("\n");
        let report = insert_at(&socket, "x", || true).unwrap();
        assert!(matches!(report.outcome, Outcome::Unknown(_)));
    }

    #[test]
    fn nothing_is_sent_for_a_window_that_was_left() {
        let (_dir, socket, asked) = dictation("");
        let report = insert_at(&socket, "x", || false).unwrap();
        assert_eq!(report.outcome, Outcome::NotInserted(Why::OtherWindow));
        assert_eq!(asked.join().unwrap(), "");
    }

    #[test]
    fn without_dictation_there_is_no_answer() {
        assert_eq!(insert_at(Path::new("/nonexistent/s"), "x", || true), None);
    }
}
