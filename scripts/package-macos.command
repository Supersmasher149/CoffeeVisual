#!/usr/bin/env bash
#
# Double-click entry point for scripts/package-macos.sh.
# Builds CoffeeVisual.app, then offers to open the resulting bundle.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [ ! -t 0 ]; then
    exec bash "$SCRIPT_DIR/package-macos.sh" "$@"
fi

status=0
app="$(COFFEEVISUAL_PACKAGE_RESULT=1 bash "$SCRIPT_DIR/package-macos.sh" "$@")" || status=$?

if [ "$status" -eq 0 ] && [ -n "$app" ]; then
    read -r -p 'Open it now? [y/N] ' reply || true
    case "${reply:-}" in
        [yY]*) open "$app" || status=$? ;;
    esac
fi

printf '\nPress Return to close this window...'
read -r _ || true

exit "$status"
