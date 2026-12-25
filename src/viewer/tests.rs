use super::*;
use cosmic::iced::keyboard::key::Named;

fn viewer() -> Viewer {
    let core = Core::default();
    let (menus, _) = crate::menus::Menus::new::<Message>("viewer-menu");
    Viewer::new(core, String::new(), menus)
}

fn selected_char(v: &Viewer) -> char {
    v.selected().unwrap().ch()
}

#[test]
fn it_starts_on_the_first_set_with_its_first_character_selected() {
    let v = viewer();
    assert_eq!(v.listing, Listing::Set(0));
    assert_eq!(selected_char(&v), '\u{2190}', "leftwards arrow");
    assert_eq!(v.counts.len(), SETS.len());
    assert_eq!(v.counts[8], 160, "box drawing and block elements");
}

#[test]
fn a_query_lists_matches_one_per_row_with_the_best_first() {
    let mut v = viewer();
    let _ = v.handle(Message::Query("e acute".into()));
    assert_eq!(v.content.cols(), 1);
    assert_eq!(selected_char(&v), '\u{E9}');
    let n = unicode::search("e acute").len();
    assert!(v.content.sections()[0].title.contains(&n.to_string()));
}

#[test]
fn choosing_a_set_clears_the_query_and_selects_its_first_character() {
    let mut v = viewer();
    let _ = v.handle(Message::Query("heart".into()));
    let box_drawing = SETS.iter().position(|s| s.id == "set-box").unwrap();
    let _ = v.handle(Message::Show(Listing::Set(box_drawing)));
    assert!(v.query.is_empty());
    assert_eq!(v.content.cols(), shape::MAX_COLS);
    assert_eq!(selected_char(&v), '\u{2500}');
}

#[test]
fn arrows_move_the_selection_across_and_down_the_grid() {
    let mut v = viewer();
    let _ = v.handle(Message::Step(true));
    assert_eq!(selected_char(&v), '\u{2191}');
    let _ = v.handle(Message::Move(1));
    // Ten columns: U+2190 to U+2199 fill the first row, so one row down is U+219B.
    assert_eq!(selected_char(&v), '\u{219B}');
}

#[test]
fn escape_clears_a_query_and_the_set_comes_back() {
    let mut v = viewer();
    let _ = v.handle(Message::Query("heart".into()));
    let _ = v.handle(Message::Escape);
    assert!(v.query.is_empty());
    assert_eq!(v.content.cols(), shape::MAX_COLS);
}

fn listed(v: &Viewer) -> Vec<char> {
    v.content
        .sections()
        .iter()
        .flat_map(|s| (0..s.items.len()).filter_map(move |i| s.items.get(i)))
        .map(|i| unicode::get(i).unwrap().ch())
        .collect()
}

/// A turn at the shared files, without favorites.
fn files_turn() -> std::sync::MutexGuard<'static, ()> {
    let guard = crate::settings::files_turn();
    let _ = std::fs::remove_file(Favorites::default_path());
    guard
}

#[test]
fn ctrl_d_marks_a_favorite_that_the_favorites_entry_lists() {
    let _turn = files_turn();
    let mut v = viewer();
    let _ = v.handle(Message::Show(Listing::Favorites));
    assert!(listed(&v).is_empty());
    let _ = v.handle(Message::Show(Listing::Set(0)));
    let _ = v.handle(Message::Step(true));
    let _ = v.handle(Message::ToggleFavorite);
    assert!(v.selected_is_favorite());
    let _ = v.handle(Message::Show(Listing::Favorites));
    assert_eq!(listed(&v), ['\u{2191}']);
    let _ = v.handle(Message::ToggleFavorite);
    assert!(listed(&v).is_empty(), "taken out, it leaves the list");
    assert!(v.selected().is_none());
}

#[test]
fn a_copy_puts_the_character_first_in_recent() {
    let _turn = files_turn();
    let mut v = viewer();
    let _ = v.handle(Message::Show(Listing::Set(0)));
    let _ = v.handle(Message::Step(true));
    let _ = v.handle(Message::Step(true));
    let _ = v.handle(Message::Copy(CopyAs::Code));
    let _ = v.handle(Message::Show(Listing::Recent));
    assert!(listed(&v).contains(&'\u{2192}'));
}

#[test]
fn the_start_query_comes_from_the_search_flag() {
    assert_eq!(start_query(&["--search".into(), "arrow".into()]), "arrow");
    assert_eq!(start_query(&[]), "");
}

#[test]
fn the_unicode_entry_lists_every_block() {
    let v = build_content("", Listing::All, &[], shape::MAX_COLS);
    assert!(v.sections().len() > 300);
}

