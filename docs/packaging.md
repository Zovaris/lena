# Packaging

The app ships as a macOS `.app` bundle built by `xtask`.

```sh
cargo xtask bundle    # builds target/release/Lena.app
cargo xtask install   # builds it and copies it to ~/Applications/Lena.app
open target/release/Lena.app
```

## What `bundle` does

1. `cargo build --release -p lena`.
2. Lays out `Lena.app/Contents`:
   - `MacOS/lena`: the executable.
   - `Info.plist`: name, bundle identifier, version (from `app/Cargo.toml`), `AppIcon`,
     `LSMinimumSystemVersion` 13.0, `NSHighResolutionCapable`, and
     `CADisableMinimumFrameDurationOnPhone`, without which macOS keeps the display link at
     60 Hz on ProMotion displays even though Rune asks for the display's full rate.
     `LenaSessionProtocol` is the session server's protocol version, which a running Lena reads
     from an update it installed to know whether the new version can attach to its sessions. The
     file is checked with `plutil -lint`.
   - `Resources/AppIcon.icns`: the committed `packaging/AppIcon.icns`. It is generated from
     `packaging/icon.svg` (a cleaned copy of the original artwork, `packaging/icon-source.svg`)
     by `scripts/icon/build.sh`, which renders every size from 16 to 1024 pixels with headless
     Brave or Chrome, packs them with `iconutil` and refreshes `docs/icon.png`. Rerun it after
     changing the SVG; the bundle itself needs no browser.
   - `Resources/fonts/`: the licences of the terminal fonts, from `app/fonts/`. The fonts
     themselves are compiled into the executable.
   - `Resources/shell/`: the zsh integration, from `app/shell/` (see
     [shell integration](shell-integration.md)).
3. Signs the bundle ad hoc (`codesign -s - --deep --force`) and verifies the signature. An ad-hoc
   signature is enough for Notification Center; it is not notarized, so a copy downloaded from
   elsewhere needs the quarantine attribute removed (`xattr -dr com.apple.quarantine`).

The name and identifier are the `APP_NAME` and `BUNDLE_ID` constants in `xtask/src/bundle.rs`;
rename the app there. The identifier is `com.justcallmebryan.lena`: notification permission is
stored under it, so changing it asks for permission again.

## Renamed from "Terminal"

The app was called Terminal (`dev.terminal.app`) before it was Lena. What it kept under the old
name carries over:

- **Settings**: on the first launch without `~/.config/lena/`, the files in `~/.config/terminal/`
  (config, hosts, recent hosts, password labels) are copied there. The old folder is left as it
  was. If the copy fails, Lena keeps reading the old folder.
- **Saved layout**: when there is none under `~/Library/Application Support/lena/`, the one under
  `.../terminal/` is restored once.
- **Passwords**: Keychain items now go under the service "Lena passwords". A password found only
  under "Terminal passwords" is copied to the new service the first time it is pasted; the old
  item stays until the entry is removed in Settings, which deletes both. macOS may ask once to let
  Lena read an item the old build saved.
- **Sessions**: the session server's socket moved to `$TMPDIR/lena-mux-<uid>/`. Shells still
  running in an old server are not reattached; they end when they exit.
- **Shell integration**: zsh gets `LENA_SHELL_INTEGRATION`; `TERMINAL_SHELL_INTEGRATION` is still
  set for one release, for a `~/.zshrc` that sources it by the old name.
- **Notifications**: the new bundle identifier asks for notification permission again.

## At run time

`app/src/services/bundle.rs` finds `Contents/Resources` from the executable's path. Outside a bundle
(`cargo run`, tests, snapshots) nothing changes:

- **Fonts** are the copies compiled into the binary, in and out of a bundle: they are mapped
  from the executable rather than read into memory.
- **Shell integration** is used in place from `Resources/shell`; outside a bundle it is written
  to `~/Library/Caches/lena/shell` as before.
- **Environment.** An app opened from the Finder or the Dock gets launchd's bare `PATH`. When
  the app runs from a bundle without `TERM` set (so not from a terminal), it asks
  `$SHELL -l -i -c 'env -0'` for the login environment (5 second limit) and relaunches itself in
  place with it, marking the new process with `LENA_LOGIN_ENV=1`. If the shell fails or
  hangs, the app starts with the environment it has.
- **Notifications** go through `UNUserNotificationCenter` (`rune-notify`), which needs the
  bundle identifier; clicking one brings the window forward on the tab that posted it. The
  first notification asks for permission. Run bare, the app falls back to `osascript`, whose
  notifications do not report clicks.

## Checking a build

```sh
codesign -dv target/release/Lena.app           # Identifier=com.justcallmebryan.lena, Signature=adhoc
env -i HOME=$HOME /usr/bin/open target/release/Lena.app   # launches as the Finder would
osascript -e 'tell application id "com.justcallmebryan.lena" to quit'
```

Use the bundle identifier rather than `open -a Lena`, which can pick another app with that name.

## Releasing

A release is a pushed tag `v<version>` matching `version` in `app/Cargo.toml`. It publishes, on
the GitHub release of `Zovaris/lena`:

- `Lena-<version>-macos-universal.zip`: `Lena.app` for Apple silicon and Intel (`lipo`), zipped
  with `ditto -c -k --keepParent` so the signature survives;
- `install.sh`, the installer at the repository root;
- `checksums.txt`, `shasum -a 256` of both.

`.github/workflows/release.yml` does it on the tag push. When Actions cannot run, do the same
locally:

```sh
cargo xtask release            # dry run: builds everything into target/dist/ and prints the cask
git tag v0.1.0 && git push origin v0.1.0
cargo xtask release --publish  # gh release create v0.1.0 ... --generate-notes --verify-tag
```

`--arm64` builds for Apple silicon only. `cargo xtask bundle --universal` builds just the
universal app.

### Homebrew

The cask lives in `sthbryan/homebrew-tap`, not here; its template is embedded in
`xtask/src/release.rs`. `cargo xtask release` writes it with the zip's sha256 to
`target/dist/lena.rb`; `cargo xtask cask <sha256> [version]` writes the same file for a zip
already published. The release workflow prints it in the run summary. Copy it to
`Casks/lena.rb` in `sthbryan/homebrew-tap` and push the tap.

### Update check

`app/src/services/update/mod.rs` asks for the latest release of `Zovaris/lena` (`gh` first, then
the public API through `curl`). Without `gh` signed in, that only works once the repository is
public; so do `install.sh` and the cask's download.
