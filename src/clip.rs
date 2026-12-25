//! The clipboard offer for a picked character: the text plus the hint that tells clipboard
//! managers (Sextant's history among them) not to record it.

use std::borrow::Cow;

use cosmic::iced::clipboard::mime::AsMimeTypes;

/// Offered with the text. Clipboard managers that honor KDE's password-manager convention skip the
/// whole offer; Sextant's watcher does.
pub const HINT_MIME: &str = "x-kde-passwordManagerHint";

pub const TEXT_MIMES: [&str; 3] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];

/// A character offered as plain text and marked as not to be recorded.
pub struct Transient(pub String);

impl AsMimeTypes for Transient {
    fn available(&self) -> Cow<'static, [String]> {
        Cow::Owned(
            TEXT_MIMES
                .iter()
                .chain([&HINT_MIME])
                .map(|m| m.to_string())
                .collect(),
        )
    }

    fn as_bytes(&self, mime: &str) -> Option<Cow<'static, [u8]>> {
        if TEXT_MIMES.contains(&mime) {
            Some(Cow::Owned(self.0.clone().into_bytes()))
        } else if mime == HINT_MIME {
            Some(Cow::Borrowed(b"secret"))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offer_carries_the_text_in_every_text_type_and_the_hint() {
        let t = Transient("👋🏽".into());
        let types = t.available();
        for m in [
            "text/plain;charset=utf-8",
            "UTF8_STRING",
            "text/plain",
            "x-kde-passwordManagerHint",
        ] {
            assert!(types.iter().any(|a| a == m), "{m} is offered");
        }
        assert_eq!(
            t.as_bytes("text/plain;charset=utf-8").unwrap().as_ref(),
            "👋🏽".as_bytes()
        );
        assert_eq!(
            t.as_bytes("x-kde-passwordManagerHint").unwrap().as_ref(),
            b"secret"
        );
        assert!(t.as_bytes("image/png").is_none());
    }
}
