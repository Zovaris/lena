//! The caption over each pane: one mono row as tall as the sidebar's top strip with an icon for what runs, the program in
//! bold, where it runs (the folder, an agent's task, or the SSH host), its state, and the pane's
//! place in the tab as `1/2`. The focused pane's caption is brighter. The captions along the
//! window's top edge are its title bar, in one band with the sidebar's top strip: a press there
//! moves the window and a double press zooms it, as macOS does. Lower down, a press focuses the
//! pane and a double press zooms it. The setting "Pane captions" hides them; then the panes that do
//! not have focus dim instead.

use crate::chrome::tokens::{font, radius};
use rune::{El, el, icon, row, text};

use crate::State;
use crate::chrome::{Kind, icons, kind, mono};
use crate::intent::{Intent, Intents};
use crate::panes::{Pane, PaneKind, Rect};
use crate::tab::tilde;
use crate::theme::{CAPTION_H, Rgb, color, p};

/// What a native panel puts in its caption: the parts after the program, in place of the folder,
/// and the parts before the position.
pub type Extra = (Vec<El>, Vec<El>);

/// The caption of `pane`, the `at`th of `of` panes in its tab, at `rect` (the pane's whole
/// rectangle) in the body, with what a native panel adds (`extra`, see [`Extra`]).
pub fn view(pane: &Pane, rect: Rect, at: usize, of: usize, focused: bool, extra: Option<Extra>) -> El {
    let caption = row_view(pane, rect, at, of, focused, extra);
    if rect[1] <= 0.0 {
        return caption.window_drag();
    }
    let id = pane.id;
    caption
        .on_press(move |s: &mut State, tx: &mut rune::Tx| s.ask(Intent::FocusPane(s.active, id), tx))
        .on_double_press(crate::chrome::ask(Intent::ZoomPane(id)))
}

fn row_view(pane: &Pane, rect: Rect, at: usize, of: usize, focused: bool, extra: Option<Extra>) -> El {
    let pal = p();
    let (strong, soft) = if focused {
        (pal.fg, pal.dim)
    } else {
        (pal.dim, pal.faint)
    };
    let k = kind(pane);
    let ssh = k == Kind::Ssh;
    let glyph_ink = match () {
        _ if ssh => pal.ssh,
        _ if focused => crate::theme::chrome().brand,
        _ => pal.faint,
    };
    let (program, context) = heading(pane);
    let a = pane.activity();
    let state = if a.waiting || (a.agent.is_some() && a.reason.is_some()) {
        Some(
            row()
                .key(format!("caption-waiting-{}", pane.id))
                .gap(6.0)
                .center_y()
                .child(el().w(7.0).h(7.0).radius(radius::pill(7.0)).fill(color(pal.warn)))
                .child(
                    text(crate::t!("caption.waiting-for-you"))
                        .font(mono(font::LABEL, 400.0))
                        .color(color(pal.warn))
                        .max_lines(1),
                ),
        )
    } else if a.running && k == Kind::Shell {
        Some(
            icon(&icons::LOADER_CIRCLE, 13.0)
                .key(format!("caption-spinner-{}", pane.id))
                .color(color(soft))
                .looping(rune::LoopSpec::rotation(1.0)),
        )
    } else {
        None
    };
    let id = pane.id;
    // A native panel puts its header here: the git view its branch, upstream and pull request,
    // Docker its context and how many containers run.
    let context = if extra.is_some() { None } else { context };
    let (git_left, git_right) = extra.unwrap_or_default();
    row()
        .key(format!("caption-{id}"))
        .absolute(rect[0], rect[1])
        .size(rect[2], CAPTION_H)
        .pl(14.0)
        .pr(12.0)
        .gap(8.0)
        .center_y()
        .fill(color(pal.bar))
        .border_sides([0.0, 0.0, 1.0, 0.0], color(pal.line))
        .clip_rounded(0.0)
        .label(crate::t!("chrome.focus-named", name = program))
        .child(icon(glyph(k), 13.0).color(color(glyph_ink)).icon_stroke_scale(0.875))
        .child(
            text(program)
                .font(mono(font::LABEL, 700.0))
                .color(color(strong))
                .max_lines(1),
        )
        .children(context.map(|c| {
            let ink: Rgb = if ssh { pal.ssh } else { soft };
            text(c)
                .key(format!("caption-context-{id}"))
                .font(mono(font::LABEL, 400.0))
                .color(color(ink))
                .truncate_head()
                .shrink()
        }))
        .children(git_left)
        .child(el().grow(1.0))
        .children(state)
        .children(git_right)
        .child(
            text(format!("{at}/{of}"))
                .key(format!("caption-position-{id}"))
                .font(mono(font::LABEL, 400.0))
                .color(color(soft))
                .max_lines(1),
        )
}

fn glyph(k: Kind) -> &'static rune::Icon {
    match k {
        Kind::Shell => &icons::SQUARE_TERMINAL,
        Kind::Editor => &icons::FILE_CODE,
        Kind::Agent => &icons::SPARKLES,
        Kind::Docker => &icons::CONTAINER,
        Kind::Ssh => &icons::SERVER,
        Kind::Git => &icons::GIT_BRANCH,
        Kind::System => &icons::GAUGE,
    }
}

/// What the caption names: the program (the command in short, else the shell's name), and
/// where it runs: an agent's task, the SSH host, or the folder.
pub fn heading(pane: &Pane) -> (String, Option<String>) {
    let place = &pane.place;
    if let PaneKind::Tool(tool) = pane.kind {
        return (tool.name().into(), pane.start_in.as_deref().map(tilde));
    }
    if let Some(agent) = &pane.activity().agent {
        let at = agent.title.clone().or_else(|| pane.cwd().map(tilde));
        return (agent.name.clone(), at);
    }
    let command = place.command.as_deref().and_then(crate::probe::short_command);
    let program = command.or_else(|| place.program.clone()).unwrap_or_else(shell);
    let at = match &place.ssh {
        Some(host) => Some(host.clone()),
        None => pane.cwd().map(tilde),
    };
    (program, at)
}

/// The login shell's name.
pub fn shell() -> String {
    std::env::var("SHELL")
        .ok()
        .and_then(|s| s.rsplit('/').next().map(str::to_string))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "shell".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::{Activity, Agent};
    use crate::probe::Place;
    use std::path::PathBuf;

    #[test]
    fn a_caption_names_the_program_and_where_it_runs() {
        let mut pane = crate::tab::Tab::new(Vec::new(), None, (10, 2)).panes.remove(0);
        pane.place = Place {
            cwd: Some(PathBuf::from("/srv/app")),
            program: Some("bun".into()),
            command: Some("bun run dev".into()),
            ..Place::default()
        };
        assert_eq!(heading(&pane), ("bun run dev".into(), Some("/srv/app".into())));
        pane.place.ssh = Some("mini".into());
        pane.place.command = Some("ssh mini".into());
        assert_eq!(heading(&pane).1.as_deref(), Some("mini"));
        pane.place.ssh = None;
        pane.set_activity(Activity {
            agent: Some(Agent {
                name: "claude".into(),
                title: Some("Fix invoice rounding".into()),
            }),
            ..Activity::default()
        });
        assert_eq!(heading(&pane), ("claude".into(), Some("Fix invoice rounding".into())));
    }
}
