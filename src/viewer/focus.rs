//! Putting the keyboard on the drawer's first button.

use cosmic::iced::Rectangle;
use cosmic::iced::advanced::widget::Operation;
use cosmic::iced::advanced::widget::operation::{Focusable, Outcome, then};
use cosmic::widget::Id;

/// Focuses the control that comes just before the container `marker`. Around the drawer's page,
/// that is the drawer's Close button, whose own id the toolkit keeps to itself.
pub fn focus_before<T: Send + 'static>(marker: Id) -> impl Operation<T> {
    struct Find {
        marker: Id,
        seen: usize,
        at: Option<usize>,
    }

    impl Operation<usize> for Find {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<usize>)) {
            operate(self);
        }

        fn container(&mut self, id: Option<&Id>, _: Rectangle) {
            if id == Some(&self.marker) {
                self.at = self.seen.checked_sub(1);
            }
        }

        fn focusable(&mut self, _: Option<&Id>, _: Rectangle, _: &mut dyn Focusable) {
            self.seen += 1;
        }

        fn finish(&self) -> Outcome<usize> {
            self.at.map_or(Outcome::None, Outcome::Some)
        }
    }

    struct Give {
        at: usize,
        seen: usize,
    }

    impl<T> Operation<T> for Give {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
            operate(self);
        }

        fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
            if self.seen == self.at {
                state.focus();
            } else {
                state.unfocus();
            }
            self.seen += 1;
        }
    }

    let find = Find {
        marker,
        seen: 0,
        at: None,
    };
    then(find, |at| Give { at, seen: 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Control(bool);

    impl Focusable for Control {
        fn is_focused(&self) -> bool {
            self.0
        }
        fn focus(&mut self) {
            self.0 = true;
        }
        fn unfocus(&mut self) {
            self.0 = false;
        }
    }

    /// Runs `op` over a search field, a header button, the drawer's Close button, the marked page
    /// and a button on it.
    fn walk<T>(op: &mut dyn Operation<T>, controls: &mut [Control; 4], marker: &Id) {
        for (i, control) in controls.iter_mut().enumerate() {
            if i == 3 {
                op.container(Some(marker), Rectangle::default());
            }
            op.focusable(None, Rectangle::default(), control);
        }
    }

    #[test]
    fn the_control_just_before_the_marker_gets_the_keyboard_and_no_other_keeps_it() {
        let marker = Id::new("page");
        let mut controls: [Control; 4] = Default::default();
        controls[0].focus();
        let mut op: Box<dyn Operation<()>> = Box::new(focus_before(marker.clone()));
        loop {
            walk(op.as_mut(), &mut controls, &marker);
            match op.finish() {
                Outcome::Chain(next) => op = next,
                _ => break,
            }
        }
        assert_eq!(controls.map(|c| c.0), [false, false, true, false]);
    }
}
