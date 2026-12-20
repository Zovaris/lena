//! What covers the window: the settings modal, a picker or the help overlay, at most one at a
//! time.

use crate::chrome::help::Help;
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
    /// The help overlay (⌘/).
    Help(Help),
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

    /// The help overlay, while it is open.
    pub(crate) fn help(&self) -> Option<&Help> {
        match &self.overlay {
            Overlay::Help(h) => Some(h),
            _ => None,
        }
    }

    /// The help overlay, while it is open, to change.
    pub(crate) fn help_mut(&mut self) -> Option<&mut Help> {
        match &mut self.overlay {
            Overlay::Help(h) => Some(h),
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

    /// Closes the help overlay, if it is open.
    pub(crate) fn close_help(&mut self) {
        if self.help().is_some() {
            self.close_overlay();
        }
    }
}
