#!/bin/sh
# Makes the programs for every kind of computer and puts them into docs/, which the web server serves
# as it is. It needs Rust (https://rustup.rs), zig, cargo-zigbuild and Mint's command.
#
#   MINT_PLUGIN_KEY=~/private/plugin-source.key ./build.sh
#
# MINT is the command of Mint, if it isn't `mint`. With --programs it stops before signing.
set -eu
cd "$(dirname "$0")"
name=mint-plugin-free-music
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
grep -q "\"version\": \"$version\"" plugin.json || { echo "plugin.json and Cargo.toml have different versions" >&2; exit 1; }
if [ "${1:-}" != --programs ] && [ -z "${MINT_PLUGIN_KEY:-}" ]; then
    echo "MINT_PLUGIN_KEY must name the key of this source. Another key would lock out everybody who has it" >&2
    exit 1
fi

# Linux for servers: static programs run on any, however old. The others are for volunteers.
kinds="linux-x86_64:x86_64-unknown-linux-musl linux-aarch64:aarch64-unknown-linux-musl
    windows-x86_64:x86_64-pc-windows-gnu macos-x86_64:x86_64-apple-darwin macos-aarch64:aarch64-apple-darwin"
# The programs shouldn't tell where on this computer they were made.
export RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$PWD=/source"
for kind in $kinds; do
    target=${kind#*:}
    case $target in *windows*) ending=.exe ;; *) ending= ;; esac
    rustup target add "$target"
    cargo zigbuild --release --locked --target "$target"
    to=bin/${kind%%:*}
    mkdir -p "$to"
    cp "${CARGO_TARGET_DIR:-target}/$target/release/$name$ending" "$to/$name$ending"
done
[ "${1:-}" = --programs ] && exit

"${MINT:-mint}" source build docs --plugin . --name "Free music" --description "Openly licensed music for every Mint."
