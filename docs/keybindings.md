# Keyboard shortcuts

Every shortcut lives in one table, `ACTIONS` in [`app/src/actions.rs`](../app/src/actions.rs). The
command palette (⇧⌘P), the help overlay (⌘/) and the settings list all read it, so they never
disagree with this page; a test fails when two actions share a chord. Actions without a shortcut
run from the palette.

The defaults follow what macOS and the common macOS terminals (Terminal.app, iTerm2, Ghostty,
WezTerm) agree on. Where they disagree, the macOS-wide convention wins, then the one most of them
share. Shortcuts for this app's own features go on ⇧⌘ letters none of them use.

## General

| Keys | Action |
|---|---|
| ⇧⌘P | Command palette |
| ⌘P | Open project |
| ⌘, | Settings |
| ⌘/ | Keyboard shortcuts and help |
| ⌘+ ⌘− ⌘0 | Font size bigger, smaller, default |

## Tabs

| Keys | Action |
|---|---|
| ⌘T | New tab |
| ⇧⌘T | New tab in a new group |
| ⇧⌘] / ⇧⌘[ | Next / previous tab |
| ⌘1 … ⌘8 | Go to tab 1 … 8 |
| ⌘9 | Go to the last tab |
| ⌃⇧⇟ / ⌃⇧⇞ | Move tab right / left (it joins a neighbouring group when it crosses into one) |
| ⇧⌘H | Connect to host |
| palette | Move tab to group, rename group, close group, sessions, detach tab |

## Panes

| Keys | Action |
|---|---|
| ⌘D / ⇧⌘D | Split right / down |
| ⌘W | Close pane (the tab with its last pane) |
| ⌥⌘ arrows | Focus the pane in that direction |
| ⌃⌘ arrows | Move the divider |
| ⇧⌘↩ | Zoom pane |
| ⌘J | Toggle the drawer |
| palette | Rotate panes |
| ⇧⌘L / ⇧⌘O / ⇧⌘M | Git view, Docker panel, system panel |

## Window

| Keys | Action |
|---|---|
| ⌘B | Toggle sidebar |
| ⇧⌘B | Toggle context panel |
| ⇧⌘J | Toggle status bar |
| ⌘. | Terminal only |

## Search, clipboard and scrolling

| Keys | Action |
|---|---|
| ⌘F, ⌘G, ⇧⌘G | Find, next, previous |
| ⌘C / ⌘V | Copy / paste |
| ⇧⌘C | Copy mode |
| ⇧⌘Space | Quick select |
| ⇧⌘K | Paste a saved password |
| ⇧⇞ / ⇧⇟ | Scroll a page up / down (full-screen programs get the keys) |
| ⌘↖ / ⌘↘ (⌘Home / ⌘End) | Scroll to the top / bottom |
| ⌘↑ / ⌘↓ | Previous / next prompt |

## Commands

| Keys | Action |
|---|---|
| ⇧⌘↑ / ⇧⌘↓ | Previous / next failed command |
| ⇧⌘U | Copy the last command's output |
| ⇧⌘Y | Copy the last command |
| ⇧⌘R | Re-run the last command |
| ⌘K | Clear screen and scrollback |

## Line editing

Sent to the shell as the bytes readline and zsh expect.

| Keys | Action |
|---|---|
| ⌘← / ⌘→ | Start / end of line |
| ⇧⌘← / ⇧⌘→ | Select to start / end of line (zsh) |
| ⌥← / ⌥→ | Word back / forward |
| ⌘⌫ | Delete line |
| ⌘Z | Undo |

The left Option key is Meta; the right one types the layout's characters.

## Coming from another terminal

- **Terminal.app, iTerm2, Ghostty**: tabs, splits (iTerm2's ⌘D / ⇧⌘D), pane focus and resize
  (iTerm2's ⌥⌘ and ⌃⌘ arrows), zoom (⇧⌘↩), find, ⌘K, ⌘↑ / ⌘↓ between prompts and ⌘Home /
  ⌘End all work as there. Ghostty users get the same ⇧⌘P palette.
- **WezTerm**: its macOS defaults for tabs, find and font size match. Move tab is on ⌃⇧PageUp /
  PageDown as in WezTerm; ⇧⇞ / ⇧⇟ scroll by page; quick select and copy mode exist (⇧⌘Space,
  ⇧⌘C). WezTerm's leader keys and custom key tables have no equivalent: there is one flat map.
- Not here yet: new window (⌘N), select all (⌘A), rename tab, and rebinding shortcuts from the
  config file.
