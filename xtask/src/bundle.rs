//! `cargo xtask bundle` and `cargo xtask install`: the macOS `.app`. See `docs/packaging.md`.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// The app's name in the Finder, the Dock and the menu bar, and the bundle's file name.
pub const APP_NAME: &str = "Lena";

/// The bundle identifier; Notification Center files notifications and their permission under it.
pub const BUNDLE_ID: &str = "com.justcallmebryan.lena";

/// The executable the workspace builds, `Contents/MacOS/<EXECUTABLE>`.
const EXECUTABLE: &str = "lena";

/// Oldest macOS the bundle opens on.
const MIN_MACOS: &str = "13.0";

/// The CPU targets of a universal build.
const UNIVERSAL: [&str; 2] = ["aarch64-apple-darwin", "x86_64-apple-darwin"];

/// Builds `target/release/<APP_NAME>.app` for this Mac's CPU, or for both Apple silicon and
/// Intel with `universal` (the executable is joined with `lipo`); returns its path.
pub fn bundle(root: &Path, universal: bool) -> Result<PathBuf, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let exe = if universal {
        let mut lipo = Command::new("lipo");
        lipo.arg("-create");
        // `LENA_PREBUILT=1`: the per-target executables are already built (the release workflow
        // builds each CPU in its own job), so only join them.
        let prebuilt = std::env::var_os("LENA_PREBUILT").is_some_and(|v| v == "1");
        for target in UNIVERSAL {
            if !prebuilt {
                run(Command::new(&cargo).current_dir(root).args([
                    "build",
                    "--release",
                    "-p",
                    EXECUTABLE,
                    "--target",
                    target,
                ]))?;
            }
            lipo.arg(root.join(format!("target/{target}/release/{EXECUTABLE}")));
        }
        let out = root.join(format!("target/release/{EXECUTABLE}-universal"));
        mkdir(out.parent().unwrap())?;
        run(lipo.arg("-output").arg(&out))?;
        out
    } else {
        run(Command::new(&cargo)
            .current_dir(root)
            .args(["build", "--release", "-p", EXECUTABLE]))?;
        root.join(format!("target/release/{EXECUTABLE}"))
    };
    let app = root.join(format!("target/release/{APP_NAME}.app"));
    if app.exists() {
        std::fs::remove_dir_all(&app).map_err(|e| format!("{}: {e}", app.display()))?;
    }
    let contents = app.join("Contents");
    let resources = contents.join("Resources");
    for dir in [
        contents.join("MacOS"),
        resources.join("fonts"),
        resources.join("shell/zsh"),
    ] {
        mkdir(&dir)?;
    }
    copy(&exe, &contents.join("MacOS").join(EXECUTABLE))?;
    let version = package_version(&root.join("app/Cargo.toml"))?;
    let protocol = session_protocol(&root.join("app/src/mux/proto/mod.rs"))?;
    write(&contents.join("Info.plist"), &info_plist(&version, &protocol))?;
    write(&contents.join("PkgInfo"), "APPL????")?;
    run(Command::new("plutil").arg("-lint").arg(contents.join("Info.plist")))?;
    copy(&root.join("packaging/AppIcon.icns"), &resources.join("AppIcon.icns"))?;
    let app_src = root.join("app");
    // The fonts themselves are compiled into the executable; the bundle carries their licences.
    for entry in std::fs::read_dir(app_src.join("fonts")).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|e| e == "txt") {
            copy(&path, &resources.join("fonts").join(path.file_name().unwrap()))?;
        }
    }
    copy(&app_src.join("shell/lena.zsh"), &resources.join("shell/lena.zsh"))?;
    copy(&app_src.join("shell/zsh/.zshenv"), &resources.join("shell/zsh/.zshenv"))?;
    run(Command::new("codesign")
        .args(["-s", "-", "--deep", "--force"])
        .arg(&app))?;
    run(Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&app))?;
    Ok(app)
}

/// Builds the bundle and copies it to `~/Applications`; returns the installed path.
pub fn install(root: &Path) -> Result<PathBuf, String> {
    let app = bundle(root, false)?;
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    let dir = Path::new(&home).join("Applications");
    mkdir(&dir)?;
    let dest = dir.join(format!("{APP_NAME}.app"));
    if dest.exists() {
        std::fs::remove_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    }
    // `ditto` keeps the signature, extended attributes and symlinks intact.
    run(Command::new("ditto").arg(&app).arg(&dest))?;
    Ok(dest)
}

