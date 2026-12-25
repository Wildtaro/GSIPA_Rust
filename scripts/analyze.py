"""Validate the Rust records and compute deterministic summaries (Python 3.8+)."""
import csv
import io
import re
from typing import NamedTuple

MODES = ("single", "masked", "aggregate", "fold", "masked_fold")
CONFIG = {"modes", "capacity", "sizes", "aggregate_q", "rows", "folds", "slack",
          "seed", "runs", "warmup", "jobs"}
KEY = ["mode", "n", "q", "l", "seed"]
ONE_TIME = ["setup_ns", "generate_ns", "prepare_ns"]
REPEATED = ["prove_ns", "verify_ns", "full_ns"]
COUNTS = ["proof_bytes", "output_bytes", "pairings"]
HEADER = KEY + ["trial"] + ONE_TIME + REPEATED + COUNTS + ["ok"]
METRICS = ("mean", "median", "p05", "p95")
SUMMARY = (KEY + ["trials"] + COUNTS + ["payload_bytes"] +
           [v[:-3] + "_ms" for v in ONE_TIME] +
           [v[:-3] + "_" + s + "_ms" for v in REPEATED for s in METRICS])
FLAGS = KEY + ["trial", "metric", "value_ns", "lower_ns", "upper_ns"]
U64 = 2**64 - 1


class Group(NamedTuple):
    mode: str
    n: int
    q: int
    l: int
    seed: int


def tokens(value, label):
    if not isinstance(value, str):
        raise ValueError(f"{label} 须用逗号分隔")
    items = [s.strip() for s in value.split(",")]
    if not all(items) or len(items) != len(set(items)):
        raise ValueError(f"{label} 不能留空或重复")
    return items


def number(s, label, minimum=1):
    if not isinstance(s, str) or not re.fullmatch("[0-9]{1,20}", s):
        raise ValueError(f"{label} 需要十进制整数，收到 {s!r}")
    n = int(s)
    if not minimum <= n <= U64:
        raise ValueError(f"{label} 应在 {minimum} 至 {U64} 之间")
    return n


def grid(params):
    """Return the declared order. Job scheduling must never change input seeds."""
    if not isinstance(params, dict) or set(params) != CONFIG:
        raise ValueError("实验参数缺失或包含未知字段")
    for key in CONFIG - {"modes", "sizes", "rows", "folds"}:
        v = params[key]
        lower = 0 if key in ("warmup", "seed", "slack") else 1
        if type(v) is not int or not lower <= v <= U64:
            raise ValueError(f"--{key.replace('_','-')} 应在 {lower} 至 {U64} 之间")
    if params["runs"] + params["warmup"] > U64:
        raise ValueError("总轮数超出 u64 范围")
    modes = tokens(params["modes"], "--modes")
    sizes = [number(x, "--sizes") for x in tokens(params["sizes"], "--sizes")]
    rows = [number(x, "--rows") for x in tokens(params["rows"], "--rows")]
    folds = []
    for token in tokens(params["folds"], "--folds"):
        fields = token.lower().split("x")
        if len(fields) != 2:
            raise ValueError("--folds 格式为 Lxq，例如 1x1,2x4,4x2")
        folds.append(tuple(number(x, "--folds") for x in fields))
    specs = []
    for mode in modes:
        if mode not in MODES:
            raise ValueError(f"不支持模式 {mode!r}，可选 {','.join(MODES)}")
        if mode in ("single", "masked"):
            dims = [(params["capacity"], q, 1) for q in sizes]
        elif mode == "aggregate":
            dims = [(params["capacity"], params["aggregate_q"], l) for l in rows]
        else:
            dims = [((l + 1) * (q + 1) + params["slack"], q, l) for l, q in folds]
        for n, q, l in dims:
            if n < (3 if mode.startswith("masked") else 2) or q > n:
                raise ValueError(f"{mode} N={n}, q={q} 需要 N≥2、q≤N，掩码模式需要 N≥3")
            if 2 * n + 1 > U64 or l*q*(q+2) > U64:
                raise ValueError("实验维度过大")
            specs.append((mode, n, q, l))
    if len(set(specs)) != len(specs):
        raise ValueError("出现相同参数组")
    if params["seed"] + len(specs) - 1 > U64:
        raise ValueError("种子范围溢出")
    return [Group(*s, params["seed"] + i) for i, s in enumerate(specs)]


