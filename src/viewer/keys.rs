//! The viewer's keys. The window handles them from this table and lists them from it.

use cosmic::iced::keyboard::{Key, key::Named};

use crate::keymap::{Binding, Chord};

/// Rows a Page key moves, for a window of the default size.
pub const PAGE_ROWS: i32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Move(i32),
    /// Left (false) or right (true) by one cell.
    Step(bool),
    /// The sidebar entry before (-1) or after (1) the one in view.
    Entry(i32),
    Search,
    Copy,
    CopyCode,
    CopyHtml,
    Favorite,
    Help,
    Settings,
    Close,
    Escape,
}

/// A key's action, and whether a widget that took the press keeps it for itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Do {
    pub action: Action,
    pub field_first: bool,
}

const fn bind(
    group: &'static str,
    label: &'static str,
    chords: &'static [Chord],
    action: Action,
) -> Binding<Do> {
    Binding {
        group,
        label,
        chords,
        action: Do {
            action,
            field_first: false,
        },
    }
}

/// Like `bind`, for a key that a text field or a focused button uses itself.
const fn edit(
    group: &'static str,
    label: &'static str,
    chords: &'static [Chord],
    action: Action,
) -> Binding<Do> {
    let mut b = bind(group, label, chords, action);
    b.action.field_first = true;
    b
}

const fn named(n: Named) -> Key<&'static str> {
    Key::Named(n)
}

const fn typed(c: &'static str) -> Key<&'static str> {
    Key::Character(c)
}

pub const KEYS: &[Binding<Do>] = &[
    bind(
        "keys-move",
        "key-up",
        &[Chord::any(named(Named::ArrowUp))],
        Action::Move(-1),
    ),
    bind(
        "keys-move",
        "key-down",
        &[Chord::any(named(Named::ArrowDown))],
        Action::Move(1),
    ),
    edit(
        "keys-move",
        "key-left",
        &[Chord::any(named(Named::ArrowLeft))],
        Action::Step(false),
    ),
    edit(
        "keys-move",
        "key-right",
        &[Chord::any(named(Named::ArrowRight))],
        Action::Step(true),
    ),
    bind(
        "keys-move",
        "key-page-up",
        &[Chord::bare(named(Named::PageUp))],
        Action::Move(-PAGE_ROWS),
    ),
    bind(
        "keys-move",
        "key-page-down",
        &[Chord::bare(named(Named::PageDown))],
        Action::Move(PAGE_ROWS),
    ),
    bind(
        "keys-browse",
        "key-entry-up",
        &[Chord::ctrl(named(Named::PageUp))],
        Action::Entry(-1),
    ),
    bind(
        "keys-browse",
        "key-entry-down",
        &[Chord::ctrl(named(Named::PageDown))],
        Action::Entry(1),
    ),
    bind(
        "keys-browse",
        "key-search",
        &[Chord::ctrl(typed("f"))],
        Action::Search,
    ),
    // The search field submits on Enter, and a focused button is pressed by it.
    edit(
        "keys-pick",
        "key-viewer-copy",
        &[Chord::bare(named(Named::Enter))],
        Action::Copy,
    ),
    edit(
        "keys-pick",
        "",
        &[Chord::ctrl(typed("c")).with_shift(false)],
        Action::Copy,
    ),
    bind(
        "keys-pick",
        "key-copy-code",
        &[Chord::ctrl(typed("c")).with_shift(true)],
        Action::CopyCode,
    ),
    bind(
        "keys-pick",
        "key-copy-html",
        &[Chord::ctrl(typed("h"))],
        Action::CopyHtml,
    ),
    bind(
        "keys-pick",
        "key-favorite",
        &[Chord::ctrl(typed("d"))],
        Action::Favorite,
    ),
    bind(
        "keys-window",
        "key-help",
        &[Chord::ctrl(typed("?")), Chord::any(named(Named::F1))],
        Action::Help,
    ),
    // Ctrl+Shift+/ reaches the app as "/".
    bind(
        "keys-window",
        "",
        &[Chord::ctrl(typed("/")).with_shift(true)],
        Action::Help,
    ),
    bind(
        "keys-window",
        "key-settings",
        &[Chord::ctrl(typed(","))],
        Action::Settings,
    ),
    bind(
        "keys-window",
        "key-close-window",
        &[Chord::ctrl(typed("w"))],
        Action::Close,
    ),
    bind(
        "keys-window",
        "key-back",
        &[Chord::any(named(Named::Escape))],
        Action::Escape,
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap;
    use cosmic::iced::keyboard::Modifiers;

    fn act(key: Key<&str>, mods: Modifiers) -> Option<Action> {
        keymap::find(KEYS, key, mods).map(|b| b.action.action)
    }

    #[test]
    fn control_turns_the_page_keys_into_sidebar_keys() {
        let page = Key::Named(Named::PageDown);
        assert_eq!(act(page.clone(), Modifiers::empty()), Some(Action::Move(8)));
        assert_eq!(act(page, Modifiers::CTRL), Some(Action::Entry(1)));
    }

    #[test]
    fn the_copy_keys_differ_by_shift() {
        let c = Key::Character("c");
        assert_eq!(act(c.clone(), Modifiers::CTRL), Some(Action::Copy));
        assert_eq!(
            act(c, Modifiers::CTRL | Modifiers::SHIFT),
            Some(Action::CopyCode)
        );
        assert_eq!(act(Key::Character("c"), Modifiers::empty()), None);
    }
}
