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

/// Writes `app`'s `Info.plist` with `version`, and the session protocol 7.
fn plist(app: &Path, version: &str) {
    let text = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
         <key>CFBundleShortVersionString</key><string>{version}</string>\
         <key>LenaSessionProtocol</key><string>7</string></dict></plist>\n"
    );
    fs::write(app.join("Contents/Info.plist"), text).unwrap();
}

/// What upgrading `app` with the Homebrew at `prefix` comes to.
fn upgrade(prefix: &Path, app: &Path) -> Result<(), Error> {
    let (tx, _rx) = channel();
    brew_upgrade(prefix, app, &Reporter { tx, wake: None })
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
fn a_brew_upgrade_is_judged_by_its_result() {
    for log in [
        "==> Upgrading lena\n🍺 lena was successfully upgraded!",
        "Warning: tap other/tap is not trusted; run `brew trust other/tap`\n🍺 lena was successfully upgraded!",
        "==> New Formulae\nsandboxed: Run untrusted code\n🍺 lena was successfully upgraded!",
        "Warning: other 1.0 is already installed\n🍺 lena was successfully upgraded!",
    ] {
        assert_eq!(brew_outcome(true, true, log), Ok(()), "{log}");
    }
    assert_eq!(
        brew_outcome(
            true,
            false,
            "Warning: Not upgrading lena, the latest version is already installed"
        ),
        Err(Error::Behind)
    );
}

#[test]
fn a_failed_brew_upgrade_is_explained_by_its_output() {
    assert_eq!(
        brew_outcome(
            false,
            false,
            "Error: Refusing to load cask sthbryan/tap/lena from untrusted tap sthbryan/tap.\n\
             Run `brew trust --cask sthbryan/tap/lena` or `brew trust sthbryan/tap` to trust it."
        ),
        Err(Error::Untrusted)
    );
    assert_eq!(
        brew_outcome(
            false,
            false,
            "==> Downloading\n\nError: one\nError: two\nError: three\n"
        ),
        Err(Error::Brew("Error: one\nError: two\nError: three".into()))
    );
    assert!(
        matches!(
            brew_outcome(
                false,
                false,
                "Warning: tap other/tap is not trusted\nError: no space left"
            ),
            Err(Error::Brew(_))
        ),
        "another tap's warning is not why it failed"
    );
    assert_eq!(Error::Untrusted.command(), Some(TRUST));
}

#[test]
fn brew_upgrades_by_the_version_left_on_disk() {
    let dir = Dir::new("brew");
    let app = dir.0.join("Applications/Lena.app");
    bundle(&app, "old");
    plist(&app, "0.0.1");
    let info = app.join("Contents/Info.plist");
    let swap = format!(
        "echo 'Warning: untrusted tap other/tap'; /usr/bin/sed -i '' 's/0\\.0\\.1/99.0.0/' '{}'",
        info.display()
    );
    let prefix = homebrew(&dir.0, "0.0.1", &app, &swap);
    assert_eq!(upgrade(&prefix, &app), Ok(()));
    assert_eq!(session_protocol(&app), Some(7));
    // A second try, or an upgrade run by hand in a terminal: brew has nothing left to do, and
    // the newer app is there all the same.
    fs::write(
        prefix.join("bin/brew"),
        "#!/bin/sh\necho 'lena 99.0.0 is already installed'\n",
    )
    .unwrap();
    assert_eq!(upgrade(&prefix, &app), Ok(()));
    plist(&app, "0.0.1");
    assert_eq!(upgrade(&prefix, &app), Err(Error::Behind), "brew left the old one");
    fs::remove_dir_all(&app).unwrap();
    assert_eq!(upgrade(&prefix, &app), Err(Error::Gone(app)));
}

#[test]
fn a_release_the_cask_already_records_does_not_wait_for_brew() {
    let dir = Dir::new("records");
    let app = dir.0.join("Lena.app");
    bundle(&app, "0.2.0");
    let prefix = homebrew(&dir.0, "0.4.0", &app, "exit 0");
    let release = |tag: &str| Release {
        tag: tag.into(),
        ..Release::default()
    };
    assert!(cask_records(&prefix, &release("v0.4.0")));
    assert!(cask_records(&prefix, &release("v0.3.0")));
    assert!(!cask_records(&prefix, &release("v0.5.0")), "the tap is behind");
}
