//! The viewer's symbol sets: which named characters each one lists, and how a set or a search
//! becomes the sections of the grid.

use characters_data::unicode::{self, Char};

use crate::model::{Items, Kind, Section};

/// What the sidebar can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listing {
    Recent,
    Favorites,
    /// An index into [`SETS`].
    Set(usize),
    /// Every named character.
    All,
}

/// The table indices of those `texts` that are one character, which may carry a variation
/// selector. Each index comes once, at its first place.
pub fn indices_of<'a>(texts: impl Iterator<Item = &'a str>) -> Vec<u32> {
    let mut seen = std::collections::HashSet::new();
    texts
        .filter_map(|text| {
            let mut chars = text.chars().filter(|&c| c != '\u{FE0F}');
            let c = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            unicode::find(c).map(|c| c.index() as u32)
        })
        .filter(|&i| seen.insert(i))
        .collect()
}

/// One section of hand-picked characters, or none when there are none.
pub fn picked_section(title: String, indices: &[u32]) -> Vec<Section> {
    if indices.is_empty() {
        return Vec::new();
    }
    vec![Section {
        title,
        kind: Kind::Symbols,
        items: Items::List(indices.to_vec()),
    }]
}

/// A named set of characters, chosen by blocks, by general category within blocks, or by words in
/// the name.
pub struct Set {
    /// Fluent message id of the set's name.
    pub id: &'static str,
    /// The character drawn beside the name.
    pub glyph: &'static str,
    ranges: &'static [(u32, u32)],
    rule: Rule,
}

#[derive(Clone, Copy)]
enum Rule {
    /// Everything in the ranges.
    All,
    /// Letters and marks (general categories starting with L or M) in the ranges.
    Letters,
    /// Punctuation in the ranges.
    Punctuation,
    /// Math symbols in the ranges (and everything in the ranges beyond the first, which are whole blocks).
    Math,
    /// Currency symbols anywhere.
    Currency,
    /// Characters in the ranges whose name has one of these words.
    Words(&'static [&'static str]),
}

const BASIC_AND_LATIN1: (u32, u32) = (0x20, 0xFF);

pub const SETS: [Set; 10] = [
    Set {
        id: "set-arrows",
        glyph: "\u{2192}",
        ranges: &[
            (0x2190, 0x21FF),
            (0x27F0, 0x27FF),
            (0x2900, 0x297F),
            (0x2B00, 0x2BFF),
            (0x1F800, 0x1F8FF),
        ],
        rule: Rule::All,
    },
    Set {
        id: "set-math",
        glyph: "\u{2211}",
        ranges: &[
            BASIC_AND_LATIN1,
            (0x2200, 0x22FF),
            (0x27C0, 0x27EF),
            (0x2980, 0x29FF),
            (0x2A00, 0x2AFF),
        ],
        rule: Rule::Math,
    },
    Set {
        id: "set-currency",
        glyph: "\u{20AC}",
        ranges: &[(0, 0x10FFFF)],
        rule: Rule::Currency,
    },
    Set {
        id: "set-latin",
        glyph: "\u{E9}",
        ranges: &[(0xA0, 0x24F), (0x300, 0x36F), (0x1E00, 0x1EFF)],
        rule: Rule::Letters,
    },
    Set {
        id: "set-punctuation",
        glyph: "\u{B6}",
        ranges: &[
            BASIC_AND_LATIN1,
            (0x2000, 0x206F),
            (0x2E00, 0x2E7F),
            (0x3000, 0x303F),
        ],
        rule: Rule::Punctuation,
    },
    Set {
        id: "set-stars",
        glyph: "\u{2605}",
        ranges: &[
            (0x2000, 0x206F),
            (0x25A0, 0x25FF),
            (0x2600, 0x26FF),
            (0x2700, 0x27BF),
        ],
        rule: Rule::Words(&[
            "star",
            "stars",
            "bullet",
            "asterisk",
            "sparkle",
            "sparkles",
            "snowflake",
            "florette",
        ]),
    },
    Set {
        id: "set-letterlike",
        glyph: "\u{2103}",
        ranges: &[(0x2100, 0x218F)],
        rule: Rule::All,
    },
    Set {
        id: "set-greek",
        glyph: "\u{3A9}",
        ranges: &[(0x370, 0x3FF), (0x1F00, 0x1FFF)],
        rule: Rule::All,
    },
    Set {
        id: "set-box",
        glyph: "\u{253C}",
        ranges: &[(0x2500, 0x259F)],
        rule: Rule::All,
    },
    Set {
        id: "set-technical",
        glyph: "\u{2318}",
        ranges: &[(0x2300, 0x23FF)],
        rule: Rule::All,
    },
];

