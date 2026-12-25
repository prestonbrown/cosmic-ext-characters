//! Picking a character: inserting it into the app below, copying it, and the viewer.

use cosmic::app::Task;

use super::route::{self, Delivery};
use super::{
    Characters, MenuRow, Message, PendingCopy, Popup, Target, ToastKind, now_secs, search_id,
};
use crate::focus::Lookup;
use crate::ipc::now_us;
use crate::log;
use crate::recents::Recents;
use crate::settings::Config;

/// What is remembered of a character once it has been delivered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    /// The character in its plain form.
    pub plain: String,
    /// The skin tone chosen for it along with this pick.
    pub tone: Option<u8>,
}

impl Characters {
    /// Inserts or copies the entry (with the tone it shows). Enter inserts
    /// unless the user chose to only copy; Ctrl+C always copies.
    pub(super) fn activate(&mut self, emoji: usize, keep_open: bool, copy: bool) -> Task<Message> {
        self.activate_toned(emoji, None, keep_open, copy)
    }

    /// `activate` with the tone the user has just chosen for this emoji, if any.
    fn activate_toned(
        &mut self,
        emoji: usize,
        chosen: Option<u8>,
        keep_open: bool,
        copy: bool,
    ) -> Task<Message> {
        // A second click may arrive after the first has closed the popup.
        let (Some(e), Some(p)) = (characters_data::get(emoji), &self.popup) else {
            return Task::none();
        };
        let tone = chosen.unwrap_or_else(|| p.config.tone_for(e.text()));
        let pick = Pick {
            plain: e.text().to_owned(),
            tone: chosen,
        };
        self.deliver(e.toned(tone), pick, keep_open, copy)
    }

    /// Enter or a click in the skin tone popover: saves the default tone, or picks one emoji in the
    /// tone chosen for it, which is saved when the pick is remembered; or runs the focused menu row.
    pub(super) fn choose(&mut self, keep_open: bool, copy: bool) -> Task<Message> {
        let Some(p) = &mut self.popup else {
            return Task::none();
        };
        let Some(chooser) = p.chooser.clone() else {
            return Task::none();
        };
        let copy_only = p.config.copy_only;
        if let Some(row) = chooser.row() {
            return self.handle(match row {
                MenuRow::ResetTones => Message::ResetTones,
                MenuRow::Insert => Message::SetCopyOnly(!copy_only),
                MenuRow::Shortcuts => Message::ToggleHelp,
            });
        }
        let Some(tone) = chooser.tone() else {
            return Task::none();
        };
        p.chooser = None;
        match chooser.target {
            Target::Default => {
                p.config.change(|c| c.default_tone = tone);
                cosmic::widget::text_input::focus(search_id())
            }
            Target::Own { emoji, .. } => {
                let Some(e) = characters_data::get(emoji) else {
                    return Task::none();
                };
                // For this popup only, until the pick is remembered.
                p.config.set_override(e.text(), tone);
                self.activate_toned(emoji, Some(tone), keep_open, copy)
            }
        }
    }

    /// Inserts or copies a symbol from the Unicode tables.
    pub(super) fn activate_symbol(
        &mut self,
        index: usize,
        keep_open: bool,
        copy: bool,
    ) -> Task<Message> {
        match characters_data::unicode::get(index) {
            Some(c) if self.popup.is_some() => {
                let text = c.ch().to_string();
                let pick = Pick {
                    plain: text.clone(),
                    tone: None,
                };
                self.deliver(text, pick, keep_open, copy)
            }
            _ => Task::none(),
        }
    }

    /// Inserts `text` into the app below, or copies it when `copy` says so or the user chose to
    /// only copy.
    pub(super) fn deliver(
        &mut self,
        text: String,
        pick: Pick,
        keep_open: bool,
        copy: bool,
    ) -> Task<Message> {
        let Some(p) = &self.popup else {
            return Task::none();
        };
        let (config, target) = (p.config.clone(), p.window.clone());
        let copy = copy || config.copy_only;
        if self.caret.panel.is_some() {
            return self.deliver_at_cursor(text, pick, target, keep_open, copy);
        }
        if !copy {
            return self.insert_into_app(text, pick, target, keep_open);
        }
        remember(&pick);
        log("copied");
        let copy = write_clipboard(&text);
        if keep_open {
            if let Some(p) = &mut self.popup {
                p.flash = true;
            }
            return copy;
        }
        // The write goes out before the surface that holds the keyboard is destroyed.
        let hide = self.hide();
        let toast = self.show_toast(text, ToastKind::Copied);
        copy.chain(Task::batch([hide, toast]))
    }

