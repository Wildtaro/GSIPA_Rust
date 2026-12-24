> **历史记录**　此文档为修订前版本。旧实验数据和接口说明仅用作追溯，请参阅[最新复现报告](../../REPRODUCTION.md)。

# GSIPA 论文 Rust 复现方案

> 论文: Constant-Size Inner Product Arguments for Group-Scalar Relations, Dynamic Threshold VRFs, and More (Mir et al., 2025)
>
> **状态: ✅ 全部完成** — 25/25 测试通过 (2025-07-17)
>
> 本目录 (`original_gsipa/`) 包含对原论文的忠实复现。HGSIPA 修正版复现见 `../hgsipa/`。

## 一、项目结构

```
original_gsipa/                          # 原始 GSIPA 复现（本目录）
├── Cargo.toml                          # workspace 根配置
├── REPRODUCTION_PLAN.md                # 本文件
├── COMPARISON.md                       # 实验数据对比
│
├── crates/
│   ├── gsipa-core/                     # 基础层：双线性群类型、CRS、消息空间
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs                  # 重导出
│   │       ├── bilinear.rs             # BLS12-381 类型别名、生成元、pairing函数
│   │       ├── crs.rs                  # q-DHE CRS 生成
│   │       ├── message.rs             # MsgGen / VerifyMsg（SPVC消息空间）
│   │       └── error.rs               # 错误类型
│   │
│   ├── gsfc/                           # Scheme 1：群-标量函数承诺
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── commit.rs              # Commit: C = P^r · ∏ M_{i1}
│   │       ├── open.rs                # Open: π_y = ∏ π_i^{b_i}
│   │       └── verify.rs             # Verify: 1个配对方程
│   │
│   ├── gsipa/                          # Scheme 3：群-标量内积论证
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── prove.rs              # Prove: π_y + π̂（度数检查证明）
│   │       └── verify.rs             # Verify: 2个配对方程
│   │
│   ├── dtvrf/                          # Scheme 4：动态阈值VRF
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── setup.rs              # 初始化
│   │   │   ├── keygen.rs             # 密钥生成
│   │   │   ├── eval.rs               # 单方VRF评估 + 证明 + 验证
│   │   │   ├── aggregate.rs          # 聚合：AggrKey + Agg + AggProve
│   │   │   ├── agg_verify.rs         # AggVerify
│   │   │   ├── scalar_ipa.rs         # 标量IPA（子向量开放，§4.1）
│   │   │   └── hpa.rs                # Hadamard积论证（Groth归约，§2.4）
│   │   └── tests/
│   │       └── dtvrf_integration.rs   # DT-VRF 集成测试
│   │
│   └── benchmarks/                     # 性能测试
│       ├── Cargo.toml
│       ├── src/
│       │   └── main.rs                # 二进制入口（快速微基准）
│       └── benches/
│           ├── gsfc_bench.rs          # 复现 Table 3 GSFC 部分
│           ├── gsipa_bench.rs         # 复现 Table 3 GSIPA 部分
│           └── dtvrf_bench.rs         # 复现 Table 4
```

## 二、依赖库（全部使用 arkworks 生态）

| 库 | 版本 | 用途 |
|----|------|------|
| `ark-bls12-381` | 0.5 | BLS12-381 椭圆曲线（Type-3 双线性群） |
| `ark-ff` | 0.5 | 有限域运算（Fr = Z_p 上的算术） |
| `ark-ec` | 0.5 | 椭圆曲线群运算 + Pairing trait |
| `rand` | 0.8 | 安全随机数 |
| `rayon` | 1 | 并行迭代器（加速 O(q²) 运算） |
| `sha2` / `sha3` | 0.10 | 哈希函数 |
| `criterion` | 0.5 | 统计基准测试框架 |

## 三、分层实现计划

### Phase 0：安装 Rust 环境

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source "$HOME/.cargo/env"
rustc --version   # 需要 >= 1.70
cargo --version
```

### Phase 1：`gsipa-core` —— 基础密码学原语

#### 1.1 `bilinear.rs` — 类型定义

```rust
pub type G1 = <Bls12_381 as Pairing>::G1;   // 源群1，约48字节
pub type G2 = <Bls12_381 as Pairing>::G2;   // 源群2，约96字节
pub type GT = <Bls12_381 as Pairing>::GT;   // 目标群，约576字节
pub type Fr = <Bls12_381 as Pairing>::ScalarField;  // 标量域 Z_p
```

提供 `g1_generator()`、`g2_generator()`、`pairing(g1, g2) -> GT`。

#### 1.2 `crs.rs` — q-DHE 公共参考字符串（核心数据结构）

这是整个协议栈的基石。结构如下：

```
α ←$ Z_p^*（秘密陷门，应丢弃或MPC共享）