fn in_ranges(ranges: &[(u32, u32)], cp: u32) -> bool {
    ranges.iter().any(|&(lo, hi)| (lo..=hi).contains(&cp))
}

fn is_math_symbol(c: Char) -> bool {
    c.category() == "Math symbol"
}

impl Set {
    pub fn contains(&self, c: Char) -> bool {
        let cp = c.ch() as u32;
        if !in_ranges(self.ranges, cp) {
            return false;
        }
        match self.rule {
            Rule::All => true,
            Rule::Letters => matches!(c.major(), 'L' | 'M'),
            Rule::Punctuation => c.major() == 'P',
            Rule::Math => {
                // The first range is Basic Latin and Latin-1, where only the operators count.
                let (lo, hi) = self.ranges[0];
                if (lo..=hi).contains(&cp) {
                    is_math_symbol(c)
                } else {
                    true
                }
            }
            Rule::Currency => c.category() == "Currency symbol",
            Rule::Words(words) => c
                .name()
                .split(|ch: char| !ch.is_alphanumeric())
                .any(|w| words.contains(&w)),
        }
    }

    /// Indices into the Unicode tables of the set's characters, in code point order.
    pub fn members(&self) -> Vec<u32> {
        unicode::iter()
            .filter(|&c| self.contains(c))
            .map(|c| c.index() as u32)
            .collect()
    }
}

/// The sections of a set's characters, one per Unicode block, titled with the block's name.
pub fn sections_of(indices: &[u32]) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    let mut run: Vec<u32> = Vec::new();
    let mut title = "";
    for &i in indices {
        let Some(c) = unicode::get(i as usize) else {
            continue;
        };
        if c.block() != title && !run.is_empty() {
            sections.push(section(title, std::mem::take(&mut run)));
        }
        title = c.block();
        run.push(i);
    }
    if !run.is_empty() {
        sections.push(section(title, run));
    }
    sections
}

fn section(title: &str, run: Vec<u32>) -> Section {
    Section {
        title: title.to_owned(),
        kind: Kind::Symbols,
        items: Items::List(run),
    }
}

