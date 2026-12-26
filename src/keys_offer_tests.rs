use std::fs;

use cosmic_shortcuts::Paths;

use super::*;

const THEIRS: &str =
    "{\n    (modifiers: [Super], key: \"semicolon\"): Spawn(\"their-picker\"),\n}\n";

fn scratch() -> (tempfile::TempDir, Setup) {
    let dir = tempfile::tempdir().unwrap();
    let setup = Setup {
        paths: Paths {
            user: dir.path().join("config/v1"),
            system: vec![dir.path().join("data/v1")],
        },
        receipt: dir.path().join("state/receipt"),
        program: keys::BINARY.into(),
    };
    (dir, setup)
}

fn take_the_key(setup: &Setup) {
    fs::create_dir_all(&setup.paths.user).unwrap();
    fs::write(setup.paths.user.join("custom"), THEIRS).unwrap();
}

/// Runs `act` and returns whether it opened the viewer and what it told the user.
fn run(setup: &Setup, answer: Answer) -> (bool, Option<String>) {
    let (mut opened, mut told) = (false, None);
    act(setup, answer, || opened = true, |t| told = Some(t));
    (opened, told)
}

#[test]
fn it_is_due_on_a_free_key_and_never_after_it_was_posted() {
    let (_d, setup) = scratch();
    assert!(due(&setup));
    setup.mark_asked();
    assert!(!due(&setup));
}

#[test]
fn it_is_not_due_once_answered_or_while_the_key_is_taken() {
    let (_d, setup) = scratch();
    setup.mark_answered();
    assert!(!due(&setup));
    let (_t, taken) = scratch();
    take_the_key(&taken);
    assert!(!due(&taken));
}

#[test]
fn set_up_binds_the_key_and_says_so() {
    let (_d, setup) = scratch();
    let (opened, told) = run(&setup, Answer::SetUp);
    assert_eq!(keys::state(&setup).unwrap(), State::Ours);
    assert!(!opened);
    assert_eq!(told.unwrap(), "Super+; opens Characters");
    assert!(setup.answered());
}

#[test]
fn set_up_on_a_key_taken_meanwhile_names_it_and_changes_nothing() {
    let (_d, setup) = scratch();
    take_the_key(&setup);
    let (_, told) = run(&setup, Answer::SetUp);
    assert_eq!(told.unwrap(), "Super+; is used by their-picker");
    assert_eq!(
        fs::read_to_string(setup.paths.user.join("custom")).unwrap(),
        THEIRS
    );
}

#[test]
fn not_now_is_remembered_and_binds_nothing() {
    let (_d, setup) = scratch();
    assert_eq!(run(&setup, Answer::NotNow), (false, None));
    assert!(setup.answered());
    assert_eq!(keys::state(&setup).unwrap(), State::Free);
}

#[test]
fn a_click_on_the_card_opens_the_viewer_and_leaves_the_question_open() {
    let (_d, setup) = scratch();
    assert_eq!(run(&setup, Answer::Open), (true, None));
    assert!(!setup.answered());
}

#[test]
fn an_expired_card_changes_nothing() {
    let (_d, setup) = scratch();
    assert_eq!(run(&setup, Answer::Unanswered), (false, None));
    assert!(!setup.answered());
}

#[test]
fn a_card_still_up_after_the_answer_was_given_elsewhere_does_nothing() {
    let (_d, setup) = scratch();
    setup.mark_answered();
    assert_eq!(run(&setup, Answer::SetUp), (false, None));
    assert_eq!(keys::state(&setup).unwrap(), State::Free);
    assert_eq!(run(&setup, Answer::Open), (false, None));
}

#[test]
fn only_the_buttons_the_card_and_a_dismissal_answer() {
    assert_eq!(action_answer("set-up"), Answer::SetUp);
    assert_eq!(action_answer("not-now"), Answer::NotNow);
    assert_eq!(action_answer("default"), Answer::Open);
    assert_eq!(action_answer("other"), Answer::Unanswered);
    // 1 expired, 2 dismissed by the user, 3 closed by a call.
    assert_eq!(closed_answer(1), Answer::Unanswered);
    assert_eq!(closed_answer(2), Answer::NotNow);
    assert_eq!(closed_answer(3), Answer::Unanswered);
}
