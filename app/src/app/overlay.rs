//! What covers the window: the settings modal, a picker or the hub, at most one at a time.

use crate::chrome::hub::Hub;
use crate::picker::Picker;

use super::State;

/// The one overlay open over the window, if any.
#[derive(Default)]
pub(crate) enum Overlay {
    #[default]
    None,
    /// The settings modal; the section it shows is [`State::section`].
    Settings,
    /// The projects picker, the command palette or another picker.
    Picker(Picker),
    /// The hub: projects (⌘O, ⌘P), help (⌘/), shortcuts and updates.
    Hub(Hub),
}

impl State {
    /// Opens `overlay` in place of whichever was open.
    pub(crate) fn open(&mut self, overlay: Overlay) {
        self.overlay = overlay;
    }

    /// Closes whichever overlay is open.
    pub(crate) fn close_overlay(&mut self) {
        self.overlay = Overlay::None;
    }

    /// Whether the settings modal is open.
    pub(crate) fn settings_open(&self) -> bool {
        matches!(self.overlay, Overlay::Settings)
    }

    /// The open picker, if any.
    pub(crate) fn picker(&self) -> Option<&Picker> {
        match &self.overlay {
            Overlay::Picker(p) => Some(p),
            _ => None,
        }
    }

    /// The open picker, if any, to change.
    pub(crate) fn picker_mut(&mut self) -> Option<&mut Picker> {
        match &mut self.overlay {
            Overlay::Picker(p) => Some(p),
            _ => None,
        }
    }

    /// The hub, while it is open.
    pub(crate) fn hub(&self) -> Option<&Hub> {
        match &self.overlay {
            Overlay::Hub(h) => Some(h),
            _ => None,
        }
    }

    /// The hub, while it is open, to change.
    pub(crate) fn hub_mut(&mut self) -> Option<&mut Hub> {
        match &mut self.overlay {
            Overlay::Hub(h) => Some(h),
            _ => None,
        }
    }

    /// Closes the settings modal, if it is the one open.
    pub(crate) fn close_settings(&mut self) {
        if self.settings_open() {
            self.close_overlay();
        }
    }

    /// Closes the picker, if one is open.
    pub(crate) fn close_picker(&mut self) {
        if self.picker().is_some() {
            self.close_overlay();
        }
    }

    /// Closes the hub, if it is open.
    pub(crate) fn close_hub(&mut self) {
        if self.hub().is_some() {
            self.close_overlay();
        }
    }
}
