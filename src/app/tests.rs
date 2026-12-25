use super::deliver::Pick;
use super::route::Delivery;
use super::*;
use crate::focus::{Focused, Lookup, Rect};
use crate::model::Pos;
use crate::recents::Recents;
use crate::settings::Config;

fn app_with_popup() -> Characters {
    Characters {
        core: Core::default(),
        popup: Some(Popup::new(
            window::Id::unique(),
            0,
            vec![],
            Config::default(),
            Lookup::Unsupported,
        )),
        opening: None,
        resume: None,
        toast: None,
        toasts: 0,
        hides: 0,
        inserting: false,
        pending_copy: None,
        caret: AtCursor::default(),
    }
}

#[test]
fn escape_closes_an_open_layer_first_and_the_popup_second() {
    let mut app = app_with_popup();
    app.popup.as_mut().unwrap().toggle_tone_menu();
    let _ = app.handle(Message::Escape);
    assert!(
        app.popup.as_ref().is_some_and(|p| p.chooser.is_none()),
        "the menu closed, the popup stays"
    );
    assert_eq!(app.hides, 0);
    let _ = app.handle(Message::Escape);
    assert!(app.popup.is_none(), "the second Escape hides the popup");
    assert_eq!(app.hides, 1);
}

#[test]
fn hiding_drops_every_piece_of_popup_state() {
    let mut app = app_with_popup();
    app.popup.as_mut().unwrap().set_query("heart".into());
    let _ = app.handle(Message::Control(Command::Hide));
    assert!(app.popup.is_none());
    let _ = app.handle(Message::Control(Command::Hide));
    assert_eq!(app.hides, 1, "hiding a hidden popup is not a hide");
}

fn app_hidden() -> Characters {
    let mut app = app_with_popup();
    app.popup = None;
    app
}

#[test]
fn a_show_opens_only_when_the_window_lookup_comes_back_and_nothing_canceled_it() {
    let mut app = app_hidden();
    let _ = app.handle(Message::Control(Command::Show { sent_us: 7 }));
    assert_eq!(app.opening, Some(7));
    assert!(
        app.popup.is_none(),
        "nothing opens before the lookup is done"
    );
    let _ = app.handle(Message::Placed {
        sent_us: 7,
        window: Lookup::Unsupported,
    });
    assert!(app.popup.is_some());
    assert_eq!(app.opening, None);
}

#[test]
fn a_hide_during_the_lookup_cancels_the_show() {
    let mut app = app_hidden();
    let _ = app.handle(Message::Control(Command::Show { sent_us: 7 }));
    let _ = app.handle(Message::Control(Command::Toggle { sent_us: 8 }));
    let _ = app.handle(Message::Placed {
        sent_us: 7,
        window: Lookup::Unsupported,
    });
    assert!(app.popup.is_none(), "the toggle while opening closed it");
}

#[test]
fn the_popup_remembers_where_the_window_was() {
    let mut app = app_hidden();
    let r = Lookup::Window(Focused {
        id: "w1".into(),
        rect: Some(Rect {
            x: 10,
            y: 20,
            w: 300,
            h: 200,
        }),
        terminal: false,
    });
    let _ = app.handle(Message::Control(Command::Show { sent_us: 1 }));
    let _ = app.handle(Message::Placed {
        sent_us: 1,
        window: r.clone(),
    });
    assert_eq!(app.popup.as_ref().unwrap().window, r);
}

#[test]
fn a_click_outside_closes_only_the_popover_and_the_next_one_the_popup() {
    let mut app = app_with_popup();
    app.popup.as_mut().unwrap().toggle_tone_menu();
    let _ = app.handle(Message::Outside);
    assert!(app.popup.as_ref().is_some_and(|p| p.chooser.is_none()));
    let _ = app.handle(Message::Outside);
    assert!(app.popup.is_none());
    let _ = app.handle(Message::Noop);
}

/// The popup searching for the waving hand, its selection on it.
fn app_waving() -> (std::sync::MutexGuard<'static, ()>, Characters, Pos) {
    let (guard, mut app) = app_copying();
    let _ = app.handle(Message::Query("waving hand".into()));
    let pos = app.popup.as_ref().unwrap().sel.unwrap();
    (guard, app, pos)
}

