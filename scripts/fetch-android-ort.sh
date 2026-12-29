#!/usr/bin/env bash
# Fetch the pinned Android ARM64 ONNX Runtime used by the official APK.
set -euo pipefail
cd "$(dirname "$0")/.."
out=$PWD/build/mobile
mkdir -p "$out"
if [[ -f $out/libonnxruntime.so && -f $out/ort-LICENSE && -f $out/ort-ThirdPartyNotices.txt ]]; then
  echo '999ecfdb5b5a13e4097487773b6d71ce8a075408a237daab072e8f5e817bd78e  '"$out/libonnxruntime.so" | shasum -a 256 -c -
  exit 0
fi
stage=$(mktemp -d "$out/ort.XXXXXX")
trap 'rm -rf "$stage"' EXIT
aar=$stage/onnxruntime-android-1.22.0.aar
url=https://repo1.maven.org/maven2/com/microsoft/onnxruntime/onnxruntime-android/1.22.0/onnxruntime-android-1.22.0.aar
curl -fsSL "$url" -o "$aar"
unzip -q "$aar" -d "$stage/aar"
cp "$stage/aar/jni/arm64-v8a/libonnxruntime.so" "$out/libonnxruntime.so"
echo '999ecfdb5b5a13e4097487773b6d71ce8a075408a237daab072e8f5e817bd78e  '"$out/libonnxruntime.so" | shasum -a 256 -c -
if [[ -f $stage/aar/LICENSE ]]; then
  cp "$stage/aar/LICENSE" "$out/ort-LICENSE"
elif [[ -f $stage/aar/META-INF/LICENSE ]]; then
  cp "$stage/aar/META-INF/LICENSE" "$out/ort-LICENSE"
else
  curl -fsSL https://raw.githubusercontent.com/microsoft/onnxruntime/v1.22.0/LICENSE -o "$out/ort-LICENSE"
fi
if [[ -f $stage/aar/ThirdPartyNotices.txt ]]; then
  cp "$stage/aar/ThirdPartyNotices.txt" "$out/ort-ThirdPartyNotices.txt"
else
  curl -fsSL https://raw.githubusercontent.com/microsoft/onnxruntime/v1.22.0/ThirdPartyNotices.txt -o "$out/ort-ThirdPartyNotices.txt"
fi
echo "ONNX Runtime 1.22.0 ARM64 ready in $out"
