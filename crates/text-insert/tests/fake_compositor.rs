//! The input method against a fake compositor on a private socket pair.

use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use text_insert::{Outcome, Report, Why, insert_on};
use wayland_client::Connection;
use wayland_protocols::wp::text_input::zv3::server::zwp_text_input_v3::{
    ContentHint, ContentPurpose,
};
use wayland_protocols_misc::zwp_input_method_v2::server::{
    zwp_input_method_manager_v2::{self as manager, ZwpInputMethodManagerV2 as Manager},
    zwp_input_method_v2::{self as method, ZwpInputMethodV2 as Method},
};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New,
    protocol::wl_seat::{self, WlSeat},
};

/// How the fake compositor answers a new input method.
#[derive(Clone, Copy, PartialEq)]
enum Field {
    /// `activate`, then `done` this many times (the last one makes it current).
    Answers { dones: u32 },
    /// `activate` and `deactivate` in one `done`: the field went away at once.
    Leaves,
    /// Nothing: no focused text field.
    None,
    /// Another input method holds the seat.
    Taken,
    /// Answers only the second input method it is given, as a field does that sits out the
    /// first `enter` and needs a `leave` first.
    SecondTime,
    /// Answers with these content hint bits and this purpose.
    Holds(u32, ContentPurpose),
    /// Answers, then drops the client when the commit arrives.
    Dies,
    /// Answers, and has gone away again before the text is handled.
    GoesAway,
}

#[derive(Default)]
struct Seen {
    strings: Vec<String>,
    serials: Vec<u32>,
    destroyed: u32,
    created: u32,
}

struct State {
    field: Field,
    seen: Arc<Mutex<Seen>>,
    kill: bool,
}

impl GlobalDispatch<WlSeat, ()> for State {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        r: New<WlSeat>,
        _: &(),
        i: &mut DataInit<'_, Self>,
    ) {
        i.init(r, ());
    }
}
impl Dispatch<WlSeat, ()> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlSeat,
        _: wl_seat::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}
impl GlobalDispatch<Manager, ()> for State {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        r: New<Manager>,
        _: &(),
        i: &mut DataInit<'_, Self>,
    ) {
        i.init(r, ());
    }
}
impl Dispatch<Manager, ()> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &Manager,
        request: manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let manager::Request::GetInputMethod { input_method, .. } = request {
            let m = init.init(input_method, ());
            let created = {
                let mut seen = state.seen.lock().unwrap();
                seen.created += 1;
                seen.created
            };
            match state.field {
                Field::Answers { dones } => {
                    m.activate();
                    for _ in 0..dones {
                        m.done();
                    }
                }
                Field::Leaves => {
                    m.activate();
                    m.deactivate();
                    m.done();
                }
                Field::None => {}
                Field::SecondTime => {
                    if created == 2 {
                        m.activate();
                        m.done();
                    }
                }
                Field::Taken => m.unavailable(),
                Field::Holds(hint, purpose) => {
                    m.activate();
                    m.content_type(ContentHint::from_bits_retain(hint), purpose);
                    m.done();
                }
                Field::Dies | Field::GoesAway => {
                    m.activate();
                    m.done();
                }
            }
        }
    }
}
impl Dispatch<Method, ()> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        m: &Method,
        request: method::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let mut seen = state.seen.lock().unwrap();
        match request {
            method::Request::CommitString { text } => {
                if state.field == Field::GoesAway {
                    m.deactivate();
                    m.done();
                }
                seen.strings.push(text);
            }
            method::Request::Commit { serial } => {
                seen.serials.push(serial);
                state.kill = state.field == Field::Dies;
            }
            method::Request::Destroy => seen.destroyed += 1,
            _ => {}
        }
    }
}

/// Runs `insert_on` against a fake compositor. `offers` says whether the input method manager
/// global exists.
fn run(field: Field, offers: bool, text: &str) -> (Outcome, Seen, Duration) {
    run_if(field, offers, text, || true)
}

/// `run` with the caller's last word on whether the text may go out.
fn run_if(
    field: Field,
    offers: bool,
    text: &str,
    may: impl Fn() -> bool,
) -> (Outcome, Seen, Duration) {
    let (report, seen, took) = report(field, offers, text, may);
    (report.outcome, seen, took)
}

fn report(
    field: Field,
    offers: bool,
    text: &str,
    may: impl Fn() -> bool,
) -> (Report, Seen, Duration) {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let seen = Arc::new(Mutex::new(Seen::default()));
    let stop = Arc::new(AtomicBool::new(false));
    let hang_up = theirs.try_clone().unwrap();
    let server = {
        let (seen, stop) = (seen.clone(), stop.clone());
        std::thread::spawn(move || {
            let mut display: Display<State> = Display::new().unwrap();
            let handle = display.handle();
            handle.create_global::<State, WlSeat, ()>(1, ());
            if offers {
                handle.create_global::<State, Manager, ()>(1, ());
            }
            display
                .handle()
                .insert_client(theirs, Arc::new(()))
                .unwrap();
            let mut state = State {
                field,
                seen,
                kill: false,
            };
            while !stop.load(Ordering::SeqCst) {
                display.dispatch_clients(&mut state).unwrap();
                if std::mem::take(&mut state.kill) {
                    // Before the flush, so the client's round trip gets no answer.
                    hang_up.shutdown(std::net::Shutdown::Both).unwrap();
                }
                let _ = display.flush_clients();
                std::thread::sleep(Duration::from_millis(1));
            }
        })
    };
    let conn = Connection::from_socket(ours).unwrap();
    let start = Instant::now();
    let report = insert_on(&conn, text, Duration::from_millis(200), may);
    let took = start.elapsed();
    drop(conn);
    stop.store(true, Ordering::SeqCst);
    server.join().unwrap();
    let seen = std::mem::take(&mut *seen.lock().unwrap());
    (report, seen, took)
}

