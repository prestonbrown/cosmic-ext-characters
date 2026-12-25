//! The skin tone choices, stored with cosmic-config so other apps can read the same default.

use cosmic::cosmic_config::{self, CosmicConfigEntry, cosmic_config_derive::CosmicConfigEntry};

pub const ID: &str = crate::APP_ID;

#[derive(Debug, Clone, PartialEq, Eq, Default, CosmicConfigEntry)]
#[version = 1]
pub struct Config {
    /// 0 is the plain yellow form, 1 to 5 light to dark.
    pub default_tone: u8,
    /// `emoji=tone` for each emoji with its own tone, such as `👋=5`. The emoji is the plain form.
    pub tone_overrides: Vec<String>,
    /// Picking only copies; otherwise it inserts into the app.
    pub copy_only: bool,
    /// Opens at the text cursor of apps that say where it is, instead of over their window.
    pub at_cursor: bool,
}

impl Config {
    /// The saved settings; the defaults when none were saved yet.
    pub fn load() -> Config {
        cosmic_config::Config::new(ID, Config::VERSION)
            .ok()
            .map(|c| match Config::get_entry(&c) {
                Ok(config) => config,
                Err((_errors, config)) => config,
            })
            .unwrap_or_default()
    }

    /// Saves every setting.
    #[cfg(test)]
    pub fn save(&self) {
        let handler = cosmic_config::Config::new(ID, Config::VERSION).unwrap();
        self.write_entry(&handler).unwrap();
    }

    /// Makes one change to what is saved by now, and saves only what that changed: the popup and the
    /// viewer are two processes that both do this.
    pub fn change(&mut self, change: impl FnOnce(&mut Config)) {
        *self = Config::load();
        let mut stored = self.clone();
        change(self);
        if let Err(e) = stored.save_as(self.clone()) {
            crate::log(&format!("could not save the settings: {e}"));
        }
    }

    /// Writes the entries of `new` that differ from these.
    fn save_as(&mut self, new: Config) -> Result<(), cosmic_config::Error> {
        let handler = cosmic_config::Config::new(ID, Config::VERSION)?;
        let Config {
            default_tone,
            tone_overrides,
            copy_only,
            at_cursor,
        } = new;
        self.set_default_tone(&handler, default_tone)?;
        self.set_tone_overrides(&handler, tone_overrides)?;
        self.set_copy_only(&handler, copy_only)?;
        self.set_at_cursor(&handler, at_cursor)?;
        Ok(())
    }

    /// The tone for the plain emoji `text`: its own if it has one, else the default.
    pub fn tone_for(&self, text: &str) -> u8 {
        self.override_for(text).unwrap_or(self.default_tone).min(5)
    }

    pub fn override_for(&self, text: &str) -> Option<u8> {
        self.tone_overrides.iter().find_map(|o| {
            let (e, t) = o.rsplit_once('=')?;
            (e == text).then(|| t.parse().ok()).flatten()
        })
    }

    pub fn set_override(&mut self, text: &str, tone: u8) {
        self.clear_override(text);
        self.tone_overrides.push(format!("{text}={}", tone.min(5)));
    }

    pub fn clear_override(&mut self, text: &str) {
        self.tone_overrides
            .retain(|o| o.rsplit_once('=').is_none_or(|(e, _)| e != text));
    }
}

/// The settings, picks and favorites are files that all tests share; those that write them take
/// turns.
#[cfg(test)]
pub fn files_turn() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_saves_only_what_it_changed_whatever_else_is_saved_meanwhile() {
        let _turn = files_turn();
        Config::default().save();
        Config::default().change(|c| {
            // The other process, between this one's reading and writing.
            Config::default().change(|other| other.at_cursor = true);
            c.default_tone = 3;
        });
        let saved = Config::load();
        assert!(saved.at_cursor);
        assert_eq!(saved.default_tone, 3);
        Config::default().save();
    }

    #[test]
    fn a_damaged_entry_costs_only_itself() {
        let _turn = files_turn();
        Config {
            default_tone: 2,
            at_cursor: true,
            ..Config::default()
        }
        .save();
        let folder = std::path::PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").unwrap());
        let file = |key: &str| folder.join(format!("cosmic/{ID}/v1/{key}"));
        std::fs::write(file("tone_overrides"), "[\"half").unwrap();
        std::fs::write(file("at_cursor"), "maybe").unwrap();
        let read = Config::load();
        assert_eq!(read.default_tone, 2);
        assert!(!read.at_cursor, "off, as for a new user");
        Config::default().change(|c| c.copy_only = true);
        assert!(Config::load().copy_only);
        let kept = std::fs::read_to_string(file("tone_overrides")).unwrap();
        assert_eq!(kept, "[\"half", "not replaced by an empty list");
        Config::default().save();
    }

    #[test]
    fn a_new_user_inserts_and_opens_over_the_window() {
        assert!(!Config::default().copy_only);
        assert!(!Config::default().at_cursor, "off until it is chosen");
    }

    #[test]
    fn the_default_applies_until_an_emoji_has_its_own() {
        let mut c = Config {
            default_tone: 3,
            ..Config::default()
        };
        assert_eq!(c.tone_for("👋"), 3);
        c.set_override("👋", 5);
        assert_eq!(c.tone_for("👋"), 5);
        assert_eq!(c.tone_for("👍"), 3, "other emoji keep the default");
    }

    #[test]
    fn an_own_tone_of_zero_beats_a_darker_default() {
        let mut c = Config {
            default_tone: 4,
            ..Config::default()
        };
        c.set_override("👋", 0);
        assert_eq!(c.tone_for("👋"), 0);
    }

    #[test]
    fn setting_an_override_twice_keeps_one_entry() {
        let mut c = Config::default();
        c.set_override("👋", 2);
        c.set_override("👋", 4);
        assert_eq!(c.tone_overrides, vec!["👋=4".to_string()]);
    }

    #[test]
    fn clearing_removes_only_that_emoji() {
        let mut c = Config::default();
        c.set_override("👋", 2);
        c.set_override("👍", 3);
        c.clear_override("👋");
        assert_eq!(c.override_for("👋"), None);
        assert_eq!(c.override_for("👍"), Some(3));
    }

    #[test]
    fn a_damaged_entry_is_ignored() {
        let c = Config {
            tone_overrides: vec!["👋=dark".into(), "nonsense".into()],
            ..Config::default()
        };
        assert_eq!(c.tone_for("👋"), 0);
    }

    #[test]
    fn a_saved_tone_past_the_last_is_capped() {
        let c = Config {
            default_tone: 9,
            ..Config::default()
        };
        assert_eq!(c.tone_for("👋"), 5);
    }
}
