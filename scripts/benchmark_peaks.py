"""Time only peak extraction; compare each ordered detection on Core ML output."""
import json
import struct
import subprocess
import sys
from time import perf_counter

import numpy as np
from benchmark_detector import ROOT, sample
from backends import CoreMLBackend, locate_artifact
from coreml_model import sidecar_ok
from pretrained import RallyBallDetector, normalize_input


def main(video):
    package = locate_artifact('coreml')
    if not package or not sidecar_ok(package):
        raise RuntimeError('verified Core ML package required')
    model = CoreMLBackend(package)
    windows, digest = sample(video, 120)
    transform = windows[0][0][1]
    times = [0., 0.]
    count = 0
    with subprocess.Popen([ROOT/'engine/target/release/peaks'], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE) as child:
        def check(maps, tr, timed=False):
            nonlocal count
            start = perf_counter()
            expected = [RallyBallDetector.peaks(m, tr, .7) for m in maps]
            elapsed = perf_counter()-start
            child.stdin.write(struct.pack('<III', len(maps), *tr[-2:]))
            child.stdin.write(maps.astype('<f4', copy=False).tobytes())
            child.stdin.flush()
            seconds, got = json.loads(child.stdout.readline())
            for a, b in zip(expected, got, strict=True):
                np.testing.assert_allclose(a, b, atol=1e-12, rtol=0)
            if timed:
                times[0] += elapsed
                times[1] += seconds
                count += sum(map(len, expected))

        try:
            cases = np.zeros((5,288,512), np.float32)
            cases[1,0,0] = cases[1,1,1] = cases[1,-1,-1] = 1
            cases[2,20:40,60:80] = cases[2,60:81,60:80] = .875
            cases[3,100,::20] = cases[3,101,10::20] = .75
            cases[4,120,10:12] = [.75,1]
            check(cases, (1,0,0,512,288))
            check(cases, (.6,64,0,640,480))
            for i in range(0,40,4):
                batch = np.asarray([[f[0] for f in win] for win in windows[i:i+4]],
                                   dtype=np.float32).reshape(4,9,288,512)
                maps = model.predict(normalize_input(batch)).reshape(12,288,512)
                if not np.isfinite(maps).all():
                    raise ValueError('invalid heatmaps')
                check(maps, transform, True)
        finally:
            child.stdin.write(bytes(12))
            child.stdin.close()
        if child.wait():
            raise RuntimeError('peak helper failed')
    print(json.dumps(dict(input_sha256=digest, frames=120, points=count, seconds=times,
                          fps=[120/t for t in times], gain_pct=100*(times[0]/times[1]-1))))


if __name__ == '__main__':
    main(sys.argv[1])