#[test]
fn an_answering_field_gets_the_whole_string_and_the_object_is_destroyed() {
    // A flag, a joined family and a toned hand.
    let text = "\u{1F1FA}\u{1F1F8} \u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467} \u{1F44B}\u{1F3FD}";
    let (outcome, seen, _) = run(Field::Answers { dones: 1 }, true, text);
    assert_eq!(outcome, Outcome::Inserted);
    assert_eq!(seen.strings, vec![text.to_owned()]);
    assert_eq!(seen.serials, vec![1]);
    assert_eq!(seen.destroyed, 1, "the seat is free again");
}

#[test]
fn the_commit_serial_counts_the_done_events() {
    let (outcome, seen, _) = run(Field::Answers { dones: 3 }, true, "x");
    assert_eq!(outcome, Outcome::Inserted);
    assert_eq!(seen.serials, vec![3]);
}

#[test]
fn a_compositor_without_the_protocol_is_said_at_once() {
    let (outcome, _, took) = run(Field::None, false, "x");
    assert_eq!(outcome, Outcome::NotInserted(Why::NoProtocol));
    assert!(took < Duration::from_millis(150), "{took:?}");
}

#[test]
fn a_seat_held_by_another_input_method_is_said_at_once() {
    let (outcome, seen, took) = run(Field::Taken, true, "x");
    assert_eq!(outcome, Outcome::NotInserted(Why::Unavailable));
    assert!(seen.strings.is_empty());
    assert_eq!(seen.destroyed, 1);
    assert!(took < Duration::from_millis(150), "{took:?}");
}

#[test]
fn no_text_field_waits_the_limit_and_sends_nothing() {
    for field in [Field::None, Field::Leaves] {
        let (outcome, seen, took) = run(field, true, "x");
        assert_eq!(outcome, Outcome::NotInserted(Why::NoTextField));
        assert!(seen.strings.is_empty());
        assert_eq!(seen.destroyed, seen.created, "the seat is free again");
        assert!(took >= Duration::from_millis(200), "{took:?}");
        assert!(took < Duration::from_millis(600), "{took:?}");
    }
}

#[test]
fn a_field_that_sits_out_the_first_input_method_answers_the_next() {
    let (outcome, seen, took) = run(Field::SecondTime, true, "x");
    assert_eq!(outcome, Outcome::Inserted);
    assert_eq!(seen.strings, vec!["x".to_owned()]);
    assert_eq!(seen.serials, vec![1], "counted per input method");
    assert_eq!((seen.created, seen.destroyed), (2, 2));
    assert!(took < Duration::from_millis(200), "{took:?}");
}

#[test]
fn a_compositor_that_goes_away_after_the_commit_leaves_the_result_unknown() {
    let (outcome, seen, _) = run(Field::Dies, true, "x");
    assert!(matches!(outcome, Outcome::Unknown(_)), "{outcome:?}");
    assert_eq!(seen.strings, vec!["x".to_owned()]);
}

#[test]
fn nothing_is_sent_once_the_caller_says_the_window_changed() {
    let (outcome, seen, took) = run_if(Field::Answers { dones: 1 }, true, "x", || false);
    assert_eq!(outcome, Outcome::NotInserted(Why::OtherWindow));
    assert!(seen.strings.is_empty());
    assert_eq!(
        (seen.created, seen.destroyed),
        (1, 1),
        "no second try, and the seat is free again"
    );
    assert!(took < Duration::from_millis(150), "{took:?}");
}

#[test]
fn a_field_that_goes_away_as_the_text_arrives_leaves_the_result_unknown() {
    let (outcome, seen, _) = run(Field::GoesAway, true, "x");
    assert!(matches!(outcome, Outcome::Unknown(_)), "{outcome:?}");
    assert_eq!(seen.strings, vec!["x".to_owned()], "sent once");
}

#[test]
fn a_field_with_hidden_or_sensitive_text_is_reported_and_gets_the_text() {
    // Hint bits of text-input-v3: completion 1, hidden text 0x40, sensitive data 0x80, and one no
    // version defines.
    for (hint, purpose, sensitive) in [
        (0, ContentPurpose::Normal, false),
        (1, ContentPurpose::Terminal, false),
        (0, ContentPurpose::Password, true),
        (0, ContentPurpose::Pin, true),
        (0x40, ContentPurpose::Normal, true),
        (0x81, ContentPurpose::Normal, true),
        (0x8000_0080, ContentPurpose::Normal, true),
        (0x8000_0001, ContentPurpose::Normal, false),
    ] {
        let (report, seen, _) = report(Field::Holds(hint, purpose), true, "x", || true);
        assert_eq!(report.outcome, Outcome::Inserted);
        assert_eq!(report.sensitive, sensitive, "{hint:#x} {purpose:?}");
        assert_eq!(seen.strings, vec!["x".to_owned()]);
    }
}
