import json
import os
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import detection_cache


class DetectionCacheTests(unittest.TestCase):
    def test_source_digest_covers_rust_l0_files(self):
        digest = detection_cache.source_digest()
        self.assertEqual(len(digest), 64)
        self.assertEqual(digest, detection_cache.source_digest())

    def test_replay_matches_fresh_session_on_empty_scene(self):
        try:
            engine = detection_cache.engine_path()
        except FileNotFoundError:
            self.skipTest("rallycut-engine not built")
        document = {
            "format": detection_cache.FORMAT,
            "version": detection_cache.VERSION,
            "duration": 1.0,
            "impacts": [],
            "cuts": [],
            "seed": None,
            "manual": False,
            "table": False,
            "gap": 0.0,
            "log": [[0.0, 0, 0.0, [], []], [0.5, 0, 0.0, [], []]],
            "decoded_frames": 2,
            "hardware_decode": False,
        }
        keyed = detection_cache.attach_key(
            document, model="rallyball-s1617",
            weights_sha256="c4a08f8a71917e45a66dd71c728403b9a858486779fca4ba8ff537606fd9e8d9",
        )
        self.assertIsNone(detection_cache.stale_reason(keyed))
        replayed = detection_cache.replay(keyed, engine=engine)
        self.assertEqual(replayed["rallies"], [])
        self.assertEqual(replayed["tracks"], [])
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "l0.json.gz"
            detection_cache.save(keyed, path)
            loaded = detection_cache.load(path)
            self.assertEqual(loaded["digest"], keyed["digest"])
            self.assertEqual(json.loads(json.dumps(loaded["log"])), document["log"])


if __name__ == "__main__":
    unittest.main()
