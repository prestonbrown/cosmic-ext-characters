//! Tells the app moving its text cursor by itself, or by a click in it, from the changes that
//! follow the panel's own doing.

use std::time::{Duration, Instant};

/// Changes this soon after the panel opened, or after the first one an insertion made, belong to
/// it: apps report a new text, selection and place in several steps.
const SETTLE: Duration = Duration::from_millis(200);
/// How long an app may take to show an inserted character. A busy one comes late.
const EXPECTED: Duration = Duration::from_secs(1);

/// What the app last said about its cursor, as `T`, and which changes to it are ours.
pub struct Moves<T> {
    seen: T,
    quiet_until: Instant,
    /// An insertion has not shown yet; its change may come until then.
    expected_until: Option<Instant>,
}

impl<T: PartialEq + Clone> Moves<T> {
    pub fn new(seen: T, now: Instant) -> Moves<T> {
        Moves {
            seen,
            quiet_until: now + SETTLE,
            expected_until: None,
        }
    }

    pub fn inserted(&mut self, now: Instant) {
        self.quiet_until = now + SETTLE;
        self.expected_until = Some(now + EXPECTED);
    }

    /// Whether `state` shows that the cursor moved for a reason that is not ours.
    pub fn moved(&mut self, state: &T, now: Instant) -> bool {
        if *state == self.seen {
            return false;
        }
        self.seen = state.clone();
        if self.expected_until.take().is_some_and(|end| now < end) {
            self.quiet_until = now + SETTLE;
        }
        now >= self.quiet_until
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_change_counts_once_the_opening_has_settled() {
        let t = Instant::now();
        let mut m = Moves::new(1, t);
        assert!(!m.moved(&2, t + ms(199)), "still the opening");
        assert!(!m.moved(&2, t + ms(5000)), "nothing changed since");
        assert!(m.moved(&3, t + ms(5001)));
    }

    #[test]
    fn what_an_insertion_changes_is_not_a_move_even_when_it_comes_late() {
        let t = Instant::now();
        let mut m = Moves::new(1, t);
        m.inserted(t + ms(1000));
        assert!(!m.moved(&2, t + ms(1900)), "the slow app shows it");
        assert!(!m.moved(&3, t + ms(2099)), "and the rest of it");
        assert!(m.moved(&4, t + ms(2100)), "a click after that");
    }

    #[test]
    fn only_the_first_late_change_is_the_insertions() {
        let t = Instant::now();
        let mut m = Moves::new(1, t);
        m.inserted(t);
        assert!(!m.moved(&2, t + ms(20)));
        assert!(m.moved(&3, t + ms(500)));
        let mut m = Moves::new(1, t);
        m.inserted(t);
        assert!(m.moved(&2, t + ms(1000)), "nothing showed in time");
    }
}
