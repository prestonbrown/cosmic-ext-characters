//! The panel's own Wayland connection: an input method held only while the panel is open.
//!
//! The compositor puts an input method's popup surface beside the text cursor of the focused app and
//! gives its keyboard grab every key, while the app keeps the focus. This runs on a thread of its
//! own, so a stuck main loop can never leave the keyboard grabbed: see `ANSWER_LIMIT`. A stopped
//! process cannot either: see `guard`.

mod events;

use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use cosmic::iced::futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use cosmic::iced::{Point, keyboard, mouse};
use text_insert::{Method, Outcome, Report, send_text};
use tokio::sync::oneshot;
use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer::{self, WlBuffer},
    wl_callback::{self, WlCallback},
    wl_compositor::WlCompositor,
    wl_keyboard::{KeyState, KeymapFormat},
    wl_output::{self, WlOutput},
    wl_pointer::{self, WlPointer},
    wl_registry::WlRegistry,
    wl_seat::WlSeat,
    wl_shm::WlShm,
    wl_shm_pool::WlShmPool,
    wl_surface::{self, WlSurface},
};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
    wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};
use wayland_protocols::wp::text_input::zv3::client::zwp_text_input_v3::ChangeCause;
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};
use wayland_protocols_misc::zwp_input_method_v2::client::{
    zwp_input_method_keyboard_grab_v2::{self, ZwpInputMethodKeyboardGrabV2},
    zwp_input_method_manager_v2::ZwpInputMethodManagerV2,
    zwp_input_method_v2::{self, ZwpInputMethodV2},
    zwp_input_popup_surface_v2::{self, ZwpInputPopupSurfaceV2},
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};

use super::guard::Guard;
use super::keys::Keyboard;
use super::moves::Moves;
use super::shm::Buffer;
use crate::focus::{self, Lookup};
use crate::{layout, log};

/// How long the focused app gets to say it has a text field, for the first input method object
/// and for a second one. Qt 6 ignores the first when it met no input method before: it notes its
/// field as switched on already, and only the end of the first makes it start over.
const FIELD_LIMITS: [Duration; 2] = [Duration::from_millis(40), Duration::from_millis(60)];
/// After that, how long it gets to say where its cursor is.
const CURSOR_LIMIT: Duration = Duration::from_millis(60);
/// Chromium sends its cursor only when it changes. One space shown as unfinished input makes it
/// send one; the space is taken back at once and never becomes text.
const ASK_AFTER: Duration = Duration::from_millis(8);
/// Some apps switch their text field off and on again when text arrives. For this long after an
/// insertion that does not close the panel; at any other time the field has lost the focus.
const SETTLE_AFTER_INSERT: Duration = Duration::from_millis(200);
/// The main loop has this long to answer a key. After that the grab ends, whatever the main loop
/// is doing: the keyboard belongs to the user.
const ANSWER_LIMIT: Duration = Duration::from_millis(1500);
/// A pointer that enters this soon after the first picture lay there before the panel did.
const OPENING: Duration = Duration::from_millis(100);
/// A protocol that only cosmic-comp has.
const COSMIC_ONLY: &str = "zcosmic_toplevel_info_v1";
/// Buffers kept for the surface: one on screen, one waiting, one being filled.
const BUFFERS: usize = 3;
/// Pixels of wheel movement in one notch, when the compositor sends no notches.
const NOTCH: f64 = 15.0;

