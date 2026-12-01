#!/usr/bin/env bash
#
# package-macos.sh - build CoffeeVisual and wrap it in a double-clickable .app
#
# The app embeds all of its assets (font via include_bytes!, shader via
# embedded_asset!), so the bundle needs no external assets at runtime.

set -euo pipefail

# The interactive wrapper captures only the path offered for opening.
if [ "${COFFEEVISUAL_PACKAGE_RESULT:-}" = 1 ]; then
    exec 3>&1 1>&2
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_NAME="CoffeeVisual"
BUNDLE_ID="com.github.supersmasher149.CoffeeVisual"
MIN_MACOS="11.0"

OUT_DIR="dist"
PROFILE="release"
SIGN=1
OPEN_APP=0

usage() {
    cat <<'EOF'
Usage: scripts/package-macos.sh [options]

Build coffee_visual and assemble dist/CoffeeVisual.app.

Options:
  -o, --out DIR   Output directory (default: dist)
      --debug     Build the dev profile instead of release
      --no-sign   Skip the ad-hoc code signature
      --open      Open the built app when done
  -h, --help      Show this help
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        -o|--out)
            if [ $# -lt 2 ]; then
                echo "error: $1 needs a directory" >&2
                exit 2
            fi
            OUT_DIR="$2"
            shift 2
            ;;
        --debug)
            PROFILE="debug"
            shift
            ;;
        --no-sign)
            SIGN=0
            shift
            ;;
        --open)
            OPEN_APP=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "error: unknown option: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if [ "$(uname -s)" != "Darwin" ]; then
    echo "error: this script packages a macOS .app and only runs on macOS" >&2
    exit 1
fi

cd "$ROOT"

VERSION="$(awk -F'"' '/^version = /{print $2; exit}' Cargo.toml)"
if [ -z "$VERSION" ]; then
    echo "error: could not read the package version from Cargo.toml" >&2
    exit 1
fi

if ! command -v python3 >/dev/null 2>&1; then
    echo "error: Python 3 is required to read Cargo build output" >&2
    exit 1
fi

# Keep packaging artifacts separate from the target directory worktrees may share.
# Cargo reports the executable path, including any configured target triple.
BUILD_ARGS=(--locked --bin coffee_visual --target-dir "$ROOT/target/macos-package"
    --message-format=json-render-diagnostics)
if [ "$PROFILE" = "release" ]; then
    BUILD_ARGS+=(--release)
fi

echo "==> Building coffee_visual ($PROFILE)"
BIN="$(cargo build "${BUILD_ARGS[@]}" | python3 -c '
import json
import sys

executable = None
for line in sys.stdin:
    if not line.startswith("{"):
        continue
    message = json.loads(line)
    if message.get("reason") != "compiler-artifact":
        continue
    target = message["target"]
    if target["name"] == "coffee_visual" and "bin" in target["kind"]:
        executable = message.get("executable")
if executable:
    print(executable)
')"
if [ ! -f "$BIN" ] || [ ! -x "$BIN" ]; then
    echo "error: Cargo did not report a usable coffee_visual executable${BIN:+: $BIN}" >&2
    exit 1
fi

APP="$OUT_DIR/$APP_NAME.app"
echo "==> Packaging $APP"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

cp "$BIN" "$APP/Contents/MacOS/$APP_NAME"
chmod +x "$APP/Contents/MacOS/$APP_NAME"
cp LICENSE "$APP/Contents/Resources/LICENSE"
cp assets/fonts/FiraMono-LICENSE.txt "$APP/Contents/Resources/"

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleExecutable</key>
    <string>$APP_NAME</string>
    <key>CFBundleIdentifier</key>
    <string>$BUNDLE_ID</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>$APP_NAME</string>
    <key>CFBundleDisplayName</key>
    <string>$APP_NAME</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$VERSION</string>
    <key>CFBundleVersion</key>
    <string>$VERSION</string>
    <key>LSMinimumSystemVersion</key>
    <string>$MIN_MACOS</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.games</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
    <key>NSHumanReadableCopyright</key>
    <string>CoffeeVisual, MIT licensed. Not affiliated with Probat.</string>
</dict>
</plist>
EOF

xattr -cr "$APP" 2>/dev/null || true

if [ "$SIGN" -eq 1 ]; then
    echo "==> Ad-hoc signing $APP"
    codesign --force --sign - "$APP"
else
    echo "==> Skipping code signature"
fi

ABS_APP="$(cd "$OUT_DIR" && pwd)/$APP_NAME.app"
echo
echo "Built $ABS_APP"
echo "Open it with: open \"$ABS_APP\""

if [ "$OPEN_APP" -eq 1 ]; then
    open "$ABS_APP"
elif [ "${COFFEEVISUAL_PACKAGE_RESULT:-}" = 1 ]; then
    printf '%s\n' "$ABS_APP" >&3
fi
