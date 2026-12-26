use std::fs;
use std::path::Path;

use cosmic::app::Core;
use cosmic_shortcuts::Paths;

use super::*;
use crate::viewer::app::Message;

const THEIRS: &str =
    "{\n    (modifiers: [Super], key: \"semicolon\"): Spawn(\"their-picker\"),\n}\n";

fn setup(dir: &Path) -> Setup {
    Setup {
        paths: Paths {
            user: dir.join("config/v1"),
            system: vec![dir.join("data/v1")],
        },
        receipt: dir.join("state/receipt"),
        program: keys::BINARY.into(),
    }
}

fn viewer(dir: &Path) -> Viewer {
    let (menus, _) = crate::menus::Menus::new::<Message>("viewer-menu");
    let mut v = Viewer::new(Core::default(), String::new(), menus);
    v.find_key(Some(setup(dir)), true);
    v
}

fn take_the_key(dir: &Path) {
    fs::create_dir_all(dir.join("config/v1")).unwrap();
    fs::write(dir.join("config/v1/custom"), THEIRS).unwrap();
}

fn custom(dir: &Path) -> String {
    fs::read_to_string(dir.join("config/v1/custom")).unwrap_or_default()
}

fn state(v: &Viewer) -> Option<&State> {
    v.key.as_ref().and_then(|k| k.state.as_ref())
}

#[test]
fn the_line_shows_while_the_key_is_free_and_set_up_ends_it() {
    let d = tempfile::tempdir().unwrap();
    let mut v = viewer(d.path());
    assert!(v.offers_key());
    v.change_key(KeyMessage::SetUp);
    assert_eq!(state(&v), Some(&State::Ours));
    assert!(!v.offers_key());
}

#[test]
fn not_now_ends_the_line_for_good_and_binds_nothing() {
    let d = tempfile::tempdir().unwrap();
    let mut v = viewer(d.path());
    v.change_key(KeyMessage::NotNow);
    assert!(!v.offers_key());
    assert!(!viewer(d.path()).offers_key(), "also in the next window");
    assert_eq!(custom(d.path()), "");
}

#[test]
fn a_taken_key_is_named_and_only_replace_takes_it() {
    let d = tempfile::tempdir().unwrap();
    take_the_key(d.path());
    let mut v = viewer(d.path());
    assert!(v.offers_key());
    assert_eq!(state(&v), Some(&State::Taken("their-picker".into())));
    v.change_key(KeyMessage::SetUp);
    assert_eq!(custom(d.path()), THEIRS);
    v.change_key(KeyMessage::Switch(true));
    assert_eq!(custom(d.path()), THEIRS);
    v.change_key(KeyMessage::Replace);
    assert_eq!(state(&v), Some(&State::Ours));
    v.change_key(KeyMessage::Switch(false));
    assert_eq!(custom(d.path()), THEIRS, "what had the key has it again");
}

#[test]
fn the_switch_sets_and_unsets_the_key_and_off_is_not_asked_about_again() {
    let d = tempfile::tempdir().unwrap();
    let mut v = viewer(d.path());
    v.change_key(KeyMessage::Switch(true));
    assert_eq!(state(&v), Some(&State::Ours));
    v.change_key(KeyMessage::Switch(false));
    assert_eq!(state(&v), Some(&State::Free));
    assert!(!v.offers_key());
}

#[test]
fn a_change_made_elsewhere_shows_after_a_refresh() {
    let d = tempfile::tempdir().unwrap();
    let mut v = viewer(d.path());
    keys::install(&setup(d.path()), false).unwrap();
    assert!(v.offers_key());
    v.refresh_key();
    assert_eq!(state(&v), Some(&State::Ours));
    assert!(!v.offers_key());
}

#[test]
fn a_change_that_cannot_be_made_is_said() {
    let d = tempfile::tempdir().unwrap();
    let mut v = viewer(d.path());
    fs::create_dir_all(d.path().join("state")).unwrap();
    fs::write(d.path().join("state/receipt"), "not a record").unwrap();
    v.change_key(KeyMessage::SetUp);
    assert!(v.key.as_ref().unwrap().failed);
    assert_eq!(state(&v), Some(&State::Free));
}

#[test]
fn the_grid_gives_the_line_its_height_and_takes_it_back() {
    let d = tempfile::tempdir().unwrap();
    let (menus, _) = crate::menus::Menus::new::<Message>("viewer-menu");
    let mut v = Viewer::new(Core::default(), String::new(), menus);
    let without = v.view_height();
    v.find_key(Some(setup(d.path())), true);
    assert_eq!(v.view_height(), without - 48);
    v.change_key(KeyMessage::NotNow);
    assert_eq!(v.view_height(), without);
}

#[test]
fn without_the_line_the_switch_still_shows_the_key() {
    let d = tempfile::tempdir().unwrap();
    let mut v = viewer(d.path());
    v.find_key(Some(setup(d.path())), false);
    assert!(!v.offers_key());
    assert_eq!(state(&v), Some(&State::Free));
}