/// What the connection tells the panel.
#[derive(Debug, Clone)]
pub enum Event {
    /// The surface sits at the text cursor and the keyboard is grabbed; draw at this scale.
    Ready {
        place: Place,
        /// The field holds a password or the like.
        sensitive: bool,
    },
    /// No panel at the cursor this time, and why. Nothing was grabbed.
    NoCursor(&'static str),
    Key(keyboard::Event),
    /// Where the pointer is on the surface; `None` once it left.
    Pointer(Option<Point>),
    Mouse(mouse::Event),
    /// The surface came to another output, or its output changed.
    Place(Place),
    /// The first picture is on screen.
    Shown,
    /// The panel is gone, and why.
    Closed(&'static str),
}

/// The output the panel is on, as far as drawing it goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub scale: f64,
    /// The logical height there surely is for the surface, below the cursor or above it.
    pub room: u32,
}

/// What the panel asks of the connection.
pub enum Request {
    Frame {
        logical: (u32, u32),
        pixels: (u32, u32),
        rgba: Vec<u8>,
    },
    /// Put this text into the field if `target` has the focus, and say how that went.
    Insert {
        text: String,
        target: Lookup,
        reply: oneshot::Sender<Report>,
    },
    /// The main loop has handled every event up to this number.
    Answered(u64),
}

/// The panel's end of the connection. Dropping it closes the surface and ends the grab, after
/// every request already sent.
pub struct Link {
    requests: Option<mpsc::Sender<Request>>,
    wake: Arc<OwnedFd>,
}

impl Link {
    pub fn send(&self, request: Request) {
        if let Some(tx) = &self.requests {
            let _ = tx.send(request);
        }
        wake(&self.wake);
    }
}

#[cfg(test)]
impl Link {
    /// A link to nothing.
    pub fn for_test() -> Link {
        Link {
            requests: None,
            wake: Arc::new(std::fs::File::open("/dev/null").unwrap().into()),
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // The thread sees the end of the channel, so it has to end before the wake.
        self.requests = None;
        wake(&self.wake);
    }
}

fn wake(fd: &OwnedFd) {
    let one = 1u64.to_ne_bytes();
    // SAFETY: writes eight bytes from a live array to an eventfd.
    unsafe { libc::write(fd.as_raw_fd(), one.as_ptr().cast(), one.len()) };
}

/// Starts the connection's thread. Events are numbered; answer each with `Request::Answered`.
pub fn open() -> io::Result<(Link, UnboundedReceiver<(u64, Event)>)> {
    // SAFETY: a fresh eventfd, checked before it becomes an owned descriptor.
    let fd = unsafe {
        let fd = libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Arc::new(OwnedFd::from_raw_fd(fd))
    };
    let (requests, inbox) = mpsc::channel();
    let (events, outbox) = unbounded();
    let woken = fd.clone();
    std::thread::Builder::new()
        .name("caret-panel".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut out = Outbox::new(events);
            let end = match run(&inbox, &woken, &mut out) {
                Ok(end) => end,
                Err(e) => {
                    log(&format!("caret panel: {e}"));
                    End::Closed("the connection failed")
                }
            };
            out.send(match end {
                End::NoField => Event::NoCursor("no text field has the focus"),
                End::NoCursor(why) => Event::NoCursor(why),
                End::Closed(why) => Event::Closed(why),
            });
        })?;
    let link = Link {
        requests: Some(requests),
        wake: fd,
    };
    Ok((link, outbox))
}

enum End {
    NoField,
    NoCursor(&'static str),
    Closed(&'static str),
}

/// Numbers the events going to the main loop and knows how long the oldest one has waited.
struct Outbox {
    tx: UnboundedSender<(u64, Event)>,
    last: u64,
    waiting: VecDeque<(u64, Instant)>,
}

impl Outbox {
    fn new(tx: UnboundedSender<(u64, Event)>) -> Outbox {
        Outbox {
            tx,
            last: 0,
            waiting: VecDeque::new(),
        }
    }

    fn send(&mut self, event: Event) {
        self.last += 1;
        self.waiting.push_back((self.last, Instant::now()));
        let _ = self.tx.unbounded_send((self.last, event));
    }

    fn answered(&mut self, upto: u64) {
        while self.waiting.front().is_some_and(|&(n, _)| n <= upto) {
            self.waiting.pop_front();
        }
    }

    /// When the oldest unanswered event has waited too long.
    fn overdue_at(&self) -> Option<Instant> {
        self.waiting.front().map(|&(_, at)| at + ANSWER_LIMIT)
    }
}

/// Everything the thread knows; the target of every Wayland event.
pub struct Wire {
    method: Method,
    /// The app has sent a cursor rectangle.
    cursor: Option<(i32, i32, i32, i32)>,
    /// The text field has gone, even if one is active again: that may be another window's.
    left: bool,
    keyboard: Keyboard,
    /// Reaches the app past the grab, where the compositor leaves that to the input method.
    past_grab: Option<ZwpVirtualKeyboardV1>,
    /// The last key the grab was given, up or down, and when.
    last_key: Option<(u32, u32)>,
    /// The scale of the surface, from the compositor; 0 until it has said so.
    scale: f64,
    outputs: Vec<Output>,
    /// The output the surface is on.
    on: Option<WlOutput>,
    pending: Field,
    field: Field,
    at: Option<Point>,
    /// The panel opened under the pointer, which has not moved since: it selects nothing.
    resting: bool,
    shape: Option<WpCursorShapeDeviceV1>,
    buffers: Vec<Buffer>,
    /// A picture has been committed and its frame callback is due.
    drawing: bool,
    shown: bool,
    /// When the first picture was committed.
    drawn: Option<Instant>,
    /// What the events of this round tell the main loop.
    news: Vec<Event>,
    /// An insertion that failed, answered once the keyboard is free for the next way to insert.
    failed: Option<(oneshot::Sender<Report>, Report)>,
}

/// What the app has said about its text field: a change means that it, or a click in it, did
/// something there.
#[derive(Clone, Default, PartialEq)]
struct Field {
    /// The text and the selection, as a hash: they are compared and never kept.
    text: u64,
    /// How often the field was switched on. GTK does so again after a click.
    activations: u32,
    /// How often the app said that something other than an input method changed the text. GTK
    /// says so on every press of a button in the field, even when the cursor stays.
    others: u32,
}

/// An output's size in its own pixels, as it is mounted, and its scale as a whole number.
struct Output {
    proxy: WlOutput,
    size: (i32, i32),
    turned: bool,
    scale: i32,
}

impl Output {
    fn logical_h(&self, scale: f64) -> u32 {
        let (w, h) = self.size;
        (f64::from(if self.turned { w } else { h }) / scale) as u32
    }
}

struct Objects {
    surface: WlSurface,
    viewport: WpViewport,
    shm: WlShm,
    method: ZwpInputMethodV2,
    popup: ZwpInputPopupSurfaceV2,
    /// The keyboard, and what takes it back should this process stop.
    grab: Option<(ZwpInputMethodKeyboardGrabV2, Guard)>,
}

impl Objects {
    /// The guard is returned: it ends the connection, which first has to carry these requests.
    fn destroy(self) -> Option<Guard> {
        let guard = self.grab.map(|(grab, guard)| {
            grab.release();
            guard
        });
        self.popup.destroy();
        self.viewport.destroy();
        self.surface.destroy();
        self.method.destroy();
        guard
    }
}

fn run(inbox: &Receiver<Request>, wake: &OwnedFd, out: &mut Outbox) -> io::Result<End> {
    let mut end = End::NoField;
    for limit in FIELD_LIMITS {
        end = connect(inbox, wake, out, limit)?;
        if !matches!(end, End::NoField) {
            break;
        }
    }
    Ok(end)
}

fn connect(
    inbox: &Receiver<Request>,
    wake: &OwnedFd,
    out: &mut Outbox,
    field_limit: Duration,
) -> io::Result<End> {
    let conn = Connection::connect_to_env().map_err(io::Error::other)?;
    let (globals, mut queue) = registry_queue_init::<Wire>(&conn).map_err(io::Error::other)?;
    let qh = queue.handle();
    let Ok(manager) = globals.bind::<ZwpInputMethodManagerV2, _, _>(&qh, 1..=1, ()) else {
        return Ok(End::NoCursor("the compositor has no input method protocol"));
    };
    let (Ok(compositor), Ok(shm), Ok(seat), Ok(viewporter)) = (
        globals.bind::<WlCompositor, _, _>(&qh, 4..=5, ()),
        globals.bind::<WlShm, _, _>(&qh, 1..=1, ()),
        globals.bind::<WlSeat, _, _>(&qh, 5..=7, ()),
        globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ()),
    ) else {
        return Ok(End::NoCursor("the compositor lacks a surface protocol"));
    };
    let mut wire = Wire {
        method: Method::default(),
        cursor: None,
        left: false,
        keyboard: Keyboard::new(),
        past_grab: None,
        last_key: None,
        scale: 0.0,
        outputs: Vec::new(),
        on: None,
        pending: Field::default(),
        field: Field::default(),
        at: None,
        resting: false,
        shape: None,
        buffers: Vec::new(),
        drawing: false,
        shown: false,
        drawn: None,
        news: Vec::new(),
        failed: None,
    };
    globals.contents().with_list(|list| {
        for g in list.iter().filter(|g| g.interface == "wl_output") {
            let proxy: WlOutput = globals.registry().bind(g.name, g.version.min(2), &qh, ());
            wire.outputs.push(Output {
                proxy,
                size: (0, 0),
                turned: false,
                scale: 1,
            });
        }
    });
    let method = manager.get_input_method(&seat, &qh, ());
    let surface = compositor.create_surface(&qh, ());
    let popup = method.get_input_popup_surface(&surface, &qh, ());
    let viewport = viewporter.get_viewport(&surface, &qh, ());
    let fraction = globals
        .bind::<WpFractionalScaleManagerV1, _, _>(&qh, 1..=1, ())
        .ok()
        .map(|m| m.get_fractional_scale(&surface, &qh, ()));
    let pointer = seat.get_pointer(&qh, ());
    if let Ok(shapes) = globals.bind::<WpCursorShapeManagerV1, _, _>(&qh, 1..=1, ()) {
        wire.shape = Some(shapes.get_pointer(&pointer, &qh, ()));
    }
    wire.past_grab = past_grab(&globals, &seat, &qh)?;
    // One transparent pixel: wlroots says where the text cursor is only to a mapped popup, and
    // a mapped surface learns its output's scale before the panel is drawn.
    let dot = Buffer::new(&shm, &qh, (1, 1), usize::MAX)?;
    surface.attach(Some(&dot.proxy), 0, 0);
    surface.damage_buffer(0, 0, 1, 1);
    surface.commit();
    let mut objects = Objects {
        surface,
        viewport,
        shm,
        method,
        popup,
        grab: None,
    };
    let end = serve(
        inbox,
        wake,
        out,
        &mut queue,
        &mut wire,
        &mut objects,
        &qh,
        field_limit,
    );
    // Reached on every way out, errors included. A killed process ends the same way: the
    // compositor destroys the objects of a connection that closed.
    if objects.grab.is_some() {
        wire.sync_modifiers();
    }
    let guard = objects.destroy();
    if let Some(keyboard) = wire.past_grab.take() {
        keyboard.destroy();
    }
    if let Some(fraction) = fraction {
        fraction.destroy();
    }
    pointer.release();
    wire.buffers.clear();
    drop(dot);
    let _ = queue.roundtrip(&mut wire);
    drop(guard);
    if let Some((reply, report)) = wire.failed.take() {
        let _ = reply.send(report);
    }
    end
}

/// cosmic-comp gives the grab every key and tells the app nothing: not that a key it saw go down is
/// up again, and not which modifiers are held once the grab is over. It lets the client with the grab
/// send keys on through a virtual keyboard. Other compositors do this themselves.
fn past_grab(
    globals: &GlobalList,
    seat: &WlSeat,
    qh: &QueueHandle<Wire>,
) -> io::Result<Option<ZwpVirtualKeyboardV1>> {
    let cosmic = |g: &wayland_client::globals::Global| g.interface == COSMIC_ONLY;
    if !globals.contents().with_list(|list| list.iter().any(cosmic)) {
        return Ok(None);
    }
    let Ok(manager) = globals.bind::<ZwpVirtualKeyboardManagerV1, _, _>(qh, 1..=1, ()) else {
        return Ok(None);
    };
    let keyboard = manager.create_virtual_keyboard(seat, qh, ());
    // No keymap means the seat's own. The request still wants a descriptor.
    let nothing = std::fs::File::open("/dev/null")?;
    keyboard.keymap(KeymapFormat::NoKeymap.into(), nothing.as_fd(), 0);
    Ok(Some(keyboard))
}

#[allow(clippy::too_many_arguments)]
fn serve(
    inbox: &Receiver<Request>,
    wake: &OwnedFd,
    out: &mut Outbox,
    queue: &mut EventQueue<Wire>,
    wire: &mut Wire,
    objects: &mut Objects,
    qh: &QueueHandle<Wire>,
    field_limit: Duration,
) -> io::Result<End> {
    let started = Instant::now();
    let mut active_since: Option<Instant> = None;
    let mut inserted: Option<Instant> = None;
    let mut opened: Option<(Place, Moves<_>)> = None;
    let mut asked = false;
    let mut frame: Option<Request> = None;
    loop {
        queue.dispatch_pending(wire).map_err(io::Error::other)?;
        let now = Instant::now();
        if wire.method.unavailable() {
            return Ok(End::NoCursor("another input method is running"));
        }
        let mut wait_until: Option<Instant> = None;
        let mut until = |at: Instant| {
            wait_until = Some(wait_until.map_or(at, |w| w.min(at)));
        };
        let active = wire.method.active();
        if let Some((_, guard)) = &mut objects.grab {
            if guard.beat(now).is_err() {
                return Ok(End::Closed("the guard process has gone"));
            }
            until(guard.next());
        }
        if objects.grab.is_none() {
            if active {
                let since = *active_since.get_or_insert(now);
                if let Some((.., w, h)) = wire.cursor {
                    // Its place would give away how long a password is.
                    log(&format!(
                        "caret panel: cursor {w}x{h}, {:?}, after {:.1} ms",
                        wire.place(),
                        started.elapsed().as_secs_f64() * 1000.0
                    ));
                    if asked {
                        wire.method.preedit(&objects.method, "");
                    }
                    let guard = match Guard::start(queue.as_fd()) {
                        Ok(guard) => guard,
                        Err(e) => {
                            log(&format!("caret panel: no guard process: {e}"));
                            return Ok(End::NoCursor("nothing would watch over the keyboard"));
                        }
                    };
                    objects.grab = Some((objects.method.grab_keyboard(qh, ()), guard));
                    let place = wire.place();
                    opened = Some((place, Moves::new(wire.cursor_state(), now)));
                    out.send(Event::Ready {
                        place,
                        sensitive: wire.method.sensitive(),
                    });
                    wire.news.clear();
                    wire.left = false;
                    continue;
                }
                if !asked && now >= since + ASK_AFTER {
                    asked = true;
                    wire.method.preedit(&objects.method, " ");
                }
                if now >= since + CURSOR_LIMIT {
                    return Ok(End::NoCursor("the app does not say where its cursor is"));
                }
                until(since + if asked { CURSOR_LIMIT } else { ASK_AFTER });
            } else {
                if now >= started + field_limit {
                    return Ok(End::NoField);
                }
                until(started + field_limit);
            }
        } else {
            let settling = inserted.map(|at| at + SETTLE_AFTER_INSERT);
            match settling.filter(|&end| now < end) {
                Some(end) => {
                    // A field that is still off when this ends has gone.
                    wire.left = !active;
                    until(end);
                }
                None if wire.left || !active => {
                    return Ok(End::Closed("the text field lost the focus"));
                }
                None => {}
            }
            if let Some((place, moves)) = &mut opened {
                if moves.moved(&wire.cursor_state(), now) && !wire.in_terminal() {
                    return Ok(End::Closed("the app moved its text cursor"));
                }
                if *place != wire.place() {
                    *place = wire.place();
                    wire.news.push(Event::Place(*place));
                }
            }
            if let Some(event) = wire.keyboard.repeat(now)
                && out.waiting.is_empty()
            {
                wire.news.push(Event::Key(event));
            }
            for event in wire.news.drain(..) {
                out.send(event);
            }
            if let Some(at) = wire.keyboard.next_repeat() {
                until(at);
            }
        }
        loop {
            match inbox.try_recv() {
                Ok(request @ Request::Frame { .. }) => frame = Some(request),
                Ok(Request::Insert {
                    text,
                    target,
                    reply,
                }) => {
                    let may_send = || focus::is_focused(&target);
                    let outcome =
                        send_text(queue, wire, |w| &w.method, &objects.method, &text, may_send);
                    let arrived = outcome == Outcome::Inserted;
                    let report = Report {
                        outcome,
                        sensitive: wire.method.sensitive(),
                    };
                    if !arrived {
                        wire.failed = Some((reply, report));
                        return Ok(End::Closed("the text could not be inserted"));
                    }
                    let _ = reply.send(report);
                    let now = Instant::now();
                    inserted = Some(now);
                    if let Some((_, moves)) = &mut opened {
                        moves.inserted(now);
                    }
                }
                Ok(Request::Answered(n)) => out.answered(n),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(End::Closed("closed")),
            }
        }
        if let Some(at) = out.overdue_at() {
            if now >= at {
                return Ok(End::Closed("the main loop did not answer"));
            }
            until(at);
        }
        if !wire.drawing
            && let Some(Request::Frame {
                logical,
                pixels,
                rgba,
            }) = frame.take()
        {
            wire.draw(objects, qh, logical, pixels, &rgba)?;
        }
        wait(queue, wake, wait_until)?;
    }
}

/// Sleeps until the compositor or the main loop has something, or until `deadline`.
fn wait(queue: &mut EventQueue<Wire>, wake: &OwnedFd, deadline: Option<Instant>) -> io::Result<()> {
    queue.flush().map_err(io::Error::other)?;
    let Some(guard) = queue.prepare_read() else {
        return Ok(());
    };
    let poll = |fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let mut fds = [
        poll(guard.connection_fd().as_raw_fd()),
        poll(wake.as_raw_fd()),
    ];
    let timeout = deadline.map_or(-1, |at| {
        let left = at.saturating_duration_since(Instant::now());
        left.as_micros().div_ceil(1000) as i32
    });
    // SAFETY: two valid pollfds for the duration of the call.
    if unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout) } < 0 {
        let e = io::Error::last_os_error();
        return if e.kind() == io::ErrorKind::Interrupted {
            Ok(())
        } else {
            Err(e)
        };
    }
    if fds[1].revents != 0 {
        let mut count = [0u8; 8];
        // SAFETY: reads the eventfd's eight bytes into a live array.
        unsafe { libc::read(wake.as_raw_fd(), count.as_mut_ptr().cast(), count.len()) };
    }
    if fds[0].revents != 0 {
        guard.read().map_err(io::Error::other)?;
    }
    Ok(())
}

