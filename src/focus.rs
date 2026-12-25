//! Where the popup opens: centered over the window that has the focus, or over the output when
//! the compositor does not say where that window is.
//!
//! COSMIC's `zcosmic_toplevel_info_v1` reports each window's geometry relative to an output and
//! which window is activated, and `ext_foreign_toplevel_list_v1` which window that is. The service
//! keeps one connection bound to both (`watch`), on a thread that sleeps until the compositor has
//! something to say, so a show reads the answer at once.

use cosmic_protocols::toplevel_info::v1::client::{
    zcosmic_toplevel_handle_v1::{self, ZcosmicToplevelHandleV1},
    zcosmic_toplevel_info_v1::{self, ZcosmicToplevelInfoV1},
};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use wayland_client::protocol::{
    wl_output::WlOutput,
    wl_registry::{self, WlRegistry},
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
};
use wayland_protocols::ext::foreign_toplevel_list::v1::client::{
    ext_foreign_toplevel_handle_v1::{self, ExtForeignToplevelHandleV1},
    ext_foreign_toplevel_list_v1::{self, ExtForeignToplevelListV1},
};

use cosmic_blur_shape::{self as blur, Padding};

use crate::layout;

/// A rectangle in logical pixels, relative to an output's top left corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// The top left corner of the panel for a surface covering an output of `output` (width, height):
/// centered on `window` or, without one, on the output, and kept clear of the output's edges
/// (as far as the output is big enough).
pub fn place(window: Option<Rect>, output: (i32, i32)) -> (i32, i32) {
    let (ow, oh) = output;
    let (pw, ph) = (layout::PANEL_W as i32, layout::PANEL_H as i32);
    let (cx, cy) = match window {
        Some(r) => (r.x + r.w / 2, r.y + r.h / 2),
        None => (ow / 2, oh / 2),
    };
    let keep = |centered: i32, size: i32, room: i32| {
        let pad = layout::EDGE_GAP as i32;
        let (lo, hi) = (pad, room - size - pad);
        if hi < lo {
            ((room - size) / 2).max(0)
        } else {
            centered.clamp(lo, hi)
        }
    };
    (keep(cx - pw / 2, pw, ow), keep(cy - ph / 2, ph, oh))
}

/// The gap between each edge of a surface covering `output` and the panel placed by `place`.
/// The compositor blurs only what lies inside these gaps' complement: the panel, not the
/// transparent surface and shadow around it. `output` is in logical pixels.
pub fn panel_gaps(window: Option<Rect>, output: (i32, i32)) -> Padding {
    let (x, y) = place(window, output);
    let panel = blur::Rect {
        x: x as f64,
        y: y as f64,
        w: layout::PANEL_W as f64,
        h: layout::PANEL_H as f64,
    };
    blur::panel_padding((output.0 as f64, output.1 as f64), panel, 1.0)
}

/// One window as the compositor described it.
#[derive(Default)]
struct Window {
    activated: bool,
    geometry: Option<Rect>,
    /// The compositor's lasting name for the window.
    identifier: String,
    terminal: bool,
    handle: Option<ZcosmicToplevelHandleV1>,
}

#[derive(Default)]
struct Watcher {
    info: Option<ZcosmicToplevelInfoV1>,
    /// Keyed by the protocol id of the window's `ext_foreign_toplevel_handle_v1`.
    windows: Vec<(u32, Window)>,
    /// Something was said since the last `publish`, and the batch it came in is complete.
    complete: bool,
}

impl Watcher {
    /// A window that is still open. Events of a closed one may be on the way yet.
    fn window(&mut self, id: u32) -> Option<&mut Window> {
        self.windows
            .iter_mut()
            .find(|(w, _)| *w == id)
            .map(|(_, w)| w)
    }

    fn close(&mut self, id: u32) {
        if let Some(i) = self.windows.iter().position(|(w, _)| *w == id) {
            if let Some(cosmic) = self.windows.remove(i).1.handle {
                cosmic.destroy();
            }
            self.complete = true;
        }
    }

    fn belongs_to(&mut self, id: u32, app_id: &str) {
        if let Some(window) = self.window(id) {
            window.terminal = UNNAMED_TERMINALS.contains(&app_id);
        }
    }

    /// What the compositor says about window `id`.
    fn describe(&mut self, id: u32, event: zcosmic_toplevel_handle_v1::Event) {
        let Some(window) = self.window(id) else {
            return;
        };
        match event {
            zcosmic_toplevel_handle_v1::Event::State { state } => {
                window.activated = is_activated(&state);
            }
            zcosmic_toplevel_handle_v1::Event::Geometry {
                x,
                y,
                width,
                height,
                ..
            } => {
                window.geometry = Some(Rect {
                    x,
                    y,
                    w: width,
                    h: height,
                });
            }
            _ => {}
        }
    }

