//! Inserts a string into the focused text field, as a momentary input method.
//!
//! The compositor offers `zwp_input_method_v2` once per seat. Creating one makes the focused
//! text field answer with `activate`; `commit_string` then puts text into it, whole, without
//! keys or the clipboard. The object is destroyed again at once, so the seat stays free for a
//! real input method.

#![cfg_attr(not(test), warn(clippy::print_stderr, clippy::print_stdout))]

use std::io;
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};

use wayland_client::globals::{BindError, GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, WEnum};
use wayland_protocols::wp::text_input::zv3::client::zwp_text_input_v3::{
    ContentHint, ContentPurpose,
};
use wayland_protocols_misc::zwp_input_method_v2::client::{
    zwp_input_method_manager_v2::ZwpInputMethodManagerV2,
    zwp_input_method_v2::{self, ZwpInputMethodV2},
};

/// How long a text field gets to answer the input method.
pub const ANSWER_LIMIT: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The compositor handled the text while a text field was active.
    Inserted,
    /// Nothing was sent.
    NotInserted(Why),
    /// The text went out and the compositor did not confirm it: it may or may not be in the field.
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// The compositor offers no `zwp_input_method_manager_v2`.
    NoProtocol,
    /// Another input method holds the seat.
    Unavailable,
    /// No text field answered.
    NoTextField,
    /// A field answered, and the caller said the text is not for the window it is in.
    OtherWindow,
    /// The connection failed before the text was sent.
    Failed(String),
}

/// How an insertion ended, and what kind of field it met.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub outcome: Outcome,
    /// The field says that it holds a password or other text that is not to be kept.
    pub sensitive: bool,
}

impl From<Outcome> for Report {
    fn from(outcome: Outcome) -> Report {
        Report {
            outcome,
            sensitive: false,
        }
    }
}

/// Inserts `text` on a connection of its own. Blocks for at most `ANSWER_LIMIT` and a few round
/// trips. A field may answer long after the call, so `may_send` is asked right before the text
/// goes out, and nothing is sent when it says no.
pub fn insert(text: &str, may_send: impl Fn() -> bool) -> Report {
    match Connection::connect_to_env() {
        Ok(conn) => insert_on(&conn, text, ANSWER_LIMIT, may_send),
        Err(e) => Outcome::NotInserted(Why::Failed(e.to_string())).into(),
    }
}

/// `insert` on a connection the caller made, waiting `limit` for a text field.
pub fn insert_on(
    conn: &Connection,
    text: &str,
    limit: Duration,
    may_send: impl Fn() -> bool,
) -> Report {
    let failed =
        |e: &dyn std::fmt::Display| Outcome::NotInserted(Why::Failed(e.to_string())).into();
    let (globals, mut queue) = match registry_queue_init::<Method>(conn) {
        Ok(found) => found,
        Err(e) => return failed(&e),
    };
    let qh = queue.handle();
    let manager: ZwpInputMethodManagerV2 = match globals.bind(&qh, 1..=1, ()) {
        Ok(manager) => manager,
        Err(BindError::NotPresent) => return Outcome::NotInserted(Why::NoProtocol).into(),
        Err(e) => return failed(&e),
    };
    let seat: WlSeat = match globals.bind(&qh, 1..=1, ()) {
        Ok(seat) => seat,
        Err(e) => return failed(&e),
    };
    let start = Instant::now();
    let mut report = Report::from(Outcome::NotInserted(Why::NoTextField));
    // Some fields (Qt 6) believe they are enabled already and sit out the first `enter`.
    // Destroying the input method sends `leave`, so they answer the next one.
    for deadline in [start + limit / 2, start + limit] {
        let object = manager.get_input_method(&seat, &qh, ());
        let mut method = Method::default();
        report.outcome = commit(&mut queue, &mut method, &object, text, deadline, &may_send);
        report.sensitive = method.sensitive();
        // The round trip leaves the seat free before the caller goes on. Events of this object
        // that are still on the way are dropped with it.
        object.destroy();
        let _ = queue.roundtrip(&mut Method::default());
        if report.outcome != Outcome::NotInserted(Why::NoTextField) {
            break;
        }
    }
    manager.destroy();
    let _ = queue.flush();
    report
}

