#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
(( $# <= 1 )) || { echo "Expected one build mode" >&2; exit 2; }
source mac/swift-sources.sh
collect_swift_sources mac
window_sources=("${swift_sources[@]}")
swift_sources=(
  mac/Bridge/{Bridge,ComputersAPI,HostState,MacReading,PowerService,Pricing,Rule}.swift
  mac/Shared/{AgentWords,Dates,ModelFamily,Numbers,QuitConfirmation,SeriesPalette}.swift
  mac/Shared/Reports/SessionLogo.swift
  # The menu bar app compiles this folder too, so it must not need code of the window.
  mac/Shared/Live/*.swift
  mac/Helper/AgentProcess.swift mac/Island/IslandScene.swift
)
collect_swift_sources mac/MenuBar
menu_sources=("${swift_sources[@]}")
helper_sources=(mac/Helper/*.swift mac/Bridge/{MacReading,PowerService}.swift mac/Shared/AgentWords.swift)
name=agentsDash
profile=release
minimum_system() { plutil -extract LSMinimumSystemVersion raw "$1"; }
minimum=$(minimum_system mac/Info.plist)
# The menu bar app is compiled for the same system as the window, so both have to name it.
[[ "$(minimum_system mac/MenuBar/Info.plist)" == "$minimum" ]] || {
  echo "mac/MenuBar/Info.plist and mac/Info.plist name different minimum systems" >&2; exit 1; }
swift_common=(-swift-version 6 -parse-as-library -warnings-as-errors)
case "${AGENTSDASH_MAC_EDITION-modern}" in
  modern) ;;
  classic) minimum=14.0; swift_common+=(-D AGENTSDASH_CLASSIC) ;;
  *) echo "AGENTSDASH_MAC_EDITION must be modern or classic" >&2; exit 2 ;;
esac
swift_common+=(-target "$(uname -m)-apple-macosx$minimum")
copy_app_info() {
  cp "$1" "$2/Info.plist"
  plutil -replace LSMinimumSystemVersion -string "$minimum" "$2/Info.plist"
}
window_flags=(-import-objc-header mac/Bridge/rules.h)
menu_flags=(-import-objc-header mac/MenuBar/host.h)
# The last target counts. Only the island needs a newer system than the app around it.
island_minimum=$(minimum_system mac/Island/Info.plist)
island_target=(-target "$(uname -m)-apple-macosx$island_minimum")
island_flags=("${island_target[@]}" -application-extension -Xlinker -e -Xlinker _NSExtensionMain)
# Embedded, since a bare executable has no other place for its identifier.
helper_flags=(-Xlinker -sectcreate -Xlinker __TEXT -Xlinker __info_plist -Xlinker mac/Helper/Info.plist)
# The Darwin linker's debug map would expose absolute paths to Rust archive members.
swift_flags=(-O -Xlinker -S)
case "${1:-}" in
  --typecheck|--typecheck=window|--typecheck=menu|--typecheck=island|--typecheck=helper)
    sdk=$(xcrun --show-sdk-version)
    IFS=. read -r major minor _ <<< "$sdk"
    IFS=. read -r required_major required_minor _ <<< "$island_minimum"
    (( major > required_major || (major == required_major && minor >= required_minor) )) || {
      echo "Expected macOS SDK $island_minimum or newer, found $sdk" >&2; exit 1; }
    groups=(window menu island helper)
    if [[ "$1" != --typecheck ]]; then
      groups=("${1#*=}")
      # Concurrent type checks must not write into the same Clang/Swift module cache.
      root="${CARGO_TARGET_DIR:-target}/verification"
      mkdir -p "$root"
      root=$(cd "$root" && pwd -P)
      cache=$(mktemp -d "$root/swift.XXXXXXXX")
      cleanup_typecheck() {
        if [[ -d "$cache" && ! -L "$cache" && "$(cd "$cache" && pwd -P)" == "$root"/swift.???????? ]]; then
          rm -rf -- "$cache"
        fi
      }
      trap cleanup_typecheck EXIT
      swift_common+=(-module-cache-path "$cache")
    fi
    for group in "${groups[@]}"; do
      case "$group" in
        window) inputs=("${window_flags[@]}" "${window_sources[@]}") ;;
        menu) inputs=("${menu_flags[@]}" "${menu_sources[@]}") ;;
        island) inputs=("${island_target[@]}" -application-extension mac/Island/*.swift) ;;
        helper) inputs=("${helper_sources[@]}") ;;
      esac
      xcrun swiftc "${swift_common[@]}" -typecheck "${inputs[@]}"
    done
    exit 0 ;;
  ""|--release) ;;
  *) echo "Usage: mac/build.sh [--release|--typecheck[=window|menu|island|helper]]" >&2; exit 2 ;;
esac
# macOS starts the power helper only for an app with a developer signature, and a stable signature
# keeps its approval across builds. Without a certificate everything else still works.
identity="${AGENTSDASH_SIGN_IDENTITY:-$(security find-identity -v -p codesigning | awk '/"Apple Development: /{print $2; exit}')}"
sign() { codesign --force --options runtime --timestamp=none --sign "${identity:--}" "$@"; }
stage_clock() { python3 -B -c 'import time; print(time.time_ns() // 1000000)'; }
stage() {
  local label="$1" start end elapsed status=passed code=0
  shift
  if [[ -z "${AGENTSDASH_STAGE_LOG:-}" ]]; then
    "$@"
    return
  fi
  start=$(stage_clock) || start=
  "$@" || { code=$?; status=failed; }
  end=$(stage_clock) || end=
  if [[ -n "$start" && -n "$end" ]]; then
    elapsed=$((end - start))
    if (( elapsed < 0 )); then elapsed=0; fi
    printf '%s %s %s %s %s\n' "$label" "$start" "$elapsed" "$status" "${AGENTSDASH_STAGE_TIER:-dev}" \
      >> "$AGENTSDASH_STAGE_LOG" || echo "Cannot record build stage $label" >&2
  else
    echo "Cannot time build stage $label" >&2
  fi
  return "$code"
}
bundle="${AGENTSDASH_BUILD_DIR:-build}/$name.app/Contents"
target="${CARGO_TARGET_DIR:-target}/$profile"
cargo_flags=(--locked --release)
mkdir -p "$bundle/MacOS" "$bundle/Helpers" "$bundle/Resources"
resources="$(cd "$bundle/Resources" && pwd)"
# Rust names the oldest system it builds for. Without this, the C code of its crates is compiled for the
# newest one that the SDK knows. The minimum of the app cannot stand here: with Rust 1.97 and Xcode 27.3,
# macro libraries that are built for macOS 15 or newer and stripped do not load.
deployment=$(rustc --print deployment-target)
export MACOSX_DEPLOYMENT_TARGET="${deployment#*=}"
stage cargo-cli cargo build "${cargo_flags[@]}"
stage cargo-staticlib cargo rustc "${cargo_flags[@]}" --lib --crate-type staticlib
library=("$target/libagentsdash.a" -Xlinker -dead_strip)
copy_app_info mac/Info.plist "$bundle"
cp LICENSE "$bundle/Resources/LICENSE.txt"
cp THIRD-PARTY-LICENSES.txt "$bundle/Resources/THIRD-PARTY-LICENSES.txt"
cp src/eval/dubias/LICENSE "$bundle/Resources/Dubias-LICENSE.txt"
cp -R mac/Resources/SessionLogos "$bundle/Resources/"
cp -R windows/public/annual "$bundle/Resources/"
# Info.plist already names the icon, so the partial plist is not needed. actool runs in a process that
# every checkout shares and that keeps its own current directory, so it needs absolute paths.
xcrun actool "$PWD/mac/Resources/AppIcon.icon" --app-icon AppIcon --compile "$resources" --platform macosx \
  --minimum-deployment-target "$minimum" --output-partial-info-plist /dev/null \
  --output-format human-readable-text --errors --warnings
cp "$target/agentsdash" "$bundle/Helpers/agentsdash"
stage swift-window xcrun swiftc "${swift_common[@]}" "${swift_flags[@]}" "${window_flags[@]}" "${window_sources[@]}" "${library[@]}" \
  -o "$bundle/MacOS/agentsDash"
stage sign-cli sign "$bundle/Helpers/agentsdash"
menu="$bundle/Library/LoginItems/agentsDash Menu Bar.app/Contents"
mkdir -p "$menu/MacOS" "$menu/Resources"
cp "$bundle/Resources/"{AppIcon.icns,Assets.car} mac/Resources/MenuBarIcon.svg "$menu/Resources/"
mkdir -p "$menu/Resources/SessionLogos"
cp mac/Resources/SessionLogos/{claudecode,codex,antigravity}-color.png "$menu/Resources/SessionLogos/"
copy_app_info mac/MenuBar/Info.plist "$menu"
# The window replaces a menu bar app that came from another build.
build="$(uuidgen)"
for info in "$bundle/Info.plist" "$menu/Info.plist"; do
  plutil -insert AgentsDashBuild -string "$build" "$info"
done
stage swift-menu xcrun swiftc "${swift_common[@]}" "${swift_flags[@]}" "${menu_flags[@]}" "${menu_sources[@]}" \
  "${library[@]}" -liconv -framework AppKit -framework CoreServices \
  -framework Security -framework SystemConfiguration -o "$menu/MacOS/agentsDashMenuBar"
# The island belongs to the menu bar app, which stays when the window closes.
island="$menu/PlugIns/agentsDashIsland.appex"
mkdir -p "$island/Contents/MacOS" "$island/Contents/Resources" "$bundle/Library/LaunchDaemons"
cp mac/Island/Info.plist "$island/Contents/Info.plist"
stage swift-island xcrun swiftc "${swift_common[@]}" "${swift_flags[@]}" "${island_flags[@]}" mac/Island/*.swift \
  -o "$island/Contents/MacOS/agentsDashIsland"
cp mac/Helper/local.agentsdash.power.plist "$bundle/Library/LaunchDaemons/"
stage swift-helper xcrun swiftc "${swift_common[@]}" "${swift_flags[@]}" "${helper_flags[@]}" "${helper_sources[@]}" \
  -o "$bundle/Helpers/agentsdash-power"
stage sign-helper sign "$bundle/Helpers/agentsdash-power"
stage sign-island sign --entitlements mac/Island/island.entitlements "$island"
stage sign-menu sign "${menu%/Contents}"
stage sign-app sign "${bundle%/Contents}"
stage verify codesign --verify --deep --strict "${bundle%/Contents}"
echo "Built ${bundle%/Contents}, signed $([[ -n "$identity" && "$identity" != - ]] && echo "with a developer certificate" || echo "ad hoc")"