impl Wire {
    fn place(&self) -> Place {
        let known = self.scale > 0.0;
        let here = self
            .outputs
            .iter()
            .find(|o| self.on.as_ref() == Some(&o.proxy));
        let scale = match here {
            _ if known => self.scale,
            Some(output) => f64::from(output.scale),
            None => 1.0,
        };
        let output_h = match here {
            Some(output) => output.logical_h(scale),
            // It is on one of them; the panel has to fit wherever that is.
            None => {
                let heights = self.outputs.iter().filter(|o| o.size.1 > 0);
                let own = |o: &Output| if known { scale } else { f64::from(o.scale) };
                heights
                    .map(|o| o.logical_h(own(o)))
                    .min()
                    .unwrap_or(u32::MAX)
            }
        };
        let cursor_h = self.cursor.map_or(0, |(.., h)| h.max(0) as u32);
        Place {
            scale,
            room: layout::room_at_cursor(output_h, cursor_h),
        }
    }

    /// Lets go of a key in the app, which saw it go down before the grab began. The app also hears
    /// which modifiers are held now.
    fn release_in_app(&self, key: u32, time: u32) {
        if let Some(keyboard) = &self.past_grab {
            keyboard.key(time, key, KeyState::Released.into());
        }
    }

    /// Tells the app which modifiers are held as the grab ends. They only go out with a key, so it
    /// is told once more that the last one is up, which changes nothing for it.
    fn sync_modifiers(&self) {
        if let Some((key, time)) = self.last_key {
            self.release_in_app(key, time);
        }
    }

