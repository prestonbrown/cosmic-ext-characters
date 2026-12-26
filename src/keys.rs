//! `keys install | remove | status`: binds Super+; to `cosmic-ext-characters toggle` through
//! `cosmic-shortcuts`, and remembers how to undo it.
//!
//! The undo record (a `Receipt`) is stored in the state folder. Later installs merge into it, so
//! `remove` goes back to what the user had before the first install.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use cosmic_shortcuts::{Binding, Error, Lookup, Paths, Receipt, Request, Undone};

pub const BINARY: &str = env!("CARGO_PKG_NAME");
const RECEIPT_FILE: &str = "shortcuts-receipt";
const DESCRIPTION: &str = "Characters";
/// The key as COSMIC's files spell it: `semicolon` is the keysym name of `;`.
pub const KEY: &str = "Super+semicolon";
pub const KEY_LABEL: &str = "Super+;";
const VERB: &str = "toggle";

/// Directories every session's PATH has.
const SYSTEM_PATH: [&str; 3] = ["/usr/local/bin", "/usr/bin", "/bin"];

/// The command to bind: the bare name when `exe` is the one a system PATH finds, else its
/// absolute path.
pub fn command_base(exe: &Path, system_dirs: &[&str]) -> Result<String, String> {
    let canonical = exe
        .canonicalize()
        .map_err(|e| format!("cannot find the program: {e}"))?;
    let on_path = system_dirs.iter().any(|d| {
        Path::new(d)
            .join(BINARY)
            .canonicalize()
            .is_ok_and(|p| p == canonical)
    });
    if on_path {
        return Ok(BINARY.to_owned());
    }
    let text = canonical.to_string_lossy().into_owned();
    if text
        .chars()
        .any(|c| c.is_whitespace() || "\"'\\".contains(c))
    {
        return Err(format!(
            "the program's path has spaces or quotes in it, which a shortcut command cannot hold; install it in {} instead",
            SYSTEM_PATH[0]
        ));
    }
    Ok(text)
}

/// Where everything is, so tests can point it at a scratch folder.
pub struct Setup {
    pub paths: Paths,
    pub receipt: PathBuf,
    /// The command base from [`command_base`].
    pub program: String,
}

impl Setup {
    pub fn from_env() -> Result<Setup, String> {
        let paths = Paths::from_env().ok_or("no HOME or XDG_CONFIG_HOME")?;
        let dir = state_dir().ok_or("no HOME or XDG_STATE_HOME")?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        Ok(Setup {
            paths,
            receipt: dir.join(RECEIPT_FILE),
            program: command_base(&exe, &SYSTEM_PATH)?,
        })
    }

    fn command(&self) -> String {
        format!("{} {VERB}", self.program)
    }
}

fn state_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(base.join(BINARY))
}

fn read_receipt(path: &Path) -> Result<Option<Receipt>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Receipt::from_text(&text)
            .map(Some)
            .map_err(|e| format!("{} is damaged ({e}); it was left alone", path.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

/// Writes the receipt through a temp file, so a crash never leaves half of one.
fn write_receipt(path: &Path, receipt: &Receipt) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::other("no folder"))?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".receipt-{}.tmp", std::process::id()));
    let result = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(receipt.to_text().as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// A command of ours: `<anything named after this program> toggle`.
fn is_ours(command: &str, recorded: &[String]) -> bool {
    recorded.iter().any(|c| c == command)
        || command.split_once(' ').is_some_and(|(program, verb)| {
            verb == VERB && program.rsplit('/').next() == Some(BINARY) && !program.contains(' ')
        })
}

/// Where the offer to set the key up records that it was posted as a notification.
const ASKED_FILE: &str = "keys-offer-asked";
/// Where it records that the person answered, or set the key up some other way.
const ANSWERED_FILE: &str = "keys-offer-answered";

/// What Super+; does now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// It runs Characters.
    Ours,
    Free,
    /// Something else has it, by the name to show for it.
    Taken(String),
}

