//! The snapshot scenes: what each renders, when and at what size.

/// A scene the app registers and the wall-clock second it is captured at.
pub(crate) struct Scene {
    pub(crate) name: &'static str,
    pub(crate) at: f32,
}

/// Scenes compared with a reference PNG in the references directory (see `snapshot`). They are drawn as the app draws them,
/// without the macOS window buttons; the app's tests check that nothing comes near those.
pub(crate) const SCENES: &[Scene] = &[
    Scene {
        name: "basics",
        at: 2.5,
    },
    Scene {
        name: "keyboard",
        at: 3.0,
    },
    Scene {
        name: "selection",
        at: 2.5,
    },
    Scene { name: "links", at: 2.5 },
    Scene {
        name: "attributes",
        at: 2.5,
    },
    Scene {
        name: "chrome",
        at: 2.5,
    },
    Scene {
        name: "sidebar-hidden",
        at: 2.5,
    },
    Scene {
        name: "tabs-overflow",
        at: 2.5,
    },
    Scene { name: "ssh", at: 2.5 },
    Scene {
        name: "groups",
        at: 2.5,
    },
    Scene { name: "hover", at: 2.5 },
    Scene {
        name: "terminal-only",
        at: 2.5,
    },
    Scene {
        name: "terminal-only-hover",
        at: 2.5,
    },
    Scene {
        name: "groups-home",
        at: 2.5,
    },
    Scene {
        name: "status-settings",
        at: 2.5,
    },
    Scene {
        name: "status-default",
        at: 2.5,
    },
    Scene {
        name: "status-minimal",
        at: 2.5,
    },
    Scene {
        name: "status-all",
        at: 2.5,
    },
    Scene {
        name: "status-empty",
        at: 2.5,
    },
    Scene {
        name: "settings",
        at: 2.5,
    },
    Scene {
        name: "settings-appearance",
        at: 2.5,
    },
    Scene {
        name: "settings-appearance-light",
        at: 2.5,
    },
    Scene {
        name: "settings-general",
        at: 2.5,
    },
    Scene {
        name: "settings-appearance-end",
        at: 2.5,
    },
    Scene {
        name: "settings-appearance-end-light",
        at: 2.5,
    },
    Scene {
        name: "settings-appearance-ayu",
        at: 2.5,
    },
    Scene {
        name: "settings-fonts",
        at: 2.5,
    },
    Scene {
        name: "settings-fonts-light",
        at: 2.5,
    },
    Scene { name: "light", at: 2.5 },
    Scene {
        name: "light-rose-pine",
        at: 2.5,
    },
    Scene {
        name: "light-ayu",
        at: 2.5,
    },
    Scene { name: "full", at: 2.5 },
    Scene {
        name: "context",
        at: 2.5,
    },
    Scene {
        name: "pull-request",
        at: 2.5,
    },
    Scene {
        name: "tailscale-missing",
        at: 2.5,
    },
    Scene {
        name: "translucent",
        at: 2.5,
    },
    Scene {
        name: "search",
        at: 2.5,
    },
    Scene {
        name: "search-light",
        at: 2.5,
    },
    Scene {
        name: "scrollback",
        at: 3.5,
    },
    Scene { name: "split", at: 2.5 },
    Scene {
        name: "system-a",
        at: 2.5,
    },
    Scene {
        name: "system-b",
        at: 2.5,
    },
    Scene { name: "ports", at: 2.5 },
    Scene { name: "help", at: 2.5 },
    Scene {
        name: "hub-projects",
        at: 2.5,
    },
    Scene {
        name: "hub-projects-light",
        at: 2.5,
    },
    Scene {
        name: "hub-shortcuts",
        at: 2.5,
    },
    Scene { name: "git-a", at: 2.5 },
    Scene {
        name: "git-a-split",
        at: 2.5,
    },
    Scene { name: "git-b", at: 2.5 },
    Scene {
        name: "git-prs",
        at: 2.5,
    },
    Scene {
        name: "git-clean",
        at: 2.5,
    },
    Scene {
        name: "git-norepo",
        at: 2.5,
    },
    Scene {
        name: "git-nogit",
        at: 2.5,
    },
    Scene {
        name: "git-nogh",
        at: 2.5,
    },
    Scene {
        name: "git-loading",
        at: 2.5,
    },
    Scene {
        name: "git-keys",
        at: 2.5,
    },
    Scene {
        name: "docker",
        at: 2.5,
    },
    Scene {
        name: "docker-missing",
        at: 2.5,
    },
    Scene {
        name: "docker-missing-chosen",
        at: 2.5,
    },
    Scene {
        name: "docker-missing-nobrew",
        at: 2.5,
    },
    Scene {
        name: "docker-stopped",
        at: 2.5,
    },
    Scene {
        name: "docker-empty",
        at: 2.5,
    },
    Scene {
        name: "docker-checking",
        at: 2.5,
    },
    Scene {
        name: "palette",
        at: 2.5,
    },
    Scene {
        name: "quick-select",
        at: 2.5,
    },
    Scene {
        name: "quick-select-log",
        at: 2.5,
    },
    Scene {
        name: "blocks",
        at: 4.0,
    },
    Scene { name: "hosts", at: 2.5 },
    Scene {
        name: "hosts-light",
        at: 2.5,
    },
    Scene {
        name: "hosts-settings",
        at: 2.5,
    },
    Scene {
        name: "hosts-settings-light",
        at: 2.5,
    },
    Scene {
        name: "hosts-settings-all",
        at: 2.5,
    },
    Scene {
        name: "es-hosts",
        at: 2.5,
    },
    Scene {
        name: "es-hosts-settings",
        at: 2.5,
    },
    Scene {
        name: "es-hosts-settings-light",
        at: 2.5,
    },
    Scene {
        name: "passwords",
        at: 2.5,
    },
    Scene {
        name: "password-prompt",
        at: 2.5,
    },
    Scene {
        name: "toasts",
        at: 2.5,
    },
    Scene {
        name: "toasts-light",
        at: 2.5,
    },
    Scene {
        name: "es-toasts",
        at: 2.5,
    },
    Scene {
        name: "es-chrome",
        at: 2.5,
    },
    Scene {
        name: "es-full",
        at: 2.5,
    },
    Scene {
        name: "es-settings",
        at: 2.5,
    },
    Scene {
        name: "es-settings-appearance",
        at: 2.5,
    },
    Scene {
        name: "es-settings-fonts",
        at: 2.5,
    },
    Scene {
        name: "es-settings-appearance-end",
        at: 2.5,
    },
    Scene {
        name: "es-settings-general",
        at: 2.5,
    },
    Scene {
        name: "es-status-settings",
        at: 2.5,
    },
    Scene {
        name: "es-help",
        at: 2.5,
    },
    Scene {
        name: "es-hub-projects",
        at: 2.5,
    },
    Scene {
        name: "update-checked",
        at: 2.5,
    },
    Scene {
        name: "update-available",
        at: 2.5,
    },
    Scene {
        name: "update-available-light",
        at: 2.5,
    },
    Scene {
        name: "es-update-available",
        at: 2.5,
    },
    Scene {
        name: "update-installing",
        at: 2.5,
    },
    Scene {
        name: "update-failed",
        at: 2.5,
    },
    Scene {
        name: "update-offline",
        at: 2.5,
    },
    Scene {
        name: "update-banner",
        at: 2.5,
    },
    Scene {
        name: "update-banner-light",
        at: 2.5,
    },
    Scene {
        name: "es-update-banner",
        at: 2.5,
    },
    Scene {
        name: "update-banner-failed",
        at: 2.5,
    },
    Scene {
        name: "update-ready",
        at: 2.5,
    },
    Scene {
        name: "es-update-ready",
        at: 2.5,
    },
    Scene {
        name: "update-banner-ready",
        at: 2.5,
    },
    Scene {
        name: "update-banner-ready-light",
        at: 2.5,
    },
    Scene {
        name: "es-update-banner-ready",
        at: 2.5,
    },
    Scene {
        name: "update-banner-later",
        at: 2.5,
    },
    Scene {
        name: "es-update-banner-later",
        at: 2.5,
    },
    Scene {
        name: "split-git",
        at: 2.5,
    },
    Scene {
        name: "split-git-light",
        at: 2.5,
    },
    Scene {
        name: "split-git-diff",
        at: 2.5,
    },
    Scene {
        name: "split-git-stream",
        at: 2.5,
    },
    Scene {
        name: "split-git-prs",
        at: 2.5,
    },
    Scene {
        name: "es-split-git",
        at: 2.5,
    },
    Scene {
        name: "es-split-git-diff",
        at: 2.5,
    },
    Scene {
        name: "git-long",
        at: 2.5,
    },
    Scene {
        name: "git-long-light",
        at: 2.5,
    },
    Scene {
        name: "git-long-split",
        at: 2.5,
    },
    Scene {
        name: "git-long-split-light",
        at: 2.5,
    },
    Scene {
        name: "split-git-long",
        at: 2.5,
    },
    Scene {
        name: "split-git-long-light",
        at: 2.5,
    },
    Scene {
        name: "split-git-long-stream",
        at: 2.5,
    },
    Scene {
        name: "es-split-git-long",
        at: 2.5,
    },
    Scene {
        name: "narrow-git",
        at: 2.5,
    },
    Scene {
        name: "narrow-git-light",
        at: 2.5,
    },
    Scene {
        name: "es-narrow-git",
        at: 2.5,
    },
    Scene {
        name: "git-es",
        at: 2.5,
    },
    Scene {
        name: "es-system",
        at: 2.5,
    },
    Scene {
        name: "es-palette",
        at: 2.5,
    },
    Scene {
        name: "agents",
        at: 2.5,
    },
    Scene {
        name: "agents-light",
        at: 2.5,
    },
    Scene {
        name: "es-agents",
        at: 2.5,
    },
    Scene {
        name: "agents-context",
        at: 2.5,
    },
    Scene {
        name: "agents-minimal",
        at: 2.5,
    },
];

/// Full-screen apps, recorded into `snapshots/out/apps/`, not compared.
pub(crate) const APPS: &[Scene] = &[
    Scene { name: "vim", at: 4.0 },
    Scene { name: "btop", at: 4.0 },
    Scene {
        name: "lazygit",
        at: 4.0,
    },
    Scene {
        name: "zellij",
        at: 6.0,
    },
];

/// Window size in points for app scenes: 100×30 cells, plus the
/// tab bar, the status bar and the padding around the grid.
pub(crate) const APP_SIZE: &str = "812x554";
/// The git view's scenes are drawn wide enough for its file column beside a side-by-side diff.
pub(crate) const GIT_SIZE: &str = "1600x900";

/// A channel may differ by this much before the pixel counts as changed.
pub(crate) const CHANNEL_TOLERANCE: u8 = 8;

/// Share of pixels allowed to change before a snapshot fails.
pub(crate) const MAX_CHANGED: f64 = 0.001;
