"""Paired in-memory shot checks, excluding decode and optional table geometry."""
import argparse
import ctypes as ct
import json
from pathlib import Path
import subprocess
import sys
from time import perf_counter_ns
from unittest.mock import patch

import cv2
import numpy as np

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'vision'))
import shot_boundary as shot


def compare(source, probe):
    monitors = [shot.ShotMonitor(geometry=False) for _ in range(2)]
    buffers = [np.zeros((18, 32), np.uint8) for _ in range(2)]
    addresses = [x.ctypes.data for x in buffers]
    totals = [0, 0]
    candidates = []
    probe_ns = [0, 0]
    for i, (t, frame) in enumerate(source):
        h, w, channels = frame.shape
        if channels != 3 or frame.dtype != np.uint8 or not frame.flags.c_contiguous:
            raise ValueError('packed BGR required')
        ptr = frame.ctypes.data
        dst = i % 2
        previous = monitors[0].previous

        def native(_frame):
            flag = probe(ptr, w, h, addresses[1-dst], addresses[dst])
            if flag < 0:
                raise ValueError('fast path requires width divisible by 64 and height by 36')
            return buffers[dst], bool(i and flag)

        for k in (i % 2, 1-i % 2):
            if k:
                with patch.object(shot, 'thumbnail', native), patch.object(shot, 'is_cut', lambda a,b: b[1]):
                    start = perf_counter_ns()
                    monitors[k].push(t, frame)
                    totals[k] += perf_counter_ns()-start
            else:
                start = perf_counter_ns()
                monitors[k].push(t, frame)
                totals[k] += perf_counter_ns()-start
        a, b = monitors
        # Separate hot-frame microbenchmark, never included in monitor timings.
        for k in (1-i % 2, i % 2):
            start = perf_counter_ns()
            if k:
                fresh = native(frame)
            else:
                thumb = shot.thumbnail(frame)
                flag = shot.is_cut(previous, thumb)
            probe_ns[k] += perf_counter_ns()-start
        if fresh[1] != flag:
            raise ValueError(f'candidate mismatch at {i}')
        if flag:
            candidates.append(i)
        if (not np.array_equal(a.previous[0], b.previous[0]) or flag != b.previous[1]
                or a.state != b.state or a.motion_vetoes != b.motion_vetoes):
            raise ValueError(f'probe or shot mismatch at {i}, PTS {t}')
    a_ns, b_ns = totals
    if not a_ns or not b_ns:
        raise ValueError('empty sample')
    return dict(frames=i+1, candidates=candidates, cuts=monitors[0].cuts,
                probe_ms=[v/1e6 for v in probe_ns], probe_delta_ms=(probe_ns[1]-probe_ns[0])/1e6,
                probe_saved_pct=100*(1-probe_ns[1]/probe_ns[0]),
                vetoes=monitors[0].motion_vetoes, ms=[v/1e6 for v in totals],
                delta_ms=(b_ns-a_ns)/1e6, saved_pct=100*(1-b_ns/a_ns))


def frames(video, limit):
    cap = cv2.VideoCapture(str(video), cv2.CAP_FFMPEG)
    last = -1
    try:
        while True:
            ok, frame = cap.read()
            if not ok:
                if last < limit-1:
                    raise ValueError('premature end of stream')
                return
            t = cap.get(cv2.CAP_PROP_POS_MSEC)/1000
            if not np.isfinite(t) or t <= last:
                raise ValueError('invalid PTS')
            if t > limit:
                return
            last = t
            yield t, frame
    finally:
        cap.release()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--video', required=True, type=Path)
    p.add_argument('--fraction', choices=['1','1/5','1/10'], default='1/10')
    args = p.parse_args()
    lib = ct.CDLL(str(ROOT/'engine/target/release/librallycut_core.dylib'))
    probe = lib.rc_probe
    probe.argtypes = [ct.c_void_p, ct.c_size_t, ct.c_size_t, ct.c_void_p, ct.c_void_p]
    probe.restype = ct.c_int
    from tests.test_shot_boundary import textured, scene
    hall = textured(4)
    synthetic = compare([(0.,hall), (1.5,np.roll(hall,(3,5),axis=(0,1))),
                         (3.,scene(9).repeat(6,0).repeat(6,1))], probe)
    if synthetic['cuts'] != [3.] or synthetic['vetoes'] != 1:
        raise ValueError('motion veto regression')
    duration = float(subprocess.check_output(['ffprobe','-v','error','-show_entries',
        'format=duration','-of','csv=p=0',str(args.video.resolve(strict=True))]))
    print(json.dumps(compare(frames(args.video, duration/int(args.fraction.split('/')[-1])), probe)))


if __name__ == '__main__':
    main()
