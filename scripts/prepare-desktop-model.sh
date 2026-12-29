#!/usr/bin/env bash
# Stage the pinned RallyBall S1617 Core ML package used by the desktop GUI.
# The package is not stored in Git. Packaging downloads the verified archive
# from the model release when a local copy is missing, then checks file hashes.
set -euo pipefail
cd "$(dirname "$0")/.."

dest=$PWD/models/derived/rallyball-s1617.mlpackage
archive=$PWD/models/derived/rallyball-s1617.mlpackage.zip
manifest=$PWD/models/rallyball-coreml.json

python3 - "$dest" "$archive" "$manifest" <<'PY'
import hashlib, json, os, shutil, sys, tempfile, urllib.request, zipfile
from pathlib import Path

dest, archive, manifest_path = map(Path, sys.argv[1:])
spec = json.loads(manifest_path.read_text())
files = spec["files"]

def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()

def package_ok(root: Path) -> bool:
    if not root.is_dir():
        return False
    for relative, expected in files.items():
        path = root / relative
        if not path.is_file() or path.stat().st_size != expected["bytes"] or sha256(path) != expected["sha256"]:
            return False
    return True

candidates = [
    dest,
    Path.home() / "Library/Application Support/RallyCut-RallyBall-S1617/models/rallyball-s1617.mlpackage",
]
override = os.environ.get("RALLYCUT_BUNDLED_COREML")
if override:
    candidates.insert(0, Path(override))

for candidate in candidates:
    if package_ok(candidate):
        if candidate.resolve() != dest.resolve():
            if dest.exists():
                shutil.rmtree(dest)
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copytree(candidate, dest)
        print(f"Using verified Core ML package: {dest}")
        raise SystemExit(0)

url = spec["url"]
archive.parent.mkdir(parents=True, exist_ok=True)
tmp_archive = archive.with_suffix(".zip.part")
urllib.request.urlretrieve(url, tmp_archive)
if tmp_archive.stat().st_size != spec["bytes"] or sha256(tmp_archive) != spec["sha256"]:
    tmp_archive.unlink(missing_ok=True)
    raise SystemExit("Downloaded Core ML archive does not match models/rallyball-coreml.json")
tmp_archive.replace(archive)

with tempfile.TemporaryDirectory() as tmp:
    with zipfile.ZipFile(archive) as zf:
        zf.extractall(tmp)
    extracted = Path(tmp) / "rallyball-s1617.mlpackage"
    if not package_ok(extracted):
        raise SystemExit("Extracted Core ML package does not match pinned file hashes")
    if dest.exists():
        shutil.rmtree(dest)
    shutil.copytree(extracted, dest)
print(f"Prepared verified Core ML package: {dest}")
PY
