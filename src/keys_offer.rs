//! The offer to set up Super+; by a desktop notification, made once: the first time the service
//! starts while the key is free. `serve` runs it as a process of its own (`offer-keys`), so the
//! service holds no bus connection and no thread for it.
//!
//! COSMIC's notification popup draws no buttons: a click on the card runs its first action. So the
//! card's first action is `default`, which opens the character viewer, where a line with real Set up
//! and Not now buttons asks. Only the buttons of daemons that draw them (`set-up`, `not-now`) and
//! the user's own dismissal answer.

use std::collections::HashMap;
use std::time::Duration;

use zbus::blocking::{Connection, Proxy, fdo::DBusProxy};
use zbus::zvariant::Value;

use crate::keys::{self, Setup, State};
use crate::{APP_ID, NAME, fl, log};

/// The verb `serve` starts this process with.
pub const COMMAND: &str = "offer-keys";
/// Set to anything to keep the offer away, both the notification and the viewer's line, for check
/// scripts.
pub const NO_OFFER: &str = "CHARACTERS_NO_KEYS_OFFER";

const DEFAULT: &str = "default";
const SET_UP: &str = "set-up";
const NOT_NOW: &str = "not-now";
/// The login session's notification daemon can start after the service.
const TRIES: u32 = 6;
const FIRST: Duration = Duration::from_secs(2);
const EVERY: Duration = Duration::from_secs(10);
/// `NotificationClosed` reason for a card the user dismissed.
const DISMISSED_BY_USER: u32 = 2;

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// What the user did with the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    SetUp,
    NotNow,
    /// Clicked the card itself.
    Open,
    /// The card went away without an answer.
    Unanswered,
}

/// What a click or a closing of the card means.
pub fn action_answer(action: &str) -> Answer {
    match action {
        SET_UP => Answer::SetUp,
        NOT_NOW => Answer::NotNow,
        DEFAULT => Answer::Open,
        _ => Answer::Unanswered,
    }
}

pub fn closed_answer(reason: u32) -> Answer {
    if reason == DISMISSED_BY_USER {
        Answer::NotNow
    } else {
        Answer::Unanswered
    }
}

/// Whether the notification may be posted: never posted or answered before, and the key is free.
pub fn due(setup: &Setup) -> bool {
    !setup.asked() && !setup.answered() && keys::state(setup) == Ok(State::Free)
}

/// Acts on the answer to a posted card. `open` shows the viewer; `tell` shows what became of
/// "Set up".
pub fn act(setup: &Setup, answer: Answer, open: impl FnOnce(), tell: impl FnOnce(String)) {
    // The answer may have been given in the viewer while the card was up.
    if setup.answered() {
        return;
    }
    match answer {
        Answer::SetUp => {
            setup.mark_answered();
            tell(set_up(setup));
        }
        Answer::NotNow => setup.mark_answered(),
        Answer::Open => open(),
        Answer::Unanswered => {}
    }
}

/// Sets the key up, and the words for what came of it.
fn set_up(setup: &Setup) -> String {
    let done = keys::install(setup, false).and_then(|_| keys::state(setup));
    match done {
        Ok(State::Ours) => fl!("keys-ours"),
        Ok(State::Taken(what)) => fl!("keys-used-by", what = what),
        Ok(State::Free) => fl!("keys-failed"),
        Err(e) => {
            log(&format!("keys offer: not set up: {e}"));
            fl!("keys-failed")
        }
    }
}

/// Starts the process that asks, when the question was never posted or answered. The key itself
/// is looked at there, so the service reads no shortcut file.
pub fn start() {
    if std::env::var_os(NO_OFFER).is_some() {
        return;
    }
    if Setup::from_env().is_ok_and(|s| !s.asked() && !s.answered()) {
        spawn(&[COMMAND]);
    }
}

/// Runs this program with `args`, without waiting for it.
fn spawn(args: &[&str]) {
    let started = std::env::current_exe().and_then(|exe| {
        std::process::Command::new(exe)
            .args(args)
            .stdin(std::process::Stdio::null())
            .spawn()
    });
    if let Err(e) = started {
        log(&format!("keys offer: could not start {args:?}: {e}"));
    }
}

