# HGSIPA 实现与手稿对照

[返回指南](../README.md) · [实验结果](../REPRODUCTION.md) · [手稿](../../HGSIPA_main_draft.pdf)

手稿采用乘法群记号，Rust 使用加法群记号。式中的乘积对应点相加，指数运算对应标量乘法。论文中的行和位置从 1 开始，Rust 切片从 0 开始。CRS 幂编号始终使用手稿编号。本工程实现 §3.2–§3.5 与附录 A.6、A.7 的正常计算和测试。文中的安全归约与 §3.1 的主张不属于这套实验的验证范围。

## 公共消息的生命周期

1. [CRS::generate](../crates/hgsipa-core/src/crs.rs) 要求 N≥2，采样非零 α。G₁ 的 0 至 2N 去掉 N+1，共 2N 个元素。G₂ 共 2N+1 个元素。初始化时一次计算标识，普通调用只收到公开 CRS。附录测试使用单独的 `generate_for_simulation`。
2. [generate_rows](../crates/hgsipa-core/src/message.rs) 生成 L 行公开消息，并将生成方标量放在单独的返回值中。公开消息只含 m0、m1、tags、u 及可选 v。模式取 Standard、Masked、Fold、MaskedFold，聚合使用 Standard。要求 1≤q≤N 和 L≥1，掩码要求 N≥3，Fold 还需 (L+1)(q+1)≤N。
3. `Prepared::new(&crs, &rows, mode)` 逐行验证长度和 C_A，按式 (4) 检查每个 m1、标签、U 及可选 V。此处逐对调用配对函数，未用随机抽样代替验收。全矩阵标签数至少为 128 时，工作线程数为可用逻辑 CPU 数、6 和 Lq 的最小值，包含调用线程。较小规模只用 1 个线程。
4. 验收对象以不可变借用保存 CRS 和消息，预计算标签偏移和有序摘要，Fold 同时计算 D_F。调用方无需另交缓存值。更改矩阵、顺序、CRS 或模式时重新验收。普通证明所需的 C_A 取自已校验的行。
5. 在线接口只需要验收对象、该关系所需的公开输入及各自的证明或见证。验证函数不遍历整份 CRS 或消息矩阵。聚合仍需读取 L 个公开载体和 L 个公开输出。掩码开口量由生成方本地保存，不进入证明。

### 标签索引

普通坐标 j 的标签集合为所有符合 i≠j 的 N+1−i+j。Fold 定义 τ_ℓ=1+ℓ(q+1)，在此基础上加入 j+τ_ℓ、N+τ_ℓ+j、N+1+τ_u−τ_ℓ+j（u≠ℓ）以及 2N−q+j。每个位置先排序再去重。实现按所有可能的非零行差生成跨行索引，测试则独立枚举有序行对并比较。式 (32d) 的跨行标签取自 u 行，系数取自 ℓ 行。掩码另附 V，其幂编号为 2N−1。

## 调用与编码

| 关系 | 生成 | 验证 |
|---|---|---|
| (6)、(12)–(20) | `hgsipa_zk::prove(&aux, &ck, &b, &mut rng)` | `hgsipa_zk::verify(&aux, &ck, &proof)` |
| (20a)、(20b) | `hgsipa_zk::masked::prove(&aux, &exact, &b, &mut rng)` 返回证明、承诺、开口量 | `hgsipa_zk::masked::verify(&aux, &commitment, &proof)` |
| (7)、(21)–(32) | `hgsipa_agg::prove(&aux, &outputs, &b, &mut rng)` | `hgsipa_agg::verify(&aux, &outputs, &proof)` |
| (7a)、(32a)–(32o) | `hgsipa_fold::prove(&aux, &m, &b, &mut rng)` 返回证明、输出、可选开口量 | `hgsipa_fold::verify(&aux, &output, &proof)` |

完整的可运行调用见[逐轮采样函数](../crates/benchmarks/src/lib.rs)。单证明和聚合按式 (11) 接收已给定的公开输出，实际证明函数不依赖消息生成方标量。聚合直接对共享 b 的有序声明生成一份证明。Fold 只给出一个双线性输出，普通版是生成元乘 mᵀAb，掩码版额外加 ρ₀B₁。两种掩码主流程分别实现 (H10) 和 (H17)。

[wire 模块](../crates/hgsipa-core/src/wire.rs) 以 arkworks 0.4 的压缩格式编码，解码要求消费完整输入并校验编码。G₁、G₂、Fr 各为 48、96、32 字节。各证明按下列顺序连续写入，不加入 Rust 内存对齐、调试数据和容器头。

