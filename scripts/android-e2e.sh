#!/usr/bin/env bash
set -euo pipefail

usage="usage: android-e2e.sh (<apk> mlkit|ocrs)..."
[ $# -ge 2 ] || { echo "$usage" >&2; exit 2; }
log=$(mktemp)
trap 'rm -f "$log"' EXIT

while [ $# -ge 2 ]; do
  apk=$1
  case $2 in
    mlkit) engine="with confidence" ;;
    ocrs) engine="without confidence" ;;
    *) echo "$usage" >&2; exit 2 ;;
  esac
  shift 2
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
  if [ -z "$finished" ] || grep -q "OCR-E2E FAIL" "$log" \
    || ! grep -q "OCR-E2E INFO engine $engine" "$log" \
    || ! grep "OCR-E2E INFO resource" "$log" | grep -qv "ERR_OCR_IO_FAILED"; then
    grep -iE " nsh |AndroidRuntime|FATAL|DEBUG " "$log" | tail -200
    exit 1
  fi
done
