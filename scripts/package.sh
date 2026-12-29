#!/usr/bin/env bash
# Build a distributable desktop package for the current OS.
# Usage: scripts/package.sh [auto|macos|windows]
set -euo pipefail
cd "$(dirname "$0")/.."

target="${1:-auto}"
if [[ "$target" == auto ]]; then
  case "$(uname -s)" in
    Darwin) target=macos ;;
    MINGW*|MSYS*|CYGWIN*) target=windows ;;
    *)
      echo "不支持的系统：$(uname -s)。请在 macOS 或 Windows 上打包。" >&2
      exit 1
      ;;
  esac
fi

command -v wails >/dev/null 2>&1 || {
  echo "缺少 wails CLI：go install github.com/wailsapp/wails/v2/cmd/wails@v2.16.0" >&2
  exit 1
}

# Only app release tags (v*) name packages; model-* mirror tags may share a commit.
version="${VERSION:-$(git describe --tags --match 'v[0-9]*' --always --dirty 2>/dev/null || echo 0.1.0)}"
version="${version#v}"
version="${version//\//-}"
out="build/release"
mkdir -p "$out"
rm -f "$out"/RallyCut-*.zip "$out"/RallyCut-*.exe
# Shown in the app (setup screen, project home, settings) to identify the build.
ldflags="$(bash scripts/build-ldflags.sh "${VERSION:-}")"

# A concurrent `wails dev` can overwrite build/bin with a dev binary; never ship that.
verify_production() {
  local binary="$1" tags
  if ! tags="$(go version -m "$binary" 2>/dev/null | awk '$1 == "build" && $2 ~ /^-tags=/ {print $2}')" || [[ -z "$tags" ]]; then
    echo "警告：无法读取 $binary 的构建标签，跳过 production 校验" >&2
    return 0
  fi
  if [[ ! "$tags" =~ (^|[=,])production([,[:space:]]|$) ]] || [[ "$tags" =~ (^|[=,])dev([,[:space:]]|$) ]]; then
    echo "拒绝打包非 production 构建：$binary（请退出 wails dev 后重试）" >&2
    return 1
  fi
}

case "$target" in
  macos)
    [[ "$(uname -s)" == Darwin ]] || {
      echo "macOS 包必须在 macOS 上构建。" >&2
      exit 1
    }
    echo "构建 macOS 通用包（arm64 + x86_64）…"
    wails build -clean -platform darwin/universal -ldflags "$ldflags"
    app="build/bin/RallyCut.app"
    verify_production "$app/Contents/MacOS/RallyCut"
    bash scripts/install-native-macos.sh "$app" universal
    bash scripts/install-desktop-model.sh "$app"
    # Ad-hoc signature: required for Apple Silicon to launch an unsigned bundle.
    codesign --force --deep --sign - "$app"
    codesign --verify --deep --strict "$app"
    artifact="$out/RallyCut-${version}-macos-universal.zip"
    ditto -c -k --sequesterRsrc --keepParent "$app" "$artifact"
    # Keep build/release/RallyCut.app in step with the zip. Otherwise a stale
    # copy from an earlier `just build` sits next to the fresh zip and is easy
    # to install by mistake.
    stage="$(mktemp -d "$PWD/$out/.rallycut-XXXXXX")"
    trap 'rm -rf "$stage"' EXIT
    ditto "$app" "$stage/RallyCut.app"
    verify_production "$stage/RallyCut.app/Contents/MacOS/RallyCut"
    codesign --verify --deep --strict "$stage/RallyCut.app"
    rm -rf "$out/RallyCut.app"
    mv "$stage/RallyCut.app" "$out/RallyCut.app"
    echo "产物：$artifact"
    echo "独立应用：$out/RallyCut.app（与 zip 同一构建）"
    ;;
  windows)
    case "$(uname -s)" in
      MINGW*|MSYS*|CYGWIN*) ;;
      *)
        echo "Windows 包必须在 Windows 上构建（Wails 不支持从 macOS 交叉编译桌面应用）。" >&2
        exit 1
        ;;
    esac
    command -v makensis >/dev/null 2>&1 || {
      echo "Windows 安装包需要 makensis（NSIS）。" >&2
      exit 1
    }
    id="windows-x64-${version}"
    manifest=build/runtime-stage/bundle-manifest.json
    [[ -f $manifest && -f build/windows/installer/runtime-layout.nsh ]] || {
      echo "缺少 Windows 运行环境：先运行 VERSION=$version python scripts/build_windows_runtime.py" >&2
      exit 1
    }
    digest="$(sha256sum "$manifest" | awk '{print $1}')"
    if [[ "$(tr -d '\r\n' < backend/runtimeenv/bundled-id.txt)" != "$id" ]] ||
      ! grep -q "\"$id\"" build/windows/installer/runtime-layout.nsh ||
      ! grep -q "\"$id\"" backend/setup/runtime-bundle.json ||
      ! grep -q "\"$digest\"" backend/setup/runtime-bundle.json; then
      echo "Windows 运行环境与 $id 不匹配，请重新运行 scripts/build_windows_runtime.py" >&2
      exit 1
    fi
    echo "构建 Windows amd64 安装包…"
    wails build -clean -platform windows/amd64 -ldflags "$ldflags" -nsis
    verify_production build/bin/RallyCut.exe
    installer=build/bin/RallyCut-amd64-installer.exe
    [[ -f $installer ]] || {
      echo "没有生成 $installer" >&2
      exit 1
    }
    rm -f "$out/runtime-bundle.json"
    cp "$installer" "$out/RallyCut-${version}-windows-amd64-setup.exe"
    echo "产物：$out/RallyCut-${version}-windows-amd64-setup.exe"
    ;;
  *)
    echo "未知目标：$target（可用：auto、macos、windows）" >&2
    exit 1
    ;;
esac

echo "版本：$version"
ls -lh "$out"
