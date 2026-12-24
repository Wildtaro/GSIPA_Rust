# GSIPA · Rust 实验指南

[结论与论文核对](REPRODUCTION.md) · [表 3](results/table3.csv) · [表 4](results/table4.csv) · [五进程补测](results/five_local.csv) · [性能图](results/measurements.pdf)

## 第一次运行

在 `GSIPA_Achieve/original_gsipa` 下执行。统一入口为 [run.py](run.py)。想用原始记录重建论文对照表，先执行 `audit`。想在自己的机器重新计时，先执行 `smoke`，再执行 `reproduce`。

```bash
python3 -B run.py --help
python3 -B run.py audit --no-plot
python3 -B run.py test
python3 -B run.py smoke
python3 -B run.py reproduce --help
```

| 任务 | 具体工作 | 默认规模 |
|---|---|---|
| `audit` | 只读输入，核验原始记录、重算并逐行对照汇总 CSV，另存图表 | 随附 150 条记录，6 张 CSV |
| `test` | 工作区全目标测试、Criterion 入口检查、Rust 小样本、Python 审查测试 | Rust 小样本 q=2、5、8，测试日志见 `run.log` |
| `smoke` | 从 Rust 采样到统计导出，含本地五进程 | q=8、16，每表各 1 轮，合计 6 条 |
| `paper` | 独立生成表 3 的 GSFC/GSIPA 与表 4 的 DT-VRF 数据 | 3 个 q × 20 轮 × 2 张表 = 120 条 |
| `reproduce` | 执行 `paper` 并测量表 5 的本机五进程流程 | 120 条主实验 + 30 条补测 |

使用 Python 3.8+。`audit --no-plot` 仅用标准库，出图需要 Matplotlib。新采样和 `test` 要求支持 v4 锁文件的 Cargo，统一用 release 和 `--locked`。存档使用 rustc/Cargo 1.97.1、Python 3.8.10、Matplotlib 3.1.2。用 rustup 安装的工具链可以先执行 `source "$HOME/.cargo/env"`，再执行 `cargo --version` 和 `rustc --version`。若系统仍指向 Cargo 1.75，请切换到已安装的新工具链。

## 复跑与调参

以下第一条列出完整命令，不编译、不运行、不创建输出。第二条按随附记录的规模和工作线程数重新采样，再用第三条对新样本独立重算。`runs/gs-full` 仅为示例，重复运行时换一个名字或省略 `--out`。

```bash
python3 -B run.py reproduce --dry-run
python3 -B run.py reproduce --sizes 128,512,1024 --runs 20 --jobs 30 \
  --seed 410000 --local-runs 10 --out runs/gs-full
python3 -B run.py audit --input runs/gs-full
```

| 参数 | 控制内容 |
|---|---|
| `--sizes 128,512,1024` | 按此顺序测试 q。用逗号分隔，不重复。单做表 3、4 可取 2 至 1024。含五进程时 q 至少为 8。表 4 和五进程固定 t=⌊q/2⌋+1 |
| `--runs 20` | 表 3、表 4 每个 q 各自的独立试验数 |
| `--jobs 30` | 主实验并行试验数。默认取 30 与可用逻辑 CPU 数的较小值。单次试验内部串行，五进程数量固定 |
| `--seed 410000` | 主实验起始种子。各轮按 q 的输入顺序交替分配表 3 和表 4 的种子，调换 q 顺序会改变对应的输入 |
| `--local-runs 10` | 每个 q 的本机五进程请求数。`0` 跳过，等同于 `paper`。此项上限 1,000,000 |
| `--archive-cpus` | 可选。Linux 上用 `taskset` 将主实验限定在 2 至 60 的偶数编号 CPU，五进程限定在 0 和 62。需有相同可用编号 |
| `--offline` | Cargo 只用本机依赖缓存。首次下载依赖时省略 |
| `--no-plot` | 仍保存并核验 CSV，跳过 PNG 和 PDF |

五进程使用同机管道，每个 q 复用一份登记表。登记种子为 `811000 + q`，请求种子为 `1000000000 + 1000000 × q + 轮次`，轮次从 1 开始。`--seed` 仅改变主实验。表 5 补测不含跨机网络延迟。

### 普通笔记本与自选维度

