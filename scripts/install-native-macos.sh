#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
app=${1:?app path required}
mode=${2:-host}
targets=()
case "$mode" in
  universal) targets=(aarch64-apple-darwin x86_64-apple-darwin);;
  host) targets=("$(rustc -vV | awk '/^host:/{print $2}')");;
  *) exit 2;;
esac
for t in "${targets[@]}"; do bash scripts/build-native.sh "$t"; done
# Keep binaries and replaceable shared libraries adjacent for @loader_path.
dest="$app/Contents/Helpers"
notice="$app/Contents/Resources/Native"
mkdir -p "$dest" "$notice"
for f in rallycut-engine libavcodec.62.dylib libavformat.62.dylib libavutil.60.dylib libswscale.9.dylib; do
  files=()
  for t in "${targets[@]}"; do files+=("build/native/$t/engine/$f"); done
  lipo -create "${files[@]}" -output "$dest/$f"
  chmod +x "$dest/$f"
  codesign --force --sign - "$dest/$f"
done
cp "build/native/${targets[0]}/engine/FFmpeg-LGPL-2.1.txt" scripts/build-native.sh build/native/ffmpeg-8.0.1.tar.xz "$notice/"
codesign --force --deep --sign - "$app"
codesign --verify --deep --strict "$app"
