//! Emoji data compiled into the binary, and the search over it.
//!
//! The tables in `tables.rs` are one string blob plus fixed-size records of offsets into it. Nothing
//! is parsed or copied at start-up and nothing points at anything, so the data stays in clean file
//! pages that count toward memory only when touched.

#![cfg_attr(not(test), warn(clippy::print_stderr, clippy::print_stdout))]

mod aliases;
mod search;
mod tables;
pub mod unicode;
mod unicode_tables;

pub use search::{Hit, search};

/// One emoji's place in the blob.
#[derive(Debug)]
pub struct Record {
    pub off: u32,
    pub text_len: u8,
    pub name_len: u8,
    pub kw_len: u16,
    pub group: u8,
    /// Bit 0: has the five skin tone variants.
    pub flags: u8,
}

/// The skin tones in the order of their modifiers; tone 0 is the plain yellow form.
pub const TONE_NAMES: [&str; 6] = [
    "Default",
    "Light",
    "Medium-light",
    "Medium",
    "Medium-dark",
    "Dark",
];

/// A view of one table entry.
#[derive(Clone, Copy, Debug)]
pub struct Emoji {
    index: usize,
}

/// Entries listed without their skin tones, ascending.
static UNTONED: std::sync::OnceLock<Vec<usize>> = std::sync::OnceLock::new();

/// Takes the skin tones from these entries, for a font that draws them only plain. The first call
/// decides for the life of the process.
pub fn set_untoned(mut indices: Vec<usize>) {
    indices.sort_unstable();
    let _ = UNTONED.set(indices);
}

pub fn len() -> usize {
    tables::RECORDS.len()
}

pub fn get(index: usize) -> Option<Emoji> {
    (index < len()).then_some(Emoji { index })
}

pub fn iter() -> impl Iterator<Item = Emoji> {
    (0..len()).map(|index| Emoji { index })
}

pub fn group_names() -> &'static [&'static str] {
    &tables::GROUP_NAMES
}

/// The entries of group `g`, which are contiguous and in Unicode's keyboard order.
pub fn group_range(g: usize) -> std::ops::Range<usize> {
    let start = tables::RECORDS.partition_point(|r| (r.group as usize) < g);
    let end = tables::RECORDS.partition_point(|r| (r.group as usize) <= g);
    start..end
}

/// True when the tables hold `c` by itself as an emoji: a character that draws as a color picture
/// without a variation selector. Answers from a sorted copy of the single-character entries, built
/// on first use.
pub fn is_picture(c: char) -> bool {
    static SINGLES: std::sync::OnceLock<Vec<char>> = std::sync::OnceLock::new();
    let singles = SINGLES.get_or_init(|| {
        let mut v: Vec<char> = iter()
            .filter_map(|e| {
                let mut chars = e.text().chars();
                let first = chars.next()?;
                chars.next().is_none().then_some(first)
            })
            .collect();
        v.sort_unstable();
        v
    });
    singles.binary_search(&c).is_ok()
}

/// The entry whose plain text is `text`.
pub fn find(text: &str) -> Option<Emoji> {
    iter().find(|e| e.text() == text)
}

impl Emoji {
    fn record(&self) -> &'static Record {
        &tables::RECORDS[self.index]
    }

    pub fn index(&self) -> usize {
        self.index
    }

    fn slice(&self, from: usize, len: usize) -> &'static str {
        let start = self.record().off as usize + from;
        &tables::BLOB[start..start + len]
    }

    /// The emoji itself, without a skin tone.
    pub fn text(&self) -> &'static str {
        self.slice(0, self.record().text_len as usize)
    }

    pub fn name(&self) -> &'static str {
        let r = self.record();
        self.slice(r.text_len as usize, r.name_len as usize)
    }

    /// The CLDR keywords, separated by `|`.
    pub fn keywords(&self) -> &'static str {
        let r = self.record();
        self.slice(r.text_len as usize + r.name_len as usize, r.kw_len as usize)
    }

    pub fn group(&self) -> usize {
        self.record().group as usize
    }

    pub fn has_tones(&self) -> bool {
        self.record().flags & 1 != 0
            && UNTONED
                .get()
                .is_none_or(|u| u.binary_search(&self.index).is_err())
    }

    /// The text with skin tone `tone` (1 to 5); anything else, or an emoji without tones, gives the plain form.
    pub fn toned(&self, tone: u8) -> String {
        if self.has_tones() {
            with_tone(self.text(), tone)
        } else {
            self.text().to_owned()
        }
    }

    /// The name, with the tone appended the way Unicode names variants.
    pub fn toned_name(&self, tone: u8) -> String {
        if self.has_tones() && (1..=5).contains(&tone) {
            format!(
                "{}: {} skin tone",
                self.name(),
                TONE_NAMES[tone as usize].to_lowercase()
            )
        } else {
            self.name().to_owned()
        }
    }
}

