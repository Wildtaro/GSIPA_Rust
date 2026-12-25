#!/usr/bin/env python3
"""HGSIPA reproducible measurements and read-only reanalysis of an existing run."""
import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
import csv
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import shlex
import subprocess
import sys
import time

sys.dont_write_bytecode = True
from scripts.analyze import CONFIG, HEADER, MODES, analyze, grid, parse_worker, write_csv

ROOT = Path(__file__).resolve().parent
RESULTS = ROOT / "results"
CPUS = len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else (os.cpu_count() or 1)
TASKS = {
    "test": "运行 Rust 工作区与 Python 数据审查测试",
    "smoke": "小规模检查所有证明路径及 CSV 导出",
    "reproduce": "按指定网格重新采样、审查、汇总和出图",
    "audit": "只读原始数据并核对统计表，无需 Cargo",
}


def options():
    p = argparse.ArgumentParser(description="HGSIPA 实验与数据审查，详细说明见 docs/CLI.md", allow_abbrev=False)
    sub = p.add_subparsers(dest="task", required=True, title="任务")
    for name, doc in TASKS.items():
        q = sub.add_parser(name, help=doc, description=doc, allow_abbrev=False,
                           formatter_class=argparse.ArgumentDefaultsHelpFormatter)
        q.add_argument("--out", type=Path, help="新目录，默认 runs/时间戳_任务")
        q.add_argument("--dry-run", action="store_true", help="显示完整计划，不运行命令、不创建输出")
        if name != "audit":
            q.add_argument("--offline", action="store_true", help="仅使用 Cargo 本地缓存")
        if name != "test":
            q.add_argument("--no-plot", action="store_true", help="不生成 SVG")
        if name == "audit":
            q.add_argument("--input", type=Path, default=RESULTS, help="采样目录，含 run.json 和 raw.csv")
            q.add_argument("--raw-only", action="store_true", help="跳过已有汇总表对照，保留原始数据核验")
        if name in ("smoke", "reproduce"):
            small = name == "smoke"
            q.add_argument("--modes", default=",".join(MODES), help="要运行的模式，逗号分隔")
            q.add_argument("--capacity", type=int, default=8 if small else 256, help="单证明和聚合的 N")
            q.add_argument("--sizes", default="2,4" if small else "4,8,16,32,64,128", help="两种单证明的 q")
            q.add_argument("--aggregate-q", type=int, default=2 if small else 16, help="聚合固定的 q")
            q.add_argument("--rows", default="1,2" if small else "1,2,4,8,16", help="聚合行数 L")
            folds = "1x1,2x2" if small else "1x1,1x2,2x1,2x2,2x4,4x2,3x3,4x8,8x4"
            q.add_argument("--folds", default=folds, help="折叠 Lxq 的列表")
            q.add_argument("--slack", type=int, default=0 if small else 2, help="折叠容量在 (L+1)(q+1) 上增加的值")
            q.add_argument("--seed", type=int, default=520000, help="首组随机种子，按参数顺序逐组加一")
            q.add_argument("--jobs", type=int, default=1 if small else min(8, CPUS), help="最大并发采样进程数")
            q.add_argument("--warmup", type=int, default=0 if small else 3, help="每组预热轮数")
            q.add_argument("--runs", type=int, default=1 if small else 10, help="每组正式轮数")
    return p


def new_output(path, source):
    dest = path.resolve()
    for blocked in (RESULTS.resolve(), source):
        if blocked is not None and (dest == blocked or blocked in dest.parents):
            raise ValueError("输出目录不能位于随附 results/ 或审查输入目录内")
    if dest.exists() and (not dest.is_dir() or any(dest.iterdir())):
        raise ValueError(f"指定的输出目录非空，请另选 --out 路径。{dest}")
    return dest


def read_config(source):
    meta = json.loads((source / "run.json").read_text(encoding="utf-8"))
    if (not isinstance(meta, dict) or meta.get("project") != "HGSIPA" or
            meta.get("task") not in ("smoke", "reproduce") or meta.get("status") != "passed"):
        raise ValueError("--input 需要一份已完成的 HGSIPA 采样目录")
    # Only accept typed grid data. No recorded command or path is executed.
    params = meta.get("parameters")
    groups = grid(params)
    if meta.get("records") != len(groups) * params["runs"]:
        raise ValueError("run.json 记录数与参数网格不符")
    if meta.get("raw_sha256") != digest(source / "raw.csv"):
        raise ValueError("raw.csv 的 SHA-256 与采样记录不符")
    return params


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for buf in iter(lambda: f.read(1 << 20), b""):
            h.update(buf)
    return h.hexdigest()


def source_digest():
    paths = [ROOT / "Cargo.toml", ROOT / "Cargo.lock", ROOT / "run.py"]
    paths.extend((ROOT / "crates").rglob("*.rs"))
    paths.extend((ROOT / "crates").rglob("Cargo.toml"))
    paths.extend((ROOT / "scripts").glob("*.py"))
    h = hashlib.sha256()
    for path in sorted(paths):
        h.update(f"{path.relative_to(ROOT)} {digest(path)}\n".encode())
    return h.hexdigest()


