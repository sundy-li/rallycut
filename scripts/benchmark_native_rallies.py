"""Fresh Rust L0 vs verified Core ML L0. Geometry/audio are reference inputs, not native results."""
import argparse
import json
import os
import subprocess
from time import perf_counter

import numpy as np
from eval_labels import Dataset, baseline_path, detection_cache, gate, score_labels, totals
from benchmark_rust import BIN
from backends import locate_artifact
from coreml_model import sidecar_ok


def check(data, video, package, geometry):
    found = data.valid_cache(video, 'coreml')
    if not found:
        raise ValueError('no verified Core ML L0')
    doc = detection_cache.load(found[0]/'l0.json.gz')
    reason = detection_cache.stale_reason(doc)
    if reason or doc['key']['device'] != 'coreml':
        raise ValueError(reason or 'wrong device')
    if geometry:
        from native_geometry import detect
        native, snapshots, monitor = detect(BIN, package, video['path'], doc['duration'])
    else:
        native = json.loads(subprocess.check_output(
            [BIN, video['path'], str(doc['duration']), 'autonomous', '16', '4'],
            env={**os.environ, 'RC_BENCH_PACKAGE': str(package.resolve())}, timeout=1800))
    indices = [i for ids, _ in native['batches'] for i in ids]
    pts = native['pts']
    times = [pts[i] for i in indices]
    cuts = [pts[i] for i in native['cuts']]
    frames = doc['frames']
    np.testing.assert_allclose(cuts, doc['final']['cuts'], rtol=0, atol=1e-6)
    np.testing.assert_allclose(times, frames['t'], rtol=0, atol=1e-6)
    if native['vetoes'] != doc['final']['motion_vetoes']:
        raise ValueError(f"motion vetoes {native['vetoes']} vs {doc['final']['motion_vetoes']}")
    expected = frames['raw']
    points = native['points']
    for i, (a,b) in enumerate(zip(expected, points, strict=True)):
        if a or b:
            np.testing.assert_allclose(a, b, rtol=0, atol=1e-12, equal_nan=False,
                                       err_msg=f'raw points at sample {i}')
    before = detection_cache.replay(doc)
    # Keep reference shot/geometry snapshots, audio and canonical PTS after
    # independent coverage checks. Never publish this hybrid as an L0 cache.
    hybrid = {**doc, 'frames': {**frames, 'raw': points}}
    start = perf_counter()
    if geometry:
        from neural_analysis import TrackingStage
        stage = TrackingStage(doc['duration'], doc['impacts'])
        for t, shot, row in zip(times, snapshots, points, strict=True):
            stage.observe(t, shot, [tuple(p) for p in row])
        rallies, tracks = stage.finish(monitor.state, monitor.cuts)
        after = dict(rallies=rallies, tracks=tracks, summary=dict(
            rally_events=stage.validity.events, table_segments=monitor.segments(doc['duration']),
            camera_cuts=len(cuts), track_count=len(tracks)))
    else:
        after = detection_cache.replay(hybrid)
    elapsed = perf_counter()-start
    for key in ('tracks', 'rallies', 'summary'):
        if before[key] != after[key]:
            raise ValueError(f'{key} changed')
    score = score_labels(video['doc'], sorted(after['rallies'], key=lambda r:r['start']))
    print(json.dumps(dict(video=video['id'], frames=len(indices), cuts=len(cuts), vetoes=native['vetoes'],
                          points=sum(map(len,points)), tracks=len(after['tracks']), rallies=len(after['rallies']),
                          native_seconds=native['seconds'], replay_seconds=elapsed,
                          metrics=[score[k] for k in ('tp','fp','fn','f1')])), flush=True)
    return {'score':score}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--labels', default=os.getenv('RALLYCUT_LABELS_DIR'))
    p.add_argument('--video', action='append')
    p.add_argument('--compare', default='v17')
    p.add_argument('--geometry', action='store_true')
    args = p.parse_args()
    if not args.labels:
        p.error('set RALLYCUT_LABELS_DIR')
    package = locate_artifact('coreml')
    if not package or not sidecar_ok(package):
        p.error('verified local package required')
    data = Dataset(args.labels)
    baseline = json.loads(baseline_path(data,args.compare).read_text())
    report = {'videos':{}}
    failures = []
    for video in data.videos(args.video):
        vid = video['id']
        try:
            if vid not in baseline['videos']:
                raise ValueError('absent from baseline')
            report['videos'][vid] = check(data, video, package, args.geometry)
        except (AssertionError, ValueError, subprocess.SubprocessError) as exc:
            failures.append(f'{vid}: {str(exc)[:400]}')
            print(failures[-1], flush=True)
    failures.extend(gate(report, baseline, 0.0))
    if failures or not report['videos']:
        raise SystemExit('Native gate incomplete or failed: '+ '; '.join(failures))
    print('Verified hybrid replay TP/FP/FN/F1:', totals(report['videos'].values()))


if __name__ == '__main__':
    main()
