#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(cargo metadata --no-deps --format-version 1 | jq -er '.packages[] | select(.name == "nsh-ocr") | .version')
package=$PWD/target/package/nsh-ocr-$version
if [ ! -d "$package" ]; then
  [ -f "$package.crate" ] || { echo "missing $package.crate; run scripts/publish-crates.sh verify first" >&2; exit 1; }
  tar xzf "$package.crate" -C target/package
fi

app=$(mktemp -d)
trap 'rm -rf "$app"' EXIT
cd "$app"
echo '{ "name": "consumer", "id": "dev.supernsh.consumer", "entry": "App.tsx" }' > nsh.json
cat > App.tsx <<'TSX'
import { mount, Text } from "nsh";
import { TextRecognizer } from "nsh-ocr";
import { memoryBackend } from "nsh-ocr/memory";
import { rustBackend } from "nsh-ocr/rust";

const recognizer = new TextRecognizer({ backend: memoryBackend() });
const label = `${typeof recognizer.processImage}:${typeof rustBackend}`;

mount(() => <Text>{label}</Text>);
TSX
nsh init .
nsh add --path "$package"
nsh check
nsh build
sed -i.bak 's/TextRecognizer/TextRecognizerr/g' App.tsx
if nsh check > check.log 2>&1; then echo "nsh check accepted a misspelled import" >&2; exit 1; fi
grep -q "TextRecognizerr" check.log
