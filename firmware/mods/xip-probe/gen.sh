#!/bin/sh
# Rebuild probe_code.h from probe_fn.c with the pi32v2 toolchain.
set -eu
cd "$(dirname "$0")"
TC="${TC:-$(ls -d ../../sdk-build/toolchain/*/pi32v2/bin | head -1)}"
tmp=$(mktemp -d)
"$TC/clang" -target pi32v2 -mcpu=r3 -integrated-as -O1 -fno-unroll-loops -ffreestanding -fno-jump-tables -c probe_fn.c -o "$tmp/p.o"
"$TC/objcopy" -O binary -j .text "$tmp/p.o" "$tmp/p.bin"
if "$TC/objdump" -r "$tmp/p.o" | grep -q "R_"; then echo "probe_fn has relocations" >&2; exit 1; fi
{
    echo "// Made by gen.sh from probe_fn.c. Do not edit."
    echo "static const u8 PROBE_CODE[] __attribute__((aligned(4))) = {"
    od -An -v -tx1 "$tmp/p.bin" | sed 's/ \([0-9a-f][0-9a-f]\)/ 0x\1,/g'
    echo "};"
} > probe_code.h
echo "$(stat -c %s "$tmp/p.bin") bytes"
"$TC/objdump" -d -mcpu=r3 "$tmp/p.o"
rm -rf "$tmp"