/// `text` with skin tone `tone` (1 to 5) placed right after its first character, dropping a variation
/// selector there. Tone 0 and out-of-range tones return `text` unchanged.
pub fn with_tone(text: &str, tone: u8) -> String {
    if !(1..=5).contains(&tone) {
        return text.to_owned();
    }
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let modifier = char::from_u32(0x1F3FA + u32::from(tone)).unwrap_or(first);
    let rest = chars.as_str();
    let rest = rest.strip_prefix('\u{FE0F}').unwrap_or(rest);
    let mut out = String::with_capacity(text.len() + 4);
    out.push(first);
    out.push(modifier);
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_entry_is_the_grinning_face() {
        let e = get(0).unwrap();
        assert_eq!(e.text(), "😀");
        assert_eq!(e.name(), "grinning face");
        assert_eq!(e.group(), 0);
    }

    #[test]
    fn groups_are_contiguous_and_cover_every_entry() {
        let mut next = 0;
        for g in 0..group_names().len() {
            let r = group_range(g);
            assert_eq!(r.start, next, "group {g} starts where the last ended");
            assert!(!r.is_empty(), "group {g} has entries");
            for i in r.clone() {
                assert_eq!(get(i).unwrap().group(), g);
            }
            next = r.end;
        }
        assert_eq!(next, len());
    }

    #[test]
    fn the_sixth_group_is_activities_and_the_last_is_flags() {
        assert_eq!(group_names()[5], "Activities");
        assert_eq!(group_names()[8], "Flags");
        assert_eq!(get(group_range(8).start).unwrap().text(), "🏁");
    }

    #[test]
    fn a_tone_goes_right_after_the_first_character() {
        assert_eq!(with_tone("👋", 1), "👋🏻");
        assert_eq!(with_tone("👋", 3), "👋🏽");
        assert_eq!(with_tone("👋", 5), "👋🏿");
    }

    #[test]
    fn a_tone_drops_the_variation_selector_after_the_base() {
        // U+1F3CB U+FE0F (person lifting weights) becomes U+1F3CB U+1F3FC.
        assert_eq!(with_tone("\u{1F3CB}\u{FE0F}", 2), "\u{1F3CB}\u{1F3FC}");
    }

    #[test]
    fn a_tone_keeps_the_rest_of_a_zwj_sequence() {
        // person + ZWJ + red hair.
        assert_eq!(
            with_tone("\u{1F9D1}\u{200D}\u{1F9B0}", 3),
            "\u{1F9D1}\u{1F3FD}\u{200D}\u{1F9B0}"
        );
    }

    #[test]
    fn tone_zero_and_out_of_range_change_nothing() {
        assert_eq!(with_tone("👋", 0), "👋");
        assert_eq!(with_tone("👋", 6), "👋");
    }

    #[test]
    fn a_picture_is_an_emoji_that_needs_no_variation_selector() {
        assert!(is_picture('\u{1F600}'), "grinning face");
        assert!(is_picture('\u{1F496}'), "sparkling heart");
        assert!(!is_picture('\u{2665}'), "heart suit needs FE0F");
        assert!(!is_picture('\u{2764}'), "red heart needs FE0F");
        assert!(!is_picture('a'));
    }

    #[test]
    fn waving_hand_has_tones_and_grinning_face_does_not() {
        assert!(find("👋").unwrap().has_tones());
        assert!(!find("😀").unwrap().has_tones());
        assert_eq!(find("😀").unwrap().toned(3), "😀");
        assert_eq!(
            find("👋").unwrap().toned_name(3),
            "waving hand: medium skin tone"
        );
    }

    #[test]
    fn keywords_come_from_cldr() {
        let heart = find("❤️").unwrap();
        assert_eq!(heart.name(), "red heart");
        assert!(heart.keywords().split('|').any(|k| k == "love"));
    }

    #[test]
    fn emoji_newer_than_the_font_are_left_out() {
        // Face with bags under eyes is Emoji 16.0; the next release's emoji are not in the tables.
        assert!(find("\u{1FAE9}").is_some());
        assert!(
            find("\u{1FAEB}").is_none(),
            "Emoji 18.0 crushed ball is excluded"
        );
    }
}
