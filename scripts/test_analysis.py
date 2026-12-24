"""Regression tests for the archived trial records and the audit rules."""
import csv
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory
import unittest

from analyze import RESULTS, NAMES, audit, summarize


class TrialChecks(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        for name in NAMES:
            shutil.copy(RESULTS / (name+"_raw.csv"), self.root)

    def change(self, name, edit):
        path = self.root / (name+"_raw.csv")
        with path.open(newline="") as f:
            rows = list(csv.DictReader(f))
        edit(rows)
        with path.open("w", newline="") as f:
            out = csv.DictWriter(f, fieldnames=list(rows[0]))
            out.writeheader()
            out.writerows(rows)
        with self.assertRaises(ValueError):
            audit(self.root)

    def test_real_counts_and_participant_units(self):
        groups = audit(self.root)
        self.assertEqual(sum(map(len, groups.values())), 150)
        stats, _ = summarize(groups)
        for q in (128, 512, 1024):
            values = {row["metric"]: row["mean_ms"] for row in stats
                      if row["dataset"] == "table4" and row["q"] == q}
            for stage in ("eval", "verify"):
                self.assertAlmostEqual(values[stage+"_all"]/(q//2+1),
                                       values[stage+"_party"], places=5)

    def test_missing(self):
        self.change("table3", lambda rows: rows.pop())

    def test_repeated(self):
        self.change("table4", lambda rows: rows.append(rows[0]))

    def test_wrong_threshold(self):
        self.change("table4", lambda rows: rows[0].update(t="1"))

    def test_wrong_seed(self):
        self.change("table3", lambda rows: rows[0].update(seed="123"))

    def test_size(self):
        self.change("table4", lambda rows: rows[0].update(proof_bytes="144"))

    def test_zero_time(self):
        self.change("table3", lambda rows: rows[0].update(prove_ns="0"))

    def test_local_accounting(self):
        self.change("five_local", lambda rows: rows[0].update(e2e_ns="42"))


if __name__ == "__main__":
    unittest.main()
