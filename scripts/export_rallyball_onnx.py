"""Export the pinned RallyBall S1617 weights to the ONNX file used by the Android app.

Needs torch, onnx and onnxruntime. The output is byte-identical to
models/rallyball-onnx.json when the torch exporter matches the pinned one;
otherwise update that manifest and ModelStore.SIZE together.
"""
import argparse
import hashlib
import json
import sys
from pathlib import Path

import cv2
import numpy as np
import onnx
import onnxruntime as ort
import torch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'vision'))
from pretrained import RallyBallDetector  # noqa: E402

DEMO = ROOT / 'site/public/media/rallycut-demo.mp4'


def windows(detector, video, count):
    cap = cv2.VideoCapture(str(video))
    for _ in range(count):
        frames = [cap.read() for _ in range(3)]
        if not all(ok for ok, _ in frames):
            break
        yield detector.prepare_batch([[detector.prepare_frame(frame) for _, frame in frames]])
    cap.release()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--video', type=Path, default=DEMO, help='video for the parity check')
    parser.add_argument('--out', type=Path, default=ROOT / 'models/derived/RallyBall-S1617.onnx')
    args = parser.parse_args()
    detector = RallyBallDetector(device='cpu', runtime='torch')  # verifies size + SHA-256
    net = detector.model
    args.out.parent.mkdir(parents=True, exist_ok=True)
    part = args.out.with_suffix('.part')
    torch.onnx.export(net, torch.zeros(1, 9, 288, 512), str(part), input_names=['frames'], output_names=['heatmap'],
                      opset_version=17, dynamo=False)
    onnx.checker.check_model(str(part))
    session = ort.InferenceSession(str(part), providers=['CPUExecutionProvider'])
    worst, peaks, checked = 0., 0, 0
    for x in windows(detector, args.video, 32):
        with torch.inference_mode():
            reference = net(x).numpy()
        actual, = session.run(['heatmap'], {'frames': x.numpy()})
        worst = max(worst, float(np.abs(actual - reference).max()))
        peaks += int((reference.max(axis=(0, 2, 3)) >= 0.7).sum())
        checked += 1
    if not checked or not worst <= 1e-4:
        raise ValueError(f'ONNX parity failure: {worst} over {checked} windows')
    part.replace(args.out)
    data = args.out.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    pinned = json.loads((ROOT / 'models/rallyball-onnx.json').read_text())['sha256']
    print(f'{args.out}: bytes={len(data)} sha256={digest} pinned={digest == pinned}')
    print(f'windows={checked} frames_with_ball={peaks} max_abs_error={worst:.3g}')
    if digest != pinned:
        raise SystemExit('exported ONNX does not match models/rallyball-onnx.json')


if __name__ == '__main__':
    main()
