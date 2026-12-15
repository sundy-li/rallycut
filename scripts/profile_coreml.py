"""Run once per process to compare Core ML startup and full visual analysis."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
from time import perf_counter
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'vision'))
from coreml_process import ProcessCoreMLBackend
from neural_analysis import analyze


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--video', type=Path, default=ROOT / 'site/public/media/rallycut-demo.mp4')
    parser.add_argument('--fraction', choices=('1/10', '1/5', '1'), default='1',
                        help='profile this prefix of the source duration (default: full video)')
    args = parser.parse_args()
    source_seconds = float(subprocess.check_output(['ffprobe', '-v', 'error', '-show_entries',
        'format=duration', '-of', 'csv=p=0', str(args.video)]))
    # DetectionRun stops on decoded PTS; keep the original codec and frame cadence.
    duration = source_seconds / {'1/10': 10, '1/5': 5, '1': 1}[args.fraction]
    os.environ['RALLYCUT_RUNTIME'] = 'coreml'
    batches = []
    detections = hashlib.sha256()
    predict = ProcessCoreMLBackend.predict_windows

    def timed(self, windows):
        start = perf_counter()
        heatmaps = predict(self, windows)
        batches.append((len(windows), round((perf_counter()-start)*1000, 2)))
        return heatmaps

    def record(frame, raw, candidates):
        detections.update(json.dumps([frame['frame_index'], frame['t'], raw]).encode())

    with patch.object(ProcessCoreMLBackend, 'predict_windows', timed):
        start = perf_counter()
        result = analyze(str(args.video), duration, lambda *_: None, frame_callback=record)
        elapsed = perf_counter()-start
    if not batches:
        raise RuntimeError('no Core ML child predictions')
    summary = result['summary']
    print(json.dumps(dict(seconds=round(elapsed, 4), frames=summary['sampled_frames'],
        fraction=args.fraction, source_seconds=source_seconds, limit_seconds=duration,
        processing_fps=summary['processing_fps'], pipeline=summary['pipeline_timings'], raw_sha256=detections.hexdigest(),
        rallies_sha256=hashlib.sha256(json.dumps(result['rallies'], sort_keys=True).encode()).hexdigest(),
        windows_ms=batches)))


if __name__ == '__main__':
    main()
