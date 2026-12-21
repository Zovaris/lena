//! The hub's Help page: the keys to get started, what shell integration does and whether it is
//! on, how to change a shortcut, and links to the docs. The search keeps the topics whose
//! title, text or shortcuts match.

use crate::chrome::tokens::{font, radius};
use rune::{El, Tx, icon, row, text};

use super::{empty_line, shortcut_row};
use crate::State;
use crate::actions::{ACTIONS, Action, Entry};
use crate::chrome::controls::button;
use crate::chrome::{icons, mono, ui};
use crate::panes::Split;
use crate::theme::{color, p};

/// Where the docs live.
const DOCS: &str = "https://github.com/Zovaris/lena/blob/main/docs/";

/// The actions the getting-started topic lists.
const START: [Action; 6] = [
    Action::NewTab,
    Action::Split(Split::Right),
    Action::RecentProjects,
    Action::Projects,
    Action::Palette,
    Action::Settings,
];

/// A link to a doc: its file and its title's message.
fn links() -> [(&'static str, &'static str, &'static str); 3] {
    [
        ("keybindings", "keybindings.md", crate::t!("hub.help.doc-keys")),
        ("shell", "shell-integration.md", crate::t!("hub.help.doc-shell")),
        ("sessions", "multiplexer.md", crate::t!("hub.help.doc-sessions")),
    ]
}

/// Whether `query` is found, ignoring case, in any of `texts`.
fn hit(query: &str, texts: &[&str]) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty() || texts.iter().any(|t| t.to_lowercase().contains(&q))
}

/// The topics matching `query`.
pub fn view(s: &State, query: &str) -> El {
    let mut topics: Vec<El> = Vec::new();
    let start: Vec<&'static Entry> = START
        .iter()
        .filter_map(|a| ACTIONS.iter().find(|e| e.action == *a))
        .collect();
    let mut start_texts: Vec<&str> = vec![crate::t!("hub.help.start"), crate::t!("hub.help.start.about")];
    start_texts.extend(start.iter().map(|e| e.name()));
    if hit(query, &start_texts) {
        topics.push(topic(
            "start",
            crate::t!("hub.help.start"),
            crate::t!("hub.help.start.about"),
            rune::col()
                .w_full()
                .children(start.into_iter().map(|e| shortcut_row("hub-start", e))),
        ));
    }
    let shell = (crate::t!("hub.help.shell"), crate::t!("hub.help.shell.about"));
    if hit(query, &[shell.0, shell.1, "OSC 133", "OSC 7"]) {
        let state = if s.settings.shell_integration {
            crate::t!("hub.help.shell.on")
        } else {
            crate::t!("hub.help.shell.off")
        };
        let action = row()
            .w_full()
            .gap(12.0)
            .center_y()
            .child(
                text(state)
                    .key("hub-shell-state")
                    .font(ui(font::LABEL, 500.0))
                    .color(color(if s.settings.shell_integration {
                        p().dim
                    } else {
                        p().warn
                    }))
                    .grow(1.0)
                    .shrink(),
            )
            .child(
                button("hub-shell-settings", crate::t!("hub.help.shell.settings"))
                    .build()
                    .on_press(|s: &mut State, _: &mut Tx| {
                        s.open_settings();
                        s.section = crate::chrome::settings_view::Section::Terminal;
                    }),
            );
        topics.push(topic("shell", shell.0, shell.1, action));
    }
    let keys = (crate::t!("hub.help.keys"), crate::t!("hub.help.keys.about"));
    if hit(query, &[keys.0, keys.1, "keybind"]) {
        let example = rune::col()
            .key("hub-keys-example")
            .w_full()
            .px(12.0)
            .py(10.0)
            .gap(3.0)
            .radius(radius::MD)
            .fill(color(p().raised))
            .children(
                ["keybind = cmd+e = split_right", "keybind = cmd+k = none"]
                    .into_iter()
                    .map(|l| text(l).font(mono(font::CAPTION, 400.0)).color(color(p().fg))), // i18n: verbatim
            );
        topics.push(topic("keys", keys.0, keys.1, example));
    }
    let links = links();
    let mut doc_texts: Vec<&str> = vec![crate::t!("hub.help.docs")];
    doc_texts.extend(links.iter().map(|l| l.2));
    if hit(query, &doc_texts) {
        let rows = rune::col()
            .w_full()
            .children(links.into_iter().map(|(key, file, title)| {
                let url = format!("{DOCS}{file}");
                row()
                    .key(format!("hub-doc-{key}"))
                    .w_full()
                    .h(30.0)
                    .px(8.0)
                    .gap(10.0)
                    .radius(radius::MD)
                    .center_y()
                    .role("link")
                    .label(title)
                    .hover(color(p().hover))
                    .on_press(move |_: &mut State, tx: &mut Tx| {
                        let _ = tx.open_url(&url);
                    })
                    .child(
                        icon(&icons::EXTERNAL_LINK, 14.0)
                            .color(color(p().faint))
                            .icon_stroke_scale(0.875),
                    )
                    .child(text(title).font(ui(font::LABEL, 400.0)).color(color(p().fg)).grow(1.0))
                    .child(text(file).font(mono(font::CAPTION, 400.0)).color(color(p().faint)))
            }));
        topics.push(topic("docs", crate::t!("hub.help.docs"), "", rows));
    }
    let empty = topics
        .is_empty()
        .then(|| empty_line("hub-help-empty", crate::t!("hub.help.none")));
    rune::col().w_full().gap(22.0).pr(6.0).children(topics).children(empty)
}

/// A topic: its title, a paragraph and what goes under it.
fn topic(key: &str, title: &str, about: &str, body: El) -> El {
    let mut col = rune::col()
        .key(format!("hub-topic-{key}"))
        .w_full()
        .gap(8.0)
        .child(text(title.to_string()).font(ui(font::BODY, 600.0)).color(color(p().fg)));
    if !about.is_empty() {
        col = col.child(
            text(about.to_string())
                .wrap()
                .w_full()
                .font(ui(font::LABEL, 400.0))
                .color(color(p().dim)),
        );
    }
    col.child(body)
}

#[cfg(test)]
mod tests {
    use super::hit;

    #[test]
    fn the_search_ignores_case_and_an_empty_one_keeps_all() {
        assert!(hit("", &["x"]));
        assert!(hit("osc", &["OSC 133"]));
        assert!(!hit("zz", &["OSC 133"]));
    }
}
