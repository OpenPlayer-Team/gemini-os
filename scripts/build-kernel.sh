#!/usr/bin/env sh
set -eu

cd "$(dirname "$0")/.."

rustup target add x86_64-unknown-none
cargo build --release --target x86_64-unknown-none

KERNEL="target/x86_64-unknown-none/release/gemini-os-kernel"
test -s "$KERNEL"
file "$KERNEL"
printf '\nKernel ELF built: %s\n' "$KERNEL"