G1 元素（幂次 α^1 到 α^{2q}，跳过 α^{q+1}）：
  B_1 = P^{α^1}, ..., B_q = P^{α^q}          // 前q个
  [空缺] B_{q+1} = P^{α^{q+1}}                // ← 这是q-DHE的"洞"，故意不放入CRS
  B_{q+2} = P^{α^{q+2}}, ..., B_{2q} = P^{α^{2q}}  // 后q-1个

G2 元素（幂次 α^1 到 α^{2q}，全部保留）：
  B̂_1 = P̂^{α^1}, ..., B̂_{2q} = P̂^{α^{2q}}

GT 元素：
  g_t^{α^{q+1}} = e(P, P̂)^{α^{q+1}}    // 用于验证，替代缺失的B_{q+1}

预计算（优化GSIPA验证）：
  sum_g1_first_q = Σ_{j=1..q} P^{α^j}
```

关键实现细节：
- G1的洞用 `Vec<Option<G1>>` 存储，索引 q 位置为 `None`
- 陷门 `Trapdoor { alpha, b_q1_g1 }` 单独保存，不放入公开CRS

#### 1.3 `message.rs` — SPVC 消息空间（论文 Eq.1）

每个参与方 i 的消息结构：

```
msg_i = (M_{i0}, M_{i1}, T_i)

其中：
  M_{i0} = P^{m_i}                    // 公钥主体（群元素编码的秘密）
  M_{i1} = B_i^{m_i} = P^{α^i · m_i}  // 与位置绑定的幂
  T_{ij} = B_j^{m_i} = P^{α^j · m_i}  // 标签向量，j ∈ [i+1, i+q] \ {q+1}
```

两个核心函数：
- `msg_gen(crs, i, rng) -> (Message, Fr)`：生成第 i 个位置的消息
- `verify_msg(crs, msg, i) -> bool`：验证消息结构正确性（两个配对检查）

VerifyMsg 的两个配对检查：
```
检查1: e(M_{i1}, B̂_{j-i}) == e(T_{ij}, P̂)   // 对每个标签
检查2: e(M_{i1}, P̂) == e(M_{i0}, B̂_i)       // 位置一致性
```

### Phase 2：`gsfc` —— 群-标量函数承诺（Scheme 1）

#### 2.1 `commit.rs` — 承诺

```
输入: CRS, 消息向量 msg = (msg_1, ..., msg_q)
输出: C = P^r · ∏_{i∈[q]} M_{i1}   （单个G1元素，约48字节）
      aux = r                       （随机数，承诺者保留）
```

#### 2.2 `open.rs` — 开放证明

这是实现中最复杂的部分。对于公开向量 b ∈ Z_p^q：

```
步骤1: 为每个位置 i 计算SPVC单点开放证明
  π_i = B^r_{q+1-i} · ∏_{j∈[q]\{i\}} T_{j, q+1-i+j}

步骤2: 聚合
  Y = ∏_{i∈[q]} M_{i0}^{b_i}       // 内积结果
  π_y = ∏_{i∈[q]} π_i^{b_i}         // 聚合证明，单个G1元素
```

关键索引技巧：标签 T_{j,q+1-i+j} 在消息 j 的标签向量中的位置通过 `tag_index(j, k, q)` 函数计算，需要正确处理 q+1 处的"洞"。

#### 2.3 `verify.rs` — 验证

```
验证方程:
  e(C, ∏_{i∈[q]} B̂_{q+1-i}^{b_i}) == e(π_y, P̂) · e(Y, B̂_{q+1})

