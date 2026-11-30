#!/bin/sh
# Fetches what the Doom port builds from, into firmware/doom/vendor/ (gitignored):
#   - fm1doom (github.com/zvenson/fm1doom): doomgeneric / Chocolate Doom trimmed for a small JieLi part
#     (GPL-2.0-or-later engine in src/, GPL-3.0 libc helpers), pinned to a commit;
#   - FreeDM 0.13.0 (Freedoom project, BSD-3-Clause), checked against the release's SHA-256.
# No id Software data is used.
set -e
cd "$(dirname "$0")"
FM1_COMMIT=640bc2dbdc69bcaf045afb9ef3695274f49fed4c
FREEDM_URL=https://github.com/freedoom/freedoom/releases/download/v0.13.0/freedm-0.13.0.zip
FREEDM_SHA256=b420f13508ef745d7b38e83d15e55e0fc0b09d9a503c96741cddd9773d43f7c9

mkdir -p vendor
if [ ! -d vendor/fm1doom/.git ]; then
    git clone -q https://github.com/zvenson/fm1doom vendor/fm1doom
fi
git -C vendor/fm1doom -c advice.detachedHead=false checkout -q "$FM1_COMMIT"

if [ ! -f vendor/freedm-0.13.0/freedm.wad ]; then
    curl -fsSL -o vendor/freedm-0.13.0.zip "$FREEDM_URL"
    echo "$FREEDM_SHA256  vendor/freedm-0.13.0.zip" | sha256sum -c -
    (cd vendor && unzip -q -o freedm-0.13.0.zip)
fi
echo "vendor/: fm1doom @ ${FM1_COMMIT%"${FM1_COMMIT#???????}"}, freedm-0.13.0/freedm.wad"
