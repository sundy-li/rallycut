"""Stage the Windows x64 runtime expanded by the installer.
Contains the Rust engine, a pinned ONNX Runtime, the pinned RallyBall ONNX
model and FFmpeg. Writes the runtime identity embedded in the desktop binary.
"""
import gzip
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import time
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'build/runtime-output'
STAGE = ROOT / 'build/runtime-stage'
CACHE = ROOT / 'build/native/windows-downloads'
VERSION = os.environ.get('VERSION', '').removeprefix('v')
MODEL = 'RallyBall-S1617.onnx'
MODEL_URL = 'https://github.com/sundy-li/rallycut/releases/download/model-rallyball-s1617/' + MODEL


def sha(path):
    h = hashlib.sha256()
    with Path(path).open('rb') as f:
        for block in iter(lambda: f.read(1024 * 1024), b''):
            h.update(block)
    return h.hexdigest()


def matches(path, spec):
    return path.is_file() and path.stat().st_size == spec['bytes'] and sha(path) == spec['sha256']


def fetch(spec):
    CACHE.mkdir(parents=True, exist_ok=True)
    dest = CACHE / spec['sha256']
    if matches(dest, spec):
        return dest
    part = dest.with_suffix('.part')
    for attempt in range(3):
        try:
            req = urllib.request.Request(spec['url'], headers={'User-Agent': 'RallyCut-runtime-builder'})
            with urllib.request.urlopen(req, timeout=600) as r, part.open('wb') as f:
                shutil.copyfileobj(r, f)
            if not matches(part, spec):
                raise RuntimeError('Artifact checksum mismatch: ' + spec['url'])
            part.replace(dest)
            return dest
        except Exception:
            part.unlink(missing_ok=True)
            if attempt == 2:
                raise
            time.sleep(2 ** attempt)


def run(args, timeout=300, **kwargs):
    print('RUN', *map(str, args), flush=True)
    env = {**os.environ, **kwargs.pop('env', {})}
    return subprocess.run(list(map(str, args)), check=True, env=env, timeout=timeout, **kwargs)


def x64(path):
    with path.open('rb') as f:
        if f.read(2) != b'MZ':
            return False
        f.seek(0x3c)
        offset = struct.unpack('<I', f.read(4))[0]
        f.seek(offset)
        return f.read(4) == b'PE\0\0' and struct.unpack('<H', f.read(2))[0] == 0x8664


def model_source():
    spec = json.loads((ROOT / 'models/rallyball-onnx.json').read_text(encoding='utf-8'))
    if spec.get('bundling') != 'approved' or not spec.get('license_reference'):
        raise RuntimeError('ONNX model bundling is not approved')
    local = ROOT / 'models/derived' / MODEL
    return (local if matches(local, spec) else fetch({'url': MODEL_URL, **spec})), spec


def stage_ort(ort, engine, notices):
    prefix = 'runtimes/win-x64/native/'
    with zipfile.ZipFile(fetch(ort)) as z:
        for name, spec in ort['files'].items():
            if name == 'DirectML.dll':
                continue
            path = engine / name
            path.write_bytes(z.read(prefix + name))
            if not matches(path, spec) or not x64(path):
                raise RuntimeError('Unexpected ONNX Runtime library: ' + name)
        for name in ('LICENSE', 'ThirdPartyNotices.txt'):
            (notices / ('onnxruntime-' + name)).write_bytes(z.read(name))
    dml = ort['directml']
    with zipfile.ZipFile(fetch(dml)) as z:
        path = engine / 'DirectML.dll'
        path.write_bytes(z.read(dml['member']))
        if not matches(path, ort['files']['DirectML.dll']) or not x64(path):
            raise RuntimeError('Unexpected DirectML library')
        (notices / 'directml-LICENSE.txt').write_bytes(z.read('LICENSE.txt'))
        (notices / 'directml-ThirdPartyNotices.txt').write_bytes(z.read('ThirdPartyNotices.txt'))


def stage_crt(engine, notices):
    # Use licensed app-local redistributables from a Visual Studio redist
    # directory, not arbitrary DLLs copied out of Windows System32.
    candidates = []
    for base in {os.environ.get('ProgramFiles', 'C:/Program Files'), os.environ.get('ProgramFiles(x86)', 'C:/Program Files (x86)')}:
        candidates += (Path(base) / 'Microsoft Visual Studio').glob('*/*/VC/Redist/MSVC/*/x64/Microsoft.VC*.CRT')
    if not candidates:
        raise RuntimeError('Visual C++ x64 app-local redistributable not found')
    crt = max(candidates, key=lambda p: tuple(int(x) for x in p.parents[1].name.split('.') if x.isdigit()))
    dlls = {p.name.lower(): p for p in crt.glob('*.dll')}
    missing = {'vcruntime140.dll', 'vcruntime140_1.dll', 'msvcp140.dll', 'msvcp140_1.dll'} - dlls.keys()
    if missing:
        raise RuntimeError('Missing x64 Visual C++ runtime DLLs: ' + ', '.join(sorted(missing)))
    for name, dll in dlls.items():
        if not x64(dll):
            raise RuntimeError('Not an x64 redist DLL: ' + str(dll))
        shutil.copy2(dll, engine / name)
    (notices / 'visual-cpp-redist.txt').write_text(
        'App-local x64 Visual C++ CRT from licensed Visual Studio redistributables.\n'
        'https://learn.microsoft.com/cpp/windows/redistributing-visual-cpp-files\n'
        'Source: ' + crt.parents[1].name + '/' + crt.name + '\n', encoding='utf-8')


