#!/usr/bin/env bash
# Local SDK artifacts only; never copy models, video, or runtime libraries.
set -euo pipefail
cd "$(dirname "$0")/../engine"
out="$PWD/../build/mobile"
case "${1:-all}" in ios|android|all) ;; *) echo 'usage: build-mobile.sh [ios|android|all]' >&2; exit 2;; esac
if [[ ${1:-all} != android ]]; then
  mkdir -p "$out/ios/include"
  cargo build --release --locked -p rallycut-core --target aarch64-apple-ios
  flags=(-target arm64-apple-ios18.0 -fobjc-arc -fmodules -Icore/include -O3)
  xcrun --sdk iphoneos clang "${flags[@]}" -c src/coreml.m -o "$out/ios/model.o"
  xcrun --sdk iphoneos clang "${flags[@]}" -c apple/RallyCutVideo.m -o "$out/ios/reader.o"
  xcrun libtool -static -o "$out/ios/libRallyCut.a" "$out/ios/reader.o" "$out/ios/model.o" target/aarch64-apple-ios/release/librallycut_core.a
  cp core/include/rallycut.h apple/RallyCutVideo.h "$out/ios/include/"
fi
if [[ ${1:-all} != ios ]]; then
  sdk="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
  ndk="${ANDROID_NDK_HOME:-$sdk/ndk/27.3.13750724}"
  case $(uname -s) in Darwin) host=darwin-x86_64;; Linux) host=linux-x86_64;; *) exit 2;; esac
  export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$ndk/toolchains/llvm/prebuilt/$host/bin/aarch64-linux-android24-clang"
  mkdir -p "$out/android/jniLibs/arm64-v8a"
  stage=$(mktemp -d "$out/android/.package.XXXXXX")
  trap 'rm -rf "$stage"' EXIT
  mkdir -p "$stage/classes" "$stage/aar/jni/arm64-v8a"
  cargo build --release --locked -p rallycut-core --features ort --target aarch64-linux-android
  javac --release 17 -classpath "$sdk/platforms/android-35/android.jar" -d "$stage/classes" android/LocalVideo.java
  jar --create --file "$stage/aar/classes.jar" -C "$stage/classes" .
  "$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER" -Wall -Werror -O3 -fPIC -shared -Wl,--no-undefined -Wl,-z,max-page-size=16384 -Icore/include android/rallycut_jni.c target/aarch64-linux-android/release/librallycut_core.a -lm -ldl -llog -o "$stage/aar/jni/arm64-v8a/librallycut_jni.so"
  printf '%s\n' '<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="org.rallycut.engine"><uses-sdk android:minSdkVersion="24"/></manifest>' > "$stage/aar/AndroidManifest.xml"
  printf '%s\n' '-keep class org.rallycut.engine.LocalVideo { *; }' > "$stage/aar/proguard.txt"
  touch "$stage/aar/R.txt"
  jar --create --no-manifest --file "$stage/rallycut.aar" -C "$stage/aar" .
  cp "$stage/aar/classes.jar" "$out/android/rallycut.jar"
  cp "$stage/aar/jni/arm64-v8a/librallycut_jni.so" "$out/android/jniLibs/arm64-v8a/"
  mv "$stage/rallycut.aar" "$out/android/rallycut.aar"
fi
