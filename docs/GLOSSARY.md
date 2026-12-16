# Glossary

- **Chrome**: the window's own bars around the terminal grid: the tab bar across the top, which is also the titlebar and holds the macOS window buttons, and the status bar along the bottom. Lives in `app/src/chrome/`.
- **Plain row**: one screen row as the terminal thread hands it to the UI: text, color spans, background fills and pinned wide cells. It is `Send`; the UI turns it into a `rune::GridRow`.
- **Terminal thread**: the thread that owns the libghostty-vt terminal (`!Send`), parses PTY output, encodes keys and publishes plain rows.
- **Probe**: the background thread that samples each shell's folder, foreground program, SSH host and git state, and the machine's CPU, memory, battery and clock, for the tab titles and the status bar.
- **SSH tint**: the window background while the active tab runs `ssh`; the `ssh-tint` setting picks it or turns it off.
