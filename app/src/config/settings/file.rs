//! The config file on disk: where it lives, moving it from the old folder, and saving changes
//! without disturbing the lines around them.

use std::path::{Path, PathBuf};

use super::{Key, Settings};

/// `text` with each of `pairs` set: the key's last line rewritten in place, or a line appended
/// when the key is absent. Every other line is kept as it was.
pub fn rewrite(text: &str, pairs: &[(&str, String)]) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    for (key, value) in pairs {
        let line = format!("{key} = {value}");
        let at = lines.iter().rposition(|l| {
            let l = l.trim();
            !l.starts_with('#') && l.split_once('=').is_some_and(|(k, _)| k.trim() == *key)
        });
        match at {
            Some(i) => lines[i] = line,
            None => lines.push(line),
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Writes `keys` of `settings` to the config file at `path`, keeping everything else in it.
pub fn save(path: &Path, settings: &Settings, keys: &[Key]) -> std::io::Result<()> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let pairs: Vec<(&str, String)> = keys
        .iter()
        .filter_map(|k| settings.value(*k).map(|v| (k.as_str(), v)))
        .collect();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, rewrite(&text, &pairs))
}

/// The config folder's name.
const DIR: &str = "lena";

/// The config folder's name before the app was renamed to Lena.
const LEGACY_DIR: &str = "terminal";

/// Where the config file is: `<config home>/lena/config`. The first time it runs without that
/// folder and with the folder from before the rename, it copies the old folder's files over
/// (the old folder stays, untouched); when the copy fails it keeps using the old folder.
pub fn path() -> Option<PathBuf> {
    static PATH: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(migrate(&base).join("config"))
    })
    .clone()
}

/// The config folder under `base`, after copying the one from before the rename to it if
/// there is no new one yet; the old folder when the copy fails.
pub(super) fn migrate(base: &Path) -> PathBuf {
    let (dir, legacy) = (base.join(DIR), base.join(LEGACY_DIR));
    if dir.exists() || !legacy.is_dir() {
        return dir;
    }
    match copy_dir(&legacy, &dir) {
        Ok(()) => {
            eprintln!(
                "lena: copied the settings from {} to {}",
                legacy.display(),
                dir.display()
            );
            dir
        }
        Err(e) => {
            eprintln!(
                "lena: cannot copy {} to {}: {e}; reading the old folder",
                legacy.display(),
                dir.display()
            );
            let _ = std::fs::remove_dir_all(&dir);
            legacy
        }
    }
}

/// Copies the files and folders in `from` to a new folder `to`.
fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}
