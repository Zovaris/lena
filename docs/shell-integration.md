# Shell integration

`app/shell/lena.zsh` marks each prompt, command line, command and exit status with OSC 133
(`A`, `B`, `C`, `D`) and reports the folder with OSC 7. The prompt marks power ⌘↑ and ⌘↓,
which scroll to the previous and next prompt.

The `A` mark sits at the start of `PS1`, so zsh sends it each time it draws the prompt, and
carries `redraw=1`: when a pane is resized, the terminal clears the prompt instead of rewrapping
it, and zsh draws it again at the new width. Without it a right prompt (`RPROMPT`) rewraps into
fragments on the next line. Lines above the prompt, earlier prompts included, rewrap like any
other output.

## How it loads

When the login shell (`$SHELL`) is zsh, the app writes `app/shell/zsh/.zshenv` and
`app/shell/lena.zsh` to `~/Library/Caches/lena/shell/` and starts the shell with
`ZDOTDIR` pointing at the `zsh` folder there. That `.zshenv`:

1. puts your `ZDOTDIR` back (the app passes it on as `LENA_ZDOTDIR`), or unsets it, so zsh
   reads your `.zprofile`, `.zshrc` and `.zlogin` as usual;
2. sources your own `.zshenv`;
3. in interactive shells, sources `lena.zsh` (its path is in `LENA_SHELL_INTEGRATION`).

Tool panels and commands the app runs itself start without it.

## Turning it off

`shell-integration = off` in `~/.config/lena/config`, or the "Shell integration" switch in
Settings → Terminal, starts zsh with your own `ZDOTDIR` and environment, as if the app were not
there. ⌘↑ and ⌘↓ and the command blocks then have no marks to work with, unless you load the
script by hand as below. A change applies to panes opened after it.

## Loading it by hand

A shell the app did not start (another login shell, `exec zsh`, a remote host with a copy of
the script) can source it from `~/.zshrc`; it loads once per shell:

```zsh
[[ -r $LENA_SHELL_INTEGRATION ]] && source "$LENA_SHELL_INTEGRATION"
```
