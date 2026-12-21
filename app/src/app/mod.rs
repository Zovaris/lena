//! The app: its state, the action dispatch, input routing, polling and the root view.

mod ask;
mod groups;
mod input;
mod overlay;
mod perform;
mod poll;
mod restart;
mod state;
mod view;

pub(crate) use input::{cell_at, on_drag, on_ime, on_key};
pub(crate) use overlay::Overlay;
pub(crate) use perform::{Outcome, perform};
#[cfg(test)]
pub(crate) use poll::track;
pub(crate) use poll::{on_close, on_focus, on_network_change, on_visibility, poll, setup};
pub(crate) use state::{SIZE, State, apply, body_area, init};
#[cfg(any(test, feature = "tooling"))]
pub(crate) use state::{area_with, grid_size};
pub(crate) use view::view;
#[cfg(test)]
pub(crate) use {
    input::{blank, reports_to_app},
    view::grid_origin,
};
