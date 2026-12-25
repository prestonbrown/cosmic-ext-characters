//! The resident service: a libcosmic app with no main window that creates the popup's layer
//! surface on show and destroys it, with everything the popup held, on hide.

use cosmic::app::{Core, Task};
use cosmic::iced::event;
use cosmic::iced::{Subscription, window};
use cosmic::widget::{self, text_input};
use cosmic::{Application, Element, executor};

use crate::caret;
use crate::focus::{self, Focused, Lookup};
use crate::ipc::{Command, now_us};
use crate::{APP_ID, log, view};

mod at_cursor;
mod chooser;
mod content;
mod deliver;
mod input;
mod message;
mod popup;
mod route;
mod surfaces;
mod through_dictation;

use at_cursor::AtCursor;
pub use chooser::{Chooser, MenuRow, TONES, Target};
pub use content::Picked;
pub use input::{KEYS, input_message};
use input::{control_socket, surface_event};
pub use message::{Message, ToastKind};
use popup::PendingCopy;
pub use popup::{Popup, Resume};
use surfaces::{Toast, anchor_surface, idle_later, panel_shape};

pub struct Characters {
    core: Core,
    popup: Option<Popup>,
    /// The view to restore when the popup reopens after Shift+Enter.
    resume: Option<Resume>,
    /// A show waiting for the focused window's rectangle: the time the client sent it.
    opening: Option<u128>,
    toast: Option<Toast>,
    /// The popup's panel at the text cursor, when it is there.
    caret: AtCursor,
    toasts: u64,
    /// True from the moment the popup closes to insert until that is over. A popup opened
    /// meanwhile would take the text into its search field.
    inserting: bool,
    /// The character to copy once the popup is back and has the keyboard.
    pending_copy: Option<PendingCopy>,
    /// How many times the popup has been hidden; an idle timer only counts when no hide came after it.
    hides: u64,
}

