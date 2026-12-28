#!/usr/bin/env bash
set -euo pipefail

nsh_apk="$1"
shell_apk="$2"
out_apk="$(cd "$(dirname -- "$3")" && pwd)/$(basename -- "$3")"

sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
if [ -z "$sdk" ]; then
    echo "ANDROID_HOME not set" >&2
    exit 1
fi
build_tools="$(ls "$sdk/build-tools" | sort -V | tail -1)"
bt="$sdk/build-tools/$build_tools"
echo "build-tools: $build_tools"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

mkdir "$work/nsh"
unzip -q "$nsh_apk" -d "$work/nsh"
test -f "$work/nsh/classes.dex"
test -d "$work/nsh/lib"
test -d "$work/nsh/assets"

cp "$shell_apk" "$work/merged.apk"
zip -q -X -d "$work/merged.apk" 'META-INF/*.SF' 'META-INF/*.RSA' 'META-INF/*.EC' 'META-INF/*.MF' 2>/dev/null || true

# why: ART loads classes.dex, classes2.dex and so on until the first gap, and Gradle may use several.
unzip -Z1 "$work/merged.apk" > "$work/entries"

# why: Android installs an app on an ABI it has any library for, and libnsh.so is only built for NSH's.
for abi in $(sed -n 's|^lib/\([^/]*\)/.*|\1|p' "$work/entries" | sort -u); do
    [ -d "$work/nsh/lib/$abi" ] || zip -q -X -d "$work/merged.apk" "lib/$abi/*"
done

next=2
while grep -qx "classes$next.dex" "$work/entries"; do
    next=$((next + 1))
done

cd "$work/nsh"
mv classes.dex "classes$next.dex"
zip -q -X "$work/merged.apk" "classes$next.dex"
zip -q -X -0 -r "$work/merged.apk" lib
zip -q -X -r "$work/merged.apk" assets

"$bt/zipalign" -f -P 16 4 "$work/merged.apk" "$work/aligned.apk"

keystore="$HOME/.android/debug.keystore"
"$bt/apksigner" sign --ks "$keystore" --ks-pass pass:android --key-pass pass:android "$work/aligned.apk"
"$bt/apksigner" verify "$work/aligned.apk"

cp "$work/aligned.apk" "$out_apk"
echo "wrote $out_apk"
