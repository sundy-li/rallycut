#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
embedded=false
case $# in
  0) ;;
  1) [[ $1 == --embed-model ]] && embedded=true ;;
  *) ;;
esac
if [[ $# != 0 && $embedded == false ]]; then
  echo 'usage: build-android-trial.sh [--embed-model]' >&2
  exit 2
fi
if [[ $embedded == true && -n ${RALLYCUT_HF_REPO:-}${RALLYCUT_HF_REVISION:-} ]]; then
  echo '--embed-model cannot be combined with a model download source' >&2
  exit 2
fi
sdk=${ANDROID_HOME:-$HOME/Library/Android/sdk}
tools=$sdk/build-tools/35.0.0
api=$sdk/platforms/android-35/android.jar
out=$PWD/build/mobile
app=$PWD/engine/android/trial
mkdir -p "$out" build/release
apk=$PWD/build/release/RallyCut-trial-arm64.apk
stage=$(mktemp -d "$out/trial.XXXXXX")
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage"/{lib/arm64-v8a,res/drawable,assets,classes}
unzip -q "$out/android/rallycut.aar" -d "$stage/sdk"
cp "$stage/sdk/jni/arm64-v8a/librallycut_jni.so" "$stage/lib/arm64-v8a/"
cp "$out/libonnxruntime.so" "$stage/lib/arm64-v8a/"
cp "$out/ort-LICENSE" "$out/ort-ThirdPartyNotices.txt" "$stage/assets/"
cp build/appicon.png "$stage/res/drawable/icon.png"
variant=()
if [[ $embedded == true ]]; then
  cargo run --manifest-path engine/Cargo.toml --locked --release -p rallycut-core --example stage_model -- "$PWD/models/derived/RallyBall-S1617.onnx" "$stage/assets/models"
  [[ -f "$stage/assets/models/RallyBall-S1617.onnx" ]] || { echo 'Bundled model was not approved or exceeds the size limit' >&2; exit 2; }
  grep -v 'android.permission.INTERNET' "$app/AndroidManifest.xml" | sed 's/RallyCut 试用版/RallyCut 离线试用版/' > "$stage/AndroidManifest.xml"
  apk=$PWD/build/release/RallyCut-offline-arm64.apk
  variant=(-PofflineTrial=true)
else
  cp "$app/AndroidManifest.xml" "$stage/AndroidManifest.xml"
fi
cd "$stage"
echo '999ecfdb5b5a13e4097487773b6d71ce8a075408a237daab072e8f5e817bd78e  lib/arm64-v8a/libonnxruntime.so' | shasum -a 256 -c -
cp "$app/build.gradle" .
echo 'pluginManagement { repositories { google(); mavenCentral(); gradlePluginPortal() } }' > settings.gradle
mkdir src
cp "$app"/*.java src/
source_url=''
if [[ $embedded == false && ( -n ${RALLYCUT_HF_REPO:-} || -n ${RALLYCUT_HF_REVISION:-} ) ]]; then
  [[ ${RALLYCUT_HF_REPO:-} =~ ^[A-Za-z0-9][A-Za-z0-9_.-]*/[A-Za-z0-9][A-Za-z0-9_.-]*$ && ${RALLYCUT_HF_REVISION:-} =~ ^[0-9a-fA-F]{40}$ ]] || { echo 'Expected public owner/repo and full 40-character revision' >&2; exit 2; }
  source_url="https://huggingface.co/$RALLYCUT_HF_REPO/resolve/$RALLYCUT_HF_REVISION/RallyBall-S1617.onnx"
fi
printf 'package org.rallycut.trial; final class ModelSource { static final String URL = "%s"; static final String FILE = "%s"; static final boolean EMBEDDED = %s; }\n' "$source_url" RallyBall-S1617.onnx "$embedded" > ModelSource.java
mv ModelSource.java src/
export ANDROID_HOME="$sdk"
if [[ -z ${GRADLE:-} ]] && ! command -v gradle >/dev/null; then
  cached=("$HOME"/.gradle/wrapper/dists/gradle-8.13-bin/*/gradle-8.13/bin/gradle)
  GRADLE=${cached[0]}
fi
"${GRADLE:-gradle}" --stacktrace -Dorg.gradle.jvmargs=-Xmx2g -Pandroid.useAndroidX=true ${variant[@]+"${variant[@]}"} assembleRelease
cp build/outputs/apk/release/*-unsigned.apk aligned.apk
key=$out/trial.jks
if [[ ! -e $key ]]; then
  (umask 077; keytool -genkeypair -keystore "$key" -storepass android -keypass android -alias trial -keyalg RSA -keysize 3072 -validity 3650 -dname 'CN=RallyCut Local Trial')
fi
"$tools/apksigner" sign --ks "$key" --ks-pass pass:android --out signed.apk aligned.apk
"$tools/apksigner" verify --verbose signed.apk
if [[ $embedded == true ]]; then
  permissions=$("$tools/aapt2" dump permissions signed.apk)
  [[ $permissions != *android.permission.INTERNET* ]] || { echo 'Offline APK requests internet permission' >&2; exit 2; }
  unzip -p signed.apk assets/models/RallyBall-S1617.onnx | cmp - "$stage/assets/models/RallyBall-S1617.onnx"
fi
mv signed.apk "$apk"
shasum -a 256 "$apk"
