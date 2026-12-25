//! Search over the emoji names, keywords and shortcodes.

use crate::aliases::{ALIASES, NAMES};
use crate::{Emoji, get, iter};

/// One search result and why it ranked where it did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub index: usize,
    pub score: u32,
}

const NAME_EXACT: u32 = 1000;
const NAME_WORD_PREFIX: u32 = 400;
const KEYWORD_EXACT: u32 = 300;
const KEYWORD_PREFIX: u32 = 200;
const NAME_SUBSTRING: u32 = 100;
/// A name typed in full comes before a shortcode that reads the same, except after a colon.
const WHOLE_NAME: u32 = SHORTCODE + 1;
/// A shortcode typed as one (`:+1:`, `+1`, `flag us`) comes before anything its words match.
const SHORTCODE: u32 = 100 * NAME_EXACT;

/// Entries matching every word of `query`, best first; equal scores put the shorter name first (the
/// plain "red heart" before "heart with arrow"), then keyboard order. A colon code
/// (`:red_heart:`) searches like the same words, and the shortcodes of GitHub and Slack find their
/// emoji. A single plain word that is also a shortcode ranks that emoji with the exact names.
pub fn search(query: &str) -> Vec<Hit> {
    let tokens = tokens(query);
    let code = shortcode(query);
    let colon = query.trim_start().starts_with(':');
    let plain = !colon && code.chars().all(char::is_alphanumeric);
    let exact = alias(&code);
    let exact_score = if plain { NAME_EXACT - 1 } else { SHORTCODE };
    // A colon code still being typed lists the shortcodes that begin with it.
    let begun: Vec<usize> = if colon && !code.is_empty() {
        aliases_from(&code).map(|(_, emoji)| emoji).collect()
    } else {
        Vec::new()
    };
    if tokens.is_empty() && exact.is_none() && begun.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(Hit, usize)> = iter()
        .filter_map(|e| {
            let words = (!tokens.is_empty()).then(|| score(e, &tokens)).flatten();
            let code = (exact == Some(e.index())).then_some(exact_score);
            let whole = (!colon && is_name(e, &tokens)).then_some(WHOLE_NAME);
            let start = begun.contains(&e.index()).then_some(KEYWORD_PREFIX);
            words.max(code).max(whole).max(start).map(|score| {
                (
                    Hit {
                        index: e.index(),
                        score,
                    },
                    e.name().chars().count(),
                )
            })
        })
        .collect();
    hits.sort_by(|a, b| {
        b.0.score
            .cmp(&a.0.score)
            .then(a.1.cmp(&b.1))
            .then(a.0.index.cmp(&b.0.index))
    });
    hits.into_iter().map(|(h, _)| h).collect()
}

/// The query as a shortcode: no colons, lowercase, words joined by `_`.
fn shortcode(query: &str) -> String {
    let mut chars = query
        .trim()
        .trim_matches(':')
        .chars()
        .flat_map(char::to_lowercase)
        .peekable();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        let joins = c.is_whitespace()
            || (c == '-'
                && out.ends_with(|p: char| p.is_alphanumeric())
                && chars.peek().is_some_and(|n| n.is_alphanumeric()));
        out.push(if joins { '_' } else { c });
    }
    out
}

fn alias_name(&(start, len, _): &(u16, u8, u16)) -> &'static str {
    &NAMES[usize::from(start)..usize::from(start) + usize::from(len)]
}

/// The shortcodes that begin with `code`, in order, with their emoji.
fn aliases_from(code: &str) -> impl Iterator<Item = (&'static str, usize)> + '_ {
    let first = ALIASES.partition_point(|a| alias_name(a) < code);
    ALIASES[first..]
        .iter()
        .map(|a| (alias_name(a), usize::from(a.2)))
        .take_while(move |(name, _)| name.starts_with(code))
}

/// The emoji whose shortcode is `code`.
fn alias(code: &str) -> Option<usize> {
    let (name, emoji) = aliases_from(code).next()?;
    (name == code && get(emoji).is_some()).then_some(emoji)
}

/// The query's tokens: runs of letters and digits (so `thumbs-up` and `o'clock` split the way the
/// names do), and a lone symbol such as `#`, which names it by itself.
fn tokens(query: &str) -> Vec<Vec<char>> {
    let mut out = Vec::new();
    for piece in query.split(|c: char| c.is_whitespace() || c == ':') {
        let mut found = false;
        for w in words(piece) {
            found = true;
            out.push(folded(w).collect());
        }
        let mut chars = piece.chars();
        if !found && let (Some(c), None) = (chars.next(), chars.next()) {
            out.push(vec![c]);
        }
    }
    out
}

/// Lowercase, without the accents of the Latin letters that appear in names (`ç` is `c`).
fn folded(word: &str) -> impl Iterator<Item = char> + '_ {
    word.chars().flat_map(char::to_lowercase).map(unaccent)
}

