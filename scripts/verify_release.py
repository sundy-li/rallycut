#!/usr/bin/env python3
"""Verify a complete RallyCut prerelease before publish or historical cleanup."""
import argparse
import hashlib
import json
import re
import zipfile
from pathlib import Path


def sha256(path):
    digest = hashlib.sha256()
    with path.open('rb') as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b''):
            digest.update(chunk)
    return digest.hexdigest()


def verify_macos_zip(archive_path):
    spec = json.loads((Path(__file__).resolve().parents[1] / 'models/rallyball-coreml.json').read_text())
    prefix = 'RallyCut.app/Contents/Resources/models/rallyball-s1617.mlpackage/'
    with zipfile.ZipFile(archive_path) as archive:
        names = set(archive.namelist())
        for relative, expected in spec['files'].items():
            name = prefix + relative
            if name not in names:
                raise ValueError('Official macOS app is missing the embedded Core ML model')
            payload = archive.read(name)
            if len(payload) != expected['bytes'] or hashlib.sha256(payload).hexdigest() != expected['sha256']:
                raise ValueError('Embedded desktop model does not match the pinned Core ML manifest')


def verify_android_apk(apk):
    spec = json.loads((Path(__file__).resolve().parents[1] / 'models/rallyball-onnx.json').read_text())
    with zipfile.ZipFile(apk) as archive:
        names = set(archive.namelist())
        if 'assets/models/RallyBall-S1617.onnx' not in names:
            raise ValueError('Official Android APK is missing the embedded model')
        payload = archive.read('assets/models/RallyBall-S1617.onnx')
        if len(payload) != spec['bytes'] or hashlib.sha256(payload).hexdigest() != spec['sha256']:
            raise ValueError('Embedded Android model does not match the pinned ONNX manifest')
        manifest = archive.read('AndroidManifest.xml')
        if b'android.permission.INTERNET' in manifest or 'android.permission.INTERNET'.encode('utf-16le') in manifest:
            raise ValueError('Official Android APK must not request INTERNET')


def verify(root, version):
    if not re.fullmatch(r'\d+\.\d+\.\d+-[A-Za-z0-9.-]+', version):
        raise ValueError('Invalid prerelease version')
    # The agent skill is built on the macOS runner (it bundles rallycut-cli
    # for every platform) and listed in the macOS checksum file.
    mac = {f'RallyCut-{version}-macos-universal.zip', f'rallycut-skill-{version}.skill'}
    win = {f'RallyCut-{version}-windows-amd64.exe',
           f'RallyCut-{version}-windows-amd64-setup.exe',
           'RallyCut-runtime-windows-amd64.zip', 'runtime-bundle.json'}
    android = {f'RallyCut-{version}-android-arm64.apk'}
    expected = mac | win | android | {'SHA256SUMS-macos.txt', 'SHA256SUMS-windows.txt', 'SHA256SUMS-android.txt'}
    actual = {p.name for p in root.iterdir()}
    if actual != expected:
        raise ValueError(f'Unexpected deliverables: missing={expected-actual}, extra={actual-expected}')
    for platform, names in [('macos', mac), ('windows', win), ('android', android)]:
        seen = set()
        for row in (root / f'SHA256SUMS-{platform}.txt').read_text(encoding='utf-8-sig').splitlines():
            digest, name = row.split(maxsplit=1)
            if name not in names or name in seen or not re.fullmatch('[a-f0-9]{64}', digest):
                raise ValueError(f'Invalid checksum entry: {name}')
            if sha256(root / name) != digest:
                raise ValueError(f'Checksum mismatch: {name}')
            seen.add(name)
            print(f'Verified {name}: {(root/name).stat().st_size} bytes')
        if seen != names:
            raise ValueError(f'Incomplete {platform} checksum coverage')
    verify_macos_zip(root / f'RallyCut-{version}-macos-universal.zip')
    verify_android_apk(root / f'RallyCut-{version}-android-arm64.apk')
    spec = json.loads((root / 'runtime-bundle.json').read_text())['platforms']['windows/amd64']
    if spec['id'] != f'windows-x64-{version}' or spec['filename'] != 'RallyCut-runtime-windows-amd64.zip':
        raise ValueError('Runtime version or filename does not match release')
    runtime = root / spec['filename']
    if sha256(runtime) != spec['sha256'] or runtime.stat().st_size != spec['bytes']:
        raise ValueError('Runtime catalog does not match payload')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path)
    parser.add_argument('--version', required=True)
    args = parser.parse_args()
    verify(args.directory, args.version)
