#!/usr/bin/env bash
# Build the official embedded-model Android APK for a release version.
set -euo pipefail
cd "$(dirname "$0")/.."
onnx=$PWD/models/derived/RallyBall-S1617.onnx
pinned_bytes=1049912
pinned_sha=b899bffd52124ffacc4d56516c8f0f77e401984270e808e82d5275fe04e21a7b
verify_onnx() {
  local path=$1
  [[ -f $path ]] || return 1
  local bytes digest
  bytes=$(wc -c < "$path" | tr -d ' ')
  if command -v shasum >/dev/null; then
    digest=$(shasum -a 256 "$path" | awk '{print $1}')
  else
    digest=$(sha256sum "$path" | awk '{print $1}')
  fi
  [[ $bytes == "$pinned_bytes" && $digest == "$pinned_sha" ]]
}
if ! verify_onnx "$onnx"; then
  mkdir -p models/derived
  url=https://github.com/sundy-li/rallycut/releases/download/model-rallyball-s1617/RallyBall-S1617.onnx
  curl -fL --retry 3 "$url" -o "$onnx.part"
  mv "$onnx.part" "$onnx"
fi
if ! verify_onnx "$onnx"; then
  echo "Android ONNX does not match models/rallyball-onnx.json" >&2
  exit 2
fi
bash scripts/fetch-android-ort.sh
bash scripts/build-mobile.sh android
bash scripts/build-android-trial.sh
