yalla() {
  local root dir
  if (( $# == 1 )) && [[ $1 != -* ]] &&
     root=$(command yalla root 2>/dev/null) && [[ -n $root ]] &&
     dir=$(command yalla path "$1" 2>/dev/null) && [[ -n $dir ]]; then
    export YALLA_HOME=$root
    builtin cd -- "$dir"
    return
  fi
  command yalla "$@"
}
