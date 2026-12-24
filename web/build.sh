#!/bin/sh
# Builds web/resubsync.wasm and web/THIRD-PARTY.txt.
# Needs the target: rustup target add wasm32-unknown-unknown
set -e
cd "$(dirname "$0")/.."
crates=target/web-crates
rm -rf "$crates"
cargo vendor --locked "$crates" > /dev/null
patch -p1 -d "$crates/symphonia-core" < web/symphonia-core.patch
# Cargo refuses a changed crate unless the checksums of its files are gone.
sed -i.bak 's/"files":{[^}]*}/"files":{}/' "$crates/symphonia-core/.cargo-checksum.json"
RUSTFLAGS="-C target-feature=+simd128" cargo rustc --release --locked --lib --crate-type cdylib \
  --target wasm32-unknown-unknown \
  --config 'source.crates-io.replace-with="changed"' --config "source.changed.directory=\"$crates\""
cp target/wasm32-unknown-unknown/release/resubsync.wasm web/
sh .github/third-party.sh "$crates" > web/THIRD-PARTY.txt