impl Setup {
    pub fn asked(&self) -> bool {
        self.receipt.with_file_name(ASKED_FILE).exists()
    }

    pub fn answered(&self) -> bool {
        self.receipt.with_file_name(ANSWERED_FILE).exists()
    }

    pub fn mark_asked(&self) {
        mark(&self.receipt.with_file_name(ASKED_FILE));
    }

    pub fn mark_answered(&self) {
        mark(&self.receipt.with_file_name(ANSWERED_FILE));
    }
}

/// An empty file: its being there is what it records.
fn mark(path: &Path) {
    let result = path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::File::create(path).map(drop));
    if let Err(e) = result {
        crate::log(&format!("could not record the key offer: {e}"));
    }
}

pub fn state(setup: &Setup) -> Result<State, String> {
    let binding = Binding::parse(KEY).map_err(|e| e.to_string())?;
    let record = read_receipt(&setup.receipt).ok().flatten();
    let recorded = record
        .map(|r| r.key_commands(&binding.to_string()))
        .unwrap_or_default();
    let found = cosmic_shortcuts::lookup(&setup.paths, &binding).map_err(|e| e.to_string())?;
    Ok(match found {
        Lookup::Free | Lookup::Disabled { .. } => State::Free,
        Lookup::Bound { action, .. } => match cosmic_shortcuts::spawn_command(&action) {
            Some(c) if is_ours(&c, &recorded) => State::Ours,
            Some(c) => State::Taken(c),
            None => State::Taken(action_name(&action)),
        },
    })
}

