#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export ANDROID_SERIAL
[[ ${ANDROID_SERIAL:?} == "${RALLYCUT_USB_SERIAL:?}" && $(adb get-devpath) == usb:* ]] || exit 2
root=$PWD
sdk=${ANDROID_HOME:-$HOME/Library/Android/sdk}
tools=$sdk/build-tools/35.0.0
api=$sdk/platforms/android-35/android.jar
cc=$sdk/ndk/27.3.13750724/toolchains/llvm/prebuilt/darwin-x86_64/bin/aarch64-linux-android29-clang
out=$root/build/mobile
b=$out/bench
d=$b/ncnn-20261020-android-vulkan-shared/arm64-v8a
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cd "$stage"
mkdir -p lib/arm64-v8a classes
e=$root/engine
"$cc" -O3 -fPIC -I"$e/core/include" -Drc_ort_open_backend=probe_open -DRC_NCNN_PROBE -Drc_ort_predict=probe_submit -Drc_ort_close=probe_close -c "$e/android/rallycut_jni.c" -o jni.o
"$cc++" -shared -std=c++17 -fPIC -O3 -I"$d/include/ncnn" "$e/android/tests/ncnn_probe.cpp" jni.o "$e/target/aarch64-linux-android/release/librallycut_core.a" -L"$d/lib" -lncnn -static-libstdc++ -llog -ldl -Wl,--no-undefined,-z,max-page-size=16384 -o lib/arm64-v8a/librallycut_jni.so
cp "$d/lib/libncnn.so" "$out/libonnxruntime.so" lib/arm64-v8a/
if [[ ${1:-} == --trial ]]; then
  cd "$root"
  RALLYCUT_VULKAN_LIBS="$stage/lib/arm64-v8a" bash scripts/build-android-trial.sh
  adb install --no-incremental -r build/release/RallyCut-vulkan-arm64.apk
  remote=/sdcard/Android/data/org.rallycut.vulkan/files
  adb shell mkdir -p "$remote"
  adb push "$b/model.ncnn.bin" "$remote/BlurBall.onnx.bin"
  adb push "$b/model.ncnn.param" "$remote/BlurBall.onnx.param"
  adb shell am start -W -n org.rallycut.vulkan/org.rallycut.trial.MainActivity
  exit 0
fi
unzip -p "$out/android/rallycut.aar" classes.jar > sdk.jar
javac --release 17 -classpath "$api:sdk.jar" -d classes "$e/android/tests/ProbeActivity.java"
jar cf activity.jar -C classes .
"$tools/d8" --lib "$api" --min-api 29 --output . activity.jar sdk.jar
echo '<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="org.rallycut.probe"><uses-sdk android:minSdkVersion="29" android:targetSdkVersion="35"/><application android:allowBackup="false" android:extractNativeLibs="true" android:label="RallyCut Benchmark"><activity android:name=".ProbeActivity" android:screenOrientation="portrait" android:exported="true"/></application></manifest>' > AndroidManifest.xml
"$tools/aapt2" link -I "$api" --manifest AndroidManifest.xml -o base.apk
zip -q base.apk classes.dex lib/arm64-v8a/*.so
"$tools/zipalign" -f 4 base.apk probe.apk
"$tools/apksigner" sign --ks "$out/trial.jks" --ks-pass pass:android probe.apk
adb install --no-incremental -r probe.apk
remote=/sdcard/Android/data/org.rallycut.probe/files
adb shell mkdir -p "$remote"
adb push "$root/models/derived/BlurBall.onnx" "$remote/model.onnx"
adb push "$b/model.ncnn.bin" "$remote/model.onnx.bin"
adb push "$b/model.ncnn.param" "$remote/model.onnx.param"
adb push "$root/site/public/media/rallycut-demo.mp4" "$remote/sample.mp4"
if [[ -n ${RALLYCUT_MEDIA_ID:-} ]]; then
  [[ $RALLYCUT_MEDIA_ID =~ ^[0-9]+$ ]] || exit 2
  adb shell am start -S -W -a android.intent.action.VIEW --grant-read-uri-permission -d "content://media/external/video/media/$RALLYCUT_MEDIA_ID" -t video/mp4 -n org.rallycut.probe/.ProbeActivity
else
  adb shell am start -W -n org.rallycut.probe/.ProbeActivity
fi
