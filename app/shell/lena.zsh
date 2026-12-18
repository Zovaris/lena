# Shell integration for zsh. It marks the prompt, the command line, the command and its exit
# status with OSC 133 (A, B, C and D), which ⌘↑ and ⌘↓ jump between, and reports the folder
# with OSC 7.
#
# The terminal loads it on its own when the login shell is zsh. Elsewhere (a shell started
# another way, or over SSH with a copy of this file), source it from ~/.zshrc:
#
#   [[ -r $LENA_SHELL_INTEGRATION ]] && source "$LENA_SHELL_INTEGRATION"

[[ -o interactive ]] || return 0
(( ${+_lena_integration} )) && return 0
typeset -g _lena_integration=1
typeset -gi _lena_running=0 _lena_prompts=0

# The folder as a file URL, with the characters a URL cannot hold escaped.
_lena_osc7() {
  emulate -L zsh
  setopt extendedglob
  local LC_ALL=C
  local url=${PWD//(#m)[^A-Za-z0-9\/._~-]/%${(l:2::0:)$(( [##16] #MATCH ))}}
  builtin printf '\e]7;file://%s%s\a' "${HOST}" "$url"
}

_lena_precmd() {
  local ret=$?
  if (( _lena_running )); then
    builtin printf '\e]133;D;%d\a' "$ret"
    _lena_running=0
  fi
  _lena_osc7
  _lena_marks
}

# The start and end of the prompt, put back around PS1 each time, as a theme may rewrite it.
# The start is part of PS1, so zsh sends it again each time it redraws the prompt, and
# redraw=1 tells the terminal it does: on a resize the terminal clears the prompt instead of
# rewrapping it, and the right prompt is drawn again where it belongs. The start goes after
# the newlines a prompt begins with, so the block starts on the prompt's first drawn line; the
# first prompt leaves those newlines out, as there is nothing above it to keep apart from.
_lena_marks() {
  emulate -L zsh
  setopt extendedglob
  local a=$'%{\e]133;A;redraw=1\a%}' b=$'%{\e]133;B\a%}'
  local p=$PS1
  [[ $p == "$_lena_ps1" ]] && p=$_lena_user
  typeset -g _lena_user=$p
  p=${p//$a/}
  p=${p%$b}
  local lead=${(M)p##$'\n'##}
  local rest=${p#$lead}
  (( _lena_prompts++ )) || lead=
  typeset -g PS1=$lead$a$rest$b
  typeset -g _lena_ps1=$PS1
}

_lena_preexec() {
  builtin printf '\e]133;C\a'
  _lena_running=1
}

autoload -Uz add-zsh-hook
add-zsh-hook precmd _lena_precmd
add-zsh-hook preexec _lena_preexec