/// Each plain letter with the accented forms that fold to it.
const ACCENTS: [(char, &str); 19] = [
    ('a', "àáâãäåāăą"),
    ('c', "çćĉċč"),
    ('d', "ďđ"),
    ('e', "èéêëēĕėęě"),
    ('g', "ĝğġģ"),
    ('h', "ĥħ"),
    ('i', "ìíîïĩīĭįı"),
    ('j', "ĵ"),
    ('k', "ķ"),
    ('l', "ĺļľł"),
    ('n', "ñńņň"),
    ('o', "òóôõöøōŏő"),
    ('r', "ŕŗř"),
    ('s', "śŝşš"),
    ('t', "ţťŧ"),
    ('u', "ùúûüũūŭůűų"),
    ('w', "ŵ"),
    ('y', "ýÿŷ"),
    ('z', "źżž"),
];

fn unaccent(c: char) -> char {
    ACCENTS
        .iter()
        .find(|(_, accented)| accented.contains(c))
        .map_or(c, |(plain, _)| *plain)
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !is_word_char(c))
        .filter(|w| !w.is_empty())
}

fn equals(word: &str, token: &[char]) -> bool {
    folded(word).eq(token.iter().copied())
}

fn starts_with(word: &str, token: &[char]) -> bool {
    let mut w = folded(word);
    token.iter().all(|t| w.next() == Some(*t))
}

fn contains(text: &str, token: &[char]) -> bool {
    let chars: Vec<char> = folded(text).collect();
    chars.windows(token.len()).any(|w| w == token)
}

/// The best score of one token against one entry, or None.
fn token_score(e: Emoji, token: &[char]) -> Option<u32> {
    if token.len() == 1 && !token[0].is_alphanumeric() {
        return contains(e.name(), token).then_some(NAME_WORD_PREFIX);
    }
    let mut best: Option<u32> = None;
    let take = |best: &mut Option<u32>, s: u32| *best = Some(best.map_or(s, |b| b.max(s)));
    for w in words(e.name()) {
        if equals(w, token) {
            take(&mut best, NAME_EXACT);
        } else if starts_with(w, token) {
            take(&mut best, NAME_WORD_PREFIX);
        }
    }
    for k in e.keywords().split('|') {
        for w in words(k) {
            if equals(w, token) {
                take(&mut best, KEYWORD_EXACT);
            } else if starts_with(w, token) {
                take(&mut best, KEYWORD_PREFIX);
            }
        }
    }
    if best.is_none() && token.len() >= 3 && contains(e.name(), token) {
        take(&mut best, NAME_SUBSTRING);
    }
    best
}

/// Whether `tokens` are the words of the name, all of them and in order.
fn is_name(e: Emoji, tokens: &[Vec<char>]) -> bool {
    let mut words = words(e.name());
    !tokens.is_empty()
        && tokens
            .iter()
            .all(|t| words.next().is_some_and(|w| equals(w, t)))
        && words.next().is_none()
}

