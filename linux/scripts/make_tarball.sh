#!/usr/bin/env bash
# Builds Claudial-v<version>-linux-<arch>.tar.gz and its .sha256 checksum.
set -euo pipefail

VERSION="${1:-0.0.0}"
ARCH="${2:-x64}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BIN="${ROOT}/linux/target/release/claudial"
OUT_DIR="${ROOT}/linux/build"

if [[ ! -x "$BIN" ]]; then
  echo "error: release binary not found at $BIN (run cargo build --release first)" >&2
  exit 1
fi

mkdir -p "$OUT_DIR"
NAME="Claudial-v${VERSION}-linux-${ARCH}"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

mkdir -p "$STAGE/$NAME"
cp "$BIN" "$STAGE/$NAME/claudial"
chmod 755 "$STAGE/$NAME/claudial"
cp "$ROOT/LICENSE" "$STAGE/$NAME/LICENSE"
cat > "$STAGE/$NAME/INSTALL.txt" << 'EOF'
Claudial for Linux
==================

Quick install (for your user account):
  ./claudial --install

This copies `claudial` to ~/.local/bin/claudial, adds Claudial to your
application menu with Dark/Light icons, installs the GNOME Shell top-bar
popover extension (when running GNOME), enables Start at login, and starts it.

To check your Claude Code sign-in from a terminal:
  claudial --diagnose

To uninstall:
  claudial --uninstall
EOF

TAR="$OUT_DIR/${NAME}.tar.gz"
tar -C "$STAGE" -czf "$TAR" "$NAME"
(cd "$OUT_DIR" && sha256sum "${NAME}.tar.gz" > "${NAME}.tar.gz.sha256")
echo "Built $TAR"
cat "$OUT_DIR/${NAME}.tar.gz.sha256"
