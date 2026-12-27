"""Generate promo voiceover lines with ElevenLabs text-to-speech.

Marketing tooling only: not used by the desktop app, the worker or the skill.

  uv run --with-requirements tools/promo-voiceover/requirements.txt \
    tools/promo-voiceover/voiceover.py --script <lines.json> --out <dir> [--only s1 s3]

<lines.json> is a list of {"id": ..., "text": ...}; each line becomes <out>/<id>.mp3.
The ElevenLabs SDK reads ELEVENLABS_API_KEY; it is loaded from the repo's
.env.local (git-ignored) and is never written in code or printed.
"""
import argparse
import json
from pathlib import Path

from dotenv import load_dotenv

ROOT = Path(__file__).resolve().parents[2]
# The SDK picks up ELEVENLABS_API_KEY when it is imported, so load .env.local first.
load_dotenv(ROOT / '.env.local')

from elevenlabs import ElevenLabs, VoiceSettings  # noqa: E402

DEFAULT_VOICE = 'pU9NaAwkoR3v0Mrg3uKz'


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--script', required=True, type=Path)
    ap.add_argument('--out', required=True, type=Path)
    ap.add_argument('--voice', default=DEFAULT_VOICE)
    ap.add_argument('--model', default='eleven_v4')
    ap.add_argument('--language', default='zh')
    ap.add_argument('--stability', type=float, default=0.5)
    ap.add_argument('--similarity', type=float, default=0.75)
    ap.add_argument('--only', nargs='*', default=[])
    args = ap.parse_args()

    client = ElevenLabs()
    lines = json.loads(args.script.read_text(encoding='utf-8'))
    args.out.mkdir(parents=True, exist_ok=True)
    for i, line in enumerate(lines):
        if args.only and line['id'] not in args.only:
            continue
        # Request stitching keeps tone and pacing consistent across separate lines.
        target = args.out / f"{line['id']}.mp3"
        with client.text_to_speech.with_raw_response.convert(
            args.voice,
            text=line['text'],
            model_id=args.model,
            language_code=args.language,
            previous_text=lines[i - 1]['text'] if i > 0 else None,
            next_text=lines[i + 1]['text'] if i + 1 < len(lines) else None,
            voice_settings=VoiceSettings(stability=args.stability, similarity_boost=args.similarity),
            output_format='mp3_44100_128',
        ) as response:
            with open(target, 'wb') as f:
                for chunk in response.data:
                    f.write(chunk)
            used = response.headers.get('x-character-count')
        print(f"{line['id']}: {target} ({used} characters)", flush=True)


if __name__ == '__main__':
    main()
