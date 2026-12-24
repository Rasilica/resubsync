#!/bin/sh
# Builds web/resubsync.wasm, web/THIRD-PARTY.txt and the Korean page.
# Needs the target: rustup target add wasm32-unknown-unknown
set -e
cd "$(dirname "$0")/.."
crates=target/web-crates
rm -rf "$crates"
cargo vendor --locked "$crates" > /dev/null
for crate in symphonia-core filmcraft-matroska; do
  patch -p1 -d "$crates/$crate" < "web/$crate.patch"
  # Cargo refuses a changed crate unless the checksums of its files are gone.
  sed -i.bak 's/"files":{[^}]*}/"files":{}/' "$crates/$crate/.cargo-checksum.json"
done
RUSTFLAGS="-C target-feature=+simd128" cargo rustc --release --locked --lib --crate-type cdylib \
  --target wasm32-unknown-unknown \
  --config 'source.crates-io.replace-with="changed"' --config "source.changed.directory=\"$crates\""
cp target/wasm32-unknown-unknown/release/resubsync.wasm web/
# Cargo does not notice a changed patch: delete target/wasm32-unknown-unknown after editing one.
sh .github/third-party.sh "$crates" > web/THIRD-PARTY.txt
node web/korean.js
