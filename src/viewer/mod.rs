//! The character viewer: a normal window, started on demand by `cosmic-ext-characters viewer`. It
//! browses every named Unicode character by symbol set, searches names and codes, and shows one
//! character large with its code point, encodings, block and the fonts that have it. The resident
//! popup never loads any of this.

mod app;
mod focus;
mod fonts;
mod key;
mod keys;
mod sets;
mod shape;
mod view;

use characters_data::unicode::Char;

pub use app::run;

/// What the viewer draws for a character: combining marks get a dotted circle to sit on.
pub fn shown(c: Char) -> String {
    match c.category() {
        "Nonspacing mark" | "Spacing mark" | "Enclosing mark" => format!("\u{25CC}{}", c.ch()),
        _ => c.ch().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use characters_data::unicode;

    #[test]
    fn a_combining_mark_is_drawn_on_a_dotted_circle_and_a_letter_alone() {
        assert_eq!(shown(unicode::find('\u{301}').unwrap()), "\u{25CC}\u{301}");
        assert_eq!(shown(unicode::find('e').unwrap()), "e");
    }
}
