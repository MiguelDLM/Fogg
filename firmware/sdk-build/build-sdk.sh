#!/usr/bin/env bash
# build-sdk.sh — compila un SDK de reloj/soundbox JieLi (br28/br35) a sdk.elf + app.bin
# en Linux con el toolchain pi32v2. Reproduce el camino verificado el 2026-11-23.
#
#   ./build-sdk.sh <ruta-SDK> [TOOL_DIR]
#
# <ruta-SDK>: raíz del repo del SDK (p.ej. .../ac701n_soundbox_sdk) o su subdir con el Makefile.
# TOOL_DIR  : .../pi32v2/bin (si se omite, se busca bajo ./toolchain).
#
# Hace: arregla el casing de libs (gotcha Linux), pre_build, make sdk.elf, y objcopy -> app.bin.
# No usa wine ni herramientas de Windows. El post-build del SDK falla en pasos propietarios
# (host-client/strip-ini) que no necesitamos — app.bin se genera antes de eso.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"

SDK_IN="${1:?uso: $0 <ruta-SDK> [TOOL_DIR]}"
TOOL_DIR="${2:-}"

# ---- localizar el directorio con el Makefile (raíz de build) -------------------
find_mkroot() {
    for c in "$1" "$1/sdk" "$1/SDK"; do
        [ -f "$c/Makefile" ] && [ -d "$c/cpu" ] && { echo "$c"; return 0; }
    done
    # búsqueda somera
    local m; m="$(find "$1" -maxdepth 3 -name Makefile -printf '%h\n' 2>/dev/null | while read -r d; do [ -d "$d/cpu" ] && echo "$d" && break; done)"
    [ -n "$m" ] && { echo "$m"; return 0; }
    return 1
}
MKROOT="$(find_mkroot "$SDK_IN")" || { echo "[x] no encuentro Makefile+cpu/ bajo $SDK_IN"; exit 1; }
CPU="$(ls "$MKROOT/cpu" | head -1)"      # br28, br35, …
echo "[*] build root: $MKROOT   cpu: $CPU"

# ---- localizar el toolchain ----------------------------------------------------
if [ -z "$TOOL_DIR" ]; then
    TOOL_DIR="$(find "$HERE/toolchain" -maxdepth 3 -type d -path '*/pi32v2/bin' 2>/dev/null | head -1 || true)"
fi
[ -n "$TOOL_DIR" ] && [ -x "$TOOL_DIR/clang" ] || { echo "[x] TOOL_DIR inválido ($TOOL_DIR). Corre setup-toolchain.sh o pásalo como 2º arg."; exit 1; }
echo "[*] TOOL_DIR: $TOOL_DIR"

cd "$MKROOT"

# ---- gotcha Linux: casing de las .a referenciadas en el Makefile ---------------
# El Makefile (hecho en Windows) puede pedir p.ej. lib_plateReverb_adv.a cuando el
# fichero es lib_platereverb_adv.a. En Linux (case-sensitive) el link falla.
echo "[*] revisando casing de libs…"
grep -oE "cpu/$CPU/liba/[A-Za-z0-9_]+\.a" Makefile | sort -u | while read -r rel; do
    [ -e "$rel" ] && continue
    want="$(basename "$rel")"
    real="$(ls "cpu/$CPU/liba" | grep -ixF "$want" | head -1 || true)"
    if [ -n "$real" ]; then
        ln -sf "$real" "cpu/$CPU/liba/$want"
        echo "    symlink $want -> $real"
    else
        echo "    [!] falta $want y no hay variante por casing (puede fallar el link)"
    fi
done

ulimit -n 8192 2>/dev/null || true

echo "[*] pre_build…"
make pre_build TOOL_DIR="$TOOL_DIR" >/dev/null

echo "[*] compilando + enlazando sdk.elf (-j$(nproc))…"
make "cpu/$CPU/tools/sdk.elf" TOOL_DIR="$TOOL_DIR" -j"$(nproc)"

ELF="cpu/$CPU/tools/sdk.elf"
[ -f "$ELF" ] || { echo "[x] no se generó $ELF"; exit 1; }
echo "[OK] $ELF  ($(stat -c%s "$ELF") bytes)"

# ---- sdk.elf -> app.bin via el download.sh del propio SDK ----------------------
echo "[*] generando app.bin…"
export OBJCOPY="$TOOL_DIR/objcopy" OBJDUMP="$TOOL_DIR/objdump" OBJSIZEDUMP="$TOOL_DIR/objsizedump"
( cd "cpu/$CPU/tools" && rm -f app.bin && bash download.sh sdk >/dev/null 2>&1 || true )
APP="cpu/$CPU/tools/app.bin"
if [ -f "$APP" ]; then
    echo "[OK] $APP  ($(stat -c%s "$APP") bytes)"
else
    echo "[!] download.sh no dejó app.bin; concatenando secciones manualmente…"
    secs=$(grep -E '^cat .*> app.bin' "cpu/$CPU/tools/download.sh" | sed -E 's/^cat (.*) > app.bin/\1/')
    ( cd "cpu/$CPU/tools"
      for s in .text .data .moveable_slot .data_code .overlay_aec .overlay_aac .overlay_aptx .psram_data_code .common; do
          "$OBJCOPY" -O binary -j "$s" sdk.elf "sec_${s#.}.bin" 2>/dev/null || true
      done
      : )
    echo "[!] revisa cpu/$CPU/tools/download.sh para la lista exacta de secciones de este SDK."
fi

echo
echo "Hecho. Para empaquetar en .ufw (con un .ufw OEM del mismo producto como base):"
echo "  firmware/customizer/target/release/jlufw  (swap de app.bin, recalcula CRCs)"
echo "AVISO: no flashees la imagen cruda del make (uboot nativo = brick). Splice en el .ufw OEM."
