"""Audit the independent trials of Tables 3 and 4 before summarizing.

Run with --local-runs 10 to include the separate five-process control.
All derived time columns are in milliseconds, including the paper baselines.
"""
import argparse
import csv
from math import ceil
from pathlib import Path
from statistics import mean, median, stdev

RESULTS = Path(__file__).resolve().parents[1] / "results"
Q = (128, 512, 1024)
NAMES = ("table3", "table4", "five_local")
HEADERS = {
    "table3": "q,trial,seed,setup_ns,msg_index,msg_single_ns,msg_vector_ns,commit_ns,open_ns,"
              "prepare_b_ns,verify_prepared_ns,verify_full_ns,prove_ns,verify_ipa_ns,"
              "commit_bytes,opening_bytes,ipa_commit_bytes,statement_bytes,proof_bytes",
    "table4": "q,t,trial,seed,setup_ns,keygen_all_ns,registry_ns,eval_all_ns,verify_all_ns,"
              "aggregate_ns,agg_verify_ns,partial_proof_bytes,output_bytes,proof_bytes,combined_bytes",
    "five_local": "q,t,trial,registry_seed,request_seed,remote_parties,pipe_bytes,pipe_control_ns,"
                  "collect_ns,decode_ns,aggregate_ns,response_codec_ns,e2e_ns,response_bytes",
}
# Section 6, pp. 24–25. Convert the printed µs and seconds to milliseconds.
PAPER = {
    "table3": {
        "setup": (236.05, 941.26, 1880.0),
        "msg_single": (6.86, 25.83, 50.63),
        "commit": (.30495, .64368, 1.10),
        "open": (14.73, 107.02, 351.12),
        "verify_prepared": (7.57, 16.75, 25.83),
        "prove": (29.55, 264.38, 946.20),
        "verify_ipa": (4.01, 3.94, 3.90),
    },
    "table4": {
        "eval_party": (3.33, 3.33, 3.25),
        "verify_party": (4.38, 4.41, 4.43),
        "aggregate": (1680, 26110, 104500),
        "agg_verify": (20.70, 26.63, 32.91),
    },
}


def expected_sizes():
    # Count fixed-size arkworks fields independently of the Rust serializer.
    g1, g2, gt, fr, seed = 48, 96, 576, 32, 32
    ipa = g1 + g2
    aggregate = g1 + 2*g2 + 4*ipa + fr + g2 + seed
    return {
        "table3": dict(commit_bytes=g1, opening_bytes=g1, ipa_commit_bytes=ipa,
                       statement_bytes=g1+ipa, proof_bytes=ipa),
        "table4": dict(partial_proof_bytes=g2, output_bytes=gt,
                       proof_bytes=aggregate, combined_bytes=aggregate+gt),
        "five_local": dict(response_bytes=aggregate+gt),
    }


def require(ok, message):
    if not ok:
        raise ValueError(message)


def parse_sizes(value):
    try:
        points = tuple(int(q) for q in value.split(","))
    except ValueError as exc:
        raise argparse.ArgumentTypeError("请用逗号分隔 q，例如 8,16,32") from exc
    if len(set(points)) != len(points) or any(not 2 <= q <= 1024 for q in points):
        raise argparse.ArgumentTypeError("q 须为 2 到 1024 之间的整数，且不可重复")
    return points


