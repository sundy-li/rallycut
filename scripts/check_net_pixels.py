"""Check native net extraction on local videos using identical reference table candidates."""
import json
from pathlib import Path
import subprocess
import sys

import cv2
import numpy as np

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'vision'))
from net_geometry import side_net_region
from table_locator import candidates


def probe(proc, frame, bounds):
    proc.stdin.write((json.dumps(bounds)+'\n').encode())
    proc.stdin.write(frame.tobytes())
    proc.stdin.flush()
    return json.loads(proc.stdout.readline()) or []


def synthetic(proc):
    bounds = [180, 198, 814, 265]
    positive = 0
    for i in range(100):
        frame = np.full((540, 960, 3), 180, dtype='uint8')
        cv2.rectangle(frame, (430, 192), (432+i%10, 222), (15, 15, 15), -1)
        cv2.rectangle(frame, (632, 201), (634+i//10, 246), (15, 15, 15), -1)
        expected = side_net_region(frame, bounds, 'side-color-rim')
        if probe(proc, frame, bounds) != expected:
            raise AssertionError(('synthetic post mismatch', i))
        positive += bool(expected)
    print('synthetic matched 100, positive', positive)
    if not positive:
        raise AssertionError('no positive coverage')


def check(proc, path):
    cap = cv2.VideoCapture(path)
    if not cap.isOpened():
        raise ValueError('cannot open local video')
    count = matches = positives = tables = same = 0
    try:
        for _ in range(360):
            ok, frame = cap.read()
            if not ok:
                break
            if _ % 12:
                continue
            frame = cv2.resize(frame, (960, 540), interpolation=cv2.INTER_AREA)
            items = candidates(frame)
            proc.stdin.write(b'table\n')
            proc.stdin.write(frame.tobytes())
            proc.stdin.flush()
            native = json.loads(proc.stdout.readline())
            tables += 1
            def locations(rows):
                return [(r['method'], tuple(r['bounds'])) for r in rows]
            if locations(native) != locations(items):
                print('sample', tables, 'reference', locations(items), 'native', locations(native))
            else:
                same += 1
            if not items or items[0]['method'] != 'side-color-rim':
                continue
            bounds = items[0]['bounds']
            expected = side_net_region(frame, bounds, 'side-color-rim')
            actual = probe(proc, frame, bounds)
            if expected != actual and matches == count:
                print('first mismatch', expected, actual)
            matches += expected == actual
            positives += bool(expected)
            count += 1
    finally:
        cap.release()
    print('side frames', count, 'positive', positives, 'matched', matches)
    print('table locations', tables, 'matched', same)
    return count + tables, matches + same


if __name__ == '__main__':
    with subprocess.Popen([ROOT / 'engine/target/release/examples/net_probe'],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        synthetic(proc)
        results = [check(proc, path) for path in sys.argv[1:]]
    if proc.returncode or (results and not sum(n for n, _ in results)) or any(n != m for n, m in results):
        raise SystemExit('missing coverage or geometry mismatch')
