//! The connect picker.

use super::chrome_scene;
use crate::picker::Picker;
use crate::{State, hosts, settings};

/// The connect picker over the Full layout, with hosts from every source and the tailnet in
/// the context panel.
pub fn hosts_scene(s: &mut State) {
    chrome_scene(s);
    s.settings.layout = settings::Layout::Full;
    s.settings.context_panel = true;
    s.hosts = hosts::sample();
    s.picker = Some(Picker::hosts(&s.hosts));
}