    /// Whether the cursor belongs to a terminal. Programs in one move it as they print, so a move
    /// there says nothing about the user.
    fn in_terminal(&self) -> bool {
        self.method.terminal() || focus::is_unnamed_terminal()
    }

    /// Everything the app says about its text cursor.
    fn cursor_state(&self) -> (Option<(i32, i32, i32, i32)>, Field) {
        (self.cursor, self.field.clone())
    }

    fn draw(
        &mut self,
        objects: &Objects,
        qh: &QueueHandle<Wire>,
        logical: (u32, u32),
        pixels: (u32, u32),
        rgba: &[u8],
    ) -> io::Result<()> {
        if self.buffers.first().is_some_and(|b| b.size != pixels) {
            self.buffers.clear();
        }
        let free = self.buffers.iter().position(|b| !b.busy);
        let i = match free {
            Some(i) => i,
            // The compositor holds every buffer: drop the oldest picture's.
            None if self.buffers.len() >= BUFFERS => 0,
            None => {
                let id = self.buffers.len();
                self.buffers
                    .push(Buffer::new(&objects.shm, qh, pixels, id)?);
                id
            }
        };
        let buffer = &mut self.buffers[i];
        buffer.write_rgba(rgba);
        buffer.busy = true;
        let surface = &objects.surface;
        surface.attach(Some(&buffer.proxy), 0, 0);
        surface.damage_buffer(0, 0, pixels.0 as i32, pixels.1 as i32);
        objects
            .viewport
            .set_destination(logical.0 as i32, logical.1 as i32);
        surface.frame(qh, ());
        surface.commit();
        self.drawing = true;
        self.drawn.get_or_insert_with(Instant::now);
        Ok(())
    }

    /// Tells the panel where a pointer is that has not moved since the panel opened under it.
    fn wake_pointer(&mut self) {
        if std::mem::take(&mut self.resting) {
            self.news.push(Event::Pointer(self.at));
        }
    }

    fn button(&mut self, code: u32, down: bool) {
        // linux/input-event-codes.h
        let button = match code {
            0x110 => mouse::Button::Left,
            0x111 => mouse::Button::Right,
            0x112 => mouse::Button::Middle,
            _ => return,
        };
        self.news.push(Event::Mouse(if down {
            mouse::Event::ButtonPressed(button)
        } else {
            mouse::Event::ButtonReleased(button)
        }));
    }
}
