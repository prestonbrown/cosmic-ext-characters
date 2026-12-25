//! What the popup lists for a query.

use crate::drawable::{self, Hidden};
use crate::fl;
use crate::model::{Content, Items, Kind, Section};
use crate::recents::{self, Recents};

/// Most symbols the popup lists for one query; the rest are in the viewer.
pub const SYMBOLS_SHOWN: usize = 200;

/// What the popup lists for `query`: the recents and every group, or the emoji results followed by
/// the symbols whose Unicode names match. The number is how many matching symbols did not fit.
pub fn build_content(query: &str, recents: &[u16]) -> (Content, usize) {
    content_without(query, recents, drawable::hidden())
}

/// `build_content` leaving out the emoji in `hidden`.
fn content_without(query: &str, recents: &[u16], hidden: &Hidden) -> (Content, usize) {
    let listed = |all: Vec<u32>| -> Vec<u32> {
        all.into_iter()
            .filter(|&e| !hidden.has(e as usize))
            .collect()
    };
    if query.trim().is_empty() {
        let mut sections = vec![Section {
            title: fl!("section-recents"),
            kind: Kind::Recents,
            items: Items::List(listed(recents.iter().map(|&r| u32::from(r)).collect())),
        }];
        for g in 0..characters_data::group_names().len() {
            sections.push(Section {
                title: fl::group_title(g),
                kind: Kind::Group(g),
                items: match characters_data::group_range(g) {
                    all if hidden.is_empty() => Items::Range(all),
                    all => Items::List(listed(all.map(|e| e as u32).collect())),
                },
            });
        }
        return (Content::new(sections), 0);
    }
    let hits = listed(
        characters_data::search(query)
            .iter()
            .map(|h| h.index as u32)
            .collect(),
    );
    // A colon code names an emoji; the Unicode names have no such codes.
    let (symbols, total) = if query.trim_start().starts_with(':') {
        (Vec::new(), 0)
    } else {
        symbol_hits(query)
    };
    let more = total - symbols.len();
    (
        Content::new(vec![
            Section {
                title: fl!("section-results", count = hits.len()),
                kind: Kind::Results,
                items: Items::List(hits),
            },
            Section {
                title: fl!("section-symbols", count = total),
                kind: Kind::Symbols,
                items: Items::List(symbols),
            },
        ]),
        more,
    )
}

/// Whether the popup lists `c` among the symbols: signs, punctuation and numbers drawn from the
/// fonts that cover them, but not letters and marks (the viewer searches those) and not the CJK
/// radical and symbol blocks, whose fonts are large. Emoji that draw as pictures are in the emoji
/// results already.
fn popup_symbol(c: characters_data::unicode::Char) -> bool {
    let cp = c.ch() as u32;
    !matches!(c.major(), 'L' | 'M' | 'C')
        && !(0x2E80..0x1D000).contains(&cp)
        && !characters_data::is_picture(c.ch())
}

/// The first [`SYMBOLS_SHOWN`] symbols matching `query` (indices into the Unicode tables), and how
/// many match in all.
fn symbol_hits(query: &str) -> (Vec<u32>, usize) {
    characters_data::unicode::search_filtered(query, SYMBOLS_SHOWN, popup_symbol)
}

/// What a cell holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picked {
    /// An index into the emoji tables.
    Emoji(usize),
    /// An index into the Unicode tables.
    Symbol(usize),
}

/// The most recent picks as table indices.
pub(super) fn recent_indices(now: u64) -> Vec<u16> {
    shown_recents(&Recents::load(Recents::default_path()), now)
}

