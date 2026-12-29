#!/usr/bin/env python3
"""Portable skill launcher.

Analysis runs the bundled Rust engine (no Python inference, no PyTorch at
runtime); plan / export / brief run the bundled Go rallycut-cli. This file is
only stdlib glue: ffprobe metadata, checksums, command dispatch and atomic
publication of the compact JSON. Setup is explicit and never automatic.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
RUNTIME = ROOT / 'assets/runtime'
MANIFEST = RUNTIME / 'runtime-manifest.json'
TOOL_COMMANDS = ('plan', 'export', 'brief')


def emit(document, error=False):
    print(json.dumps(document, ensure_ascii=False), file=sys.stderr if error else sys.stdout)


def manifest():
    if not MANIFEST.is_file():
        raise ValueError('Missing bundled runtime. Install the packaged skill folder (build/skills/rallycut), not the source template; build with just skill.')
    data = json.loads(MANIFEST.read_text(encoding='utf-8'))
    for relative, expected in data['files'].items():
        path = RUNTIME / relative
        if not path.is_file() or hashlib.sha256(path.read_bytes()).hexdigest() != expected:
            raise ValueError(f'Bundled runtime checksum mismatch: {relative}; reinstall skill')
    return data


def home():
    override = os.environ.get('RALLYCUT_SKILL_HOME')
    if override:
        return Path(override).expanduser().resolve()
    base = Path.home() / 'Library/Caches' if sys.platform == 'darwin' else Path(os.environ.get('XDG_CACHE_HOME', str(Path.home() / '.cache')))
    return base / 'rallycut'


def target_platform():
    goos = {'darwin': 'darwin', 'win32': 'windows'}.get(sys.platform, 'linux' if sys.platform.startswith('linux') else sys.platform)
    machine = platform.machine().lower()
    goarch = {'x86_64': 'amd64', 'amd64': 'amd64', 'arm64': 'arm64', 'aarch64': 'arm64'}.get(machine, machine)
    return f'{goos}-{goarch}'


def verified(data, relative):
    """Verify one bundled binary against the manifest and return its path."""
    expected = data.get('tools', {}).get(relative)
    if expected is None:
        raise ValueError(f'No bundled binary {relative}; supported: {", ".join(sorted(data.get("tools", {})))}')
    path = ROOT / 'assets' / relative
    if not path.is_file() or hashlib.sha256(path.read_bytes()).hexdigest() != expected:
        raise ValueError(f'Bundled tool checksum mismatch: {relative}; reinstall skill')
    if os.name != 'nt' and not os.access(path, os.X_OK):
        path.chmod(0o755)  # some skill installers drop the executable bit
    return path


def cli(data):
    p = target_platform()
    return verified(data, f'bin/{p}/rallycut-cli' + ('.exe' if p.startswith('windows') else ''))


def engine(data):
    """The Rust engine plus the relocatable FFmpeg libraries it loads."""
    p = target_platform()
    name = 'rallycut-engine.exe' if p.startswith('windows') else 'rallycut-engine'
    binary_path = verified(data, f'bin/{p}/{name}')
    for lib in data.get('engine_libraries', {}).get(p, []):
        verified(data, f'bin/{p}/{lib}')
    return binary_path


def model_path():
    """A model is never bundled: setup prepares it in the skill cache."""
    override = os.environ.get('RALLYCUT_MODEL_PATH')
    if override:
        return Path(override).expanduser().absolute()
    if sys.platform == 'darwin':
        return home() / 'models' / 'rallyball-s1617.mlpackage'
    return home() / 'models' / 'RallyBall-S1617.onnx'


def model_ready(path):
    path = Path(path)
    if path.suffix == '.mlpackage':
        return path.is_dir() and all((path / relative).is_file() for relative in (
            'Manifest.json', 'Data/com.apple.CoreML/model.mlmodel',
            'Data/com.apple.CoreML/weights/weight.bin'))
    return path.is_file()


def binary(name):
    override = os.environ.get('RALLYCUT_' + name.upper())
    if override:
        return override
    found = shutil.which(name)
    if found:
        return found
    for prefix in ('/opt/homebrew/bin', '/usr/local/bin'):
        path = Path(prefix) / name
        if path.is_file():
            return str(path)
    raise ValueError(f'missing {name}; install FFmpeg first')


def sha256(path):
    digest = hashlib.sha256()
    with Path(path).open('rb') as source:
        while chunk := source.read(1 << 20):
            digest.update(chunk)
    return digest.hexdigest()


def probe(path):
    path = Path(path).expanduser().resolve(strict=True)
    if not path.is_file():
        raise ValueError('input must be a regular local video file')
    data = json.loads(subprocess.run([binary('ffprobe'), '-v', 'error', '-show_streams', '-show_format', '-of', 'json', str(path)],
                                     check=True, capture_output=True, text=True).stdout)
    streams = data.get('streams', [])
    video = next((s for s in streams if s.get('codec_type') == 'video' and not s.get('disposition', {}).get('attached_pic')), None)
    if video is None:
        raise ValueError('no video stream')
    duration = float(data.get('format', {}).get('duration') or video.get('duration') or 0)
    numerator, _, denominator = video.get('avg_frame_rate', '0/1').partition('/')
    fps = float(numerator) / (float(denominator or 1) or 1)
    if not 0 <= fps < float('inf'):
        fps = 0
    rotation = int(video.get('tags', {}).get('rotate', 0))
    for item in video.get('side_data_list', []):
        rotation = int(item.get('rotation', rotation))
    return {'path': str(path), 'name': path.name, 'fingerprint': sha256(path),
            'duration': duration, 'width': video['width'], 'height': video['height'], 'fps': fps,
            'has_audio': any(s.get('codec_type') == 'audio' for s in streams),
            'codec': video.get('codec_name', 'unknown'), 'rotation': rotation,
            'bit_rate': int(video.get('bit_rate') or 0)}


def output_path(path, protected):
    if path == '-':
        return None
    target = Path(path).expanduser().resolve()
    if target in {Path(p).resolve() for p in protected}:
        raise ValueError('refusing to overwrite input/source/project')
    if target.exists() or target.is_symlink():
        raise FileExistsError(f'output already exists: {target}; choose a new file')
    target.parent.mkdir(parents=True, exist_ok=True)
    return target


def publish(target, document):
    if target is None:
        print(json.dumps(document, ensure_ascii=False, allow_nan=False))
        return
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(mode='w', encoding='utf-8', dir=target.parent, prefix='.rallycut-', delete=False) as stream:
            temporary = Path(stream.name)
            json.dump(document, stream, ensure_ascii=False, allow_nan=False, indent=2)
            stream.write('\n')
            stream.flush()
            os.fsync(stream.fileno())
        os.link(temporary, target)  # Atomic no-clobber; never replaces another output.
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)
    print(json.dumps({'status': 'completed', 'output': str(target), 'segments': len(document['segments']),
                      'review_required': True, 'origin': document['origin']}, ensure_ascii=False))


def doctor(data):
    checks = {}
    for name in ('ffmpeg', 'ffprobe'):
        try:
            checks[name] = {'ready': True, 'path': binary(name)}
        except Exception as error:
            checks[name] = {'ready': False, 'error': str(error)}
    for key, resolver in (('rust_engine', engine), ('cli', cli)):
        try:
            checks[key] = {'ready': True, 'path': str(resolver(data))}
        except Exception as error:
            checks[key] = {'ready': False, 'error': str(error)}
    model = model_path()
    ready = model_ready(model)
    checks['model'] = {'ready': ready, 'path': str(model),
                       **({} if ready else {'error': 'model not prepared; run setup --download-model'})}
    ok = all(item['ready'] for item in checks.values())
    emit({'ready': ok, 'checks': checks, 'engine': 'rust', 'setup_required': not ready})
    return 0 if ok else 1


def setup(data):
    """One-time model preparation. Only macOS can derive the Core ML package locally."""
    if sys.platform != 'darwin':
        raise ValueError('Only macOS ships a Rust engine with a locally derived Core ML model. '
                         'On other platforms analyze in the RallyCut desktop app, then use plan / export / brief here.')
    uv = shutil.which('uv')
    if not uv:
        raise ValueError('uv is required for setup (https://docs.astral.sh/uv/). Install uv and FFmpeg, then rerun setup.')
    venv = home() / 'runtimes' / data['digest'][:16] / 'venv'
    python = Path(os.environ.get('RALLYCUT_SKILL_PYTHON', str(venv / 'bin' / 'python'))).expanduser().absolute()
    if not python.is_file():
        subprocess.run([uv, 'venv', '--allow-existing', '--python', '3.12', str(venv)], check=True, stdout=sys.stderr)
    subprocess.run([uv, 'pip', 'install', '--python', str(python),
                    '-r', str(RUNTIME / 'requirements-model.txt'),
                    '-r', str(RUNTIME / 'requirements-coreml.txt')], check=True, stdout=sys.stderr)
    weights = home() / 'models' / 'weights' / 'rallyball-s1617.pth'
    subprocess.run([str(python), str(RUNTIME / 'download_model.py'), '--output', str(weights)], check=True, stdout=sys.stderr)
    env = {**os.environ, 'RALLYCUT_MODEL_PATH': str(weights), 'RALLYCUT_DATA_DIR': str(home())}
    subprocess.run([str(python), str(RUNTIME / 'coreml_model.py'), 'convert', '--data-dir', str(home())], check=True, env=env, stdout=sys.stderr)
    package = model_path()
    emit({'status': 'prepared', 'engine': 'rust', 'model': str(package), 'model_present': model_ready(package),
          'runtime_digest': data['digest'], 'next': 'doctor'})
    return 0


LEGACY = ('device', 'decoder', 'precision', 'batch_size', 'no_pipeline', 'table_mode', 'net_region',
          'calibration_seconds', 'calibration_jump_samples', 'dump_l0')


def analyze_parser():
    parser = argparse.ArgumentParser(description='Analyze a local video with the bundled Rust engine')
    parser.add_argument('--input', required=True)
    parser.add_argument('--output', required=True, help='new JSON path, or - for stdout')
    parser.add_argument('--min-duration', type=float, default=0)
    parser.add_argument('--include-tracks', action='store_true')
    parser.add_argument('--timeout', type=float, default=1800)
    # Documented for compatibility, but no longer accepted: the Python-era
    # inference switches do not exist in the Rust engine. Fail loudly instead
    # of silently ignoring a user's request.
    for option in ('--device', '--decoder', '--precision', '--batch-size', '--no-pipeline',
                   '--table-mode', '--net-region', '--calibration-seconds',
                   '--calibration-jump-samples', '--dump-l0'):
        parser.add_argument(option, action='store_true' if option == '--no-pipeline' else 'store',
                            help='removed with the Python analysis path')
    return parser


def analyze(args, data):
    options = analyze_parser().parse_args(args)
    for name in LEGACY:
        if getattr(options, name) not in (None, False):
            raise ValueError(f'--{name.replace("_", "-")} was removed with the Python analysis path; the Rust engine has one verified configuration')
    if not 0 < options.timeout < float('inf'):
        raise ValueError('timeout must be a finite positive number')
    if not 0 <= options.min_duration < float('inf'):
        raise ValueError('min-duration must be finite and nonnegative')
    source = probe(options.input)
    target = output_path(options.output, [source['path']])
    engine_binary = engine(data)
    model = model_path()
    if not model_ready(model):
        raise ValueError(f'Rust model not prepared: {model}; run setup --download-model first (setup is explicit, never automatic)')
    env = {**os.environ,
           'RALLYCUT_SKILL_SOURCE': json.dumps(source, ensure_ascii=False),
           'RALLYCUT_SKILL_MIN_DURATION': str(options.min_duration),
           'RALLYCUT_SKILL_INCLUDE_TRACKS': '1' if options.include_tracks else '0',
           'RALLYCUT_SKILL_PROGRESS': '1',
           'RALLYCUT_SKILL_RUNTIME_DIGEST': data['digest'],
           'RC_BENCH_PACKAGE': str(model),
           'RALLYCUT_DESKTOP_MODEL': data['model'],
           'RALLYCUT_DESKTOP_WEIGHTS': data['weights_sha256'],
           'RALLYCUT_HOTSPOTS': '1', 'RALLYCUT_TABLE': '1'}
    ort = os.environ.get('RALLYCUT_ORT_LIBRARY')
    if ort:
        env['RALLYCUT_ORT_LIBRARY'] = ort
    with tempfile.TemporaryDirectory(prefix='rallycut-audio-') as directory:
        if source['has_audio']:
            wav = str(Path(directory) / 'mono.wav')
            subprocess.run([binary('ffmpeg'), '-v', 'error', '-nostdin', '-y', '-i', source['path'],
                            '-map', '0:a:0', '-vn', '-ac', '1', '-ar', '16000', '-c:a', 'pcm_s16le', wav],
                           check=True, capture_output=True, timeout=options.timeout)
            env['RALLYCUT_AUDIO_WAV'] = wav
        else:
            env.pop('RALLYCUT_AUDIO_WAV', None)
        process = subprocess.run([str(engine_binary), source['path'], str(source['duration']), 'skill', '16'],
                                 env=env, stdout=subprocess.PIPE, stderr=None, text=True, timeout=options.timeout)
    if process.returncode:
        raise ValueError(f'Rust engine failed with exit code {process.returncode}; see progress/errors on stderr')
    document = json.loads(process.stdout)
    if document.get('kind') != 'rallycut.segments' or document.get('model') != data['model']:
        raise ValueError('Rust engine returned an unexpected analysis document')
    if sha256(source['path']) != source['fingerprint']:
        raise ValueError('source changed during analysis; refusing to publish stale results')
    publish(target, document)
    return 0


def from_project_parser():
    parser = argparse.ArgumentParser(description='Reuse an analyzed desktop project timeline')
    parser.add_argument('--project', required=True)
    parser.add_argument('--output', required=True)
    parser.add_argument('--min-duration', type=float, default=0)
    parser.add_argument('--include-tracks', action='store_true')
    parser.add_argument('--timeout', type=float, default=1800)
    return parser


def from_project(args, data):
    options = from_project_parser().parse_args(args)
    path = Path(options.project).expanduser().resolve(strict=True)
    if path.stat().st_size > 32 << 20:
        raise ValueError('project exceeds 32 MiB bound')
    project = json.loads(path.read_text(encoding='utf-8'))
    if project.get('schema_version') != 1:
        raise ValueError('unsupported project schema')
    source = probe(project.get('video', {}).get('path', ''))
    if source['fingerprint'] != project.get('video', {}).get('fingerprint'):
        raise ValueError('source fingerprint mismatch; not reusing saved results')
    target = output_path(options.output, [str(path), source['path']])
    segments = []
    for rally in sorted(project.get('rallies', []), key=lambda r: r['start']):
        duration = rally['end'] - rally['start']
        if duration < options.min_duration:
            continue
        segments.append({**rally, 'duration': round(duration, 6), 'review_required': True})
    summary = {**(project.get('analysis') or {}), 'candidate_count': len(project.get('rallies', [])),
               'output_count': len(segments), 'min_duration': options.min_duration,
               'manual_timeline': bool(project.get('manual_timeline'))}
    document = {'schema_version': 1, 'kind': 'rallycut.segments', 'origin': 'saved_project_timeline',
                'source': source, 'model': project.get('model'), 'review_required': True,
                'segments': segments, 'summary': summary, 'runtime_digest': data['digest']}
    if options.include_tracks:
        document['tracks'] = project.get('tracks', [])
    publish(target, document)
    return 0


def main():
    parser = argparse.ArgumentParser(description='Self-contained RallyCut skill: setup / doctor / analyze / from-project / plan / export / brief')
    parser.add_argument('command', choices=['setup', 'doctor', 'analyze', 'from-project', *TOOL_COMMANDS])
    args = parser.parse_args(sys.argv[1:2])
    remaining = sys.argv[2:]
    try:
        if '--help' in remaining or '-h' in remaining:
            if args.command == 'analyze':
                analyze_parser().print_help()
                return 0
            if args.command == 'from-project':
                from_project_parser().print_help()
                return 0
        if args.command in TOOL_COMMANDS:
            clidata = manifest()
            binary_path = cli(clidata)
            if '--help' in remaining or '-h' in remaining:
                return subprocess.call([str(binary_path), args.command, '-h'])
            if os.name == 'nt':
                return subprocess.call([str(binary_path), args.command, *remaining])
            os.execv(str(binary_path), [str(binary_path), args.command, *remaining])
        data = manifest()
        if '--help' in remaining or '-h' in remaining:
            emit({'usage': 'doctor | setup --download-model'})
            return 0
        if args.command == 'doctor':
            return doctor(data)
        if args.command == 'setup':
            return setup(data)
        if args.command == 'analyze':
            return analyze(remaining, data)
        return from_project(remaining, data)
    except KeyboardInterrupt:
        emit({'status': 'cancelled'}, error=True)
        return 130
    except Exception as error:
        emit({'status': 'failed', 'error': str(error)}, error=True)
        return 1


if __name__ == '__main__':
    sys.exit(main())
