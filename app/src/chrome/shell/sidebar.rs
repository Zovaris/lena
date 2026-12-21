//! The sidebar: the tabs one per line under their groups (see `groups`). A group's header
//! names it (a double-click renames it), says its branch or host, collapses it with its
//! chevron (then shows what its tabs are doing as dots), and closes it with every tab in it. A
//! tab with splits lists its panes under it, open while it is active. Tabs drag onto another
//! tab or header to move there. The top strip holds the window buttons and moves the window.

use crate::chrome::Surface;
use crate::chrome::tokens::{font, radius};
use rune::{El, el, icon, row, text, text_input};

use crate::State;
use crate::activity::AgentState;
use crate::chrome::controls::{icon_box, icon_button, keycap};
use crate::chrome::{SIDEBAR_W, TOP, activity_mark, hover_preview, icons, kind_icon, label, mono, ui};
use crate::chrome::{agents, ask, list};
use crate::groups::{GroupId, Origin};
use crate::intent::{Intent, Intents};
use crate::panes::Pane;
use crate::tab::Tab;
use crate::theme::{color, p};

const ROW_H: f32 = 30.0;
/// A row with an agent's run under its title.
const AGENT_ROW_H: f32 = 46.0;
const PANE_H: f32 = 26.0;
const GROUP_H: f32 = 26.0;
/// Side of a row's close button.
const CLOSE: f32 = 18.0;
/// The sidebar's one horizontal step: the list's inset from its edges, and each row's padding
/// inside that, so every row's trailing content ends `2 × PAD` in from the sidebar's edge.
const PAD: f32 = 8.0;

/// What a tab row carries while it is dragged: the tab's index.
#[derive(Clone, Copy, Debug)]
pub struct TabDrag(pub crate::tab::TabId);

/// The sidebar. While `covered` in part by an overlay its rows are hidden, so no cut-off letters
/// show beside the overlay.
pub fn view(s: &State, covered: bool) -> El {
    let shown = if covered { 0.0 } else { 1.0 };
    // The window buttons, then the sidebar's toggle where the tab bar has it; the rest moves the
    // window. Its hairline continues the one under the panes' top captions, closing one title
    // band across the window.
    let line = if s.captions_shown() { p().line } else { p().bar };
    let strip = row()
        .key("sidebar-top")
        .w_full()
        .h(TOP)
        .pl(crate::chrome::LIGHTS_W)
        .pr(6.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], color(line))
        .window_drag()
        .child(crate::chrome::toggle_sidebar(true));
    let groups: Vec<El> = if s.settings.group_tabs {
        s.groups
            .arrange(&s.tabs)
            .into_iter()
            .enumerate()
            .map(|(at, (id, tabs))| group_view(s, at, id, &tabs))
            .collect()
    } else {
        vec![
            rune::col()
                .w_full()
                .px(PAD)
                .pt(2.0)
                .children((0..s.tabs.len()).flat_map(|i| tab_rows(s, i, None))),
        ]
    };
    let new_tab = row()
        .key("new-tab")
        .h(ROW_H)
        .mx(PAD)
        .px(PAD)
        .gap(8.0)
        .radius(radius::MD)
        .center_y()
        .hover(color(p().hover))
        .label(crate::t!("sidebar.new-tab"))
        .on_press(crate::chrome::intent(crate::actions::Action::NewTab))
        .child(icon_box(icon(&icons::PLUS, 14.0).color(color(p().faint))))
        .child(
            text(crate::t!("sidebar.new-tab"))
                .font(ui(font::BODY, 400.0))
                .color(color(p().faint))
                .grow(1.0),
        )
        .child(keycap("⌘T"));
    rune::col()
        .key("sidebar")
        .w(SIDEBAR_W)
        .h_full()
        .surface()
        .border_sides([0.0, 1.0, 0.0, 0.0], color(p().line))
        .clip_rounded(0.0)
        .child(strip)
        .child(
            // The tabs scroll with the wheel when the window is too short for all of them.
            rune::col()
                .key("sidebar-tabs")
                .opacity(shown)
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default())
                .child(
                    rune::col()
                        .w_full()
                        .children(groups)
                        .child(el().h(4.0))
                        .child(new_tab)
                        .child(el().h(8.0)),
                ),
        )
        .child(footer().opacity(shown))
}

