#!/bin/sh
# The Noise wasm the web UI pairs through a relay with (web/src/lib/remote-link.ts): built and put in out/, where the
# UI's build takes it from. Needs the wasm32-unknown-unknown target (rustup target add wasm32-unknown-unknown).
set -e
cd "$(dirname "$0")"
target="${CARGO_TARGET_DIR:-target}"
cargo build --release --target wasm32-unknown-unknown
mkdir -p out
cp "$target/wasm32-unknown-unknown/release/zero_noise.wasm" out/
