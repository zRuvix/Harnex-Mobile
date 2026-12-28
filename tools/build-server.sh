#!/usr/bin/env bash
# Builds the server program for both kinds of processor and packs it for the app and for hand.
#   rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl
#   apt install musl-tools gcc-aarch64-linux-gnu
set -euo pipefail
cd "$(dirname "$0")/../server"
OUT=../out/server
mkdir -p "$OUT"
for arch in ${1:-x86_64 aarch64}; do
  cargo build --release -p harnex-server --target "$arch-unknown-linux-musl"
  cp "target/$arch-unknown-linux-musl/release/harnex" "$OUT/harnex-$arch"
  gzip -9 -n -c "$OUT/harnex-$arch" > "$OUT/harnex-$arch.gz"
done
(cd "$OUT" && sha256sum harnex-*[!z] > SHA256SUMS && ls -l)
