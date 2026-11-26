#!/usr/bin/env bash
# Decompile the firmware and compare every function with the interpreter.
#   check.sh <pi32v2/bin> <firmware.ufw> <work dir> [runs per function]
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
cd "$here/../.."
cargo build --release -q -p jlufw-decomp
./target/release/jlufw-decomp "$1" "$2" "$3" "$here/names/names.tsv" "$here/names/rom.tsv" --test "${4:-96}"
make -s -C "$3/check" -j"$(nproc)" check
cd "$3/check" && ./check
