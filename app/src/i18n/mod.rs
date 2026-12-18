//! The chrome's text in the user's language.
//!
//! The catalogs are `app/locales/app/<id>.json`, one flat object of key to message per locale
//! (English, `en`, is the source and the fallback); `build.rs` turns them into tables that are
//! compiled in, so a lookup is an index into a static string and a key that does not exist fails
//! the build. Messages take `{{name}}` placeholders, and a key with `.one` and `.other` forms is a
//! plural. See "Adding a language" in `AGENTS.md`.
//!
//! - [`t!`](crate::t)`("key")` is the `&'static str` for `key`; `t!("key", name = value)` fills
//!   its placeholders into a `String`.
//! - [`tn!`](crate::tn)`("key", count)` picks the plural form for `count` and fills `{{count}}`
//!   (and any other arguments).

use std::sync::OnceLock;

pub use rune_i18n::{I18n, Key, PluralKey};

mod catalog {
    include!(concat!(env!("OUT_DIR"), "/i18n.rs"));
}

pub use catalog::{KEYS, PLURALS};

/// The app's translator; [`set`] picks its language.
pub static I18N: I18n = I18n::new(&catalog::CATALOG);

/// The `language` setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    /// The first of macOS's preferred languages the app has, else English.
    #[default]
    System,
    En,
    Es,
}

impl Language {
    pub const ALL: [Language; 3] = [Language::System, Language::En, Language::Es];

    /// The value of the `language` setting.
    pub fn key(self) -> &'static str {
        match self {
            Language::System => "system",
            Language::En => "en",
            Language::Es => "es",
        }
    }

    pub fn from_key(key: &str) -> Option<Language> {
        Language::ALL.into_iter().find(|l| l.key() == key)
    }

    /// Its name in the settings: each language in itself, so anyone can find their own.
    pub fn label(self) -> &'static str {
        match self {
            Language::System => crate::t!("settings.language.system"),
            Language::En => "English",
            Language::Es => "Español",
        }
    }

    /// The catalog locale it shows.
    fn locale(self) -> usize {
        match self {
            Language::System => system(),
            Language::En => 0,
            Language::Es => I18N.find_locale("es").unwrap_or(0),
        }
    }
}

/// The locale macOS's preferred languages pick, read once.
fn system() -> usize {
    static SYSTEM: OnceLock<usize> = OnceLock::new();
    *SYSTEM.get_or_init(|| {
        // Tests never ask the machine: they run as if macOS preferred English.
        #[cfg(test)]
        let preferred = vec![String::from("en")];
        #[cfg(not(test))]
        let preferred = rune_i18n::system_languages();
        I18N.negotiate(preferred.iter().map(String::as_str))
    })
}

/// Shows the chrome in `language` from the next frame on.
pub fn set(language: Language) {
    I18N.set_locale(language.locale());
}

/// The message for `key`; `t!("key", name = value)` fills its `{{name}}` placeholders.
#[macro_export]
macro_rules! t {
    ($key:literal) => {{
        const KEY: $crate::i18n::Key = $crate::i18n::Key::named($crate::i18n::KEYS, $key);
        $crate::i18n::I18N.text(KEY)
    }};
    ($key:literal, $($name:ident = $value:expr),+ $(,)?) => {{
        const KEY: $crate::i18n::Key = $crate::i18n::Key::named($crate::i18n::KEYS, $key);
        $crate::i18n::I18N.format(KEY, &[$((stringify!($name), &$value as &dyn ::std::fmt::Display)),+])
    }};
}

/// The plural message `key.<form>` for `count`, with `{{count}}` and any other placeholders
/// filled in.
#[macro_export]
macro_rules! tn {
    ($key:literal, $count:expr $(, $name:ident = $value:expr)* $(,)?) => {{
        const KEY: $crate::i18n::PluralKey = $crate::i18n::PluralKey::named($crate::i18n::PLURALS, $key);
        $crate::i18n::I18N.plural_format(KEY, ($count) as u64, &[$((stringify!($name), &$value as &dyn ::std::fmt::Display)),*])
    }};
}

#[cfg(test)]
mod tests;
