"""Exercise #68's frozen wire comparison through Sleek in the existing Linux CI suite.

Reproduce after cargo build --locked -p sleek on a checkout with R1 and R2:
python3 -B -m unittest discover -s scripts -p test_inspection_replay.py -v
"""
import base64
import gzip
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]


class InspectionReplayTest(unittest.TestCase):
    def test_one_matching_line_can_have_many_literal_occurrences(self):
        target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
        binary = target / "debug" / ("sleek.exe" if os.name == "nt" else "sleek")
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp) / "results"
            subprocess.run([sys.executable, "-B", ROOT / "experiments/inspection/replay.py",
                            binary.resolve(), output, "--long-line"], check=True)
            records = (output / "long-line.jsonl").read_text().splitlines()
            self.assertEqual(len(records), 3)
            # Keep the exact synthetic wire responses and timings after temp cleanup.
            files = [output / "long-line.jsonl", *sorted(output.glob("manifest-*-1.*")),
                     *sorted(output.glob("repeated-search-1.*")), *sorted(output.glob("repeated-1-*.json"))]
            saved = {path.name: path.read_bytes().decode("utf-8") for path in files}
            packed = gzip.compress(json.dumps(saved, ensure_ascii=False).encode(), mtime=0)
            print("M0_EVIDENCE_GZIP_BASE64=" + base64.b64encode(packed).decode())
            for record in map(json.loads, records):
                repeat = record["repeat"]
                row = record["repeated_literal"]
                self.assertEqual((row["actual_matching_lines"], row["occurrences"]), (1, 3000))
                self.assertEqual(row["offset_array_bytes"], 17418)
                self.assertEqual(row["exhaustive_required_bytes"], 17624)
                self.assertEqual(row["projected_bytes"],
                                 {"first": 392, "last": 426, "count": 203, "all_offsets": 391})
                count = json.loads((output / f"repeated-{repeat}-count.json").read_bytes())
                refusal = json.loads((output / f"repeated-{repeat}-all_offsets.json").read_bytes())
                self.assertEqual((count["complete"], count["count"]), (True, 3000))
                self.assertFalse(refusal["complete"])
                self.assertNotIn("offsets", refusal)
                self.assertEqual(refusal["required_bytes"], row["exhaustive_required_bytes"])
                self.assertEqual(refusal["recovery"], record["recovery"]["argv"])
                self.assertEqual(record["excerpt_bytes"], 408)
                for stage, metrics in [("single", record["search"]), ("repeated", row["search"]),
                                       ("full", record["recovery"])]:
                    print(f"run={repeat} {stage} stdout_bytes={metrics['stdout_bytes']} "
                          f"elapsed_ns={metrics['elapsed_ns']}")
