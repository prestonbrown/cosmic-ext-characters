//! Events turned into messages: the keyboard, the wheel and the control socket.

use std::time::Duration;

use cosmic::iced::event::{self, Event};
use cosmic::iced::keyboard::{self, Key, key::Named};
use cosmic::iced::mouse;
use cosmic::iced::{Subscription, window};

use super::Message;
use crate::ipc::{self, Command};
use crate::keymap::{self, Binding, Chord};
use crate::log;
use crate::model::CELL_H;

/// A surface got its first size (`Opened`) or a new one (`Resized`), or the keyboard.
pub(super) fn surface_event(
    event: Event,
    _status: event::Status,
    window: window::Id,
) -> Option<Message> {
    match event {
        Event::Window(window::Event::Opened { size, .. } | window::Event::Resized(size)) => {
            Some(Message::Resized(window, size))
        }
        Event::Window(window::Event::Focused) => Some(Message::Focused(window)),
        _ => None,
    }
}

/// How many rows one wheel notch moves.
const WHEEL_ROWS: f32 = 2.0;

pub fn input_message(event: Event, status: event::Status, _window: window::Id) -> Option<Message> {
    match event {
        Event::Mouse(mouse::Event::WheelScrolled { delta }) => (status == event::Status::Ignored)
            .then(|| {
                let rows = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => -y * WHEEL_ROWS,
                    mouse::ScrollDelta::Pixels { y, .. } => -y / CELL_H as f32,
                };
                Message::Scroll(rows.round() as i32)
            }),
        Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
            key_message(key.as_ref(), modifiers)
        }
        _ => None,
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Action {
    Move(i32),
    Page(bool),
    Step(bool),
    Pick { keep_open: bool, copy: bool },
    Viewer,
    ToneMenu,
    Tones,
    Help,
    Escape,
}

const fn bind(
    group: &'static str,
    label: &'static str,
    chords: &'static [Chord],
    action: Action,
) -> Binding<Action> {
    Binding {
        group,
        label,
        chords,
        action,
    }
}

const fn named(n: Named) -> Key<&'static str> {
    Key::Named(n)
}

