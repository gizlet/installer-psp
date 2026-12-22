#!/usr/bin/env bash
# scripts/shots.sh: captures Store screenshots (1024x768, 4:3) in hidden windows
# using INSTALLER_DEMO=1 against the repo's real rules/asset-rules.json.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked --release
scale=1
if [[ $(uname) == Darwin ]] && system_profiler SPDisplaysDataType 2>/dev/null | grep -q Retina; then scale=2; fi
mkdir -p store
shot() { # file width height [env...]
  local file=$1 w=$2 h=$3
  shift 3
  env INSTALLER_DEMO=1 GIZLET_LANG="${SHOT_LANG:-zh-CN}" \
    INSTALLER_WINDOW="$((w / scale))x$((h / scale))" INSTALLER_CAPTURE="$PWD/store/$file" "$@" \
    perl -e 'alarm 60; exec @ARGV' ./target/release/gizlet-installer
  echo "store/$file"
}
shot all.png 1024 768 INSTALLER_TAB=0
shot installable.png 1024 768 INSTALLER_TAB=1
shot installed.png 1024 768 INSTALLER_TAB=2
