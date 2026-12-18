# Shell integration for zsh. It marks the prompt, the command line, the command and its exit
# status with OSC 133 (A, B, C and D), which ⌘↑ and ⌘↓ jump between, and reports the folder
# with OSC 7.
#
# The terminal loads it on its own when the login shell is zsh. Elsewhere (a shell started
# another way, or over SSH with a copy of this file), source it from ~/.zshrc:
#
#   [[ -r $TERMINAL_SHELL_INTEGRATION ]] && source "$TERMINAL_SHELL_INTEGRATION"

[[ -o interactive ]] || return 0
(( ${+_terminal_integration} )) && return 0
typeset -g _terminal_integration=1
typeset -gi _terminal_running=0

# The folder as a file URL, with the characters a URL cannot hold escaped.
_terminal_osc7() {
  emulate -L zsh
  setopt extendedglob
  local LC_ALL=C
  local url=${PWD//(#m)[^A-Za-z0-9\/._~-]/%${(l:2::0:)$(( [##16] #MATCH ))}}
  builtin printf '\e]7;file://%s%s\a' "${HOST}" "$url"
}

_terminal_precmd() {
  local ret=$?
  if (( _terminal_running )); then
    builtin printf '\e]133;D;%d\a' "$ret"
    _terminal_running=0
  fi
  _terminal_osc7
  # The start and end of the prompt, put back around PS1 when a theme rewrote it. The start
  # is part of PS1, so zsh sends it again each time it redraws the prompt, and redraw=1 tells
  # the terminal it does: on a resize the terminal clears the prompt instead of rewrapping it,
  # and the right prompt is drawn again where it belongs.
  [[ $PS1 == $'%{\e]133;A;redraw=1\a%}'* ]] || PS1=$'%{\e]133;A;redraw=1\a%}'$PS1
  [[ $PS1 == *$'%{\e]133;B\a%}' ]] || PS1+=$'%{\e]133;B\a%}'
}

_terminal_preexec() {
  builtin printf '\e]133;C\a'
  _terminal_running=1
}

autoload -Uz add-zsh-hook
add-zsh-hook precmd _terminal_precmd
add-zsh-hook preexec _terminal_preexec
