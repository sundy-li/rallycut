#!/usr/bin/env bash
# Build the official embedded-model Android APK for a release version.
set -euo pipefail
cd "$(dirname "$0")/.."
onnx=$PWD/models/derived/RallyBall-S1617.onnx
if [[ ! -f $onnx ]]; then
  python=${PYTHON:-python3}
  "$python" vision/download_model.py
  "$python" scripts/export_rallyball_onnx.py
fi
bash scripts/fetch-android-ort.sh
bash scripts/build-mobile.sh android
bash scripts/build-android-trial.sh
