#!/usr/bin/env bash
# Publishes a release of the phone app, signed here with the project's key (as ultimate-pdf does): the
# key never leaves this machine. The app finds the release through GitHub's API and installs it over
# the installed copy (AppUpdater), which Android allows only with the same key.
#
#   dial-sender/release.sh 0.9.0          # notes: RELEASE_NOTES_v0.9.0.md at the repository root
#
# Needs dial-sender/keystore.properties (storeFile, storePassword, keyAlias, keyPassword; not in git),
# a clean, pushed main, and gh logged in. Stops before tagging if anything does not check out.
set -euo pipefail

ver="${1:?usage: release.sh X.Y.Z}"
ver="${ver#v}"
tag="v$ver"
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
notes="$root/RELEASE_NOTES_$tag.md"

test -f "$here/keystore.properties" || { echo "missing dial-sender/keystore.properties"; exit 1; }
test -f "$notes" || { echo "missing $notes"; exit 1; }
cd "$root"
test -z "$(git status --porcelain --untracked-files=no)" || { echo "uncommitted changes: commit them first"; exit 1; }
git fetch -q origin main
test "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" || { echo "HEAD is not origin/main: push first"; exit 1; }
! git rev-parse -q --verify "refs/tags/$tag" >/dev/null || { echo "$tag already exists"; exit 1; }

cd "$here"
./gradlew --no-daemon -q assembleRelease -PappVersion="$ver"
apk="$here/app/build/outputs/apk/release/app-release.apk"
tools="$(ls -d "${ANDROID_HOME:-$HOME/Android/Sdk}"/build-tools/*/ | sort -V | tail -1)"
got="$("$tools/apksigner" verify --print-certs "$apk" 2>/dev/null | sed -n 's/^Signer #1 certificate SHA-256 digest: //p')"
want="$(tr -d ' \n' < "$here/release-cert.sha256")"
test -n "$got" && test "$got" = "$want" || { echo "not signed with the project's key: $got (want $want)"; exit 1; }
badging="$("$tools/aapt2" dump badging "$apk")"           # whole: `| head` would kill aapt2 (pipefail)
badging="${badging%%$'\n'*}"
echo "$badging"
grep -q "versionName='$ver'" <<<"$badging" || { echo "versionName is not $ver"; exit 1; }

out="$here/app/build/outputs/apk/release/dial-sender-$tag.apk"
cp "$apk" "$out"
sha256sum "$out"

cd "$root"
git tag -a "$tag" -m "Fogg $tag"
git push -q origin "$tag"
gh release create "$tag" "$out" --title "Fogg $tag" --notes-file "$notes" --verify-tag
echo "published $tag"
