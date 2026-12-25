# HGSIPA 实验入口与调参

[工程说明](../README.md) · [实验结论](../REPRODUCTION.md) · [Python 入口](../run.py) · [Rust 采样器](../crates/benchmarks/src/main.rs) · [数据审查](../scripts/analyze.py)

## 先选任务

在 `GSIPA_Achieve/hgsipa/` 下执行。只核对归档数据时需要 Python 3.8 或更新版本。CSV 审查和 SVG 绘图都只用标准库。新采样与工作区测试需要支持当前锁文件的 Rust 和 Cargo，使用 release 与 `--locked`。若用 rustup 管理工具链，先确认终端选择了已安装的 stable，例如在 Bash 下执行 `source "$HOME/.cargo/env"`，再检查 `rustc --version` 和 `cargo --version`。已有完整 Cargo 依赖缓存时可给测试和采样命令加 `--offline`。

```bash
python3 -B run.py --help
python3 -B run.py audit
python3 -B run.py test
python3 -B run.py smoke
python3 -B run.py reproduce --dry-run
python3 -B run.py reproduce --help
```

| 命令 | 适用情形 | 成功条件 |
|---|---|---|
| `audit` | 在本机重新计算已有统计表，无需重做曲线运算 | 采样信息、原始文件摘要、记录内容和汇总表逐项一致 |
| `test` | 修改程序后先检查代码行为 | Rust 工作区所有目标与 Python 数据检查测试全部通过 |
| `smoke` | 几个小样本串起编译、生成、计时、校验、出图全流程 | 默认 5 个模式各两组，每组正式采样一次 |
| `reproduce` | 正式重做实验，可指定模式、维度和轮数 | 默认 35 组，每组 3 次预热、10 轮正式采样，共 350 条记录 |

`--dry-run` 仅显示任务计划，不运行任何子进程，也不建立输出目录。审查的预览需读取输入目录的采样信息和原始文件。正式执行时默认写入 `runs/<UTC 时间戳>_<任务>/`，运行前会打印完整路径。如果显式指定 `--out`，请选择不存在或空的目录。入口保护现有 `results/` 和审查输入，拒绝将输出放在它们内部。相对路径按调用时的当前目录解析。

## 重新采样

完整默认网格可直接运行下面第一条命令。第二条只核对该次采样，产生独立的统计表和图。再次执行第一条时换用新的目录名，或省略 `--out`。

```bash
python3 -B run.py reproduce --out runs/full
python3 -B run.py audit --input runs/full
```

如需把编译产物统一放到工程外部，可在终端设置 `CARGO_TARGET_DIR`。入口会从 Cargo 输出中读取实际可执行文件路径。

默认网格按下面的模式顺序分配种子。具体归档使用的参数以对应的 `run.json` 为准。只要参数和程序版本相同，改变并发数量不会重排输入种子或 CSV 行。并发负载、调度、处理器频率和编译环境都会影响耗时。

| 模式 | 对应计算 | 默认参数组 |
|---|---|---|
| `single` | 单证明 | N=256，L=1，q 从 4 倍增至 128 |
| `masked` | 掩码单证明 | 同 single |
| `aggregate` | 多行共用一个隐藏向量 | N=256，q=16，L 从 1 倍增至 16 |
| `fold` | 双线性折叠 | 9 个 (L,q) 组合，N=(L+1)(q+1)+2 |
| `masked_fold` | 掩码双线性折叠 | 同 fold |

### 常用参数

| 选项 | `reproduce` 默认值 | 含义 |
|---|---|---|
| `--modes` | 上表的 5 个模式 | 逗号分隔。选中的模式按给定顺序编号 |
| `--capacity` | 256 | 单证明和聚合的 N。要求 N≥2 且 q≤N，掩码单证明要求 N≥3 |
| `--sizes` | `4,8,16,32,64,128` | 两种单证明的 q，均为正整数 |
| `--aggregate-q` | 16 | 聚合每行的长度 |
| `--rows` | `1,2,4,8,16` | 聚合行数 L |
| `--folds` | `1x1,1x2,2x1,2x2,2x4,4x2,3x3,4x8,8x4` | 折叠维度，先 L 后 q，用字母 x 分隔 |
| `--slack` | 2 | 从式 (32a) 的最小容量增加多少。两种 Fold 各组自行计算 N，取 0 可测容量边界 |
| `--runs` | 10 | 单组正式轮数，至少 1 |
| `--warmup` | 3 | 单组预热轮数，取 0 可省略。预热不写入原始 CSV |
| `--jobs` | 8 与可用逻辑 CPU 数的较小值 | 同时运行的 Rust 采样进程上限。组间并行，单组各轮依序执行。消息校验阶段每进程最多 6 个线程，在线验证为单线程 |
| `--seed` | 520000 | 第一个参数组种子。其余按模式和维度列表顺序逐组加 1，限 u64。仅用于复现实验 |
| `--no-plot` | 默认出图 | 跳过 SVG，保留对原始数据和 CSV 的检查 |
| `--offline` | 默认由 Cargo 决定网络访问 | 只允许使用缓存依赖，不适用于纯本地的 `audit` |

`smoke` 接受相同的调参选项。默认 N=8、单证明 q=2,4、聚合 q=2 且 L=1,2、折叠维度 1x1,2x2、容量余量 0、单进程、不预热，每组 1 轮。所有列表元素必须唯一，每个维度至少为 1。

### 实用例子

