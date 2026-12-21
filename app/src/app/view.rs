//! The root view: the panes in the body, the chrome around them, and the overlays on top.

use crate::chrome::tokens::{font, radius};
use rune::{
    Align, Cursor, Cx, Drag, El, ImePurpose, MaterialParams, OptionAsAlt, Phase, Side, SystemMaterial, Tx, WheelEvent,
    col, grid,
};

use crate::app::*;
use crate::panes::{self, Pane, Rect, Split, Tool};
use crate::tab::style;
use crate::theme::{self, Rgb, backdrop, cell_h, cell_w, color, p};
use crate::{chrome, copymode, docker, find, gitview, gutter, picker, quick, sysmon};

/// Blur radius behind a translucent window, in points.
const BLUR: f32 = 20.0;

/// The input method's caret on the cursor cell, with the composition so far. Left Option is Meta
/// there; right Option keeps the layout's characters and dead keys.
fn caret(tab: &Pane, origin: (f32, f32), surface: Rgb) -> El {
    let x = origin.0 + f32::from(tab.cursor.0) * cell_w();
    let y = origin.1 + f32::from(tab.cursor.1) * cell_h();
    let cols = tab.preedit.chars().count() as f32;
    let mut caret = rune::col()
        .key("ime-caret")
        .anchored_rect([x, y, 0.0, cell_h()], Side::Right, Align::Start, 0.0)
        .size((cols * cell_w()).max(1.0), cell_h())
        .ime_cursor()
        .ime_option_as_alt_mode(OptionAsAlt::Left)
        .ime_purpose(ImePurpose::Terminal);
    if !tab.preedit.is_empty() {
        let underline = rune::el().size(cols * cell_w(), 1.0).fill(color(p().fg));
        caret = caret
            .fill(color(surface))
            .child(rune::text(tab.preedit.as_str()).font(style()).color(color(p().fg)))
            .child(underline);
    }
    caret
}

pub(crate) fn view(s: &State, cx: &mut Cx<State>) -> El {
    s.follow_system(cx.system_dark());
    cx.set_titlebar(chrome::titlebar_for(s));
    let tab = &s.tabs[s.active];
    let insets = s.insets();
    // Captions mark the focused pane; without them, the others dim.
    let captions = s.captions_shown();
    theme::set_captions(captions);
    let area = body_area(cx.window_size(), insets);
    tab.fit(area, cx.env().scale);
    let (rects, dividers) = tab.layout.layout(area);
    let surface = s.surface();
    let focus = tab.layout.focus;
    let dim = !captions && rects.len() > 1;
    let shown: Vec<panes::PaneId> = tab
        .layout
        .all()
        .into_iter()
        .filter(|&id| tab.layout.hidden != Some(id))
        .collect();
    let mut body = rune::el()
        .key("body")
        .w_full()
        .grow(1.0)
        .clip_rounded(0.0)
        // The grid takes its new size in the frame it changes: a width that springs would reflow
        // the terminal's text on every frame of it.
        .instant_changes()
        .fill(backdrop(surface));
    let mut bars = Vec::new();
    let mut focus_rect = area;
    for &(id, rect) in &rects {
        let Some(pane) = tab.pane(id) else { continue };
        let inner = if captions {
            let at = shown.iter().position(|&p| p == id).map_or(1, |i| i + 1);
            let extra = match pane.kind {
                panes::PaneKind::Tool(Tool::Docker) => docker::view::caption(&s.docker),
                _ => pane
                    .git
                    .as_deref()
                    .and_then(|g| gitview::caption(g, id, id == focus, rect[2])),
            };
            body = body.child(chrome::caption::view(pane, rect, at, shown.len(), id == focus, extra));
            let h = theme::CAPTION_H;
            [rect[0], rect[1] + h, rect[2], (rect[3] - h).max(0.0)]
        } else {
            rect
        };
        if id == focus {
            focus_rect = inner;
        }
        let dim = (dim && id != focus).then_some(surface);
        body = body.child(match pane.kind {
            panes::PaneKind::Tool(Tool::GitView) => match &pane.git {
                Some(git) => gitview::view(git, id, inner, dim),
                None => pane_view(pane, inner, dim),
            },
            panes::PaneKind::Tool(Tool::Docker) => docker::view::view(&s.docker, id, inner, dim),
            panes::PaneKind::Tool(tool) if tool.native() => sysmon::view::view(s, id, inner, dim),
            _ => pane_view(pane, inner, dim),
        });
        bars.extend(scrollbar(pane, grid_origin(insets, inner)));
    }
    for d in dividers {
        body = body.children(divider(d));
    }
    let pane = tab.focused();
    let origin = grid_origin(insets, focus_rect);
    let w = f32::from(pane.cols) * cell_w();
    // Each part of the window fills its own background, so a translucent window shows the
    // desktop through all of them evenly; the text over them stays opaque.
    col()
        .key("root")
        .w_full()
        .h_full()
        // Hover fills arrive in 100 ms and leave in 150 ms, everywhere in the window.
        .hover_motion_within(chrome::layer::motion::HOVER_IN, chrome::layer::motion::HOVER_OUT)
        .children(vibrancy(s))
        .child(chrome::view(s, cx, body))
        .child(caret(pane, origin, surface))
        .children(find::view(pane, origin, w))
        .children(copymode::view(pane, origin, w))
        .children(quick::view(pane, origin))
        .children(chrome::passwords_view::prompt_hint(s, pane, origin))
        .children(bars)
        .children(chrome::hover_card(s))
        .children(
            s.picker()
                .map(|p| picker::view::<State>(p, cx.window_size(), chrome::left(s.sidebar)))
                .into_iter()
                .flatten(),
        )
        .children(chrome::settings_view::view(s))
        .children(chrome::hub::view(s))
        .children(chrome::toast::view(s))
        .children(notice(s, cx.window_size()))
}

