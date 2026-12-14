yalla() {
  local root dir
  if (( $# == 1 )) && [[ $1 != -* ]] &&
     root=$(command yalla root 2>/dev/null) && [[ -n $root ]] &&
     dir=$(command yalla path "$1" 2>/dev/null) && [[ -n $dir ]]; then
    export YALLA_HOME=$root
    # New panes inherit the tmux session env, not this shell's exports.
    [[ -n $TMUX ]] && command tmux set-environment YALLA_HOME "$root" 2>/dev/null
    builtin cd -- "$dir"
    return
  fi
  command yalla "$@"
}

_yalla() {
  (( CURRENT == 2 )) || return 1
  local -a repos commands
  local line ret=1
  for line in ${(f)"$(command yalla aliases 2>/dev/null)"}; do
    # _describe splits name and description on the first unescaped `:`.
    repos+=("${${line%%$'\t'*}//:/\\:}:${line#*$'\t'}")
  done
  commands=(
    'dirty:git overview of all repos'
    'aliases:list aliases and their repo paths'
    'help:show usage'
  )
  _describe -t repos 'repo' repos && ret=0
  _describe -t commands 'command' commands && ret=0
  return ret
}

(( $+functions[compdef] )) && compdef _yalla yalla