/// The `Info.plist` for version `version`, speaking session protocol `protocol`: an older Lena
/// updating to this one reads it to know whether its running sessions will be found again.
pub fn info_plist(version: &str, protocol: &str) -> String {
    let strings = [
        ("CFBundleDevelopmentRegion", "en"),
        ("CFBundleDisplayName", APP_NAME),
        ("CFBundleExecutable", EXECUTABLE),
        ("CFBundleIconFile", "AppIcon"),
        ("CFBundleIdentifier", BUNDLE_ID),
        ("CFBundleInfoDictionaryVersion", "6.0"),
        ("CFBundleName", APP_NAME),
        ("CFBundlePackageType", "APPL"),
        ("CFBundleShortVersionString", version),
        ("CFBundleVersion", version),
        ("LSApplicationCategoryType", "public.app-category.developer-tools"),
        ("LSMinimumSystemVersion", MIN_MACOS),
        ("LenaSessionProtocol", protocol),
        ("NSPrincipalClass", "NSApplication"),
    ];
    let flags = [
        // Retina backing stores.
        ("NSHighResolutionCapable", true),
        ("NSSupportsAutomaticGraphicsSwitching", true),
        // Lets the display link run above 60 Hz on ProMotion displays; Rune asks for the
        // display's full rate with `CAFrameRateRange`, which macOS caps at 60 Hz without it.
        ("CADisableMinimumFrameDurationOnPhone", true),
        // Follow the system's light or dark appearance.
        ("NSRequiresAquaSystemAppearance", false),
    ];
    let mut out = String::from(concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" ",
        "\"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n",
        "<plist version=\"1.0\">\n<dict>\n"
    ));
    for (key, value) in strings {
        out.push_str(&format!("  <key>{key}</key>\n  <string>{}</string>\n", escape(value)));
    }
    for (key, value) in flags {
        out.push_str(&format!("  <key>{key}</key>\n  <{value}/>\n"));
    }
    out.push_str("</dict>\n</plist>\n");
    out
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The `version` in the `[package]` table of the manifest at `path`.
pub fn package_version(path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    text.lines()
        .find_map(|l| l.strip_prefix("version = \"")?.strip_suffix('"'))
        .map(String::from)
        .ok_or_else(|| format!("{}: no version", path.display()))
}

/// The `PROTOCOL` of the session server, from its source at `path`.
fn session_protocol(path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    text.lines()
        .find_map(|l| l.strip_prefix("pub const PROTOCOL: u32 = ")?.strip_suffix(';'))
        .filter(|n| n.parse::<u32>().is_ok())
        .map(String::from)
        .ok_or_else(|| format!("{}: no PROTOCOL", path.display()))
}

pub fn mkdir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::copy(from, to)
        .map(drop)
        .map_err(|e| format!("{} -> {}: {e}", from.display(), to.display()))
}

pub fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Runs `cmd` quietly, failing with its output when it fails.
pub fn run(cmd: &mut Command) -> Result<(), String> {
    let out = cmd.output().map_err(|e| format!("{cmd:?}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{cmd:?} failed:\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ))
    }
}

/// Reports `result` from a task.
pub fn report(what: &str, result: Result<PathBuf, String>) -> ExitCode {
    match result {
        Ok(path) => {
            println!("{what}: {}", path.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{what} failed: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plist_names_the_bundle_and_enables_high_refresh() {
        let plist = info_plist("1.2.3", "7");
        for needle in [
            "<key>CFBundleIdentifier</key>\n  <string>com.justcallmebryan.lena</string>",
            "<key>CFBundleExecutable</key>\n  <string>lena</string>",
            "<key>CFBundleName</key>\n  <string>Lena</string>",
            "<key>CFBundleShortVersionString</key>\n  <string>1.2.3</string>",
            "<key>LenaSessionProtocol</key>\n  <string>7</string>",
            "<key>LSMinimumSystemVersion</key>\n  <string>13.0</string>",
            "<key>NSHighResolutionCapable</key>\n  <true/>",
            "<key>CADisableMinimumFrameDurationOnPhone</key>\n  <true/>",
        ] {
            assert!(plist.contains(needle), "missing {needle:?} in\n{plist}");
        }
    }

    #[test]
    fn the_version_comes_from_the_app_manifest() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/Cargo.toml");
        assert!(package_version(&manifest).is_ok());
    }

    #[test]
    fn the_session_protocol_comes_from_the_app_which_reads_it_by_the_same_key() {
        let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/src");
        assert!(session_protocol(&app.join("mux/proto/mod.rs")).is_ok());
        let reader = std::fs::read_to_string(app.join("services/update/install.rs")).unwrap();
        assert!(reader.contains("\"LenaSessionProtocol\""));
    }
}
