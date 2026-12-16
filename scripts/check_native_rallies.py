"""Check every native rally field against production L0 replay, without video upload."""
import argparse
import json
import os
import subprocess
from unittest.mock import patch
from eval_labels import Dataset, detection_cache, score_labels, totals
from benchmark_rust import BIN
import neural_analysis


def compare(tracks, impacts, duration, validity, *, cuts, geometry_segments, **kwargs):
    expected = reference(tracks, impacts, duration, validity, cuts=cuts,
                         geometry_segments=geometry_segments, **kwargs)
    request = [dict(duration=duration, segments=geometry_segments, cuts=cuts,
                    exclusions=validity.dead_intervals, impacts=impacts,
                    gap=float(os.getenv('RALLYCUT_BRIDGE_GAP', '0'))),
               [dict(id=t.id, points=t.points) for t in tracks]]
    actual = json.loads(subprocess.check_output([BIN, '--rallies'], input=json.dumps(request,allow_nan=False).encode()))
    if actual != expected:
        for i,(a,b) in enumerate(zip(actual,expected)):
            if a != b:
                print('first difference', i, a, b)
                break
        raise AssertionError(f'Rust {len(actual)}, Python {len(expected)}')
    return actual


reference = neural_analysis.resegment
if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--without-geometry', action='store_true',
                        help='Score Rust replay with empty table/net snapshots instead of checking parity')
    args = parser.parse_args()
    scores = []
    data = Dataset(os.environ['RALLYCUT_LABELS_DIR'])
    with patch.object(neural_analysis, 'resegment', compare):
        for video in data.videos():
            cache = data.valid_cache(video, 'coreml')
            if not cache:
                raise ValueError('missing current cache: '+video['id'])
            doc = detection_cache.load(cache[0]/'l0.json.gz')
            if not args.without_geometry:
                result = detection_cache.replay(doc)
            frames = doc['frames']
            payload = dict(duration=doc['duration'], cuts=doc['final']['cuts'], impacts=doc['impacts'],
                           shots=[dict(shot=i,start=t,bounds=neural_analysis.normalized(b),net=n,method=m)
                                  for i,t,b,n,m in doc['shots']],
                           frames=list(zip(frames['t'],frames['shot'],frames['raw'],strict=True)))
            if args.without_geometry:
                for shot in payload['shots']:
                    shot.update(bounds=[], net=[], method='')
            actual = json.loads(subprocess.check_output([BIN,'--analyze-points'], input=json.dumps(payload,allow_nan=False).encode()))
            if args.without_geometry:
                score = score_labels(video['doc'], sorted(actual['rallies'], key=lambda r: r['start']))
                scores.append({'score': score})
                print(video['id'], score['tp'], score['fp'], score['fn'])
                continue
            for key in ('tracks','rally_events','rallies'):
                expected = result['summary'][key] if key=='rally_events' else result[key]
                if expected != actual[key]:
                    index=next((i for i,(a,b) in enumerate(zip(actual[key],expected)) if a!=b),min(len(actual[key]),len(expected)))
                    raise AssertionError((video['id'],key,index,len(expected),len(actual[key]),str(expected[index:index+1])[:350],str(actual[key][index:index+1])[:350]))
            print(video['id'], len(result['rallies']), 'matched')
    if args.without_geometry:
        tp, fp, fn, f1 = totals(scores)
        print(f'L0 replay without geometry: {tp}/{fp}/{fn}, F1={f1:.5%}')
        if not scores or f1 < .9721:
            raise SystemExit('Below 97.21% acceptance threshold')

