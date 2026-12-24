#!/usr/bin/env bash
# Cross-build macOS and Windows stream engines against relocatable LGPL FFmpeg.
# Never copy the host's (often GPL-enabled) Homebrew libraries into the app.
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"; target="${1:-aarch64-apple-darwin}"
cache="$root/build/native"; version=8.0.1
mkdir -p "$cache"
archive="ffmpeg-$version.tar.xz"
sha=05ee0b03119b45c0bdb4df654b96802e909e0a752f72e4fe3794f487229e5a41
cd "$cache"
if [[ ! -f $archive ]]; then
  curl --retry 3 -fLsS "https://ffmpeg.org/releases/$archive" -o "$archive.part"
  mv "$archive.part" "$archive"
fi
printf '%s  %s\n' "$sha" "$archive" | shasum -a 256 -c -
base="$cache/$target"; prefix="$base/ffmpeg-$version"; out="$base/engine"
mkdir -p "$base" "$out"
case "$target" in
  aarch64-apple-darwin|x86_64-apple-darwin)
    arch=arm64; [[ $target == x86_64* ]] && arch=x86_64
    export MACOSX_DEPLOYMENT_TARGET=13.0
    flags=(--target-os=darwin --arch="$arch" --cc="/usr/bin/clang -arch $arch" --install-name-dir=@loader_path)
    # VideoToolbox hardware decoding (Apple system framework, LGPL-compatible); engine/src/hwdec.rs.
    flags+=(--enable-videotoolbox --enable-hwaccel=h264_videotoolbox,hevc_videotoolbox)
    [[ $arch == x86_64 ]] && flags+=(--disable-x86asm)
    [[ $(uname -m) == "$arch" ]] || flags+=(--enable-cross-compile)
    ;;
  x86_64-pc-windows-gnu)
    flags=(--target-os=mingw32 --arch=x86_64 --cross-prefix=x86_64-w64-mingw32- --enable-cross-compile --disable-x86asm --disable-pthreads --enable-w32threads --extra-ldflags=-static)
    export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
    inc=$(x86_64-w64-mingw32-gcc -print-file-name=include)
    export BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_gnu="-isystem $inc/../../../../../x86_64-w64-mingw32/include"
    ;;
  *) echo 'unsupported engine target' >&2; exit 1;;
esac
if [[ ! -f $prefix/.ready-v3 ]]; then
  work=$(mktemp -d "$base/src.XXXXXX")
  tar xf "$archive" -C "$work" --strip-components=1
  cd "$work"
  ./configure --prefix="$prefix" --disable-autodetect --disable-static --enable-shared --disable-programs --disable-doc --disable-network --disable-debug --disable-everything --disable-avdevice --disable-avfilter --disable-swresample --disable-hwaccels --enable-protocol=file --enable-demuxer=mov,matroska,avi,mpegts --enable-parser=h264,hevc --enable-decoder=h264,hevc --disable-gpl --disable-nonfree "${flags[@]}"
  make -j "${JOBS:-8}" install
  cp COPYING.LGPLv2.1 "$prefix/FFmpeg-LGPL-2.1.txt"
  touch "$prefix/.ready-v3"
  cd "$cache"; rm -rf "$work"
fi
export FFMPEG_DIR="$prefix"
cd "$root/engine"
features=(--features ort)
if [[ $target == *darwin ]]; then
  features=(--features coreml)
  export RUSTFLAGS="-C link-arg=-Wl,-rpath,@executable_path"
fi
cargo build --release --locked --target "$target" --bin rallycut-decode-bench "${features[@]}"
cd "$root"
cp "$prefix/FFmpeg-LGPL-2.1.txt" "$out/"
cp scripts/build-native.sh "$out/"
if [[ $target == *darwin ]]; then
  cp "engine/target/$target/release/rallycut-decode-bench" "$out/rallycut-engine"
  for lib in avcodec avformat avutil swscale; do
    file=$(find "$prefix/lib" -name "lib$lib.*.dylib" -type l |head -1)
    cp -L "$file" "$out/"
  done
  for file in "$out"/*.dylib "$out/rallycut-engine"; do
    if otool -L "$file" | grep -E '^[[:space:]]+/' | grep -vE '^[[:space:]]+/(System/Library|usr/lib)/'; then exit 1; fi
    codesign --force --sign - "$file"
  done
else
  cp "engine/target/$target/release/rallycut-decode-bench.exe" "$out/rallycut-engine.exe"
  cp "$prefix"/bin/*.dll "$cache/$archive" "$out/"
  if x86_64-w64-mingw32-objdump -p "$out"/*.dll "$out"/*.exe | grep 'DLL Name:' | grep -Ei 'lib(gcc|winpthread|stdc)'; then
    echo 'Unbundled MinGW dependency' >&2; exit 1
  fi
fi
printf 'Engine: %s\n' "$out"