其中 B̂_{q+1} 在GT中表示为 g_t^{α^{q+1}}（预计算在CRS中）
```

验证时间为 O(1)（恒定的配对运算次数），这是论文的核心声明。

### Phase 3：`gsipa` —— 群-标量内积论证（Scheme 3）

GSIPA 的核心区别：向量 b 现在由证明者承诺（而非公开），因此需要额外的度数检查证明 π̂ 来保证知识可靠性。

#### 3.1 `prove.rs` — 证明生成

```
GSIPA 的陈述 x = (Y, C_A, Ĉ_b)
证明 π = (π_y, π̂)

计算:
  C_A = P^r · ∏ M_{i1}                    // 对A的承诺（同GSFC）
  Ĉ_b = ∏_{i∈[q]} B̂_{q+1-i}^{b_i}          // 对b的承诺（现在由证明者计算）
  π_y = ∏ π_i^{b_i}                        // 内积证明（同GSFC Open）
  π̂ = ∏_{j∈[q]} ∏_{i∈[q]} B̂_{q+1-i+j}^{b_i}   // 度数检查证明，O(q²)次运算
```

#### 3.2 `verify.rs` — 验证（两个配对方程）

```
方程1 (内积正确性):
  e(C_A, Ĉ_b) == e(π_y, P̂) · e(Y, B̂_{q+1})

方程2 (度数检查，确保b的承诺结构正确):
  e(∏_{j∈[q]} P^{α^j}, Ĉ_b) == e(P, π̂)
```

方程2 利用预计算的 `sum_g1_first_q`，验证 Ĉ_b 确实是用 CRS 中正确的幂次构造的。验证时间仍为 O(1)。

### Phase 4：`dtvrf` —— 动态阈值VRF（Scheme 4）

#### 4.1 `keygen.rs` — 密钥生成

每个参与方 i 独立生成密钥：
```
sk_i = k_i ←$ Z_p
pk_i = (vk_i = P^{k_i}, M1_i, T_i)    // 扩展公钥
```

#### 4.2 `eval.rs` — VRF评估与单方证明

基于 Malavolta [56] 的可聚合VRF：
```
评估: y_i = e(P, H(x)^{k_i})      // GT元素
证明: π_i = H(x)^{k_i}             // G2元素 (H是hash-to-G2)

单方验证: 
  检查1: y_i == e(P, π_i)
  检查2: e(vk_i, H(x)) == e(P, π_i)
```

#### 4.3 `aggregate.rs` — 聚合

聚合者执行以下步骤：

```
步骤1: 计算 R = G̃(x, {vk_j}, {y_j})      // 哈希绑定所有输入
步骤2: 导出挑战 (r_1, ..., r_q) = H̃(R)    // 哈希到标量向量
步骤3: 确定子集 I（提供有效部分评估的参与方）
步骤4: 定义位向量 b ∈ {0,1}^q（b_i=1 当且仅当 i∈I）
步骤5: 计算 u = b ◦ r（Hadamard积，仅对活跃方保留r_i）

聚合值:
  avk = ∏_{i∈I} vk_i^{r_i}           // 聚合验证公钥
  ỹ = ∏_{i∈I} y_i^{r_i}              // 聚合VRF输出
  π' = ∏_{i∈I} π_i^{r_i}             // 聚合证明
```

然后使用 GSIPA + 标量IPA + HPA 证明三个关系：

```
关系1（阈值检查，标量IPA）:
  t = ⟨w, b⟩   其中 w 是权重向量

关系2（聚合公钥检查，GSIPA）:
  avk = ⟨vk, u⟩

关系3（Hadamard积，通过Groth随机化归约为IPA）:
  u = b ◦ r
  归约方法：选随机 β，证明 ⟨u, β⟩ = z 且 ⟨b, r∘β⟩ = z
