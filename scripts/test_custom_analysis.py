"""Check replay parameters and exports without running a timing benchmark."""
import argparse
import csv
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

from analyze import NAMES, RESULTS, audit, compare, parse_sizes, summarize


class ReplayTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def analyze(self, *arguments, success=True):
        script = Path(__file__).with_name("analyze.py")
        result = subprocess.run([sys.executable, "-B", str(script), *map(str, arguments)],
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 0 if success else 2, result.stderr)

    def test_archived_csv_export_and_no_overwrite(self):
        self.analyze("--out", self.root)
        files = sorted(self.root.glob("*.csv"))
        self.assertEqual(len(files), 6)
        for file in files:
            self.assertEqual(file.read_bytes(), (RESULTS/file.name).read_bytes())
        marker = self.root/"summary.csv"
        marker.write_bytes(b"keep")
        self.analyze("--out", self.root, success=False)
        self.assertEqual(marker.read_bytes(), b"keep")

    def test_separate_destination_cannot_mix_runs(self):
        (self.root/"table3_raw.csv").touch()
        self.analyze("--out", self.root, success=False)
        self.assertFalse((self.root/"summary.csv").exists())

    def test_sizes_validation(self):
        self.assertEqual(parse_sizes("16, 8,32"), (16, 8, 32))
        for value in ("", "1", "8,8", "8,", "9.5", "1025"):
            with self.subTest(value=value), self.assertRaises(argparse.ArgumentTypeError):
                parse_sizes(value)
        with self.assertRaisesRegex(ValueError, "五进程"):
            audit(self.root, points=(7,))
        with self.assertRaisesRegex(ValueError, "u64"):
            audit(self.root, runs=1, first_seed=2**64-1, local_runs=0, points=(2,))

    def make_main_trials(self, points, runs, start):
        # Temporary parser fixtures. Reuse non-parameter fields from a valid row.
        for table, name in enumerate(NAMES[:2]):
            file = name + "_raw.csv"
            with (RESULTS/file).open(newline="") as source:
                row = next(csv.DictReader(source))
            with (self.root/file).open("w", newline="") as dest:
                writer = csv.DictWriter(dest, fieldnames=list(row))
                writer.writeheader()
                seed = start + table
                for trial in range(1, runs+1):
                    for q in points:
                        row.update(q=q, trial=trial, seed=seed)
                        if name == "table3":
                            row.update(msg_index=seed % q + 1)
                        else:
                            row.update(t=q//2+1)
                        writer.writerow(row)
                        seed += 2

    def test_seed_stride_order_and_paper_columns(self):
        points = (128, 9)
        self.make_main_trials(points, 2, 777)
        groups = audit(self.root, 2, 777, 0, points)
        self.assertEqual(sum(map(len, groups.values())), 8)
        with self.assertRaisesRegex(ValueError, "wrong seed"):
            audit(self.root, 2, 777, 0, points[::-1])
        stats, _ = summarize(groups)
        for name in NAMES[:2]:
            known, extra = compare(stats, name, points)
            paper = [key for key in known if key.endswith("_paper_ms")]
            self.assertTrue(paper)
            self.assertTrue(all(known[key] > 0 and extra[key] == "" for key in paper))

    def test_single_point_without_five_local(self):
        self.make_main_trials((2,), 1, 0)
        report = self.root/"report"
        self.analyze("--input", self.root, "--out", report, "--sizes", "2", "--seed", "0",
                     "--runs", "1", "--local-runs", "0")
        self.assertFalse((report/"five_local.csv").exists())
        self.assertFalse((self.root/"summary.csv").exists())
        with (report/"summary.csv").open(newline="") as source:
            rows = list(csv.DictReader(source))
        self.assertEqual({row["dataset"] for row in rows}, set(NAMES[:2]))
        self.assertTrue(all(row["q"] == "2" and float(row["sd_ms"]) == 0 for row in rows))


if __name__ == "__main__":
    unittest.main()
