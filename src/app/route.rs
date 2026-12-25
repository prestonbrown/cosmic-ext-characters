//! How a picked character reaches the app below: as input method text, or else the clipboard.
//! Never as key presses: cosmic-comp puts the text of an injected key on keycodes counted up from
//! Escape's, and Chromium-type and X11 programs go by the keycode, so they take Escape, digits,
//! Backspace and Tab for the character.

use std::time::{Duration, Instant};

use text_insert::{Outcome, Report};

use super::through_dictation;
use crate::focus::{self, Lookup};
use crate::log;

/// How one delivery ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    /// The character did not verifiably arrive: it is to be copied.
    pub copy: bool,
    /// The text field holds a password or the like: the pick is not to be remembered.
    pub sensitive: bool,
}

const COPY: Delivery = Delivery {
    copy: true,
    sensitive: false,
};

/// What the input method's answer means.
pub fn after_insert(report: Report) -> Delivery {
    Delivery {
        copy: report.outcome != Outcome::Inserted,
        sensitive: report.sensitive,
    }
}

/// Sends `text` to the window `target` names, never to another one, once the popup is closed.
pub async fn run(text: String, target: Lookup) -> Delivery {
    if target == Lookup::NoWindow {
        return into_layer_surface(text).await;
    }
    if !focus_is_back(target.clone(), focus::POPUP_SENT).await {
        log("the window under the popup did not take the focus back");
        return COPY;
    }
    after_insert(by_input_method(text, move || focus::is_focused(&target)).await)
}

/// Sends `text` through an input method, ours or Prattle's, to the field that answers, while
/// `may_send` allows it.
async fn by_input_method(text: String, may_send: impl Fn() -> bool + Send + 'static) -> Report {
    let started = Instant::now();
    let report = tokio::task::spawn_blocking(move || {
        let report = text_insert::insert(&text, &may_send);
        through_dictation::retry(report, &text, &may_send)
    })
    .await
    .unwrap_or_else(|e| Outcome::Unknown(e.to_string()).into());
    log(&format!(
        "input method: {report:?} in {:.1} ms",
        started.elapsed().as_secs_f64() * 1000.0
    ));
    report
}

/// The popup opened while no window had the focus: a launcher may have had the keyboard, or
/// nothing. Only a text field that answers shows that something is there.
async fn into_layer_surface(text: String) -> Delivery {
    // A window that takes the focus as the popup closes is named by then.
    tokio::time::sleep(focus::REPORTED).await;
    if !focus::has_no_window() {
        return COPY;
    }
    after_insert(by_input_method(text, focus::has_no_window).await)
}

async fn focus_is_back(target: Lookup, settle: Duration) -> bool {
    tokio::task::spawn_blocking(move || focus::wait_for_window(&target, settle))
        .await
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use text_insert::Why;

    use super::*;

    #[test]
    fn what_no_input_method_took_is_copied_and_goes_no_other_way() {
        for outcome in [
            Outcome::Unknown("gone".into()),
            Outcome::NotInserted(Why::NoProtocol),
            Outcome::NotInserted(Why::Unavailable),
            Outcome::NotInserted(Why::NoTextField),
            Outcome::NotInserted(Why::Failed("x".into())),
            Outcome::NotInserted(Why::OtherWindow),
        ] {
            assert_eq!(after_insert(outcome.into()), COPY);
        }
    }

    #[test]
    fn inserted_text_is_not_copied_and_a_password_field_is_passed_on() {
        for sensitive in [true, false] {
            let report = Report {
                outcome: Outcome::Inserted,
                sensitive,
            };
            let d = after_insert(report);
            assert_eq!((d.copy, d.sensitive), (false, sensitive));
        }
    }
}