def schedule(groups):
    # Run large cases first, preserving the original group IDs and output order.
    return sorted(groups, key=lambda g: g.l * g.q * (g.q + (g.l if g.mode.endswith("fold") else 0)),
                  reverse=True)


def launch(command):
    result = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                            text=True, errors="replace")
    if result.returncode:
        raise ValueError(f"{shlex.join(command)} 退出码 {result.returncode}\n{result.stdout}\n{result.stderr}")
    return result


def execute(args, dest, source, params, groups, meta, log=None):
    def note(line):
        print(line, flush=True)
        if log:
            print(line, file=log, flush=True)

    def call(command):
        note("$ " + shlex.join(command))
        if args.dry_run:
            return ""
        result = launch(command)
        if result.stderr:
            note(result.stderr.rstrip())
        if result.stdout and not any(x.startswith("--message-format") for x in command):
            note(result.stdout.rstrip())
        return result.stdout

    note(f"输出目录 {dest}")
    note("参数 " + json.dumps(params, ensure_ascii=False, sort_keys=True))
    if args.task != "audit":
        meta["rustc"] = call(["rustc", "--version"]).strip()
        meta["cargo"] = call(["cargo", "--version"]).strip()
        flags = ["--locked", "--release"] + (["--offline"] if args.offline else [])
        if args.task == "test":
            call(["cargo", "test", *flags, "--workspace", "--all-targets"])
            call([sys.executable, "-B", "-m", "unittest", "discover", "-s", "scripts", "-v"])
            return
        artifacts = call(["cargo", "build", *flags, "-p", "benchmarks", "--bin", "benchmarks",
                          "--message-format=json-render-diagnostics"])
        exe = str(Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "release" / "benchmarks")
        if not args.dry_run:
            binaries = [a["executable"] for a in map(json.loads, artifacts.splitlines())
                        if a.get("reason") == "compiler-artifact" and a.get("executable")
                        and a["target"]["name"] == "benchmarks"]
            if len(binaries) != 1:
                raise ValueError("Cargo 未返回唯一的 benchmarks 可执行程序")
            exe = binaries[0]
            meta["binary_sha256"] = digest(Path(exe))
        commands = {g: [exe, *map(str, g), str(params["runs"]), str(params["warmup"])]
                    for g in schedule(groups)}
        for cmd in commands.values():
            note("$ " + shlex.join(cmd))
        if not args.dry_run:
            data = {}
            with ThreadPoolExecutor(max_workers=min(len(groups), params["jobs"])) as pool:
                todo = {pool.submit(launch, cmd): g for g, cmd in commands.items()}
                try:
                    for job in as_completed(todo):
                        g, child = todo[job], job.result()
                        if child.stderr:
                            note(child.stderr.strip())
                        data[g] = parse_worker(child.stdout, g, params["runs"])
                        note(f"[{len(data)}/{len(groups)}] {g.mode} N={g.n} q={g.q} L={g.l} seed={g.seed}")
                except BaseException:
                    for job in todo:
                        job.cancel()
                    raise
            write_csv(dest / "raw.csv", HEADER, (r for g in groups for r in data[g]))
            meta["raw_sha256"] = digest(dest / "raw.csv")
            source = dest
    else:
        note(f"审查输入 {source}")
    meta["records"] = len(groups) * params["runs"]
    compare = args.task == "audit" and not args.raw_only
    note(f"{len(groups)} 组，{meta['records']} 条记录，核对既有统计表 {compare}，生成 SVG {not args.no_plot}")
    if not args.dry_run:
        note(analyze(source, dest, groups, params["runs"], compare, not args.no_plot))
        if compare:
            note("summary.csv、iqr_flags.csv 均与逐次记录重算结果一致。")


def main():
    args = options().parse_args()
    source = args.input.resolve() if args.task == "audit" else None
    params = read_config(source) if source else {k: v for k, v in vars(args).items() if k in CONFIG}
    groups = [] if args.task == "test" else grid(params)
    now = datetime.now(timezone.utc)
    stamp = now.strftime("%Y%m%d-%H%M%S-%fZ")
    dest = new_output(args.out or ROOT / "runs" / (stamp + "_" + args.task), source)
    if args.dry_run:
        execute(args, dest, source, params, groups, {})
        return
    dest.mkdir(parents=True, exist_ok=True)
    start = time.monotonic()
    meta = dict(project="HGSIPA", task=args.task, parameters=params, status="started",
                started_utc=now.isoformat(), python=platform.python_version(), system=platform.platform(),
                cpus=CPUS, command=sys.argv, plot=not getattr(args, "no_plot", True))
    if source:
        meta.update(input=str(source), compare=not args.raw_only)
    else:
        meta["sources_sha256"] = source_digest()
    path = dest / "run.json"
    with path.open("x", encoding="utf-8") as f:
        json.dump(meta, f, ensure_ascii=False, indent=2)
    with (dest / "run.log").open("x", encoding="utf-8") as log:
        try:
            execute(args, dest, source, params, groups, meta, log)
            meta["status"] = "passed"
        except BaseException as exc:
            meta["status"] = "failed"
            print(exc, file=log)
            raise
        finally:
            meta["elapsed_seconds"] = round(time.monotonic() - start, 3)
            path.write_text(json.dumps(meta, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, csv.Error) as exc:
        sys.exit(f"错误，{exc}")

