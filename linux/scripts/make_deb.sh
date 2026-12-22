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
# The newest glibc symbol version the binary needs: apt then refuses systems that are too
# old (Debian 12, Ubuntu 22.04) instead of installing a program that can't start.
GLIBC_MIN=$(objdump -T "$BIN" | grep -o 'GLIBC_[0-9][0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -n1)
if [[ -z "$GLIBC_MIN" ]]; then
  echo "error: no GLIBC symbol versions found in $BIN" >&2
  exit 1
fi
# linux/Cargo.toml builds gtk4 with the "v4_10" feature
GTK_MIN="4.10"
cat > "$STAGE/DEBIAN/control" << EOF
Package: claudial
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${DEB_ARCH}
Installed-Size: ${INSTALLED_KB}
Depends: libc6 (>= ${GLIBC_MIN}), libgtk-4-1 (>= ${GTK_MIN}), libcairo2, libpango-1.0-0, libpangocairo-1.0-0, curl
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
