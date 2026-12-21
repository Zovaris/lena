//! Shell integration shipped with the app. When the login shell is zsh, the terminal writes
//! `shell/zsh/.zshenv` and `shell/lena.zsh` to its cache folder (or, in the app bundle, uses
//! the copies in `Contents/Resources/shell`) and starts zsh with
//! `ZDOTDIR` pointing there: that `.zshenv` puts the user's `ZDOTDIR` back (zsh then reads their
//! own startup files as usual), loads their `.zshenv`, and sources `lena.zsh`, which marks
//! prompts and commands with OSC 133 and reports the folder with OSC 7. `LENA_SHELL_INTEGRATION`
//! names the script, so a shell started another way can source it from `~/.zshrc`
//! (`TERMINAL_SHELL_INTEGRATION` too, for one release after the rename).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use portable_pty::CommandBuilder;

const ZSHENV: &str = include_str!("../../shell/zsh/.zshenv");
const SCRIPT: &str = include_str!("../../shell/lena.zsh");

/// Writes the scripts under `dir`; the folder to use as `ZDOTDIR` and the script's path.
pub fn install(dir: &Path) -> std::io::Result<(PathBuf, PathBuf)> {
    let zdotdir = dir.join("zsh");
    std::fs::create_dir_all(&zdotdir)?;
    std::fs::write(zdotdir.join(".zshenv"), ZSHENV)?;
    let script = dir.join("lena.zsh");
    std::fs::write(&script, SCRIPT)?;
    Ok((zdotdir, script))
}

/// The scripts in the app bundle's `Resources/shell`, else written to the cache folder once per
/// run; `None` when they cannot be. The bundle is looked at each time: an update may have replaced
/// it since the last shell started, and a `ZDOTDIR` that is gone would skip the user's own files.
fn installed() -> Option<(PathBuf, PathBuf)> {
    static CACHED: OnceLock<Option<(PathBuf, PathBuf)>> = OnceLock::new();
    if let Some(bundled) = crate::bundle::resources().and_then(|r| bundled(&r.join("shell"))) {
        return Some(bundled);
    }
    let cached = CACHED.get_or_init(|| {
        let dir = crate::paths::home()?.join("Library/Caches/lena/shell");
        install(&dir)
            .map_err(|e| eprintln!("lena: cannot write the shell integration: {e}"))
            .ok()
    });
    cached.clone()
}

/// The scripts shipped under `dir` in the app bundle, when both are there.
fn bundled(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let (zdotdir, script) = (dir.join("zsh"), dir.join("lena.zsh"));
    (zdotdir.join(".zshenv").is_file() && script.is_file()).then_some((zdotdir, script))
}

/// Whether new shells get the integration: the `shell-integration` setting.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

/// Points a login zsh at the integration, unless the setting turns it off; other shells start
/// untouched.
pub fn integrate(cmd: &mut CommandBuilder) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let zsh = std::env::var("SHELL").is_ok_and(|s| s.rsplit('/').next() == Some("zsh"));
    let Some((zdotdir, script)) = installed().filter(|_| zsh) else {
        return;
    };
    if let Some(user) = std::env::var_os("ZDOTDIR") {
        cmd.env("LENA_ZDOTDIR", user);
    }
    cmd.env("ZDOTDIR", zdotdir);
    cmd.env("LENA_SHELL_INTEGRATION", script.clone());
    // The name before the rename, for a `~/.zshrc` that still sources it; dropped next release.
    cmd.env("TERMINAL_SHELL_INTEGRATION", script);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_turns_the_integration_off() {
        ENABLED.store(false, Ordering::Relaxed);
        let mut cmd = CommandBuilder::new("zsh");
        integrate(&mut cmd);
        ENABLED.store(true, Ordering::Relaxed);
        assert_eq!(cmd.get_env("ZDOTDIR"), std::env::var_os("ZDOTDIR").as_deref());
        assert!(cmd.get_env("LENA_SHELL_INTEGRATION").is_none());
    }

    #[test]
    fn zsh_loads_the_user_zshenv_then_the_integration() {
        if !Path::new("/bin/zsh").exists() {
            return;
        }
        let root = std::env::temp_dir().join(format!("terminal-shell-{}", std::process::id()));
        let home = root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join(".zshenv"), "export FROM_ZSHENV=yes\n").unwrap();
        let (zdotdir, script) = install(&root.join("shell")).unwrap();
        let out = std::process::Command::new("/bin/zsh")
            .args([
                "-i",
                "-c",
                r#"print -r -- "$FROM_ZSHENV ${ZDOTDIR-unset} $precmd_functions""#,
            ])
            .env("HOME", &home)
            .env("ZDOTDIR", &zdotdir)
            .env_remove("LENA_ZDOTDIR")
            .env("LENA_SHELL_INTEGRATION", &script)
            .output()
            .unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        let out = String::from_utf8_lossy(&out.stdout);
        assert_eq!(out.lines().last(), Some("yes unset _lena_precmd"), "{out}");
    }

    #[test]
    fn the_user_zshrc_sees_its_own_path_and_zdotdir() {
        if !Path::new("/bin/zsh").exists() {
            return;
        }
        let root = std::env::temp_dir().join(format!("terminal-shell-rc-{}", std::process::id()));
        let home = root.join("home");
        let dots = root.join("dots");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&dots).unwrap();
        // Plugins such as fzf-tab find their files from the path of the script that sources them.
        std::fs::write(dots.join(".zshrc"), "RC=${${(%):-%x}:A}\n").unwrap();
        std::os::unix::fs::symlink(dots.join(".zshrc"), home.join(".zshrc")).unwrap();
        let (zdotdir, script) = install(&root.join("shell")).unwrap();
        let out = std::process::Command::new("/bin/zsh")
            .args(["-i", "-c", r#"print -r -- "$RC ${ZDOTDIR-unset}""#])
            .env("HOME", &home)
            .env("ZDOTDIR", &zdotdir)
            .env_remove("LENA_ZDOTDIR")
            .env("LENA_SHELL_INTEGRATION", &script)
            .output()
            .unwrap();
        let rc = dots.join(".zshrc").canonicalize().unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        let out = String::from_utf8_lossy(&out.stdout);
        assert_eq!(
            out.lines().last(),
            Some(format!("{} unset", rc.display()).as_str()),
            "{out}"
        );
    }

    #[test]
    fn bundled_scripts_are_used_only_when_both_are_there() {
        let root = std::env::temp_dir().join(format!("terminal-bundled-shell-{}", std::process::id()));
        let missing = bundled(&root);
        install(&root).unwrap();
        let found = bundled(&root);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(missing, None);
        assert_eq!(found, Some((root.join("zsh"), root.join("lena.zsh"))));
    }
}