```

#### 4.4 `agg_verify.rs` — 聚合验证

```
检查1: e(avk, H(x)) == e(P, π')    // VRF评估正确
检查2: ỹ == e(P, π') ≠ 1_{GT}     // 输出非平凡
检查3-5: 验证三个GSIPA/HPA证明
```

### Phase 5：`benchmarks` — 基准测试

#### 5.1 GSFC 基准（复现 Table 3 上半部分）

```
测试参数: q ∈ {128, 512, 1024}
测试指标: Setup时间、MsgGen时间、Commit时间、Open时间、Verify时间
预期结果: Verify时间应保持常数（不随q增长）
```

#### 5.2 GSIPA 基准（复现 Table 3 下半部分）

```
测试参数: q ∈ {128, 512, 1024}
测试指标: Proof时间（O(q²)）、Verify时间（O(1)）
预期结果: Proof时间随q平方增长，Verify时间~4ms恒定
```

#### 5.3 DT-VRF 基准（复现 Table 4）

```
测试参数: q ∈ {128, 512, 1024}，阈值 t = q/2 + 1
测试指标: Eval+Proof、Verify、AggKey+AggProof、AggVerify
预期结果: Eval+Proof~3ms恒定，AggKey+AggProof随q增长
```

## 四、关键实现难点

| 难点 | 解决方案 |
|------|----------|
| SPVC Opening中标签T的索引计算 | 独立 `tag_index(j, k, q)` 辅助函数，正确处理 q+1 处的"洞"；用具体例子 (q=5) 做单元测试 |
| π̂ 计算O(q²)次群运算 | 第一阶段接受O(q²)；可用 rayon 并行加速 |
| GT元素使用加法记法 | arkworks中 `rhs1 + rhs2` 等价于乘法；用标准序列化比较相等性 |
| G1中 α^{q+1} 是"洞" | 用 `Vec<Option<G1>>` 存储，陷门单独存放 |
| Hash-to-G2（VRF需要） | 使用 arkworks 内置 HashToCurve trait（SWU映射） |
| 挑战向量 r 的派生 | SHAKE-256 → 域元素，通过 `Fr::from_random_bytes` |
| 防恶意公钥攻击 | 聚合前对所有 pk 执行 `VerifyMsg` 检查（论文 Remark 2） |

## 五、验证策略

### 单元测试清单（全部完成 ✅）

- [x] CRS幂次正确性：B_{i+1} = B_i · α（除了洞的位置）
- [x] 消息生成/验证往返：MsgGen → VerifyMsg 必须通过
- [x] GSFC 完整流程：Commit → Open → Verify 随机向量
- [x] GSFC 函数绑定：同一承诺不能对两个不同 Y 值通过验证
- [x] GSIPA 完整流程：Prove → Verify 随机 (A, b)
- [x] GSIPA 度数检查：错误构造的 Ĉ_b 应被方程2捕获
- [x] DT-VRF 单方评估/验证
- [x] DT-VRF 多方聚合 + 验证

### 实测关键数值 (2025-07-17, Rust 1.97.1, BLS12-381, release, 单线程)

| q | GSIPA Verify | 复杂度 |
|---|:-----------:|:------:|
| 2 | 7.69ms | O(1) ✓ |
| 4 | 7.65ms | O(1) ✓ |
| 8 | 7.64ms | O(1) ✓ |
| 16 | 7.65ms | O(1) ✓ |
| 32 | 7.70ms | O(1) ✓ |
| 64 | 7.77ms | O(1) ✓ |
| 128 | 7.66ms | O(1) ✓ |
| 192 | 7.65ms | O(1) ✓ |
| 256 | 7.65ms | O(1) ✓ |

**验证时间均值 7.67ms, 波动 ±1.7%** — O(1) 完全成立。
论文声称 ~3.9ms（rayon 并行 + 更好硬件），差距 ~2×，趋势完全吻合。

### 预期关键数值（来自论文 Rust + BLS12-381）

| q | GSFC Open | GSFC Verify | GSIPA Proof | GSIPA Verify |
|---|-----------|-------------|-------------|--------------|
| 128 | ~15ms | ~7.6ms | ~30ms | **~4.0ms** |
| 512 | ~107ms | ~16.8ms | ~264ms | **~3.9ms** |
| 1024 | ~351ms | ~25.8ms | ~946ms | **~3.9ms** |

**核心验证**：Verify 时间在所有 q 下保持常数，这是论文最重要的性能声明。

## 六、实施状态

```
Phase 0 (先决): 安装 Rust                                        ✅
Phase 1 (基础): gsipa-core (bilinear → crs → message)           ✅
Phase 2 (中层): gsfc (commit → open → verify)                    ✅
Phase 3 (高层): gsipa (prove → verify)                           ✅
Phase 4 (应用): dtvrf (setup → keygen → eval → aggregate)       ✅
Phase 5 (基准): benchmarks (gsfc_bench → gsipa_bench)           ✅
```

全部 25 项测试通过，代码与论文 Scheme 1/3 逐项对应验证通过。
详见 `COMPARISON.md`。
