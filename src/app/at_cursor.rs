//! The popup opened at the text cursor of the focused app: opening it, its events, and inserting.

use cosmic::app::Task;
use cosmic::iced::futures::StreamExt;
use cosmic::iced::window;
use text_insert::Outcome;

use super::content::recent_indices;
use super::deliver::{Pick, remember};
use super::route;
use super::surfaces::window_again;
use super::{Characters, Message, PendingCopy, Popup, ToastKind, now_secs};
use crate::caret::{self, Event, Panel};
use crate::focus::{self, Lookup};
use crate::ipc::now_us;
use crate::layout::Shape;
use crate::log;
use crate::settings::Config;

/// The panel at the text cursor, from the first try to the hide.
#[derive(Default)]
pub(super) struct AtCursor {
    /// The connection being tried.
    pub(super) opening: Option<caret::Opening>,
    pub(super) panel: Option<Panel>,
    /// How many have been tried. Events carry the number, so those of an earlier one are ignored.
    opened: u64,
    /// Counts what the panel's widgets have sent: a change means a new picture.
    pub(super) changes: u64,
}

impl Characters {
    /// Asks the compositor for a surface at the text cursor. `Ready` opens the panel there;
    /// `NoCursor` goes on to the centered popup.
    pub(super) fn try_caret(&mut self, sent_us: u128) -> Option<Task<Message>> {
        let (opening, events) = match caret::open(sent_us) {
            Ok(opened) => opened,
            Err(e) => {
                log(&format!("no panel at the cursor: {e}"));
                return None;
            }
        };
        self.caret.opened += 1;
        self.caret.opening = Some(opening);
        let id = self.caret.opened;
        Some(cosmic::task::stream(events.map(move |(n, event)| {
            Message::Caret(id, n, Box::new(event))
        })))
    }

    pub(super) fn at_cursor(&mut self, opening: u64, n: u64, event: Event) -> Task<Message> {
        if opening != self.caret.opened {
            return Task::none();
        }
        let task = self.caret_event(event);
        if let Some(panel) = &self.caret.panel {
            panel.answered(n);
        }
        task
    }

    fn caret_event(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::Ready { place, sensitive } => {
                let Some(opening) = self.caret.opening.take() else {
                    return Task::none();
                };
                self.opening = None;
                let gone = self.drop_toast();
                let sent_us = opening.sent_us;
                let Some(panel) = Panel::new(opening, place.scale, sensitive) else {
                    log("no panel at the cursor: no software renderer");
                    return self.place(sent_us);
                };
                let mut popup = Popup::new(
                    window::Id::unique(),
                    sent_us,
                    recent_indices(now_secs()),
                    Config::load(),
                    focus::lookup(),
                );
                let late = window_again(popup.id, &popup.window);
                // The centered popup's surface reports its first frame; this one has its own.
                popup.sent_us = None;
                popup.shape = Shape::within(place.room);
                self.popup = Some(popup);
                self.caret.panel = Some(panel);
                self.caret.changes += 1;
                Task::batch([gone, late])
            }
            Event::NoCursor(why) => {
                log(&format!("no panel at the cursor: {why}"));
                match self.caret.opening.take() {
                    Some(opening) => self.place(opening.sent_us),
                    None => Task::none(),
                }
            }
            Event::Closed(why) => {
                log(&format!("caret panel closed: {why}"));
                if let Some(opening) = self.caret.opening.take() {
                    // The connection failed before there was a panel.
                    return self.place(opening.sent_us);
                }
                // By now a centered popup may have come to copy what did not arrive.
                if self.caret.panel.is_some() {
                    self.hide()
                } else {
                    Task::none()
                }
            }
            Event::Shown => {
                if let Some(sent) = self.caret.panel.as_mut().and_then(|c| c.sent_us.take()) {
                    let ms = now_us().saturating_sub(sent) as f64 / 1000.0;
                    log(&format!(
                        "first frame {ms:.2} ms after the client sent show"
                    ));
                }
                Task::none()
            }
            Event::Place(place) => {
                if let Some(panel) = &mut self.caret.panel {
                    panel.set_scale(place.scale);
                }
                if let Some(popup) = &mut self.popup {
                    popup.reshape(Shape::within(place.room));
                }
                Task::none()
            }
            input => {
                let (Some(panel), Some(popup)) = (&mut self.caret.panel, &self.popup) else {
                    return Task::none();
                };
                let messages = panel.feed(popup, input);
                self.caret.changes += messages.len() as u64;
                Task::batch(messages.into_iter().map(|m| self.handle(m)))
            }
        }
    }

    /// The holder process has the text, or could not run: then the centered popup copies it.
    pub(super) fn kept(&mut self, text: String, stay: bool, ok: bool) -> Task<Message> {
        if !ok {
            return self.copy_from_popup(PendingCopy { text, stay });
        }
        log("copied");
        match &mut self.popup {
            Some(p) if stay => {
                p.flash = true;
                Task::none()
            }
            _ => self.show_toast(text, ToastKind::Copied),
        }
    }

    pub(super) fn paint_caret(&mut self) {
        if let (Some(panel), Some(popup)) = (&mut self.caret.panel, &self.popup) {
            panel.paint(popup);
        }
    }

    /// Enter puts the character at the text cursor, over the input method the panel holds; what
    /// follows is the centered popup's route. Ctrl+C copies through a holder process: the
    /// app keeps the keyboard, and a program without it may not write the clipboard.
    pub(super) fn deliver_at_cursor(
        &mut self,
        text: String,
        pick: Pick,
        target: Lookup,
        keep_open: bool,
        copy: bool,
    ) -> Task<Message> {
        if copy {
            if !self.caret.panel.as_ref().is_some_and(|p| p.sensitive) {
                remember(&pick);
            }
            let hide = if keep_open { Task::none() } else { self.hide() };
            let held = text.clone();
            let copy = cosmic::task::future(async move {
                let ok = tokio::task::spawn_blocking(move || crate::hold::spawn(&held))
                    .await
                    .unwrap_or(false);
                let stay = keep_open;
                Message::Kept { text, stay, ok }
            });
            return Task::batch([hide, copy]);
        }
        let Some(panel) = &self.caret.panel else {
            return Task::none();
        };
        log("inserting at the cursor");
        let answer = panel.insert(text.clone(), target.clone());
        // Only used when the character does not arrive: the centered popup then takes over.
        self.resume = keep_open
            .then(|| self.popup.as_ref().map(Popup::snapshot))
            .flatten();
        self.inserting = true;
        let send = cosmic::task::future(async move {
            // Without an answer nobody knows whether the text went out.
            let report = answer
                .await
                .unwrap_or_else(|_| Outcome::Unknown("the connection ended".into()).into());
            // Otherwise the panel has stayed open by itself, or the user has closed it since.
            let reopen = keep_open && report.outcome != Outcome::Inserted;
            log(&format!("input method at the cursor: {report:?}"));
            let delivery = route::after_insert(report);
            Message::Delivered {
                text,
                pick,
                reopen,
                delivery,
            }
        });
        let hide = if keep_open { Task::none() } else { self.hide() };
        Task::batch([hide, send])
    }
}
