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
    let tabs = std::collections::HashMap::from([("db-prod".to_string(), 1)]);
    s.overlay = crate::app::Overlay::Picker(Picker::hosts(&s.hosts, &tabs, s.hosts.now()));
}

/// Settings → SSH hosts with hosts from every source: the SSH hosts and the Tailscale devices,
/// with or without those that cannot be connected to.
pub fn hosts_settings(s: &mut State, show_all: bool) {
    chrome_scene(s);
    s.hosts = hosts::sample();
    s.hosts.show_all = show_all;
    s.overlay = crate::app::Overlay::Settings;
    s.section = crate::chrome::settings_view::Section::SshHosts;
}
