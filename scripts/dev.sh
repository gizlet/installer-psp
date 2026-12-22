#!/usr/bin/env bash
# The project's commands; README.md describes each.
set -euo pipefail
cd "$(dirname "$0")/.."
command=${1:-run}
if (($#)); then shift; fi
case "$command" in
  # The desktop build runs in demo mode unless GIZLET_HOST_SOCK or explicit flags say otherwise.
  run)
    if [[ -z "${GIZLET_HOST_SOCK:-}" && -z "${INSTALLER_DEMO:-}" ]]; then
      export INSTALLER_DEMO=1
    fi
    exec cargo run --locked --release -- "$@" ;;
  test) exec cargo test --locked "$@" ;;
  build) exec cargo build --locked --release "$@" ;;
  package)
    if (($# == 0)); then set -- aarch64-unknown-linux-gnu; fi
    for target in "$@"; do
      [[ $target == aarch64-unknown-linux-gnu ]] || { echo "gizlet-installer only ships for Gizlet OS (aarch64-unknown-linux-gnu)" >&2; exit 2; }
      ./scripts/package.sh "$PWD/dist/$target" "$target"
    done ;;
  shots) exec bash scripts/shots.sh "$@" ;;
  *) echo "Unknown command: $command (run, test, build, package, shots)" >&2; exit 2 ;;
esac