/// The notice at the bottom of the window, if any; a click dismisses it.
fn notice(s: &State, (w, h): (f32, f32)) -> Option<El> {
    let (message, _) = s.notice.as_ref()?;
    let card_w = (w - 24.0).clamp(0.0, 520.0);
    Some(
        rune::row()
            .key("notice")
            .absolute((w - card_w) / 2.0, h - 56.0)
            .w(card_w)
            .min_h(32.0)
            .px(12.0)
            .py(8.0)
            .radius(radius::MD)
            .center_y()
            .fill(color(p().bar))
            .border(1.0, color(p().line))
            .role("status")
            .transition(rune::Transition::offset(0.0, 4.0))
            .transition_motion(chrome::layer::motion::ENTER, chrome::layer::motion::EXIT)
            .on_press(|s: &mut State, _: &mut Tx| s.notice = None)
            .child(
                rune::text(message.clone())
                    .font(chrome::ui(font::LABEL, 400.0))
                    .color(color(p().fg))
                    .max_lines(2)
                    .shrink(),
            ),
    )
}

/// A blur of the desktop behind the window while it is translucent and the blur is on, as
/// WezTerm's `macos_window_background_blur`. An opaque window mounts none: the material's own
/// tint would grey the background.
fn vibrancy(s: &State) -> Option<El> {
    (theme::opacity() < 1.0 && s.settings.blur).then(|| {
        rune::el()
            .key("vibrancy")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .system_material_with(SystemMaterial::Backdrop, MaterialParams::new().blur(BLUR))
    })
}

/// Where the grid of a pane laid out at `rect` in the body sits in the window.
pub(crate) fn grid_origin(insets: chrome::Insets, rect: Rect) -> (f32, f32) {
    (
        insets.left + rect[0] + panes::PAD_X,
        insets.top + rect[1] + panes::PAD_Y,
    )
}

