"""Cross-process determinism proof for the public testing helper.

The in-process ``verify_determinism`` gate compares two runs that share a
``PYTHONHASHSEED``, so it cannot see ordering derived from set or dict-of-strings
iteration. These tests spawn separate interpreters with different hash seeds.
"""

import tempfile
import unittest
from pathlib import Path

from keystone.testing import verify_determinism_across_processes

STABLE_PROBE = """\
import json
print(json.dumps({"hash": "stable"}))
"""

SEED_DEPENDENT_PROBE = """\
import json
import os
seed = os.environ.get("PYTHONHASHSEED", "none")
print(json.dumps({"hash": "h-" + seed}))
"""


class CrossProcessDeterminismTest(unittest.TestCase):
    def _probe(self, directory: str, body: str) -> Path:
        path = Path(directory) / "probe.py"
        path.write_text(body, encoding="utf-8")
        return path

    def test_stable_target_is_ok_across_seeds(self):
        with tempfile.TemporaryDirectory() as directory:
            result = verify_determinism_across_processes(
                self._probe(directory, STABLE_PROBE),
                seeds=("0", "1", "424242"),
                timeout=30,
            )
        self.assertTrue(result["ok"], result["hashes"])
        self.assertEqual(len(set(result["hashes"].values())), 1)

    def test_hash_seed_dependent_target_is_detected(self):
        with tempfile.TemporaryDirectory() as directory:
            result = verify_determinism_across_processes(
                self._probe(directory, SEED_DEPENDENT_PROBE),
                seeds=("0", "1", "424242"),
                timeout=30,
            )
        self.assertFalse(result["ok"], result["hashes"])
        self.assertEqual(len(set(result["hashes"].values())), 3)

    def test_module_target(self):
        result = verify_determinism_across_processes(
            ("-m", "keystone"),
            ("--simulate", "--frames", "5"),
            seeds=("0", "1"),
            timeout=60,
        )
        self.assertTrue(result["ok"], result["hashes"])
        self.assertTrue(all(result["hashes"].values()))


if __name__ == "__main__":
    unittest.main()
