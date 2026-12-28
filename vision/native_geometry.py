"""Desktop native streams: Rust owns decode, shot decisions and ordered windows."""
import json
import math
import os
import subprocess
from bisect import bisect_right

import cv2
import numpy as np
from shot_boundary import ShotMonitor, ShotSnapshot


def detect(binary, package, path, duration, on_record=None, monitor=None, detector=None, impacts=(), net_region=None):
    cv2.setNumThreads(1)
    monitor = monitor or ShotMonitor(geometry=True)
    mode = 'portable' if detector else ('stream' if on_record else 'geometry')
    env = os.environ.copy()
    if package:
        env['RC_BENCH_PACKAGE'] = str(package.resolve())
    transform = None
    delivered = []
    tail = None
    indices, snapshots, cuts = [], [], []
    with subprocess.Popen([binary, path, str(duration), mode, '16', '4'],
                          env=env, creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0),
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as child:
        try:
            while True:
                line = child.stdout.readline()
                if not line:
                    raise RuntimeError(f'native stream closed: {child.wait()}')
                header = json.loads(line)
                if isinstance(header, dict) and 'inputs' in header:
                    frames = header['inputs']
                    n = len(frames)
                    if not detector or transform is None or n not in (3, 6, 9, 12):
                        raise ValueError('invalid native input batch')
                    payload = child.stdout.read(n*3*288*512)
                    tensors = np.frombuffer(payload, np.uint8).reshape(n//3,3,3,288,512)
                    windows = [[(frame, transform) for frame in window] for window in tensors]
                    rows = [row for window in detector.predict(windows) for row in window]
                    header = {'frames':frames, 'points':rows}
                if isinstance(header, dict) and 'frames' in header:
                    done = [None]*len(header['frames']) if detector else header['tracks']
                    for (i,t), row, tracks in zip(header['frames'], header['points'], done, strict=True):
                        pos = bisect_right(indices, i)-1
                        if pos < 0 or not math.isfinite(t) or (delivered and t <= delivered[-1][1]):
                            raise ValueError('invalid native frame sequence')
                        delivered.append((i,t))
                        on_record({'frame_index':i, 'shot':snapshots[pos], 't':t, 'tracks':tracks}, [tuple(p) for p in row])
                    continue
                if isinstance(header, dict) and 'request_impacts' in header:
                    child.stdin.write((json.dumps(impacts,allow_nan=False)+'\n').encode())
                    child.stdin.flush()
                    continue
                if isinstance(header, dict) and 'analysis' in header:
                    tail = header['analysis']
                    continue
                if isinstance(header, dict):
                    if child.wait(timeout=10):
                        raise RuntimeError('native detection failed')
                    break
                i, t, cut, w, h = header
                if not (0 < w <= 8192 and 0 < h <= 8192 and math.isfinite(t)):
                    raise ValueError('invalid geometry header')
                frame = np.frombuffer(child.stdout.read(w*h*3), np.uint8).reshape(h,w,3)
                if detector and transform is None:
                    _, transform = detector.prepare_frame(frame)
                if cut:
                    cuts.append(i)
                    monitor.cuts.append(t)
                    monitor.last_cut = t
                    monitor.state = ShotSnapshot(len(cuts), t)
                    monitor.events.append((t, monitor.state))
                    monitor._restart_probe(t)
                # Sparse samples must never be compared as adjacent frames.
                monitor.previous = None
                state = monitor.push(t, frame)
                indices.append(i)
                snapshots.append(state)
                # A new table needs the next real frame to establish its anchor.
                due = monitor.next_drift if state.bounds else monitor.next_probe
                reply = max(due, math.nextafter(t, math.inf))
                if mode == 'stream':
                    from neural_analysis import normalized
                    net = net_region if net_region is not None and not state.shot_id else state.net
                    reply = [reply,dict(shot=state.shot_id,start=state.shot_start,method=state.method,
                                        bounds=normalized(state.bounds),net=net)]
                child.stdin.write((json.dumps(reply,allow_nan=False)+'\n').encode())
                child.stdin.flush()
        finally:
            if child.poll() is None:
                child.kill()
                child.wait()
    if not indices or indices[0] != 0 or cuts != header['cuts']:
        raise ValueError('geometry/cut coverage changed')
    monitor.motion_vetoes = header['vetoes']
    ids = [i for batch,_ in header['batches'] for i in batch]
    if not ids or header['pts'][-1] < duration-max(1.,duration*.002):
        raise ValueError('incomplete native analysis')
    if on_record and delivered != [(i,header['pts'][i]) for i in ids]:
        raise ValueError('incomplete native stream')
    shots = [snapshots[bisect_right(indices,i)-1] for i in ids]
    if mode == 'stream':
        if tail is None:
            raise ValueError('missing native track closure')
        if tail['sampled_frames'] != len(delivered):
            raise ValueError('incomplete native session')
        header['analysis'] = tail
    return header, shots, monitor


class NativeRun:
    """Desktop-only engine. The skill does not depend on a desktop binary."""
    def __init__(self, binary, path, duration, progress):
        import platform
        from pathlib import Path
        from types import SimpleNamespace
        import time
        from backends import locate_artifact
        from coreml_model import sidecar_ok
        from pretrained import WEIGHTS_SHA256
        from pretrained import RallyBallDetector
        self.started = time.monotonic()
        self.binary = Path(binary)
        if not self.binary.is_absolute() or not self.binary.is_file():
            raise ValueError('RALLYCUT_NATIVE_ENGINE must be an absolute path to the local engine')
        self.package = None
        if (platform.system() == 'Darwin' and platform.machine() == 'arm64' and
                os.getenv('RALLYCUT_RUNTIME','auto').lower() in ('auto','coreml')):
            self.package = locate_artifact('coreml')
        if self.package and sidecar_ok(self.package):
            self.detector = SimpleNamespace(device='coreml', precision='fp16', sha256=WEIGHTS_SHA256)
        else:
            self.package = None
            self.detector = RallyBallDetector()
        self.path, self.duration = path, duration
        self.monitor = ShotMonitor(geometry=True)
        self.calibration = self.calibration_error = None
        self.decode_state = {'decode_format':'rust-ffmpeg-bgr24'}
        progress(0, f'Rust / {self.detector.device} 视频分析')

    def run(self, on_record, impacts=(), net_region=None):
        from performance import ProcessingRate
        self.rates = ProcessingRate()

        def consume(record, raw):
            self.rates.add()
            on_record(record, raw)

        try:
            result, _, _ = detect(self.binary, self.package, self.path, self.duration, consume, self.monitor,
                                  None if self.package else self.detector, impacts, net_region)
        finally:
            close = getattr(getattr(self.detector, 'backend', None), 'close', None)
            if close:
                close()
        self.analysis = result.get('analysis')
        self.decoded = len(result['pts'])
        self.duplicates = result['duplicates']
        self.unique = self.decoded-self.duplicates
        return {'wall_seconds':result['seconds'], 'forward_seconds':result['forward_seconds']}
