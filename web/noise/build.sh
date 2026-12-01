#!/bin/sh
# The Noise wasm the web UI pairs through a relay with (web/src/lib/remote-link.ts): built and put in out/, where the
# UI's build takes it from. Needs the wasm32-unknown-unknown target (rustup target add wasm32-unknown-unknown).
set -e
cd "$(dirname "$0")"
# A target folder of its own unless one is given: a global target-dir (~/.cargo/config.toml) would put it elsewhere.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cargo build --release --target wasm32-unknown-unknown
target="$CARGO_TARGET_DIR"
mkdir -p out
cp "$target/wasm32-unknown-unknown/release/zero_noise.wasm" out/
