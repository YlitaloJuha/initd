# Temporary .zshenv for this terminal only. Restore normal startup file lookup
# before reading the user's .zshenv, .zprofile, .zshrc and .zlogin.
if [[ -v INITD_ORIGINAL_ZDOTDIR ]]; then
  export ZDOTDIR="$INITD_ORIGINAL_ZDOTDIR"
  unset INITD_ORIGINAL_ZDOTDIR
else
  unset ZDOTDIR
fi
if [[ -r ${ZDOTDIR-$HOME}/.zshenv ]]; then
  builtin source "${ZDOTDIR-$HOME}/.zshenv"
fi
if [[ -o interactive ]]; then
  function _initd_before {
    emulate -L zsh
    local line="$1"
    if [[ -z "$line" || "$line" == [[:space:]]* || "$line" == *[[:cntrl:]]* || ${#line} -gt 2048 ]]; then
      line=''
    fi
    line=${line//\%/%25}
    builtin printf '\033]1337;initd;__TAG__;begin;%s\a' "${line//;/%3B}"
  }
  function _initd_after {
    local rc=$?
    emulate -L zsh
    builtin printf '\033]1337;initd;__TAG__;end;%s\a' "$rc"
    local dir=${PWD//\%/%25}
    if [[ "$dir" != *[[:cntrl:]]* ]]; then
      builtin printf '\033]1337;initd;__TAG__;folder;%s\a' "${dir//;/%3B}"
    fi
  }
  preexec_functions+=(_initd_before)
  precmd_functions=(_initd_after "${precmd_functions[@]}")
fi
