#!/bin/sh
# Builds the engine for macOS (Apple silicon and Intel in one file) and Windows (x64)
# and puts both into plugin/bin. Needs Rust, the targets below and, for Windows, MinGW.
#   rustup target add aarch64-apple-darwin x86_64-apple-darwin x86_64-pc-windows-gnu
#   brew install mingw-w64
set -eu
cd "$(dirname "$0")/../engine"
# keep the build machine's folders (and user name) out of the binaries
export RUSTFLAGS="--remap-path-prefix=$HOME=~ --remap-path-prefix=$(pwd)=voice-mod"
for target in aarch64-apple-darwin x86_64-apple-darwin x86_64-pc-windows-gnu; do
  cargo build --release --locked --target "$target"
done
bin=../plugin/bin
mkdir -p "$bin"
lipo -create -output "$bin/voice-mod" \
  target/aarch64-apple-darwin/release/voice-mod target/x86_64-apple-darwin/release/voice-mod
codesign --force --sign - "$bin/voice-mod"
cp target/x86_64-pc-windows-gnu/release/voice-mod.exe "$bin/voice-mod.exe"
ls -l "$bin"
