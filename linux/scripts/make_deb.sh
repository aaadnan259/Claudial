#!/usr/bin/env bash
# Builds Claudial-v<version>-linux-<arch>.deb and its .sha256 checksum using dpkg-deb.
set -euo pipefail

VERSION="${1:-0.0.0}"
ARCH="${2:-x64}"
DEB_ARCH="amd64"
if [[ "$ARCH" == "arm64" ]]; then
  DEB_ARCH="arm64"
fi

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BIN="${ROOT}/linux/target/release/claudial"
OUT_DIR="${ROOT}/linux/build"

if [[ ! -x "$BIN" ]]; then
  echo "error: release binary not found at $BIN (run cargo build --release first)" >&2
  exit 1
fi

mkdir -p "$OUT_DIR"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

mkdir -p "$STAGE/DEBIAN"
mkdir -p "$STAGE/usr/bin"
mkdir -p "$STAGE/usr/share/applications"
mkdir -p "$STAGE/usr/share/icons/hicolor/512x512/apps"
mkdir -p "$STAGE/usr/share/gnome-shell/extensions/claudial@aaadnan259.github.io"

cp "$BIN" "$STAGE/usr/bin/claudial"
chmod 755 "$STAGE/usr/bin/claudial"

cp "$ROOT/linux/gnome-extension/claudial@aaadnan259.github.io/"* \
   "$STAGE/usr/share/gnome-shell/extensions/claudial@aaadnan259.github.io/"
chmod 644 "$STAGE/usr/share/gnome-shell/extensions/claudial@aaadnan259.github.io/"*

cp "$ROOT/docs/images/icon-dark.png" "$STAGE/usr/share/icons/hicolor/512x512/apps/claudial-dark.png"
cp "$ROOT/docs/images/icon-light.png" "$STAGE/usr/share/icons/hicolor/512x512/apps/claudial-light.png"
cp "$ROOT/docs/images/icon-dark.png" "$STAGE/usr/share/icons/hicolor/512x512/apps/claudial.png"
chmod 644 "$STAGE/usr/share/icons/hicolor/512x512/apps/"*.png

cat > "$STAGE/usr/share/applications/claudial.desktop" << 'EOF'
[Desktop Entry]
Version=1.0
Type=Application
Name=Claudial
GenericName=Claude Usage Monitor
Comment=Your Claude plan limits, always in view
Exec=/usr/bin/claudial
Icon=claudial-dark
Terminal=false
Categories=Utility;Monitor;
Keywords=claude;anthropic;usage;limits;ai;
StartupWMClass=claudial
StartupNotify=false
EOF
chmod 644 "$STAGE/usr/share/applications/claudial.desktop"

INSTALLED_KB=$(du -sk "$STAGE/usr" | awk '{print $1}')
cat > "$STAGE/DEBIAN/control" << EOF
Package: claudial
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${DEB_ARCH}
Installed-Size: ${INSTALLED_KB}
Depends: libgtk-4-1, libcairo2, libpango-1.0-0, libpangocairo-1.0-0, curl
Maintainer: aaadnan259 <aaadnan259@users.noreply.github.com>
Homepage: https://github.com/aaadnan259/Claudial
Description: Native Claude plan usage monitor for Linux
 Shows your Claude Pro/Max 5-hour session and weekly limits live in the
 desktop top bar with a frosted details card, pace forecast, 5-hour timeline,
 local Claude Code activity heatmap, and desktop alerts.
EOF
chmod 644 "$STAGE/DEBIAN/control"
find "$STAGE" -type d -exec chmod 0755 {} +

NAME="Claudial-v${VERSION}-linux-${ARCH}.deb"
DEB="$OUT_DIR/$NAME"
dpkg-deb --root-owner-group --build "$STAGE" "$DEB" >/dev/null
(cd "$OUT_DIR" && sha256sum "$NAME" > "${NAME}.sha256")
echo "Built $DEB"
cat "$OUT_DIR/${NAME}.sha256"