/// Waits for a text field to answer, sends `text` to it and waits for the compositor to have
/// handled that.
fn commit(
    queue: &mut EventQueue<Method>,
    method: &mut Method,
    object: &ZwpInputMethodV2,
    text: &str,
    deadline: Instant,
    may_send: impl Fn() -> bool,
) -> Outcome {
    loop {
        if method.unavailable() {
            return Outcome::NotInserted(Why::Unavailable);
        }
        if method.active() {
            break;
        }
        match wait_for_events(queue, method, deadline) {
            Ok(true) => {}
            Ok(false) => return Outcome::NotInserted(Why::NoTextField),
            Err(e) => return Outcome::NotInserted(Why::Failed(e.to_string())),
        }
    }
    send_text(queue, method, |m| m, object, text, may_send)
}

/// Puts `text` into the active field and waits for the compositor to have handled it. `method`
/// finds what `object` has been told in the queue's `state`. Both ways of inserting, the momentary
/// one and an input method the caller holds, end here.
pub fn send_text<S>(
    queue: &mut EventQueue<S>,
    state: &mut S,
    method: impl Fn(&S) -> &Method,
    object: &ZwpInputMethodV2,
    text: &str,
    may_send: impl Fn() -> bool,
) -> Outcome {
    if !method(state).active() {
        return Outcome::NotInserted(Why::NoTextField);
    }
    if !may_send() {
        return Outcome::NotInserted(Why::OtherWindow);
    }
    method(state).send(object, text);
    // From here the requests may have reached the compositor even when the round trip fails.
    match queue.roundtrip(state) {
        // The field left before the compositor came to the text, which then went nowhere.
        Ok(_) if !method(state).active() => Outcome::Unknown("the text field went away".into()),
        Ok(_) => Outcome::Inserted,
        Err(e) => Outcome::Unknown(e.to_string()),
    }
}

