#!/bin/sh
# Builds each analysis for WebAssembly into library/modules/<id>/analysis.wasm.
set -e
cd "$(dirname "$0")"
rustup target add wasm32-unknown-unknown >/dev/null
cargo build --release --target wasm32-unknown-unknown
for p in bca plaque qpcr; do
  cp "target/wasm32-unknown-unknown/release/$p.wasm" "../library/modules/$p/analysis.wasm"
  ls -l "../library/modules/$p/analysis.wasm"
done
