#!/usr/bin/env bash
#
# Double-click entry point for scripts/package-macos.sh.
# Builds dist/CoffeeVisual.app, then offers to open it.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR/.."

status=0
bash "$SCRIPT_DIR/package-macos.sh" "$@" || status=$?

if [ -t 0 ]; then
    if [ "$status" -eq 0 ] && [ -d "dist/CoffeeVisual.app" ]; then
        printf '\nBuilt dist/CoffeeVisual.app\n'
        read -r -p 'Open it now? [y/N] ' reply || true
        case "${reply:-}" in
            [yY]*) open "dist/CoffeeVisual.app" ;;
        esac
    fi
    printf '\nPress Return to close this window...'
    read -r _ || true
fi

exit "$status"
