//! Every Unicode character that has a name, with its block and category, and the search over the names.
//!
//! The tables in `unicode_tables.rs` are parallel arrays and one string blob: nothing is parsed or
//! copied at start-up and nothing points at anything, so the data stays in clean file pages that
//! count toward memory only when touched. The resident popup searches them only while it is open;
//! the viewer process browses them.

use crate::unicode_tables as t;

/// A block of the code space: `first..=last` named `off..off + len` in the block name blob.
#[derive(Debug)]
pub struct BlockRecord {
    pub first: u32,
    pub last: u32,
    pub off: u32,
    pub len: u8,
}

/// A view of one named character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Char {
    index: usize,
}

pub fn len() -> usize {
    t::CODE_POINTS.len()
}

pub fn get(index: usize) -> Option<Char> {
    (index < len()).then_some(Char { index })
}

pub fn iter() -> impl Iterator<Item = Char> {
    (0..len()).map(|index| Char { index })
}

/// The entry for `c`, when it has a name.
pub fn find(c: char) -> Option<Char> {
    t::CODE_POINTS
        .binary_search(&(c as u32))
        .ok()
        .map(|index| Char { index })
}

/// The name of the block holding code point `cp`.
pub fn block_of(cp: u32) -> Option<&'static str> {
    let i = t::BLOCKS.partition_point(|b| b.last < cp);
    let b = t::BLOCKS.get(i).filter(|b| b.first <= cp)?;
    Some(&t::BLOCK_NAMES[b.off as usize..b.off as usize + b.len as usize])
}

/// `U+2665`, with at least four digits.
pub fn code_label(c: char) -> String {
    format!("U+{:04X}", c as u32)
}

impl Char {
    pub fn index(&self) -> usize {
        self.index
    }

    pub fn ch(&self) -> char {
        char::from_u32(t::CODE_POINTS[self.index]).unwrap_or('\u{FFFD}')
    }

    /// The Unicode name in lower case: "rightwards double arrow".
    pub fn name(&self) -> &'static str {
        let from = t::NAME_OFFSETS[self.index] as usize;
        let to = t::NAME_OFFSETS[self.index + 1] as usize;
        &t::NAMES[from..to]
    }

    /// The name with a capital first letter, the way the viewer shows it.
    pub fn display_name(&self) -> String {
        let name = self.name();
        let mut chars = name.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => String::new(),
        }
    }

    pub fn block(&self) -> &'static str {
        block_of(self.ch() as u32).unwrap_or("No block")
    }

    pub fn category(&self) -> &'static str {
        t::CATEGORY_NAMES[t::CATEGORIES[self.index] as usize]
    }

    /// The general category's two letters, such as "Sm", by position in the generator's table.
    pub fn category_index(&self) -> u8 {
        t::CATEGORIES[self.index]
    }

    /// The general category's major class: 'L'etter, 'M'ark, 'N'umber, 'P'unctuation, 'S'ymbol,
    /// 'Z' separator or 'C' other.
    pub fn major(&self) -> char {
        match self.category_index() {
            0..=4 => 'L',
            5..=7 => 'M',
            8..=10 => 'N',
            11..=17 => 'P',
            18..=21 => 'S',
            22..=24 => 'Z',
            _ => 'C',
        }
    }

    /// `&rArr;` when HTML has a name for it, else `&#x21D2;`.
    pub fn html_entity(&self) -> String {
        let cp = self.ch() as u32;
        match t::HTML_NAMES.binary_search_by_key(&cp, |&(c, _)| c) {
            Ok(i) => format!("&{};", t::HTML_NAMES[i].1),
            Err(_) => format!("&#x{cp:X};"),
        }
    }

    /// The UTF-8 bytes as hex pairs: "E2 87 92".
    pub fn utf8_hex(&self) -> String {
        let mut buf = [0u8; 4];
        self.ch()
            .encode_utf8(&mut buf)
            .bytes()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

pub fn category_name(index: u8) -> &'static str {
    t::CATEGORY_NAMES[index as usize]
}

const WORD_EXACT: u32 = 1000;
const WORD_PREFIX: u32 = 400;
const SUBSTRING: u32 = 100;
const CODE_DIGITS: u32 = 50;

/// The code point a query names outright: `U+2665`, `0x2665`, `&#x2665;`, or one pasted character.
pub fn code_of(query: &str) -> Option<u32> {
    let q = query.trim();
    let mut chars = q.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return Some(c as u32);
    }
    let lower = q.to_lowercase();
    let hex = lower
        .strip_prefix("u+")
        .or_else(|| lower.strip_prefix("0x"))
        .or_else(|| {
            lower
                .strip_prefix("&#x")
                .map(|r| r.strip_suffix(';').unwrap_or(r))
        })?;
    u32::from_str_radix(hex, 16)
        .ok()
        .filter(|&cp| char::from_u32(cp).is_some())
}

