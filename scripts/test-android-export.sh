#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export ANDROID_SERIAL
if [[ ! ${ANDROID_SERIAL:?} =~ ^emulator-[0-9]+$ ]]; then
  [[ $ANDROID_SERIAL =~ ^[A-Za-z0-9_-]+$ && ${RALLYCUT_USB_SERIAL:-} == "$ANDROID_SERIAL" ]] || exit 2
  [[ $(adb get-devpath) == usb:* ]] || exit 2
fi
[[ -z $(adb shell pm path org.rallycut.exporttest) ]] || exit 2
sdk=${ANDROID_HOME:-$HOME/Library/Android/sdk}
tools=$sdk/build-tools/35.0.0
api=$sdk/platforms/android-35/android.jar
apk=${RALLYCUT_APK:-build/release/RallyCut-$(git describe --tags --match 'v[0-9]*' --always --dirty 2>/dev/null | sed 's/^v//' || echo 0.1.0)-android-arm64.apk}
adb install --no-incremental -r "$apk"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir "$stage"/{classes,assets}
cp "${RALLYCUT_VIDEO:-site/public/media/rallycut-demo.mp4}" "$stage/assets/sample.mp4"
echo '<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="org.rallycut.exporttest"><uses-sdk android:minSdkVersion="29" android:targetSdkVersion="34"/><application/><instrumentation android:name="org.rallycut.trial.ExportSmoke" android:targetPackage="org.rallycut.trial"/></manifest>' > "$stage/AndroidManifest.xml"
"$tools/aapt2" link -I "$api" -A "$stage/assets" --manifest "$stage/AndroidManifest.xml" -o "$stage/test.apk"
unzip -p build/mobile/android/rallycut.aar classes.jar > "$stage/sdk.jar"
# Compile against the app's API without bundling its implementation in the test.
echo 'package org.rallycut.trial; class MovieExport { interface Callback {void done(String message); void progress(int percent);} MovieExport(android.content.Context c,java.util.concurrent.Executor e,Callback cb){} void start(android.net.Uri u,org.json.JSONArray a){} void cancel(){} }' > "$stage/MovieExport.java"
javac --release 17 -classpath "$api:$stage/sdk.jar" -d "$stage/classes" "$stage/MovieExport.java" engine/android/tests/ExportSmoke.java
rm "$stage"/classes/org/rallycut/trial/MovieExport*.class
jar cf "$stage/test.jar" -C "$stage/classes" .
"$tools/d8" --lib "$api" --min-api 29 --output "$stage" "$stage/test.jar"
(cd "$stage" && zip -q test.apk classes.dex)
"$tools/apksigner" sign --ks build/mobile/trial.jks --ks-pass pass:android "$stage/test.apk"
adb install --no-incremental "$stage/test.apk"
trap 'rm -rf "$stage"; adb uninstall org.rallycut.exporttest >/dev/null || true' EXIT
adb shell am instrument -w org.rallycut.exporttest/org.rallycut.trial.ExportSmoke | tee "$stage/result"
grep -q 'export=PASS' "$stage/result"
name=$(awk -F= '/^INSTRUMENTATION_RESULT: movie=/{print $2}' "$stage/result" | tr -d '\r')
[[ $name =~ ^RallyCut-[0-9]+\.mp4$ ]] || exit 1
file=/sdcard/Movies/RallyCut/$name
adb pull "$file" "$stage/out.mp4"
ffprobe -v error -show_entries stream=codec_name,duration -of csv=p=0 "$stage/out.mp4" | tee "$stage/streams"
awk -F, '$1=="h264"{v=$2} $1=="aac"{a=$2} END{exit !(v>3.9&&v<4.1&&a-v<0.1&&v-a<0.1)}' "$stage/streams"
ffmpeg -v error -xerror -i "$stage/out.mp4" -f null -
