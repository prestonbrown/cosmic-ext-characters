//! Looks up UI strings in the Fluent files under `i18n/`.
//!
//! The strings load the first time one is asked for, which is the first show: nothing is
//! held while the service has never opened the popup.

use std::sync::LazyLock;

use i18n_embed::fluent::{FluentLanguageLoader, fluent_language_loader};
use i18n_embed::{DefaultLocalizer, LanguageLoader, Localizer};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "i18n/"]
struct Localizations;

pub static LANGUAGE_LOADER: LazyLock<FluentLanguageLoader> = LazyLock::new(|| {
    let loader: FluentLanguageLoader = fluent_language_loader!();
    loader
        .load_fallback_language(&Localizations)
        .expect("the fallback language loads");
    // Without this, every argument is wrapped in invisible direction marks.
    loader.set_use_isolating(false);
    loader
});

/// The text of a message, with optional `name = value` arguments.
#[macro_export]
macro_rules! fl {
    ($message_id:literal) => {{ i18n_embed_fl::fl!($crate::fl::LANGUAGE_LOADER, $message_id) }};
    ($message_id:literal, $($args:expr),*) => {{
        i18n_embed_fl::fl!($crate::fl::LANGUAGE_LOADER, $message_id, $($args), *)
    }};
}

/// Selects the user's languages from the ones that exist.
pub fn init() {
    let localizer: Box<dyn Localizer> =
        Box::from(DefaultLocalizer::new(&*LANGUAGE_LOADER, &Localizations));
    let requested = i18n_embed::DesktopLanguageRequester::requested_languages();
    if let Err(e) = localizer.select(&requested) {
        crate::log(&format!("i18n: could not select a language: {e}"));
    }
    LANGUAGE_LOADER.set_use_isolating(false);
}

/// The skin tone's name, 0 (default) to 5.
pub fn tone_name(tone: u8) -> String {
    match tone {
        0 => fl!("tone-0"),
        1 => fl!("tone-1"),
        2 => fl!("tone-2"),
        3 => fl!("tone-3"),
        4 => fl!("tone-4"),
        _ => fl!("tone-5"),
    }
}

/// The section title of Unicode group `g` (0 to 8).
pub fn group_title(g: usize) -> String {
    match g {
        0 => fl!("group-0"),
        1 => fl!("group-1"),
        2 => fl!("group-2"),
        3 => fl!("group-3"),
        4 => fl!("group-4"),
        5 => fl!("group-5"),
        6 => fl!("group-6"),
        7 => fl!("group-7"),
        _ => fl!("group-8"),
    }
}

/// The name of the viewer's symbol set with Fluent id `id`.
pub fn set_title(id: &str) -> String {
    match id {
        "set-arrows" => fl!("set-arrows"),
        "set-math" => fl!("set-math"),
        "set-currency" => fl!("set-currency"),
        "set-latin" => fl!("set-latin"),
        "set-punctuation" => fl!("set-punctuation"),
        "set-stars" => fl!("set-stars"),
        "set-letterlike" => fl!("set-letterlike"),
        "set-greek" => fl!("set-greek"),
        "set-box" => fl!("set-box"),
        _ => fl!("set-technical"),
    }
}

/// A line of a shortcut list: a group's title or what a key does, by Fluent id.
pub fn key_text(id: &str) -> String {
    LANGUAGE_LOADER.get(id)
}
