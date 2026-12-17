# Packaging

The app ships as a macOS `.app` bundle built by `xtask`.

```sh
cargo xtask bundle    # builds target/release/Terminal.app
cargo xtask install   # builds it and copies it to ~/Applications/Terminal.app
open target/release/Terminal.app
```

## What `bundle` does

1. `cargo build --release -p terminal`.
2. Lays out `Terminal.app/Contents`:
   - `MacOS/terminal`: the executable.
   - `Info.plist`: name, bundle identifier, version (from `app/Cargo.toml`), `AppIcon`,
     `LSMinimumSystemVersion` 13.0, `NSHighResolutionCapable`, and
     `CADisableMinimumFrameDurationOnPhone`, without which macOS keeps the display link at
     60 Hz on ProMotion displays even though Rune asks for the display's full rate. The file is
     checked with `plutil -lint`.
   - `Resources/AppIcon.icns`: rendered from `packaging/icon.svg` with `sips` at every size
     from 16 to 1024 pixels and packed with `iconutil`.
   - `Resources/fonts/`: the terminal fonts and their licences, from `app/fonts/`.
   - `Resources/shell/`: the zsh integration, from `app/shell/` (see
     [shell integration](shell-integration.md)).
3. Signs the bundle ad hoc (`codesign -s - --deep --force`) and verifies the signature. An ad-hoc
   signature is enough for Notification Center; it is not notarized, so a copy downloaded from
   elsewhere needs the quarantine attribute removed (`xattr -dr com.apple.quarantine`).

The name and identifier are the `APP_NAME` and `BUNDLE_ID` constants in `xtask/src/bundle.rs`;
rename the app there. The identifier is a placeholder (`dev.terminal.app`): notification
permission is stored under it, so changing it asks for permission again.

## At run time

`app/src/bundle.rs` finds `Contents/Resources` from the executable's path. Outside a bundle
(`cargo run`, tests, snapshots) nothing changes:

- **Fonts** are read from `Resources/fonts`; if any is missing, the copies compiled into the
  binary are used.
- **Shell integration** is used in place from `Resources/shell`; outside a bundle it is written
  to `~/Library/Caches/terminal/shell` as before.
- **Environment.** An app opened from the Finder or the Dock gets launchd's bare `PATH`. When
  the app runs from a bundle without `TERM` set (so not from a terminal), it asks
  `$SHELL -l -i -c 'env -0'` for the login environment (5 second limit) and relaunches itself in
  place with it, marking the new process with `TERMINAL_LOGIN_ENV=1`. If the shell fails or
  hangs, the app starts with the environment it has.
- **Notifications** go through `UNUserNotificationCenter` (`rune-notify`), which needs the
  bundle identifier; clicking one brings the window forward on the tab that posted it. The
  first notification asks for permission. Run bare, the app falls back to `osascript`, whose
  notifications do not report clicks.

## Checking a build

```sh
codesign -dv target/release/Terminal.app           # Identifier=dev.terminal.app, Signature=adhoc
env -i HOME=$HOME /usr/bin/open target/release/Terminal.app   # launches as the Finder would
osascript -e 'tell application id "dev.terminal.app" to quit'
```

Use the bundle identifier rather than `open -a Terminal`, which can pick Apple's Terminal.
