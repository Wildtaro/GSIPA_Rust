"""In-memory fixtures test the audit rules. No laboratory data is written."""
import csv
from contextlib import redirect_stdout
import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
from xml.etree import ElementTree

import run
from scripts.analyze import (CONFIG, HEADER, MODES, Group, checked, grid,
                             parse_worker, percentile, summarize)


def defaults(*args):
    parsed = run.options().parse_args(["reproduce", *args])
    return {k: v for k, v in vars(parsed).items() if k in CONFIG}


def row(group, trial=1, ns=1_000_000):
    sizes = [656, 48, 8] if group.mode.endswith("fold") else [368, 0, 4]
    return [*group, trial, 1, 2, 3, 10*ns, ns, 2*ns, *sizes, "true"]


def pack(*records):
    f = io.StringIO()
    writer = csv.writer(f)
    writer.writerow(HEADER)
    writer.writerows(records)
    return f.getvalue()


class GridTests(unittest.TestCase):
    def test_default_plan(self):
        params = defaults()
        groups = grid(params)
        self.assertEqual(35, len(groups))
        self.assertEqual(350, len(groups) * params["runs"])
        self.assertEqual([520000+i for i in range(35)], [g.seed for g in groups])
        self.assertEqual(set(groups), set(run.schedule(groups)))
        self.assertEqual(128, run.schedule(groups)[0].q)
        self.assertEqual(set(MODES), {g.mode for g in groups})

    def test_custom_order_and_boundary(self):
        params = defaults("--modes", "masked_fold,fold", "--folds", "1x1,3x3", "--slack", "0")
        self.assertEqual([4, 16, 4, 16], [g.n for g in grid(params)])
        self.assertEqual("masked_fold", grid(params)[0].mode)

    def test_bad_shape_or_manifest(self):
        params = defaults()
        for changes in (dict(capacity=127), dict(folds="3x0"), dict(rows="1,01"),
                        dict(sizes="4,4"), dict(seed=2**64-1), dict(runs=0), dict(jobs=False),
                        dict(warmup=-1), dict(extra="fake"), dict(modes="unknown"),
                        dict(folds="1x1,1X1"), dict(modes="masked", capacity=2, sizes="1")):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                grid(dict(params, **changes))


class RecordTests(unittest.TestCase):
    def setUp(self):
        self.g = grid(defaults())[0]

    def test_reject_malformed_values(self):
        for name, bad in (("ok", "false"), ("prove_ns", 0), ("n", 0), ("verify_ns", "NaN"),
                          ("proof_bytes", 464), ("pairings", 2), ("output_bytes", 48),
                          ("mode", "other"), ("seed", 17), ("trial", 2)):
            bad_row = row(self.g)
            bad_row[HEADER.index(name)] = bad
            with self.subTest(column=name), self.assertRaises(ValueError):
                parse_worker(pack(bad_row), self.g, 1)

    def test_coverage(self):
        a, b = row(self.g), row(self.g, 2)
        for raw in (pack(a, a), pack(a), pack(a, b[:-1]), "bad\n", pack(a, b + ["extra"])):
            with self.assertRaises(ValueError):
                parse_worker(raw, self.g, 2)
        b[HEADER.index("setup_ns")] += 1
        with self.assertRaises(ValueError):
            parse_worker(pack(a, b), self.g, 2)

    def test_no_trimming(self):
        raw = pack(*(row(self.g, i+1, x*1_000_000) for i, x in enumerate([1, 2, 3, 4, 100])))
        summary, flags = summarize(checked(io.StringIO(raw), [self.g], 5))
        self.assertEqual(3, len(flags))
        self.assertEqual([5, 5, 5], [f["trial"] for f in flags])
        self.assertEqual("22.000000", summary[0]["verify_mean_ms"])
        self.assertEqual("3.000000", summary[0]["verify_median_ms"])
        self.assertEqual("80.800000", summary[0]["verify_p95_ms"])
        self.assertEqual(7, percentile([7], 5))


class EntryTests(unittest.TestCase):
    def cli(self, *argv):
        with patch.object(sys, "argv", ["run.py", *map(str, argv)]), redirect_stdout(io.StringIO()):
            run.main()

    def test_dry_run_and_output_protection(self):
        with tempfile.TemporaryDirectory() as tmp:
            dest = Path(tmp) / "preview"
            with patch.object(run, "launch", side_effect=AssertionError("command executed")):
                self.cli("smoke", "--out", dest, "--dry-run")
            self.assertFalse(dest.exists())
            for path in (run.RESULTS, run.RESULTS / "new"):
                with self.assertRaises(ValueError):
                    run.new_output(path, None)
            with self.assertRaises(ValueError):
                run.new_output(dest, Path(tmp))

    def test_sampler_and_archive(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src, dst = root / "sample", root / "audit"
            exe = root / "benchmarks"
            exe.write_text("fixture")

            def mock_launch(cmd):
                if cmd[0] in ("rustc", "cargo"):
                    artifact = dict(reason="compiler-artifact", target=dict(name="benchmarks"), executable=str(exe))
                    text = json.dumps(artifact) if cmd[1] == "build" else "fixture"
                else:
                    self.assertEqual(str(exe), cmd[0])
                    group = Group(cmd[1], *map(int, cmd[2:6]))
                    text = pack(row(group))
                return subprocess.CompletedProcess(cmd, 0, stdout=text, stderr="")

            with patch.object(run, "launch", side_effect=mock_launch):
                self.cli("smoke", "--jobs", "2", "--out", src)
            ElementTree.parse(src / "measurements.svg")
            old = (src / "raw.csv").read_bytes()
            self.cli("audit", "--input", src, "--out", dst, "--no-plot")
            self.assertEqual((src/"summary.csv").read_bytes(), (dst/"summary.csv").read_bytes())
            self.assertFalse((dst / "measurements.svg").exists())
            self.assertEqual(old, (src / "raw.csv").read_bytes())
            with self.assertRaises(ValueError):
                self.cli("audit", "--input", src, "--out", dst)
            (src / "summary.csv").write_text("changed\n")
            with self.assertRaises(ValueError):
                self.cli("audit", "--input", src, "--out", root / "bad")
            self.assertEqual("failed", json.loads((root / "bad/run.json").read_text())["status"])
            self.cli("audit", "--input", src, "--out", root / "rebuilt", "--raw-only")
            (src / "raw.csv").write_bytes(old + b"\n")
            with self.assertRaises(ValueError):
                run.read_config(src)


if __name__ == "__main__":
    unittest.main()

