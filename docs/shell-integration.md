# Shell integration

`app/shell/terminal.zsh` marks each prompt, command line, command and exit status with OSC 133
(`A`, `B`, `C`, `D`) and reports the folder with OSC 7. The prompt marks power ⌘↑ and ⌘↓,
which scroll to the previous and next prompt.

## How it loads

When the login shell (`$SHELL`) is zsh, the app writes `app/shell/zsh/.zshenv` and
`app/shell/terminal.zsh` to `~/Library/Caches/terminal/shell/` and starts the shell with
`ZDOTDIR` pointing at the `zsh` folder there. That `.zshenv`:

1. puts your `ZDOTDIR` back (the app passes it on as `TERMINAL_ZDOTDIR`), or unsets it, so zsh
   reads your `.zprofile`, `.zshrc` and `.zlogin` as usual;
2. sources your own `.zshenv`;
3. in interactive shells, sources `terminal.zsh` (its path is in `TERMINAL_SHELL_INTEGRATION`).

Tool panels and commands the app runs itself start without it.

## Turning it off

`shell-integration = off` in `~/.config/terminal/config`, or the "Shell integration" switch in
Settings → Terminal, starts zsh with your own `ZDOTDIR` and environment, as if the app were not
there. ⌘↑ and ⌘↓ and the command blocks then have no marks to work with, unless you load the
script by hand as below. A change applies to panes opened after it.

## Loading it by hand

A shell the app did not start (another login shell, `exec zsh`, a remote host with a copy of
the script) can source it from `~/.zshrc`; it loads once per shell:

```zsh
[[ -r $TERMINAL_SHELL_INTEGRATION ]] && source "$TERMINAL_SHELL_INTEGRATION"
```