/// `System(WorkspaceOverview)` as "Workspace Overview"; other actions as they are written.
fn action_name(action: &str) -> String {
    let Some(name) = action
        .trim()
        .strip_prefix("System(")
        .and_then(|a| a.strip_suffix(')'))
    else {
        return action.trim().to_owned();
    };
    let mut out = String::new();
    for c in name.chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// Stops Super+; running Characters: what the install replaced comes back, and a binding made by
/// hand is taken away.
pub fn switch_off(setup: &Setup) -> Result<(), String> {
    if state(setup)? != State::Ours {
        return Ok(());
    }
    if read_receipt(&setup.receipt)?.is_some() {
        remove(setup)?;
    }
    if state(setup)? == State::Ours {
        let binding = Binding::parse(KEY).map_err(|e| e.to_string())?;
        if let Lookup::Bound { action, .. } =
            cosmic_shortcuts::lookup(&setup.paths, &binding).map_err(|e| e.to_string())?
            && let Some(command) = cosmic_shortcuts::spawn_command(&action)
        {
            cosmic_shortcuts::unbind(&setup.paths, &binding, &command)
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// The lines `install` prints, and whether anything was refused.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub lines: Vec<String>,
    pub refused: bool,
}

/// Binds Super+; to `toggle`. The undo record is stored before the shortcut file changes, so a
/// record never lacks a change; when the write fails the record is put back.
pub fn install(setup: &Setup, replace: bool) -> Result<Report, String> {
    let stored = read_receipt(&setup.receipt)?;
    let before = stored.clone().unwrap_or_default();
    let binding = Binding::parse(KEY).map_err(|e| e.to_string())?;
    let owned = before.key_commands(&binding.to_string());
    let command = setup.command();
    let request = Request {
        binding: binding.clone(),
        command: &command,
        description: Some(DESCRIPTION),
        owned: &owned,
    };
    let planned = match cosmic_shortcuts::plan_bind_set(
        &setup.paths,
        std::slice::from_ref(&request),
        replace,
    ) {
        Ok(r) => r,
        Err(Error::Taken(conflicts)) => {
            return Ok(Report {
                lines: conflicts
                    .iter()
                    .map(|c| {
                        format!(
                            "{KEY_LABEL} is already bound to {} ({}); not replaced, use --replace to take it",
                            c.action,
                            match c.source {
                                cosmic_shortcuts::Source::Custom => "your shortcuts",
                                cosmic_shortcuts::Source::Default => "COSMIC's defaults",
                            }
                        )
                    })
                    .collect(),
                refused: true,
            });
        }
        Err(e) => return Err(e.to_string()),
    };
    let mut merged = before.clone();
    merged.merge(planned);
    if merged != before {
        write_receipt(&setup.receipt, &merged)
            .map_err(|e| format!("cannot store the undo record, nothing was changed: {e}"))?;
    }
    let done = match cosmic_shortcuts::bind_set(&setup.paths, &[request], replace) {
        Ok(d) => d,
        Err(e) => {
            let why = e.to_string();
            let back = match &stored {
                Some(r) => write_receipt(&setup.receipt, r),
                None => match fs::remove_file(&setup.receipt) {
                    Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                    _ => Ok(()),
                },
            };
            return Err(match back {
                Ok(()) => why,
                Err(b) => format!(
                    "{why}; the undo record could not be put back ({b}), `keys remove` handles it"
                ),
            });
        }
    };
    let mut actual = before;
    actual.merge(done.clone());
    if actual != merged {
        write_receipt(&setup.receipt, &actual).map_err(|e| {
            format!("the shortcut changed but the undo record could not be updated: {e}")
        })?;
    }
    setup.mark_answered();
    let shown = setup.command();
    Ok(Report {
        lines: vec![if done.is_empty() {
            format!("{KEY_LABEL} already runs `{shown}`")
        } else {
            format!("{KEY_LABEL} now runs `{shown}`")
        }],
        refused: false,
    })
}

pub fn remove(setup: &Setup) -> Result<Vec<String>, String> {
    let Some(record) = read_receipt(&setup.receipt)? else {
        return Ok(vec![
            "Nothing to remove: Characters has not changed any shortcuts.".into(),
        ]);
    };
    cosmic_shortcuts::undo_preview(&setup.paths, &record).map_err(|e| e.to_string())?;
    let report = cosmic_shortcuts::undo(&setup.paths, &record).map_err(|e| e.to_string())?;
    let mut lines = Vec::new();
    for (key, done) in &report.keys {
        lines.push(match done {
            Undone::Restored => format!("{key}: put back"),
            Undone::AlreadyRestored => format!("{key}: already as it was"),
            Undone::ChangedByOther { .. } => format!("{key}: changed by you since, left alone"),
        });
    }
    let mut rest = record;
    rest.keep_left_alone(&report);
    if rest.is_empty() {
        fs::remove_file(&setup.receipt)
            .map_err(|e| format!("cannot delete the undo record: {e}"))?;
    } else {
        write_receipt(&setup.receipt, &rest)
            .map_err(|e| format!("cannot update the undo record: {e}"))?;
        lines.push("Entries you changed since were left as they are.".into());
    }
    Ok(lines)
}

pub fn status(setup: &Setup) -> Result<Vec<String>, String> {
    let record = read_receipt(&setup.receipt)?;
    let binding = Binding::parse(KEY).map_err(|e| e.to_string())?;
    let recorded = record
        .as_ref()
        .map(|r| r.key_commands(&binding.to_string()))
        .unwrap_or_default();
    let state = match cosmic_shortcuts::lookup(&setup.paths, &binding).map_err(|e| e.to_string())? {
        Lookup::Free => "free".to_owned(),
        Lookup::Bound { action, .. }
            if cosmic_shortcuts::spawn_command(&action).is_some_and(|c| is_ours(&c, &recorded)) =>
        {
            "runs Characters".to_owned()
        }
        Lookup::Bound { action, .. } => format!("bound to {action}"),
        Lookup::Disabled { .. } => "switched off".to_owned(),
    };
    Ok(vec![
        format!("{KEY_LABEL}: {state}"),
        match &record {
            Some(r) => format!("Undo record: {} keys stored", r.keys.len()),
            None => "Undo record: none".to_owned(),
        },
    ])
}

/// The `keys` subcommand. Returns the exit code.
pub fn run(args: &[&str]) -> i32 {
    let setup = match Setup::from_env() {
        Ok(s) => s,
        Err(e) => {
            say!("{BINARY}: {e}");
            return 1;
        }
    };
    let flag = |name: &str| args.iter().skip(1).any(|a| *a == name);
    let known = |allowed: &[&str]| args.iter().skip(1).all(|a| allowed.contains(a));
    let result = match args.first().copied() {
        Some("install") if known(&["--replace"]) => install(&setup, flag("--replace")).map(|r| {
            let code = i32::from(r.refused);
            (r.lines, code)
        }),
        Some("remove") if known(&[]) => remove(&setup).map(|l| (l, 0)),
        Some("status") if known(&[]) => status(&setup).map(|l| (l, 0)),
        _ => {
            say!("usage: {BINARY} keys install [--replace] | remove | status");
            return 2;
        }
    };
    match result {
        Ok((lines, code)) => {
            for l in lines {
                answer!("{l}");
            }
            code
        }
        Err(e) => {
            say!("{BINARY}: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Env {
        dir: tempfile::TempDir,
        setup: Setup,
    }

    fn env() -> Env {
        let dir = tempfile::tempdir().unwrap();
        let setup = Setup {
            paths: Paths {
                user: dir.path().join("config/v1"),
                system: vec![dir.path().join("data/v1")],
            },
            receipt: dir.path().join("state/receipt"),
            program: BINARY.into(),
        };
        Env { dir, setup }
    }

    impl Env {
        fn put(&self, path: &Path, text: &str) {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        fn custom_path(&self) -> PathBuf {
            self.setup.paths.user.join("custom")
        }
        fn custom(&self) -> String {
            fs::read_to_string(self.custom_path()).unwrap_or_default()
        }
    }

    const OURS: &str = "{\n    (modifiers: [Super], key: \"semicolon\", description: Some(\"Characters\")): Spawn(\"cosmic-ext-characters toggle\"),\n}\n";
    const THEIRS: &str =
        "{\n    (modifiers: [Super], key: \"semicolon\"): Spawn(\"their-picker\"),\n}\n";

    #[test]
    fn install_binds_super_semicolon_to_toggle() {
        let e = env();
        let report = install(&e.setup, false).unwrap();
        assert_eq!(e.custom(), OURS);
        assert!(!report.refused);
        assert_eq!(
            report.lines,
            vec!["Super+; now runs `cosmic-ext-characters toggle`"]
        );
        assert!(e.setup.receipt.exists(), "the undo record is stored");
    }

    #[test]
    fn installing_twice_changes_nothing_the_second_time() {
        let e = env();
        install(&e.setup, false).unwrap();
        let record = fs::read_to_string(&e.setup.receipt).unwrap();
        let report = install(&e.setup, false).unwrap();
        assert_eq!(e.custom(), OURS);
        assert_eq!(
            report.lines,
            vec!["Super+; already runs `cosmic-ext-characters toggle`"]
        );
        assert_eq!(fs::read_to_string(&e.setup.receipt).unwrap(), record);
    }

    #[test]
    fn remove_takes_the_key_away_and_the_record_with_it() {
        let e = env();
        install(&e.setup, false).unwrap();
        let lines = remove(&e.setup).unwrap();
        assert!(!e.custom().contains("Spawn"), "{}", e.custom());
        assert!(!e.setup.receipt.exists());
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].ends_with("put back"), "{lines:?}");
    }

    #[test]
    fn remove_with_no_record_says_so_and_touches_nothing() {
        let e = env();
        e.put(&e.custom_path(), THEIRS);
        let lines = remove(&e.setup).unwrap();
        assert_eq!(
            lines,
            vec!["Nothing to remove: Characters has not changed any shortcuts."]
        );
        assert_eq!(e.custom(), THEIRS);
    }

    #[test]
    fn a_key_the_user_already_uses_is_refused_and_left_alone() {
        let e = env();
        e.put(&e.custom_path(), THEIRS);
        let report = install(&e.setup, false).unwrap();
        assert!(report.refused);
        assert_eq!(
            report.lines,
            vec![
                "Super+; is already bound to Spawn(\"their-picker\") (your shortcuts); not replaced, use --replace to take it"
            ]
        );
        assert_eq!(e.custom(), THEIRS);
        assert!(!e.setup.receipt.exists(), "nothing changed, so no record");
    }

    #[test]
    fn replace_takes_the_key_and_remove_gives_it_back() {
        let e = env();
        e.put(&e.custom_path(), THEIRS);
        let report = install(&e.setup, true).unwrap();
        assert!(!report.refused, "{:?}", report.lines);
        assert!(e.custom().contains("cosmic-ext-characters toggle"));
        remove(&e.setup).unwrap();
        assert_eq!(e.custom(), THEIRS);
    }

    #[test]
    fn a_key_in_cosmics_defaults_is_refused_without_replace() {
        let e = env();
        e.put(
            &e.setup.paths.system[0].join("defaults"),
            "{\n    (modifiers: [Super], key: \"semicolon\"): Disable,\n    (modifiers: [Super], key: \"a\"): Spawn(\"x\"),\n}\n",
        );
        // A default of Disable is not a use of the key.
        let report = install(&e.setup, false).unwrap();
        assert!(!report.refused, "{:?}", report.lines);
        let f = env();
        f.put(
            &f.setup.paths.system[0].join("defaults"),
            "{\n    (modifiers: [Super], key: \"semicolon\"): System(Launcher),\n}\n",
        );
        let report = install(&f.setup, false).unwrap();
        assert!(report.refused);
        assert!(
            report.lines[0].contains("COSMIC's defaults"),
            "{:?}",
            report.lines
        );
        assert!(f.custom().is_empty());
    }

    #[test]
    fn remove_leaves_a_key_the_user_changed_since() {
        let e = env();
        install(&e.setup, false).unwrap();
        e.put(&e.custom_path(), THEIRS);
        let lines = remove(&e.setup).unwrap();
        assert_eq!(e.custom(), THEIRS, "their later binding stays");
        assert!(
            lines.iter().any(|l| l.contains("changed by you since")),
            "{lines:?}"
        );
    }

    #[test]
    fn status_tells_free_ours_and_taken_apart() {
        let e = env();
        assert_eq!(status(&e.setup).unwrap()[0], "Super+;: free");
        install(&e.setup, false).unwrap();
        let s = status(&e.setup).unwrap();
        assert_eq!(s[0], "Super+;: runs Characters");
        assert_eq!(s[1], "Undo record: 1 keys stored");
        let t = env();
        t.put(&t.custom_path(), THEIRS);
        assert_eq!(
            status(&t.setup).unwrap()[0],
            "Super+;: bound to Spawn(\"their-picker\")"
        );
    }

    #[test]
    fn another_verb_of_this_program_is_not_ours() {
        let e = env();
        e.put(
            &e.custom_path(),
            "{\n    (modifiers: [Super], key: \"semicolon\"): Spawn(\"cosmic-ext-characters hide\"),\n}\n",
        );
        assert_eq!(
            status(&e.setup).unwrap()[0],
            "Super+;: bound to Spawn(\"cosmic-ext-characters hide\")"
        );
    }

    #[test]
    fn a_damaged_record_is_reported_and_left_alone() {
        let e = env();
        e.put(&e.setup.receipt, "not a record");
        let err = install(&e.setup, false).unwrap_err();
        assert!(err.contains("is damaged"), "{err}");
        assert_eq!(
            fs::read_to_string(&e.setup.receipt).unwrap(),
            "not a record"
        );
        assert!(e.custom().is_empty());
    }

    #[test]
    fn the_command_is_the_bare_name_only_when_a_system_path_finds_this_program() {
        let e = env();
        let bin = e.dir.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let exe = bin.join(BINARY);
        fs::write(&exe, "").unwrap();
        let other = bin.to_string_lossy().into_owned();
        assert_eq!(command_base(&exe, &[other.as_str()]).unwrap(), BINARY);
        let elsewhere = command_base(&exe, &["/nonexistent"]).unwrap();
        assert_eq!(elsewhere, exe.canonicalize().unwrap().to_string_lossy());
    }

    #[test]
    fn a_path_a_shortcut_cannot_hold_is_refused() {
        let e = env();
        let dir = e.dir.path().join("with space");
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(BINARY);
        fs::write(&exe, "").unwrap();
        let err = command_base(&exe, &[]).unwrap_err();
        assert!(err.contains("spaces or quotes"), "{err}");
    }

    #[test]
    fn a_path_install_binds_the_absolute_path_and_status_still_recognizes_it() {
        let mut e = env();
        e.setup.program = "/opt/tools/cosmic-ext-characters".into();
        install(&e.setup, false).unwrap();
        assert!(
            e.custom()
                .contains("Spawn(\"/opt/tools/cosmic-ext-characters toggle\")")
        );
        assert_eq!(status(&e.setup).unwrap()[0], "Super+;: runs Characters");
    }

    #[test]
    fn the_state_is_free_ours_or_taken_by_name() {
        let e = env();
        assert_eq!(state(&e.setup).unwrap(), State::Free);
        install(&e.setup, false).unwrap();
        assert_eq!(state(&e.setup).unwrap(), State::Ours);
        let t = env();
        t.put(&t.custom_path(), THEIRS);
        assert_eq!(
            state(&t.setup).unwrap(),
            State::Taken("their-picker".into())
        );
        let d = env();
        d.put(
            &d.setup.paths.system[0].join("defaults"),
            "{\n    (modifiers: [Super], key: \"semicolon\"): System(WorkspaceOverview),\n}\n",
        );
        assert_eq!(
            state(&d.setup).unwrap(),
            State::Taken("Workspace Overview".into())
        );
    }

    #[test]
    fn a_key_the_user_switched_off_is_free() {
        let e = env();
        e.put(
            &e.custom_path(),
            "{\n    (modifiers: [Super], key: \"semicolon\"): Disable,\n}\n",
        );
        assert_eq!(state(&e.setup).unwrap(), State::Free);
    }

    #[test]
    fn switching_off_gives_the_key_back_to_what_had_it() {
        let e = env();
        e.put(&e.custom_path(), THEIRS);
        install(&e.setup, true).unwrap();
        switch_off(&e.setup).unwrap();
        assert_eq!(e.custom(), THEIRS);
        assert!(!e.setup.receipt.exists());
    }

    #[test]
    fn switching_off_removes_a_binding_made_by_hand() {
        let e = env();
        e.put(&e.custom_path(), OURS);
        switch_off(&e.setup).unwrap();
        assert_eq!(state(&e.setup).unwrap(), State::Free);
    }

    #[test]
    fn switching_off_leaves_a_key_that_is_not_ours() {
        let e = env();
        e.put(&e.custom_path(), THEIRS);
        switch_off(&e.setup).unwrap();
        assert_eq!(e.custom(), THEIRS);
    }

    #[test]
    fn setting_the_key_up_answers_the_offer_and_a_refusal_does_not() {
        let e = env();
        install(&e.setup, false).unwrap();
        assert!(e.setup.answered());
        let t = env();
        t.put(&t.custom_path(), THEIRS);
        install(&t.setup, false).unwrap();
        assert!(!t.setup.answered());
    }
}
