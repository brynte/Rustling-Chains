#!/bin/sh
# Korskompilera servern för Raspberry Pi (aarch64, statisk musl) och bygg webbappen.
#   brew install zig && cargo install --locked cargo-zigbuild                    (en gång)
#   rustup toolchain install nightly-2024-08-15 -t aarch64-unknown-linux-musl    (en gång)
#   cargo install --locked trunk                                                 (en gång)
# Resultat: deploy/pi/rustlingchains-pi.tar.gz med bin/ och web/.
set -eu
cd "$(dirname "$0")/.."
TARGET=aarch64-unknown-linux-musl
TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo zigbuild --release --target "$TARGET" --bins
(cd frontend && trunk build --release)
OUT=deploy/pi
rm -rf "$OUT"
mkdir -p "$OUT/bin"
cp "$TARGET_DIR/$TARGET/release/ctp_fantasy" "$TARGET_DIR/$TARGET/release/create_admin" "$OUT/bin/"
cp -R frontend/dist "$OUT/web"
COPYFILE_DISABLE=1 tar --no-xattrs -czf "$OUT/rustlingchains-pi.tar.gz" -C "$OUT" bin web
echo "$OUT/rustlingchains-pi.tar.gz"
