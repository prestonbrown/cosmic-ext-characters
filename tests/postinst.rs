//! The package's post-install script, run against stand-ins for every program that would reach a
//! session: it starts the service only where someone is logged in to COSMIC on this machine.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

const AUTOSTART: &str = "io.github.prestonbrown.cosmic-ext-characters.desktop";

struct Machine {
    users: &'static str,
    cosmic: bool,
    display: bool,
    chroot: bool,
    container: bool,
    autostart_off: bool,
}

const LOGGED_IN: Machine = Machine {
    users: "1000 alice active",
    cosmic: true,
    display: true,
    chroot: false,
    container: false,
    autostart_off: false,
};

fn stub(dir: &Path, name: &str, body: &str) {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Runs the script and returns what it did as the user, one program call a line.
fn run(machine: Machine, args: &[&str], dpkg_root: &str) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    let home = dir.path().join("home");
    let calls = dir.path().join("calls");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(home.join(".config/autostart")).unwrap();
    if machine.autostart_off {
        fs::write(
            home.join(".config/autostart").join(AUTOSTART),
            "Hidden=true\n",
        )
        .unwrap();
    }
    let status = |yes: bool| if yes { "exit 0" } else { "exit 1" };
    let users = match machine.users {
        "" => "true".to_owned(),
        line => format!("echo '{line}'"),
    };
    stub(&bin, "loginctl", &users);
    stub(&bin, "pgrep", status(machine.cosmic));
    stub(&bin, "ischroot", status(machine.chroot));
    stub(&bin, "systemd-detect-virt", status(machine.container));
    stub(
        &bin,
        "getent",
        &format!("echo 'alice:x:1000:1000::{}:/bin/sh'", home.display()),
    );
    let environment = if machine.display {
        "echo WAYLAND_DISPLAY=wayland-1"
    } else {
        "echo LANG=C"
    };
    stub(
        &bin,
        "runuser",
        &format!(
            "while [ \"$1\" != -- ]; do shift; done; shift\n\
             while [ \"$1\" != systemctl ] && [ \"$1\" != systemd-run ] && [ \"${{1##*/}}\" != cosmic-ext-characters ]; do shift; done\n\
             case \"$*\" in *show-environment*) {environment} ;; *) echo \"$*\" >> '{}' ;; esac",
            calls.display()
        ),
    );
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("debian/cosmic-ext-characters.postinst");
    let out = Command::new("sh")
        .arg(script)
        .args(args)
        .env_clear()
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("DPKG_ROOT", dpkg_root)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    fs::read_to_string(&calls)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_logged_in_user_gets_the_old_service_stopped_and_the_new_one_started() {
    let calls = run(LOGGED_IN, &["configure", "0.1.0"], "");
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0], "/usr/bin/cosmic-ext-characters quit");
    assert!(calls[1].starts_with("systemd-run --user "), "{calls:?}");
    assert!(
        calls[1].ends_with(" /usr/bin/cosmic-ext-characters serve"),
        "{calls:?}"
    );
}

#[test]
fn nothing_is_touched_without_a_cosmic_session_to_start_in() {
    for machine in [
        Machine {
            users: "",
            ..LOGGED_IN
        },
        Machine {
            cosmic: false,
            ..LOGGED_IN
        },
        Machine {
            display: false,
            ..LOGGED_IN
        },
    ] {
        assert_eq!(run(machine, &["configure"], ""), Vec::<String>::new());
    }
}

#[test]
fn a_chroot_a_container_and_another_root_are_left_alone() {
    let none = Vec::<String>::new();
    assert_eq!(
        run(
            Machine {
                chroot: true,
                ..LOGGED_IN
            },
            &["configure"],
            ""
        ),
        none
    );
    assert_eq!(
        run(
            Machine {
                container: true,
                ..LOGGED_IN
            },
            &["configure"],
            ""
        ),
        none
    );
    assert_eq!(run(LOGGED_IN, &["configure"], "/mnt/image"), none);
}

#[test]
fn a_user_who_switched_the_autostart_off_is_left_alone() {
    let machine = Machine {
        autostart_off: true,
        ..LOGGED_IN
    };
    assert_eq!(run(machine, &["configure"], ""), Vec::<String>::new());
}

#[test]
fn only_configuring_starts_anything() {
    assert_eq!(run(LOGGED_IN, &["abort-upgrade"], ""), Vec::<String>::new());
}
