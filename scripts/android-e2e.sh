#!/usr/bin/env bash
set -euo pipefail

apk=${1:?usage: android-e2e.sh <apk>...}
log=$(mktemp)
trap 'rm -f "$log"' EXIT

for apk in "$@"; do
  echo "== $apk"
  adb uninstall dev.supernsh.ocr.e2e > /dev/null 2>&1 || true
  adb install -r "$apk"
  adb logcat -c
  adb shell am start -W -n dev.supernsh.ocr.e2e/com.longbridge.nsh.AppActivity
  finished=
  for _ in $(seq 1 180); do
    sleep 2
    adb logcat -d > "$log"
    if grep -q "OCR-E2E done" "$log"; then
      finished=yes
      break
    fi
  done
  grep -o "OCR-E2E .*" "$log" || true
  if [ -z "$finished" ] || grep -q "OCR-E2E FAIL" "$log"; then
    grep -iE " nsh |AndroidRuntime|FATAL|DEBUG " "$log" | tail -200
    exit 1
  fi
done
