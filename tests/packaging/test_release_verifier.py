"""Release checksum coverage is enforced before publication and old-release cleanup."""
import json
from pathlib import Path
import runpy
import tempfile
import unittest
import zipfile

API = runpy.run_path(str(Path(__file__).resolve().parents[2] / 'scripts/verify_release.py'))
ROOT = Path(__file__).resolve().parents[2]
ONNX = ROOT / 'models/derived/RallyBall-S1617.onnx'
COREML = ROOT / 'models/derived/rallyball-s1617.mlpackage'
COREML_SPEC = json.loads((ROOT / 'models/rallyball-coreml.json').read_text())


def write_apk(path, model_bytes=None, internet=False):
    with zipfile.ZipFile(path, 'w') as archive:
        manifest = b'<manifest/>'
        if internet:
            manifest += 'android.permission.INTERNET'.encode('utf-16le')
        archive.writestr('AndroidManifest.xml', manifest)
        if model_bytes is not None:
            archive.writestr('assets/models/RallyBall-S1617.onnx', model_bytes)


def write_macos_zip(path, include_model=True):
    with zipfile.ZipFile(path, 'w') as archive:
        archive.writestr('RallyCut.app/Contents/MacOS/RallyCut', b'app')
        if include_model:
            for relative in COREML_SPEC['files']:
                archive.write(COREML / relative, 'RallyCut.app/Contents/Resources/models/rallyball-s1617.mlpackage/' + relative)


class ReleaseVerifierTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.version = '0.1.0-alpha.4'
        self.mac = [f'RallyCut-{self.version}-macos-universal.zip', f'rallycut-skill-{self.version}.skill']
        self.win = [f'RallyCut-{self.version}-windows-amd64.exe',
                    f'RallyCut-{self.version}-windows-amd64-setup.exe',
                    'RallyCut-runtime-windows-amd64.zip', 'runtime-bundle.json']
        self.android = [f'RallyCut-{self.version}-android-arm64.apk']
        write_macos_zip(self.root / self.mac[0], COREML.is_dir())
        (self.root / self.mac[1]).write_bytes(self.mac[1].encode())
        for name in self.win:
            (self.root / name).write_bytes(name.encode())
        model = ONNX.read_bytes() if ONNX.is_file() else b'missing-model'
        write_apk(self.root / self.android[0], model)
        runtime = self.root / self.win[2]
        spec = {'id': f'windows-x64-{self.version}', 'filename': runtime.name,
                'sha256': API['sha256'](runtime), 'bytes': runtime.stat().st_size}
        (self.root / 'runtime-bundle.json').write_text(json.dumps({'platforms': {'windows/amd64': spec}}))
        self.checksums()

    def checksums(self):
        for platform, names in [('macos', self.mac), ('windows', self.win), ('android', self.android)]:
            (self.root / f'SHA256SUMS-{platform}.txt').write_text(''.join(
                f"{API['sha256'](self.root/name)}  {name}\n" for name in names))

    def verify(self):
        API['verify'](self.root, self.version)

    def test_complete_release(self):
        if not ONNX.is_file() or not COREML.is_dir():
            self.skipTest('pinned Android ONNX and desktop Core ML package are required for a complete release fixture')
        self.verify()

    def test_local_build_runtime_id_matches_current_download(self):
        root = Path(__file__).resolve().parents[2]
        version = json.loads((root / 'site/release.json').read_text(encoding='utf-8'))['version']
        identity = (root / 'backend/runtimeenv/bundled-id.txt').read_text(encoding='utf-8').strip()
        self.assertEqual(identity, 'windows-x64-' + version)

    def test_missing_installer_rejected(self):
        (self.root / self.win[1]).unlink()
        with self.assertRaises(ValueError):
            self.verify()

    def test_extra_payload_rejected(self):
        (self.root / 'private-data.txt').write_text('not a deliverable')
        with self.assertRaises(ValueError):
            self.verify()

    def test_tampering_rejected(self):
        (self.root / self.win[0]).write_text('changed')
        with self.assertRaises(ValueError):
            self.verify()

    def test_missing_or_duplicate_checksum_rejected(self):
        path = self.root / 'SHA256SUMS-windows.txt'
        rows = path.read_text().splitlines(keepends=True)
        for content in [''.join(rows[:-1]), ''.join(rows[:-1] + [rows[0]])]:
            with self.subTest(content=content):
                path.write_text(content)
                with self.assertRaises(ValueError):
                    self.verify()

    def test_runtime_identity_rejected_even_with_consistent_checksums(self):
        path = self.root / 'runtime-bundle.json'
        spec = json.loads(path.read_text())
        spec['platforms']['windows/amd64']['id'] = 'windows-x64-old-version'
        path.write_text(json.dumps(spec))
        self.checksums()
        with self.assertRaises(ValueError):
            self.verify()

    def test_android_apk_without_model_rejected(self):
        write_apk(self.root / self.android[0], None)
        self.checksums()
        with self.assertRaises(ValueError):
            self.verify()

    def test_macos_zip_without_model_rejected(self):
        if not COREML.is_dir():
            self.skipTest('pinned desktop Core ML package is required')
        write_macos_zip(self.root / self.mac[0], False)
        self.checksums()
        with self.assertRaises(ValueError):
            self.verify()