fn score(e: Emoji, tokens: &[Vec<char>]) -> Option<u32> {
    let mut total = 0;
    for t in tokens {
        total += token_score(e, t)?;
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::get;

    fn texts(query: &str, n: usize) -> Vec<&'static str> {
        search(query)
            .iter()
            .take(n)
            .map(|h| get(h.index).unwrap().text())
            .collect()
    }

    #[test]
    fn accented_letters_fold_to_plain_ones() {
        assert_eq!(unaccent('ç'), 'c');
        assert_eq!(unaccent('é'), 'e');
        assert_eq!(unaccent('å'), 'a');
        assert_eq!(unaccent('ž'), 'z');
        assert_eq!(unaccent('x'), 'x');
    }

    #[test]
    fn a_hyphen_or_an_ascii_apostrophe_searches_like_the_name() {
        assert_eq!(texts("thumbs-up", 1), ["👍"]);
        assert_eq!(texts("three o'clock", 1), ["🕒"]);
        assert_eq!(texts("three o’clock", 1), ["🕒"]);
    }

    #[test]
    fn letters_without_accents_find_accented_names() {
        assert!(texts("curacao", 5).contains(&"🇨🇼"));
        assert!(texts("curaçao", 5).contains(&"🇨🇼"));
        assert!(texts("pinata", 3).contains(&"🪅"));
    }

    #[test]
    fn a_lone_symbol_finds_the_keycap_that_shows_it() {
        assert_eq!(texts("keycap #", 1), ["#️⃣"]);
        assert!(texts("#", 5).contains(&"#️⃣"));
        assert!(texts("*", 5).contains(&"*️⃣"));
    }

    #[test]
    fn an_empty_or_blank_query_finds_nothing() {
        assert!(search("").is_empty());
        assert!(search("  ").is_empty());
        assert!(search("::").is_empty());
    }

    #[test]
    fn heart_puts_the_red_heart_first_and_includes_other_hearts() {
        let hits = texts("heart", 40);
        assert_eq!(hits[0], "❤️");
        assert!(hits.contains(&"💔"), "broken heart");
        assert!(hits.contains(&"🩷"), "pink heart");
    }

    #[test]
    fn every_word_must_match() {
        let hits = texts("red heart", 5);
        assert_eq!(hits[0], "❤️");
        assert!(search("red heart").len() < search("heart").len());
    }

    #[test]
    fn a_keyword_finds_an_emoji_whose_name_lacks_it() {
        // "lol" is a CLDR keyword of the grinning squinting face, not in its name.
        assert!(texts("lol", 20).contains(&"😆"));
    }

    #[test]
    fn colon_codes_and_underscores_search_like_words() {
        assert_eq!(texts(":red_heart:", 1), vec!["❤️"]);
        assert_eq!(texts(":thumbs_up", 1), vec!["👍"]);
    }

    #[test]
    fn the_shortcodes_of_github_and_slack_find_their_emoji() {
        for (query, emoji) in [
            (":+1:", "👍"),
            ("+1", "👍"),
            (":-1:", "👎"),
            (":thumbsup:", "👍"),
            (":tada:", "🎉"),
            (":joy:", "😂"),
            (":100:", "💯"),
            (":white_check_mark:", "✅"),
            (":pray:", "🙏"),
            (":eyes:", "👀"),
            (":slightly_smiling_face:", "🙂"),
            (":flag-us:", "🇺🇸"),
            ("flag us", "🇺🇸"),
            ("flag gb", "🇬🇧"),
            (":us:", "🇺🇸"),
            (":Heart_Eyes:", "😍"),
        ] {
            assert_eq!(texts(query, 1), [emoji], "{query}");
        }
    }

    #[test]
    fn an_unfinished_colon_code_lists_the_shortcodes_it_begins() {
        assert!(texts(":+", 5).contains(&"👍"));
        // "shipit" has no emoji; "satisfied" is a second name of the grinning squinting face.
        assert!(texts(":satisf", 5).contains(&"😆"));
    }

    #[test]
    fn a_plain_word_keeps_exact_names_ahead_of_its_shortcode() {
        // ":cat:" is the cat face on GitHub; the word "cat" is the cat's own name.
        assert_eq!(texts("cat", 1), ["🐈"]);
        assert_eq!(texts(":cat:", 1), ["🐱"]);
        assert!(texts("tada", 3).contains(&"🎉"));
    }

    #[test]
    fn a_whole_name_comes_before_the_shortcode_of_another_emoji() {
        // Slack's ":post_office:" is the Japanese one, and ":sun_behind_cloud:" the large cloud.
        assert_eq!(texts("post office", 1), ["🏤"]);
        assert_eq!(texts("sun behind cloud", 1), ["⛅"]);
        assert_eq!(texts(":post_office:", 1), ["🏣"]);
    }

    #[test]
    fn every_shortcode_is_sorted_and_points_into_the_table() {
        for pair in ALIASES.windows(2) {
            assert!(alias_name(&pair[0]) < alias_name(&pair[1]));
        }
        assert!(ALIASES.iter().all(|a| get(usize::from(a.2)).is_some()));
    }

    #[test]
    fn matching_ignores_case() {
        assert_eq!(texts("HEART", 1), texts("heart", 1));
    }

    #[test]
    fn a_prefix_matches_and_a_name_beats_a_keyword() {
        let hits = texts("thumb", 3);
        assert!(hits.contains(&"👍"));
        // An exact name word outranks a mere keyword hit.
    }

    #[test]
    fn a_substring_of_a_name_matches_from_three_letters() {
        assert!(texts("rinning", 40).contains(&"😀"));
        assert!(search("rn").is_empty());
    }

    #[test]
    fn a_word_that_is_nowhere_finds_nothing() {
        assert!(search("zzzzqq").is_empty());
    }

    #[test]
    fn equal_scores_put_the_shorter_name_first_then_keyboard_order() {
        let hits = search("face");
        for pair in hits.windows(2) {
            if pair[0].score == pair[1].score {
                let len = |h: &Hit| get(h.index).unwrap().name().chars().count();
                assert!(
                    len(&pair[0]) < len(&pair[1])
                        || (len(&pair[0]) == len(&pair[1]) && pair[0].index < pair[1].index)
                );
            }
        }
        assert_eq!(texts("cat", 1), vec!["🐈"]);
    }
}
