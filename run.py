#!/usr/bin/env python3
"""Run the local reproduction without modifying the supplied results."""
import argparse
import csv
import json
import os
from pathlib import Path
import platform
import shlex
import shutil
import subprocess
import sys
from datetime import datetime

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parent
RESULTS = ROOT / "results"
PYTHON = [sys.executable, "-B"]
CPUS = len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else (os.cpu_count() or 1)


def positive(s):
    n = int(s)
    if n < 1:
        raise argparse.ArgumentTypeError("必须是正整数")
    return n


def seed_range(seed, count):
    if not 0 <= seed <= 2**64 - count:
        raise ValueError(f"起始种子 {seed} 和 {count} 次试验超出 u64 范围")


def options():
    p = argparse.ArgumentParser(description=PROJECT + " 实验与数据复核", allow_abbrev=False)
    sub = p.add_subparsers(dest="mode", required=True, title="任务")
    for name, description in TASKS.items():
        q = sub.add_parser(name, help=description, description=description, allow_abbrev=False,
                           formatter_class=argparse.ArgumentDefaultsHelpFormatter)
        q.add_argument("--out", type=Path, help="新目录，默认放在工程 runs/ 下")
        q.add_argument("--dry-run", action="store_true", help="仅打印计划，不创建文件")
        if name != "audit":
            q.add_argument("--offline", action="store_true", help="Cargo 仅使用已缓存依赖")
        if name in SAMPLERS:
            q.add_argument("--archive-cpus", action="store_true",
                           help="用 Linux taskset 复用存档中各阶段的 CPU 编号")
        if name != "test":
            q.add_argument("--no-plot", action="store_true", help="跳过 PNG/PDF 绘图")
        if name == "audit":
            q.add_argument("--input", type=Path, default=RESULTS,
                           help="随附的 results 或本入口保存的采样目录")
            q.add_argument("--raw-only", action="store_true", help="从原始数据重建，跳过已有汇总表对照")
        parameters(q, name)
    return p


def compare(source, dest):
    """Compare all regenerated CSVs, ignoring platform newline differences."""
    paths = sorted(p.relative_to(dest) for p in dest.rglob("*.csv"))
    if not paths:
        raise ValueError("未生成可对照的 CSV")
    for path in paths:
        with (source / path).open(newline="") as old, (dest / path).open(newline="") as new:
            a, b = list(csv.reader(old)), list(csv.reader(new))
            if a != b:
                index = next((i for i, pair in enumerate(zip(a, b), 1)
                              if pair[0] != pair[1]), min(len(a), len(b)) + 1)
                raise ValueError(f"{path} 第 {index} 行与重算结果不同，请检查输入和软件版本")
    print(f"通过，重算的 {len(paths)} 张 CSV 与输入目录逐行一致。")


class Run:
    def __init__(self, args):
        self.args = args
        stamp = datetime.now().strftime("%Y%m%d-%H%M%S-%f")
        self.dest = (args.out or ROOT / "runs" / (stamp + "_" + args.mode)).resolve()
        self.source = args.input.resolve() if args.mode == "audit" else self.dest
        self.sampling = args.mode != "audit"
        self.plot = [] if getattr(args, "no_plot", True) else ["--plot"]
        self.log = None
        self.pin = getattr(args, "archive_cpus", False)
        if self.pin and not args.dry_run:
            if not shutil.which("taskset") or not hasattr(os, "sched_getaffinity"):
                raise ValueError("--archive-cpus 需要 Linux taskset")
            for stage in stages(args):
                if not set(AFFINITY[stage]) <= os.sched_getaffinity(0):
                    raise ValueError(f"本机无法使用 {stage} 的存档 CPU 集合，请去掉 --archive-cpus")
        if RESULTS == self.dest or RESULTS in self.dest.parents:
            raise ValueError("请把 --out 放在随附 results 之外")
        if not self.sampling and (self.source == self.dest or self.source in self.dest.parents):
            raise ValueError("复核输出须放在输入目录之外")
        if self.dest.exists() and (not self.dest.is_dir() or any(self.dest.iterdir())):
            raise ValueError(f"输出目录非空，换用新的 --out 路径。{self.dest}")

    def call(self, *cmd, stage=None):
        cmd = list(map(str, cmd))
        if stage and self.pin:
            cmd = ["taskset", "-c", ",".join(map(str, AFFINITY[stage])), *cmd]
        line = "$ " + shlex.join(cmd)
        print(line, flush=True)
        if self.args.dry_run:
            return
        print(line, file=self.log, flush=True)
        with subprocess.Popen(cmd, cwd=ROOT, stdout=subprocess.PIPE,
                              stderr=subprocess.STDOUT, text=True, errors="replace") as proc:
            for line in proc.stdout:
                print(line, end="", flush=True)
                print(line, file=self.log, end="", flush=True)
        if proc.returncode:
            raise ValueError(f"命令退出码 {proc.returncode}，见 {self.dest / 'run.log'}")

    def cargo(self, action, *args, stage=None):
        offline = ["--offline"] if self.args.offline else []
        self.call("cargo", action, "--locked", "--release", *offline, *args, stage=stage)

    def script(self, name, *args, stage=None):
        self.call(*PYTHON, "scripts/" + name + ".py", *args, stage=stage)

    def execute(self, config):
        if self.sampling:
            self.call("rustc", "--version")
            self.call("cargo", "--version")
        if self.plot:
            self.call(*PYTHON, "-c", "import matplotlib; matplotlib.use('Agg'); import matplotlib.pyplot; print(matplotlib.__version__)")
        if config.mode == "test":
            tests(self)
        else:
            experiment(self, config)
        if not self.sampling and not self.args.raw_only and not self.args.dry_run:
            compare(self.source, self.dest)


