"""Audit Rust batches against DetectionRun, then time Rust without hashing or shot detection."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
from unittest.mock import patch

import numpy as np
from benchmark_rust import BIN, ROOT

sys.path.insert(0, str(ROOT / 'vision'))
import neural_analysis as analysis


def reference(video, limit, fp32=False):
    from pretrained import normalize_input
    # Replace only model construction and the downstream consumer. Use the
    # production frame source including shot detection, dedup and tail handling.
    detector = analysis.RallyBallDetector.__new__(analysis.RallyBallDetector)
    with patch.object(analysis, 'RallyBallDetector', return_value=detector):
        run = analysis.DetectionRun(str(video), limit, lambda *_: None)
    cuts, pts, batches = [], [], []
    push = run.monitor.push

    def observe(t, frame):
        before = run.monitor.state.shot_id
        shot = push(t, frame)
        if shot.shot_id != before:
            cuts.append(len(pts))
        pts.append(t)
        return shot

    def collect(source, *_args, **_kwargs):
        for batch in source:
            records = [r for window in batch for r in window]
            indices = [r['frame_index'] for r in records]
            data = np.ascontiguousarray([r['input'][0] for r in records]).reshape(len(batch), 9, 288, 512)
            if fp32:
                data = normalize_input(data.astype(np.float32)).astype('<f4', copy=False)
            batches.append([indices, hashlib.sha256(data).hexdigest()])

    with patch.object(run.monitor, 'push', observe), patch.object(analysis, 'run_batches', collect):
        run.run(None)
    if not batches:
        raise ValueError('no complete windows')
    return cuts, pts, batches


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--video', type=Path, required=True)
    parser.add_argument('--fraction', choices=['1/10', '1/5', '1'], default='1/10')
    parser.add_argument('--fp32', action='store_true', help='compare normalized FP32 batches bit for bit')
    args = parser.parse_args()
    video = args.video.resolve(strict=True)
    duration = float(subprocess.check_output(['ffprobe', '-v', 'error', '-show_entries',
        'format=duration', '-of', 'csv=p=0', str(video)]))
    limit = duration / int(args.fraction.split('/')[-1])
    cuts, pts, expected = reference(video, limit, args.fp32)
    mode = 'fp32' if args.fp32 else 'batch'
    cmd = [BIN, video, str(limit), mode, '16', '4']
    for flags in (['audit'], []):
        row = json.loads(subprocess.check_output(cmd + flags, input=json.dumps(cuts).encode()))
        delta = max(abs(a-b) for a, b in zip(pts, row['pts'], strict=True))
        if delta > 1e-6:
            raise ValueError(f'PTS drift: {delta}')
        for i, (a, b) in enumerate(zip(expected, row['batches'], strict=True)):
            if a[0] != b[0] or (flags and a[1] != b[1]):
                raise ValueError(f'batch {i} differs: {a} vs {b}')
    frames = sum(len(ids) for ids, _ in expected)
    print(json.dumps(dict(mode=mode, normalize_seconds=row['normalize_seconds'],
        decoded=len(pts), cuts=len(cuts), batches=len(expected),
        sampled=frames, tail_windows=len(expected[-1][0])//3, max_pts_us=delta*1e6,
        seconds=row['seconds'], sampled_fps=frames/row['seconds'], batch_seconds=row['batch_seconds'])))


if __name__ == '__main__':
    main()
