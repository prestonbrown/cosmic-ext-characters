//! Emoji the installed color font cannot draw. An older Noto Color Emoji lacks the newest ones,
//! which would show as blanks or as their parts. The service asks once at start: a child process of
//! the same program shapes every emoji with the font and prints what fails, so neither the font nor
//! the shaper stays in the service's memory. Until it has answered, and in any process that does
//! not ask, every emoji is listed.

use std::os::fd::AsRawFd;
use std::sync::OnceLock;

static HIDDEN: OnceLock<Hidden> = OnceLock::new();

/// What the font lacks, as indices into the emoji tables, ascending.
#[derive(Default)]
pub struct Hidden {
    /// Not drawn at all, so not listed.
    gone: Vec<usize>,
    /// Drawn plain but not in every skin tone, so listed without tones.
    untoned: Vec<usize>,
}

impl Hidden {
    /// Every table entry, or skin tone of one, that `draws` says no to.
    pub fn find(draws: impl Fn(&str) -> bool) -> Hidden {
        let mut found = Hidden::default();
        for e in characters_data::iter() {
            if !draws(e.text()) {
                found.gone.push(e.index());
            } else if e.has_tones() && !(1..=5).all(|tone| draws(&e.toned(tone))) {
                found.untoned.push(e.index());
            }
        }
        found
    }

    /// Reads what `print_missing` printed.
    fn parse(answer: &str) -> Option<Hidden> {
        let mut lines = answer.lines();
        if lines.next() != Some(HEADER) {
            return None;
        }
        let mut found = Hidden::default();
        for line in lines {
            match line.strip_prefix(UNTONED) {
                Some(index) => found.untoned.push(index.parse().ok()?),
                None => found.gone.push(line.parse().ok()?),
            }
        }
        // An old font lacks a few. One that lacks most is damaged, and hiding by it would empty the
        // grid.
        if found.gone.len() > characters_data::len() / 2 {
            return None;
        }
        found.gone.sort_unstable();
        Some(found)
    }

    pub fn is_empty(&self) -> bool {
        self.gone.is_empty()
    }

    pub fn has(&self, index: usize) -> bool {
        self.gone.binary_search(&index).is_ok()
    }
}

/// What is known to be left out.
pub fn hidden() -> &'static Hidden {
    static NONE: Hidden = Hidden {
        gone: Vec::new(),
        untoned: Vec::new(),
    };
    HIDDEN.get().unwrap_or(&NONE)
}

/// The hidden command `start` runs.
pub const COMMAND: &str = "missing-emoji";
/// The first line of `print_missing`, so that a child that failed is not read as "all drawn".
const HEADER: &str = "missing";
/// Marks a line of `print_missing` for an entry drawn plain only.
const UNTONED: &str = "untoned ";

/// Asks a child about the font without holding up anything else.
pub fn start() {
    let spawned = std::thread::Builder::new()
        .name("emoji font".into())
        .stack_size(64 * 1024)
        .spawn(|| {
            let started = std::time::Instant::now();
            let Some(mut hidden) = ask().as_deref().and_then(Hidden::parse) else {
                crate::log("emoji font not read; every emoji is listed");
                return;
            };
            crate::log(&format!(
                "emoji font: {} not drawn, {} without tones, {:.1} ms",
                hidden.gone.len(),
                hidden.untoned.len(),
                started.elapsed().as_secs_f64() * 1000.0
            ));
            characters_data::set_untoned(std::mem::take(&mut hidden.untoned));
            let _ = HIDDEN.set(hidden);
        });
    if let Err(e) = spawned {
        crate::log(&format!("emoji font not read: {e}"));
    }
}

/// What `COMMAND` does: prints the table entries the font does not draw. False when the font
/// could not be read.
pub fn print_missing() -> bool {
    let Some(hidden) = font_file().and_then(|path| look(&path)) else {
        return false;
    };
    println!("{HEADER}");
    for index in hidden.gone {
        println!("{index}");
    }
    for index in hidden.untoned {
        println!("{UNTONED}{index}");
    }
    true
}

/// The output of a child running `COMMAND`. The service ignores SIGCHLD, so the child is read to
/// its end and its exit status is not asked for.
fn ask() -> Option<String> {
    output(std::process::Command::new(std::env::current_exe().ok()?).arg(COMMAND))
}

fn output(command: &mut std::process::Command) -> Option<String> {
    let mut child = command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .ok()?;
    let mut answer = String::new();
    std::io::Read::read_to_string(child.stdout.as_mut()?, &mut answer).ok()?;
    let _ = child.wait();
    Some(answer)
}

/// The file fontconfig gives for the font the grid draws with.
fn font_file() -> Option<String> {
    let answer = output(std::process::Command::new("fc-match").args([
        "-f",
        "%{family}\n%{file}",
        "Noto Color Emoji",
    ]))?;
    let (family, file) = answer.split_once('\n')?;
    // Another family stands in when the font is not installed; it says nothing about the grid.
    family
        .contains("Noto Color Emoji")
        .then(|| file.to_string())
}

/// Shapes every emoji with the font, mapped so that only the pages read are loaded, and none stay.
fn look(path: &str) -> Option<Hidden> {
    let file = std::fs::File::open(path).ok()?;
    let len = usize::try_from(file.metadata().ok()?.len()).ok()?;
    // SAFETY: a private, read-only mapping of an open file, unmapped below after its last use. A
    // font package replaces its file by renaming over it, which leaves this mapping whole.
    let map = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            len,
            libc::PROT_READ,
            libc::MAP_PRIVATE,
            file.as_raw_fd(),
            0,
        )
    };
    if map == libc::MAP_FAILED {
        return None;
    }
    // SAFETY: `map` is `len` readable bytes until the munmap below.
    let bytes = unsafe { std::slice::from_raw_parts(map.cast::<u8>(), len) };
    let hidden =
        emoji_coverage::Coverage::new(bytes).map(|font| Hidden::find(|text| font.draws(text)));
    // SAFETY: the mapping made above; nothing borrows it any more.
    unsafe { libc::munmap(map, len) };
    hidden
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_complete_answer_hides_anything() {
        let hidden = Hidden::parse("missing\n7\n3\nuntoned 4\n").expect("an answer");
        assert!(hidden.has(3) && hidden.has(7) && !hidden.has(4));
        assert_eq!(hidden.untoned, [4]);
        assert!(Hidden::parse("missing\n").is_some_and(|h| h.is_empty()));
        assert!(Hidden::parse("").is_none(), "the child died");
        assert!(Hidden::parse("error: no font\n").is_none());
    }

    #[test]
    fn a_font_that_draws_next_to_nothing_hides_nothing() {
        let all: String = (0..characters_data::len())
            .map(|i| format!("{i}\n"))
            .collect();
        assert!(Hidden::parse(&format!("missing\n{all}")).is_none());
    }

    #[test]
    fn what_the_font_does_not_draw_is_hidden() {
        let gone = characters_data::find("😀").expect("in the table").index();
        let kept = characters_data::find("👍").expect("in the table").index();
        let hidden = Hidden::find(|text| text != "😀");
        assert!(hidden.has(gone));
        assert!(!hidden.has(kept));
        assert!(Hidden::find(|_| true).is_empty());
        let wave = characters_data::find("👋").expect("in the table");
        let plain_only = Hidden::find(|text| text != wave.toned(3));
        assert_eq!(plain_only.untoned, [wave.index()]);
        assert!(plain_only.is_empty(), "the plain form stays listed");
    }
}
