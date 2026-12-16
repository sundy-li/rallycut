"""Differential test for temporal voting only, not pixel detection."""
import json
import random
import statistics
import subprocess
import sys
from pathlib import Path

from benchmark_rust import BIN

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'vision'))
from table_locator import stable_table


def reference(window):
    found = stable_table([(s['time'], s['items']) for s in window])
    if not found:
        return None
    nets = [s['net'] for s in window if s['net']]
    stable = [n for n in nets if sum(max(abs(a-b) for a, b in zip(n, other)) < .025
                                     for other in nets) >= 3]
    net = [round(statistics.median(col), 6) for col in zip(*stable)] if stable else None
    return dict(bounds=list(found['bounds']), method=found['method'], net=net)


def generate(rng):
    window = []
    for t in range(rng.randrange(1, 12)):
        items = []
        for _ in range(rng.randrange(6)):
            x = rng.choice([100, 500]) + rng.randrange(-45, 46)
            items.append(dict(bounds=[x, 210, x+320, 275], score=rng.randrange(1, 10),
                              method=rng.choice(['side-color-rim', 'perspective-rims'])))
        net = [rng.uniform(.45, .48) for _ in range(6)] if rng.random() < .8 else None
        window.append(dict(time=t, items=items, net=net))
    return window


if __name__ == '__main__':
    rng = random.Random(641)
    windows = [generate(rng) for _ in range(1000)]
    actual = json.loads(subprocess.check_output([BIN, '--vote-geometry'], input=json.dumps(windows).encode()))
    for i, (window, result) in enumerate(zip(windows, actual, strict=True)):
        expected = reference(window)
        if expected != result:
            raise AssertionError((i, expected, result))
    print(len(actual), 'matched;', sum(r is not None for r in actual), 'accepted')
