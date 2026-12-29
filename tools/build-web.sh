#!/bin/sh
# Builds what the pages need that is not written by hand: the DSP crate as
# WebAssembly, into web/pkg/. As Dreamer's `rust-wasm` builder does it:
# cargo for wasm32-unknown-unknown, then wasm-bindgen --target web.
#
# Needs the wasm32-unknown-unknown target (rust-toolchain.toml asks for it)
# and the wasm-bindgen program at exactly the version of the wasm-bindgen
# crate in Cargo.lock. It installs neither; it says what is missing.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

wanted=$(awk '/^name = "wasm-bindgen"$/ { getline; gsub(/[^0-9.]/, ""); print; exit }' Cargo.lock)
if [ -z "$wanted" ]; then
    echo "Cargo.lock has no wasm-bindgen" >&2
    exit 1
fi
bindgen=${DAUDIO_WASM_BINDGEN:-wasm-bindgen}
found=$("$bindgen" --version 2>/dev/null | awk '{ print $2 }') || found=
if [ "$found" != "$wanted" ]; then
    echo "wasm-bindgen $wanted is needed${found:+, and this is $found}:" >&2
    echo "  cargo install wasm-bindgen-cli --version $wanted --locked" >&2
    exit 1
fi

# Where cargo puts what it builds: its own directory, or the one it was
# told. Taken from elsewhere, an old build would be copied as the new.
built=${CARGO_TARGET_DIR:-$root/target}/wasm32-unknown-unknown/release
cargo build --release --locked -p daudio-dsp-wasm --target wasm32-unknown-unknown
out="$root/web/pkg"
rm -rf "$out"
"$bindgen" --target web --no-typescript --out-dir "$out" \
    "$built/daudio_dsp_wasm.wasm"
# The live engine has no glue: its module is copied as it is, for the
# audio worklet to load.
cargo build --release --locked -p daudio-live-wasm --target wasm32-unknown-unknown
cp "$built/daudio_live_wasm.wasm" "$out/daudio_live.wasm"
ls -l "$out"