/// Every named character, one section per block. Each block's characters are contiguous in the
/// tables, so a section is a range and nothing is listed up front.
pub fn all_sections() -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    let mut start = 0;
    while start < unicode::len() {
        let title = unicode::get(start).map_or("", |c| c.block());
        let mut end = start + 1;
        while end < unicode::len() && unicode::get(end).is_some_and(|c| c.block() == title) {
            end += 1;
        }
        sections.push(Section {
            title: title.to_owned(),
            kind: Kind::Symbols,
            items: Items::Range(start..end),
        });
        start = end;
    }
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(id: &str) -> &'static Set {
        SETS.iter().find(|s| s.id == id).unwrap()
    }

    fn has(set: &Set, c: char) -> bool {
        set.contains(unicode::find(c).unwrap())
    }

    #[test]
    fn arrows_hold_the_arrow_blocks_and_nothing_else() {
        let s = set("set-arrows");
        assert!(has(s, '\u{2192}'));
        assert!(has(s, '\u{27F6}'), "long rightwards arrow");
        assert!(!has(s, '\u{2200}'), "for all is math");
        assert!(!has(s, 'a'));
    }

    #[test]
    fn math_takes_operators_from_latin_1_and_whole_math_blocks() {
        let s = set("set-math");
        assert!(has(s, '+'));
        assert!(has(s, '\u{D7}'), "multiplication sign");
        assert!(!has(s, 'a'));
        assert!(!has(s, '$'), "currency is not math");
        assert!(has(s, '\u{2211}'), "n-ary summation");
        assert!(has(s, '\u{2A01}'), "supplemental operators");
    }

    #[test]
    fn currency_is_every_currency_symbol_wherever_it_lives() {
        let s = set("set-currency");
        assert!(has(s, '$'));
        assert!(has(s, '\u{A3}'));
        assert!(has(s, '\u{20AC}'));
        assert!(has(s, '\u{20BF}'), "bitcoin sign");
        assert!(!has(s, '+'));
    }

    #[test]
    fn latin_with_accents_has_accented_letters_and_the_combining_marks() {
        let s = set("set-latin");
        assert!(has(s, '\u{E9}'));
        assert!(has(s, '\u{1EA0}'), "a with dot below");
        assert!(has(s, '\u{301}'), "combining acute");
        assert!(!has(s, 'e'), "plain letters are Basic Latin");
        assert!(!has(s, '\u{A9}'), "the copyright sign is not a letter");
    }

    #[test]
    fn punctuation_has_quotes_and_dashes_but_not_symbols() {
        let s = set("set-punctuation");
        assert!(has(s, '!'));
        assert!(has(s, '\u{AB}'));
        assert!(has(s, '\u{2014}'), "em dash");
        assert!(!has(s, '+'));
        assert!(!has(s, '$'));
    }

    #[test]
    fn stars_and_bullets_are_picked_by_the_words_in_their_names() {
        let s = set("set-stars");
        assert!(has(s, '\u{2605}'), "black star");
        assert!(has(s, '\u{2022}'), "bullet");
        assert!(has(s, '\u{2731}'), "heavy asterisk");
        assert!(!has(s, '\u{25A0}'), "a square is neither");
    }

    #[test]
    fn greek_has_both_blocks_and_box_drawing_has_the_block_elements_too() {
        assert!(has(set("set-greek"), '\u{3A9}'));
        assert!(has(set("set-greek"), '\u{1F00}'));
        assert!(has(set("set-box"), '\u{2500}'));
        assert!(has(set("set-box"), '\u{2588}'), "full block");
        assert!(!has(set("set-box"), '\u{25A0}'));
    }

    #[test]
    fn set_sizes_are_what_the_blocks_hold() {
        // Box Drawing 128 + Block Elements 32; Miscellaneous Technical 256 (all assigned).
        assert_eq!(set("set-box").members().len(), 160);
        assert_eq!(set("set-technical").members().len(), 256);
        // Letterlike Symbols (80) and Number Forms (60 assigned of 64).
        assert_eq!(set("set-letterlike").members().len(), 140);
    }

    #[test]
    fn a_set_becomes_one_section_per_block_in_code_point_order() {
        let sections = sections_of(&set("set-arrows").members());
        let titles: Vec<&str> = sections.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles[0], "Arrows");
        assert_eq!(titles[1], "Supplemental Arrows-A");
        assert_eq!(titles[2], "Supplemental Arrows-B");
        assert!(titles.contains(&"Miscellaneous Symbols and Arrows"));
        assert_eq!(sections[0].items.len(), 112, "the Arrows block is full");
    }

    #[test]
    fn single_characters_are_listed_and_longer_sequences_left_out() {
        let got = indices_of(["\u{2192}", "\u{2764}\u{FE0F}", "👋🏽", "", "a"].into_iter());
        let chars: Vec<char> = got
            .iter()
            .map(|&i| unicode::get(i as usize).unwrap().ch())
            .collect();
        assert_eq!(chars, ['\u{2192}', '\u{2764}', 'a']);
    }

    #[test]
    fn the_whole_table_is_listed_by_block_and_every_character_once() {
        let sections = all_sections();
        let total: usize = sections.iter().map(|s| s.items.len()).sum();
        assert_eq!(total, unicode::len());
        assert_eq!(sections[0].title, "Basic Latin");
        assert_eq!(sections[0].items.get(0), Some(0));
    }
}
