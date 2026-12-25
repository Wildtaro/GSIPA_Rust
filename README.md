# HGSIPA · Rust 复现实验

[手稿 PDF](../HGSIPA_main_draft.pdf) · [复现结论](REPRODUCTION.md) · [调参指南](docs/CLI.md) · [实现及编码](docs/PROTOCOL.md) · [汇总表](results/summary.csv) · [性能图](results/measurements.svg)

这里复现手稿第 3.2 至 3.5 节的单证明、共享见证聚合、双线性折叠和两种掩码输出。采用 Rust、arkworks 0.4 与 BLS12-381。需要查原始 GSIPA 的独立实验时，使用[同级工程](../original_gsipa/README.md)。

## 第一次运行

在本目录执行。**只核对随附的 350 条记录，运行 `audit` 即可**。Python 3.8+ 标准库可完成审查和出图。新采样需要支持 v4 锁文件的 Cargo 和对应的 Rust。随附实验使用 1.97.1。

```bash
cd /home/wildtaro/patric/GSIPA_Achieve/hgsipa
python3 -B run.py --help
python3 -B run.py audit
python3 -B tests/check_archive.py
python3 -B run.py reproduce --dry-run
```

已用 rustup 安装 Rust 时，在 Bash 中先执行 `source "$HOME/.cargo/env"`。若本机终端仍然选择系统 Cargo 1.75，见[本机离线配置](../../REPRODUCE.md#2-检查采样环境)。安装好依赖后可在测试和采样命令尾部加 `--offline`。新机器首次运行时需允许 Cargo 获取锁定依赖。工程目录只读时可指定[独立的工作目录](docs/CLI.md#工程目录只读时)。

```bash
rustc --version
cargo --version
python3 -B run.py test
python3 -B run.py smoke
python3 -B run.py reproduce --help
```

| 入口 | 任务和结果 |
|---|---|
| `audit` | 读取 [run.json](results/run.json) 和 [raw.csv](results/raw.csv)，核对原始文件摘要、参数覆盖、字节数、配对数、验证结果，重算并逐行对照汇总表和离群记录 |
| `test` | release 工作区全目标测试及 Python 审查脚本测试，详见 [测试日志](results/logs/test.log) |
| `smoke` | 五种模式各两组，每组一轮，验证从采样到出图的全过程 |
| `reproduce` | 默认 35 组，每组 3 次预热和 10 轮正式测量。每轮使用新见证和证明随机性，预热不进入汇总 |

## 重做随附实验

下列命令明确给出归档的轮数、起始种子和进程数。维度采用默认值。再次运行请换一个输出名，也可以省略 `--out`，由程序按 UTC 时间自动创建目录。

```bash
python3 -B run.py reproduce --jobs 8 --runs 10 --warmup 3 --seed 520000 --out runs/full
python3 -B run.py audit --input runs/full
```

| 模式 | 默认参数 | 常用选项 |
|---|---|---|
| `single,masked` | N=256，L=1，q=4、8、16、32、64、128 | `--sizes`、`--capacity` |
| `aggregate` | N=256，q=16，L=1、2、4、8、16 | `--aggregate-q`、`--rows` |
| `fold,masked_fold` | 9 组 L×q，N=(L+1)(q+1)+2 | `--folds`、`--slack`，用 0 测最小容量 |

单独运行一种模式时，`--seed` 指该次选取的第一组。要原样复测某组，取 [raw.csv](results/raw.csv) 里的组种子，并保留当时的预热次数。改变进程数不会改变种子分配。测得的毫秒数会受处理器负载影响。

```bash
# 笔记本先试小网格
python3 -B run.py reproduce --modes single,aggregate --capacity 32 --sizes 4,8,16 \
  --aggregate-q 8 --rows 1,2,4 --jobs 1 --runs 3 --warmup 1

# 只测 Fold，第一维是 L，第二维是 q
python3 -B run.py reproduce --modes fold,masked_fold --folds 1x1,2x2,4x2,2x4 \
  --slack 0 --runs 5 --jobs 2
```

大规模实验最耗时的部分是逐项复验消息。每个采样进程在预处理时最多使用 6 个线程，在线验证使用单线程。资源有限时先降低 `--jobs`，或减少单证明的 q。更多选项、默认值、输出保护及只重建统计的用法见[调参指南](docs/CLI.md)。

## 如何读结果

- [逐轮记录](results/raw.csv) 用整数纳秒。[汇总表](results/summary.csv) 用毫秒，报告均值、中位数、P05 和 P95。每组的参数生成、消息生成和初次预处理各只测一次。
- `verify_ns` 是已验收消息上的在线验证。`full_ns` 重新检查消息并建立缓存，再执行一次验证。两者都不含设置、消息生成和网络传输，不能直接相加。
- [单进程复测与容量补测](results/supplement/) 另有 130 条记录，未混入主实验。独立核对脚本 `tests/check_archive.py` 专门检查随附的全部 480 条记录。
- [离群记录](results/iqr_flags.csv) 保留全部标记，所有样本都参与统计。[SVG 图](results/measurements.svg) 由同一批数据生成。
- `results/` 存放本次定稿，`runs/` 在有新实验时按需创建。已存在且非空的输出目录不会被覆盖。可在此目录执行 `sha256sum -c results/SHA256SUMS` 核对随附工程、手稿和结果。

## 源码导航

| 模块 | 入口 |
|---|---|
| [hgsipa-core](crates/hgsipa-core/src/) | CRS、公共消息生成、`Prepared::new` 预处理、挑战编码和压缩读写 |
| [hgsipa-zk](crates/hgsipa-zk/src/) | 普通和掩码单证明，公共消息与预期输出由验证方提供 |
| [hgsipa-agg](crates/hgsipa-agg/src/) | 一组按序排列的公开输出，共用一个隐藏向量 |
| [hgsipa-fold](crates/hgsipa-fold/src/) | 两个隐藏向量对应一个公开输出或掩码承诺 |
| [benchmarks](crates/benchmarks/src/lib.rs) | 独立参考值、计时范围、验证断言和逐轮 CSV |
| [run.py](run.py) · [scripts](scripts/) | 任务编排、数据复核、图表与 Python 测试 |

固定种子用于实验。测试中的模拟器只在测试配置下编译。功能通过、字段大小和配对次数的观察不能单独证明手稿中的密码学安全性结论。