def smoke_test(exe, model):
    env = {'RC_BENCH_PACKAGE': str(model), 'RALLYCUT_ORT_LIBRARY': str(exe.parent / 'onnxruntime.dll')}
    checked = run([exe, '--check-model'], env=env, capture_output=True, text=True)
    if 'rallycut-ort-device=' not in (checked.stderr or ''):
        raise RuntimeError('Windows engine did not report the inference device')
    print(checked.stderr.strip(), flush=True)
    # windows-preview.yml runs a full analysis from the installed copy.
    run([exe, ROOT / 'site/public/media/rallycut-demo.mp4', 1, 'bgr', 2, 1], stdout=subprocess.DEVNULL)


def main():
    if sys.platform != 'win32':
        raise RuntimeError('Windows release runner required')
    if not VERSION or not VERSION.replace('-', '').replace('.', '').isalnum():
        raise RuntimeError('Set VERSION to the package version')
    if OUT.exists():
        shutil.rmtree(OUT)
    OUT.mkdir(parents=True)
    if STAGE.exists():
        shutil.rmtree(STAGE)
    for name in ('bin', 'models', 'notices'):
        (STAGE / name).mkdir(parents=True)
    engine, notices = STAGE / 'engine', STAGE / 'notices'
    shutil.copytree(ROOT / 'build/native/x86_64-pc-windows-gnu/engine', engine)
    if not (engine / 'ffmpeg-8.0.1.tar.xz').is_file():
        raise RuntimeError('Missing corresponding FFmpeg source')
    exe = engine / 'rallycut-engine.exe'
    if not x64(exe):
        raise RuntimeError('Expected x64 Rust engine')

    model, model_spec = model_source()
    shutil.copy2(model, STAGE / 'models' / MODEL)
    (notices / 'rallyball-onnx.json').write_text(json.dumps(model_spec, indent=2), encoding='utf-8')
    ort = json.loads((ROOT / 'scripts/windows-onnxruntime.json').read_text(encoding='utf-8'))
    stage_ort(ort, engine, notices)
    stage_crt(engine, notices)

    target = json.loads((ROOT / 'backend/setup/artifacts.json').read_text(encoding='utf-8'))['platforms']['windows/amd64']
    for name in ('ffmpeg', 'ffprobe'):
        with gzip.open(fetch(target[name]), 'rb') as src, (STAGE / 'bin' / (name + '.exe')).open('wb') as dst:
            shutil.copyfileobj(src, dst)
    for name, spec in target['notices'].items():
        shutil.copy2(fetch(spec), notices / name)
    (notices / 'sources.json').write_text(json.dumps({
        'build_commit': os.environ.get('GITHUB_SHA', 'local'),
        'onnxruntime': {k: ort[k] for k in ('version', 'url', 'bytes', 'sha256', 'files')},
        'directml': ort['directml'],
        'ffmpeg': target['ffmpeg'],
        'ffprobe': target['ffprobe'],
        'model': {'file': MODEL, 'url': MODEL_URL, 'sha256': model_spec['sha256']},
    }, indent=2), encoding='utf-8')

    for tool in ('ffmpeg', 'ffprobe'):
        run([STAGE / 'bin' / (tool + '.exe'), '-version'], stdout=subprocess.DEVNULL)
    smoke_test(exe, STAGE / 'models' / MODEL)

    files = {p.relative_to(STAGE).as_posix(): {'sha256': sha(p), 'bytes': p.stat().st_size}
             for p in sorted(STAGE.rglob('*')) if p.is_file()}
    bundle_id = 'windows-x64-' + VERSION
    manifest = STAGE / 'bundle-manifest.json'
    manifest.write_bytes(json.dumps({'id': bundle_id, 'platform': 'windows/amd64', 'files': files}, sort_keys=True).encode())
    spec = {'id': bundle_id, 'manifest_sha256': sha(manifest),
            'installed_bytes': sum(f['bytes'] for f in files.values()) + manifest.stat().st_size}
    catalog = json.dumps({'platforms': {'windows/amd64': spec}}, indent=2) + '\n'
    (OUT / 'runtime-bundle.json').write_text(catalog, encoding='utf-8')
    (ROOT / 'backend/setup/runtime-bundle.json').write_text(catalog, encoding='utf-8')
    (ROOT / 'backend/runtimeenv/bundled-id.txt').write_text(bundle_id + '\n', encoding='utf-8')
    (ROOT / 'build/windows/installer/runtime-layout.nsh').write_text('!define RALLYCUT_RUNTIME_ID "' + bundle_id + '"\n', encoding='utf-8')
    print(json.dumps(spec, indent=2), flush=True)


if __name__ == '__main__':
    main()
