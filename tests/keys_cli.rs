//! `keys install | status | remove` through the real binary with HOME and every XDG folder in a
//! temp dir, so no real shortcut file can be touched.

use std::path::Path;
use std::process::Command;

fn run(home: &Path, args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_cosmic-ext-characters"))
        .args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_STATE_HOME", home.join("state"))
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_DATA_DIRS", home.join("sysdata"))
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

fn custom(home: &Path) -> String {
    std::fs::read_to_string(
        home.join("config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom"),
    )
    .unwrap_or_default()
}

#[test]
fn install_status_and_remove_work_from_the_home_folder_alone() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (code, out) = run(home, &["keys", "status"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("Super+;: free"), "{out}");

    let (code, out) = run(home, &["keys", "install"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Super+; now runs `"), "{out}");
    let file = custom(home);
    assert!(file.contains("key: \"semicolon\""), "{file}");
    assert!(file.contains("cosmic-ext-characters toggle"), "{file}");
    assert!(
        home.join("state/cosmic-ext-characters/shortcuts-receipt")
            .exists()
    );

    let (_, out) = run(home, &["keys", "status"]);
    assert!(out.starts_with("Super+;: runs Characters"), "{out}");

    let (code, _) = run(home, &["keys", "remove"]);
    assert_eq!(code, 0);
    assert!(!custom(home).contains("Spawn"));
    assert!(
        !home
            .join("state/cosmic-ext-characters/shortcuts-receipt")
            .exists()
    );
}

#[test]
fn an_unknown_keys_word_is_a_usage_error() {
    let dir = tempfile::tempdir().unwrap();
    let (code, _) = run(dir.path(), &["keys", "frobnicate"]);
    assert_eq!(code, 2);
}

#[test]
fn a_taken_key_exits_nonzero_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let shortcuts = home.join("config/cosmic/com.system76.CosmicSettings.Shortcuts/v1");
    std::fs::create_dir_all(&shortcuts).unwrap();
    let theirs = "{\n    (modifiers: [Super], key: \"semicolon\"): Spawn(\"their-picker\"),\n}\n";
    std::fs::write(shortcuts.join("custom"), theirs).unwrap();
    let (code, out) = run(home, &["keys", "install"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("already bound"), "{out}");
    assert_eq!(custom(home), theirs);
}
