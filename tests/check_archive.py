"""Check the shipped measurements using statistics, independently of scripts/analyze.py."""
from collections import Counter
import csv
import hashlib
import json
from pathlib import Path
import statistics


BASE = Path(__file__).resolve().parents[1] / "results"


def read(folder, name):
    with (folder / name).open(encoding="utf-8", newline="") as f:
        return list(csv.DictReader(f))


def key(x):
    return tuple(x[k] for k in ("mode", "n", "q", "l", "seed"))


def check_group(row, group, marked):
    assert [int(x["trial"]) for x in group] == list(range(1, 11))
    assert int(row["trials"]) == len(group)
    fold = row["mode"].endswith("fold")
    proof = 5*48 + 4*96 + 32 if fold else 3*48 + 2*96 + 32
    output = 48 if fold else 0
    assert int(row["payload_bytes"]) == proof + output
    for x in [row, *group]:
        assert int(x["pairings"]) == (8 if fold else 4)
        assert int(x["proof_bytes"]) == proof and int(x["output_bytes"]) == output
    assert all(x["ok"] == "true" for x in group)
    for name in ("setup", "generate", "prepare"):
        assert {int(x[name+"_ns"]) for x in group} == {round(float(row[name+"_ms"]) * 1e6)}
    for name in ("prove", "verify", "full"):
        values = [int(x[name+"_ns"]) for x in group]
        assert min(values) > 0
        perc = statistics.quantiles(values, n=100, method="inclusive")
        expected = {"mean": statistics.mean(values), "median": statistics.median(values),
                    "p05": perc[4], "p95": perc[94]}
        for label, calc in expected.items():
            # The CSV is rounded to six decimal places in milliseconds.
            assert abs(float(row[f"{name}_{label}_ms"]) * 1e6 - calc) < 0.501
        lower, upper = perc[24], perc[74]
        ext = 1.5 * (upper - lower)
        for x, value in zip(group, values):
            if value < lower - ext or value > upper + ext:
                marked.add((key(row), x["trial"], name+"_ns", str(value)))


def check(folder, reference):
    meta = json.loads((folder / "run.json").read_text(encoding="utf-8"))
    assert meta["status"] == "passed" and meta["sources_sha256"] == reference["sources_sha256"]
    assert meta["binary_sha256"] == reference["binary_sha256"]
    assert meta["raw_sha256"] == hashlib.sha256((folder / "raw.csv").read_bytes()).hexdigest()
    assert meta["parameters"]["warmup"] == 3 and meta["parameters"]["runs"] == 10
    data = read(folder, "raw.csv")
    summary = read(folder, "summary.csv")
    flags = read(folder, "iqr_flags.csv")
    assert {key(x) for x in data} == {key(x) for x in summary}
    assert len(data) == meta["records"] == len(summary) * 10
    marked = set()
    for row in summary:
        group = [x for x in data if key(x) == key(row)]
        check_group(row, group, marked)
    assert marked == {(key(x), x["trial"], x["metric"], x["value_ns"]) for x in flags}
    assert len(marked) == len(flags)
    counts = dict(sorted(Counter(i[2] for i in marked).items()))
    print(folder.relative_to(BASE.parent), "PASS", len(summary), "groups", len(data), "trials",
          len(marked), "flags in", len({(k, t) for k, t, _, _ in marked}), "trials", counts)
    return summary


def main():
    if not __debug__:
        raise RuntimeError("Use Python without -O for these assertion checks")
    meta = json.loads((BASE / "run.json").read_text(encoding="utf-8"))
    original = {key(row): row for row in check(BASE, meta)}
    assert len(original) == 35
    expected = {"aggregate": 5, "capacity": 2, "fold": 2, "masked": 2, "masked_fold": 2}
    for name, size in expected.items():
        folder = BASE / "supplement" / name
        summary = check(folder, meta)
        assert len(summary) == size
        for row in summary:
            if name == "capacity":
                assert row["mode"] == "masked_fold"
                assert int(row["n"]) == (int(row["l"]) + 1) * (int(row["q"]) + 1) + 4
                continue
            assert name == row["mode"]
            ref = original[key(row)]
            print("    ", *key(row), "online median ms", ref["verify_median_ms"],
                  "serial", row["verify_median_ms"])
    print("PASS. 350 main and 130 supplemental records checked independently.")


if __name__ == "__main__":
    main()
