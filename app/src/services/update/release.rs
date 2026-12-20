//! A GitHub release as the updater reads it: its tag, its notes and its assets, from the JSON
//! `gh release view --json tagName,body,assets` prints or the one the REST API answers; the
//! `checksums.txt` beside the zip; and the notes turned into plain lines to show.

use serde_json::Value;

/// A file attached to a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    /// Where to download it from.
    pub url: String,
}

/// A published release.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Release {
    /// Its tag, as `v0.3.0`.
    pub tag: String,
    /// Its notes, in Markdown.
    pub notes: String,
    pub assets: Vec<Asset>,
}

/// The checksums file every release carries.
pub const CHECKSUMS: &str = "checksums.txt";

impl Release {
    /// The release in `json`, from `gh` (`tagName`, assets with `url`) or the REST API
    /// (`tag_name`, assets with `browser_download_url`); `None` when it has no tag.
    pub fn parse(json: &str) -> Option<Release> {
        let v: Value = serde_json::from_str(json).ok()?;
        let tag = v.get("tagName").or_else(|| v.get("tag_name"))?.as_str()?.trim();
        if tag.is_empty() {
            return None;
        }
        let notes = v.get("body").and_then(Value::as_str).unwrap_or_default();
        let assets = v
            .get("assets")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|a| {
                        let name = a.get("name")?.as_str()?;
                        let url = a.get("browser_download_url").or_else(|| a.get("url"))?.as_str()?;
                        Some(Asset {
                            name: name.to_string(),
                            url: url.to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Release {
            tag: tag.to_string(),
            notes: notes.replace("\r\n", "\n"),
            assets,
        })
    }

    /// The version without its `v`.
    pub fn version(&self) -> &str {
        self.tag.trim_start_matches('v')
    }

    fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }

    /// The app's zip for a Mac with CPU `arch` (`arm64` or `x86_64`) and the checksums file: the
    /// universal zip, else the CPU's own, as `install.sh` picks. `Err` names what is missing.
    pub fn download(&self, arch: &str) -> Result<(&Asset, &Asset), String> {
        let sums = self.asset(CHECKSUMS).ok_or_else(|| CHECKSUMS.to_string())?;
        let universal = zip_name(self.version(), "universal");
        let zip = self
            .asset(&universal)
            .or_else(|| self.asset(&zip_name(self.version(), arch)))
            .ok_or(universal)?;
        Ok((zip, sums))
    }
}

/// The release zip of `version` for `arch`, as `xtask release` names it.
pub fn zip_name(version: &str, arch: &str) -> String {
    format!("Lena-{version}-macos-{arch}.zip")
}

/// The sha256 that `checksums.txt` (`shasum -a 256` lines: `<hex>  <name>`, or `<hex> *<name>`
/// in binary mode) gives for `name`, in lower case.
pub fn checksum(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.trim().split_once(char::is_whitespace)?;
        let file = file.trim_start();
        let file = file.strip_prefix('*').unwrap_or(file);
        (file == name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

/// A line of release notes as the chrome shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    /// A Markdown heading, drawn bolder.
    pub heading: bool,
}

/// Release notes in Markdown as plain lines: headings lose their `#`, list items get a bullet,
/// links keep their text, emphasis and code marks go, a pull request's address becomes `#N`, and
/// runs of blank lines fold into one.
pub fn plain(notes: &str) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for raw in notes.lines() {
        let line = raw.trim();
        if line.is_empty() {
            if out.last().is_some_and(|l| !l.text.is_empty()) {
                out.push(Line {
                    text: String::new(),
                    heading: false,
                });
            }
            continue;
        }
        let (heading, body) = match line.trim_start_matches('#') {
            rest if rest.len() < line.len() && rest.starts_with(' ') => (true, rest.trim()),
            _ => (false, line),
        };
        let body = match body
            .strip_prefix("* ")
            .or_else(|| body.strip_prefix("- "))
            .or_else(|| body.strip_prefix("+ "))
        {
            Some(item) => format!("• {}", inline(item)),
            None => inline(body),
        };
        out.push(Line { text: body, heading });
    }
    while out.last().is_some_and(|l| l.text.is_empty()) {
        out.pop();
    }
    out
}

/// One line's inline Markdown as plain text.
fn inline(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let link = after
            .find("](")
            .and_then(|close| Some((close, after[close + 2..].find(')')?)));
        match link {
            Some((close, end)) => {
                out.push_str(&rest[..open]);
                out.push_str(&after[..close]);
                rest = &after[close + 2 + end + 1..];
            }
            None => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    let out = out.replace("**", "").replace("__", "").replace('`', "");
    pulls(&out)
}

/// `… in https://github.com/owner/name/pull/28` as `… (#28)`.
fn pulls(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(at) = rest.find("https://github.com/") {
        let url_end = rest[at..].find(char::is_whitespace).map_or(rest.len(), |e| at + e);
        let url = &rest[at..url_end];
        match url
            .rsplit_once("/pull/")
            .filter(|(_, n)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        {
            Some((_, n)) => {
                let before = rest[..at].strip_suffix(" in ").map_or(&rest[..at], |b| b);
                out.push_str(before);
                out.push_str(&format!(" (#{n})"));
            }
            None => out.push_str(&rest[..url_end]),
        }
        rest = &rest[url_end..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const GH: &str = r###"{"assets":[{"name":"checksums.txt","url":"https://github.com/Zovaris/lena/releases/download/v0.3.0/checksums.txt"},{"name":"install.sh","url":"https://x/install.sh"},{"name":"Lena-0.3.0-macos-universal.zip","url":"https://github.com/Zovaris/lena/releases/download/v0.3.0/Lena-0.3.0-macos-universal.zip"}],"body":"## What's Changed\r\n* feat: an updater by @someone in https://github.com/Zovaris/lena/pull/41\r\n","tagName":"v0.3.0"}"###;

    #[test]
    fn a_release_comes_out_of_gh_json() {
        let r = Release::parse(GH).expect("a release");
        assert_eq!(r.tag, "v0.3.0");
        assert_eq!(r.version(), "0.3.0");
        assert_eq!(r.assets.len(), 3);
        assert!(r.notes.starts_with("## What's Changed\n"));
        let (zip, sums) = r.download("arm64").expect("assets");
        assert_eq!(zip.name, "Lena-0.3.0-macos-universal.zip");
        assert!(zip.url.ends_with("/v0.3.0/Lena-0.3.0-macos-universal.zip"));
        assert_eq!(sums.name, CHECKSUMS);
    }

    #[test]
    fn a_release_comes_out_of_the_rest_api() {
        let json = r#"{"url":"https://api.github.com/x","tag_name":"v0.3.0","body":null,"assets":[
            {"url":"https://api.github.com/assets/1","name":"Lena-0.3.0-macos-arm64.zip","browser_download_url":"https://github.com/d/zip"},
            {"url":"https://api.github.com/assets/2","name":"checksums.txt","browser_download_url":"https://github.com/d/sums"}]}"#;
        let r = Release::parse(json).expect("a release");
        assert_eq!(r.notes, "");
        assert_eq!(
            r.assets[0].url, "https://github.com/d/zip",
            "the download, not the API address"
        );
        assert_eq!(
            r.download("arm64").map(|(z, _)| z.name.as_str()),
            Ok("Lena-0.3.0-macos-arm64.zip")
        );
        assert_eq!(
            r.download("x86_64").map(|_| ()),
            Err("Lena-0.3.0-macos-universal.zip".to_string()),
            "no build for an Intel Mac"
        );
        assert_eq!(Release::parse("{}"), None);
        assert_eq!(Release::parse("not json"), None);
        assert_eq!(Release::parse(r#"{"tag_name":""}"#), None);
    }

    #[test]
    fn unexpected_asset_names_say_what_is_missing() {
        let mut r = Release::parse(GH).unwrap();
        r.assets.retain(|a| a.name != CHECKSUMS);
        assert_eq!(r.download("arm64").map(|_| ()), Err(CHECKSUMS.to_string()));
        let mut r = Release::parse(GH).unwrap();
        r.assets[2].name = "Lena-universal.zip".into();
        assert_eq!(
            r.download("arm64").map(|_| ()),
            Err("Lena-0.3.0-macos-universal.zip".to_string())
        );
    }

    #[test]
    fn checksums_are_found_by_name() {
        let a = "a".repeat(64);
        let b = "B".repeat(64);
        let sums = format!("{a}  Lena-0.3.0-macos-universal.zip\n{b} *install.sh\nshort  other.zip\n");
        assert_eq!(checksum(&sums, "Lena-0.3.0-macos-universal.zip"), Some(a));
        assert_eq!(checksum(&sums, "install.sh"), Some("b".repeat(64)));
        assert_eq!(checksum(&sums, "other.zip"), None, "not a sha256");
        assert_eq!(checksum(&sums, "Lena.zip"), None);
        assert_eq!(checksum("", "x"), None);
    }

    #[test]
    fn notes_read_as_plain_lines() {
        let notes = "## What's Changed\n* fix: **bold** `code` by @a in https://github.com/Zovaris/lena/pull/28\n- see [the docs](https://x.y/docs) [sic]\n\n\n\n**Full Changelog**: https://github.com/Zovaris/lena/compare/v0.2.0...v0.3.0\n\n";
        let lines = plain(notes);
        let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "What's Changed",
                "• fix: bold code by @a (#28)",
                "• see the docs [sic]",
                "",
                "Full Changelog: https://github.com/Zovaris/lena/compare/v0.2.0...v0.3.0",
            ]
        );
        assert!(lines[0].heading && !lines[1].heading);
        assert!(plain("#hashtag").iter().all(|l| !l.heading));
        assert!(plain("").is_empty());
    }
}
