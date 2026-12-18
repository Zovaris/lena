//! Pointer input on the grid: selection, mouse reporting and the input method caret.

use super::*;

/// The window point at the middle of a cell.
fn at(col: f32, row: f32) -> (f32, f32) {
    (
        grid_origin(
            chrome::Insets::new(true, true, false),
            [0.0, theme::CAPTION_H, 0.0, 0.0],
        )
        .0 + (col + 0.5) * cell_w(),
        grid_origin(
            chrome::Insets::new(true, true, false),
            [0.0, theme::CAPTION_H, 0.0, 0.0],
        )
        .1 + (row + 0.5) * cell_h(),
    )
}

#[test]
fn the_grid_starts_at_its_origin() {
    let rt = frame(|_| {});
    let grid = rect(&rt, "grid-0");
    assert_eq!(
        (grid[0], grid[1]),
        grid_origin(
            chrome::Insets::new(true, true, false),
            [0.0, theme::CAPTION_H, 0.0, 0.0]
        )
    );
}

#[test]
fn dragging_over_the_grid_selects_and_a_click_clears() {
    let mut rt = frame(|s| {
        let pane = s.tabs[0].focused_mut();
        pane.lines = vec![vec!['x'; usize::from(pane.cols)]; pane.rows.len()];
    });
    let (x, y) = at(2.0, 1.0);
    rt.pointer_down(x, y);
    rt.frame(0.016);
    for (i, col) in [3.0, 5.0, 6.0].into_iter().enumerate() {
        let (x, y) = at(col, 3.0);
        rt.pointer_move(x, y);
        rt.frame(0.032 + 0.016 * i as f64);
    }
    let (x, y) = at(6.0, 3.0);
    rt.pointer_up(x, y);
    rt.frame(0.1);
    let sel = rt.state.tabs[0].selection.expect("the drag selected");
    assert_eq!((sel.anchor, sel.head, sel.unit), ((2, 1), (6, 3), Unit::Cell));

    let (x, y) = at(9.0, 9.0);
    rt.pointer_down(x, y);
    rt.frame(2.0);
    rt.pointer_up(x, y);
    rt.frame(2.016);
    assert_eq!(
        rt.state.tabs[0].selection, None,
        "a click without a drag clears the selection"
    );
}

#[test]
fn a_selection_of_blank_cells_is_dropped_on_release() {
    let lines = vec!["ab  ".chars().collect::<Vec<_>>(), vec![' '; 4]];
    let mut sel = Selection::new((2, 1), Unit::Cell);
    sel.head = (3, 1);
    assert!(blank(&sel, &lines), "a stray square over empty screen");
    let mut sel = Selection::new((0, 0), Unit::Cell);
    sel.head = (1, 0);
    assert!(!blank(&sel, &lines));
}

#[test]
fn shift_keeps_a_press_for_local_selection_while_the_app_reports_the_mouse() {
    assert!(reports_to_app(false, true));
    assert!(!reports_to_app(true, true), "Shift bypasses mouse reports");
    assert!(!reports_to_app(false, false));
}

#[test]
fn the_input_method_caret_sits_on_the_cursor_cell() {
    let mut state = init();
    state.tabs[0].cursor = (3, 2);
    let mut rt = frame_with(state);
    rt.frame(0.016);
    let caret = rect(&rt, "ime-caret");
    let (x, y) = at(3.0, 2.0);
    assert!((caret[0] - (x - 0.5 * cell_w())).abs() < 0.01, "caret at {caret:?}");
    assert!((caret[1] - (y - 0.5 * cell_h())).abs() < 0.01, "caret at {caret:?}");
}
