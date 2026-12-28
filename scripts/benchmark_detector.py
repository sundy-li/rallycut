"""Warm, synchronous detector benchmark. No project or analysis cache involved."""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import sys
from time import perf_counter

import cv2
import numpy as np

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'vision'))
from pretrained import RallyBallDetector


def sample(video, count):
    cap = cv2.VideoCapture(str(video))
    frames = []
    digest = hashlib.sha256()
    try:
        for _ in range(count):
            ok, frame = cap.read()
            if not ok:
                raise ValueError(f'need {count} readable frames')
            pair = RallyBallDetector.prepare_frame(frame)
            digest.update(pair[0].tobytes())
            frames.append(pair)
    finally:
        cap.release()
    return [frames[i:i+3] for i in range(0, count, 3)], digest.hexdigest()


def measure(mode, batches, repeats, reference):
    coreml = mode == 'coreml'
    device = 'cpu' if mode == 'cpu' else 'mps'
    loading = perf_counter()
    detector = RallyBallDetector(runtime='coreml' if coreml else 'torch', device=device)
    try:
        if detector.device != ('coreml' if coreml else device):
            raise RuntimeError(f'{mode} unavailable; got {detector.device}')
        if mode == 'mps-layout':
            import torch
            detector.model.to(memory_format=torch.channels_last)
            prepare = detector.prepare_batch
            detector.prepare_batch = lambda w: prepare(w).contiguous(memory_format=torch.channels_last)
        start = perf_counter()
        load_ms = (start - loading) * 1000
        detector.predict_heatmaps(batches[0])
        first_ms = (perf_counter() - start) * 1000
        for _ in range(2):
            detector.predict_heatmaps(batches[0])
        times, points = [], []
        for run in range(repeats):
            for batch in batches:
                start = perf_counter()
                maps = detector.predict_heatmaps(batch)
                times.append(perf_counter() - start)
                if run == 0:
                    points.extend(frame for window in detector.postprocess(batch, maps) for frame in window)
        frames = len(batches) * len(batches[0]) * 3
        if len(points) != frames:
            raise RuntimeError('frame coverage changed')
        row = dict(mode=mode, backend=type(detector.backend).__name__ if coreml else detector.device,
                   precision=detector.precision, weights=detector.sha256,
                   init_ms=round(load_ms, 2), first_batch_ms=round(first_ms, 2),
                   fps=round(frames * repeats / sum(times), 2),
                   batch_ms_p50_p95=np.round(np.percentile(times, [50, 95])*1000, 2).tolist(),
                   raw_points=sum(map(len, points)))
        if reference is not None:
            row['count_changed_frames'] = sum(len(a) != len(b) for a, b in zip(reference, points))
            row['changed_frames'] = sum(a != b for a, b in zip(reference, points))
            # Only unambiguous one-to-one matches; don't match by confidence rank.
            shifts = []
            transforms = (pair[1] for batch in batches for window in batch for pair in window)
            for a, b, transform in zip(reference, points, transforms):
                if len(a) == len(b) == 1:
                    width, height = transform[-2:]
                    shifts.append(np.hypot((a[0][0]-b[0][0])*width, (a[0][1]-b[0][1])*height))
            row['single_point_frames'] = len(shifts)
            row['max_shift_px'] = float(max(shifts)) if shifts else None
        return row, points
    finally:
        if hasattr(detector.backend, 'close'):
            detector.backend.close()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--video', type=Path, default=ROOT / 'site/public/media/rallycut-demo.mp4')
    p.add_argument('--modes', nargs='+', choices=['cpu', 'mps', 'mps-layout', 'coreml'], default=['mps', 'mps-layout', 'coreml'])
    p.add_argument('--batches', type=int, default=10)
    p.add_argument('--repeats', type=int, default=3)
    args = p.parse_args()
    if not 1 <= args.batches <= 64 or args.repeats < 1:
        p.error('expected 1-64 batches and positive repeats')
    windows, digest = sample(args.video, args.batches * 12)
    batches = [windows[i:i+4] for i in range(0, len(windows), 4)]
    rows, reference = [], None
    for mode in args.modes:
        row, points = measure(mode, batches, args.repeats, reference)
        rows.append(row)
        if reference is None:
            reference = points
    print(json.dumps(dict(platform=platform.platform(), input_sha256=digest, frames=len(windows)*3,
                          batch_size=4, repeats=args.repeats, reference=args.modes[0], results=rows), indent=2))


if __name__ == '__main__':
    main()
