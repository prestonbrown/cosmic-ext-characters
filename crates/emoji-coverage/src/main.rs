//! `emoji-coverage FONT`: reads one emoji sequence per line on stdin and prints `1` for each the
//! font draws and `0` for each it does not, one line of output per line of input.

#![cfg_attr(not(test), warn(clippy::print_stderr, clippy::print_stdout))]

#[macro_use]
#[path = "../../../src/say.rs"]
mod say;

use std::io::{BufRead, Write};

use emoji_coverage::Coverage;

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        say!("usage: emoji-coverage FONT < sequences");
        std::process::exit(2);
    };
    let data = std::fs::read(&path).unwrap_or_else(|e| {
        say!("emoji-coverage: cannot read {path}: {e}");
        std::process::exit(2);
    });
    let Some(font) = Coverage::new(&data) else {
        say!("emoji-coverage: {path} is not a font");
        std::process::exit(2);
    };
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let line = line.expect("stdin");
        let _ = writeln!(out, "{}", u8::from(font.draws(&line)));
    }
}
