#!/bin/sh
# Korskompilera servern för Raspberry Pi (aarch64, statisk musl) och bygg webbappen.
#   brew install zig && cargo install --locked cargo-zigbuild                    (en gång)
#   rustup toolchain install nightly-2024-08-15 -t aarch64-unknown-linux-musl    (en gång)
#   Flutter 3.19.6; ange sökvägen med FLUTTER=... om den inte ligger i PATH
# Resultat: deploy/pi/rustlingchains-pi.tar.gz med bin/ och web/.
set -eu
cd "$(dirname "$0")/.."
TARGET=aarch64-unknown-linux-musl
FLUTTER="${FLUTTER:-flutter}"
TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo zigbuild --release --target "$TARGET" --bins
(cd client && "$FLUTTER" build web --release --pwa-strategy=none)
OUT=deploy/pi
rm -rf "$OUT"
mkdir -p "$OUT/bin"
cp "$TARGET_DIR/$TARGET/release/ctp_fantasy" "$TARGET_DIR/$TARGET/release/create_admin" "$OUT/bin/"
cp -R client/build/web "$OUT/web"
COPYFILE_DISABLE=1 tar --no-xattrs -czf "$OUT/rustlingchains-pi.tar.gz" -C "$OUT" bin web
echo "$OUT/rustlingchains-pi.tar.gz"
