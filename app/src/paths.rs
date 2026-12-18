//! Folder helpers shared across the app: the home folder and paths written with `~`.

use std::path::{Path, PathBuf};

/// The user's home folder: `$HOME`, else the account's, read once.
pub fn home() -> Option<PathBuf> {
    static HOME: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    HOME.get_or_init(|| std::env::home_dir().filter(|h| h.is_absolute()))
        .clone()
}

/// `path` with the home folder written as `~`.
pub fn tilde(path: &Path) -> String {
    match home().and_then(|h| path.strip_prefix(h).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}