/// The sidebar's foot: the palette, hosts and passwords on the left, the shortcuts and the
/// settings on the right.
fn footer() -> El {
    use crate::actions::Action;
    let run =
        |key, label, glyph, action: Action| icon_button(key, label, glyph).on_press(crate::chrome::intent(action));
    row()
        .key("sidebar-foot")
        .w_full()
        .h(40.0)
        .px(PAD)
        .gap(2.0)
        .center_y()
        .child(run(
            "palette",
            crate::t!("chrome.command-palette"),
            &icons::SEARCH,
            Action::Palette,
        ))
        .child(run(
            "hosts",
            crate::t!("sidebar.connect-to-host"),
            &icons::SERVER,
            Action::Connect,
        ))
        .child(run(
            "passwords",
            crate::t!("sidebar.paste-password"),
            &icons::KEY_ROUND,
            Action::PastePassword,
        ))
        .child(el().grow(1.0))
        .child(run(
            "shortcuts",
            crate::t!("sidebar.keyboard-shortcuts"),
            &icons::KEYBOARD,
            Action::Help,
        ))
        .child(
            icon_button("settings", crate::t!("chrome.settings"), &icons::SETTINGS)
                .on_press(crate::chrome::intent(crate::actions::Action::Settings)),
        )
}

/// The branch (and worktree) of the group's repository, as one of its tabs last saw it.
fn branch(s: &State, origin: Option<&Origin>, tabs: &[usize]) -> Option<String> {
    let git = tabs.iter().find_map(|&i| {
        let git = s.tabs[i].place.git.as_ref()?;
        match origin {
            Some(Origin::Repo(root)) if *root != git.root => None,
            Some(Origin::Host(_) | Origin::Folder(_) | Origin::Home) => None,
            _ => Some(git),
        }
    })?;
    Some(match &git.worktree {
        Some(wt) => format!("{} · {wt}", git.branch),
        None => git.branch.clone(),
    })
}

/// The folder hint after a row's title: nothing while the pane sits at its group's root, else
/// the folder's last name, or the repository's name when it is in another one. With no group
/// (grouping off), every row says where it is.
pub fn hint(pane: &Pane, origin: Option<&Origin>, grouped: bool) -> Option<String> {
    if pane.place.ssh.is_some() || matches!(pane.kind, crate::panes::PaneKind::Tool(_)) {
        return None;
    }
    let cwd = pane.cwd()?;
    let last = || cwd.file_name().map(|n| n.to_string_lossy().into_owned());
    let git = pane.place.git.as_ref();
    if !grouped {
        return git.map(|g| g.repo.clone()).or_else(|| Some(crate::tab::tilde(cwd)));
    }
    match origin {
        Some(Origin::Repo(root)) => match git {
            Some(g) if g.root != *root => Some(g.repo.clone()),
            _ if cwd == root.as_path() => None,
            _ => last(),
        },
        Some(Origin::Home) if Some(cwd) == crate::tab::home().as_deref() => None,
        Some(Origin::Folder(dir)) if cwd == dir.as_path() => None,
        Some(Origin::Host(_)) => None,
        _ => last(),
    }
}

/// The dots a collapsed group shows for its tabs: an agent waiting, output not seen, or a
/// spinner while a command runs.
fn group_marks(s: &State, id: GroupId, tabs: &[usize]) -> Vec<El> {
    let panes = || tabs.iter().flat_map(|&i| s.tabs[i].panes.iter());
    let dot = |c, key: String| el().key(key).w(7.0).h(7.0).radius(radius::pill(7.0)).fill(color(c));
    let mut marks = Vec::new();
    if panes().any(|p| p.activity().waiting) {
        marks.push(dot(p().warn, format!("group-waiting-{id}")));
    }
    if panes().any(|p| p.activity().unseen_output) {
        marks.push(dot(p().cyan, format!("group-unseen-{id}")));
    }
    if marks.is_empty() && panes().any(|p| p.activity().running) {
        marks.push(
            icon(&icons::LOADER_CIRCLE, 13.0)
                .key(format!("group-spinner-{id}"))
                .color(color(p().faint))
                .looping(rune::LoopSpec::rotation(1.0)),
        );
    }
    marks
}

