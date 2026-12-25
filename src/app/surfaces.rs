//! The service's layer surfaces: the popup, the toast and the clipboard anchor.

use std::time::Duration;

use cosmic::app::Task;
use cosmic::iced::platform_specific::runtime::wayland::CornerRadius;
use cosmic::iced::platform_specific::runtime::wayland::layer_surface::{
    IcedMargin, IcedOutput, SctkLayerSurfaceSettings,
};
use cosmic::iced::platform_specific::shell::commands::corner_radius::corner_radius;
use cosmic::iced::platform_specific::shell::commands::layer_surface::{
    self, Anchor, KeyboardInteractivity, Layer,
};
use cosmic::iced::{Limits, window};
use cosmic::widget::text_input;

use super::content::recent_indices;
use super::popup::UndoTones;
use super::{Characters, Message, Popup, ToastKind, now_secs, search_id};
use crate::caret;
use crate::focus::{self, Lookup};
use crate::settings::Config;
use crate::{APP_ID, fl, layout, log};

static FL_INIT: std::sync::Once = std::sync::Once::new();

/// How long a popup that is to copy waits to be told it has the keyboard before it tries anyway.
const COPY_WAIT: Duration = Duration::from_millis(500);
/// How long the "Copied" toast stays.
const TOAST_SECS: u64 = 4;
/// After a hide, freed memory is handed back once the surface's buffers are gone.
const TRIM_AFTER: Duration = Duration::from_millis(250);
/// After this long hidden, the program's clean file pages are given back too. Reading them in
/// again costs the first show after a long idle some milliseconds, so a burst of shows keeps them.
const IDLE_PAGE_OUT: Duration = Duration::from_secs(15);

pub(super) struct Toast {
    pub(super) id: window::Id,
    pub(super) n: u64,
    pub(super) emoji: String,
    pub(super) kind: ToastKind,
}

impl Characters {
    /// Starts a show.
    pub(super) fn request_show(&mut self, sent_us: u128) -> Task<Message> {
        if self.popup.is_some() || self.opening.is_some() {
            return Task::none();
        }
        if self.inserting {
            log("show ignored: a character is being inserted");
            return Task::none();
        }
        log(&format!("show, sent at {sent_us}"));
        // The strings load now, on the first show, and not while the service has only waited.
        std::sync::Once::call_once(&FL_INIT, fl::init);
        self.opening = Some(sent_us);
        // A popup that comes back to copy, or after Shift+Enter, returns as the centered one it was.
        let first = self.pending_copy.is_none() && self.resume.is_none();
        if first
            && caret::wanted(&Config::load())
            && let Some(task) = self.try_caret(sent_us)
        {
            return task;
        }
        self.place(sent_us)
    }

    /// Reads where the focused window is; `Placed` then opens the centered popup over it.
    pub(super) fn place(&mut self, sent_us: u128) -> Task<Message> {
        self.opening = Some(sent_us);
        cosmic::task::message(cosmic::Action::App(Message::Placed {
            sent_us,
            window: focus::lookup(),
        }))
    }

    pub(super) fn show(&mut self, sent_us: u128, window: Lookup) -> Task<Message> {
        if self.popup.is_some() {
            return Task::none();
        }
        let toast_gone = self.drop_toast();
        let id = window::Id::unique();
        let mut popup = Popup::new(
            id,
            sent_us,
            recent_indices(now_secs()),
            Config::load(),
            window,
        );
        if let Some(r) = self.resume.take() {
            popup.restore(r);
        }
        popup.copy = self.pending_copy.take();
        popup.silent = popup.copy.as_ref().is_some_and(|c| !c.stay);
        let copy_anyway = match popup.copy {
            Some(_) => cosmic::task::future(async move {
                tokio::time::sleep(COPY_WAIT).await;
                Message::Focused(id)
            }),
            None => Task::none(),
        };
        let late = window_again(id, &popup.window);
        self.popup = Some(popup);
        let surface = layer_surface::get_layer_surface(SctkLayerSurfaceSettings {
            id,
            layer: Layer::Overlay,
            keyboard_interactivity: KeyboardInteractivity::Exclusive,
            input_zone: None,
            anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
            output: IcedOutput::Active,
            namespace: APP_ID.to_string(),
            margin: IcedMargin::default(),
            size: Some((None, None)),
            // Covers panels and docks too, so a click on one of them also closes the popup.
            exclusive_zone: -1,
            size_limits: Limits::NONE,
        });
        Task::batch([surface, toast_gone, copy_anyway, late])
    }

    /// A click outside the panel closes the popup, open tone chooser or strip and all.
    pub(super) fn hide_by_click(&mut self) -> Task<Message> {
        log("click outside");
        self.hide()
    }

    pub(super) fn hide(&mut self) -> Task<Message> {
        self.opening = None;
        self.caret.opening = None;
        let at_cursor = self.caret.panel.take().is_some();
        match self.popup.take() {
            Some(p) => {
                log("hide");
                self.hides += 1;
                Task::batch([
                    if at_cursor {
                        Task::none()
                    } else {
                        layer_surface::destroy_layer_surface(p.id)
                    },
                    trim_later(),
                    idle_later(self.hides),
                ])
            }
            None => Task::none(),
        }
    }

