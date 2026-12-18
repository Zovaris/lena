//! `cargo xtask release [--publish] [--arm64]` and `cargo xtask cask <sha256> [--write]`: the
//! release, built on this Mac the way `.github/workflows/release.yml` builds it on GitHub. See
//! `docs/packaging.md`.
//!
//! `release` builds the universal app (`--arm64`: this Mac's CPU only), zips it into
//! `target/dist/Lena-<version>-macos-universal.zip`, copies `install.sh` beside it, writes
//! `checksums.txt` and the cask with the zip's sha256 (`target/dist/lena.rb`), and prints both.
//! It changes nothing outside `target/` unless `--publish` is given, which runs
//! `gh release create v<version>` with those files; the tag must already be pushed.

use std::path::Path;
use std::process::{Command, ExitCode};

use crate::bundle::{self, APP_NAME, mkdir, package_version, run, write};

/// The repository the release is published to.
const REPO: &str = "Zovaris/lena";

/// The Homebrew cask, with the version and sha256 the release fills in. It is published in the
/// tap (`sthbryan/homebrew-tap`, `Casks/lena.rb`), not kept in this repository.
const CASK: &str = r##"cask "lena" do
  version "0.1.0"
  sha256 "0000000000000000000000000000000000000000000000000000000000000000"

  url "https://github.com/Zovaris/lena/releases/download/v#{version}/Lena-#{version}-macos-universal.zip"
  name "Lena"
  desc "Terminal with tab groups, split panes and git, Docker and system panels"
  homepage "https://github.com/Zovaris/lena"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: ">= :ventura"

  app "Lena.app"

  postflight_steps do
    run "/usr/bin/codesign", args: ["--force", "--deep", "--sign", "-", "{{appdir}}/Lena.app"]
    run "/usr/bin/xattr", args: ["-cr", "{{appdir}}/Lena.app"]
  end

  zap trash: [
    "~/.config/lena",
    "~/Library/Application Support/lena",
    "~/Library/Caches/com.justcallmebryan.lena",
    "~/Library/Preferences/com.justcallmebryan.lena.plist",
    "~/Library/Saved Application State/com.justcallmebryan.lena.savedState",
  ]

  caveats <<~EOS
    Lena is not notarized yet. The cask ad-hoc codesigns it and strips the
    quarantine attribute on install. If macOS still refuses to open it, run:

      codesign --force --deep --sign - #{appdir}/Lena.app
      xattr -cr #{appdir}/Lena.app
  EOS
end
"##;

/// The release zip for `version` built for `arch` (`universal` or `arm64`).
pub fn zip_name(version: &str, arch: &str) -> String {
    format!("{APP_NAME}-{version}-macos-{arch}.zip")
}

pub fn release(root: &Path, args: &[String]) -> ExitCode {
    let publish = args.iter().any(|a| a == "--publish");
    let universal = !args.iter().any(|a| a == "--arm64");
    match build(root, universal, publish) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("release failed: {e}");
            ExitCode::FAILURE
        }
    }
}