    fn lookup(&self) -> Lookup {
        self.windows
            .iter()
            .find(|(_, w)| w.activated)
            .map_or(Lookup::NoWindow, |(_, w)| {
                Lookup::Window(Focused {
                    id: w.identifier.clone(),
                    rect: w.geometry,
                    terminal: w.terminal,
                })
            })
    }
}

/// The last answer, and a signal for whoever waits for the next.
struct Board {
    seen: Mutex<Lookup>,
    changed: Condvar,
}

impl Board {
    const fn new(seen: Lookup) -> Board {
        Board {
            seen: Mutex::new(seen),
            changed: Condvar::new(),
        }
    }

    fn read(&self) -> Lookup {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn publish(&self, lookup: Lookup) {
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if *seen != lookup {
            *seen = lookup;
            self.changed.notify_all();
        }
    }

    /// Sleeps until `ready` holds for the answer or `limit` has passed, and returns the answer.
    fn wait(&self, limit: Duration, ready: impl Fn(&Lookup) -> bool) -> Lookup {
        let seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        self.changed
            .wait_timeout_while(seen, limit, |s| !ready(s))
            .unwrap_or_else(|e| e.into_inner())
            .0
            .clone()
    }
}

/// `Unsupported` until `watch` is called: a process that does not watch knows nothing of windows.
static BOARD: Board = Board::new(Lookup::Unsupported);

/// What the compositor said about the focused window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    /// No toplevel protocol: nothing can be said about windows.
    Unsupported,
    /// The compositor has not answered yet.
    Unknown,
    /// The protocol answered and no window is activated.
    NoWindow,
    Window(Focused),
}

/// The activated window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Focused {
    /// Tells it from every other window, one in the same place included.
    pub id: String,
    pub rect: Option<Rect>,
    /// One of `UNNAMED_TERMINALS`.
    pub terminal: bool,
}

/// Terminals whose text field does not say that it is one, by app id. The others do.
const UNNAMED_TERMINALS: &[&str] = &["com.system76.CosmicTerm"];

impl Lookup {
    /// Where the window is on its output, when that is known.
    pub fn rect(&self) -> Option<Rect> {
        match self {
            Lookup::Window(w) => w.rect,
            _ => None,
        }
    }
}

/// Time for the popup's `destroy` request to leave this process. The input method must not be
/// created before the compositor has it, or the popup's own search field would answer. It then
/// waits for the window's field itself, so no time for the focus to move is needed.
pub const POPUP_SENT: Duration = Duration::from_millis(30);
/// Time for the window to have the keyboard again, before Prattle is asked. cosmic-comp
/// moves the keyboard at its next refresh, about 110 ms after the popup goes, and reports the
/// window as activated all along.
pub const KEYBOARD_BACK: Duration = Duration::from_millis(120);
const FOCUS_TIMEOUT: Duration = Duration::from_millis(800);
/// How long a show that came before the first answer waits to learn its window.
const FIRST_ANSWER: Duration = Duration::from_secs(1);
/// By when a change of the focused window has been reported: cosmic-comp says so at its next
/// refresh or the one after, and those are 150 ms apart.
pub const REPORTED: Duration = Duration::from_millis(400);
/// The pause before connecting again, doubled each time up to the second value.
const RETRY: (Duration, Duration) = (Duration::from_secs(1), Duration::from_secs(60));

/// What one look at the windows says about the wait for the focus to return.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wait {
    /// The window the popup opened over has the focus, or the compositor cannot tell.
    Ready,
    /// Not yet: no window, or a different one, is activated.
    Keep,
    /// The popup opened over no window, so there is none to send text to.
    Never,
}

/// `expect` is what had the focus when the popup opened.
fn judge(expect: &Lookup, seen: &Lookup) -> Wait {
    match (expect, seen) {
        (Lookup::Unsupported, _) | (_, Lookup::Unsupported) => Wait::Ready,
        (Lookup::NoWindow | Lookup::Unknown, _) => Wait::Never,
        // Without an identifier it cannot be told from another window.
        (Lookup::Window(want), _) if want.id.is_empty() => Wait::Never,
        (Lookup::Window(want), Lookup::Window(got)) if want.id == got.id => Wait::Ready,
        (Lookup::Window(_), _) => Wait::Keep,
    }
}

