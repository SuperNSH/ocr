#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
repo=$PWD

app=${1:?usage: e2e-app.sh <directory>}
version=$(cargo metadata --no-deps --format-version 1 | jq -er '.packages[] | select(.name == "nsh-ocr") | .version')
package=$repo/target/package/nsh-ocr-$version
if [ ! -d "$package" ]; then
  [ -f "$package.crate" ] || { echo "missing $package.crate; run scripts/publish-crates.sh verify first" >&2; exit 1; }
  tar xzf "$package.crate" -C target/package
fi
[ -f examples/demo/assets/text-recognition.onnx ] || examples/demo/fetch-models.sh

mkdir -p "$app/assets" "$app/tests"
cp tests/app/App.tsx tests/app/tsconfig.json "$app/"
cp tests/app/tests/app.test.tsx "$app/tests/"
cp tests/fixtures/* examples/demo/assets/*.onnx "$app/assets/"
cd "$app"
echo '{ "name": "OCR e2e", "id": "dev.supernsh.ocr.e2e", "version": "0.1.0", "build": 1, "entry": "App.tsx" }' > nsh.json
nsh init .
rm -f App.test.tsx
nsh add --path "$package"