fn wave() -> usize {
    characters_data::find("👋").unwrap().index()
}

#[test]
fn arrows_and_enter_in_the_popover_choose_a_tone_and_pick_the_emoji_with_it() {
    let (_guard, mut app, pos) = app_waving();
    let _ = app.handle(Message::OpenTonesSelected);
    let _ = app.handle(Message::Step(true));
    let _ = app.handle(Message::Step(true));
    let _ = app.handle(Message::Move(1));
    assert_eq!(
        app.popup.as_ref().unwrap().sel,
        Some(pos),
        "arrows stay in the popover"
    );
    let _ = app.handle(Message::ActivateSelected {
        keep_open: false,
        copy: false,
    });
    assert!(app.popup.is_none());
    assert_eq!(Config::load().override_for("👋"), Some(2));
    assert_eq!(app.toast.as_ref().map(|t| t.emoji.as_str()), Some("👋🏼"));
}

#[test]
fn shift_enter_in_the_popover_keeps_the_popup_open() {
    let (_guard, mut app, _) = app_waving();
    let _ = app.handle(Message::OpenTonesSelected);
    let _ = app.handle(Message::Step(true));
    let _ = app.handle(Message::ActivateSelected {
        keep_open: true,
        copy: false,
    });
    let p = app.popup.as_ref().expect("stays");
    assert!(p.chooser.is_none());
    assert_eq!(p.config.override_for("👋"), Some(1));
    assert!(p.flash, "the status line says it was copied");
}

#[test]
fn a_tone_in_the_default_popover_sets_it_without_picking_anything() {
    let (_guard, mut app, _) = app_waving();
    let _ = app.handle(Message::ToneMenu);
    let _ = app.handle(Message::ChooseTone(4));
    let p = app.popup.as_ref().expect("stays");
    assert!(p.chooser.is_none());
    assert_eq!(Config::load().default_tone, 4);
    assert_eq!(app.toast.as_ref().map(|t| t.kind), None);
}

#[test]
fn enter_on_a_menu_row_runs_it() {
    let (_guard, mut app, _) = app_waving();
    app.popup.as_mut().unwrap().config.set_override("👋", 2);
    let _ = app.handle(Message::ToneMenu);
    let _ = app.handle(Message::Move(1));
    let _ = app.handle(Message::ActivateSelected {
        keep_open: false,
        copy: false,
    });
    let p = app.popup.as_ref().expect("stays");
    assert!(p.config.tone_overrides.is_empty(), "the first row resets");
}

#[test]
fn a_press_and_release_picks_and_a_long_press_opens_the_popover_instead() {
    let (_guard, mut app, pos) = app_waving();
    let _ = app.handle(Message::Press { pos, emoji: wave() });
    let _ = app.handle(Message::Held(1));
    assert!(app.popup.as_ref().unwrap().chooser.is_some());
    let _ = app.handle(Message::Release(pos));
    assert!(
        app.popup.is_some(),
        "the release after a long press picks nothing"
    );
    let _ = app.handle(Message::Escape);
    let _ = app.handle(Message::Press { pos, emoji: wave() });
    let _ = app.handle(Message::Release(pos));
    assert!(app.popup.is_none(), "a short press picks");
}

#[test]
fn leaving_the_cell_or_an_earlier_timer_does_not_open_the_popover() {
    let (_guard, mut app, pos) = app_waving();
    let _ = app.handle(Message::Press { pos, emoji: wave() });
    let _ = app.handle(Message::Unpress(pos));
    let _ = app.handle(Message::Held(1));
    let _ = app.handle(Message::Release(pos));
    let _ = app.handle(Message::Press { pos, emoji: wave() });
    let _ = app.handle(Message::Held(1));
    let p = app.popup.as_ref().expect("open");
    assert!(p.chooser.is_none());
}