fn group_view(s: &State, at: usize, id: GroupId, tabs: &[usize]) -> El {
    let group = s.groups.get(id);
    let name = group.map_or_else(
        || crate::t!("chrome.group-other").to_string(),
        |g| g.shown_name().to_string(),
    );
    let origin = group.and_then(|g| g.origin.as_ref());
    let collapsed = group.is_some_and(|g| g.collapsed);
    let renaming = s.groups.renaming.as_ref().filter(|r| r.id == id);
    // Shown while the pointer is on the header, or while the group is collapsed.
    let chevron = el()
        .key(format!("group-toggle-{id}"))
        .w(16.0)
        .h(16.0)
        .radius(radius::SM)
        .center()
        .hover(color(p().hover))
        .group_opacity(if collapsed { 1.0 } else { 0.0 }, 1.0)
        .label(if collapsed {
            crate::t!("sidebar.expand", name = name)
        } else {
            crate::t!("sidebar.collapse", name = name)
        })
        .on_press(ask(Intent::ToggleGroup(id)))
        .child(
            icon(
                if collapsed {
                    &icons::CHEVRON_RIGHT
                } else {
                    &icons::CHEVRON_DOWN
                },
                12.0,
            )
            .color(color(p().faint)),
        );
    let title = match renaming {
        Some(r) => text_input(&r.edit, ui(font::LABEL, 600.0))
            .key("group-rename")
            .single_line()
            .grow(1.0)
            .shrink()
            .px(4.0)
            .radius(radius::SM)
            .border(1.0, color(p().line2))
            .color(color(p().fg))
            .label(crate::t!("sidebar.group-name"))
            .on_edit(|s: &mut State| &mut s.groups.renaming.as_mut().expect("renaming").edit)
            .on_submit(ask(Intent::FinishRename)),
        None => text(name.clone())
            .key(format!("group-name-{id}"))
            .font(ui(font::LABEL, 600.0))
            .color(color(p().dim))
            .max_lines(1)
            .on_double_press(ask(Intent::StartRename(id))),
    };
    let meta = |glyph: Option<&'static rune::Icon>, label: String, ink| {
        row()
            .gap(4.0)
            .center_y()
            .shrink()
            .children(glyph.map(|g| icon(g, 12.0).color(color(ink))))
            .child(
                text(label)
                    .font(mono(font::LABEL, 400.0))
                    .color(color(ink))
                    .max_lines(1)
                    .shrink(),
            )
    };
    let end = if renaming.is_some() {
        None
    } else if collapsed {
        Some(row().gap(6.0).center_y().children(group_marks(s, id, tabs)))
    } else {
        match origin {
            Some(Origin::Host(_)) => Some(meta(Some(&icons::SERVER), "ssh".into(), p().ssh)),
            Some(Origin::Home) => Some(meta(None, "~".into(), p().faint)),
            _ => branch(s, origin, tabs).map(|b| meta(Some(&icons::GIT_BRANCH), b, p().faint)),
        }
    };
    let close = (id != 0).then(|| {
        el().key(format!("group-close-{id}"))
            .w(CLOSE)
            .h(CLOSE)
            .radius(radius::SM)
            .center()
            .hover(color(p().line2))
            .label(crate::t!("chrome.close-named", name = name))
            .on_press(ask(Intent::CloseGroup(id)))
            .child(icon(&icons::X, 12.0).color(color(p().dim)))
    });
    let close = close.map(|c| trailing(c, GROUP_H, p().bar));
    let header = row()
        .key(format!("group-{at}"))
        .h(GROUP_H)
        .px(PAD)
        .gap(6.0)
        .center_y()
        .hover_group()
        .label(name)
        .on_payload_drop_as(move |s: &mut State, d: &TabDrag, _, tx: &mut rune::Tx| {
            let Some(tab) = s.tab_at(d.0) else { return };
            s.ask(
                Intent::MoveTab {
                    tab,
                    to: id,
                    before: None,
                },
                tx,
            )
        })
        .child(title)
        .child(chevron)
        .child(el().grow(1.0))
        .children(end)
        .children(close);
    // A collapsed group still shows its active tab, so the active tab is always in sight.
    let shown = tabs
        .iter()
        .copied()
        .filter(|&i| !collapsed || i == s.active)
        .flat_map(|i| tab_rows(s, i, Some(origin)));
    rune::col()
        .w_full()
        .px(PAD)
        .pt(if at == 0 { 2.0 } else { 14.0 })
        .child(header)
        .children(shown)
}