/// The best-ranked picks the tables still know, as many as "Frequently used" shows. Picks that
/// are no longer in the tables do not use up a slot.
fn shown_recents(picks: &Recents, now: u64) -> Vec<u16> {
    picks
        .ranked(usize::MAX, now)
        .into_iter()
        .filter_map(|text| characters_data::find(text).map(|e| e.index() as u16))
        .take(recents::SHOWN)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Row;

    #[test]
    fn a_hidden_emoji_is_in_no_list() {
        let grinning = characters_data::find("😀").expect("in the table").index();
        let hidden = Hidden::find(|text| text != "😀");
        for query in ["", "grinning"] {
            let c = content_without(query, &[grinning as u16], &hidden).0;
            for s in c.sections().iter().filter(|s| s.kind != Kind::Symbols) {
                assert!(
                    (0..s.items.len()).all(|i| s.items.get(i) != Some(grinning)),
                    "{:?} for {query:?}",
                    s.kind
                );
            }
        }
    }

    #[test]
    fn the_empty_query_lists_the_recents_then_every_group() {
        let c = build_content("", &[3, 4]).0;
        assert_eq!(c.sections().len(), 10);
        assert_eq!(c.sections()[0].kind, Kind::Recents);
        assert_eq!(c.sections()[0].title, "Frequently used");
        assert_eq!(c.sections()[1].title, "Smileys and emotion");
        assert_eq!(c.sections()[2].title, "People and body");
        assert_eq!(c.sections()[9].kind, Kind::Group(8));
    }

    #[test]
    fn no_recents_means_no_recents_section() {
        let c = build_content("", &[]).0;
        assert_eq!(c.sections().len(), 9);
        assert_eq!(c.section_of(Kind::Recents), None);
    }

    #[test]
    fn a_query_lists_results_with_their_count() {
        let c = build_content("heart", &[1, 2]).0;
        assert_eq!(c.sections().len(), 2);
        assert_eq!(c.sections()[0].kind, Kind::Results);
        assert_eq!(c.sections()[1].kind, Kind::Symbols);
        // 46 entries have a word starting "heart" in a name or keyword, or "heart" inside the name.
        assert_eq!(c.sections()[0].title, "Emoji · 46");
        let Some(Row::Cells { section, .. }) = c.row(1) else {
            panic!("a row of cells follows the header");
        };
        // Equal scores put the shorter name first: the red heart.
        let first = section.items.get(0).and_then(characters_data::get).unwrap();
        assert_eq!(first.text(), "❤️");
    }

    #[test]
    fn a_colon_code_lists_no_symbols() {
        let c = build_content(":+1:", &[]).0;
        assert_eq!(c.section_of(Kind::Symbols), None);
        let first = c.item_at(c.first_cell().unwrap()).unwrap();
        assert_eq!(characters_data::get(first).unwrap().text(), "👍");
    }

    #[test]
    fn symbols_follow_the_emoji_and_leave_out_what_the_emoji_already_show() {
        let (c, more) = build_content("heart", &[]);
        let s = c.section_of(Kind::Symbols).unwrap();
        let section = &c.sections()[s];
        let chars: Vec<char> = (0..section.items.len())
            .map(|i| {
                characters_data::unicode::get(section.items.get(i).unwrap())
                    .unwrap()
                    .ch()
            })
            .collect();
        assert!(chars.contains(&'\u{2661}'), "white heart suit");
        assert!(chars.contains(&'\u{2766}'), "floral heart");
        assert!(
            chars.contains(&'\u{2665}'),
            "black heart suit, the text form"
        );
        assert!(!chars.contains(&'\u{1F496}'), "sparkling heart is an emoji");
        assert_eq!(more, 0, "few enough to list all");
    }

    #[test]
    fn a_broad_query_lists_some_symbols_and_counts_the_rest() {
        let (c, more) = build_content("sign", &[]);
        let s = c.section_of(Kind::Symbols).unwrap();
        assert_eq!(c.sections()[s].items.len(), SYMBOLS_SHOWN);
        assert!(more > 0, "more signs match than fit");
    }

    #[test]
    fn letters_and_cjk_radicals_are_left_for_the_viewer() {
        let (c, _) = build_content("latin small letter e with acute", &[]);
        assert!(
            c.section_of(Kind::Symbols).is_none(),
            "letters are not symbols"
        );
        let (c, _) = build_content("kangxi radical heart", &[]);
        assert!(
            c.section_of(Kind::Symbols).is_none(),
            "the CJK radicals have large fonts"
        );
    }

    #[test]
    fn a_query_without_matches_lists_nothing() {
        let c = build_content("zzzzqq", &[]).0;
        assert_eq!(c.rows(), 0);
        assert_eq!(c.first_cell(), None);
    }

    #[test]
    fn picks_missing_from_the_tables_do_not_take_a_slot() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("picks.tsv");
        let mut text = String::new();
        for i in 0..20 {
            text.push_str(&format!("gone{i}\t100\t100\n"));
        }
        text.push_str("😀\t1\t100\n👍\t1\t100\n");
        std::fs::write(&path, text).unwrap();
        let shown = shown_recents(&Recents::load(path), 100);
        let grinning = characters_data::find("😀").unwrap().index() as u16;
        let thumbs = characters_data::find("👍").unwrap().index() as u16;
        assert_eq!(shown.len(), 2);
        assert!(shown.contains(&grinning) && shown.contains(&thumbs));
    }
}