/// Blocks for `settle`, then until the window the popup opened over (`expect`) is activated, so
/// text sent next goes to it and not to another window. Returns false when it did not take the
/// focus back in time, or when there was none. Without the protocol it only waits `settle`.
pub fn wait_for_window(expect: &Lookup, settle: Duration) -> bool {
    std::thread::sleep(settle);
    let seen = BOARD.wait(FOCUS_TIMEOUT, |seen| judge(expect, seen) != Wait::Keep);
    judge(expect, &seen) == Wait::Ready
}

/// Whether the window the popup opened over (`expect`) has the focus, as last heard. The compositor
/// reports a change up to 300 ms late.
pub fn is_focused(expect: &Lookup) -> bool {
    judge(expect, &BOARD.read()) == Wait::Ready
}

/// Whether the compositor still names no window. Whatever text field answers then belongs to a
/// layer surface, such as a launcher.
pub fn has_no_window() -> bool {
    BOARD.read() == Lookup::NoWindow
}

/// The focused window as last heard, at once.
pub fn lookup() -> Lookup {
    BOARD.read()
}

/// Whether the focused window is a terminal that does not say so in its text field.
pub fn is_unnamed_terminal() -> bool {
    matches!(BOARD.read(), Lookup::Window(w) if w.terminal)
}

/// Blocks until the compositor has answered a first time.
pub fn first_answer() -> Lookup {
    BOARD.wait(FIRST_ANSWER, |seen| *seen != Lookup::Unknown)
}

/// Keeps `lookup` current for the life of the process.
pub fn watch() {
    BOARD.publish(Lookup::Unknown);
    let spawned = std::thread::Builder::new()
        .name("windows".into())
        .stack_size(256 * 1024)
        .spawn(|| {
            let mut pause = RETRY.0;
            loop {
                let mut answered = false;
                if listen(&mut answered) == Some(NoProtocol) {
                    break BOARD.publish(Lookup::Unsupported);
                }
                BOARD.publish(Lookup::Unknown);
                if answered {
                    pause = RETRY.0;
                }
                std::thread::sleep(pause);
                pause = (pause * 2).min(RETRY.1);
            }
        });
    if let Err(e) = spawned {
        crate::log(&format!("windows are not watched: {e}"));
        BOARD.publish(Lookup::Unsupported);
    }
}

/// The compositor has no toplevel protocol, so connecting again is no use.
#[derive(PartialEq)]
struct NoProtocol;