pub fn search_id() -> widget::Id {
    widget::Id::new("search")
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl Characters {
    /// The popup is coming back, or is back, only to copy a character that could not be inserted.
    fn copying(&self) -> bool {
        self.pending_copy.is_some() || self.popup.as_ref().is_some_and(|p| p.silent)
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        // That popup draws nothing, so a key pressed then was meant for the window below. It would
        // pick another character, or close the popup before the copy went out.
        if self.copying() && message.is_input() {
            return Task::none();
        }
        match message {
            Message::Control(Command::Show { sent_us }) => self.request_show(sent_us),
            Message::Control(Command::Toggle { sent_us }) => {
                if self.popup.is_some() || self.opening.is_some() {
                    self.hide()
                } else {
                    self.request_show(sent_us)
                }
            }
            Message::Control(Command::Hide) => {
                self.resume = None;
                self.hide()
            }
            Message::Placed { sent_us, window } => {
                if self.opening.take() == Some(sent_us) {
                    log(&format!("focused window: {window:?}"));
                    self.show(sent_us, window)
                } else {
                    Task::none()
                }
            }
            Message::Noop => Task::none(),
            Message::Outside => {
                if self.popup.as_mut().is_some_and(Popup::close_layer) {
                    return text_input::focus(search_id());
                }
                self.hide_by_click()
            }
            Message::Control(Command::Quit) => {
                log("quit requested");
                crate::leave::leave()
            }
            Message::Query(q) => {
                if let Some(p) = &mut self.popup {
                    p.set_query(q);
                }
                Task::none()
            }
            Message::Step(forward) => {
                if let Some(p) = &mut self.popup {
                    match &mut p.chooser {
                        Some(c) => c.step(forward),
                        None => p.step(forward),
                    }
                }
                Task::none()
            }
            Message::Move(rows) => {
                if let Some(p) = &mut self.popup {
                    let tone = p.config.default_tone;
                    match &mut p.chooser {
                        Some(c) => c.vertical(rows, tone),
                        None => p.move_by(rows),
                    }
                }
                Task::none()
            }
            Message::Page(down) => {
                let rows = if down { 1 } else { -1 };
                match &mut self.popup {
                    // A short list of tones and menu rows has no pages.
                    Some(p) if p.chooser.is_none() => {
                        p.page(down);
                        Task::none()
                    }
                    _ => self.handle(Message::Move(rows)),
                }
            }
            Message::Scroll(rows) => {
                if let Some(p) = &mut self.popup {
                    p.scroll(rows);
                }
                Task::none()
            }
            Message::Hover(pos) => {
                if let Some(p) = &mut self.popup
                    && p.sel != Some(pos)
                {
                    p.sel = Some(pos);
                    p.flash = false;
                }
                Task::none()
            }
            Message::Activate {
                emoji,
                keep_open,
                copy,
            } => self.activate(emoji, keep_open, copy),
            Message::ActivateSymbol {
                index,
                keep_open,
                copy,
            } => self.activate_symbol(index, keep_open, copy),
            Message::ActivateSelected { keep_open, copy } => {
                // The key list covers the selection: Enter closes it.
                if self.popup.as_ref().is_some_and(|p| p.help) {
                    return self.handle(Message::CloseChooser);
                }
                if self.popup.as_ref().is_some_and(|p| p.chooser.is_some()) {
                    return self.choose(keep_open, copy);
                }
                match self.popup.as_ref().and_then(Popup::selected) {
                    Some(Picked::Emoji(emoji)) => self.activate(emoji, keep_open, copy),
                    Some(Picked::Symbol(index)) => self.activate_symbol(index, keep_open, copy),
                    None => Task::none(),
                }
            }
            Message::OpenViewer => {
                let query = self.popup.as_ref().map(|p| p.query.clone());
                deliver::open_viewer(query.as_deref().unwrap_or(""));
                self.hide()
            }
            Message::SetCopyOnly(copy_only) => {
                log(if copy_only {
                    "picking now only copies"
                } else {
                    "picking now inserts"
                });
                self.update_config(|c| c.copy_only = copy_only);
                // The menu stays, showing the switch in its new place.
                Task::none()
            }
            Message::Delivered {
                text,
                pick,
                reopen,
                delivery,
            } => self.delivered(text, &pick, reopen, delivery),
            Message::Kept { text, stay, ok } => self.kept(text, stay, ok),
            Message::Category(kind) => {
                if let Some(p) = &mut self.popup {
                    p.jump_to(kind);
                }
                // The click took the focus off the search field.
                text_input::focus(search_id())
            }
            Message::ToneMenu => {
                if let Some(p) = &mut self.popup {
                    p.toggle_tone_menu();
                }
                text_input::focus(search_id())
            }
            Message::OpenTones(pos) => {
                if let Some(p) = &mut self.popup {
                    p.open_tones(pos);
                }
                Task::none()
            }
            Message::OpenTonesSelected => {
                if let Some(p) = &mut self.popup {
                    p.open_tones_selected();
                }
                Task::none()
            }
            Message::Press { pos, emoji } => {
                let Some(p) = &mut self.popup else {
                    return Task::none();
                };
                // Only an emoji with tones waits: a long press on it opens the popover.
                if p.toned_at(pos).is_none() {
                    return self.handle(Message::Activate {
                        emoji,
                        keep_open: false,
                        copy: false,
                    });
                }
                let n = p.press(pos);
                cosmic::task::future(async move {
                    tokio::time::sleep(chooser::LONG_PRESS).await;
                    Message::Held(n)
                })
            }
            Message::Release(pos) => {
                let Some(p) = &mut self.popup else {
                    return Task::none();
                };
                match p.held.take() {
                    Some((held, _)) if held == pos => match p.content.item_at(pos) {
                        Some(emoji) => self.handle(Message::Activate {
                            emoji,
                            keep_open: false,
                            copy: false,
                        }),
                        None => Task::none(),
                    },
                    _ => Task::none(),
                }
            }
            Message::Unpress(pos) => {
                if let Some(p) = &mut self.popup
                    && p.held.is_some_and(|(held, _)| held == pos)
                {
                    p.held = None;
                }
                Task::none()
            }
            Message::Held(n) => {
                if let Some(p) = &mut self.popup
                    && let Some((pos, _)) = p.held.filter(|&(_, press)| press == n)
                {
                    p.open_tones(pos);
                }
                Task::none()
            }
            Message::ChooseTone(tone) => {
                if let Some(c) = self.popup.as_mut().and_then(|p| p.chooser.as_mut()) {
                    c.focus = usize::from(tone);
                }
                self.choose(false, false)
            }
            Message::FocusChoice(i) => {
                if let Some(c) = self.popup.as_mut().and_then(|p| p.chooser.as_mut()) {
                    c.focus = i;
                }
                Task::none()
            }
            Message::CloseChooser => {
                if let Some(p) = &mut self.popup {
                    p.close_layer();
                }
                text_input::focus(search_id())
            }
            Message::ToggleHelp => {
                if let Some(p) = &mut self.popup {
                    p.chooser = None;
                    p.help = !p.help;
                }
                text_input::focus(search_id())
            }
            Message::ResetTones => self.reset_tones(),
            Message::UndoReset => {
                self.undo_reset();
                text_input::focus(search_id())
            }
            Message::UndoGone(n) => {
                if let Some(p) = &mut self.popup {
                    p.undo.take_if(|u| u.n == n);
                }
                Task::none()
            }
            Message::Escape => {
                let Some(p) = &mut self.popup else {
                    return Task::none();
                };
                // Escape also takes the focus off the search field, which gets it back.
                if p.close_layer() {
                    return text_input::focus(search_id());
                }
                self.hide()
            }
            Message::Resized(id, size) => {
                let Some(p) = self.popup.as_mut().filter(|p| p.id == id) else {
                    return Task::none();
                };
                if p.silent {
                    return Task::none();
                }
                let gaps =
                    focus::panel_gaps(p.window.rect(), (size.width as i32, size.height as i32));
                // The compositor repeats the size; the log keeps the first.
                if !std::mem::replace(&mut p.size_logged, true) {
                    log(&format!(
                        "surface {}x{}, blur gaps {gaps:?}",
                        size.width, size.height
                    ));
                }
                panel_shape(id, view::Palette::current().radius, gaps)
            }
            Message::Frame(id) => {
                let Some(p) = self.popup.as_mut().filter(|p| p.id == id) else {
                    return Task::none();
                };
                if let Some(sent) = p.sent_us.take() {
                    let ms = now_us().saturating_sub(sent) as f64 / 1000.0;
                    log(&format!(
                        "first frame {ms:.2} ms after the client sent show"
                    ));
                    // The field takes the keyboard once the surface exists; a focus task issued
                    // with the surface runs before it and typed keys go nowhere.
                    return text_input::focus(search_id());
                }
                Task::none()
            }
            Message::Caret(opening, n, event) => self.at_cursor(opening, n, *event),
            Message::Found(id, window) => {
                if let Some(p) = self.popup.as_mut().filter(|p| p.id == id) {
                    match window {
                        // The panel stays where it opened.
                        Lookup::Window(w) => {
                            let rect = p.window.rect();
                            p.window = Lookup::Window(Focused { rect, ..w });
                        }
                        // The compositor may take the activation from a window while the popup
                        // has the keyboard, so this only counts when nothing was known.
                        other if p.window == Lookup::Unknown => p.window = other,
                        _ => {}
                    }
                }
                Task::none()
            }
            Message::Focused(id) => {
                let pending = self
                    .popup
                    .as_mut()
                    .filter(|p| p.id == id)
                    .and_then(|p| p.copy.take());
                match pending {
                    Some(pending) => self.copy_pending(pending),
                    None => Task::none(),
                }
            }
            Message::ToastDone(n) => {
                if self.toast.as_ref().is_some_and(|t| t.n == n) {
                    return self.drop_toast();
                }
                Task::none()
            }
            Message::Trim => {
                if self.popup.is_none() {
                    // SAFETY: malloc_trim only returns free heap pages to the system.
                    unsafe { libc::malloc_trim(0) };
                }
                Task::none()
            }
            Message::Idle(n) => {
                if self.popup.is_none() && n == self.hides {
                    crate::memory::drop_file_pages();
                    log("idle: gave back file pages");
                }
                Task::none()
            }
        }
    }
}

impl Application for Characters {
    type Executor = executor::Default;
    type Flags = ();
    type Message = Message;
    const APP_ID: &'static str = APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }
    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, _: ()) -> (Self, Task<Message>) {
        log("service ready");
        let anchor = window::Id::unique();
        let app = Characters {
            core,
            popup: None,
            opening: None,
            resume: None,
            toast: None,
            caret: AtCursor::default(),
            toasts: 0,
            hides: 0,
            inserting: false,
            pending_copy: None,
        };
        (
            app,
            // The start reads file pages that a service nobody opens has no use for.
            Task::batch([anchor_surface(anchor), idle_later(0)]),
        )
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let quiet = matches!(&message, Message::Caret(_, _, event) if !caret::redraws(event));
        let before = self.caret.changes;
        let task = self.handle(message);
        if !quiet || self.caret.changes != before {
            self.paint_caret();
        }
        task
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![control_socket()];
        if let Some(p) = &self.popup {
            subs.push(event::listen_with(input_message));
            subs.push(event::listen_with(surface_event));
            if p.sent_us.is_some() {
                subs.push(window::frames().map(|(id, _)| Message::Frame(id)));
            }
        }
        Subscription::batch(subs)
    }

    fn view(&self) -> Element<'_, Message> {
        widget::text("").into()
    }

    fn view_window(&self, id: window::Id) -> Element<'_, Message> {
        if let Some(p) = self.popup.as_ref().filter(|p| p.id == id) {
            return view::popup(p);
        }
        if let Some(t) = self.toast.as_ref().filter(|t| t.id == id) {
            return view::toast(&t.emoji, t.kind);
        }
        widget::Space::new().into()
    }
}

#[cfg(test)]
mod tests;