| 类型 | 字段顺序 | 长度 |
|---|---|---:|
| SingleProof、AggProof | ca、cb_hat、pi_hi_hat、da、za、pi_eq | 368 B |
| FoldProof | ca_m、cm_hat、cf、pi_f_hi_hat、df_a、zf_a、pi_f_eq、cb_hat、pi_hi_hat、pi_bf_eq | 656 B |
| Fold 输出与证明 | output、FoldProof | 704 B |

单证明头部占前 144 B，余下 224 B。表 1 的单证明与聚合不另计已有的公开输出。掩码单证明若需传输新承诺，应额外加 48 B。传输编码不含本地开口量。Fold 的四个未压缩中间响应仅在证明方内部使用，在测试中独立检查。

## Fiat–Shamir 互操作约定

手稿给出了哈希域、输入和取值集合，没有规定完整字节协议。下列规则是本工程的版本化实现选择。兼容实现须采用相同约定。所有哈希用 SHA3-256。文本前缀为 ASCII，不带终止符。固定宽度整数用小端序，群元素和标量用上述压缩格式。

- CRS 标识按 `HGSIPA/crs/v1`、N 的 u64、全部公开 G₁、全部 G₂ 的顺序求摘要。各组内部按幂编号递增。
- 辅助输入摘要按 `HGSIPA/aux/v1`、CRS 标识、模式号 u8、q 和 L 的 u64、完整逐行消息求摘要。四种模式的编号依次为 0、1、2、3。每个坐标按 m0、m1、升序标签、U、可选 V 编码。各段长度由维度、模式和去重后的索引确定。
- 聚合的声明摘要按 `HGSIPA/Z/v1`、辅助输入摘要、依次排列的 L 个公开输出求摘要，见 [Evaluation](../crates/hgsipa-agg/src/lib.rs)。其余模式直接使用辅助输入摘要。单证明的输出和 Fold 的输出在各自公式指定的位置追加。
- [Transcript](../crates/hgsipa-core/src/transcript.rs) 的公共前缀为 `HGSIPA/v1`、域名长度 u8、域名、CRS 标识、声明摘要。下表列出后续字段。λ 向量按 u64 长度及依次排列的标量编码。行编号是从 1 起算的 u64。

| 公式 | 域 | 公共前缀之后的字段 |
|---|---|---|
| (14) | H_A | 输出、ca、cb_hat、pi_hi_hat、da |
| (15) | H_eq | (14) 的字段、za、c |
| (23) | H_row | cb_hat、pi_hi_hat、ℓ。λ₁ 固定为 1 |
| (27) | H_A | λ、cb_hat、pi_hi_hat、聚合 ca、da |
| (28) | H_agg | λ、cb_hat、pi_hi_hat、聚合 ca、加权公开输出、da、za、c |
| (32e) | H_F,A | D_F、cf、df_a |
| (32f) | H_F | ca_m、cm_hat、cf、pi_f_hi_hat、df_a、zf_a |
| (32j) | H_bf | (32f) 的字段、pi_f_eq、cb_hat、pi_hi_hat、输出 |

在完整输入后追加一字节槽号及从 0 开始的 u64 计数器，对拼接结果求摘要。单挑战用槽 0。三项系数分别用槽 1、2、3。若 32 字节不能直接解码为规范 Fr，递增计数器重新取样，三项系数还要排除零。没有把 0 替换成固定常量。

可用 Python 标准库核对 [independent_known_answers](../crates/hgsipa-core/src/transcript.rs) 中的编码器测试向量。此例只测试编码与取样，不表示完整的行声明。

```python
from hashlib import sha3_256
from itertools import count

p = 52435875175126190479447740508185965837690552500527637822603658699938581184513
data = b"HGSIPA/v1\x05H_row" + bytes([1])*32 + bytes([2])*32 + (42).to_bytes(8, "little")
for slot in range(4):
    for counter in count():
        raw = sha3_256(data + bytes([slot]) + counter.to_bytes(8, "little")).digest()
        x = int.from_bytes(raw, "little")
        if x < p and (slot == 0 or x != 0):
            print(x)
            break
```

## 实验边界

本项目用普通模式的真实输出和掩码模式的真实承诺测试附录模拟器的接口。模拟器测试只在 `cfg(test)` 下编译。实验核对的是接受结果、编码尺寸与计算行为，不用于证明分布不可区分、知识可靠性或困难假设。这里的常数规模指固定数量的协议运算，不是对实现的侧信道性质作出承诺。
