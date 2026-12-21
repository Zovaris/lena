use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};

use super::*;

/// A fresh folder for one test, removed when dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("lena-install-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A fake `Lena.app` at `at` whose executable says `version`.
fn bundle(at: &Path, version: &str) {
    fs::create_dir_all(at.join("Contents/MacOS")).unwrap();
    fs::write(at.join("Contents/MacOS/lena"), version).unwrap();
}

fn version(at: &Path) -> String {
    fs::read_to_string(at.join("Contents/MacOS/lena")).unwrap()
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// A fake Homebrew in `dir` whose cask, at `version`, put `app` where it is. `brew` runs `script`.
fn homebrew(dir: &Path, version: &str, app: &Path, script: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let prefix = dir.join("homebrew");
    let room = prefix.join("Caskroom/lena").join(version);
    fs::create_dir_all(&room).unwrap();
    fs::create_dir_all(prefix.join("Caskroom/lena/.metadata")).unwrap();
    std::os::unix::fs::symlink(app, room.join("Lena.app")).unwrap();
    fs::create_dir_all(prefix.join("bin")).unwrap();
    let brew = prefix.join("bin/brew");
    fs::write(&brew, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&brew, fs::Permissions::from_mode(0o755)).unwrap();
    prefix
}

#[test]
fn only_the_copy_the_cask_installed_goes_through_brew() {
    let dir = Dir::new("method");
    let casks = dir.0.join("Applications/Lena.app");
    let other = dir.0.join("home/Applications/Lena.app");
    bundle(&casks, "0.2.0");
    bundle(&other, "0.2.0");
    let prefix = homebrew(&dir.0, "0.2.0", &casks, "exit 0");
    let exe = |app: &Path| app.join("Contents/MacOS/lena");
    let prefixes = [Path::new("/nowhere"), prefix.as_path()];
    let brew = Ok(Method::Brew {
        prefix: prefix.clone(),
        bundle: casks.clone(),
    });
    assert_eq!(method_for(&exe(&casks), &prefixes), brew);
    assert_eq!(
        method_for(&exe(&other), &prefixes),
        Ok(Method::Bundle(other.clone())),
        "another copy beside the cask's"
    );
    assert_eq!(
        method_for(&dir.0.join("target/release/lena"), &prefixes),
        Err(Error::NotBundle),
        "cargo run"
    );
    fs::remove_file(prefix.join("bin/brew")).unwrap();
    assert_eq!(
        method_for(&exe(&casks), &prefixes),
        Ok(Method::Bundle(casks)),
        "no brew to run: the bundle is replaced"
    );
}

#[test]
fn a_new_bundle_takes_the_old_ones_place() {
    let dir = Dir::new("replace");
    let current = dir.0.join("Lena.app");
    let new = dir.0.join("download/Lena.app");
    bundle(&current, "0.2.0");
    bundle(&new, "0.3.0");
    replace(&current, &new).expect("replaced");
    assert_eq!(version(&current), "0.3.0");
    assert!(!new.exists(), "moved, not copied, on the same volume");
    assert_eq!(names(&dir.0), ["Lena.app", "download"], "nothing left aside");
}

#[test]
fn a_failed_move_puts_the_old_bundle_back() {
    let dir = Dir::new("rollback");
    let current = dir.0.join("Lena.app");
    let staged = dir.0.join(".Lena.app.new");
    let aside = dir.0.join(".Lena.app.old");
    bundle(&current, "0.2.0");
    bundle(&staged, "0.3.0");
    let calls = Cell::new(0);
    let err = swap(&current, &staged, &aside, |from, to| {
        calls.set(calls.get() + 1);
        if calls.get() == 2 {
            return Err(std::io::Error::other("disk full"));
        }
        fs::rename(from, to)
    })
    .expect_err("the second move fails");
    assert_eq!(err.to_string(), "disk full");
    assert_eq!(version(&current), "0.2.0", "the old bundle is back");
    assert!(!aside.exists());
    assert_eq!(calls.get(), 3);
}

#[test]
fn a_missing_new_bundle_leaves_the_old_one() {
    let dir = Dir::new("missing");
    let current = dir.0.join("Lena.app");
    bundle(&current, "0.2.0");
    let err = replace(&current, &dir.0.join("nowhere/Lena.app")).expect_err("nothing to move in");
    assert!(matches!(err, Error::Replace(_)), "{err:?}");
    assert_eq!(version(&current), "0.2.0");
    assert_eq!(names(&dir.0), ["Lena.app"]);
}

#[test]
fn a_folder_without_write_permission_says_so() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Dir::new("readonly");
    let apps = dir.0.join("Applications");
    bundle(&apps.join("Lena.app"), "0.2.0");
    fs::set_permissions(&apps, fs::Permissions::from_mode(0o555)).unwrap();
    let result = writable(&apps);
    fs::set_permissions(&apps, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(result, Err(Error::Permission(apps.clone())));
    assert_eq!(writable(&apps), Ok(()));
    assert!(
        Error::Permission(apps.clone())
            .message()
            .contains(apps.to_str().unwrap())
    );
    assert!(
        Error::Permission(apps)
            .command()
            .is_some_and(|c| c.contains("install.sh"))
    );
}

#[test]
fn brew_output_tells_untrusted_taps_and_no_newer_version_apart() {
    assert_eq!(
        brew_outcome(true, "==> Upgrading lena\n🍺 lena was successfully upgraded!"),
        Ok(())
    );
    assert_eq!(
        brew_outcome(
            false,
            "Error: Refusing to install from untrusted tap sthbryan/tap.\nRun `brew trust sthbryan/tap` first."
        ),
        Err(Error::Untrusted)
    );
    assert_eq!(
        brew_outcome(
            true,
            "Warning: Not upgrading lena, the latest version is already installed"
        ),
        Err(Error::Behind)
    );
    assert_eq!(
        brew_outcome(false, "==> Downloading\n\nError: one\nError: two\nError: three\n"),
        Err(Error::Brew("Error: one\nError: two\nError: three".into()))
    );
    assert_eq!(Error::Untrusted.command(), Some(TRUST));
}
