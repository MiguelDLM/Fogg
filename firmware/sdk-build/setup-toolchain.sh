#!/usr/bin/env bash
# setup-toolchain.sh — descarga y extrae el toolchain LLVM pi32v2 de JieLi (Linux x86-64).
# Clean-room: solo descarga la herramienta pública del fabricante (como quien baja arm-gcc);
# no redistribuye nada. Idempotente.
#
#   ./setup-toolchain.sh [destino]
#
# Deja el toolchain en <destino>/jieli-linux-toolchains-*/ e imprime el TOOL_DIR
# (…/pi32v2/bin) que espera el Makefile del SDK.
set -euo pipefail

DEST="${1:-$(cd "$(dirname "$0")" && pwd)/toolchain}"
URL="https://pkgman.jieliapp.com/s/linux-toolchain"   # redirige a Aliyun OSS (sin login)
# sha256 conocido del paquete 20260730.1 (26 MB). Si el servidor sirve otra versión,
# se avisa pero no se aborta (el toolchain es el mismo backend pi32v2).
KNOWN_SHA="a1545cddbc451a06bac43eb5cd96d831470c42a97c5c0b1f98879a20fc7647bd"

mkdir -p "$DEST"
cd "$DEST"

tc_dir="$(find . -maxdepth 1 -type d -name 'jieli-linux-toolchains-*' | head -1 || true)"
if [ -n "$tc_dir" ] && [ -x "$tc_dir/pi32v2/bin/clang" ]; then
    echo "[=] toolchain ya presente: $tc_dir"
else
    echo "[*] descargando toolchain…"
    curl -fSL -o tc.tar.xz "$URL"
    got="$(sha256sum tc.tar.xz | cut -d' ' -f1)"
    echo "[*] sha256=$got"
    [ "$got" = "$KNOWN_SHA" ] || echo "[!] sha256 distinto del fijado ($KNOWN_SHA) — versión nueva del toolchain; continúo."
    echo "[*] extrayendo…"
    tar -xJf tc.tar.xz
    rm -f tc.tar.xz
    tc_dir="$(find . -maxdepth 1 -type d -name 'jieli-linux-toolchains-*' | head -1)"
fi

TOOL_DIR="$(cd "$tc_dir/pi32v2/bin" && pwd)"
[ -x "$TOOL_DIR/clang" ] || { echo "[x] no se encontró clang en $TOOL_DIR"; exit 1; }
echo
echo "TOOL_DIR=$TOOL_DIR"
echo "(pásalo a build-sdk.sh o a make: make TOOL_DIR=$TOOL_DIR …)"
