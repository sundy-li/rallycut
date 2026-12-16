"""Experimental sparse full-resolution probes; Rust owns cut decisions."""
import json
import math
import os
import subprocess
from bisect import bisect_right

import cv2
import numpy as np
from shot_boundary import ShotMonitor, ShotSnapshot


def detect(binary, package, path, duration):
    cv2.setNumThreads(1)
    monitor = ShotMonitor(geometry=True)
    indices, snapshots, cuts = [], [], []
    with subprocess.Popen([binary, path, str(duration), 'geometry', '16', '4'],
                          env={**os.environ, 'RC_BENCH_PACKAGE': str(package.resolve())},
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as child:
        try:
            while True:
                line = child.stdout.readline()
                if not line:
                    raise RuntimeError(f'native stream closed: {child.wait()}')
                header = json.loads(line)
                if isinstance(header, dict):
                    if child.wait(timeout=10):
                        raise RuntimeError('native detection failed')
                    break
                i, t, cut, w, h = header
                if not (0 < w <= 8192 and 0 < h <= 8192 and math.isfinite(t)):
                    raise ValueError('invalid geometry header')
                frame = np.frombuffer(child.stdout.read(w*h*3), np.uint8).reshape(h,w,3)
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
                child.stdin.write(f'{max(due, math.nextafter(t, math.inf))}\n'.encode())
                child.stdin.flush()
        finally:
            if child.poll() is None:
                child.kill()
                child.wait()
    if not indices or indices[0] != 0 or cuts != header['cuts']:
        raise ValueError('geometry/cut coverage changed')
    monitor.motion_vetoes = header['vetoes']
    ids = [i for batch,_ in header['batches'] for i in batch]
    shots = [snapshots[bisect_right(indices,i)-1] for i in ids]
    return header, shots, monitor
