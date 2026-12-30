#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

TARGET="${TAURI_TARGET:-aarch64-apple-darwin}"
BUNDLES="${TAURI_BUNDLES:-app}"

bash scripts/fetch-libcurl-impersonate.sh "$TARGET"

pnpm build

subset_cmd=()
if command -v pyftsubset >/dev/null 2>&1; then
  subset_cmd=(pyftsubset)
elif command -v uvx >/dev/null 2>&1; then
  subset_cmd=(uvx --from "fonttools[woff]" pyftsubset)
fi

if [ "${#subset_cmd[@]}" -gt 0 ]; then
  for font in dist/assets/GeistMonoNerdFontMono-*.woff2; do
    [ -f "$font" ] || continue
    before_bytes=$(stat -f%z "$font")
    tmp_font="${font}.subset.woff2"
    # Keep all standard Unicode text, punctuation, math, box drawing, and OpenType features;
    # strip only unused Nerd Font Private Use Area icons (U+E000-F8FF, U+F0000-FFFFD).
    "${subset_cmd[@]}" "$font" \
      --unicodes="U+0000-DFFF,U+F900-FFFF" \
      --flavor=woff2 \
      --layout-features='*' \
      --output-file="$tmp_font"
    mv "$tmp_font" "$font"
    after_bytes=$(stat -f%z "$font")
    printf "subset %s: %d KB -> %d KB\n" "$(basename "$font")" $((before_bytes / 1024)) $((after_bytes / 1024))
  done
fi

NIGHTLY_TOOLCHAIN="$(rustup toolchain list | awk '/^nightly-/{print $1; exit}')"
HAS_RUST_SRC=0
if [ -n "$NIGHTLY_TOOLCHAIN" ]; then
  if rustup component list --toolchain "$NIGHTLY_TOOLCHAIN" --installed | grep -q '^rust-src'; then
    HAS_RUST_SRC=1
  fi
fi

if [ -n "$NIGHTLY_TOOLCHAIN" ] && [ "$HAS_RUST_SRC" -eq 1 ]; then
  echo "Building ultra-optimized release with $NIGHTLY_TOOLCHAIN (-Z build-std)..."
  RUSTUP_TOOLCHAIN="$NIGHTLY_TOOLCHAIN" \
  RUSTFLAGS="-Z unstable-options -C panic=immediate-abort -C force-unwind-tables=no -Z location-detail=none -Z fmt-debug=none -Z merge-functions=trampolines -C link-arg=-Wl,-dead_strip -C link-arg=-Wl,-x" \
  pnpm exec tauri build \
    --bundles "$BUNDLES" \
    --target "$TARGET" \
    --config '{"build":{"beforeBuildCommand":""}}' \
    -- -Z build-std=std,panic_abort -Z build-std-features=optimize_for_size
else
  echo "Nightly + rust-src not found; building optimized release with stable Rust..."
  RUSTFLAGS="-C force-unwind-tables=no -C link-arg=-Wl,-dead_strip -C link-arg=-Wl,-x" \
  pnpm exec tauri build \
    --bundles "$BUNDLES" \
    --target "$TARGET" \
    --config '{"build":{"beforeBuildCommand":""}}'
fi

APP_PATH="target/${TARGET}/release/bundle/macos/Mandar.app"
BIN_PATH="${APP_PATH}/Contents/MacOS/mandar-app"
if [ -f "$BIN_PATH" ]; then
  echo ""
  ls -lh "$BIN_PATH"
  du -sh "$APP_PATH"
fi
