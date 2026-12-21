//! Carries out the [`Intent`]s the chrome emits.

use rune::Tx;

use crate::app::State;
use crate::intent::{Intent, Switch};
use crate::settings::{Key, Tint};

pub(crate) fn ask(s: &mut State, intent: Intent, tx: &mut Tx) {
    // What the chrome asks for lands in the frame it is asked: a theme or a mode never shows
    // half the window in the old colors. A switch's knob alone slides, on its own short spring.
    if matches!(intent, Intent::Flip(_)) {
        tx.motion(crate::chrome::layer::motion::SWITCH);
        tx.color_motion(crate::chrome::layer::motion::SWITCH);
    } else {
        tx.instant();
    }
    match intent {
        Intent::SelectTab(i) => {
            if i < s.tabs.len() {
                s.active = i;
            }
        }
        Intent::CloseTab(i) => s.close_or_quit(i, tx),
        Intent::FocusPane(i, id) => s.focus_pane(i, id),
        Intent::ZoomPane(id) => {
            let tab = &mut s.tabs[s.active];
            tab.layout.focus = id;
            tab.layout.toggle_zoom();
        }
        Intent::ShowPanes(i, open) => {
            if let Some(tab) = s.tabs.get_mut(i) {
                tab.group.expanded = Some(open);
            }
        }
        Intent::ToggleGroup(id) => s.groups.toggle(id),
        Intent::CloseGroup(id) => s.ask_close_group(id, tx),
        Intent::StartRename(id) => s.start_rename(id),
        Intent::FinishRename => s.finish_rename(true),
        Intent::MoveTab { tab, to, before } => s.move_tab(tab, to, before),
        Intent::SettingsSection(section) => s.section = section,
        Intent::SetLayout(layout) => s.set_layout(layout),
        Intent::SetTheme(theme) => {
            s.settings.theme = theme;
            s.changed(&[Key::Theme, Key::Appearance]);
        }
        Intent::SetAppearance(appearance) => {
            s.settings.appearance = appearance;
            s.changed(&[Key::Theme, Key::Appearance]);
        }
        Intent::SetLanguage(language) => {
            s.settings.language = language;
            s.changed(&[Key::Language]);
        }
        Intent::SetFont(family) => {
            s.settings.font_family = family;
            s.changed(&[Key::FontFamily]);
        }
        Intent::PickFoundFont => {
            if let Some(family) = s.fonts.found(&s.settings.font_family) {
                s.settings.font_family = family;
                s.changed(&[Key::FontFamily]);
            }
        }
        Intent::SetNotify(notify) => {
            s.settings.notify = notify;
            s.changed(&[Key::Notifications]);
        }
        Intent::SetLongCommand(secs) => {
            s.settings.long_command = secs;
            s.changed(&[Key::LongCommand]);
        }
        Intent::StepFontSize(by) => s.step_font_size(f32::from(by)),
        Intent::SetOpacity(percent) => s.set_opacity(f32::from(percent) / 100.0),
        Intent::StepOpacity(by) => s.set_opacity(s.settings.opacity + f32::from(by) / 100.0),
        Intent::Flip(switch) => flip(s, switch),
        Intent::SaveHost => {
            s.hosts.save_draft();
        }
        Intent::CancelHost => s.hosts.draft = crate::hosts::Draft::default(),
        Intent::Connect(argv) => {
            crate::chrome::settings_view::close(s, tx);
            s.open_tab_running(argv);
        }
        Intent::EditHost(name) => s.hosts.edit(&name),
        Intent::RemoveHost(name) => s.hosts.remove(&name),
        Intent::ShowAllHosts => s.hosts.show_all = !s.hosts.show_all,
        Intent::TogglePin(name) => s.hosts.toggle_pin(&name),
        Intent::SavePassword => {
            s.vault.save_draft();
        }
        Intent::ForgetPassword(label) => {
            if let Err(e) = s.vault.remove(&label) {
                eprintln!("lena: cannot remove the password \"{label}\" from the Keychain: {e}");
            }
        }
        Intent::InstallUpdate => s.updater.install(crate::update::install::method(), s.wake.clone()),
        Intent::RestartUpdate { seen, from } => super::restart::press(s, &seen, from, tx),
        Intent::UpdateLater => s.updater.later(),
        Intent::ReleaseNotes => {
            s.updater.later();
            s.open_settings();
            s.section = crate::chrome::settings_view::Section::General;
        }
    }
}

/// Turns a setting on or off and writes it to the config.
fn flip(s: &mut State, switch: Switch) {
    let st = &mut s.settings;
    let key = match switch {
        Switch::PaneCaptions => {
            st.pane_captions = !st.pane_captions;
            Key::PaneCaptions
        }
        Switch::GroupTabs => {
            st.group_tabs = !st.group_tabs;
            Key::GroupTabs
        }
        Switch::TranslucentChrome => {
            st.translucent_chrome = !st.translucent_chrome;
            Key::TranslucentChrome
        }
        Switch::Blur => {
            st.blur = !st.blur;
            Key::Blur
        }
        Switch::UpdateCheck => {
            st.update_check = !st.update_check;
            Key::UpdateCheck
        }
        Switch::Sounds => {
            st.sounds = !st.sounds;
            Key::Sounds
        }
        Switch::HideWindowButtons => {
            st.hide_window_buttons = !st.hide_window_buttons;
            Key::HideWindowButtons
        }
        Switch::Ligatures => {
            st.ligatures = !st.ligatures;
            Key::Ligatures
        }
        Switch::SshTint => {
            st.ssh_tint = match st.ssh_tint {
                Tint::Off => Tint::Theme,
                _ => Tint::Off,
            };
            Key::SshTint
        }
        Switch::ShowIp => {
            st.show_ip = !st.show_ip;
            Key::ShowIp
        }
        Switch::ShellIntegration => {
            st.shell_integration = !st.shell_integration;
            Key::ShellIntegration
        }
        Switch::Item(item) => {
            let on = st.status_items.shows(item);
            st.status_items.set(item, !on);
            Key::Status(item)
        }
    };
    s.changed(&[key]);
}