/// A pane at `rect` in the body (under its caption): its grid inside the padding, dimmed to
/// 85% with `dim` over it while captions are off and another pane has focus. A press focuses it.
fn pane_view(pane: &Pane, rect: Rect, dim: Option<Rgb>) -> El {
    let id = pane.id;
    let (w, h) = (f32::from(pane.cols) * cell_w(), pane.rows.len() as f32 * cell_h());
    let screen = grid(pane.cols, cell_w(), cell_h(), pane.visible_rows())
        .key(format!("grid-{id}"))
        .size(w, h)
        .cursor(if pane.hovered().is_some() {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .on_drag(move |s: &mut State, d: &mut Drag, _: &mut Tx| {
            let tab = &mut s.tabs[s.active];
            if d.phase == Phase::Down {
                tab.layout.focus = id;
            }
            if let Some(pane) = tab.pane_mut(id) {
                on_drag(pane, d);
            }
        })
        .on_pointer_move_local(move |s: &mut State, p, tx: &mut Tx| {
            let Some(pane) = s.tabs[s.active].pane_mut(id) else {
                return;
            };
            let pointer = tx.mods().cmd.then(|| cell_at(pane, p.x, p.y));
            if pointer != pane.pointer {
                pane.pointer = pointer;
            } else {
                tx.live_only();
            }
        })
        .on_hover_change(move |s: &mut State, inside, _: &mut Tx| {
            if !inside && let Some(pane) = s.tabs[s.active].pane_mut(id) {
                pane.pointer = None;
            }
        })
        .on_wheel(move |s: &mut State, ev: WheelEvent, _: &mut Tx| {
            s.tabs[s.active]
                .pane_mut(id)
                .is_some_and(|p| p.wheel(ev.dy, ev.x, ev.y))
        });
    let el = rune::el()
        .key(format!("pane-{id}"))
        .absolute(rect[0], rect[1])
        .size(rect[2], rect[3])
        .px(panes::PAD_X)
        .py(panes::PAD_Y)
        .clip_rounded(0.0)
        .child(screen)
        .children(gutter::view(pane));
    match dim {
        Some(surface) => el.child(
            rune::el()
                .key(format!("dim-{id}"))
                .absolute(0.0, 0.0)
                .size(rect[2], rect[3])
                .fill(color(surface).alpha(0.15)),
        ),
        None => el,
    }
}

/// Half the width of the band around a divider that a drag grabs.
const GRAB: f32 = 3.0;

/// The line between two panes, and the wider band over it that a drag moves.
fn divider(d: panes::Divider) -> [El; 2] {
    let name: String = d.path.iter().map(|&b| if b { '1' } else { '0' }).collect();
    let [x, y, w, h] = d.rect;
    let line = rune::el()
        .key(format!("divider-{name}"))
        .absolute(x, y)
        .size(w, h)
        .fill(color(p().line2));
    let (band, cursor) = match d.split {
        Split::Right => ([x - GRAB, y, w + 2.0 * GRAB, h], Cursor::ResizeColumn),
        Split::Down => ([x, y - GRAB, w, h + 2.0 * GRAB], Cursor::ResizeRow),
    };
    let (path, room, split) = (d.path, d.room.max(1.0), d.split);
    let grab = rune::el()
        .key(format!("divider-grab-{name}"))
        .absolute(band[0], band[1])
        .size(band[2], band[3])
        .cursor(cursor)
        .on_drag(move |s: &mut State, g: &mut Drag, _: &mut Tx| {
            let layout = &mut s.tabs[s.active].layout;
            if g.phase == Phase::Down {
                g.data = layout.ratio(&path).unwrap_or(0.5);
            }
            let travel = match split {
                Split::Right => g.dx,
                Split::Down => g.dy,
            };
            layout.set_ratio(&path, g.data + travel / room);
        });
    [line, grab]
}

/// A thin thumb along a pane's right edge showing where its screen is in the scrollback, while
/// it is scrolled back; `origin` is where the pane's grid sits in the window.
fn scrollbar(pane: &Pane, origin: (f32, f32)) -> Option<El> {
    let v = pane.viewport;
    if v.at_bottom() || v.total == 0 {
        return None;
    }
    let h = pane.rows.len() as f32 * cell_h();
    let len = (h * v.len as f32 / v.total as f32).max(12.0);
    let y = (h - len) * v.offset as f32 / (v.total - v.len).max(1) as f32;
    let x = origin.0 + f32::from(pane.cols) * cell_w() + panes::PAD_X - 4.0;
    Some(
        rune::el()
            .key(format!("scrollbar-{}", pane.id))
            .anchored_rect([x, origin.1 + y, 0.0, 0.0], Side::Right, Align::Start, 0.0)
            .size(3.0, len)
            .radius(radius::pill(3.0))
            .fill(color(p().fg).alpha(0.35)),
    )
}
