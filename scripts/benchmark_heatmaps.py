"""Compare decode-to-heatmap paths with identical replayed shot boundaries."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
from types import SimpleNamespace
from unittest.mock import patch

import numpy as np
from benchmark_batches import BIN, analysis, reference
from backends import locate_artifact
from coreml_model import sidecar_ok
from coreml_process import ProcessCoreMLBackend


def python_path(video, limit, cuts, audit):
    run = analysis.DetectionRun(str(video), limit, lambda *_: None)
    if not isinstance(run.detector.backend, ProcessCoreMLBackend):
        raise RuntimeError('expected Core ML child process')
    ids, hashes, times = [], [], []
    cut_set = set(cuts)
    shot = SimpleNamespace(shot_id=0)

    def replay(t, frame):
        nonlocal shot
        if len(times) in cut_set:
            shot = SimpleNamespace(shot_id=shot.shot_id + 1)
        times.append(t)
        return shot

    run.monitor.push = replay
    pipeline = analysis.run_batches

    def collect(batch, maps):
        ids.append([record['frame_index'] for window in batch for record in window])
        if audit:
            if not np.isfinite(maps).all():
                raise ValueError('non-finite Python heatmap')
            hashes.append(hashlib.sha256(maps).hexdigest())

    def measure(source, forward, consume, pipelined):
        return pipeline(source, forward, collect, pipelined=pipelined)

    with patch.object(analysis, 'run_batches', measure):
        metrics = run.run(None)
    return metrics['wall_seconds'], times, ids, hashes


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--video', type=Path, required=True)
    p.add_argument('--fraction', choices=['1/10','1/5','1'], default='1/10')
    args = p.parse_args()
    package = locate_artifact('coreml')
    if not package or not sidecar_ok(package):
        p.error('verified local Core ML package required')
    os.environ.update(RC_BENCH_PACKAGE=str(package.resolve()), RALLYCUT_RUNTIME='coreml',
                      RALLYCUT_COREML_INPROCESS='0')
    video = args.video.resolve(strict=True)
    duration = float(subprocess.check_output(['ffprobe','-v','error','-show_entries',
        'format=duration','-of','csv=p=0',str(video)]))
    limit = duration / int(args.fraction.split('/')[-1])
    cuts, pts, batches = reference(video, limit)
    expected = [ids for ids, _ in batches]
    frames = sum(map(len, expected))
    modes = ['python','serial','parallel']
    results = {m: [] for m in modes}
    for audit, order in [(True,modes), (False,modes), (False,modes[::-1])]:
        for mode in order:
            if mode == 'python':
                seconds, times, ids, hashes = python_path(video,limit,cuts,audit)
                if audit:
                    baseline = hashes
            else:
                cmd = [BIN,video,str(limit),mode,'16','4'] + (['audit'] if audit else [])
                r = json.loads(subprocess.check_output(cmd,input=json.dumps(cuts).encode()))
                seconds, times, hashes = r['seconds'], r['pts'], r['hashes']
                ids = [indices for indices, _ in r['batches']]
            if ids != expected or max(abs(a-b) for a,b in zip(pts,times,strict=True)) > 1e-6:
                raise ValueError(f'{mode}: frame coverage or timestamps changed')
            if audit:
                if hashes != baseline or len(hashes) != len(ids):
                    raise ValueError(f'{mode}: heatmap mismatch')
            else:
                results[mode].append(seconds)
            print(mode, 'audit OK' if audit else round(seconds,4), flush=True)
    wall = {k:sum(v)/len(v) for k,v in results.items()}
    fps = {k:frames/t for k,t in wall.items()}
    changes = {a+'->'+b:dict(delta_seconds=wall[b]-wall[a], saved_pct=100*(1-wall[b]/wall[a]),
                           delta_fps=fps[b]-fps[a], gain_pct=100*(fps[b]/fps[a]-1))
               for a,b in [('python','serial'),('serial','parallel'),('python','parallel')]}
    print(json.dumps(dict(frames=frames,batches=len(expected),cuts=len(cuts),seconds=wall,fps=fps,changes=changes)))


if __name__ == '__main__':
    main()
