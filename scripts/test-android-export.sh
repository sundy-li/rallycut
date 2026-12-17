#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ ${ANDROID_SERIAL:?} =~ ^emulator-[0-9]+$ ]] || exit 2
export ANDROID_SERIAL
sdk=${ANDROID_HOME:-$HOME/Library/Android/sdk}
tools=$sdk/build-tools/35.0.0
api=$sdk/platforms/android-35/android.jar
apk=build/release/RallyCut-trial-arm64.apk
adb install -r "$apk"
stage=$(mktemp -d)
trap 'rm -rf "$stage"; adb uninstall org.rallycut.exporttest >/dev/null || true' EXIT
mkdir "$stage"/{classes,assets}
cp site/public/media/rallycut-demo.mp4 "$stage/assets/sample.mp4"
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
adb install -r "$stage/test.apk"
adb shell am instrument -w org.rallycut.exporttest/org.rallycut.trial.ExportSmoke | tee "$stage/result"
grep -q 'export=PASS' "$stage/result"
file=$(adb shell 'ls -t /sdcard/Movies/RallyCut/RallyCut-*.mp4 | head -1' | tr -d '\r')
adb pull "$file" "$stage/out.mp4"
ffprobe -v error -show_entries stream=codec_name,duration -of csv=p=0 "$stage/out.mp4" | tee "$stage/streams"
awk -F, '$1=="h264"{v=$2} $1=="aac"{a=$2} END{exit !(v>3.9&&v<4.1&&a-v<0.1&&v-a<0.1)}' "$stage/streams"
ffmpeg -v error -xerror -i "$stage/out.mp4" -f null -
