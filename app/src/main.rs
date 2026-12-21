//! The terminal's macOS app: one Rune window with a tab per shell, each on its own PTY.
//!
//! `cargo run` opens the window. With `--features tooling`, `cargo run --features tooling --
//! --snap out.png --scene basics --realtime --settle` renders a scene headless; see `cargo xtask
//! snapshot`. `cargo run --release -- --bench` measures frame cost; see `bench`.
mod app;
mod bench;
mod blocks;
mod chrome;
mod config;
mod docker;
mod gitview;
mod groups;
mod hosts;
mod i18n;
mod input;
mod intent;
mod lock;
mod mux;
mod panes;
mod passwords;
mod paths;
mod picker;
mod projects;
#[cfg(any(test, feature = "tooling"))]
mod scenes;
mod services;
mod sysmon;
mod tab;
mod term;
mod vt;

use std::path::PathBuf;
use std::time::Duration;

use rune::{App, AppSpec, MenuItem, Tx};

// The background services under their old crate-root paths.
use services::{activity, bundle, frames, notify, pr, probe, process, shell, sound, startup, update};
// Configuration, input features and the block gutter under their old crate-root paths.
use blocks::gutter;
use config::{actions, fonts, keymap, settings, theme};
use input::{copymode, find, fuzzy, keys, links, quick, selection};

// The rest of the crate and the window tests reach the app's state and handlers from the root.
pub(crate) use app::*;

// The window tests (`tests/`) and some module tests reach these through the crate root.
#[cfg(test)]
use {
    actions::Action,
    panes::{Split, Tool},
    rune::{Key, KeyEvent},
    selection::{Selection, Unit},
    tab::Tab,
    theme::{cell_h, cell_w, p},
};

/// How long the PTY must stay quiet before a headless capture counts the screen as settled.
const QUIET: Duration = Duration::from_millis(400);

/// The terminal fonts, compiled in: their pages are mapped from the executable and shared, so
/// they cost no heap and the bundle carries one copy.
static FONTS: &[&[u8]] = &[
    include_bytes!("../fonts/JetBrainsMono-Regular.ttf"),
    include_bytes!("../fonts/JetBrainsMono-Bold.ttf"),
    include_bytes!("../fonts/JetBrainsMono-Italic.ttf"),
    include_bytes!("../fonts/JetBrainsMono-BoldItalic.ttf"),
    include_bytes!("../fonts/SymbolsNerdFontMono-Regular.ttf"),
];

/// The app's name, as the window and the menu bar show it.
const APP_NAME: &str = "Lena";

fn main() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some(mux::SUBCOMMAND) {
        let path = args.next().map_or_else(mux::socket_path, PathBuf::from);
        mux::server::main(path);
        return;
    }
    if std::env::args().any(|a| a == "--bench") {
        bench::run();
        return;
    }
    startup::begin();
    bundle::adopt_login_env();
    let spec = AppSpec {
        fonts: FONTS,
        families: (theme::FAMILY, theme::families_for(theme::FAMILY)),
        #[cfg(feature = "tooling")]
        scenes: scenes::SCENES,
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new(APP_NAME, SIZE, init, view)
    };
    let mut app = App::new(spec)
        // Lena ▸ Check for Updates…, under About. The title is in the language the system
        // prefers: the menu is built before the settings are read.
        .menu_item(
            MenuItem::new(crate::t!("menu.check-updates"), |s: &mut State, tx: &mut Tx| {
                app::perform(s, actions::Action::CheckUpdates, tx);
            })
            .id("check-for-updates"),
        )
        .titlebar(chrome::titlebar())
        .transparent(true)
        .on_ime(on_ime)
        .on_close(on_close)
        .on_visibility(on_visibility)
        .on_focus(on_focus)
        .on_frame_drawn(|_| startup::frame_drawn())
        .on_network_change(on_network_change)
        .settle_ready(Duration::from_secs(5), |s: &State| {
            s.tabs[s.active]
                .panes
                .iter()
                .all(|p| p.term.as_ref().is_none_or(|t| t.is_quiet(QUIET)))
        });
    if let Some(mut log) = frames::Log::open() {
        app = app.on_frame_encoded(move |f| log.record(f));
    }
    app.run();
}

#[cfg(test)]
mod tests;