fn build(root: &Path, universal: bool, publish: bool) -> Result<(), String> {
    let version = package_version(&root.join("app/Cargo.toml"))?;
    let tag = format!("v{version}");
    let app = bundle::bundle(root, universal)?;
    let dist = root.join("target/dist");
    if dist.exists() {
        std::fs::remove_dir_all(&dist).map_err(|e| format!("{}: {e}", dist.display()))?;
    }
    mkdir(&dist)?;
    let zip = zip_name(&version, if universal { "universal" } else { "arm64" });
    // `ditto` keeps the signature and symlinks, which `zip` would break.
    run(Command::new("ditto")
        .args(["-c", "-k", "--keepParent"])
        .arg(&app)
        .arg(dist.join(&zip)))?;
    std::fs::copy(root.join("install.sh"), dist.join("install.sh")).map_err(|e| format!("install.sh: {e}"))?;
    let sums = output(
        Command::new("shasum")
            .args(["-a", "256", &zip, "install.sh"])
            .current_dir(&dist),
    )?;
    write(&dist.join("checksums.txt"), &sums)?;
    let sha = sums
        .split_whitespace()
        .next()
        .ok_or("shasum printed nothing")?
        .to_string();
    let cask = render_cask(CASK, &version, &sha)?;
    let cask = if universal {
        cask
    } else {
        cask.replace("-macos-universal.zip", "-macos-arm64.zip")
    };
    write(&dist.join("lena.rb"), &cask)?;
    println!("{}", dist.join(&zip).display());
    println!("sha256 {sha}\n\nchecksums.txt:\n{sums}\nCask (target/dist/lena.rb):\n{cask}");
    if !publish {
        println!("Dry run. To publish: push the tag {tag}, then run `cargo xtask release --publish`.");
        return Ok(());
    }
    let mut gh = Command::new("gh");
    gh.args(["release", "create", &tag, "--repo", REPO, "--title", &tag])
        .args(["--generate-notes", "--verify-tag"])
        .current_dir(&dist)
        .args([zip.as_str(), "install.sh", "checksums.txt"]);
    let status = gh.status().map_err(|e| format!("gh: {e}"))?;
    if !status.success() {
        return Err(format!("gh release create {tag} failed"));
    }
    println!("Published {tag}. Copy target/dist/lena.rb to Casks/lena.rb in the tap.");
    Ok(())
}

/// `cargo xtask cask <sha256> [version]`: prints the cask for a zip already built, with the
/// version from `app/Cargo.toml` unless given, and writes it to `target/dist/lena.rb`.
pub fn cask(root: &Path, args: &[String]) -> ExitCode {
    let mut rest = args.iter().filter(|a| !a.starts_with("--"));
    let result = (|| {
        let sha = rest.next().ok_or("usage: cargo xtask cask <sha256> [version]")?;
        let version = match rest.next() {
            Some(v) => v.trim_start_matches('v').to_string(),
            None => package_version(&root.join("app/Cargo.toml"))?,
        };
        let cask = render_cask(CASK, &version, sha)?;
        let dist = root.join("target/dist");
        mkdir(&dist)?;
        write(&dist.join("lena.rb"), &cask)?;
        print!("{cask}");
        Ok::<(), String>(())
    })();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cask failed: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `template` with its `version` and `sha256` lines set.
pub fn render_cask(template: &str, version: &str, sha: &str) -> Result<String, String> {
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("not a sha256: {sha}"));
    }
    if version.is_empty() || !version.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c)) {
        return Err(format!("not a version: {version}"));
    }
    let (mut saw_version, mut saw_sha) = (false, false);
    let mut out = String::new();
    for line in template.lines() {
        let indent = &line[..line.len() - line.trim_start().len()];
        if line.trim_start().starts_with("version \"") && !saw_version {
            saw_version = true;
            out.push_str(&format!("{indent}version \"{version}\"\n"));
        } else if line.trim_start().starts_with("sha256 \"") && !saw_sha {
            saw_sha = true;
            out.push_str(&format!("{indent}sha256 \"{}\"\n", sha.to_ascii_lowercase()));
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    if saw_version && saw_sha {
        Ok(out)
    } else {
        Err("the cask has no version or sha256 line".into())
    }
}

/// Runs `cmd` and returns what it printed.
fn output(cmd: &mut Command) -> Result<String, String> {
    let out = cmd.output().map_err(|e| format!("{cmd:?}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("{cmd:?} failed: {}", String::from_utf8_lossy(&out.stderr)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cask_gets_the_version_and_sha() {
        let template = CASK;
        let sha = "ab".repeat(32);
        let cask = render_cask(template, "1.2.3", &sha).unwrap();
        assert!(cask.contains("  version \"1.2.3\"\n"));
        assert!(cask.contains(&format!("  sha256 \"{sha}\"\n")));
        assert!(cask.contains("Lena-#{version}-macos-universal.zip"));
        assert!(render_cask(template, "1.2.3", "nope").is_err());
        assert!(render_cask(template, "1.2.3\"; x", &sha).is_err());
    }

    #[test]
    fn the_cask_url_matches_the_zip_the_release_builds() {
        let template = CASK;
        let url = zip_name("#{version}", "universal");
        assert!(template.contains(&format!("v#{{version}}/{url}")), "{url}");
    }
}
