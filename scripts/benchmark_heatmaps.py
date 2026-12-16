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


def python_path(video, limit, cuts, audit, points=None, autonomous=False):
    run = analysis.DetectionRun(str(video), limit, lambda *_: None, table_mode='off' if autonomous else 'optional')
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

    original = run.monitor.push
    def observe(t, frame):
        times.append(t)
        return original(t, frame)
    run.monitor.push = observe if autonomous else replay
    pipeline = analysis.run_batches

    def collect(batch, maps):
        ids.append([record['frame_index'] for window in batch for record in window])
        if points is not None:
            windows = [[record['input'] for record in window] for window in batch]
            for window in run.detector.postprocess(windows, maps):
                points.extend(window)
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
    group = p.add_mutually_exclusive_group()
    group.add_argument('--autonomous', action='store_true', help='compare live cut detection with replayed cuts')
    group.add_argument('--points', action='store_true', help='compare Python detections, Rust heatmaps and Rust detections')
    group.add_argument('--python-peak-cost', action='store_true',
                   help='compare Python pipeline with and without production postprocessing')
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
    if args.python_peak_cost:
        elapsed = [[], []]
        digests = []
        for enabled in (False, True, True, False):
            points = [] if enabled else None
            seconds, times, ids, _ = python_path(video, limit, cuts, False, points)
            if ids != expected or max(abs(a-b) for a,b in zip(pts,times,strict=True)) > 1e-6:
                raise ValueError('Python frame coverage changed')
            elapsed[enabled].append(seconds)
            if enabled:
                if len(points) != frames or not all(np.isfinite(row).all() for row in points):
                    raise ValueError('invalid detection coverage')
                count = sum(map(len, points))
                digests.append(hashlib.sha256(json.dumps(points).encode()).hexdigest())
        if digests[0] != digests[1]:
            raise ValueError('non-repeatable detections')
        a, b = (sum(pair)/2 for pair in elapsed)
        print(json.dumps(dict(frames=frames, points=count, digest=digests[0], seconds=elapsed,
                              delta_seconds=b-a, cost_pct=100*(b/a-1), fps=[frames/a,frames/b])))
        return
    modes = ['python','parallel','points'] if args.points else ['python','serial','parallel']
    if args.autonomous:
        modes = ['python', 'points', 'autonomous']
    results = {m: [] for m in modes}
    for audit, order in [(True,modes), (False,modes), (False,modes[::-1])]:
        for mode in order:
            if mode == 'python':
                points = [] if args.points or args.autonomous else None
                seconds, times, ids, hashes = python_path(video,limit,cuts,audit,points,args.autonomous)
                if audit:
                    baseline = hashes
            else:
                cmd = [BIN,video,str(limit),mode,'16','4'] + (['audit'] if audit else [])
                r = json.loads(subprocess.check_output(cmd,input=b'' if mode == 'autonomous' else json.dumps(cuts).encode()))
                if mode == 'autonomous' and r['cuts'] != cuts:
                    raise ValueError(f"native cuts {r['cuts']} != reference {cuts}")
                seconds, times, hashes = r['seconds'], r['pts'], r['hashes']
                ids = [indices for indices, _ in r['batches']]
                points = r['points'] if mode in ('points', 'autonomous') else None
            if points is not None:
                if len(points) != frames:
                    raise ValueError('lost detection frames')
                if mode == 'python' and audit:
                    reference_points = points
                    print('ordered detections:', sum(map(len, points)), flush=True)
                for i, (a, b) in enumerate(zip(reference_points, points, strict=True)):
                    if a or b:
                        np.testing.assert_allclose(a, b, atol=1e-12, rtol=0, equal_nan=False,
                                                   err_msg=f'{mode}: sampled frame {i}')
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
               for a,b in [(modes[0],modes[1]),(modes[1],modes[2]),(modes[0],modes[2])] if not (args.points or args.autonomous) or b == modes[-1]}
    print(json.dumps(dict(frames=frames,batches=len(expected),cuts=len(cuts),seconds=wall,fps=fps,changes=changes)))


if __name__ == '__main__':
    main()
