#!/usr/bin/env bash
# Wails dev and build share build/bin. Publish an independent production copy.
set -euo pipefail
cd "$(dirname "$0")/.."
name=RallyCut
flags=(-clean)
if [[ ${1:-} == rallyball ]]; then
  [[ $(uname -sm) == 'Darwin arm64' ]] || exit 1
  name=RallyCut-RallyBall-$(sed -n 's/^const TrialName = "\(.*\)"$/\1/p' backend/analysis/model_rallyball.go)
  flags+=(-tags rallyball)
fi
wails build "${flags[@]}" -ldflags "$(bash scripts/build-ldflags.sh)"

if [[ "$(uname -s)" != Darwin ]]; then
  echo 'Production binary built in build/bin.'
  exit 0
fi

source_app="$PWD/build/bin/RallyCut.app"
verify_production() {
  local tags
  tags="$(go version -m "$1/Contents/MacOS/RallyCut" | awk '$1 == "build" && $2 ~ /^-tags=/ {print $2}')"
  if [[ ! "$tags" =~ (^|[=,])production([,[:space:]]|$) ]] || [[ "$tags" =~ (^|[=,])dev([,[:space:]]|$) ]]; then
    echo 'Refusing to publish a non-production binary. Stop concurrent wails dev and rebuild.' >&2
    return 1
  fi
}
verify_production "$source_app"
bash scripts/install-native-macos.sh "$source_app"

mkdir -p build/release
stage="$(mktemp -d "$PWD/build/release/.rallycut-XXXXXX")"
trap 'rm -rf "$stage"' EXIT
ditto "$source_app" "$stage/RallyCut.app"
verify_production "$stage/RallyCut.app"
codesign --verify --deep --strict "$stage/RallyCut.app"
dest="$PWD/build/release/$name.app"
rm -rf "$dest"
mv "$stage/RallyCut.app" "$dest"
echo "Standalone app: $dest"
echo "Run: open '$dest'"
