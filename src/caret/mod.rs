//! The panel at the text cursor. The popup's own view, drawn offscreen with iced's software
//! renderer into an input method's popup surface, which libcosmic has no role for.
//!
//! It runs only when `wanted` says so.

mod guard;
mod keys;
mod moves;
mod shm;
mod wire;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use cosmic::iced::core::renderer::{Headless, Style};
use cosmic::iced::core::widget::operation::focusable;
use cosmic::iced::core::{clipboard, window};
use cosmic::iced::event::{self, Event as Input};
use cosmic::iced::futures::channel::mpsc::UnboundedReceiver;
use cosmic::iced::runtime::user_interface::{Cache, UserInterface};
use cosmic::iced::{Color, Pixels, Size, keyboard, mouse};

pub use guard::{COMMAND as GUARD_COMMAND, run as guard};
pub use wire::{Event, Link, Request};

use text_insert::Report;
use tokio::sync::oneshot;

use crate::app::{Message, Popup, search_id};
use crate::focus::Lookup;
use crate::settings::Config;
use crate::{layout, view};

/// Names the compositor a test instance may use, by the full path of its socket.
const DISPLAY_VAR: &str = "CHARACTERS_CARET_DISPLAY";

/// Whether a show request tries the text cursor first: the setting, and for a test instance also
/// the name of the compositor it means. The input method grabs the keyboard, and a script that
/// reached the user's own compositor by mistake would take it from them.
pub fn wanted(config: &Config) -> bool {
    let var = std::env::var_os;
    let test = cfg!(test) || var(crate::ipc::SOCKET_VAR).is_some();
    config.at_cursor
        && (!test
            || names_socket(
                var(DISPLAY_VAR).as_deref(),
                var("XDG_RUNTIME_DIR").as_deref(),
                var("WAYLAND_DISPLAY").as_deref(),
            ))
}

fn names_socket(named: Option<&OsStr>, runtime: Option<&OsStr>, display: Option<&OsStr>) -> bool {
    let (Some(named), Some(display)) = (named, display) else {
        return false;
    };
    if named.is_empty() || display.is_empty() {
        return false;
    }
    // An absolute display replaces the folder.
    let used: PathBuf = Path::new(runtime.unwrap_or_default()).join(display);
    used.is_absolute() && used == Path::new(named)
}

/// A connection being tried for a show request.
pub struct Opening {
    pub link: Link,
    pub sent_us: u128,
}

#[cfg(test)]
impl Opening {
    pub fn for_test(sent_us: u128) -> Opening {
        let link = Link::for_test();
        Opening { link, sent_us }
    }
}

pub fn open(sent_us: u128) -> std::io::Result<(Opening, UnboundedReceiver<(u64, Event)>)> {
    let (link, events) = wire::open()?;
    Ok((Opening { link, sent_us }, events))
}

/// The open panel: the connection, and what iced keeps between two events. Dropped on hide.
pub struct Panel {
    link: Link,
    renderer: cosmic::Renderer,
    cache: Cache,
    cursor: mouse::Cursor,
    scale: f64,
    /// The text field holds a password or the like: nothing picked for it is remembered.
    pub sensitive: bool,
    /// When the client sent the show request, until the first picture is on screen.
    pub sent_us: Option<u128>,
}

fn surface_size(popup: &Popup) -> Size {
    Size::new(layout::CARET_W as f32, popup.shape.caret_h() as f32)
}

impl Panel {
    pub fn new(opening: Opening, scale: f64, sensitive: bool) -> Option<Panel> {
        let renderer =
            cosmic::iced::futures::executor::block_on(<cosmic::Renderer as Headless>::new(
                cosmic::font::default(),
                Pixels(14.0),
                Some("tiny-skia"),
            ))?;
        Some(Panel {
            link: opening.link,
            renderer,
            cache: Cache::default(),
            cursor: mouse::Cursor::Unavailable,
            scale,
            sensitive,
            sent_us: Some(opening.sent_us),
        })
    }

    /// Puts `text` at the text cursor if `target` still has the focus. When it did not arrive, the
    /// answer comes after the panel has given the keyboard back.
    pub fn insert(&self, text: String, target: Lookup) -> oneshot::Receiver<Report> {
        let (reply, answer) = oneshot::channel();
        self.link.send(Request::Insert {
            text,
            target,
            reply,
        });
        answer
    }

    pub fn answered(&self, n: u64) {
        self.link.send(Request::Answered(n));
    }

    pub fn set_scale(&mut self, scale: f64) {
        self.scale = scale;
    }