```bash
# 缩小 q、降低并发，同时检查本机五进程
python3 -B run.py reproduce --sizes 8,16,128 --runs 2 --jobs 4 --local-runs 1

# 只做表 3、4，独立选择较小的 q 和种子
python3 -B run.py paper --sizes 2,5,8 --runs 3 --jobs 1 --seed 500000 --no-plot
```

q=1024 时，仅结构化消息就包含超过一百万个 G₁ 元素，每个并发的大任务需要约 150 MiB 以上内存。资源有限时优先把 `--jobs` 降到 1 至 4，保留轮数和 q。原机主实验约 611 秒，五进程补测约 433 秒，详见[运行日志](results/logs/run.log)。在原机复用 CPU 集合时可在完整命令末尾加 `--archive-cpus`。计时还会受系统负载、编译版本和调度影响。

## 如何核对结果

默认写入 `runs/时间戳_任务名/`。指定的 `--out` 可以不存在或为空，不能位于随附的 `results/` 内。参数写入 `run.json`，命令、版本和输出写入 `run.log`。`status` 为 `passed` 才表示整个任务成功。输入目录和输出目录应分开。

| 文件 | 读法 |
|---|---|
| `table3_raw.csv`、`table4_raw.csv`、`five_local_raw.csv` | 逐次记录，时间以 ns 保存。最后一份仅在补测时生成 |
| `table3.csv`、`table4.csv`、`five_local.csv` | 各规模的算术均值及论文对照。自选 q 缺少原文数据时对照列留空 |
| `summary.csv`、`sizes.csv`、`iqr_flags.csv` | 先看每组轮数、字节数，再比较均值、中位数、P05、P95。离群观测仅标记，全部保留 |
| `measurements.png`、`measurements.pdf` | 基于表 3、4 的六个性能面板 |

`audit --input` 指向含 `run.json` 和原始 CSV 的采样目录。入口自动取回当次参数。正常复核比较同一批原始数据重算的 CSV，忽略换行格式，不比较图片时间戳。若只剩原始 CSV 和 `run.json`，可加 `--raw-only` 跳过已有统计对照。无 `run.json` 时按随附完整参数读取。随附工程和同级原论文可在工程根目录用 `sha256sum -c results/SHA256SUMS` 检查。

## 源码定位

本工程用 Rust、arkworks 0.4 和 BLS12-381 复现 [Mir 等人的论文](<../Mir 等 - 2025 - Constant-Size Inner Product Arguments for Group-Scalar Relations, Dynamic Threshold VRFs, and More.pdf>)。固定种子仅用于实验。

| 位置 | 内容 |
|---|---|
| [gsipa-core](crates/gsipa-core/src/) · [gsfc](crates/gsfc/src/) · [gsipa](crates/gsipa/src/) · [dtvrf](crates/dtvrf/src/) | 公共参数、Scheme 1、3 和 4 |
| [主采样器](crates/benchmarks/src/main.rs) · [五进程采样器](crates/benchmarks/examples/five_local.rs) | 两个 Rust 入口都支持 `--help` |
| [分析脚本](scripts/analyze.py) · [测试](scripts/) | 逐次审查、按组统计、论文对照与绘图 |
| [微基准](crates/benchmarks/benches/) | 例如 `GSIPA_MICRO_Q=128 cargo bench --locked -p benchmarks --bench gsipa_bench`。微基准会重用输入，请与主实验分开解读 |

## 接口变化

- `Message` 只含公开的 m0、m1 和 tags。私有标量由 `msg_gen` 单独返回。可选 `Trapdoor` 仅含 Scheme 1 指定的缺失幂。
- 外部结构化消息使用 `gsfc::commit_checked` 或 `dtvrf::register_checked`。对本地生成或已检查的消息，使用 `gsfc::commit`、`dtvrf::prepare_registry`。
- 公开 b 固定时，可以一次 `gsfc::prepare_b` 后重用 `gsfc::verify_prepared`。更换 b 要重新预计算。GSIPA 可直接用 `Statement` 和 `verify_statement`。
- DT-VRF 的注册公钥、私钥和验证键已拆分，旧聚合对象与当前编码不兼容。见 [求值与聚合示例](crates/dtvrf/tests/dtvrf_integration.rs)。研究用正常流程和性能测试没有验证安全性定理。
