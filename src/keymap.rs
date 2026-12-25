//! Key maps as data: the popup and the viewer each handle their keys from a table, and their
//! shortcut lists are drawn from the same table.

use cosmic::iced::keyboard::{Key, Modifiers, key::Named};

/// One key with the modifiers it takes.
#[derive(Clone, Debug)]
pub struct Chord {
    pub key: Key<&'static str>,
    /// Whether Ctrl or Shift must be down (`true`), up (`false`) or may be either (`None`).
    pub ctrl: Option<bool>,
    pub shift: Option<bool>,
}

impl Chord {
    /// The key with any modifiers.
    pub const fn any(key: Key<&'static str>) -> Chord {
        Chord {
            key,
            ctrl: None,
            shift: None,
        }
    }

    /// The key without Ctrl.
    pub const fn bare(key: Key<&'static str>) -> Chord {
        Chord {
            key,
            ctrl: Some(false),
            shift: None,
        }
    }

    pub const fn ctrl(key: Key<&'static str>) -> Chord {
        Chord {
            key,
            ctrl: Some(true),
            shift: None,
        }
    }

    pub const fn with_shift(mut self, shift: bool) -> Chord {
        self.shift = Some(shift);
        self
    }

    pub fn matches(&self, key: &Key<&str>, modifiers: Modifiers) -> bool {
        let same = match (&self.key, key) {
            (Key::Character(a), Key::Character(b)) => a.eq_ignore_ascii_case(b),
            (Key::Named(a), Key::Named(b)) => a == b,
            _ => false,
        };
        same && self.ctrl.is_none_or(|c| c == modifiers.control())
            && self.shift.is_none_or(|s| s == modifiers.shift())
    }

    /// The chord the way people read it, such as `Ctrl+E`.
    pub fn label(&self) -> String {
        let mut out = String::new();
        if self.ctrl == Some(true) {
            out.push_str("Ctrl+");
        }
        if self.shift == Some(true) {
            out.push_str("Shift+");
        }
        out.push_str(&match &self.key {
            Key::Character(c) => c.to_uppercase(),
            Key::Named(n) => name(*n).to_owned(),
            Key::Unidentified => String::new(),
        });
        out
    }
}

fn name(key: Named) -> &'static str {
    match key {
        Named::ArrowUp => "↑",
        Named::ArrowDown => "↓",
        Named::ArrowLeft => "←",
        Named::ArrowRight => "→",
        Named::PageUp => "Page Up",
        Named::PageDown => "Page Down",
        Named::Enter => "Enter",
        Named::Escape => "Esc",
        Named::ContextMenu => "Menu",
        Named::F1 => "F1",
        Named::F10 => "F10",
        _ => "?",
    }
}

/// A line of a shortcut list, and what its keys do.
#[derive(Debug)]
pub struct Binding<A: 'static> {
    /// The group's Fluent id.
    pub group: &'static str,
    /// The Fluent id of what it does.
    pub label: &'static str,
    /// Keys that do the same thing. Lines with an empty label are not listed: they are second
    /// spellings of the line before.
    pub chords: &'static [Chord],
    pub action: A,
}

/// The first binding that takes this key press.
pub fn find<'a, A>(
    table: &'a [Binding<A>],
    key: Key<&str>,
    modifiers: Modifiers,
) -> Option<&'a Binding<A>> {
    table
        .iter()
        .find(|b| b.chords.iter().any(|c| c.matches(&key, modifiers)))
}

/// The list as drawn: each group with its lines of (keys, label id).
pub fn listing<A>(table: &[Binding<A>]) -> Vec<(&'static str, Vec<(String, &'static str)>)> {
    let mut out: Vec<(&'static str, Vec<(String, &'static str)>)> = Vec::new();
    for b in table.iter().filter(|b| !b.label.is_empty()) {
        let keys = b
            .chords
            .iter()
            .map(Chord::label)
            .collect::<Vec<_>>()
            .join(", ");
        match out.iter_mut().find(|(g, _)| *g == b.group) {
            Some((_, lines)) => lines.push((keys, b.label)),
            None => out.push((b.group, vec![(keys, b.label)])),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &[Binding<u8>] = &[
        Binding {
            group: "g",
            label: "one",
            chords: &[Chord::ctrl(Key::Character("e"))],
            action: 1,
        },
        Binding {
            group: "h",
            label: "two",
            chords: &[
                Chord::any(Key::Named(Named::F10)).with_shift(true),
                Chord::any(Key::Named(Named::ContextMenu)),
            ],
            action: 2,
        },
        Binding {
            group: "g",
            label: "",
            chords: &[Chord::bare(Key::Character("e"))],
            action: 3,
        },
    ];

    fn hit(key: Key<&str>, mods: Modifiers) -> Option<u8> {
        find(TABLE, key, mods).map(|b| b.action)
    }

    #[test]
    fn modifiers_choose_between_bindings_of_one_key() {
        assert_eq!(hit(Key::Character("E"), Modifiers::CTRL), Some(1));
        assert_eq!(hit(Key::Character("e"), Modifiers::empty()), Some(3));
        assert_eq!(hit(Key::Named(Named::F10), Modifiers::SHIFT), Some(2));
        assert_eq!(hit(Key::Named(Named::F10), Modifiers::empty()), None);
    }

    #[test]
    fn the_list_groups_the_lines_and_spells_the_keys() {
        let list = listing(TABLE);
        assert_eq!(
            list,
            vec![
                ("g", vec![("Ctrl+E".to_string(), "one")]),
                ("h", vec![("Shift+F10, Menu".to_string(), "two")]),
            ]
        );
    }
}
