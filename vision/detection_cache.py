"""L0 detection cache: record the slow model stage once, replay the rest fast.

A fresh Rust analysis can write every scored frame's PTS, shot, table bounds and
raw model points, plus audio impacts and camera cuts. Replay feeds that dump
through the same Rust Session used by desktop analysis, so an unchanged engine
reproduces the fresh rallies and tracks. Tracking / rule changes then need no
new inference.

The cache is keyed by the L0 source digest: decode, camera cuts, optional table
geometry, peak extraction, audio impacts and the model package identity.
"""
import gzip
import hashlib
import json
import os
import platform
import subprocess
from pathlib import Path

FORMAT = "rallycut-l0"
VERSION = 2
ROOT = Path(__file__).resolve().parents[1]
# Decode / cut / table / peaks / audio / model. Tracking and rally rules are L1/L2.
L0_SOURCES = (
    "engine/src/main.rs",
    "engine/src/forward.rs",
    "engine/src/hwdec.rs",
    "engine/src/pool.rs",
    "engine/src/native.rs",
    "engine/src/l0.rs",
    "engine/core/src/motion.rs",
    "engine/core/src/table.rs",
    "engine/core/src/geometry.rs",
    "engine/core/src/peaks.rs",
    "engine/core/src/audio.rs",
    "engine/core/src/batch.rs",
    "engine/core/src/affine.rs",
    "engine/core/src/surface.rs",
)


def source_digest():
    digest = hashlib.sha256()
    for name in L0_SOURCES:
        path = ROOT / name
        digest.update(name.encode() + b"\0" + path.read_bytes() + b"\0")
    return digest.hexdigest()


def detection_key(model, weights_sha256, device, precision, batch_size, decoder, table_mode, audio=True):
    return {
        "format": FORMAT,
        "version": VERSION,
        "model": model,
        "weights_sha256": weights_sha256,
        "device": device,
        "precision": precision,
        "batch_size": batch_size,
        "decoder": decoder,
        "table_mode": table_mode,
        "audio": bool(audio),
        "sources": source_digest(),
    }


def digest(key):
    return hashlib.sha256(json.dumps(key, sort_keys=True).encode()).hexdigest()


def rust_target():
    machine = platform.machine().lower()
    arch = {"arm64": "aarch64", "aarch64": "aarch64", "x86_64": "x86_64", "amd64": "x86_64"}.get(machine, machine)
    if sys_platform() == "darwin":
        return f"{arch}-apple-darwin"
    if sys_platform() == "windows":
        return "x86_64-pc-windows-gnu"
    return f"{arch}-unknown-linux-gnu"


def sys_platform():
    import sys
    return sys.platform


def engine_path():
    override = os.environ.get("RALLYCUT_NATIVE_ENGINE")
    if override:
        path = Path(override)
        if path.is_file():
            return path
        raise FileNotFoundError(f"RALLYCUT_NATIVE_ENGINE 不存在: {override}")
    name = "rallycut-engine.exe" if sys_platform() == "windows" else "rallycut-engine"
    candidates = [
        ROOT / "build/native" / rust_target() / "engine" / name,
        ROOT / "build/release/RallyCut.app/Contents/Helpers" / name,
        Path("/Applications/RallyCut.app/Contents/Helpers") / name,
    ]
    for path in candidates:
        if path.is_file():
            return path
    raise FileNotFoundError("找不到 rallycut-engine；先运行 bash scripts/build-native.sh")


def model_package(data_dir=None):
    override = os.environ.get("RC_BENCH_PACKAGE") or os.environ.get("RALLYCUT_MODEL_PATH")
    if override:
        return Path(override)
    root = Path(data_dir or os.environ.get("RALLYCUT_DATA_DIR") or Path.home() / "Library/Application Support/RallyCut-RallyBall-S1617")
    package = root / "models" / "rallyball-s1617.mlpackage"
    if package.is_dir():
        return package
    raise FileNotFoundError(f"找不到 Core ML 模型: {package}")


def load(path):
    path = Path(path)
    opener = gzip.open if path.suffix == ".gz" or path.name.endswith(".json.gz") else open
    with opener(path, "rt", encoding="utf-8") as stream:
        document = json.load(stream)
    if document.get("format") != FORMAT or document.get("version") != VERSION:
        raise ValueError(f"{path}: not a RallyCut L0 cache")
    if not document.get("log"):
        raise ValueError(f"{path}: empty L0 dump")
    return document


def save(document, path):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + f".{os.getpid()}.tmp")
    with gzip.open(temporary, "wt", encoding="utf-8") as stream:
        json.dump(document, stream, separators=(",", ":"), allow_nan=False)
    os.replace(temporary, path)
    return path


def attach_key(document, *, model, weights_sha256, device="coreml", audio=True):
    key = detection_key(model, weights_sha256, device, "fp16", 4, "rust-ffmpeg", "optional" if document.get("table") else "off", audio=audio)
    document = dict(document)
    document["key"] = key
    document["digest"] = digest(key)
    return document


def stale_reason(document):
    key = dict(document.get("key") or {})
    if not key:
        return "L0 缓存缺少摘要"
    if key.get("sources") != source_digest():
        return "L0 源码已变化（解码 / 切镜 / 几何 / 模型 / 声音），需要新鲜推理"
    if digest(key) != document.get("digest"):
        return "L0 缓存摘要不一致"
    return None


def replay(document, engine=None):
    """Run tracking + rally rules on a cached detection; returns rallies/tracks/summary subset."""
    engine = Path(engine or engine_path())
    with tempfile_dump(document) as dump:
        env = {
            **os.environ,
            "RALLYCUT_HOTSPOTS": os.environ.get("RALLYCUT_HOTSPOTS", "1"),
            "RALLYCUT_TABLE": "1" if document.get("table", True) else "0",
        }
        completed = subprocess.run(
            [str(engine), "--replay-l0", str(dump)],
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )
    if completed.returncode:
        raise RuntimeError(completed.stderr.strip() or f"L0 replay failed ({completed.returncode})")
    result = json.loads(completed.stdout)
    tracks = result.get("tracks") or []
    return {
        "rallies": result.get("rallies") or [],
        "tracks": tracks,
        "summary": {
            "rally_events": result.get("rally_events"),
            "table_segments": result.get("table_segments") or [],
            "camera_cuts": len(document.get("cuts") or []),
            "track_count": len(tracks),
        },
    }


class tempfile_dump:
    def __init__(self, document):
        self.document = document
        self.path = None

    def __enter__(self):
        import tempfile
        handle = tempfile.NamedTemporaryFile("w", suffix=".json", delete=False, encoding="utf-8")
        payload = {k: self.document[k] for k in (
            "format", "version", "duration", "impacts", "cuts", "seed", "manual",
            "table", "gap", "log", "decoded_frames", "hardware_decode",
        ) if k in self.document}
        json.dump(payload, handle, ensure_ascii=False, allow_nan=False)
        handle.close()
        self.path = Path(handle.name)
        return self.path

    def __exit__(self, *exc):
        if self.path is not None:
            self.path.unlink(missing_ok=True)
        return False
