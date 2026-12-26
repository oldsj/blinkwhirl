#!/bin/sh
# Builds circuits-core for iOS and writes its Swift side, into ios/CircuitsCore.
# Usage: scripts/build-core.sh [sim]    sim: only for the simulator, which is quicker
set -eu
cd "$(dirname "$0")/.."

# rustup's Rust, which can build for iOS, before any other one.
for dir in "$HOME/.cargo/bin" /opt/homebrew/opt/rustup/bin; do
  [ -x "$dir/rustup" ] && PATH="$dir:$PATH"
done

export IPHONEOS_DEPLOYMENT_TARGET=18.0
package=ios/CircuitsCore
lib=libcircuits_core.a
sim=aarch64-apple-ios-sim
device=aarch64-apple-ios

set -- "${1:-all}"
targets="--target $sim"
[ "$1" = sim ] || targets="$targets --target $device"
# shellcheck disable=SC2086
cargo build --release --locked --package circuits-core $targets

out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
bindgen() { cargo run --quiet --locked --package bindgen -- "$@" "target/$sim/release/$lib" "$out/$dir"; }
dir=swift; bindgen --swift-sources
dir=headers; bindgen --headers
dir=headers; bindgen --modulemap --module-name circuits_coreFFI --modulemap-filename module.modulemap

set -- -library "target/$sim/release/$lib" -headers "$out/headers"
case $targets in *"$device") set -- "$@" -library "target/$device/release/$lib" -headers "$out/headers" ;; esac
rm -rf "$package/CircuitsCoreFFI.xcframework"
xcodebuild -create-xcframework "$@" -output "$package/CircuitsCoreFFI.xcframework"
mkdir -p "$package/Sources/CircuitsCore"
cp "$out/swift/circuits_core.swift" "$package/Sources/CircuitsCore/CircuitsCore.swift"