fn tokens(query: &str) -> Vec<String> {
    query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The score of one token against one name and code point, or None.
fn token_score(name: &str, cp: u32, token: &str) -> Option<u32> {
    let mut best = 0;
    for w in name.split(|c: char| !c.is_alphanumeric()) {
        if w == token {
            best = best.max(WORD_EXACT);
        } else if w.starts_with(token) {
            best = best.max(WORD_PREFIX);
        }
    }
    if best == 0 && token.len() >= 3 && name.contains(token) {
        best = SUBSTRING;
    }
    if (2..=6).contains(&token.len())
        && let Ok(v) = u32::from_str_radix(token, 16)
        && v == cp
    {
        best = best.max(CODE_DIGITS);
    }
    (best > 0).then_some(best)
}

/// Indices of the characters matching `query`, best first. Every word must match a name word
/// exactly or by prefix, or (from three letters) sit inside the name; a bare hex number also
/// matches the code point. `U+2665`, `0x2665` and a single pasted character name that character
/// first. Equal scores put the shorter name first, then code point order.
pub fn search(query: &str) -> Vec<u32> {
    search_filtered(query, usize::MAX, |_| true).0
}

/// One match as a sortable number, best first when sorted descending: score (16 bits), shorter
/// name first (8 bits), then the earlier table entry first (32 bits).
fn sort_key(score: u32, name_len: usize, index: usize) -> u64 {
    let shorter = 255 - name_len.min(255) as u64;
    u64::from(score.min(0xFFFF)) << 48 | shorter << 32 | (u64::from(u32::MAX) - index as u64)
}

fn index_of_key(key: u64) -> u32 {
    (u64::from(u32::MAX) - (key & u64::from(u32::MAX))) as u32
}

/// Like [`search`], keeping only characters `keep` accepts: the first `limit` of them, best first,
/// and how many were accepted in all. A broad query ("a") matches most of the table, so the work
/// is kept to one eight-byte key per match.
pub fn search_filtered(
    query: &str,
    limit: usize,
    keep: impl Fn(Char) -> bool,
) -> (Vec<u32>, usize) {
    let direct = code_of(query).and_then(|cp| char::from_u32(cp).and_then(find));
    let tokens = tokens(query);
    let mut keys: Vec<u64> = Vec::new();
    if !tokens.is_empty() {
        for i in 0..len() {
            let c = Char { index: i };
            let (name, cp) = (c.name(), t::CODE_POINTS[i]);
            let mut total = 0;
            for tok in &tokens {
                match token_score(name, cp, tok) {
                    Some(s) => total += s,
                    None => {
                        total = 0;
                        break;
                    }
                }
            }
            if total > 0 && keep(c) {
                keys.push(sort_key(total, name.len(), i));
            }
        }
    }
    keys.sort_unstable_by(|a, b| b.cmp(a));
    let index = index_of_key;
    let direct = direct.filter(|&d| keep(d));
    let mut total = keys.len();
    let mut out: Vec<u32> = Vec::new();
    if let Some(d) = direct {
        out.push(d.index as u32);
        if keys.iter().any(|&k| index(k) as usize == d.index) {
            // Counted once, listed first.
        } else {
            total += 1;
        }
    }
    for &k in &keys {
        if out.len() >= limit {
            break;
        }
        if direct.is_some_and(|d| d.index == index(k) as usize) {
            continue;
        }
        out.push(index(k));
    }
    out.truncate(limit);
    (out, total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_match_keeps_its_table_index_past_65535_and_sorts_by_score_then_length_then_index() {
        assert_eq!(index_of_key(sort_key(500, 12, 70_000)), 70_000);
        assert_eq!(index_of_key(sort_key(1, 3, 0)), 0);
        let best = sort_key(500, 20, 70_000);
        assert!(best > sort_key(400, 3, 1), "score first");
        assert!(sort_key(500, 5, 9) > best, "then the shorter name");
        assert!(sort_key(500, 20, 69_999) > best, "then the earlier entry");
        assert!(
            sort_key(500, 20, 70_000 - 65_536) > best,
            "no aliasing at 65,536"
        );
    }

    fn chars(query: &str, n: usize) -> Vec<char> {
        search(query)
            .iter()
            .take(n)
            .map(|&i| get(i as usize).unwrap().ch())
            .collect()
    }

    #[test]
    fn the_table_holds_the_named_characters() {
        assert_eq!(len(), 40470);
        assert_eq!(get(0).unwrap().ch(), ' ');
        assert_eq!(get(0).unwrap().name(), "space");
    }

    #[test]
    fn names_blocks_and_categories_are_looked_up_by_character() {
        let c = find('\u{21D2}').unwrap();
        assert_eq!(c.name(), "rightwards double arrow");
        assert_eq!(c.display_name(), "Rightwards double arrow");
        assert_eq!(c.block(), "Arrows");
        assert_eq!(c.category(), "Math symbol");
        assert_eq!(c.utf8_hex(), "E2 87 92");
        assert_eq!(c.html_entity(), "&rArr;");
        assert_eq!(code_label(c.ch()), "U+21D2");
    }

    #[test]
    fn a_character_without_an_html_name_gets_a_numeric_entity() {
        assert_eq!(find('\u{2665}').unwrap().html_entity(), "&hearts;");
        assert_eq!(find('\u{2766}').unwrap().html_entity(), "&#x2766;");
    }

    #[test]
    fn unnamed_and_computed_name_characters_are_not_listed() {
        assert!(find('\u{0}').is_none(), "control");
        assert!(
            find('\u{4E00}').is_none(),
            "CJK ideograph has a computed name"
        );
        assert!(
            find('\u{AC00}').is_none(),
            "Hangul syllable has a computed name"
        );
        assert!(find('\u{E000}').is_none(), "private use");
    }

    #[test]
    fn blocks_come_from_the_ranges() {
        assert_eq!(block_of(0x41), Some("Basic Latin"));
        assert_eq!(block_of(0xE9), Some("Latin-1 Supplement"));
        assert_eq!(block_of(0x2500), Some("Box Drawing"));
        assert_eq!(block_of(0x20AC), Some("Currency Symbols"));
    }

    #[test]
    fn a_filter_limits_the_list_and_the_count_covers_every_match() {
        let (first, total) = search_filtered("arrow", 5, |c| c.major() == 'S');
        assert_eq!(first.len(), 5);
        let all: Vec<u32> = search("arrow")
            .into_iter()
            .filter(|&i| get(i as usize).unwrap().major() == 'S')
            .collect();
        assert_eq!(total, all.len());
        assert_eq!(first, all[..5], "the same order as the full search");
    }

    #[test]
    fn a_direct_code_is_listed_first_and_counted_once() {
        let (first, total) = search_filtered("U+2192", 10, |_| true);
        assert_eq!(get(first[0] as usize).unwrap().ch(), '\u{2192}');
        assert_eq!(
            total, 1,
            "no name has the code in it, so the character is the only match"
        );
    }

    #[test]
    fn a_filtered_out_direct_code_is_not_listed() {
        assert_eq!(
            search_filtered("U+2192", 10, |c| c.major() == 'L'),
            (vec![], 0)
        );
    }

    #[test]
    fn heart_finds_the_suits_and_the_floral_heart() {
        let found = chars("heart", 400);
        for c in ['\u{2665}', '\u{2661}', '\u{2766}'] {
            assert!(found.contains(&c), "{c} is a heart");
        }
    }

    #[test]
    fn e_acute_puts_the_latin_letter_first() {
        let found = chars("e acute", 5);
        assert_eq!(found[0], '\u{E9}');
        assert!(found.contains(&'\u{C9}'));
    }

    #[test]
    fn a_code_or_a_pasted_character_names_that_character() {
        assert_eq!(chars("U+2665", 1), vec!['\u{2665}']);
        assert_eq!(chars("0xE9", 1), vec!['\u{E9}']);
        assert_eq!(chars("é", 1), vec!['\u{E9}']);
        assert_eq!(chars("&#x20AC;", 1), vec!['\u{20AC}']);
    }

    #[test]
    fn bare_hex_matches_the_code_after_the_names() {
        assert_eq!(chars("e9", 5), vec!['\u{E9}']);
        // "ab" is the code of the left angle quotation mark and the start of many names.
        let found = chars("ab", 20000);
        assert!(found.contains(&'\u{AB}'));
        assert_ne!(found[0], '\u{AB}', "a name match outranks the code");
    }

    #[test]
    fn every_word_must_match_and_nonsense_finds_nothing() {
        assert!(search("rightwards arrow").len() < search("arrow").len());
        assert!(search("zzzzqq").is_empty());
        assert!(search("").is_empty());
    }

    #[test]
    fn equal_scores_put_the_shorter_name_first() {
        let found = chars("euro", 3);
        assert_eq!(found[0], '\u{20AC}', "euro sign");
    }
}
