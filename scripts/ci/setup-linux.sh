#!/usr/bin/env bash
# System packages for building and testing the engine on Ubuntu.
set -euo pipefail
sudo=$([ "$(id -u)" = 0 ] || echo sudo)
$sudo apt-get update -q
$sudo apt-get install -y -q --no-install-recommends \
  libasound2-dev libudev-dev pkg-config libxkbcommon-x11-0 xvfb xdotool xclip xterm imagemagick mesa-vulkan-drivers clang \
  g++-mingw-w64-x86-64 wine
rustup target add wasm32-unknown-unknown x86_64-pc-windows-gnu
command -v npm > /dev/null || exit 0
[ -d "$(npm root -g)/playwright" ] || npm install -g playwright
# Ubuntu has version 108, which is too old.
wasm-opt --version 2> /dev/null | grep -q "version 1[2-9]" ||
  curl -fsSL https://github.com/WebAssembly/binaryen/releases/download/version_132/binaryen-version_132-x86_64-linux.tar.gz | $sudo tar xz -C /usr/local --strip-components 1
npx --yes playwright install --with-deps chromium