    pub(super) fn drop_toast(&mut self) -> Task<Message> {
        match self.toast.take() {
            Some(t) => layer_surface::destroy_layer_surface(t.id),
            None => Task::none(),
        }
    }

    /// Forgets the single emojis' own tones, and offers for the length of a toast to put them back.
    pub(super) fn reset_tones(&mut self) -> Task<Message> {
        let focus = text_input::focus(search_id());
        let Some(p) = &mut self.popup else {
            return focus;
        };
        let mut tones = Vec::new();
        p.config
            .change(|c| tones = std::mem::take(&mut c.tone_overrides));
        p.chooser = None;
        self.toasts += 1;
        let n = self.toasts;
        p.undo = Some(UndoTones { n, tones });
        let timer = cosmic::task::future(async move {
            tokio::time::sleep(Duration::from_secs(TOAST_SECS)).await;
            Message::UndoGone(n)
        });
        Task::batch([focus, timer])
    }

    /// Puts the reset tones back. One chosen since the reset stays.
    pub(super) fn undo_reset(&mut self) {
        if let Some(p) = &mut self.popup
            && let Some(undo) = p.undo.take()
        {
            p.config.change(|c| {
                let since = std::mem::replace(&mut c.tone_overrides, undo.tones);
                for own in since {
                    if let Some((emoji, tone)) = own.rsplit_once('=') {
                        c.set_override(emoji, tone.parse().unwrap_or_default());
                    }
                }
            });
        }
    }

    pub(super) fn show_toast(&mut self, emoji: String, kind: ToastKind) -> Task<Message> {
        let gone = self.drop_toast();
        let id = window::Id::unique();
        self.toasts += 1;
        let n = self.toasts;
        self.toast = Some(Toast { id, n, emoji, kind });
        let surface = layer_surface::get_layer_surface(SctkLayerSurfaceSettings {
            id,
            layer: Layer::Overlay,
            keyboard_interactivity: KeyboardInteractivity::None,
            input_zone: Some(Vec::new()),
            anchor: Anchor::BOTTOM,
            output: IcedOutput::Active,
            namespace: format!("{APP_ID}.toast"),
            margin: IcedMargin {
                bottom: layout::TOAST_MARGIN,
                ..IcedMargin::default()
            },
            size: Some((Some(layout::TOAST_W), Some(layout::TOAST_H))),
            exclusive_zone: 0,
            size_limits: Limits::NONE,
        });
        let timer = cosmic::task::future(async move {
            tokio::time::sleep(Duration::from_secs(TOAST_SECS)).await;
            Message::ToastDone(n)
        });
        let shape = corner_radius(id, Some(uniform_corners(layout::TOAST_H / 2))).discard();
        Task::batch([gone, surface.chain(shape), timer])
    }
}

/// Asks for the focused window once more: a popup that opened right after a focus change was told of
/// the window before it.
pub(super) fn window_again(id: window::Id, known: &Lookup) -> Task<Message> {
    let unknown = *known == Lookup::Unknown;
    cosmic::task::future(async move {
        let window = if unknown {
            tokio::task::spawn_blocking(focus::first_answer)
                .await
                .unwrap_or(Lookup::Unknown)
        } else {
            tokio::time::sleep(focus::REPORTED).await;
            focus::lookup()
        };
        Message::Found(id, window)
    })
}

pub(super) fn idle_later(n: u64) -> Task<Message> {
    cosmic::task::future(async move {
        tokio::time::sleep(IDLE_PAGE_OUT).await;
        Message::Idle(n)
    })
}

/// Hands freed heap back once the closed surface's buffers are gone.
pub(super) fn trim_later() -> Task<Message> {
    cosmic::task::future(async {
        tokio::time::sleep(TRIM_AFTER).await;
        Message::Trim
    })
}

/// iced connects the clipboard to the first surface that exists and drops it with that surface. A
/// copy made in the popup would vanish when the popup closes. This 1x1 transparent surface takes no
/// input and keeps one clipboard for the service's lifetime.
pub(super) fn anchor_surface(id: window::Id) -> Task<Message> {
    layer_surface::get_layer_surface(SctkLayerSurfaceSettings {
        id,
        layer: Layer::Background,
        keyboard_interactivity: KeyboardInteractivity::None,
        input_zone: Some(Vec::new()),
        anchor: Anchor::TOP | Anchor::LEFT,
        output: IcedOutput::Active,
        namespace: format!("{APP_ID}.anchor"),
        margin: IcedMargin::default(),
        size: Some((Some(1), Some(1))),
        exclusive_zone: 0,
        size_limits: Limits::NONE,
    })
}

pub(super) fn uniform_corners(radius: u32) -> CornerRadius {
    CornerRadius {
        top_left: radius,
        top_right: radius,
        bottom_left: radius,
        bottom_right: radius,
    }
}

/// Tells COSMIC where the rounded panel sits inside the full-output popup surface: its corners as
/// radii and the gaps around it as padding. With a frosted theme the compositor blurs the
/// surface's background; this keeps the blur inside the panel instead of the whole output.
pub(super) fn panel_shape(
    id: window::Id,
    radius: f32,
    gaps: cosmic_blur_shape::Padding,
) -> Task<Message> {
    cosmic_blur_shape::shape(id, radius.round() as u32, gaps)
}