def main():
    parser = options()
    args = parser.parse_args()
    run = Run(args)
    config = args
    if not run.sampling:
        if not run.source.is_dir():
            raise ValueError(f"找不到输入目录 {run.source}")
        manifest = run.source / "run.json"
        if manifest.exists():
            record = json.loads(manifest.read_text(encoding="utf-8"))
            if record["project"] != PROJECT or record["task"] not in SAMPLERS:
                raise ValueError("--input 需要同一项目的采样目录")
            # Only restore typed experiment parameters. Never replay saved commands or paths.
            tokens = [record["task"]]
            for key, value in record["parameters"].items():
                if key not in PARAMS:
                    raise ValueError(f"不支持的参数 {key}")
                flag = "--" + key.replace("_", "-")
                if isinstance(value, bool):
                    if value:
                        tokens.append(flag)
                elif value is not None:
                    for item in value if isinstance(value, list) else [value]:
                        tokens.append(f"{flag}={item}")
            config = parser.parse_args(tokens)
        else:
            config = parser.parse_args(["reproduce"])
            print("按随附完整实验的参数复核。")
    validate(config)
    params = {k: v for k, v in vars(config).items() if k in PARAMS}
    print("输出目录", run.dest)
    print("实验参数", json.dumps(params, ensure_ascii=False))
    if args.dry_run:
        run.execute(config)
        return
    run.dest.mkdir(parents=True, exist_ok=True)
    metadata = dict(project=PROJECT, task=args.mode, parameters=params,
                    python=platform.python_version(), system=platform.platform(),
                    cpus=CPUS, archive_cpus=run.pin, plot=bool(run.plot), status="started")
    if not run.sampling:
        metadata.update(input=str(run.source), compare=not args.raw_only)
    path = run.dest / "run.json"
    with path.open("x", encoding="utf-8") as f:
        json.dump(metadata, f, ensure_ascii=False, indent=2)
    with (run.dest / "run.log").open("x", encoding="utf-8") as run.log:
        try:
            run.execute(config)
        except (Exception, KeyboardInterrupt):
            metadata["status"] = "failed"
            path.write_text(json.dumps(metadata, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
            raise
    metadata["status"] = "passed"
    path.write_text(json.dumps(metadata, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print("完成", run.dest)


PROJECT = "GSIPA"
SAMPLERS = ("smoke", "paper", "reproduce")
TASKS = {
    "test": "运行工作区测试、Criterion 入口、Rust 小样本和数据审查测试",
    "smoke": "用 q=8,16 各跑一轮主实验和五进程补测",
    "paper": "仅重做表 3 与表 4",
    "reproduce": "表 3、表 4 和本机五进程补测",
    "audit": "用原始 CSV 重算并核对结果，无需 Rust",
}
PARAMS = {"sizes", "runs", "jobs", "seed", "local_runs"}


AFFINITY = {"main": range(2, 61, 2), "local": (0, 62)}


def stages(args):
    return ["main", "local"] if getattr(args, "local_runs", 0) else ["main"]


def parameters(q, name):
    if name not in SAMPLERS:
        return
    small = name == "smoke"
    q.add_argument("--sizes", default="8,16" if small else "128,512,1024",
                   help="逗号分隔的 q，2 至 1024，不可重复，含五进程时至少为 8")
    q.add_argument("--runs", type=positive, default=1 if small else 20, help="每张表每个 q 的轮数")
    q.add_argument("--jobs", type=positive, default=1 if small else min(30, CPUS), help="主实验线程数")
    q.add_argument("--seed", type=int, default=410000, help="主实验起始种子")
    if name != "paper":
        q.add_argument("--local-runs", type=int, default=1 if small else 10,
                       help="每个 q 的本机五进程轮数，0 跳过")


def validate(c):
    if c.mode == "test":
        return
    from scripts.analyze import parse_sizes
    try:
        sizes = parse_sizes(c.sizes)
    except argparse.ArgumentTypeError as exc:
        raise ValueError(str(exc)) from exc
    c.sizes = ",".join(map(str, sizes))
    count = getattr(c, "local_runs", 0)
    if not 0 <= count <= 1_000_000:
        raise ValueError("--local-runs 需在 0 至 1000000 之间")
    if count and min(sizes) < 8:
        raise ValueError("五进程实验需要 q ≥ 8，--local-runs 设为 0 可跳过")
    seed_range(c.seed, len(sizes) * 2 * c.runs)


def tests(r):
    r.cargo("test", "--workspace", "--all-targets")
    r.cargo("run", "-p", "benchmarks", "--", "--smoke")
    r.call(*PYTHON, "-m", "unittest", "discover", "-s", "scripts", "-v")


def experiment(r, c):
    local = getattr(c, "local_runs", 0)
    flags = ["--sizes", c.sizes, "--runs", c.runs, "--seed", c.seed]
    if r.sampling:
        r.cargo("run", "-p", "benchmarks", "--", *flags, "--jobs", c.jobs, "--out", r.dest, stage="main")
        if local:
            r.cargo("run", "-p", "benchmarks", "--example", "five_local", "--",
                    r.dest / "five_local_raw.csv", local, "--sizes", c.sizes, stage="local")
    r.script("analyze", "--input", r.source, "--out", r.dest, *flags,
             "--local-runs", local, *r.plot)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, TypeError, OSError) as error:
        sys.exit(f"运行失败，{error}")
