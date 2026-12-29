"""Portable skill package, launcher contract, atomic output and CLI tests."""
import contextlib
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock
import zipfile

REPO = Path(__file__).resolve().parents[2]
MODEL = 'rallyball-s1617'
CORE_ML_WEIGHTS_SHA256 = 'c4a08f8a71917e45a66dd71c728403b9a858486779fca4ba8ff537606fd9e8d9'


def load_module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


builder = load_module('build_skill', REPO / 'scripts/build_skill.py')
launcher = load_module('skill_launcher', REPO / 'skills/rallycut/scripts/rallycut.py')


def write_package(root):
    package = root / 'models' / 'rallyball-s1617.mlpackage'
    for relative in (
        'Manifest.json',
        'Data/com.apple.CoreML/model.mlmodel',
        'Data/com.apple.CoreML/weights/weight.bin',
    ):
        path = package / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b'unit')
    return package


class LauncherOutputTests(unittest.TestCase):
    def test_model_ready_accepts_verified_mlpackage_layout(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            package = write_package(root)
            self.assertTrue(launcher.model_ready(package))
            (package / 'Data/com.apple.CoreML/weights/weight.bin').unlink()
            self.assertFalse(launcher.model_ready(package))
            self.assertFalse(launcher.model_ready(root / 'missing.onnx'))

    def test_atomic_writer_never_clobbers_and_cleans_partial_file(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'segments.json'
            output = {'kind': 'rallycut.segments', 'segments': [], 'origin': 'unit-only', 'review_required': True}
            with contextlib.redirect_stdout(io.StringIO()):
                launcher.publish(path, output)
            original = path.read_bytes()
            with self.assertRaises(FileExistsError), contextlib.redirect_stdout(io.StringIO()):
                launcher.publish(path, output)
            self.assertEqual(path.read_bytes(), original)
            broken = {'segments': [], 'origin': 'unit-only', 'bad': float('nan')}
            with self.assertRaises(ValueError), contextlib.redirect_stdout(io.StringIO()):
                launcher.publish(Path(directory) / 'broken.json', broken)
            self.assertEqual(sorted(p.name for p in Path(directory).iterdir()), ['segments.json'])
            with self.assertRaises(ValueError):
                launcher.output_path(str(path), [str(path)])

    def test_analyze_rejects_removed_python_options_before_reading_input(self):
        help_text = subprocess.run(
            [sys.executable, str(REPO / 'skills/rallycut/scripts/rallycut.py'), 'analyze', '--help'],
            capture_output=True, text=True,
        ).stdout
        for option in ('--precision', '--batch-size', '--no-pipeline', '--table-mode'):
            self.assertIn(option, help_text)


class PortableSkillTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temp = tempfile.TemporaryDirectory(prefix='rallycut-skill-test-')
        cls.root = Path(cls.temp.name)
        folder, archive, _ = builder.build(cls.root / 'build')
        cls.archive = archive
        cls.installed = cls.root / 'another agent' / 'installed skill'
        shutil.copytree(folder, cls.installed)
        cls.launcher = cls.installed / 'scripts/rallycut.py'
        cls.env = os.environ.copy()
        cls.env['RALLYCUT_SKILL_HOME'] = str(cls.root / 'cache')
        cls.env['RALLYCUT_MODEL_PATH'] = str(cls.root / 'missing.mlpackage')

    @classmethod
    def tearDownClass(cls):
        cls.temp.cleanup()

    def invoke(self, *args, env=None):
        return subprocess.run(
            [sys.executable, str(self.launcher), *args], cwd=self.root,
            env=env or self.env, capture_output=True, text=True, timeout=60,
        )

    def test_archive_self_contained_and_no_weights_or_media(self):
        with zipfile.ZipFile(self.archive) as archive:
            names = archive.namelist()
            for script in ('coreml_model.py', 'pretrained.py', 'rallyball_net.py', 'backends.py', 'download_model.py'):
                self.assertTrue(any(n.endswith(f'assets/runtime/{script}') for n in names), script)
            self.assertFalse(any(n.endswith('assets/runtime/headless.py') for n in names))
            self.assertFalse(any(Path(n).suffix in ('.pth', '.pt', '.mp4', '.onnx', '.pyc') for n in names))
            tools = [item for item in archive.infolist() if '/assets/bin/' in item.filename]
            self.assertEqual({Path(item.filename).parent.name for item in tools}, set(builder.TOOL_PLATFORMS))
            # Source-only sanity bound outside the CLI / engine binaries.
            self.assertLess(sum(item.file_size for item in archive.infolist() if item not in tools), 300000)
            self.assertTrue(all(item.external_attr >> 16 & 0o111 for item in tools), 'tools must stay executable')
        manifest = json.loads((self.installed / 'assets/runtime/runtime-manifest.json').read_text())
        self.assertEqual(manifest['model'], MODEL)
        self.assertEqual(manifest['weights_sha256'], CORE_ML_WEIGHTS_SHA256)
        self.assertTrue(any(relative.endswith('bin/darwin-arm64/rallycut-engine') for relative in manifest['tools']))
        self.assertIn('darwin-arm64', manifest['engine_libraries'])
        self.assertFalse((self.installed / 'go.mod').exists())
        self.assertFalse((self.installed / 'frontend').exists())

    def test_no_implicit_install_and_tamper_fails_before_execution(self):
        env = self.env.copy()
        env.pop('RALLYCUT_SKILL_PYTHON', None)
        run = self.invoke('doctor', env=env)
        self.assertEqual(run.returncode, 1, run.stderr)
        self.assertTrue(json.loads(run.stdout)['setup_required'])
        self.assertFalse((self.root / 'cache').exists(), 'doctor must not create caches or install')
        target = self.installed / 'assets/runtime/coreml_model.py'
        data = target.read_bytes()
        try:
            target.write_bytes(data + b'\n# unit tamper\n')
            run = self.invoke('doctor')
            self.assertNotEqual(run.returncode, 0)
            self.assertIn('checksum mismatch', run.stderr)
        finally:
            target.write_bytes(data)

    @unittest.skipUnless(shutil.which('ffmpeg') and shutil.which('ffprobe'), 'FFmpeg required')
    def test_from_project_without_torch_or_weights_and_source_verification(self):
        video = self.root / '视频 with spaces.mp4'
        subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'lavfi', '-i', 'color=c=blue:s=320x180:r=30:d=1',
                        '-an', '-c:v', 'libx264', str(video)], check=True)
        source = launcher.probe(video)
        summary = {'method': MODEL, 'weights_sha256': CORE_ML_WEIGHTS_SHA256,
                   'warnings': ['unit-only fixture, not recognition']}
        project = self.root / '20261024-152433-rallycut.json'
        project.write_text(json.dumps({
            'schema_version': 1, 'video': source, 'model': MODEL, 'manual_timeline': True,
            'analysis': summary, 'tracks': [{'id': 'unit-track', 'points': []}],
            'rallies': [{'id': 'unit-only-1', 'start': .1, 'end': .8, 'confidence': .5,
                         'score': 20, 'selected': True, 'edited': False, 'evidence': 'visual'}],
        }))
        output = self.root / '片段.json'
        env = self.env.copy()
        env.pop('RALLYCUT_SKILL_PYTHON', None)
        run = self.invoke('from-project', '--project', str(project), '--output', str(output), env=env)
        self.assertEqual(run.returncode, 0, run.stderr)
        document = json.loads(output.read_text())
        self.assertEqual(document['origin'], 'saved_project_timeline')
        self.assertTrue(document['summary']['manual_timeline'])
        self.assertEqual(len(document['segments']), 1)
        self.assertEqual(document['segments'][0]['start'], .1)
        self.assertEqual(document['segments'][0]['end'], .8)
        self.assertTrue(document['segments'][0]['review_required'])
        self.assertEqual(document['source']['fingerprint'], hashlib.sha256(video.read_bytes()).hexdigest())
        self.assertEqual(json.loads(run.stdout)['status'], 'completed')
        run = self.invoke('from-project', '--project', str(project), '--output', str(output))
        self.assertNotEqual(run.returncode, 0)
        self.assertIn('already exists', run.stderr)
        broken = json.loads(project.read_text())
        broken['video']['fingerprint'] = 'changed'
        project.write_text(json.dumps(broken))
        missing = self.root / 'must-not-exist.json'
        run = self.invoke('from-project', '--project', str(project), '--output', str(missing))
        self.assertNotEqual(run.returncode, 0)
        self.assertIn('fingerprint mismatch', run.stderr)
        self.assertFalse(missing.exists())
        run = self.invoke('analyze', '--input', str(video), '--output', str(missing), env=env)
        self.assertNotEqual(run.returncode, 0)
        self.assertIn('Rust model not prepared', run.stderr)
        self.assertFalse(missing.exists())
        self.assertEqual(run.stdout, '')

    @unittest.skipUnless(shutil.which('ffmpeg') and shutil.which('ffprobe'), 'FFmpeg required')
    def test_plan_and_export_need_no_python_runtime_and_never_overwrite(self):
        video = self.root / '练习 场.mp4'
        subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc=s=320x180:r=30:d=6',
                        '-f', 'lavfi', '-i', 'sine=d=6', '-shortest', '-c:v', 'libx264', '-c:a', 'aac',
                        str(video)], check=True)
        source = launcher.probe(video)
        rallies = [
            {'id': 'visual-00001', 'start': 1, 'end': 2, 'confidence': .5, 'score': 20, 'selected': True},
            {'id': 'visual-00002', 'start': 3.5, 'end': 5, 'confidence': .5, 'score': 60, 'selected': True},
        ]
        segments = self.root / 'agent-segments.json'
        segments.write_text(json.dumps({
            'schema_version': 1, 'kind': 'rallycut.segments', 'source': source,
            'model': MODEL, 'segments': rallies,
        }))
        env = self.env.copy()
        env.pop('RALLYCUT_SKILL_PYTHON', None)
        run = self.invoke('plan', '--input', str(segments), '--max-rallies', '1', '--pre-roll', '0.5', '--post-roll', '0.5', env=env)
        self.assertEqual(run.returncode, 0, run.stderr)
        plan = json.loads(run.stdout)
        self.assertEqual(plan['kind'], 'rallycut.export_plan')
        self.assertEqual([(s['start'], s['end'], s['rallies']) for s in plan['spans']], [(3.0, 5.5, [2])])
        output = self.root / 'highlights 1.mp4'
        run = self.invoke('export', '--input', str(segments), '--max-rallies', '1', '--pre-roll', '0.5', '--post-roll', '0.5',
                          '--encoder', 'software', '--output', str(output), env=env)
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(json.loads(run.stdout.splitlines()[-1])['status'], 'completed')
        self.assertAlmostEqual(launcher.probe(output)['duration'], 2.5, delta=.35)
        run = self.invoke('export', '--input', str(segments), '--output', str(output), env=env)
        self.assertNotEqual(run.returncode, 0)
        self.assertIn('已存在', run.stderr)
        run = self.invoke('export', '--input', str(segments), '--output', str(video), env=env)
        self.assertNotEqual(run.returncode, 0)
        self.assertEqual(source['fingerprint'], hashlib.sha256(video.read_bytes()).hexdigest(), 'source must be untouched')
        run = self.invoke('brief', '--input', str(segments), env=env)
        self.assertEqual(json.loads(run.stdout)['kind'], 'rallycut.project_brief')

    def test_tampered_cli_is_refused(self):
        manifest = json.loads((self.installed / 'assets/runtime/runtime-manifest.json').read_text())
        relative = next(iter(manifest['tools']))
        target = self.installed / 'assets' / relative
        data = target.read_bytes()
        try:
            for path in (self.installed / 'assets/bin').rglob('rallycut-cli*'):
                path.write_bytes(path.read_bytes() + b'tamper')
            run = self.invoke('plan', '--input', 'unused.json')
            self.assertNotEqual(run.returncode, 0)
            self.assertIn('checksum mismatch', run.stderr)
        finally:
            for path in (self.installed / 'assets/bin').rglob('rallycut-cli*'):
                path.write_bytes(path.read_bytes()[:-len(b'tamper')])
        self.assertEqual(target.read_bytes(), data)

    def test_removed_inference_options_fail_before_reading_input(self):
        help_text = self.invoke('analyze', '--help').stdout
        for option in ('--precision', '--batch-size', '--no-pipeline', '--table-mode'):
            self.assertIn(option, help_text)
        output = self.root / 'invalid-inference.json'
        for options in (['--table-mode', 'required'], ['--batch-size', '0'],
                        ['--precision', 'fp16'], ['--device', 'cpu'], ['--no-pipeline']):
            with self.subTest(options=options):
                run = self.invoke('analyze', '--input', 'missing.mp4', '--output', str(output), *options)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn('removed with the Python analysis path', run.stderr)
                self.assertFalse(output.exists())
                self.assertNotIn('No such file', run.stderr)

    def test_invalid_timeout_publishes_no_result(self):
        output = self.root / 'bad.json'
        run = self.invoke('analyze', '--input', str(self.root / 'missing.mp4'), '--output', str(output), '--timeout', 'nan')
        self.assertNotEqual(run.returncode, 0)
        self.assertIn('timeout', run.stderr)
        self.assertFalse(output.exists())


if __name__ == '__main__':
    unittest.main()
