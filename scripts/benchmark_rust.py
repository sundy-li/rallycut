"""Compare decoder paths on a local, single-video-stream source (POSIX)."""
import argparse
import hashlib
import json
from pathlib import Path
import resource
import subprocess
import time

import cv2

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / 'engine/target/release/rallycut-decode-bench'


def opencv(video, limit, audit):
    pts, hashes = [], []
    start = time.perf_counter()
    cap = cv2.VideoCapture(str(video), cv2.CAP_FFMPEG)
    try:
        while cap.grab():
            ok, frame = cap.retrieve()
            if not ok:
                raise RuntimeError('OpenCV retrieve failed')
            t = cap.get(cv2.CAP_PROP_POS_MSEC) / 1000
            if t > limit:
                break
            pts.append(t)
            if audit:
                hashes.append(hashlib.sha256(frame).hexdigest())
        seconds = time.perf_counter() - start
        if not pts or pts[-1] < limit - 1:
            raise RuntimeError('missing frames or premature EOF')
        return dict(pts=pts, hashes=hashes, size=list(frame.shape[1::-1]), seconds=seconds)
    finally:
        cap.release()


def cpu(children):
    r = resource.getrusage(resource.RUSAGE_CHILDREN if children else resource.RUSAGE_SELF)
    return r.ru_utime + r.ru_stime


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--video', type=Path, required=True)
    p.add_argument('--fraction', choices=['1/10', '1/5', '1'], default='1/10')
    p.add_argument('--threads', nargs='+', type=int, default=[0])
    p.add_argument('--workers', nargs='+', type=int, choices=range(9),
                   help='BGR only: 0 inline, 1-8 parallel conversion workers')
    p.add_argument('--audit', action='store_true', help='hash every BGR frame; not a speed test')
    args = p.parse_args()
    video = args.video.resolve(strict=True)
    duration = float(subprocess.check_output(['ffprobe', '-v', 'error', '-show_entries',
        'format=duration', '-of', 'csv=p=0', str(video)]))
    limit = duration / int(args.fraction.split('/')[-1])
    cv2.setNumThreads(1)
    cases = [('opencv', None, 0)]
    if not args.audit and not args.workers:
        cases.append(('decode', args.threads[0], 0))
    cases.extend(('bgr', t, w) for t in args.threads for w in (args.workers or [0]))
    if not args.audit and not args.workers:
        cases.append(('small', args.threads[0], 0))
    mismatch = False
    for mode, threads, workers in cases:
        if mode == 'small' and reference['size'][0] * 9 != reference['size'][1] * 16:
            print(json.dumps(dict(mode=mode, skipped='requires 16:9')))
            continue
        before = cpu(threads is not None)
        if threads is None:
            reference = row = opencv(video, limit, args.audit)
        else:
            command = [str(BIN), str(video), str(limit), mode, str(threads), str(workers)]
            row = json.loads(subprocess.check_output(command + (['audit'] if args.audit else [])))
        used = cpu(threads is not None) - before
        pts = row['pts']
        delta = max(abs(a-b) for a, b in zip(pts, reference['pts'], strict=True))
        if delta > 1e-6 or (mode == 'bgr' and row['size'] != reference['size']):
            raise RuntimeError(f'{mode}: PTS or size mismatch, max delta {delta}')
        result = dict(mode=mode, threads=threads, fraction=args.fraction, frames=len(pts),
                      size=row['size'], max_pts_us=round(delta*1e6, 4))
        if threads is not None:
            if row.get('workers') != workers:
                raise RuntimeError('unexpected worker count; rebuild Rust release binary')
            result['workers'] = workers
            version = row['avcodec']
            result['avcodec'] = f'{version >> 16}.{version >> 8 & 255}.{version & 255}'
        else:
            result['opencv'] = cv2.__version__
        if args.audit:
            result['different_frames'] = sum(a != b for a, b in zip(
                reference['hashes'], row['hashes'], strict=True))
            mismatch |= result['different_frames'] != 0
        else:
            seconds = row['seconds']
            result.update(seconds=round(seconds, 3), fps=round(len(pts)/seconds, 2),
                          cpu_seconds=round(used, 3), cpu_percent=round(100*used/seconds),
                          swscale_seconds=row.get('conversion'))
        print(json.dumps(result), flush=True)
    if mismatch:
        raise SystemExit('BGR pixels differ from OpenCV')


if __name__ == '__main__':
    main()
