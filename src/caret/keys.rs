//! Keys from the input method's keyboard grab, as iced events. The grab hands over raw key codes
//! and a keymap, and it never repeats a key: the client does both.

use std::os::fd::OwnedFd;
use std::time::{Duration, Instant};

use cosmic::iced::keyboard::{self, Key, Modifiers, key};
use cosmic::iced::platform_specific::shell::keymap::{keysym_location, keysym_to_key};
use xkbcommon::xkb;

/// Wayland key codes are evdev's; xkb counts from 8.
const EVDEV_OFFSET: u32 = 8;

pub struct Keyboard {
    context: xkb::Context,
    state: Option<xkb::State>,
    repeat: Repeat,
    /// The keys that went down since the grab began and are still down.
    down: Vec<u32>,
}

impl Keyboard {
    pub fn new() -> Keyboard {
        Keyboard {
            context: xkb::Context::new(xkb::CONTEXT_NO_FLAGS),
            state: None,
            repeat: Repeat::default(),
            down: Vec::new(),
        }
    }

    pub fn set_keymap(&mut self, fd: OwnedFd, size: u32) {
        // SAFETY: the compositor's keymap file, mapped privately and read once.
        let keymap = unsafe {
            xkb::Keymap::new_from_fd(
                &self.context,
                fd,
                size as usize,
                xkb::KEYMAP_FORMAT_TEXT_V1,
                xkb::KEYMAP_COMPILE_NO_FLAGS,
            )
        };
        self.repeat.held = None;
        self.state = keymap.ok().flatten().map(|k| xkb::State::new(&k));
    }

    pub fn set_modifiers(&mut self, depressed: u32, latched: u32, locked: u32, group: u32) {
        if let Some(state) = &mut self.state {
            state.update_mask(depressed, latched, locked, 0, 0, group);
        }
    }

    pub fn set_repeat(&mut self, rate: i32, delay: i32) {
        self.repeat.set(rate, delay);
    }

    pub fn modifiers(&self) -> Modifiers {
        let mut mods = Modifiers::empty();
        let Some(state) = &self.state else {
            return mods;
        };
        for (name, flag) in [
            (xkb::MOD_NAME_SHIFT, Modifiers::SHIFT),
            (xkb::MOD_NAME_CTRL, Modifiers::CTRL),
            (xkb::MOD_NAME_ALT, Modifiers::ALT),
            (xkb::MOD_NAME_LOGO, Modifiers::LOGO),
        ] {
            mods.set(
                flag,
                state.mod_name_is_active(name, xkb::STATE_MODS_EFFECTIVE),
            );
        }
        mods
    }

    /// The event for evdev `code` going down, and the start of its repeat.
    pub fn press(&mut self, code: u32, now: Instant) -> Option<keyboard::Event> {
        if !self.down.contains(&code) {
            self.down.push(code);
        }
        let repeats = self
            .state
            .as_ref()?
            .get_keymap()
            .key_repeats((code + EVDEV_OFFSET).into());
        self.repeat.press(code, repeats, now);
        self.event(code, false)
    }

    /// Takes note of a key that went up, and says whether its press came before the grab: then
    /// the app has it and still waits for the release.
    pub fn release(&mut self, code: u32) -> bool {
        self.repeat.release(code);
        let known = self.down.len();
        self.down.retain(|&c| c != code);
        self.down.len() == known
    }

    /// When the held key repeats next.
    pub fn next_repeat(&self) -> Option<Instant> {
        self.repeat.held.map(|(_, at)| at)
    }

    /// The held key's repeat, once its time has come.
    pub fn repeat(&mut self, now: Instant) -> Option<keyboard::Event> {
        let code = self.repeat.due(now)?;
        self.event(code, true)
    }

    fn event(&self, code: u32, repeat: bool) -> Option<keyboard::Event> {
        let state = self.state.as_ref()?;
        let keycode = (code + EVDEV_OFFSET).into();
        let sym = state.key_get_one_sym(keycode);
        let key = match keysym_to_key(sym.raw()) {
            Key::Unidentified => match xkb::keysym_to_utf32(sym) {
                0 => Key::Unidentified,
                c => char::from_u32(c)
                    .map_or(Key::Unidentified, |c| Key::Character(c.to_string().into())),
            },
            named => named,
        };
        let text = state.key_get_utf8(keycode);
        let text = (!text.is_empty()).then(|| text.into());
        Some(keyboard::Event::KeyPressed {
            modified_key: key.clone(),
            key,
            physical_key: key::Physical::Unidentified(key::NativeCode::Xkb(code + EVDEV_OFFSET)),
            location: keysym_location(sym.raw()),
            modifiers: self.modifiers(),
            text,
            repeat,
        })
    }
}

/// Which key is held and when it repeats.
#[derive(Default)]
struct Repeat {
    delay: Duration,
    /// Zero when the user turned repeating off.
    every: Duration,
    held: Option<(u32, Instant)>,
}

impl Repeat {
    fn set(&mut self, rate: i32, delay: i32) {
        self.every = match u32::try_from(rate) {
            Ok(rate @ 1..) => Duration::from_secs(1) / rate,
            _ => Duration::ZERO,
        };
        self.delay = Duration::from_millis(delay.max(0) as u64);
    }

    fn press(&mut self, code: u32, repeats: bool, now: Instant) {
        // A modifier going down leaves the held key repeating.
        if repeats && !self.every.is_zero() {
            self.held = Some((code, now + self.delay));
        }
    }

    fn release(&mut self, code: u32) {
        if self.held.is_some_and(|(held, _)| held == code) {
            self.held = None;
        }
    }

    /// A late caller gets one repeat, not the ones it missed.
    fn due(&mut self, now: Instant) -> Option<u32> {
        let (code, at) = self.held?;
        if now < at {
            return None;
        }
        self.held = Some((code, now + self.every));
        Some(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_held_key_repeats_after_the_delay_and_then_at_the_rate() {
        let t = Instant::now();
        let mut r = Repeat::default();
        r.set(25, 600);
        r.press(30, true, t);
        assert_eq!(r.due(t + ms(599)), None);
        assert_eq!(r.due(t + ms(600)), Some(30));
        assert_eq!(r.due(t + ms(639)), None);
        assert_eq!(r.due(t + ms(640)), Some(30));
        r.release(31);
        assert_eq!(
            r.due(t + ms(680)),
            Some(30),
            "another key's release changes nothing"
        );
        r.release(30);
        assert_eq!(r.due(t + ms(900)), None);
    }

    #[test]
    fn only_a_key_that_was_down_before_the_grab_is_owed_to_the_app() {
        let t = Instant::now();
        let mut k = Keyboard::new();
        assert!(k.release(125), "Super, pressed for the shortcut");
        k.press(30, t);
        k.press(48, t);
        assert!(!k.release(30));
        assert!(!k.release(48));
        assert!(k.release(30), "let go twice: the second is not ours");
    }

    #[test]
    fn a_late_look_gives_one_repeat() {
        let t = Instant::now();
        let mut r = Repeat::default();
        r.set(25, 600);
        r.press(30, true, t);
        assert_eq!(r.due(t + ms(2000)), Some(30));
        assert_eq!(r.due(t + ms(2001)), None);
    }

    #[test]
    fn nothing_repeats_when_the_rate_is_zero_or_the_key_does_not_repeat() {
        let t = Instant::now();
        let mut r = Repeat::default();
        r.set(0, 600);
        r.press(30, true, t);
        assert_eq!(r.due(t + ms(5000)), None);
        r.set(25, 600);
        r.press(42, false, t);
        assert_eq!(r.due(t + ms(5000)), None);
    }
}