const fn typed(c: &'static str) -> Key<&'static str> {
    Key::Character(c)
}

/// The popup's keys.
pub const KEYS: &[Binding<Action>] = &[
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
    bind(
        "keys-move",
        "key-left",
        &[Chord::any(named(Named::ArrowLeft))],
        Action::Step(false),
    ),
    bind(
        "keys-move",
        "key-right",
        &[Chord::any(named(Named::ArrowRight))],
        Action::Step(true),
    ),
    bind(
        "keys-move",
        "key-page-up",
        &[Chord::any(named(Named::PageUp))],
        Action::Page(false),
    ),
    bind(
        "keys-move",
        "key-page-down",
        &[Chord::any(named(Named::PageDown))],
        Action::Page(true),
    ),
    bind(
        "keys-pick",
        "key-pick",
        &[Chord::any(named(Named::Enter)).with_shift(false)],
        Action::Pick {
            keep_open: false,
            copy: false,
        },
    ),
    bind(
        "keys-pick",
        "key-pick-stay",
        &[Chord::any(named(Named::Enter)).with_shift(true)],
        Action::Pick {
            keep_open: true,
            copy: false,
        },
    ),
    bind(
        "keys-pick",
        "key-copy",
        &[Chord::ctrl(typed("c"))],
        Action::Pick {
            keep_open: false,
            copy: true,
        },
    ),
    bind(
        "keys-tone",
        "key-tones",
        &[
            Chord::any(named(Named::ContextMenu)),
            Chord::any(named(Named::F10)).with_shift(true),
        ],
        Action::Tones,
    ),
    bind(
        "keys-tone",
        "key-tone-menu",
        &[Chord::ctrl(typed("t"))],
        Action::ToneMenu,
    ),
    bind(
        "keys-window",
        "key-viewer",
        &[Chord::ctrl(typed("e"))],
        Action::Viewer,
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
        "key-close",
        &[Chord {
            key: named(Named::Escape),
            ctrl: Some(false),
            shift: Some(false),
        }],
        Action::Escape,
    ),
];

pub(super) fn key_message(key: Key<&str>, modifiers: keyboard::Modifiers) -> Option<Message> {
    Some(match keymap::find(KEYS, key, modifiers)?.action {
        Action::Move(rows) => Message::Move(rows),
        Action::Page(down) => Message::Page(down),
        Action::Step(forward) => Message::Step(forward),
        Action::Pick { keep_open, copy } => Message::ActivateSelected { keep_open, copy },
        Action::Viewer => Message::OpenViewer,
        Action::ToneMenu => Message::ToneMenu,
        Action::Tones => Message::OpenTonesSelected,
        Action::Help => Message::ToggleHelp,
        Action::Escape => Message::Escape,
    })
}

/// Reads commands off the control socket for the service's lifetime.
pub(super) fn control_socket() -> Subscription<Message> {
    use cosmic::iced::futures::SinkExt;
    use cosmic::iced::futures::channel::mpsc::Sender;
    use tokio::io::{AsyncBufReadExt, BufReader};
    struct Socket;
    Subscription::run_with(std::any::TypeId::of::<Socket>(), |_| {
        cosmic::iced::stream::channel(8, |output: Sender<Message>| async move {
            let listener = ipc::take_listener()
                .ok_or_else(|| std::io::Error::other("no claimed socket"))
                .and_then(|l| {
                    l.set_nonblocking(true)?;
                    tokio::net::UnixListener::from_std(l)
                });
            let listener = match listener {
                Ok(l) => l,
                Err(e) => {
                    log(&format!("control socket unavailable: {e}"));
                    return;
                }
            };
            loop {
                let stream = match listener.accept().await {
                    Ok((stream, _)) => stream,
                    Err(e) => {
                        // Out of file descriptors, say: retrying at once would spin.
                        log(&format!("control socket accept failed: {e}"));
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        continue;
                    }
                };
                // Each connection has its own task, so a client that connects and stays silent
                // (dropped after a second) never holds up the next one.
                let mut output = output.clone();
                tokio::spawn(async move {
                    let mut lines = BufReader::new(stream).lines();
                    let next = Duration::from_secs(1);
                    while let Ok(Ok(Some(line))) =
                        tokio::time::timeout(next, lines.next_line()).await
                    {
                        let Some(cmd) = Command::parse(&line) else {
                            continue;
                        };
                        if output.send(Message::Control(cmd)).await.is_err() {
                            return;
                        }
                    }
                });
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_map_to_messages() {
        use keyboard::Modifiers;
        let none = Modifiers::empty();
        assert!(matches!(
            key_message(Key::Named(Named::Enter), Modifiers::SHIFT),
            Some(Message::ActivateSelected {
                keep_open: true,
                copy: false
            })
        ));
        assert!(matches!(
            key_message(Key::Named(Named::Enter), none),
            Some(Message::ActivateSelected {
                keep_open: false,
                copy: false
            })
        ));
        assert!(matches!(
            key_message(Key::Character("c"), Modifiers::CTRL),
            Some(Message::ActivateSelected {
                keep_open: false,
                copy: true
            })
        ));
        assert!(key_message(Key::Character("c"), none).is_none());
        assert!(matches!(
            key_message(Key::Character("e"), Modifiers::CTRL),
            Some(Message::OpenViewer)
        ));
        assert!(matches!(
            key_message(Key::Character("t"), Modifiers::CTRL),
            Some(Message::ToneMenu)
        ));
        assert!(matches!(
            key_message(Key::Named(Named::ContextMenu), none),
            Some(Message::OpenTonesSelected)
        ));
        assert!(matches!(
            key_message(Key::Named(Named::F10), Modifiers::SHIFT),
            Some(Message::OpenTonesSelected)
        ));
        assert!(matches!(
            key_message(Key::Named(Named::Escape), none),
            Some(Message::Escape)
        ));
    }
}
