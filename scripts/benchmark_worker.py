"""ABBA JSONL worker wall times including fresh audio extraction and live previews."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from time import perf_counter
from benchmark_rust import BIN, ROOT


def run(video, duration, native):
    env = dict(os.environ, RALLYCUT_RUNTIME='coreml', RALLYCUT_COREML_INPROCESS='0')
    env.pop('RALLYCUT_NATIVE_ENGINE', None)
    if native:
        env['RALLYCUT_NATIVE_ENGINE'] = str(BIN.resolve())
    with tempfile.TemporaryDirectory() as folder:
        wav = Path(folder)/'audio.wav'
        start = perf_counter()
        subprocess.run(['ffmpeg','-v','error','-nostdin','-i',video,'-t',str(duration),'-map','0:a:0',
                        '-ac','1','-ar','16000','-c:a','pcm_s16le',wav],check=True)
        req = dict(type='analyze', job_id='bench', protocol_version=1, duration=duration,
                   video_path=str(video), audio_path=str(wav), config=dict(detector='blurball-pretrained-v1'))
        p = subprocess.run([sys.executable,'-u',ROOT/'vision/worker.py'],env=env,
                           input=json.dumps(req)+'\n',text=True,stdout=subprocess.PIPE,timeout=1800)
        seconds = perf_counter()-start
        events = [json.loads(line) for line in p.stdout.splitlines()]
        if p.returncode or not events or events[-1]['type'] != 'result':
            raise RuntimeError(events[-1].get('message','worker failed') if events else 'no output')
        result = events[-1]['result']
        summary = result['summary']
        if summary['device'] != 'coreml' or (summary['decoder']=='rust-ffmpeg') != native:
            raise ValueError('wrong backend')
        previews = sum(e['type']=='candidates' for e in events)
        print('native' if native else 'python', round(seconds,4), 'previews', previews,flush=True)
        return seconds, result


def verify_library():
    from eval_labels import Dataset, detection_cache, score_labels, totals
    data = Dataset(os.environ['RALLYCUT_LABELS_DIR'])
    verified = []
    for video in data.videos():
        cache = data.valid_cache(video,'coreml')
        if not cache:
            raise ValueError('missing current cache: '+video['id'])
        doc = detection_cache.load(cache[0]/'l0.json.gz')
        expected = detection_cache.replay(doc)
        _, result = run(video['path'], doc['duration'], True)
        for key in ('tracks','rallies'):
            if expected[key] != result[key]:
                raise ValueError(f"{video['id']}: {key} changed")
        for key, value in expected['summary'].items():
            if result['summary'][key] != value:
                raise ValueError(f"{video['id']}: {key} changed")
        if result['summary']['audio_impacts'] != len(doc['impacts']):
            raise ValueError('audio mismatch')
        verified.append({'score':score_labels(video['doc'],sorted(result['rallies'],key=lambda r:r['start']))})
        print(video['id'], 'matched', flush=True)
    print('streaming worker TP/FP/FN/F1:',totals(verified))


def main():
    global BIN
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--engine', type=Path, default=BIN, help='test the packaged engine instead of the development build')
    source = p.add_mutually_exclusive_group(required=True)
    source.add_argument('--video', type=Path)
    source.add_argument('--verify-library', action='store_true')
    p.add_argument('--fraction', choices=['1/10','1/5','1'],default='1/10')
    args = p.parse_args()
    BIN = args.engine.resolve(strict=True)
    if args.verify_library:
        return verify_library()
    video = args.video.resolve(strict=True)
    duration = float(subprocess.check_output(['ffprobe','-v','error','-show_entries',
        'format=duration','-of','csv=p=0',video]))/int(args.fraction.split('/')[-1])
    elapsed = [[],[]]
    reference = None
    for native in (False, True, True, False):
        seconds, result = run(video, duration, native)
        elapsed[native].append(seconds)
        if reference is None:
            reference = result
        for key in ('rallies','tracks'):
            if reference[key] != result[key]:
                raise ValueError(key+' mismatch')
        for key in ('sampled_frames','duplicate_frames','unscored_frames','rally_events','camera_cuts',
                    'audio_impacts','table_segments','net_region','detection_frames'):
            if reference['summary'][key] != result['summary'][key]:
                raise ValueError(key+' mismatch')
    a,b = (sum(row)/2 for row in elapsed)
    n = result['summary']['sampled_frames']
    print(json.dumps(dict(frames=n, rallies=len(result['rallies']), tracks=len(result['tracks']),
                          seconds=[a,b],delta_seconds=b-a,saved_pct=100*(1-b/a),fps=[n/a,n/b],
                          delta_fps=n/b-n/a,gain_pct=100*(a/b-1))))


if __name__ == '__main__':
    main()