def records(stream):
    parser = csv.reader(stream, strict=True)
    if next(parser, []) != HEADER:
        raise ValueError("原始 CSV 表头与当前采样器不符")
    for line, fields in enumerate(parser, start=2):
        if len(fields) != len(HEADER) or fields[-1] != "true":
            raise ValueError(f"原始 CSV 第 {line} 行列数或验证结果异常")
        item = dict(zip(HEADER, fields))
        for name in HEADER[1:-1]:
            item[name] = number(item[name], f"第 {line} 行 {name}",
                                0 if name in ("seed", "output_bytes") else 1)
        yield item


def checked(stream, groups, runs):
    """Check individual records, independent group constants, and complete coverage."""
    by_group = {g: {} for g in groups}
    for item in records(stream):
        g = Group(*(item[k] for k in KEY))
        t = item["trial"]
        if g not in by_group or t > runs:
            raise ValueError(f"参数组或轮次不在运行计划中，{g} 轮次 {t}")
        samples = by_group[g]
        if t in samples:
            raise ValueError(f"重复记录 {g} 轮次 {t}")
        target = (656, 48, 8) if g.mode.endswith("fold") else (368, 0, 4)
        if tuple(item[k] for k in COUNTS) != target:
            raise ValueError(f"证明大小、输出大小或配对数不符 {g} 轮次 {t}")
        if samples:
            first = next(iter(samples.values()))
            if any(item[k] != first[k] for k in ONE_TIME):
                raise ValueError(f"同组一次性开销不一致 {g} 轮次 {t}")
        samples[t] = item
    for g, samples in by_group.items():
        if len(samples) != runs:
            raise ValueError(f"记录不全 {g}，期望 {runs}，实有 {len(samples)}")
    return {g: [samples[t] for t in sorted(samples)] for g, samples in by_group.items()}


def parse_worker(text, group, runs):
    return checked(io.StringIO(text), [group], runs)[group]


def percentile(values, p):
    """Linear interpolation at (count - 1) * p/100, values sorted."""
    i, rest = divmod((len(values) - 1) * p, 100)
    if not rest:
        return values[i]
    return values[i] + (values[i+1] - values[i]) * rest / 100


def ms(ns):
    return f"{ns / 1_000_000:.6f}"


def summarize(groups):
    summaries, flags = [], []
    for group, samples in groups.items():
        first = samples[0]
        row = {k: first[k] for k in KEY + COUNTS}
        row["trials"] = len(samples)
        row["payload_bytes"] = first["proof_bytes"] + first["output_bytes"]
        for name in ONE_TIME:
            row[name[:-3]+"_ms"] = ms(first[name])
        for name in REPEATED:
            seq = sorted(item[name] for item in samples)
            stats = [sum(seq) / len(seq)] + [percentile(seq, p) for p in (50, 5, 95)]
            for metric, value in zip(METRICS, stats):
                row[f"{name[:-3]}_{metric}_ms"] = ms(value)
            if len(seq) >= 4:
                lo, hi = percentile(seq, 25), percentile(seq, 75)
                span = (hi - lo) * 1.5
                for item in samples:
                    if not lo-span <= item[name] <= hi+span:
                        flags.append(dict(group._asdict(), trial=item["trial"], metric=name,
                                          value_ns=item[name], lower_ns=f"{lo-span:.3f}",
                                          upper_ns=f"{hi+span:.3f}"))
        summaries.append(row)
    return summaries, flags


def write_csv(path, columns, rows):
    with path.open("x", encoding="utf-8", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=columns, lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)


def compare(src, dest):
    with src.open(encoding="utf-8", newline="") as a, dest.open(encoding="utf-8", newline="") as b:
        old, new = list(csv.reader(a, strict=True)), list(csv.reader(b, strict=True))
    if old != new:
        i = next((i for i, pair in enumerate(zip(old, new), 1) if pair[0] != pair[1]),
                 min(len(old), len(new)) + 1)
        raise ValueError(f"{src.name} 第 {i} 行与原始数据重算结果不一致")


def analyze(source, dest, groups, runs, compare_tables, plot):
    with (source / "raw.csv").open(encoding="utf-8", newline="") as f:
        summaries, flags = summarize(checked(f, groups, runs))
    for name, columns, rows in (("summary.csv", SUMMARY, summaries),
                                ("iqr_flags.csv", FLAGS, flags)):
        write_csv(dest / name, columns, rows)
        if compare_tables:
            compare(source / name, dest / name)
    if plot:
        from scripts.plot import draw
        draw(summaries, dest / "measurements.svg")
    return f"通过 {len(groups)} 组、{len(groups)*runs} 次验证，标记 {len(flags)} 个离群指标，全部样本保留。"

