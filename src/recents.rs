//! What the user picks, how often and how recently. Stored as tab-separated `emoji, count,
//! last-picked epoch seconds` lines, keyed by the plain emoji so a changed skin tone updates them.
//!
//! The ranking is Sextant's: a pick's weight halves every two weeks, with diminishing returns.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

const HALF_LIFE_SECS: f64 = 14.0 * 86_400.0;

/// How many emoji "Frequently used" shows: two rows.
pub const SHOWN: usize = 16;

#[derive(Debug, Default)]
pub struct Recents {
    picks: HashMap<String, (u32, u64)>,
    path: Option<PathBuf>,
}

impl Recents {
    pub fn load(path: PathBuf) -> Recents {
        let mut picks = HashMap::new();
        match std::fs::read(&path) {
            Ok(bytes) => {
                // Lines that are not valid UTF-8 or not three fields are skipped; the rest stay.
                for line in bytes.split(|&b| b == b'\n') {
                    let Ok(line) = std::str::from_utf8(line) else {
                        continue;
                    };
                    let mut f = line.split('\t');
                    if let (Some(k), Some(c), Some(t)) = (f.next(), f.next(), f.next())
                        && let (Ok(c), Ok(t)) = (c.parse(), t.parse())
                    {
                        picks.insert(k.to_string(), (c, t));
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                // The file exists but cannot be read: never overwrite what was not seen.
                crate::log(&format!("could not read the picks, not saving: {e}"));
                return Recents { picks, path: None };
            }
        }
        Recents {
            picks,
            path: Some(path),
        }
    }

    /// `$XDG_STATE_HOME/cosmic-ext-characters/picks.tsv`.
    pub fn default_path() -> PathBuf {
        let state = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state")
            });
        state.join("cosmic-ext-characters/picks.tsv")
    }

    fn weight(count: u32, last: u64, now: u64) -> f64 {
        let age = now.saturating_sub(last) as f64;
        f64::from(count) * 0.5f64.powf(age / HALF_LIFE_SECS)
    }

    /// The `n` best-ranked emoji, best first; ties go to the more recent pick.
    pub fn ranked(&self, n: usize, now: u64) -> Vec<&str> {
        let mut all: Vec<(&str, f64, u64)> = self
            .picks
            .iter()
            .map(|(k, &(c, t))| (k.as_str(), Self::weight(c, t, now), t))
            .collect();
        all.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.2.cmp(&a.2)).then(a.0.cmp(b.0)));
        all.into_iter().take(n).map(|(k, ..)| k).collect()
    }

    /// The `n` picks made last, latest first.
    pub fn latest(&self, n: usize) -> Vec<&str> {
        let mut all: Vec<(&str, u64)> = self
            .picks
            .iter()
            .map(|(k, &(_, t))| (k.as_str(), t))
            .collect();
        all.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        all.into_iter().take(n).map(|(k, _)| k).collect()
    }

    /// Counts a pick on top of what the file holds now: the popup and the viewer both write it.
    pub fn record(&mut self, emoji: &str, now: u64) {
        let _lock = self.path.as_deref().and_then(lock);
        if let Some(path) = self.path.take() {
            *self = Recents::load(path);
        }
        let e = self.picks.entry(emoji.to_string()).or_insert((0, now));
        e.0 = e.0.saturating_add(1);
        e.1 = now;
        self.save();
    }

    /// Writes through a temporary file, so a crash never leaves half a list.
    fn save(&self) {
        let Some(path) = &self.path else { return };
        let mut out = String::new();
        let mut keys: Vec<_> = self.picks.iter().collect();
        keys.sort();
        for (k, (c, t)) in keys {
            if !k.contains(['\t', '\n']) {
                out.push_str(&format!("{k}\t{c}\t{t}\n"));
            }
        }
        if let Err(e) = write_atomic(path, &out) {
            crate::log(&format!("could not save the picks: {e}"));
        }
    }
}

/// The characters marked as favorites in the viewer, one per line, oldest first.
#[derive(Debug, Default)]
pub struct Favorites {
    chars: Vec<String>,
    path: Option<PathBuf>,
}

impl Favorites {
    pub fn load(path: PathBuf) -> Favorites {
        let chars = match std::fs::read(&path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes)
                .lines()
                .filter(|l| !l.is_empty() && !l.contains(char::REPLACEMENT_CHARACTER))
                .map(str::to_owned)
                .collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                crate::log(&format!("could not read the favorites, not saving: {e}"));
                return Favorites::default();
            }
        };
        Favorites {
            chars,
            path: Some(path),
        }
    }

    /// `favorites.txt` beside the picks.
    pub fn default_path() -> PathBuf {
        Recents::default_path().with_file_name("favorites.txt")
    }

    pub fn all(&self) -> impl Iterator<Item = &str> {
        self.chars.iter().map(String::as_str)
    }

    pub fn contains(&self, c: &str) -> bool {
        self.chars.iter().any(|f| f == c)
    }

    /// Adds `c` to what the file holds now, or takes it out when it is there, and saves.
    pub fn toggle(&mut self, c: &str) {
        let _lock = self.path.as_deref().and_then(lock);
        if let Some(path) = self.path.take() {
            *self = Favorites::load(path);
        }
        if self.contains(c) {
            self.chars.retain(|f| f != c);
        } else {
            self.chars.push(c.to_owned());
        }
        let Some(path) = &self.path else { return };
        let out: String = self.chars.iter().map(|c| format!("{c}\n")).collect();
        if let Err(e) = write_atomic(path, &out) {
            crate::log(&format!("could not save the favorites: {e}"));
        }
    }
}