```bash
# 仅跑单证明，固定 N 并改变 q，适合检查在线验证随 q 的变化
python3 -B run.py reproduce --modes single,masked --capacity 32 \
  --sizes 2,4,8,16,32 --runs 5 --warmup 1 --jobs 1

# 聚合模式固定 q，横向比较行数
python3 -B run.py reproduce --modes aggregate --capacity 32 \
  --aggregate-q 8 --rows 1,2,4,8 --runs 5 --jobs 2 --seed 830000

# 每组都取手稿规定的最小容量，同时考察两种 Fold
python3 -B run.py reproduce --modes fold,masked_fold \
  --folds 1x1,1x2,2x1,2x2,2x4,3x3,4x2 --slack 0 --runs 3 --warmup 1

# 资源有限时先用小网格检查全部路径
python3 -B run.py smoke --runs 2 --no-plot
```

看单次延迟时建议固定相同的 `--jobs`，优先使用 1。若只想快速核对功能，先减小 q 和 L。每个普通消息包的逐项检查就涉及 2q(q+1) 个配对项，q=128 时达到 33,024 个。完整验证会逐轮重新验收，耗时可能远高于在线验证。

### 复测一个已知参数组

从原始 CSV 找到该组的 `seed`，在单组命令中明确传入它，避免删减列表后种子随组序号改变。还需使用相同的预热数和维度。例如默认网格的第 3 组为单证明 q=16。

```bash
python3 -B run.py reproduce --modes single --sizes 16 --capacity 256 \
  --runs 10 --warmup 3 --jobs 1 --seed 520002
```

直接调用 Rust 接口时用位置参数 `模式 N q L 种子 正式轮数 预热轮数`。此途径只向标准输出写一个组的原始 CSV。需要汇总、图表和再次核对时建议使用 Python 入口。

```bash
cargo run --locked --release -p benchmarks --bin benchmarks -- single 256 16 1 520002 10 3
```

## 如何读数据

[采样程序](../crates/benchmarks/src/lib.rs) 为每组创建一份固定的公共消息矩阵。不同正式轮次更新见证和证明随机性。轮次用于研究同一矩阵上的重复请求，不能当作同样数量的独立公共矩阵实验。要观察不同公共矩阵造成的差异，改变 `--seed` 并保留各次目录。

| 文件 | 内容 |
|---|---|
| `run.json`、`run.log` | 任务、参数、时间、运行环境、命令和执行状态。新采样还记录源代码、二进制程序和原始数据的摘要。只有 `status=passed` 的采样可复核 |
| `raw.csv` | 每次正式采样一行。按计划顺序保存，含组种子、从 1 开始的轮次和整数纳秒。只在采样目录生成 |
| `summary.csv` | 每组一行。三项单次开销及各个逐轮指标的算术均值、中位数、P05、P95，单位 ms |
| `iqr_flags.csv` | 标记离群观测并注明指标和界限，单位 ns。只有表头表示没有标记 |
| `measurements.svg` | 以汇总数据绘制，横轴为毫秒对数刻度，点为中位数，线段为 P05 至 P95 |

- `setup_ns`、`generate_ns`、`prepare_ns` 分别表示组内公共参数生成、消息生成和首次预处理。三项只各测一次，每行重复记录相同数值，汇总时每组只取一次。
- `prove_ns` 为该轮证明生成。已完成消息预处理时的验证耗时记录在 `verify_ns`。重新验收消息和建立缓存再验证的耗时记录在 `full_ns`。后者使用现有 CRS 和消息，已包含一次在线验证。证明的编码与解码、独立参考输出的计算都在计时区间之外。
- `proof_bytes` 是按手稿字段编码的证明长度。普通与掩码单证明含头部，和聚合一样为 368 B。两种 Fold 各为 656 B，另计 `output_bytes=48`。单证明和聚合的输出计入已有的公开声明，`output_bytes=0`。汇总的 `payload_bytes` 为二者之和。掩码单证明若需一并发送新生成的承诺，另加 48 B，总计 416 B。
- `pairings` 对应在线验证中的配对调用，单证明和聚合为 4，两种 Fold 为 8。此列不计消息校验。所有记录都要求 `ok=true`。
- 分位数对升序样本在下标 (轮数−1)×概率处线性插值。至少 4 轮时，低于 Q1−1.5×IQR 或高于 Q3+1.5×IQR 的逐轮指标被标记。全部观测参与统计。只有 1 轮时，各分位数相同。

## 复核与排错

```bash
# 重算随附记录并与归档表格比较
python3 -B run.py audit --no-plot

# 只有采样元数据和原始 CSV 时，重建统计表
python3 -B run.py audit --input runs/full --raw-only

# 仅运行 Python 数据审查测试
python3 -B -m unittest discover -s scripts -v

# 独立检查随附的主实验和五个补测目录
python3 -B tests/check_archive.py
```

审查入口只读取已完成采样的 `run.json` 和 `raw.csv`，默认还读取两张已有统计表逐行比较。审查会核对原始 CSV 的 SHA-256，检查列名、计划维度、种子、轮次覆盖、重复、同组常量、时间为正、字节数、配对数及验证结果。即使指定 `--raw-only`，仍要求原始 CSV 与该次元数据中的摘要一致。请保存原始文件的编码和换行符。只有原始记录与元数据而缺少两张统计表时再用该选项。

若命令失败，先查看输出目录中的 `run.log` 和终端提示。下一次请换用新目录。更换 Rust 或 Python 版本后重新采样可能改变耗时。若目标仅是检查提供的统计量是否由同一批样本产生，直接执行 `audit`。


## 工程目录只读时

在只有读取权限的账户中，给 Cargo 和每次运行指定自己的可写路径。下例重用一个新建的临时目录，原始归档仍然只读。

```bash
work=$(mktemp -d)
export CARGO_TARGET_DIR="$work/target"
python3 -B run.py audit --out "$work/audit"
python3 -B run.py smoke --out "$work/smoke"
echo "$work"
```
