//! Whether a font draws an emoji sequence: shaped with the font's own tables, it must come out as
//! one glyph and not the font's "missing" glyph. A sequence the font has no ligature for comes out
//! as several glyphs (an emoji and a loose joiner), which is how the popup would show it.

#![cfg_attr(not(test), warn(clippy::print_stderr, clippy::print_stdout))]

use rustybuzz::{Face, UnicodeBuffer};

pub struct Coverage<'a> {
    face: Face<'a>,
}

impl<'a> Coverage<'a> {
    pub fn new(font: &'a [u8]) -> Option<Coverage<'a>> {
        Some(Coverage {
            face: Face::from_slice(font, 0)?,
        })
    }

    pub fn draws(&self, text: &str) -> bool {
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str(text);
        let shaped = rustybuzz::shape(&self.face, &[], buffer);
        let glyphs = shaped.glyph_infos();
        glyphs.len() == 1 && glyphs[0].glyph_id != 0
    }
}
