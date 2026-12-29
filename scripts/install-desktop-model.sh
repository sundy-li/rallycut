#!/usr/bin/env bash
# Copy the verified Core ML package into a macOS app bundle before signing.
set -euo pipefail
cd "$(dirname "$0")/.."
app=${1:?app path required}
bash scripts/prepare-desktop-model.sh
src=$PWD/models/derived/rallyball-s1617.mlpackage
dest="$app/Contents/Resources/models/rallyball-s1617.mlpackage"
rm -rf "$dest"
mkdir -p "$(dirname "$dest")"
ditto "$src" "$dest"
python3 - "$dest" models/rallyball-coreml.json <<'PY'
import hashlib, json, sys
from pathlib import Path
root, manifest = Path(sys.argv[1]), Path(sys.argv[2])
spec = json.loads(manifest.read_text())
for relative, expected in spec["files"].items():
    path = root / relative
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    if path.stat().st_size != expected["bytes"] or digest != expected["sha256"]:
        raise SystemExit(f"Bundled Core ML file mismatch: {relative}")
print(f"Bundled Core ML package: {root}")
PY
