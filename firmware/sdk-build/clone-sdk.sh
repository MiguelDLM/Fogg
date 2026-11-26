#!/usr/bin/env bash
# clone-sdk.sh — clona (shallow) un SDK de JieLi desde su GitLab público (HTTPS, sin login).
# El git:// (puerto 9418) suele estar bloqueado; HTTPS funciona.
#
#   ./clone-sdk.sh [soundbox-br28 | watch-br35 | <url-git>] [destino]
#
# Atajos:
#   soundbox-br28  -> ac701n_soundbox_sdk   (br28/AC701N, COMPLETO, compila; base de pipeline)
#   watch-br35     -> 707 jieli_sdk_code     (br35/AC707N, tiene apps/watch; referencia de reloj)
set -euo pipefail

SEL="${1:-soundbox-br28}"
DEST_BASE="${2:-$(cd "$(dirname "$0")" && pwd)/sdks}"

case "$SEL" in
  soundbox-br28) URL="https://gitlab.zh-jieli.com/soundbox/novisualization/ac701n_soundbox_sdk.git"; NAME="ac701n_soundbox_sdk" ;;
  watch-br35)    URL="https://gitlab.zh-jieli.com/707_lite_lvgl/jieli_sdk_code.git";                 NAME="jieli_sdk_code_707" ;;
  http*|git*)    URL="$SEL"; NAME="$(basename "$URL" .git)" ;;
  *) echo "uso: $0 [soundbox-br28|watch-br35|<url>] [destino]"; exit 2 ;;
esac

mkdir -p "$DEST_BASE"
OUT="$DEST_BASE/$NAME"
if [ -d "$OUT/.git" ]; then
    echo "[=] ya clonado: $OUT"
else
    echo "[*] clonando (shallow) $URL …"
    GIT_TERMINAL_PROMPT=0 git clone --depth 1 "$URL" "$OUT"
fi
du -sh "$OUT" 2>/dev/null || true
echo "SDK=$OUT"