/// Points the settings, picks and clipboard-free state at a temp folder for the whole test
/// binary, so no test reads or writes the real ones. It runs before `main`, while only one
/// thread exists, because changing the environment under running threads is not safe.
#[ctor::ctor(unsafe)]
fn isolate_environment() {
    let dir = std::env::temp_dir().join(format!("characters-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // SAFETY: a constructor runs before main, with no other thread.
    unsafe {
        std::env::set_var("HOME", &dir);
        std::env::set_var("XDG_CONFIG_HOME", dir.join("config"));
        std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        std::env::set_var("XDG_DATA_HOME", dir.join("data"));
    }
}

fn app_with(change: impl Fn(&mut Config)) -> (std::sync::MutexGuard<'static, ()>, Characters) {
    let guard = crate::settings::files_turn();
    let mut app = app_with_popup();
    let mut config = Config::default();
    change(&mut config);
    config.save();
    app.popup.as_mut().unwrap().config = config;
    (guard, app)
}

fn app_inserting() -> (std::sync::MutexGuard<'static, ()>, Characters) {
    app_with(|_| {})
}

fn app_copying() -> (std::sync::MutexGuard<'static, ()>, Characters) {
    app_with(|c| c.copy_only = true)
}

fn thumbs_up() -> usize {
    characters_data::find("👍").unwrap().index()
}

fn pick(app: &mut Characters, keep_open: bool, copy: bool) {
    let _ = app.handle(Message::Activate {
        emoji: thumbs_up(),
        keep_open,
        copy,
    });
}

fn plain(text: &str) -> Pick {
    Pick {
        plain: text.into(),
        tone: None,
    }
}

fn delivered(app: &mut Characters, reopen: bool, copy: bool) {
    let _ = app.handle(Message::Delivered {
        text: "👍".into(),
        pick: plain("👍"),
        reopen,
        delivery: Delivery {
            copy,
            sensitive: false,
        },
    });
}

fn remembered(pick: &str) -> bool {
    let picks = Recents::load(Recents::default_path());
    picks.latest(1000).contains(&pick)
}

#[test]
fn a_pick_is_remembered_once_it_is_delivered_and_never_for_a_password_field() {
    let (_guard, mut app) = app_inserting();
    // Picks no other test makes.
    for (text, pick, sensitive) in [("🦤", "🦤", true), ("🙇🏽", "🙇", false)] {
        let _ = app.handle(Message::Activate {
            emoji: characters_data::find(pick).unwrap().index(),
            keep_open: false,
            copy: false,
        });
        assert!(!remembered(pick), "nobody knows the field yet");
        let _ = app.handle(Message::Delivered {
            text: text.into(),
            pick: plain(pick),
            reopen: false,
            delivery: Delivery {
                copy: false,
                sensitive,
            },
        });
        assert_eq!(remembered(pick), !sensitive);
        assert!(!remembered(text) || text == pick, "the plain form");
    }
}

/// Lets the window lookup of a reopening popup come back, and returns the popup's surface.
fn come_back(app: &mut Characters) -> window::Id {
    let sent = app.opening.expect("the popup is on its way back");
    let _ = app.handle(Message::Placed {
        sent_us: sent,
        window: Lookup::Unsupported,
    });
    app.popup.as_ref().expect("back").id
}

#[test]
fn enter_inserts_by_default_and_shows_no_toast() {
    let (_guard, mut app) = app_inserting();
    pick(&mut app, false, false);
    assert!(app.popup.is_none(), "the app needs the keyboard");
    assert!(app.inserting);
    assert!(app.toast.is_none());
    delivered(&mut app, false, false);
    assert!(app.toast.is_none());
    assert!(app.opening.is_none(), "done: nothing comes back");
    assert!(!app.inserting);
}

#[test]
fn shift_enter_brings_the_popup_back_as_it_was() {
    let (_guard, mut app) = app_inserting();
    let _ = app.handle(Message::Query("cat".into()));
    let _ = app.handle(Message::Move(1));
    let before = app.popup.as_ref().map(|p| (p.query.clone(), p.top, p.sel));
    pick(&mut app, true, false);
    assert!(app.popup.is_none());
    delivered(&mut app, true, false);
    come_back(&mut app);
    let p = app.popup.as_ref().unwrap();
    assert_eq!(Some((p.query.clone(), p.top, p.sel)), before);
    assert!(!p.silent && !p.flash);
    assert!(app.resume.is_none(), "the saved view is used once");
}

#[test]
fn a_plain_enter_leaves_nothing_to_resume() {
    let (_guard, mut app) = app_inserting();
    pick(&mut app, false, false);
    assert!(app.resume.is_none());
}

#[test]
fn ctrl_c_copies_only_even_when_enter_inserts() {
    let (_guard, mut app) = app_inserting();
    pick(&mut app, false, true);
    assert!(!app.inserting);
    assert_eq!(app.toast.as_ref().map(|t| t.kind), Some(ToastKind::Copied));
}

#[test]
fn with_only_copy_chosen_enter_copies() {
    let (_guard, mut app) = app_copying();
    pick(&mut app, false, false);
    assert!(!app.inserting);
    assert_eq!(app.toast.as_ref().map(|t| t.kind), Some(ToastKind::Copied));
}

#[test]
fn what_could_not_be_inserted_is_copied_from_a_popup_that_draws_nothing() {
    let (_guard, mut app) = app_inserting();
    pick(&mut app, false, false);
    delivered(&mut app, false, true);
    assert!(app.toast.is_none(), "nothing is copied yet");
    let id = come_back(&mut app);
    assert!(app.popup.as_ref().unwrap().silent);
    let _ = app.handle(Message::Frame(id));
    assert!(
        app.popup.is_some() && app.toast.is_none(),
        "a drawn surface may not have the keyboard yet, and the write would be dropped"
    );
    let _ = app.handle(Message::Focused(id));
    assert!(app.popup.is_none(), "it closes once the copy went out");
    assert_eq!(
        app.toast.as_ref().map(|t| (t.kind, t.emoji.clone())),
        Some((ToastKind::FailedCopied, "👍".to_string()))
    );
}

#[test]
fn a_failed_shift_enter_copies_and_keeps_the_popup() {
    let (_guard, mut app) = app_inserting();
    pick(&mut app, true, false);
    delivered(&mut app, true, true);
    let id = come_back(&mut app);
    assert!(!app.popup.as_ref().unwrap().silent);
    let _ = app.handle(Message::Focused(id));
    let p = app.popup.as_ref().expect("stays");
    assert!(p.flash, "the status line says it was copied");
    assert!(app.toast.is_none());
}

#[test]
fn the_tone_menu_switch_turns_inserting_off_and_on_by_keyboard_and_stays_open() {
    let (_guard, mut app) = app_inserting();
    let flip = |app: &mut Characters| {
        let _ = app.handle(Message::ActivateSelected {
            keep_open: false,
            copy: false,
        });
    };
    let _ = app.handle(Message::ToneMenu);
    let _ = app.handle(Message::Move(1));
    flip(&mut app);
    assert!(Config::load().copy_only);
    assert!(
        app.popup
            .as_ref()
            .is_some_and(|p| p.config.copy_only && p.chooser.is_some())
    );
    flip(&mut app);
    assert!(!Config::load().copy_only);
}

#[test]
fn a_picked_symbol_is_recorded_for_the_viewers_recents() {
    let (_guard, mut app) = app_copying();
    let arrow = characters_data::unicode::find('\u{2192}').unwrap().index();
    let _ = app.handle(Message::ActivateSymbol {
        index: arrow,
        keep_open: false,
        copy: false,
    });
    let picks = Recents::load(Recents::default_path());
    assert!(picks.latest(100).contains(&"\u{2192}"));
}

#[test]
fn the_key_list_opens_from_the_tone_menu_and_escape_closes_only_it() {
    let (_guard, mut app) = app_copying();
    let _ = app.handle(Message::ToneMenu);
    for _ in 0..5 {
        let _ = app.handle(Message::Move(1));
    }
    let _ = app.handle(Message::ActivateSelected {
        keep_open: false,
        copy: false,
    });
    let p = app.popup.as_ref().unwrap();
    assert!(p.help && p.chooser.is_none(), "the last row lists the keys");
    let _ = app.handle(Message::Escape);
    assert!(app.popup.as_ref().is_some_and(|p| !p.help));
}

#[test]
fn a_show_while_a_character_is_being_inserted_is_ignored() {
    let (_guard, mut app) = app_inserting();
    pick(&mut app, false, false);
    let _ = app.handle(Message::Control(Command::Show { sent_us: 9 }));
    assert!(app.opening.is_none(), "no popup may open under the text");
    delivered(&mut app, false, false);
    let _ = app.handle(Message::Control(Command::Show { sent_us: 10 }));
    assert_eq!(app.opening, Some(10), "afterwards it opens again");
}

#[test]
fn enter_with_the_key_list_open_closes_it_and_picks_nothing() {
    let mut app = app_with_popup();
    let _ = app.handle(Message::ToggleHelp);
    let _ = app.handle(Message::ActivateSelected {
        keep_open: false,
        copy: false,
    });
    let p = app.popup.as_ref().expect("the popup stays");
    assert!(!p.help);
    assert!(app.toast.is_none());
}

#[test]
fn the_tone_popover_takes_the_place_of_the_key_list() {
    let (_turn, mut app, _) = app_waving();
    let _ = app.handle(Message::ToggleHelp);
    let _ = app.handle(Message::OpenTonesSelected);
    let p = app.popup.as_ref().unwrap();
    assert!(p.chooser.is_some());
    assert!(!p.help, "nothing covers the popover");
}

#[test]
fn a_second_click_after_the_popup_closed_picks_nothing() {
    let (_guard, mut app) = app_inserting();
    pick(&mut app, false, false);
    delivered(&mut app, false, false);
    let arrow = characters_data::unicode::find('\u{2192}').unwrap().index();
    let _ = app.handle(Message::ActivateSymbol {
        index: arrow,
        keep_open: false,
        copy: false,
    });
    pick(&mut app, false, false);
    assert!(
        !app.inserting,
        "with no popup there is no window to insert into"
    );
}

#[test]
fn keys_and_clicks_do_not_reach_a_popup_that_only_came_back_to_copy() {
    let (_guard, mut app) = app_inserting();
    pick(&mut app, false, false);
    delivered(&mut app, false, true);
    let _ = app.handle(Message::Control(Command::Toggle { sent_us: 1 }));
    let id = come_back(&mut app);
    for message in [
        Message::ActivateSelected {
            keep_open: false,
            copy: false,
        },
        Message::Escape,
        Message::Outside,
        Message::OpenViewer,
        Message::Control(Command::Toggle { sent_us: 2 }),
        Message::Control(Command::Hide),
    ] {
        let _ = app.handle(message.clone());
        assert!(
            app.popup.is_some() && !app.inserting,
            "{message:?} would lose the character or insert another"
        );
    }
    let _ = app.handle(Message::Focused(id));
    assert_eq!(
        app.toast.as_ref().map(|t| (t.kind, t.emoji.clone())),
        Some((ToastKind::FailedCopied, "👍".to_string()))
    );
}

fn focused(id: &str, x: i32) -> Lookup {
    Lookup::Window(Focused {
        id: id.into(),
        rect: Some(Rect {
            x,
            y: 0,
            w: 800,
            h: 600,
        }),
        terminal: false,
    })
}

/// The window the popup has after it opened over `first` and the compositor then said `later`.
fn learned(first: Lookup, later: Lookup) -> Lookup {
    let mut app = app_with_popup();
    let p = app.popup.as_mut().unwrap();
    p.window = first;
    let id = p.id;
    let _ = app.handle(Message::Found(id, later));
    app.popup.unwrap().window
}

#[test]
fn a_window_that_got_the_focus_just_before_the_show_replaces_the_one_reported_late() {
    let Lookup::Window(w) = learned(focused("a", 100), focused("b", 900)) else {
        panic!("a window");
    };
    assert_eq!(w.id, "b");
    assert_eq!(w.rect.map(|r| r.x), Some(100), "the panel stays put");
    let Lookup::Window(w) = learned(Lookup::NoWindow, focused("b", 900)) else {
        panic!("a window");
    };
    assert_eq!((w.id.as_str(), w.rect), ("b", None));
}

#[test]
fn hearing_of_no_window_later_does_not_forget_the_one_known() {
    // cosmic-comp takes the activation from a fullscreen window while the popup has the keyboard.
    for later in [Lookup::NoWindow, Lookup::Unknown] {
        assert_eq!(learned(focused("a", 100), later), focused("a", 100));
    }
    assert_eq!(learned(Lookup::Unknown, Lookup::NoWindow), Lookup::NoWindow);
}

#[test]
fn settings_saved_before_there_was_a_choice_insert_and_keep_the_tones() {
    let _guard = crate::settings::files_turn();
    Config {
        default_tone: 3,
        copy_only: true,
        ..Config::default()
    }
    .save();
    let dir = std::path::PathBuf::from(std::env::var("XDG_CONFIG_HOME").unwrap())
        .join("cosmic")
        .join(crate::APP_ID)
        .join("v1");
    std::fs::remove_file(dir.join("copy_only")).expect("a saved key");
    let c = Config::load();
    assert!(!c.copy_only);
    assert_eq!(c.default_tone, 3);
}

#[test]
fn a_tone_chosen_with_a_pick_is_saved_once_it_is_delivered_and_never_for_a_password_field() {
    for (sensitive, saved) in [(true, None), (false, Some(4))] {
        let (_guard, mut app) = app_inserting();
        let _ = app.handle(Message::Query("waving hand".into()));
        let _ = app.handle(Message::OpenTonesSelected);
        let _ = app.handle(Message::ChooseTone(4));
        assert!(app.popup.is_none(), "picked");
        let known = || Config::load().override_for("👋");
        assert_eq!(known(), None, "nobody knows the field yet");
        let _ = app.handle(Message::Delivered {
            text: "👋🏾".into(),
            pick: Pick {
                plain: "👋".into(),
                tone: Some(4),
            },
            reopen: false,
            delivery: Delivery {
                copy: false,
                sensitive,
            },
        });
        assert_eq!(known(), saved);
    }
}

#[test]
fn a_connection_that_fails_before_the_panel_opened_gives_the_centered_popup() {
    let mut app = app_hidden();
    app.opening = Some(5);
    app.caret.opening = Some(crate::caret::Opening::for_test(5));
    let _ = app.handle(Message::Caret(
        0,
        1,
        Box::new(crate::caret::Event::Closed("the connection failed")),
    ));
    assert!(app.caret.opening.is_none(), "the next show can try again");
    let _ = app.handle(Message::Placed {
        sent_us: 5,
        window: Lookup::Unsupported,
    });
    assert!(app.popup.is_some());
}

#[test]
fn an_insertion_that_is_not_to_reopen_the_popup_leaves_nothing_to_restore() {
    let (_guard, mut app) = app_inserting();
    app.resume = Some(app.popup.as_ref().unwrap().snapshot());
    app.popup = None;
    delivered(&mut app, false, false);
    assert!(app.resume.is_none(), "the next popup starts empty");
    assert!(app.opening.is_none());
}

#[test]
fn undo_puts_back_the_tones_a_reset_cleared_and_keeps_one_set_since() {
    let (_guard, mut app, _) = app_waving();
    app.update_config(|c| {
        c.set_override("👋", 2);
        c.set_override("👍", 3);
    });
    let _ = app.handle(Message::ResetTones);
    assert!(Config::load().tone_overrides.is_empty());
    app.update_config(|c| c.set_override("👍", 5));

    let _ = app.handle(Message::UndoReset);
    for config in [&app.popup.as_ref().unwrap().config, &Config::load()] {
        assert_eq!(config.override_for("👋"), Some(2), "put back");
        assert_eq!(config.override_for("👍"), Some(5), "set since the reset");
    }
    assert!(app.popup.as_ref().unwrap().undo.is_none(), "the toast goes");
}

#[test]
fn the_undo_offer_ends_with_its_own_timer_only() {
    let (_guard, mut app, _) = app_waving();
    app.update_config(|c| c.set_override("👋", 2));
    let _ = app.handle(Message::ResetTones);
    let first = app.popup.as_ref().unwrap().undo.as_ref().unwrap().n;
    app.update_config(|c| c.set_override("👋", 4));
    let _ = app.handle(Message::ResetTones);

    let _ = app.handle(Message::UndoGone(first));
    let undo = app
        .popup
        .as_ref()
        .unwrap()
        .undo
        .as_ref()
        .expect("the newer one stays");
    let _ = app.handle(Message::UndoGone(undo.n));
    let _ = app.handle(Message::UndoReset);
    assert!(Config::load().tone_overrides.is_empty(), "too late to undo");
}
