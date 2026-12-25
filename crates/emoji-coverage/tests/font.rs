//! Checks against the installed Noto Color Emoji, the font the popup draws with. The tests fail
//! when it is missing: a skipped check would hide an emoji the popup cannot draw.

use emoji_coverage::Coverage;

const FONT: &str = "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf";

fn font_bytes() -> Vec<u8> {
    std::fs::read(FONT).unwrap_or_else(|e| panic!("the emoji font {FONT} is needed: {e}"))
}

#[test]
fn single_emoji_sequences_and_flags_are_drawn() {
    let data = font_bytes();
    let font = Coverage::new(&data).unwrap();
    for ok in ["😀", "❤️", "🇺🇸", "#️⃣", "👋🏽", "👨\u{200d}👩\u{200d}👧"]
    {
        assert!(font.draws(ok), "{ok:?} should be drawn");
    }
}

#[test]
fn an_unassigned_code_point_and_an_unknown_joined_sequence_are_not() {
    let data = font_bytes();
    let font = Coverage::new(&data).unwrap();
    assert!(!font.draws("\u{10FFFF}"), "no glyph: the missing glyph");
    assert!(
        !font.draws("😀\u{200d}🔥"),
        "no ligature: an emoji and a loose joiner"
    );
}

#[test]
fn everything_in_the_tables_is_drawn_with_every_tone() {
    let data = font_bytes();
    let font = Coverage::new(&data).unwrap();
    let mut missing = Vec::new();
    for e in characters_data::iter() {
        let tones = if e.has_tones() { 0..=5 } else { 0..=0 };
        for tone in tones {
            let text = e.toned(tone);
            if !font.draws(&text) {
                missing.push(format!("{} ({})", text, e.name()));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "the font cannot draw {} entries; regenerate the tables: {missing:?}",
        missing.len()
    );
}
