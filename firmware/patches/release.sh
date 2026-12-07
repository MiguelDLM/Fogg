#!/usr/bin/env bash
# Makes a new Fogg firmware version on this machine and commits it. Pushing to main then publishes
# it (firmware-pages-deploy.yml signs the index, no compiling), and the phone app offers the update.
#
#   firmware/patches/release.sh 1.1.0 [path/to/OEM.ufw]
#
# Before: write the notes under "## 1.1.0" at the top of firmware/patches/CHANGES.md (shown in the app).
# Needs the pi32v2 toolchain (firmware/sdk-build/setup-toolchain.sh) and your OEM .ufw (default: the
# one make.py knows, in firmware/). Stops before committing if anything does not check out.
set -euo pipefail

ver="${1:?usage: release.sh X.Y.Z [OEM.ufw]}"
ver="${ver#v}"
here="$(cd "$(dirname "$0")" && pwd)"
fw="$(cd "$here/.." && pwd)"
root="$(cd "$fw/.." && pwd)"
oem="${2:-$fw/1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw}"

[[ "$ver" =~ ^[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}$ ]] || { echo "version must be X.Y.Z"; exit 1; }
test -f "$oem" || { echo "OEM firmware not found: $oem"; exit 1; }
old="$(tr -d ' \n' < "$here/VERSION")"
newest="$(printf '%s\n%s\n' "$old" "$ver" | sort -V | tail -1)"
test "$ver" != "$old" && test "$newest" = "$ver" || { echo "$ver is not newer than $old"; exit 1; }
grep -q "^## $ver\$" "$here/CHANGES.md" || { echo "write the notes under '## $ver' in firmware/patches/CHANGES.md first"; exit 1; }
cd "$root"
dirty="$(git status --porcelain --untracked-files=no | grep -v ' firmware/patches/CHANGES.md$' || true)"
test -z "$dirty" || { echo "uncommitted changes: commit them first"; echo "$dirty"; exit 1; }

echo "$ver" > "$here/VERSION"
(cd "$fw/customizer" && cargo build --release -q)
python3 "$here/make.py" "$oem"
# The patches must rebuild the firmware, boot in the emulator and announce this version (07FE).
log="$(cd "$fw/customizer" && cargo test --release -q -p jlufw-emu --test patches --test app_host --test menu_mod --test menu_store --test cards_mod -- --nocapture 2>&1)" \
    || { echo "$log" | tail -30; git checkout -- "$here/VERSION"; echo "tests failed"; exit 1; }
if grep -q SKIPPED <<<"$log"; then
    grep SKIPPED <<<"$log"
    git checkout -- "$here/VERSION"
    echo "a test was skipped: nothing was checked"; exit 1
fi

git add "$here/VERSION" "$here/CHANGES.md" "$here/index.json" "$here"/*/*.fpatch \
    "$root/dial-sender/app/src/main/assets/patches"
git commit -q -m "Fogg firmware $ver"
git log --oneline -1
echo "committed. Publish with: git push origin main  (the app then offers Fogg $ver)"
