#!/usr/bin/env bash
# Local emulator by default; physical USB requires explicit serial confirmation.
set -euo pipefail
cd "$(dirname "$0")/.."
serial=${ANDROID_SERIAL:?Set ANDROID_SERIAL to a local ARM64 emulator}
if [[ ! $serial =~ ^emulator-[0-9]+$ ]]; then
  [[ $serial =~ ^[A-Za-z0-9_-]+$ && ${RALLYCUT_USB_SERIAL:-} == "$serial" ]] || exit 2
  [[ $(adb -s "$serial" get-devpath) == usb:* ]] || exit 2
fi
backend=${RALLYCUT_BACKEND:-CPU}
[[ $backend == CPU || $backend == NNAPI_STRICT ]] || exit 2
[[ ${RALLYCUT_SILENT:-0} =~ ^[01]$ && ${RALLYCUT_FULL_DEMO:-0} =~ ^[01]$ ]] || exit 2
run=(adb -s "$serial")
[[ $("${run[@]}" shell getprop ro.product.cpu.abi) == arm64-v8a ]] || exit 2
sdk=${ANDROID_HOME:-$HOME/Library/Android/sdk}
api="$sdk/platforms/android-35/android.jar"
stage=$(mktemp -d)
remote=/data/local/tmp/rallycut-$$
"${run[@]}" shell mkdir "$remote"
trap 'rm -rf "$stage"; "${run[@]}" shell rm -rf "$remote"' EXIT
unzip -q "${RALLYCUT_AAR:-build/mobile/android/rallycut.aar}" -d "$stage"
javac --release 17 -classpath "$api:$stage/classes.jar" -d "$stage" engine/android/tests/Smoke.java
"$sdk/build-tools/35.0.0/d8" --lib "$api" --min-api 24 --output "$stage/smoke.jar" "$stage/Smoke.class" "$stage/classes.jar"
audio=(-c:a aac)
if [[ ${RALLYCUT_SILENT:-0} == 1 ]]; then audio=(-an); fi
if [[ ${RALLYCUT_FULL_DEMO:-0} == 1 ]]; then
  [[ ${RALLYCUT_SILENT:-0} == 0 ]] || exit 2
  cp "${RALLYCUT_VIDEO:-site/public/media/rallycut-demo.mp4}" "$stage/sample.mp4"
else
  ffmpeg -loglevel error -i site/public/media/rallycut-demo.mp4 -t 3 "${audio[@]}" -vf scale=640:360 -c:v libx264 -pix_fmt yuv420p -color_range tv -colorspace bt709 "$stage/sample.mp4"
fi
"${run[@]}" push "$stage/smoke.jar" "$stage/sample.mp4" "$stage/jni/arm64-v8a/librallycut_jni.so" "$remote/"
"${run[@]}" push "${RALLYCUT_ANDROID_ORT:?Set path to ARM64 libonnxruntime.so}" "$remote/libonnxruntime.so"
"${run[@]}" push "${RALLYCUT_ONNX_MODEL:?Set path to local RallyBall-S1617.onnx}" "$remote/model.onnx"
"${run[@]}" shell "chmod 444 $remote/smoke.jar && CLASSPATH=$remote/smoke.jar LD_LIBRARY_PATH=$remote app_process /system/bin Smoke $remote ${RALLYCUT_SILENT:-0} $backend ${RALLYCUT_FULL_DEMO:-0}"
if [[ -n ${RALLYCUT_RESULT:-} ]]; then "${run[@]}" pull "$remote/result.json" "$RALLYCUT_RESULT"; fi