def audit(root, runs=20, first_seed=410000, local_runs=10, points=Q):
    require(runs >= 1 and 0 <= local_runs <= 1_000_000,
            "--runs 须为正整数，--local-runs 范围为 0 到 1000000")
    require(not local_runs or min(points) >= 8, "含五进程试验时 q 至少为 8")
    per_run = 2 * len(points)
    require(0 <= first_seed and first_seed + per_run * runs <= 2**64,
            "首个及最后一个种子均须在 u64 范围内")
    groups, sizes, seen, requests = {}, expected_sizes(), set(), set()
    for name in NAMES:
        n = local_runs if name == "five_local" else runs
        if not n:
            continue
        for q in points:
            groups[name, q] = {}
        with (root / (name+"_raw.csv")).open(newline="") as f:
            reader = csv.DictReader(f)
            require(reader.fieldnames == HEADERS[name].split(","), f"{name}: wrong columns")
            for line, record in enumerate(reader, 2):
                here = f"{name} line {line}"
                require(None not in record and all(record.values()), here+": incomplete record")
                row = {k: int(v) for k, v in record.items()}
                q, rep = row["q"], row["trial"]
                require(q in points and 1 <= rep <= n, here+": unexpected q or trial number")
                trials = groups[name, q]
                require(rep not in trials, here+": repeated trial")
                t = q//2+1
                if name != "table3":
                    require(row["t"] == t, here+": threshold mismatch")
                if name != "five_local":
                    seed = first_seed + per_run*(rep-1) + 2*points.index(q) + NAMES.index(name)
                    require(row["seed"] == seed and seed not in seen, here+": wrong seed")
                    seen.add(seed)
                    if name == "table3":
                        require(row["msg_index"] == seed%q + 1, here+": wrong message index")
                else:
                    require(row["registry_seed"] == 811000+q, here+": registry mismatch")
                    request = 1000000000 + q*1000000 + rep
                    require(row["request_seed"] == request and request not in requests, here+": bad request")
                    requests.add(request)
                    remote = t-ceil(t/5)
                    require(row["remote_parties"] == remote, here+": wrong remote count")
                    share = sizes["table4"]["partial_proof_bytes"]+sizes["table4"]["output_bytes"]
                    require(row["pipe_bytes"] == 4*(32+8) + remote*share, here+": wrong IPC bytes")
                    phases = ("collect_ns", "decode_ns", "aggregate_ns", "response_codec_ns")
                    require(sum(row[k] for k in phases) == row["e2e_ns"], here+": timing mismatch")
                for key, expected in sizes[name].items():
                    require(row[key] == expected, here+": wrong "+key)
                values = {k[:-3]: v / 1e6 for k, v in row.items() if k.endswith("_ns")}
                require(min(values.values()) > 0, here+": nonpositive measurement")
                if name == "table4":
                    # Per-round party averages, not independent individual observations.
                    for op in ("eval", "verify"):
                        values[op+"_party"] = values[op+"_all"]/t
                trials[rep] = values
        for q in points:
            require(len(groups[name,q]) == n, f"{name} q={q}: incomplete trials")
    return groups


def quantile(data, p):
    pos = (len(data)-1)*p
    return data[int(pos)] + (pos-int(pos))*(data[ceil(pos)]-data[int(pos)])