/// Holds other writers of `path` off, in this process and others, until the file is dropped. None
/// when there can be no lock; the write then goes ahead without one.
fn lock(path: &Path) -> Option<std::fs::File> {
    std::fs::create_dir_all(path.parent()?).ok()?;
    let file = std::fs::File::create(path.with_extension("lock")).ok()?;
    file.lock().ok()?;
    Some(file)
}

fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut file = std::fs::File::create(&tmp)?;
    std::io::Write::write_all(&mut file, text.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400;
    const NOW: u64 = 1_797_566_400;

    fn memory() -> Recents {
        Recents::default()
    }

    #[test]
    fn nothing_picked_ranks_nothing() {
        assert!(memory().ranked(16, NOW).is_empty());
    }

    #[test]
    fn more_picks_rank_first() {
        let mut r = memory();
        r.record("😀", NOW);
        r.record("👍", NOW);
        r.record("👍", NOW);
        assert_eq!(r.ranked(16, NOW), vec!["👍", "😀"]);
    }

    #[test]
    fn an_old_habit_gives_way_to_a_new_one() {
        let mut r = memory();
        for _ in 0..4 {
            r.record("😀", NOW - 60 * DAY);
        }
        for _ in 0..2 {
            r.record("🎉", NOW);
        }
        // 4 picks 60 days ago weigh 4 * 0.5^(60/14) = 0.2; two picks today weigh 2.
        assert_eq!(r.ranked(2, NOW), vec!["🎉", "😀"]);
    }

    #[test]
    fn the_list_is_cut_to_the_asked_length() {
        let mut r = memory();
        for e in ["a", "b", "c"] {
            r.record(e, NOW);
        }
        assert_eq!(r.ranked(2, NOW).len(), 2);
    }

    #[test]
    fn equal_weights_put_the_latest_pick_first() {
        let mut r = memory();
        r.record("😀", NOW - 10);
        r.record("👍", NOW);
        // Same count; the older one has decayed a hair, and the order is the same on a tie of time too.
        assert_eq!(r.ranked(2, NOW), vec!["👍", "😀"]);
    }

    #[test]
    fn picks_survive_a_reload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state/picks.tsv");
        let mut r = Recents::load(path.clone());
        r.record("🎉", NOW);
        r.record("🎉", NOW);
        r.record("😀", NOW);
        let again = Recents::load(path.clone());
        assert_eq!(again.ranked(5, NOW), vec!["🎉", "😀"]);
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            "🎉\t2\t1797566400\n😀\t1\t1797566400\n"
        );
    }

    #[test]
    fn the_latest_picks_come_first_whatever_their_count() {
        let mut r = memory();
        for _ in 0..5 {
            r.record("a", NOW - 100);
        }
        r.record("b", NOW);
        r.record("c", NOW - 50);
        assert_eq!(r.latest(2), vec!["b", "c"]);
    }

    #[test]
    fn a_favorite_is_kept_across_a_reload_until_toggled_off() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state/favorites.txt");
        let mut f = Favorites::load(path.clone());
        f.toggle("→");
        f.toggle("€");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "→\n€\n");
        let mut again = Favorites::load(path.clone());
        assert!(again.contains("→"));
        again.toggle("→");
        assert_eq!(Favorites::load(path).all().collect::<Vec<_>>(), ["€"]);
    }

    #[test]
    fn picks_recorded_at_the_same_time_are_all_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state/picks.tsv");
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    for _ in 0..25 {
                        Recents::load(path.clone()).record("🎉", NOW);
                    }
                });
            }
        });
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "🎉\t200\t1797566400\n"
        );
    }

    #[test]
    fn favorites_toggled_by_two_viewers_are_all_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("favorites.txt");
        let mut a = Favorites::load(path.clone());
        let mut b = Favorites::load(path.clone());
        a.toggle("→");
        b.toggle("€");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "→\n€\n");
    }

    #[test]
    fn a_favorite_listed_twice_goes_away_in_one_toggle() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("favorites.txt");
        std::fs::write(&path, "→\n€\n→\n").unwrap();
        Favorites::load(path.clone()).toggle("→");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "€\n");
    }

    #[test]
    fn a_damaged_line_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("picks.tsv");
        std::fs::write(&path, "🎉\t2\t100\nbroken\n😀\tmany\t5\n").unwrap();
        assert_eq!(Recents::load(path).ranked(5, 100), vec!["🎉"]);
    }

    #[test]
    fn a_line_with_a_bad_byte_costs_only_that_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("picks.tsv");
        let mut bytes = "👍\t40\t100\n🙏\t30\t100\n".as_bytes().to_vec();
        bytes.extend_from_slice(b"\xFF\xFE\t1\t100\n");
        bytes.extend_from_slice("😀\t5\t100\n".as_bytes());
        std::fs::write(&path, bytes).unwrap();
        let mut r = Recents::load(path.clone());
        assert_eq!(r.ranked(5, 100), vec!["👍", "🙏", "😀"]);
        r.record("🎉", 100);
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            "🎉\t1\t100\n👍\t40\t100\n😀\t5\t100\n🙏\t30\t100\n"
        );
    }

    #[test]
    fn an_unreadable_file_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("picks.tsv");
        // A link to itself fails to read for every user, root included.
        std::os::unix::fs::symlink(&path, &path).unwrap();
        let mut r = Recents::load(path.clone());
        r.record("😀", 100);
        assert!(std::fs::symlink_metadata(path).unwrap().is_symlink());
    }
}
