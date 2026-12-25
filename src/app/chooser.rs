//! The skin tone popover: which emoji it is for, what has the keyboard focus in it, and where it
//! goes in the panel.

use std::time::Duration;

use crate::model::Pos;

/// The default tone and the five skin tones.
pub const TONES: usize = 6;
/// How long a press on an emoji lasts before it opens the popover instead of picking it.
pub const LONG_PRESS: Duration = Duration::from_millis(450);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The tone for every emoji, opened from the hand button.
    Default,
    /// The tone of one emoji, opened beside its cell.
    Own { emoji: usize, at: Pos },
}

/// A line under the tones in the default tone popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuRow {
    ResetTones,
    /// The switch between inserting into the app and only copying.
    Insert,
    Shortcuts,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chooser {
    pub target: Target,
    /// 0 to 5 are the tones; past them, the menu rows.
    pub focus: usize,
    pub rows: Vec<MenuRow>,
}

impl Chooser {
    pub fn new(target: Target, tone: u8, rows: Vec<MenuRow>) -> Chooser {
        Chooser {
            target,
            focus: usize::from(tone).min(TONES - 1),
            rows,
        }
    }

    /// The tone that has the focus, unless a menu row has it.
    pub fn tone(&self) -> Option<u8> {
        (self.focus < TONES).then_some(self.focus as u8)
    }

    /// The menu row that has the focus.
    pub fn row(&self) -> Option<MenuRow> {
        self.rows.get(self.focus.checked_sub(TONES)?).copied()
    }

    /// Left or right along the tones, stopping at both ends.
    pub fn step(&mut self, forward: bool) {
        if self.focus >= TONES {
            return;
        }
        self.focus = if forward {
            (self.focus + 1).min(TONES - 1)
        } else {
            self.focus.saturating_sub(1)
        };
    }

    /// Down into the menu rows and through them; up from the first returns to `tone`.
    pub fn vertical(&mut self, rows: i32, tone: u8) {
        if self.rows.is_empty() {
            return;
        }
        let last = TONES + self.rows.len() - 1;
        if rows > 0 {
            self.focus = if self.focus < TONES {
                TONES
            } else {
                (self.focus + 1).min(last)
            };
        } else if rows < 0 && self.focus >= TONES {
            self.focus = if self.focus == TONES {
                usize::from(tone).min(TONES - 1)
            } else {
                self.focus - 1
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu() -> Chooser {
        Chooser::new(
            Target::Default,
            2,
            vec![MenuRow::ResetTones, MenuRow::Insert],
        )
    }

    #[test]
    fn left_and_right_stop_at_the_ends_of_the_tones() {
        let mut c = menu();
        assert_eq!(c.tone(), Some(2));
        for _ in 0..9 {
            c.step(true);
        }
        assert_eq!(c.tone(), Some(5));
        for _ in 0..9 {
            c.step(false);
        }
        assert_eq!(c.tone(), Some(0));
    }

    #[test]
    fn down_reaches_every_menu_row_and_up_returns_to_the_tones() {
        let mut c = menu();
        c.vertical(1, 2);
        assert_eq!(c.row(), Some(MenuRow::ResetTones));
        assert_eq!(c.tone(), None);
        c.vertical(1, 2);
        c.vertical(1, 2);
        assert_eq!(c.row(), Some(MenuRow::Insert), "the last row stays");
        c.step(true);
        assert_eq!(c.row(), Some(MenuRow::Insert), "rows have no sideways");
        c.vertical(-1, 2);
        c.vertical(-1, 4);
        assert_eq!(c.tone(), Some(4));
    }

    #[test]
    fn a_popover_without_rows_stays_on_its_tones() {
        let mut c = Chooser::new(Target::Default, 1, Vec::new());
        c.vertical(1, 1);
        assert_eq!(c.tone(), Some(1));
    }
}
