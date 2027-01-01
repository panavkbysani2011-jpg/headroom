#!/usr/bin/env bash
# Builds the program that goes to other people. Folder names of the laptop it is built on, and with them the user name, stay out of it.
set -e
cd "$(dirname "$0")/../app"
export PATH="$PATH:$USERPROFILE/.cargo/bin:$USERPROFILE/tools/mingw64/bin"
here="$(cygpath -w "$PWD")"
cargo_home="$(cygpath -w "${CARGO_HOME:-$USERPROFILE/.cargo}")"
rust_home="$(cygpath -w "$(rustc --print sysroot)")"
# Separated by 0x1f, because a folder can have spaces in its name.
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$cargo_home=cargo"$'\x1f'"--remap-path-prefix=$rust_home=rust"$'\x1f'"--remap-path-prefix=$here=headroom"
nice -n 10 cargo build -j "${JOBS:-2}" --release -p headroom -p headroom-lab "$@"
names=$(grep -aoi "users.\{0,2\}$USERNAME" target/release/headroom.exe | wc -l)
echo "own user name found in the program: $names times"
