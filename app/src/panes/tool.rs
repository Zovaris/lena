//! Tool panels: the TUIs a pane can run instead of a shell, and the scripts that start them.

/// A tool panel: an existing TUI run in a pane instead of a shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    /// The native git view (see [`crate::gitview`]), drawn by the app rather than a TUI.
    GitView,
    /// lazygit.
    Git,
    /// The working tree's changes in `hunk`.
    Diff,
    /// The repository's pull requests: `gh dash` when installed, else `gh pr status` and
    /// `gh pr list`.
    PullRequests,
    /// The native Docker panel, drawn by [`crate::docker`] rather than run in a terminal.
    Docker,
    Lazydocker,
    /// The native system monitor, drawn by [`crate::sysmon`] rather than run in a terminal.
    System,
    Btop,
}

/// Says `tool` is missing, with the command that installs it, and waits for Return to close.
fn missing(tool: &str, install: &str) -> String {
    format!(
        "printf '\\033[1m%s is not installed.\\033[0m\\n\\nInstall it with:\\n\\n    %s\\n\\nPress Return to close.' '{tool}' '{install}'; read _; exit"
    )
}

impl Tool {
    /// The script that runs the tool, saying how to install it and waiting when it is not.
    pub(super) fn script(self) -> String {
        match self {
            Tool::GitView => String::new(),
            Tool::Git => format!(
                "command -v lazygit >/dev/null 2>&1 && exec lazygit; {}",
                missing("lazygit", "brew install lazygit")
            ),
            Tool::Diff => format!(
                "command -v hunk >/dev/null 2>&1 && exec hunk diff; {}",
                missing("hunk", "brew install hunk")
            ),
            Tool::PullRequests => format!(
                "command -v gh >/dev/null 2>&1 || {{ {}; }}; \
                 gh extension list 2>/dev/null | grep -q 'gh-dash' && exec gh dash; \
                 while :; do printf '\\033[H\\033[2J'; gh pr status; echo; gh pr list; \
                 printf '\\nReturn refreshes, q and Return closes. '; read k; [ \"$k\" = q ] && exit; done",
                missing("gh", "brew install gh")
            ),
            Tool::Docker => String::new(),
            Tool::Lazydocker => format!(
                "command -v lazydocker >/dev/null 2>&1 && exec lazydocker; {}",
                missing("lazydocker", "brew install lazydocker")
            ),
            Tool::System | Tool::Btop => format!(
                "command -v btop >/dev/null 2>&1 && exec btop; {}",
                missing("btop", "brew install btop")
            ),
        }
    }

    /// The command line: the script in a login shell, so the tools on the user's `PATH` are found.
    pub fn argv(self) -> Vec<String> {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        vec![shell, "-lc".into(), self.script()]
    }

    /// The tool [`Self::name`] names.
    pub fn from_name(name: &str) -> Option<Tool> {
        [
            Tool::GitView,
            Tool::Git,
            Tool::Diff,
            Tool::PullRequests,
            Tool::Docker,
            Tool::Lazydocker,
            Tool::System,
            Tool::Btop,
        ]
        .into_iter()
        .find(|t| t.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::GitView => "git",
            Tool::Git => "lazygit",
            Tool::Diff => "diff",
            Tool::PullRequests => "pull requests",
            Tool::Docker => "docker",
            Tool::Lazydocker => "lazydocker",
            Tool::System => "system",
            Tool::Btop => "btop",
        }
    }

    /// Whether the app draws the tool itself, so its pane runs no terminal.
    pub fn native(self) -> bool {
        matches!(self, Tool::System | Tool::GitView | Tool::Docker)
    }

    /// Whether the tool works on a repository, and so starts at its top folder.
    pub fn in_repo(self) -> bool {
        matches!(self, Tool::GitView | Tool::Git | Tool::Diff | Tool::PullRequests)
    }
}
