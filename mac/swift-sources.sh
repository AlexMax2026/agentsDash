#!/bin/bash
# Bash 3.2 globs omit hidden entries and keep each path intact.
swift_sources=()
collect_swift_sources() {
  local LC_ALL=C path
  for path in "$1"/*; do
    [[ ! -L "$path" ]] || continue
    if [[ -d "$path" ]]; then
      case "${path##*/}" in
        generated|Generated|build|DerivedData) continue ;;
      esac
      case "$path" in
        # Targets of their own. See mac/build.sh.
        mac/MenuBar|mac/Helper|mac/Island) continue ;;
      esac
      collect_swift_sources "$path" "${2:-}"
    elif [[ -f "$path" && "$path" == *.swift && "$path" != "${2:-}" ]]; then
      swift_sources+=("$path")
    fi
  done
}
