# Lena points ZDOTDIR here so zsh reads this file first. It puts the user's ZDOTDIR
# back, so zsh goes on to read their .zprofile, .zshrc and .zlogin as usual, loads their
# .zshenv as zsh would have, and then the shell integration in interactive shells.

if [[ -n ${LENA_ZDOTDIR+x} ]]; then
  ZDOTDIR=$LENA_ZDOTDIR
  unset LENA_ZDOTDIR
elif [[ -n ${TERMINAL_ZDOTDIR+x} ]]; then
  # The name before the rename; dropped next release.
  ZDOTDIR=$TERMINAL_ZDOTDIR
  unset TERMINAL_ZDOTDIR
else
  unset ZDOTDIR
fi

{
  [[ -r ${ZDOTDIR:-$HOME}/.zshenv ]] && builtin source -- "${ZDOTDIR:-$HOME}/.zshenv"
} always {
  [[ -o interactive && -r $LENA_SHELL_INTEGRATION ]] && builtin source -- "$LENA_SHELL_INTEGRATION"
}