    /// Hands one event to the popup's widgets and returns what they and the popup's keys say.
    pub fn feed(&mut self, popup: &Popup, event: Event) -> Vec<Message> {
        let input = match event {
            Event::Key(key) => Input::Keyboard(key),
            Event::Mouse(mouse) => Input::Mouse(mouse),
            Event::Pointer(Some(position)) => {
                self.cursor = mouse::Cursor::Available(position);
                Input::Mouse(mouse::Event::CursorMoved { position })
            }
            Event::Pointer(None) => {
                self.cursor = mouse::Cursor::Unavailable;
                Input::Mouse(mouse::Event::CursorLeft)
            }
            _ => return Vec::new(),
        };
        let mut messages = Vec::new();
        let mut ui = UserInterface::build(
            view::caret_panel(popup),
            surface_size(popup),
            std::mem::take(&mut self.cache),
            &mut self.renderer,
        );
        // The panel has one text field, and it always takes the typing.
        ui.operate(&self.renderer, &mut focusable::focus::<()>(search_id()));
        let (_, status) = ui.update(
            std::slice::from_ref(&input),
            self.cursor,
            &mut self.renderer,
            &mut clipboard::Null,
            &mut messages,
        );
        self.cache = ui.into_cache();
        let status = status.first().copied().unwrap_or(event::Status::Ignored);
        messages.extend(crate::app::input_message(input, status, window::Id::NONE));
        messages
    }

    /// Draws the popup and sends the picture to the surface.
    pub fn paint(&mut self, popup: &Popup) {
        let theme = cosmic::theme::active();
        let on_bg: Color = theme.cosmic().on_bg_color().into();
        let style = Style {
            icon_color: on_bg,
            text_color: on_bg,
            scale_factor: self.scale,
        };
        let mut ui = UserInterface::build(
            view::caret_panel(popup),
            surface_size(popup),
            std::mem::take(&mut self.cache),
            &mut self.renderer,
        );
        ui.operate(&self.renderer, &mut focusable::focus::<()>(search_id()));
        ui.update(
            &[Input::Window(window::Event::RedrawRequested(
                std::time::Instant::now(),
            ))],
            self.cursor,
            &mut self.renderer,
            &mut clipboard::Null,
            &mut Vec::new(),
        );
        ui.draw(&mut self.renderer, &theme, &style, self.cursor);
        self.cache = ui.into_cache();
        let logical = (layout::CARET_W, popup.shape.caret_h());
        let pixels = device_size(logical, self.scale);
        let rgba = self.renderer.screenshot(
            Size::new(pixels.0, pixels.1),
            self.scale as f32,
            Color::TRANSPARENT,
        );
        self.link.send(Request::Frame {
            logical,
            pixels,
            rgba,
        });
    }
}

/// Whether an event can change the picture without a message: a key moves the field's cursor.
pub fn redraws(event: &Event) -> bool {
    matches!(
        event,
        Event::Key(keyboard::Event::KeyPressed { .. }) | Event::Mouse(_) | Event::Place(_)
    )
}

fn device_size((w, h): (u32, u32), scale: f64) -> (u32, u32) {
    let px = |logical: u32| (f64::from(logical) * scale).round() as u32;
    (px(w), px(h))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(named: &str, runtime: &str, display: &str) -> bool {
        let s = |v: &'static str| (v != "-").then(|| OsStr::new(v));
        let leak = |v: &str| -> &'static str { Box::leak(v.to_owned().into_boxed_str()) };
        names_socket(s(leak(named)), s(leak(runtime)), s(leak(display)))
    }

    #[test]
    fn only_the_named_socket_is_allowed() {
        assert!(named("/run/t/wayland-5", "/run/t", "wayland-5"));
        assert!(named("/run/t/wayland-5", "/run/other", "/run/t/wayland-5"));
        assert!(!named("/run/t/wayland-5", "/run/t", "wayland-1"));
        assert!(!named("/run/t/wayland-1", "/run/u", "wayland-1"));
        assert!(
            !named("1", "/run/t", "wayland-1"),
            "a plain switch is not enough"
        );
        assert!(!named("wayland-1", "-", "wayland-1"), "not a full path");
        assert!(!named("-", "/run/t", "wayland-1"));
        assert!(
            !named("/run/t/wayland-0", "/run/t", "-"),
            "no display was set"
        );
        assert!(!named("/run/t/", "/run/t", ""));
    }

    #[test]
    fn the_setting_alone_never_opens_a_test_instance_at_the_cursor() {
        let on = Config {
            at_cursor: true,
            ..Config::default()
        };
        assert!(!wanted(&on));
    }

    #[test]
    fn the_picture_is_rounded_to_device_pixels() {
        // The panel is 378 by 442 with 12 around it: 402 by 466.
        assert_eq!(device_size((402, 466), 1.0), (402, 466));
        assert_eq!(device_size((402, 466), 1.25), (503, 583));
        assert_eq!(device_size((402, 466), 2.0), (804, 932));
    }
}