/// Dispatches what the compositor has sent, waiting for something to arrive until `deadline`;
/// false once that has passed.
pub fn wait_for_events<S>(
    queue: &mut EventQueue<S>,
    state: &mut S,
    deadline: Instant,
) -> io::Result<bool> {
    if queue.dispatch_pending(state).map_err(io::Error::other)? > 0 {
        return Ok(true);
    }
    queue.flush().map_err(io::Error::other)?;
    let Some(guard) = queue.prepare_read() else {
        return Ok(true);
    };
    let left = deadline.saturating_duration_since(Instant::now());
    let mut poll = libc::pollfd {
        fd: guard.connection_fd().as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: one valid pollfd for the duration of the call. The timeout rounds up.
    match unsafe { libc::poll(&mut poll, 1, left.as_micros().div_ceil(1000) as i32) } {
        -1 => Err(io::Error::last_os_error()),
        0 => Ok(false),
        _ => {
            guard.read().map_err(io::Error::other)?;
            queue.dispatch_pending(state).map_err(io::Error::other)?;
            Ok(true)
        }
    }
}

/// What the compositor has said to an input method object, for a caller that keeps one of its
/// own: feed it the object's events, and `send` once it is `active`.
#[derive(Debug, Default)]
pub struct Method {
    pending: bool,
    active: bool,
    /// Whether the field's content is sensitive: as announced, and as in effect since `done`.
    pending_sensitive: bool,
    sensitive: bool,
    /// The same for whether the field is a terminal.
    pending_terminal: bool,
    terminal: bool,
    /// The number of `done` events, which `commit` names.
    dones: u32,
    unavailable: bool,
}

impl Method {
    /// `activate`, `deactivate` and `content_type` take effect at the next `done`.
    pub fn event(&mut self, event: &zwp_input_method_v2::Event) {
        match event {
            zwp_input_method_v2::Event::Activate => {
                self.pending = true;
                // A field that says nothing about its content is an ordinary one.
                self.pending_sensitive = false;
                self.pending_terminal = false;
            }
            zwp_input_method_v2::Event::Deactivate => self.pending = false,
            zwp_input_method_v2::Event::Done => {
                self.dones += 1;
                self.active = self.pending;
                self.sensitive = self.pending_sensitive;
                self.terminal = self.pending_terminal;
            }
            zwp_input_method_v2::Event::ContentType { hint, purpose } => {
                self.pending_sensitive = is_sensitive(hint, purpose);
                self.pending_terminal = *purpose == WEnum::Value(ContentPurpose::Terminal);
            }
            zwp_input_method_v2::Event::Unavailable => self.unavailable = true,
            _ => {}
        }
    }

    /// A text field is taking input.
    pub fn active(&self) -> bool {
        self.active
    }

    /// The field that is, or was last, taking input holds a password or other text that is not to
    /// be kept.
    pub fn sensitive(&self) -> bool {
        self.sensitive
    }

    /// The field says that it is a terminal, where programs move the cursor.
    pub fn terminal(&self) -> bool {
        self.terminal
    }

    /// Another input method holds the seat.
    pub fn unavailable(&self) -> bool {
        self.unavailable
    }

    /// Puts `text` into the active field, through `object`, the one these events came from.
    pub fn send(&self, object: &ZwpInputMethodV2, text: &str) {
        object.commit_string(text.to_owned());
        object.commit(self.dones);
    }

    /// Shows `text` in the active field as unfinished input; an empty one takes it back.
    pub fn preedit(&self, object: &ZwpInputMethodV2, text: &str) {
        let end = text.len() as i32;
        object.set_preedit_string(text.to_owned(), end, end);
        object.commit(self.dones);
    }
}

fn is_sensitive(hint: &WEnum<ContentHint>, purpose: &WEnum<ContentPurpose>) -> bool {
    // A hint with bits this program does not know still has those it knows.
    let hint = match hint {
        WEnum::Value(hint) => *hint,
        WEnum::Unknown(bits) => ContentHint::from_bits_truncate(*bits),
    };
    hint.intersects(ContentHint::HiddenText | ContentHint::SensitiveData)
        || matches!(
            purpose,
            WEnum::Value(ContentPurpose::Password | ContentPurpose::Pin)
        )
}

impl Dispatch<ZwpInputMethodV2, ()> for Method {
    fn event(
        state: &mut Self,
        _: &ZwpInputMethodV2,
        event: zwp_input_method_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        Method::event(state, &event);
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Method {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for Method {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: wayland_client::protocol::wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpInputMethodManagerV2, ()> for Method {
    fn event(
        _: &mut Self,
        _: &ZwpInputMethodManagerV2,
        _: <ZwpInputMethodManagerV2 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zwp_input_method_v2::Event;

    fn content(purpose: ContentPurpose) -> Event {
        Event::ContentType {
            hint: WEnum::Value(ContentHint::None),
            purpose: WEnum::Value(purpose),
        }
    }

    #[test]
    fn a_field_is_a_terminal_from_the_done_after_it_said_so_until_another_takes_over() {
        let mut method = Method::default();
        method.event(&Event::Activate);
        method.event(&content(ContentPurpose::Terminal));
        assert!(!method.terminal());
        method.event(&Event::Done);
        assert!(method.terminal() && !method.sensitive());
        // The next field says nothing about itself.
        method.event(&Event::Activate);
        method.event(&Event::Done);
        assert!(!method.terminal());
        method.event(&content(ContentPurpose::Password));
        method.event(&Event::Done);
        assert!(!method.terminal() && method.sensitive());
    }
}
