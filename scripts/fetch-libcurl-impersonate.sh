#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="v2.5.0"
TARGET="${1:-${TAURI_ENV_TARGET_TRIPLE:-$(rustc -vV | awk '/^host:/{print $2}')}}"

case "$TARGET" in
  aarch64-apple-darwin)
    ASSET_ARCH="arm64-macos"
    EXPECTED_SHA256="4ff4df4624f86faa3c50936d097b0ca141c47edeaf2943b095ddd836c6fdb106"
    ;;
  x86_64-apple-darwin)
    ASSET_ARCH="x86_64-macos"
    EXPECTED_SHA256="785605188fed2918cf02f9e32a8167f60d7e131e61db6fa46b360e8df874710e"
    ;;
  *)
    echo "libcurl-impersonate is not set up for $TARGET" >&2
    exit 1
    ;;
esac

INSTALL_DIR="$ROOT_DIR/vendor/libcurl-impersonate/$TARGET"
VERSION_FILE="$INSTALL_DIR/VERSION"
if [ -f "$INSTALL_DIR/libcurl-impersonate.a" ] && [ "$(cat "$VERSION_FILE" 2>/dev/null)" = "$VERSION" ]; then
  exit 0
fi

ASSET="libcurl-impersonate-${VERSION}.${ASSET_ARCH}.tar.gz"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

echo "Fetching $ASSET"
curl --fail --silent --show-error --location --retry 3 \
  --output "$WORK_DIR/$ASSET" \
  "https://github.com/lexiforest/curl-impersonate/releases/download/${VERSION}/${ASSET}"

ACTUAL_SHA256="$(shasum -a 256 "$WORK_DIR/$ASSET" | awk '{print $1}')"
if [ "$ACTUAL_SHA256" != "$EXPECTED_SHA256" ]; then
  echo "Checksum mismatch for $ASSET: expected $EXPECTED_SHA256, got $ACTUAL_SHA256" >&2
  exit 1
fi

mkdir "$WORK_DIR/unpacked" "$WORK_DIR/install"
tar -xzf "$WORK_DIR/$ASSET" -C "$WORK_DIR/unpacked"
cp "$WORK_DIR/unpacked/libcurl-impersonate.a" "$WORK_DIR/unpacked"/LICENSE* "$WORK_DIR/install/"
echo "$VERSION" > "$WORK_DIR/install/VERSION"

mkdir -p "$INSTALL_DIR"
cp "$WORK_DIR/install"/* "$INSTALL_DIR/"
echo "Installed $VERSION in $INSTALL_DIR"