    /// Closes the popup and sends the text to the window under it. With `reopen` (Shift+Enter)
    /// the popup comes back afterwards.
    fn insert_into_app(
        &mut self,
        text: String,
        pick: Pick,
        target: Lookup,
        reopen: bool,
    ) -> Task<Message> {
        log("inserting");
        self.resume = reopen
            .then(|| self.popup.as_ref().map(Popup::snapshot))
            .flatten();
        let hide = self.hide();
        self.inserting = true;
        let send = cosmic::task::future(async move {
            let delivery = route::run(text.clone(), target).await;
            Message::Delivered {
                text,
                pick,
                reopen,
                delivery,
            }
        });
        Task::batch([hide, send])
    }

    /// The character is in the app, or has to be copied: remembers the pick, and reopens the popup where needed.
    pub(super) fn delivered(
        &mut self,
        text: String,
        pick: &Pick,
        reopen: bool,
        delivery: Delivery,
    ) -> Task<Message> {
        self.inserting = false;
        if !delivery.sensitive {
            remember(pick);
        }
        if delivery.copy {
            return self.copy_from_popup(PendingCopy { text, stay: reopen });
        }
        if reopen {
            return self.request_show(now_us());
        }
        self.resume = None;
        Task::none()
    }

    /// Nothing holds the keyboard, so the compositor would refuse a clipboard write now. The
    /// centered popup comes back, copies once it has the keyboard and then tells the user.
    pub(super) fn copy_from_popup(&mut self, pending: PendingCopy) -> Task<Message> {
        let hide = self.hide();
        self.pending_copy = Some(pending);
        Task::batch([hide, self.request_show(now_us())])
    }

    /// The popup that came back to copy has the keyboard.
    pub(super) fn copy_pending(&mut self, pending: PendingCopy) -> Task<Message> {
        log("copied, as it could not be inserted");
        let copy = write_clipboard(&pending.text);
        if pending.stay {
            if let Some(p) = &mut self.popup {
                p.flash = true;
            }
            return copy.chain(cosmic::widget::text_input::focus(search_id()));
        }
        let hide = self.hide();
        let toast = self.show_toast(pending.text, ToastKind::FailedCopied);
        copy.chain(Task::batch([hide, toast]))
    }

    /// Changes the saved settings, and the open popup's copy of them.
    pub(super) fn update_config(&mut self, change: impl Fn(&mut Config)) {
        Config::default().change(&change);
        if let Some(p) = &mut self.popup {
            change(&mut p.config);
        }
    }
}

/// Counts a pick for "Frequently used" and the viewer's recents, and saves the tone chosen with it.
pub(super) fn remember(pick: &Pick) {
    Recents::load(Recents::default_path()).record(&pick.plain, now_secs());
    if let Some(tone) = pick.tone {
        Config::default().change(|c| c.set_override(&pick.plain, tone));
    }
}

fn write_clipboard(text: &str) -> Task<Message> {
    cosmic::iced::clipboard::write_data(crate::clip::Transient(text.to_owned()))
}

/// Starts the character viewer as its own process, searching for `query`. The viewer is not a child
/// the service waits for: SIGCHLD is ignored (see `main::serve`), so it never lingers as a zombie.
pub(super) fn open_viewer(query: &str) {
    use std::os::unix::process::CommandExt;
    let spawned = std::env::current_exe().and_then(|exe| {
        let mut cmd = std::process::Command::new(exe);
        cmd.arg("viewer");
        if !query.trim().is_empty() {
            cmd.arg("--search").arg(query);
        }
        // SAFETY: the closure only calls `signal`, which is async-signal-safe.
        unsafe {
            cmd.pre_exec(|| {
                libc::signal(libc::SIGCHLD, libc::SIG_DFL);
                Ok(())
            });
        }
        cmd.stdin(std::process::Stdio::null()).spawn()
    });
    match spawned {
        Ok(_) => log("viewer started"),
        Err(e) => log(&format!("could not start the viewer: {e}")),
    }
}
