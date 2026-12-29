#!/usr/bin/env bash
# Official Android package: one APK with RallyBall S1617 embedded. No online model download.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ $# != 0 ]]; then
  [[ $# == 1 && $1 == --embed-model ]] || { echo 'usage: build-android-trial.sh [--embed-model]' >&2; exit 2; }
fi
if [[ -n ${RALLYCUT_HF_REPO:-}${RALLYCUT_HF_REVISION:-} ]]; then
  echo 'official Android package embeds the model; online download sources are not used' >&2
  exit 2
fi
sdk=${ANDROID_HOME:-$HOME/Library/Android/sdk}
tools=$sdk/build-tools/35.0.0
api=$sdk/platforms/android-35/android.jar
out=$PWD/build/mobile
app=$PWD/engine/android/trial
mkdir -p "$out" build/release
version=${VERSION:-$(git describe --tags --match 'v[0-9]*' --always --dirty 2>/dev/null || echo 0.1.0)}
version=${version#v}
version=${version//\//-}
apk=$PWD/build/release/RallyCut-${version}-android-arm64.apk
onnx=$PWD/models/derived/RallyBall-S1617.onnx
[[ -f $onnx ]] || { echo "missing $onnx; export it with scripts/export_rallyball_onnx.py" >&2; exit 2; }
if [[ ! -f $out/libonnxruntime.so || ! -f $out/ort-LICENSE || ! -f $out/ort-ThirdPartyNotices.txt ]]; then
  bash scripts/fetch-android-ort.sh
fi
[[ -f $out/android/rallycut.aar ]] || bash scripts/build-mobile.sh android
stage=$(mktemp -d "$out/trial.XXXXXX")
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage"/{lib/arm64-v8a,res/drawable,assets,classes}
unzip -q "$out/android/rallycut.aar" -d "$stage/sdk"
cp "$stage/sdk/jni/arm64-v8a/librallycut_jni.so" "$stage/lib/arm64-v8a/"
cp "$out/libonnxruntime.so" "$stage/lib/arm64-v8a/"
cp "$out/ort-LICENSE" "$out/ort-ThirdPartyNotices.txt" "$stage/assets/"
cp build/appicon.png "$stage/res/drawable/icon.png"
# Both platforms run the same React workbench; ship the built frontend in assets.
npm --prefix "$PWD/frontend" run build
mkdir -p "$stage/assets/frontend"
cp -R "$PWD/frontend/dist/." "$stage/assets/frontend/"
cargo run --manifest-path engine/Cargo.toml --locked --release -p rallycut-core --example stage_model -- "$onnx" "$stage/assets/models"
[[ -f "$stage/assets/models/RallyBall-S1617.onnx" ]] || { echo 'Bundled model was not approved or exceeds the size limit' >&2; exit 2; }
grep -v 'android.permission.INTERNET' "$app/AndroidManifest.xml" > "$stage/AndroidManifest.xml"
cd "$stage"
echo '999ecfdb5b5a13e4097487773b6d71ce8a075408a237daab072e8f5e817bd78e  lib/arm64-v8a/libonnxruntime.so' | shasum -a 256 -c -
cp "$app/build.gradle" .
echo 'pluginManagement { repositories { google(); mavenCentral(); gradlePluginPortal() } }' > settings.gradle
mkdir src
cp "$app"/*.java src/
printf 'package org.rallycut.trial; final class ModelSource { static final String URL = ""; static final String FILE = "%s"; static final boolean EMBEDDED = true; }\n' RallyBall-S1617.onnx > ModelSource.java
mv ModelSource.java src/
export ANDROID_HOME="$sdk"
if [[ -z ${GRADLE:-} ]] && ! command -v gradle >/dev/null; then
  cached=("$HOME"/.gradle/wrapper/dists/gradle-8.13-bin/*/gradle-8.13/bin/gradle)
  GRADLE=${cached[0]}
fi
"${GRADLE:-gradle}" --stacktrace -Dorg.gradle.jvmargs=-Xmx2g -Pandroid.useAndroidX=true -PofflineTrial=true assembleRelease
cp build/outputs/apk/release/*-unsigned.apk aligned.apk
key=$out/trial.jks
if [[ ! -e $key ]]; then
  (umask 077; keytool -genkeypair -keystore "$key" -storepass android -keypass android -alias trial -keyalg RSA -keysize 3072 -validity 3650 -dname 'CN=RallyCut Local Trial')
fi
"$tools/apksigner" sign --ks "$key" --ks-pass pass:android --out signed.apk aligned.apk
"$tools/apksigner" verify --verbose signed.apk
permissions=$("$tools/aapt2" dump permissions signed.apk)
[[ $permissions != *android.permission.INTERNET* ]] || { echo 'Official Android APK requests internet permission' >&2; exit 2; }
unzip -p signed.apk assets/models/RallyBall-S1617.onnx | cmp - "$stage/assets/models/RallyBall-S1617.onnx"
mv signed.apk "$apk"
shasum -a 256 "$apk"
echo "产物：$apk"
