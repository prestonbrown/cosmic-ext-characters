//! What the popup's events and tasks send the service.

use cosmic::iced::{Size, window};

use super::deliver::Pick;
use super::route::Delivery;
use crate::caret;
use crate::focus::Lookup;
use crate::ipc::Command;
use crate::model::{Kind, Pos};

#[derive(Debug, Clone)]
pub enum Message {
    Control(Command),
    Query(String),
    /// Left (false) or right (true) by one cell, wrapping across rows.
    Step(bool),
    /// Rows of cells down (positive) or up.
    Move(i32),
    /// The rows in view down (true) or up.
    Page(bool),
    /// Wheel rows, down being positive.
    Scroll(i32),
    /// The pointer moved onto a cell.
    Hover(Pos),
    /// Enter, a click or Ctrl+C on a table entry. `keep_open` is Shift+Enter; `copy` is Ctrl+C,
    /// which copies even when Enter inserts.
    Activate {
        emoji: usize,
        keep_open: bool,
        copy: bool,
    },
    /// Like `Activate`, for a symbol: an index into the Unicode tables.
    ActivateSymbol {
        index: usize,
        keep_open: bool,
        copy: bool,
    },
    /// Ctrl+E or the expand button: the character viewer, with the current query.
    OpenViewer,
    /// Enter on the selected cell.
    ActivateSelected {
        keep_open: bool,
        copy: bool,
    },
    /// The tone menu's row that switches between inserting and only copying.
    SetCopyOnly(bool),
    /// The character went to the app, or is to be copied instead.
    Delivered {
        text: String,
        pick: Pick,
        reopen: bool,
        delivery: Delivery,
    },
    /// The process that keeps a copy made at the text cursor has it, or could not start.
    Kept {
        text: String,
        stay: bool,
        ok: bool,
    },
    /// A category button: jump to the section of this kind.
    Category(Kind),
    /// The hand button or Ctrl+T: the default tone popover.
    ToneMenu,
    /// Right-click: the tone popover of the emoji in this cell.
    OpenTones(Pos),
    /// The Menu key or Shift+F10: the tone popover of the selected emoji.
    OpenTonesSelected,
    /// The pointer went down on an emoji.
    Press {
        pos: Pos,
        emoji: usize,
    },
    /// The pointer came up over the cell it went down on.
    Release(Pos),
    /// The pointer left the cell while down.
    Unpress(Pos),
    /// Press number `.0` has lasted long enough to open the popover.
    Held(u64),
    /// A tone clicked in the popover.
    ChooseTone(u8),
    /// The pointer moved onto a tone or a menu row of the popover.
    FocusChoice(usize),
    /// A click beside the popover.
    CloseChooser,
    ResetTones,
    /// The "Undo" button of the toast that follows a reset.
    UndoReset,
    /// The time for undoing reset number `.0` is over.
    UndoGone(u64),
    /// Ctrl+?, F1 or the hand button's menu: the list of the popup's keys.
    ToggleHelp,
    Escape,
    /// The compositor said what has the focus: open the popup over it.
    Placed {
        sent_us: u128,
        window: Lookup,
    },
    /// A click on the panel that no widget in it took.
    Noop,
    /// A click on the surface around the panel.
    Outside,
    /// A surface drew a frame.
    Frame(window::Id),
    /// A surface got the keyboard.
    Focused(window::Id),
    /// The focused window as the compositor reports it shortly after the popup opened.
    Found(window::Id, Lookup),
    /// The popup's surface got its size.
    Resized(window::Id, Size),
    /// From the panel at the text cursor: which opening it belongs to, the event's number and the event.
    Caret(u64, u64, Box<caret::Event>),
    ToastDone(u64),
    Trim,
    /// The popup has been hidden for the whole idle time of hide number `.0`.
    Idle(u64),
}

impl Message {
    /// Something the user did, as opposed to what the compositor or a task reports.
    pub fn is_input(&self) -> bool {
        match self {
            Message::Control(command) => matches!(command, Command::Toggle { .. } | Command::Hide),
            Message::Query(_)
            | Message::Step(_)
            | Message::Move(_)
            | Message::Page(_)
            | Message::Scroll(_)
            | Message::Activate { .. }
            | Message::ActivateSymbol { .. }
            | Message::ActivateSelected { .. }
            | Message::OpenViewer
            | Message::ToneMenu
            | Message::OpenTonesSelected
            | Message::ToggleHelp
            | Message::Escape
            | Message::Outside => true,
            _ => false,
        }
    }
}

/// What the toast says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    /// Copied, as asked.
    Copied,
    /// The character could not be inserted and was copied instead.
    FailedCopied,
}
