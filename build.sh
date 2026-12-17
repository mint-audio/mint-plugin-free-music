#!/bin/sh
# Makes the programs for both kinds of computers and puts them into docs/, which the web server serves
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

# Static programs run on any Linux, however old.
targets="x86_64-unknown-linux-musl aarch64-unknown-linux-musl"
# The programs shouldn't tell where on this computer they were made.
export RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$PWD=/source"
# shellcheck disable=SC2086
rustup target add $targets
for target in $targets; do
    cargo zigbuild --release --locked --target "$target"
    to=bin/linux-${target%%-*}
    mkdir -p "$to"
    cp "${CARGO_TARGET_DIR:-target}/$target/release/$name" "$to/$name"
done
[ "${1:-}" = --programs ] && exit

"${MINT:-mint}" source build docs --plugin . --name "Free music" --description "Openly licensed music for every Mint."