#[test]
fn narrowing_the_window_keeps_the_selected_character() {
    let mut v = viewer();
    let _ = v.handle(Message::Move(1));
    let _ = v.handle(Message::Resized(360.0, 700.0));
    assert_eq!(v.content.cols(), 6);
    assert_eq!(selected_char(&v), '\u{219A}', "ten cells on from the first");
}

#[test]
fn the_sidebar_keys_walk_the_entries_and_wrap() {
    let mut v = viewer();
    let _ = v.handle(Message::Entry(-1));
    assert_eq!(v.listing, Listing::Favorites);
    let _ = v.handle(Message::Entry(-1));
    let _ = v.handle(Message::Entry(-1));
    assert_eq!(v.listing, Listing::All);
}

#[test]
fn escape_closes_the_drawer_before_it_clears_the_search() {
    let mut v = viewer();
    let _ = v.handle(Message::Query("heart".into()));
    let _ = v.handle(Message::ToggleDrawer(Drawer::Shortcuts));
    let _ = v.handle(Message::Escape);
    assert_eq!(v.drawer, None);
    assert_eq!(v.query, "heart");
}

#[test]
fn arrow_keys_leave_the_text_field_its_left_and_right() {
    use keyboard::Modifiers;
    let none = Modifiers::empty();
    assert!(matches!(
        key_message(Key::Named(Named::ArrowRight), none, true),
        Some(Message::Step(true))
    ));
    assert!(key_message(Key::Named(Named::ArrowRight), none, false).is_none());
    assert!(matches!(
        key_message(Key::Named(Named::ArrowDown), none, false),
        Some(Message::Move(1))
    ));
}

#[test]
fn recent_lists_a_character_once_with_or_without_its_variation_selector() {
    let heart = unicode::find('\u{2764}').unwrap().index() as u32;
    let picks = ["\u{2764}\u{FE0F}", "\u{2764}"];
    assert_eq!(sets::indices_of(picks.into_iter()), [heart]);
}

#[test]
fn recent_shows_what_the_popup_picked_while_the_viewer_was_open() {
    let _turn = files_turn();
    let mut v = viewer();
    Recents::load(Recents::default_path()).record("\u{2603}", now_secs());
    let _ = v.handle(Message::Show(Listing::Recent));
    assert!(listed(&v).contains(&'\u{2603}'));
}

#[test]
fn enter_belongs_to_the_button_that_took_it() {
    use keyboard::Modifiers;
    let enter = Key::Named(Named::Enter);
    let none = Modifiers::empty();
    assert!(key_message(enter.clone(), none, false).is_none());
    assert!(matches!(
        key_message(enter, none, true),
        Some(Message::Copy(CopyAs::Character))
    ));
}

#[test]
fn a_drawer_page_closes_when_chosen_again_and_gives_way_to_another() {
    let mut v = viewer();
    let _ = v.handle(Message::ToggleDrawer(Drawer::About));
    assert_eq!(v.drawer, Some(Drawer::About));
    let _ = v.handle(Message::ToggleDrawer(Drawer::Shortcuts));
    assert_eq!(v.drawer, Some(Drawer::Shortcuts));
    assert!(v.core.window.show_context);
    let _ = v.handle(Message::ToggleDrawer(Drawer::Shortcuts));
    assert_eq!(v.drawer, None);
    assert!(!v.core.window.show_context);
}

#[test]
fn the_settings_page_shows_and_changes_what_is_saved_and_nothing_else() {
    let _turn = files_turn();
    let mut v = viewer();
    let _ = v.handle(Message::ToggleDrawer(Drawer::Settings));
    let before = Config::load();
    assert!(!before.at_cursor && !v.config.at_cursor);
    // The popup saves a choice of its own while the page is open.
    Config {
        default_tone: 2,
        ..before.clone()
    }
    .save();
    let _ = v.handle(Message::SetAtCursor(true));
    let saved = Config::load();
    assert!(saved.at_cursor && v.config.at_cursor);
    assert_eq!(saved.default_tone, 2);
    let _ = v.handle(Message::SetAtCursor(false));
    assert!(!Config::load().at_cursor);
    before.save();
}

#[test]
fn the_settings_save_the_insert_switch_and_the_default_skin_tone() {
    let _turn = crate::settings::files_turn();
    let mut v = viewer();
    let _ = v.handle(Message::SetInsert(false));
    let _ = v.handle(Message::SetTone(3));
    let saved = Config::load();
    assert!(saved.copy_only);
    assert_eq!(saved.default_tone, 3);
    let _ = v.handle(Message::SetInsert(true));
    assert!(!Config::load().copy_only);
    Config::default().change(|c| c.default_tone = 0);
}