/// `button` over the end of a row `h` high, on a plate of the row's `under` fill, shown while
/// the pointer is on the row: it takes no room at rest, so every row's trailing marks, labels
/// and keycaps end on one edge, `2 × PAD` in from the sidebar's.
fn trailing(button: El, h: f32, under: crate::theme::Rgb) -> El {
    el().absolute_frac(1.0, 0.0)
        .offset(-(CLOSE + 4.0), (h - CLOSE) / 2.0)
        .radius(radius::SM)
        .fill(color(under))
        .group_opacity(0.0, 1.0)
        .child(button)
}

/// Whether the sidebar lists tab `i`'s panes under it.
fn panes_open(s: &State, i: usize) -> bool {
    let tab = &s.tabs[i];
    tab.splits() > 1 && tab.group.expanded.unwrap_or(i == s.active)
}

/// Tab `i`'s row, then its panes' rows behind a guide line while they are open. `group` is the
/// tab's group's origin, `None` while tabs are not grouped.
fn tab_rows(s: &State, i: usize, group: Option<Option<&Origin>>) -> Vec<El> {
    let mut rows = vec![tab_row(s, i, group)];
    if panes_open(s, i) {
        let tab = &s.tabs[i];
        rows.push(
            rune::col()
                .key(format!("panes-of-{i}"))
                .w_full()
                .ml(15.0)
                .my(2.0)
                .pl(8.0)
                .border_sides([0.0, 0.0, 0.0, 1.0], color(p().line2))
                .children(
                    tab.layout
                        .all()
                        .into_iter()
                        .filter(|&id| tab.layout.hidden != Some(id))
                        .map(|id| pane_row(s, i, tab, id, group)),
                ),
        );
    }
    rows
}

/// A hint's text after a title: mono, faint, cut before the title is.
fn hint_text(h: String, ink: crate::theme::Rgb) -> El {
    text(h)
        .font(mono(font::LABEL, 400.0))
        .color(color(ink))
        .max_lines(1)
        .max_w(96.0)
        .shrink()
}

fn pane_row(s: &State, i: usize, tab: &Tab, id: crate::panes::PaneId, group: Option<Option<&Origin>>) -> El {
    let Some(pane) = tab.pane(id) else { return el() };
    let focused = i == s.active && tab.layout.focus == id;
    let title = crate::chrome::caption::heading(pane).0;
    let hint = hint(pane, group.flatten(), group.is_some());
    row()
        .key(format!("pane-{i}-{id}"))
        .h(PANE_H)
        .px(PAD)
        .gap(8.0)
        .radius(radius::MD)
        .center_y()
        .hover(color(p().hover))
        .label(crate::t!("chrome.focus-named", name = title))
        .on_press(ask(Intent::FocusPane(i, id)))
        .child(
            text(title)
                .font(ui(font::LABEL, 400.0))
                .color(color(if focused { p().fg } else { p().faint }))
                .max_lines(1)
                .shrink(),
        )
        .children(hint.map(|h| hint_text(h, p().faint)))
        .child(el().grow(1.0))
        .children(activity_mark(pane))
}