def summarize(groups):
    stats, flags = [], []
    for (dataset, q), trials in groups.items():
        for metric in trials[1]:
            values = sorted(sample[metric] for sample in trials.values())
            lo, hi = quantile(values, .25), quantile(values, .75)
            fence = 1.5*(hi-lo)
            bad = [rep for rep in sorted(trials) if not lo-fence <= trials[rep][metric] <= hi+fence]
            key = dict(dataset=dataset, q=q, t="" if dataset == "table3" else q//2+1, metric=metric)
            flags.extend(dict(**key, trial=rep, value_ms=round(trials[rep][metric], 6)) for rep in bad)
            moments = dict(mean=mean(values), median=median(values),
                           sd=stdev(values) if len(values)>1 else 0,
                           p05=quantile(values,.05), p95=quantile(values,.95),
                           min=values[0], max=values[-1])
            stats.append(dict(**key, runs=len(values), iqr_flags=len(bad),
                              **{k+"_ms": round(v, 6) for k,v in moments.items()}))
    return stats, flags


def compare(stats, name, points=Q):
    rows = []
    for q in points:
        here = [r for r in stats if r["dataset"] == name and r["q"] == q]
        row = dict(q=q)
        if name != "table3":
            row["t"] = q//2+1
        row["runs"] = here[0]["runs"]
        for r in here:
            k = r["metric"]
            if k in PAPER.get(name, {}):
                row[k+"_paper_ms"] = PAPER[name][k][Q.index(q)] if q in Q else ""
            row[k+"_mean_ms"] = r["mean_ms"]
        rows.append(row)
    return rows


def write(path, rows, header=None):
    with path.open("x", newline="") as f:
        out = csv.DictWriter(f, fieldnames=header or list(rows[0]))
        out.writeheader()
        out.writerows(rows)


def plot(dest, stats, points=Q):
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    slate, ink, blue, amber, teal = "#466178", "#183249", "#395AAF", "#B55219", "#007768"
    plt.rcParams.update({"font.family": "DejaVu Sans", "font.size": 10,
                         "axes.labelcolor": slate, "text.color": ink, "pdf.fonttype": 42})
    data = {(r["dataset"],r["metric"],r["q"]): r for r in stats}
    points = sorted(points)
    pad = max(1, .08*(points[-1]-points[0]))
    limits = (55, 1100) if tuple(points) == Q else (points[0]-pad, points[-1]+pad)
    ticks = [points[0]]
    for q in points[1:-1]:
        span = (points[-1]-points[0])/7
        if q-ticks[-1] >= span and points[-1]-q >= span:
            ticks.append(q)
    if len(points) > 1:
        ticks.append(points[-1])
    fig, axes = plt.subplots(2,3,figsize=(15.2,8.9))
    fig.subplots_adjust(left=.065,right=.975,bottom=.132,top=.815,wspace=.29,hspace=.47)
    fig.text(.065,.931,"GSIPA   /   Local Rust measurements",fontsize=21,weight="bold")
    trial_label = "trial" if stats[0]["runs"] == 1 else "trials"
    fig.text(.065,.884,f"BLS12-381    •    Tables 3 and 4    •    {stats[0]['runs']} independent {trial_label} per setting"
             "    •    Means and 5th–95th percentiles",fontsize=11.5,color=slate)

    def panel(ax, title, name, metrics, units="ms"):
        ax.set_title(title, loc="left", fontsize=12, weight="bold", pad=10)
        ax.set_axisbelow(True)
        ax.grid(axis="y", color="#DFE6EB")
        ax.set_xticks(ticks)
        ax.set_xticklabels([str(q) for q in ticks])
        ax.set_xlim(*limits)
        ax.set_ylabel("Seconds" if units=="s" else "Milliseconds")
        ax.tick_params(colors=slate, length=0, pad=5)
        for spine in ax.spines.values():
            spine.set_visible(False)
        for (metric,label),color,marker in zip(metrics,(teal,blue,amber),("o","s","^")):
            rows = [data[name,metric,q] for q in points]
            def values(v):
                return [r[v+"_ms"]/(1000 if units=="s" else 1) for r in rows]
            ax.fill_between(points,values("p05"),values("p95"),color=color,alpha=.15)
            ax.plot(points,values("mean"),marker=marker,ms=5.5,lw=2.2,color=color,label=label)
        ax.set_ylim(0,ax.get_ylim()[1]*1.17)
        ax.legend(frameon=False, fontsize=9, loc="upper left")

    panel(axes[0,0],"One-time preparation","table3",
          [("setup","Setup"),("msg_single","One message")],"s")
    panel(axes[0,1],"Opening and proving","table3",
          [("open","GSFC Open"),("prove","GSIPA Proof")],"s")
    panel(axes[0,2],"Online verification","table3",
          [("verify_prepared","GSFC, prepared"),("verify_ipa","GSIPA")])
    panel(axes[1,0],"GSFC verification cost","table3",
          [("verify_full","Full verification"),("prepare_b","Prepare b"),("verify_prepared","Online")])
    panel(axes[1,1],"DT-VRF aggregation","table4",[("aggregate","AggKey + AggProof")],"s")
    panel(axes[1,2],"DT-VRF verification","table4",
          [("agg_verify","Aggregate"),("verify_party","Per participant")])
    for ax in axes[1]:
        ax.set_xlabel("Vector length q")
    threshold = "floor(q / 2)" if any(q % 2 for q in points) else "q / 2"
    fig.text(.065,.027,f"Table 4 uses t = {threshold} + 1.  Per-participant times are within-trial averages.  "
             "Online GSFC uses a precomputed scalar commitment.  No network timings are included.",
             fontsize=9.5,color=slate)
    for ext in ("png","pdf"):
        fig.savefig(dest / ("measurements."+ext),dpi=145)
    plt.close(fig)


def main():
    ap = argparse.ArgumentParser(description=__doc__, allow_abbrev=False,
                                 formatter_class=argparse.ArgumentDefaultsHelpFormatter)
    ap.add_argument("--input", type=Path, default=RESULTS, help="原始 *_raw.csv 所在的目录")
    ap.add_argument("--out", type=Path, help="输出目录，拒绝覆盖已有报告。省略时随附 results 只读，"
                                            "自测数据写回输入目录")
    ap.add_argument("--sizes", type=parse_sizes, default=Q, metavar="Q1,Q2,...",
                    help="与采集时次序一致的 q，2 到 1024，含五进程试验则至少为 8")
    ap.add_argument("--seed", type=int, default=410000, help="主试验的起始种子")
    ap.add_argument("--runs", type=int, default=20, help="表 3 和表 4 每个 q 的试验次数")
    ap.add_argument("--local-runs", type=int, default=10, help="每个 q 的五进程请求数，0 表示跳过该组")
    ap.add_argument("--plot", action="store_true", help="同时绘制 PNG 和 PDF，需安装 Matplotlib")
    args = ap.parse_args()
    try:
        dest = args.out or args.input
        readonly = args.out is None and args.input.resolve() == RESULTS.resolve()
        if readonly and args.plot:
            ap.error("随附 results 默认只读。请用 --out 新目录保存图表。")
        groups = audit(args.input, args.runs, args.seed, args.local_runs, args.sizes)
        stats, flags = summarize(groups)
        names = [name for name in NAMES if (name, args.sizes[0]) in groups]
        for name in names:
            print(name, "checked", sum(len(groups[name, q]) for q in args.sizes), "rows")
        print(f"Found {len(flags)} IQR flags across all metrics. All samples retained.")
        if readonly:
            print("审查完成。随附 results 保持只读，可用 --out 新目录导出。")
            return

        files = ["summary.csv", "iqr_flags.csv", "sizes.csv", "measurements.pdf", "measurements.png"]
        files.extend(name + ".csv" for name in NAMES)
        for file in files:
            target = dest / file
            if target.exists() or target.is_symlink():
                ap.error(f"已有报告 {target}，请使用 --out 新目录。")
        if dest.resolve() != args.input.resolve() and any(dest.glob("*_raw.csv")):
            ap.error(f"{dest} 中存在另一组原始文件，请使用 --out 新目录。")
        dest.mkdir(parents=True, exist_ok=True)
        if args.plot:
            plot(dest, stats, args.sizes)
        write(dest/"summary.csv", stats)
        write(dest/"iqr_flags.csv", flags, ["dataset","q","t","metric","trial","value_ms"])
        for name in names:
            write(dest/(name+".csv"), compare(stats, name, args.sizes))
        sizes = expected_sizes()
        write(dest/"sizes.csv", [dict(dataset=n, field=k, bytes=v)
                                  for n in NAMES[:2] for k,v in sizes[n].items()])
        print(f"统计结果已保存到 {dest}")
    except (ValueError, OSError, ImportError) as exc:
        ap.error(str(exc))


if __name__ == "__main__":
    main()
