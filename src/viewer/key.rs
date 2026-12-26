//! Super+; in the viewer: the line that offers it while it is not set, and the switch in Settings.

use super::app::Viewer;
use crate::keys::{self, Setup, State};
use crate::log;

/// What the line and the switch ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyMessage {
    SetUp,
    NotNow,
    Switch(bool),
    /// Takes the key from what has it.
    Replace,
}

/// The key as the viewer last saw it.
pub struct Key {
    setup: Setup,
    /// None when the shortcut files cannot be read.
    pub state: Option<State>,
    answered: bool,
    /// The line is kept away, as check scripts ask.
    quiet: bool,
    /// The last change did not happen.
    pub failed: bool,
}

/// The line's height with the space under it: one row, or two where there is no room for one.
const ROW_H: u32 = 48;
const TWO_ROWS_H: u32 = 88;
/// the room from which the line is one row.
pub const ONE_ROW_W: u32 = 580;

impl Viewer {
    /// Starts showing the key. Without a `setup` there is no line and no switch; without `line`,
    /// only the switch.
    pub fn find_key(&mut self, setup: Option<Setup>, line: bool) {
        self.key = setup.map(|setup| Key {
            setup,
            state: None,
            answered: false,
            quiet: !line,
            failed: false,
        });
        self.refresh_key();
    }

    /// Reads the key again: COSMIC Settings, the notification and the command change it too.
    pub fn refresh_key(&mut self) {
        let Some(key) = &mut self.key else {
            return;
        };
        key.state = keys::state(&key.setup)
            .map_err(|e| log(&format!("the shortcuts could not be read: {e}")))
            .ok();
        key.answered = key.setup.answered();
        self.refit();
    }

    pub fn offers_key(&self) -> bool {
        self.key.as_ref().is_some_and(|k| {
            !k.quiet && !k.answered && k.state.as_ref().is_some_and(|s| *s != State::Ours)
        })
    }

    /// The height the line takes above the panes.
    pub fn offer_height(&self) -> u32 {
        match self.offers_key() {
            false => 0,
            true if self.room < ONE_ROW_W => TWO_ROWS_H,
            true => ROW_H,
        }
    }

    pub fn change_key(&mut self, message: KeyMessage) {
        let Some(key) = &mut self.key else {
            return;
        };
        let setup = &key.setup;
        // A key that something else has is refused without an error, and shows as taken.
        let done = match message {
            KeyMessage::SetUp | KeyMessage::Switch(true) => keys::install(setup, false).map(drop),
            KeyMessage::Replace => keys::install(setup, true).map(drop),
            KeyMessage::Switch(false) => {
                setup.mark_answered();
                keys::switch_off(setup)
            }
            KeyMessage::NotNow => {
                setup.mark_answered();
                Ok(())
            }
        };
        key.failed = done
            .map_err(|e| log(&format!("the shortcut was not changed: {e}")))
            .is_err();
        self.refresh_key();
    }
}

#[cfg(test)]
#[path = "key_tests.rs"]
mod tests;