fn tab_row(s: &State, i: usize, group: Option<Option<&Origin>>) -> El {
    let tab = &s.tabs[i];
    let active = i == s.active;
    let title = label(tab);
    let panes = tab.splits();
    let open = panes_open(s, i);
    // A split tab's rows carry their own hints.
    let hint = (panes == 1)
        .then(|| hint(tab.focused(), group.flatten(), group.is_some()))
        .flatten();
    let split = (panes > 1 && !open).then(|| {
        row()
            .key(format!("panes-{i}"))
            .h(18.0)
            .px(3.0)
            .gap(3.0)
            .radius(radius::SM)
            .center_y()
            .hover(color(p().line2))
            .label(crate::t!("sidebar.show-panes"))
            .on_press(ask(Intent::ShowPanes(i, true)))
            .child(
                text(panes.to_string())
                    .font(mono(font::LABEL, 400.0))
                    .color(color(p().faint)),
            )
            .child(icon(&icons::PANEL_LEFT, 12.0).color(color(p().faint)))
    });
    let fold = (panes > 1 && open).then(|| {
        el().key(format!("panes-{i}"))
            .w(18.0)
            .h(18.0)
            .radius(radius::SM)
            .center()
            .hover(color(p().line2))
            .group_opacity(0.0, 1.0)
            .label(crate::t!("sidebar.hide-panes"))
            .on_press(ask(Intent::ShowPanes(i, false)))
            .child(icon(&icons::CHEVRON_DOWN, 12.0).color(color(p().faint)))
    });
    let close = el()
        .key(format!("close-{i}"))
        .w(CLOSE)
        .h(CLOSE)
        .radius(radius::SM)
        .center()
        .hover(color(p().line2))
        .label(crate::t!("chrome.close-named", name = title))
        .on_press(ask(Intent::CloseTab(i)))
        .child(icon(&icons::X, 12.0).color(color(p().dim)));
    let mut tab_row = row()
        .key(format!("tab-{i}"))
        .h(ROW_H)
        .px(PAD)
        .gap(8.0)
        .radius(radius::MD)
        .center_y()
        .hover_group()
        .label(title.clone())
        .on_press(ask(Intent::SelectTab(i)))
        .drag_payload(TabDrag(tab.id))
        .drag_preview_label(title.clone())
        .on_payload_drop_as(move |s: &mut State, d: &TabDrag, _, tx: &mut rune::Tx| {
            // Dropped on a tab, it takes that tab's place: before it from below, after it
            // from above.
            let Some(to) = s.tabs.get(i).map(|t| t.group.id) else {
                return;
            };
            let Some(tab) = s.tab_at(d.0) else { return };
            let before = if tab < i { i + 1 } else { i };
            s.ask(
                Intent::MoveTab {
                    tab,
                    to,
                    before: Some(before),
                },
                tx,
            );
        })
        .child(kind_icon(tab, active));
    let name = text(title)
        .font(ui(font::BODY, if active { 500.0 } else { 400.0 }))
        .color(color(if active { p().fg } else { p().dim }))
        .max_lines(1)
        .shrink();
    let run = agents::run_of(tab);
    let waiting = run.is_some_and(|r| r.state == AgentState::Waiting);
    tab_row = match run {
        // An agent's row: the title with the time and the mark, and under it the task or the
        // state in mono.
        Some(run) => {
            let now = std::time::Instant::now();
            let folder = agents::folder(tab.focused());
            let ink = if run.state == AgentState::Working {
                list::ink(active, p().faint)
            } else {
                agents::ink(run)
            };
            let top = row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(name)
                .child(el().grow(1.0))
                .children(agents::time_text(run, now).map(|t| {
                    text(t)
                        .font(mono(font::CAPTION, 400.0))
                        .color(color(if waiting {
                            p().warn
                        } else {
                            list::ink(active, p().faint)
                        }))
                        .max_lines(1)
                }))
                .children(agents::mark(run, format!("agent-mark-{i}")));
            let line = text(agents::line_text(run, folder.as_deref(), now))
                .key(format!("agent-line-{i}"))
                .font(mono(font::CAPTION, 400.0))
                .color(color(ink))
                .max_lines(1);
            tab_row
                .h(AGENT_ROW_H)
                .child(rune::col().grow(1.0).shrink().gap(2.0).child(top).child(line))
                .children(split)
                .children(fold)
        }
        None => tab_row
            .child(name)
            .children(hint.map(|h| hint_text(h, list::ink(active, p().faint))))
            .child(el().grow(1.0))
            .children(split)
            .children(fold)
            .children(activity_mark(tab)),
    };
    // The close button shows over the row's end while the pointer is on it, so the marks at
    // rest end on the same edge as the group labels and the keycaps.
    let under = if waiting {
        p().attn_bg
    } else if active {
        p().picked
    } else {
        p().hover
    };
    let h = if run.is_some() { AGENT_ROW_H } else { ROW_H };
    tab_row = tab_row.child(trailing(close, h, under));
    tab_row = hover_preview(tab_row, i);
    if waiting {
        let row = tab_row.fill(color(p().attn_bg));
        if active { row.child(list::mark(h)) } else { row }
    } else {
        list::row_state(tab_row, active, h)
    }
}