/// One connection: publishes every change until it drops, which returns `None`.
fn listen(answered: &mut bool) -> Option<NoProtocol> {
    let conn = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<Watcher>(&conn).ok()?;
    let qh = queue.handle();
    let (Ok(info), Ok(_list)) = (
        globals.bind::<ZcosmicToplevelInfoV1, _, _>(&qh, 2..=3, ()),
        globals.bind::<ExtForeignToplevelListV1, _, _>(&qh, 1..=1, ()),
    ) else {
        return Some(NoProtocol);
    };
    // The compositor only sends a geometry for outputs this client has bound.
    globals.contents().with_list(|l| {
        for g in l.iter().filter(|g| g.interface == "wl_output") {
            let _: WlOutput = globals.registry().bind(g.name, g.version.min(1), &qh, ());
        }
    });
    let mut state = Watcher {
        info: Some(info),
        ..Watcher::default()
    };
    // The toplevels, which asks for their cosmic handles.
    queue.roundtrip(&mut state).ok()?;
    queue.roundtrip(&mut state).ok()?;
    // With no window there is nothing to wait for. Otherwise cosmic-comp sends a handle's state
    // at its next refresh, and `done` closes the batch.
    state.complete |= state.windows.is_empty();
    loop {
        if std::mem::take(&mut state.complete) {
            *answered = true;
            BOARD.publish(state.lookup());
        }
        queue.blocking_dispatch(&mut state).ok()?;
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Watcher {
    fn event(
        _: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        // A display plugged in later: its windows' places are sent once it is bound.
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
            && interface == "wl_output"
        {
            let _: WlOutput = registry.bind(name, version.min(1), qh, ());
        }
    }
}

impl Dispatch<WlOutput, ()> for Watcher {
    fn event(
        _: &mut Self,
        _: &WlOutput,
        _: wayland_client::protocol::wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZcosmicToplevelInfoV1, ()> for Watcher {
    fn event(
        state: &mut Self,
        _: &ZcosmicToplevelInfoV1,
        event: zcosmic_toplevel_info_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zcosmic_toplevel_info_v1::Event::Done = event {
            state.complete = true;
        }
    }

    event_created_child!(Watcher, ZcosmicToplevelInfoV1, [
        zcosmic_toplevel_info_v1::EVT_TOPLEVEL_OPCODE => (ZcosmicToplevelHandleV1, 0)
    ]);
}

impl Dispatch<ExtForeignToplevelListV1, ()> for Watcher {
    fn event(
        state: &mut Self,
        _: &ExtForeignToplevelListV1,
        event: ext_foreign_toplevel_list_v1::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let ext_foreign_toplevel_list_v1::Event::Toplevel { toplevel } = event {
            // Ask for the cosmic handle of every window; its events carry the state.
            if let Some(info) = &state.info {
                let id = toplevel.id().protocol_id();
                let handle = info.get_cosmic_toplevel(&toplevel, qh, id);
                state.windows.push((
                    id,
                    Window {
                        handle: Some(handle),
                        ..Window::default()
                    },
                ));
            }
        }
    }

    event_created_child!(Watcher, ExtForeignToplevelListV1, [
        ext_foreign_toplevel_list_v1::EVT_TOPLEVEL_OPCODE => (ExtForeignToplevelHandleV1, ())
    ]);
}

impl Dispatch<ExtForeignToplevelHandleV1, ()> for Watcher {
    fn event(
        state: &mut Self,
        handle: &ExtForeignToplevelHandleV1,
        event: ext_foreign_toplevel_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_foreign_toplevel_handle_v1::Event::Identifier { identifier } => {
                if let Some(window) = state.window(handle.id().protocol_id()) {
                    window.identifier = identifier;
                }
            }
            ext_foreign_toplevel_handle_v1::Event::AppId { app_id } => {
                state.belongs_to(handle.id().protocol_id(), &app_id);
            }
            ext_foreign_toplevel_handle_v1::Event::Closed => {
                state.close(handle.id().protocol_id());
                handle.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<ZcosmicToplevelHandleV1, u32> for Watcher {
    fn event(
        state: &mut Self,
        _: &ZcosmicToplevelHandleV1,
        event: zcosmic_toplevel_handle_v1::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.describe(*id, event);
    }
}

/// Whether a handle's state list (native-endian u32 values) holds `Activated`.
fn is_activated(list: &[u8]) -> bool {
    let activated = zcosmic_toplevel_handle_v1::State::Activated as u32;
    list.chunks_exact(4)
        .any(|b| u32::from_ne_bytes([b[0], b[1], b[2], b[3]]) == activated)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUT: (i32, i32) = (1920, 1080);

    #[test]
    fn gaps_of_a_centered_panel() {
        // Panel 378 x 442 on 1920 x 1080: top left at (771, 319).
        assert_eq!(
            panel_gaps(None, OUT),
            Padding {
                top: 319,
                right: 771,
                bottom: 319,
                left: 771
            }
        );
    }

    #[test]
    fn gaps_follow_a_panel_pushed_against_the_edge() {
        // A window in the top left corner would center the panel off screen; the panel stays
        // 32 px from the edges: top left at (32, 32).
        let w = Rect {
            x: 0,
            y: 0,
            w: 100,
            h: 100,
        };
        assert_eq!(
            panel_gaps(Some(w), OUT),
            Padding {
                top: 32,
                right: 1920 - 32 - 378,
                bottom: 1080 - 32 - 442,
                left: 32
            }
        );
    }

    #[test]
    fn gaps_never_go_negative_on_a_small_surface() {
        let g = panel_gaps(None, (100, 100));
        assert!(g.top >= 0 && g.right >= 0 && g.bottom >= 0 && g.left >= 0);
    }

    #[test]
    fn no_window_centers_the_panel_on_the_output() {
        let (x, y) = place(None, OUT);
        assert_eq!(x, (1920 - layout::PANEL_W as i32) / 2);
        assert_eq!(y, (1080 - layout::PANEL_H as i32) / 2);
    }

    #[test]
    fn a_window_centers_the_panel_on_the_window() {
        let w = Rect {
            x: 400,
            y: 300,
            w: 800,
            h: 500,
        };
        let (x, y) = place(Some(w), OUT);
        assert_eq!(x, 800 - layout::PANEL_W as i32 / 2);
        assert_eq!(y, 550 - layout::PANEL_H as i32 / 2);
    }

    #[test]
    fn a_window_at_the_corner_keeps_the_panel_and_its_shadow_on_the_output() {
        let pad = layout::EDGE_GAP as i32;
        let w = Rect {
            x: 0,
            y: 0,
            w: 100,
            h: 100,
        };
        assert_eq!(place(Some(w), OUT), (pad, pad));
        let w = Rect {
            x: 1820,
            y: 980,
            w: 100,
            h: 100,
        };
        assert_eq!(
            place(Some(w), OUT),
            (
                1920 - layout::PANEL_W as i32 - pad,
                1080 - layout::PANEL_H as i32 - pad
            )
        );
    }

    #[test]
    fn an_output_smaller_than_the_panel_puts_it_at_the_edge() {
        assert_eq!(place(None, (200, 200)), (0, 0));
    }

    fn window(id: &str, rect: Option<Rect>) -> Lookup {
        Lookup::Window(Focused {
            id: id.into(),
            rect,
            terminal: false,
        })
    }

    #[test]
    fn the_wait_ends_only_on_the_window_the_popup_opened_over() {
        let r = Some(Rect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        });
        let mine = window("a", r);
        assert_eq!(judge(&mine, &window("a", r)), Wait::Ready);
        assert_eq!(judge(&mine, &window("a", None)), Wait::Ready, "it moved");
        assert_eq!(
            judge(&mine, &window("b", r)),
            Wait::Keep,
            "another maximized window has the same place"
        );
        assert_eq!(judge(&mine, &Lookup::NoWindow), Wait::Keep);
        assert_eq!(judge(&mine, &Lookup::Unsupported), Wait::Ready);
        assert_eq!(judge(&Lookup::Unsupported, &window("b", r)), Wait::Ready);
        assert_eq!(judge(&Lookup::NoWindow, &window("b", r)), Wait::Never);
        assert_eq!(judge(&Lookup::NoWindow, &Lookup::NoWindow), Wait::Never);
    }

    #[test]
    fn windows_without_an_identifier_are_not_taken_for_each_other() {
        assert_eq!(judge(&window("", None), &window("", None)), Wait::Never);
    }

    #[test]
    fn a_closed_window_is_forgotten_whatever_is_still_said_about_it() {
        use zcosmic_toplevel_handle_v1::{Event, State};
        let activated = || Event::State {
            state: (State::Activated as u32).to_ne_bytes().to_vec(),
        };
        let mut w = Watcher::default();
        w.windows.push((
            7,
            Window {
                identifier: "a".into(),
                ..Window::default()
            },
        ));
        w.describe(7, activated());
        assert_eq!(w.lookup(), window("a", None));
        w.close(7);
        w.describe(7, activated());
        assert_eq!(w.lookup(), Lookup::NoWindow);
        assert!(w.windows.is_empty(), "the list does not grow");
    }

    #[test]
    fn the_focused_window_is_known_as_a_terminal_by_its_app_id() {
        use zcosmic_toplevel_handle_v1::{Event, State};
        for (app_id, terminal) in [
            ("com.system76.CosmicTerm", true),
            ("com.system76.CosmicEdit", false),
        ] {
            let mut w = Watcher::default();
            w.windows.push((7, Window::default()));
            w.belongs_to(7, app_id);
            let state = (State::Activated as u32).to_ne_bytes().to_vec();
            w.describe(7, Event::State { state });
            let Lookup::Window(seen) = w.lookup() else {
                panic!("a window is activated")
            };
            assert_eq!(seen.terminal, terminal, "{app_id}");
        }
    }

    #[test]
    fn a_window_not_learned_yet_gets_no_text() {
        assert_eq!(judge(&Lookup::Unknown, &window("a", None)), Wait::Never);
        assert_eq!(judge(&window("a", None), &Lookup::Unknown), Wait::Keep);
    }

    #[test]
    fn a_wait_wakes_on_the_published_answer_and_not_before() {
        let board = std::sync::Arc::new(Board::new(Lookup::NoWindow));
        let other = board.clone();
        let publisher = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            other.publish(window("a", None));
        });
        let start = std::time::Instant::now();
        let seen = board.wait(Duration::from_secs(5), |s| *s == window("a", None));
        assert_eq!(seen, window("a", None));
        assert!(start.elapsed() < Duration::from_secs(1));
        publisher.join().expect("publisher");
        let seen = board.wait(Duration::from_millis(20), |s| *s == Lookup::Unknown);
        assert_eq!(seen, window("a", None), "the limit ends the wait");
    }

    #[test]
    fn the_activated_state_is_found_among_others() {
        use zcosmic_toplevel_handle_v1::State;
        let list: Vec<u8> = [State::Maximized as u32, State::Activated as u32]
            .iter()
            .flat_map(|s| s.to_ne_bytes())
            .collect();
        assert!(is_activated(&list));
        assert!(!is_activated(&(State::Maximized as u32).to_ne_bytes()));
        assert!(!is_activated(&[]));
    }
}