/// The `offer-keys` process: posts the card when it is due and waits for the answer.
pub fn run() {
    crate::fl::init();
    let Ok(setup) = Setup::from_env() else {
        return;
    };
    std::thread::sleep(FIRST);
    for attempt in 1..=TRIES {
        if !due(&setup) {
            return;
        }
        match ask(&setup) {
            Ok(answer) => {
                act(
                    &setup,
                    answer,
                    || spawn(&["viewer"]),
                    |text| {
                        if let Err(e) = say(&text) {
                            log(&format!("keys offer: could not show the result: {e}"));
                        }
                    },
                );
                return;
            }
            Err(e) => log(&format!("keys offer: not shown: {}", word(&e))),
        }
        if attempt < TRIES {
            std::thread::sleep(EVERY);
        }
    }
}

/// Posts one card. Returns its id.
fn notify(
    proxy: &Proxy,
    summary: &str,
    body: &str,
    actions: &[&str],
    timeout: i32,
) -> zbus::Result<u32> {
    let hints: HashMap<&str, Value> = HashMap::new();
    proxy.call(
        "Notify",
        &(NAME, 0u32, APP_ID, summary, body, actions, hints, timeout),
    )
}

fn say(text: &str) -> zbus::Result<()> {
    let conn = Connection::session()?;
    let proxy = Proxy::new(&conn, SERVICE, PATH, SERVICE)?;
    notify(&proxy, text, "", &[], 10_000).map(drop)
}

/// Posts the question and waits until the person acts on it or it goes away. A card that expires
/// moves to the notification center, where its actions still arrive. The wait also ends when the
/// notification daemon goes, as at the end of the session.
fn ask(setup: &Setup) -> zbus::Result<Answer> {
    let conn = Connection::session()?;
    let proxy = Proxy::new(&conn, SERVICE, PATH, SERVICE)?;
    // Fails when no daemon is up yet, so nothing is counted as posted.
    let owner = DBusProxy::new(&conn)?.get_name_owner(SERVICE.try_into()?)?;
    // Subscribed before posting, so an instant answer is not missed.
    let signals = proxy.receive_all_signals()?;
    let changes = DBusProxy::new(&conn)?.receive_name_owner_changed_with_args(&[(0, SERVICE)])?;
    let (set_up, not_now) = (fl!("keys-set-up"), fl!("keys-not-now"));
    let actions = [DEFAULT, "", SET_UP, &set_up, NOT_NOW, &not_now];
    let (summary, body) = (fl!("keys-offer"), fl!("keys-offer-super"));
    let id = notify(&proxy, &summary, &body, &actions, -1)?;
    setup.mark_asked();
    log("keys offer: asked");
    std::thread::spawn(move || {
        let mut changes = changes;
        if changes.next().is_some() {
            std::process::exit(0);
        }
    });
    for signal in signals {
        let header = signal.header();
        if header.sender().map(|s| s.as_str()) != Some(owner.as_str()) {
            continue;
        }
        match header.member().map(|m| m.as_str()) {
            Some("ActionInvoked") => {
                let (of, action): (u32, String) = signal.body().deserialize()?;
                if of == id {
                    return Ok(action_answer(&action));
                }
            }
            Some("NotificationClosed") => {
                let (of, reason): (u32, u32) = signal.body().deserialize()?;
                if of == id {
                    return Ok(closed_answer(reason));
                }
            }
            _ => {}
        }
    }
    Ok(Answer::Unanswered)
}

/// A short word for the log. The error's own text can carry the bus address, which is a path.
fn word(e: &zbus::Error) -> String {
    match e {
        zbus::Error::InputOutput(io) => format!("io {:?}", io.kind()),
        zbus::Error::MethodError(name, _, _) => format!("method error {}", name.as_str()),
        _ => "no bus".into(),
    }
}

#[cfg(test)]
#[path = "keys_offer_tests.rs"]
mod tests;
