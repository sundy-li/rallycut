"""Compare synchronous FP32 -> host heatmap calls, excluding benchmark IPC."""
import argparse
import json
import platform
import struct
import subprocess
from time import perf_counter

import numpy as np
from benchmark_detector import ROOT, sample
from backends import CoreMLBackend, locate_artifact
from coreml_model import sidecar_ok
from pretrained import normalize_input


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--video', type=str, default=str(ROOT/'site/public/media/rallycut-demo.mp4'))
    args = p.parse_args()
    if platform.system() != 'Darwin' or int(platform.mac_ver()[0].split('.')[0]) < 15:
        p.error('requires macOS 15+')
    package = locate_artifact('coreml')
    if not package or not sidecar_ok(package):
        p.error('verified Core ML package required')
    windows, digest = sample(args.video, 120)
    batches = [normalize_input(np.asarray([[f[0] for f in win] for win in windows[i:i+4]],
                  dtype=np.float32).reshape(4, 9, 288, 512)) for i in range(0, 40, 4)]
    import coremltools  # noqa: F401 - exclude framework import from model initialization
    start = perf_counter()
    model = CoreMLBackend(package)
    init = {'python': perf_counter()-start}
    binary = ROOT/'engine/target/release/coreml-bench'
    with subprocess.Popen([binary, package.resolve()], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as child:
        def read_time():
            data = child.stdout.read(8)
            if len(data) != 8:
                raise RuntimeError('native Core ML helper exited before returning timing')
            return struct.unpack('<d', data)[0]

        init['native'] = read_time()

        def native(batch, audit=False):
            child.stdin.write(bytes([len(batch), int(audit)]))
            child.stdin.write(memoryview(batch).cast('B'))
            child.stdin.flush()
            elapsed = read_time()
            if not audit:
                return elapsed, None
            raw = child.stdout.read(len(batch)*3*288*512*4)
            return elapsed, np.frombuffer(raw, np.float32).reshape(len(batch), 3, 288, 512)

        output = np.empty((4, 3, 288, 512), np.float32)

        def python(batch, audit=False):
            dst = output[:len(batch)]
            start = perf_counter()
            np.copyto(dst, model.predict(batch))
            return perf_counter()-start, dst

        try:
            first = {}
            checks = batches + [batches[0][:n] for n in (1, 2, 3)]
            for i, batch in enumerate(checks):
                a, expected = python(batch, True)
                b, got = native(batch, True)
                if not i:
                    first = dict(python=a, native=b)
                if not np.isfinite(got).all() or not np.array_equal(expected.view(np.uint32), got.view(np.uint32)):
                    raise ValueError(f'heatmap mismatch {i}: max abs {np.max(np.abs(expected-got))}')
            report = dict(input_sha256=digest, matched_windows=sum(map(len, checks)),
                          init_seconds=init, first_seconds=first)
            times = {'python': [], 'native': []}
            for call in (python, native, native, python):
                times[call.__name__].extend(call(batch)[0] for batch in batches*2)
            for name, seconds in times.items():
                report[name] = dict(fps=12*len(seconds)/sum(seconds),
                    batch_ms_p50_p95=(np.percentile(seconds, [50, 95])*1000).tolist(),
                    blocks_fps=[240/sum(seconds[i:i+20]) for i in (0, 20)])
            old, new = report['python']['fps'], report['native']['fps']
            report.update(init_delta_ms=1000*(init['native']-init['python']),
                          first_delta_ms=1000*(first['native']-first['python']),
                          delta_fps=new-old, throughput_pct=100*(new/old-1),
                          elapsed_reduction_pct=100*(1-old/new))
            child.stdin.write(b'\0\0')
            child.stdin.flush()
            if child.wait(timeout=15):
                raise RuntimeError('native helper failed')
            print(json.dumps(report, indent=2))
        finally:
            if child.poll() is None:
                child.kill()


if __name__ == '__main__':
    main()
