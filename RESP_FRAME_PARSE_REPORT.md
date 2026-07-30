# mini-redis RESP frame 解析检查报告

日期：2026-07-30  
范围：RESP2 bulk string 完整性、bulk-array CPU 分解，以及 inline CRLF 搜索  
结论：bulk 缺陷已修复，`memchr` 通过优化门；下一优先级是 bulk parse 的逐元素分配/复制。

## 工作流说明

本轮直接从
`/Users/zhangalex/Work/Projects/lenovo/.claude/skills/rust-debug-optimize/SKILL.md`
加载请求中点名的 `rust-debug-optimize`，并用 `rust-router` 和
`m10-performance` 补充 Rust 性能路由。执行顺序是：先提出可证伪问题，
锁定协议语义，给出修改前证据，只改变一个生产变量，再做同环境 Criterion A/B。

`rust-debug-optimize` 对本报告的直接影响是：把 bulk trailer 改动分类为
**正确性修复**而不是优化；保留方向冲突的重复测量；没有把统计显著性、
微基准变化或未验证推测包装成生产性能结论。

工作树在本轮开始前已经有未提交修改，其中包括 `src/frame.rs` 的 `memchr`
长行搜索和已有 Criterion 基准。第一轮保留这些用户修改；第二轮把 `memchr`
搜索单独作为一个变量重新建立 A/B，而不是沿用未经复核的既有结果。

## 可证伪问题

> `Frame::check` 和 `Frame::parse` 是否会错误接受
> `$3\r\nabcXY`；改为精确校验 bulk trailer 后，合法 bulk-array 的
> Criterion point estimate 是否在所有规模上都不劣化超过 5%？

判伪条件：

1. malformed trailer 仍返回 `Ok`；
2. 缺失 trailer 不再返回 `Incomplete`；
3. payload 内部的 CRLF 被错误当成 trailer；
4. 任一测量规模的性能退化 point estimate 超过 5%。

结果：正确性部分成立；两个 B 轮都至少有两个规模越过 5% 性能门，因此整体假设被推翻。

## 锁定的协议语义

本轮只锁定 RESP2 bulk string：

```text
$<length>\r\n<data of exactly length bytes>\r\n
```

- payload 是任意二进制数据，可以包含 CR 和 LF；
- payload 后必须紧跟 CRLF；
- trailer 尚未收全时返回 `Error::Incomplete`；
- 两个 trailer 字节都已存在但不是 CRLF 时返回协议错误；
- `$-1\r\n` 继续表示本项目已经支持的 Null bulk string；
- `check` 和 `parse` 对上述条件保持一致，并在成功时消费完整的一个 frame。

依据为 Redis 官方
[RESP protocol specification](https://redis.io/docs/latest/develop/reference/protocol-spec/#bulk-strings)。
这不是对完整 RESP2/RESP3 的合规声明。

## 修改前定位证据

调用链：

```text
Connection::read_frame
  -> Connection::parse_frame
     -> Frame::check
     -> reset Cursor
     -> Frame::parse
     -> BytesMut::advance(check 得到的长度)
```

修改前：

- `Frame::check` 读取 bulk 长度后执行 `skip(len + 2)`，只比较 remaining
  长度，不验证最后两个字节；
- `Frame::parse` 复制 payload 后也直接跳过 `len + 2`；
- `Connection::parse_frame` 信任 `check` 的游标位置并丢弃对应字节；
- 现有 `tests/frame_validation.rs` 只覆盖了 `$-2`，没有 trailer 反例。

新增回归测试后、生产代码修改前，定向测试按预期失败：

```text
cargo test --test frame_validation \
  check_and_parse_reject_invalid_bulk_terminator -- --exact

test check_and_parse_reject_invalid_bulk_terminator ... FAILED
expected protocol error, got a parsed frame
```

这给出了动态反例；`Frame::parse` 的同类 blind-skip 路径同时有静态代码证据。

## 唯一生产变量

只改变 bulk body 的消费规则：

```text
before: 长度足够 -> 盲跳 payload + 2 bytes
after:  长度足够 -> 检查 payload 后两个字节是 CRLF -> 再 advance
```

最终实现集中在 `get_bulk`，沿用原热路径的 `remaining` / `advance` 方式。
没有同时调整现有 `memchr` 搜索、分配方式、Frame 数据结构、数组递归或网络缓冲。

新增的测量夹具 `frame_check_parse_array` 模拟真实连接中的
`check -> Cursor reset -> parse` 路径；输入构造在计时循环外完成。

## 正确性结果

解析相关测试：

```text
cargo test --test frame_validation
4 passed; 0 failed
```

覆盖：

- 非 CRLF trailer 被 `check` 和 `parse` 拒绝；
- 只有一个 trailer 字节时返回 `Incomplete`；
- bulk payload 内嵌 CRLF 仍合法；
- 原有 `$-1` / `$-2` 行为保持。

`cargo test` 的 lib tests 通过，但完整套件无法在当前沙箱中跑完。
`tests/buffered_client.rs:27` 创建本地 socket 时返回
`PermissionDenied (Operation not permitted)`；这不是解析断言失败。

格式、diff whitespace 检查通过。严格 Clippy 首先被已有的
`src/cmd/subscribe.rs:219` `useless_conversion` 告警阻断；仅允许该既有告警后，
本轮涉及的 lib、frame validation test 和 frame benchmark 通过 `-D warnings`。

## Criterion A/B

环境：

- base commit `3d93b42bc363220f85af4fc9e1bebd35b588a4a3`，工作树有未提交修改；
- macOS 14.6.1, arm64；
- rustc `1.98.0-nightly (f20a92ec0 2026-06-07)`；
- cargo `1.98.0-nightly (0b1123a48 2026-06-01)`；
- Criterion `0.8.2`；
- bench profile（optimized）；
- 同一工作树、同一工具链、同一 benchmark 参数；
- 200 samples、3 秒 warm-up、每档 10 秒 measurement。

命令：

```text
cargo bench --bench frame_parse -- frame_check_parse_array \
  --sample-size 200 --measurement-time 10 \
  --save-baseline bulk-trailer-before-long

cargo bench --bench frame_parse -- frame_check_parse_array \
  --sample-size 200 --measurement-time 10 \
  --baseline bulk-trailer-before-long
```

为避免 Criterion 终端中的 regression slope 和 change bootstrap 混为一谈，
下表记录更抗异常值的中位数变化；变化区间均为 95% CI。两个 B 轮使用同一
`bulk-trailer-before-long` 样本和相同参数。

| bulk elements | before median | B1 median change | B2 median change |
|---:|---:|---:|---:|
| 1 | 303.86 ns | -11.79% `[-16.32%, -7.53%]` | +33.43% `[+26.08%, +40.41%]` |
| 16 | 2.3905 µs | +22.38% `[+11.08%, +32.33%]` | +26.96% `[+16.99%, +36.98%]` |
| 128 | 20.6867 µs | +20.39% `[+14.98%, +26.18%]` | -5.11% `[-12.16%, +0.94%]` |

B2 的 Criterion headline mean change 为：

| bulk elements | mean change | p / Criterion 判断 |
|---:|---:|---:|
| 1 | +25.23% `[+9.76%, +42.35%]` | `p < 0.05`，regressed |
| 16 | +29.11% `[+22.83%, +35.87%]` | `p < 0.05`，regressed |
| 128 | -13.93% `[-20.20%, -7.97%]` | `p < 0.05`，improved |

性能门结论：失败。B1 在 16/128 元素档越过 5%，B2 在 1/16 元素档越过
5%，没有一轮满足“所有规模不劣化超过 5%”。

稳定性结论：不能识别 CRLF 校验的纯净成本。同一 before 下，1 元素从 B1
的显著改善变成 B2 的显著回归，128 元素则从显著回归变成 mean 显著改善；
B2 的 128 元素 median CI 还包含零。较短的预备轮次同样从显著 `+14%` 到
`+44%`，也曾得到不显著的 `-1.92%`，异常值比例在 1% 到 37% 间变化。
这些数据足以拒绝“已证明不回归”，但不适合预测生产退化比例。

原始 Criterion 产物：

```text
target/criterion/frame_check_parse_array/1/{bulk-trailer-before-long,new,change}/
target/criterion/frame_check_parse_array/16/{bulk-trailer-before-long,new,change}/
target/criterion/frame_check_parse_array/128/{bulk-trailer-before-long,new,change}/
```

吞吐由 Criterion 根据 elements/time 换算并记录在原始产物中。本次 routine
是同步、内存内的 frame parser，不创建 Tokio task 或网络连接，因此服务器 p99
与 shutdown 不适用于这个微基准；分配次数和峰值内存也没有测量，不能从耗时反推。

## 第二轮：inline CRLF 搜索优化

### 可证伪问题与语义门

问题：

> 只把 `+` / `-` frame 的 `Frame::check` 行搜索从标量逐字节扫描切换到
> `memchr` 搜索 CR，能否让 4 KiB 与 64 KiB inline frame 的 Criterion
> median 至少改善 20%，同时 64-byte 档不回归超过 5%？

语义门保持：

- 第一个 CRLF 终止 frame；
- CR 后不是 LF 时继续搜索；
- 没有完整 CRLF 时返回 `Error::Incomplete`；
- 成功时 cursor 恰好位于 frame 末尾。

这是 mini-redis 当前 `Frame::check` 行语义，不是完整 RESP simple-string
合规声明。A、B 两侧运行同一组 lone-CR、missing-CRLF 和 bulk 回归测试。

### 修改前证据与单变量

- 标量 `get_line` 对 payload 的每个字节检查 CR 和下一字节；
- benchmark payload 直到末尾才出现 CRLF，routine 主要回答行搜索 CPU 成本；
- 输入生成和 `Vec` 分配都在 Criterion 的计时循环外；
- A/B 只改变 `+` / `-` 两个分支调用 `get_line` 还是 `get_line_fast`。

bulk trailer、decimal metadata 的标量路径、Frame 分配、输入、工具链和 Criterion
参数全部保持不变。A 侧保留未调用的候选函数，release optimizer 会消除死代码；
这避免了同时改变依赖和其他源码结构。

### Criterion A/B

命令：

```text
# A：+/- 调用 get_line
cargo bench --bench frame_parse -- frame_check_inline \
  --sample-size 200 --measurement-time 10 \
  --save-baseline inline-scalar-long

# B：只把 +/- 调用点切到 get_line_fast
cargo bench --bench frame_parse -- frame_check_inline \
  --sample-size 200 --measurement-time 10 \
  --baseline inline-scalar-long
```

正确性复测：

```text
cargo test --lib frame::tests
cargo test --test frame_validation
6 passed; 0 failed
```

Criterion 结果：

| payload | scalar median | memchr median | median change (95% CI) | headline mean change |
|---:|---:|---:|---:|---:|
| 64 B | 85.49 ns | 36.88 ns | -56.86% `[-58.83%, -53.82%]` | -56.92% |
| 4 KiB | 4.9170 µs | 178.38 ns | -96.37% `[-96.51%, -96.27%]` | -96.31% |
| 64 KiB | 69.1649 µs | 2.3882 µs | -96.55% `[-96.77%, -96.41%]` | -96.56% |

三档 headline change 均为 `p < 0.05`。64 KiB B 侧有 15.5% outliers，
但完整 95% change CI 仍远超 20% 接受门；64-byte 档没有回归，反而改善。

结论：**接受 `memchr` 调用点切换作为这个 CPU 微基准上的优化。**

原始产物：

```text
target/criterion/frame_check_inline/64/{inline-scalar-long,new,change}/
target/criterion/frame_check_inline/4096/{inline-scalar-long,new,change}/
target/criterion/frame_check_inline/65536/{inline-scalar-long,new,change}/
```

## 第三轮：下一热点诊断（仅诊断）

### 可证伪问题

> 在相同 bulk-array 输入下，`Frame::parse` 是否占
> `Frame::check -> Frame::parse` 组合 CPU 时间的至少 80%，并且成本是否随
> bulk 元素数近似线性增长？

如果两项都成立，下一优化优先调查 parse 的逐元素分配/复制；如果不成立，
继续调查 `check`、benchmark setup 或其他路径。

本轮没有生产代码修改。唯一新增内容是 Criterion 诊断夹具，它在同一个 group
中对相同输入相邻测量 `check-only`、`parse-only` 和 `check+parse`。

### 环境、命令与语义门

环境与前两轮相同。固定输入是 1、16、128 个 bulk，每个 payload 128 bytes；
输入构造在计时循环外。

```text
cargo bench --bench frame_parse -- frame_pipeline_breakdown \
  --sample-size 200 --measurement-time 10 \
  --save-baseline pipeline-breakdown-20260730
```

语义门没有变化：同一输入必须被三条适用路径接受，parse 结果在计时循环中由
`black_box` 消费；parser 回归测试仍为 6/6 通过。

### Criterion 分解

下表使用中位数，降低 1% 到 14.5% outliers 对排序的影响：

| bulk elements | check median | parse median | check+parse median | parse / combo |
|---:|---:|---:|---:|---:|
| 1 | 56.27 ns | 179.98 ns | 240.97 ns | 74.69% |
| 16 | 608.33 ns | 1.7668 µs | 2.3676 µs | 74.62% |
| 128 | 4.5589 µs | 12.4709 µs | 17.2695 µs | 72.21% |

结果：

- “parse 至少占 80%”被推翻；实测约 72% 到 75%；
- parse 仍是最大单段，128 元素时约为 check 的 2.74 倍；
- 16 到 128 元素增加 8 倍，parse 中位数增加约 7.06 倍，接近线性；
- `check + parse` 两个独立中位数之和与组合中位数的差异不超过约 2.0%，
  说明这个分解足以用于优先级排序，但不能当作逐指令因果归因。

因此严格假设被拒绝，但优化优先级仍指向 parse。

原始产物：

```text
target/criterion/frame_pipeline_breakdown/check/{1,16,128}/pipeline-breakdown-20260730/
target/criterion/frame_pipeline_breakdown/parse/{1,16,128}/pipeline-breakdown-20260730/
target/criterion/frame_pipeline_breakdown/check_parse/{1,16,128}/pipeline-breakdown-20260730/
```

### 分配/复制证据与采样缺口

生产代码中每个 bulk 都执行：

```text
Bytes::copy_from_slice(get_bulk(src, len)?)
```

当前锁定的 `bytes 1.12.1` 本地源码把 `copy_from_slice` 实现为
`data.to_vec().into()`。因此 128 元素固定输入每次 parse 确定调用 128 次
slice-to-Vec copy，总 payload 为 16 KiB；数组本身还执行一次
`Vec::with_capacity(128)`。

尝试的 on-CPU profile：

```text
cargo flamegraph --bench frame_parse \
  --output /tmp/mini-redis-frame-parse-128.svg -- \
  frame_pipeline_breakdown/parse/128 --profile-time 10
```

结果为 `dtrace: failed to initialize dtrace: Operation not permitted`。

随后改用 macOS 用户态 `sample` + Inferno。三个工具均存在：

```text
/usr/bin/sample
/Users/zhangalex/.cargo/bin/inferno-collapse-sample
/Users/zhangalex/.cargo/bin/inferno-flamegraph
```

先用 `cargo bench --profile profiling --bench frame_parse --no-run` 构建带
debuginfo 的 benchmark，再直接启动生成的二进制，以 `$!` 获得精确 PID。
直接执行 Criterion 二进制必须带 `--bench`；3 秒探针验证为实际 3.16 秒：

```text
target/profiling/deps/frame_parse-b150cfc5f9bfc65e \
  --bench --profile-time 3 frame_pipeline_breakdown/parse/128

Benchmarking frame_pipeline_breakdown/parse/128: Profiling for 3.0000 s
Benchmarking frame_pipeline_breakdown/parse/128: Complete (Analysis Disabled)
```

正式 15 秒负载同样进入 profiling loop，但采样失败：

```text
sample <exact-child-pid> 10 \
  -file target/profiling-artifacts/frame-parse-128-20260730.sample

sample cannot examine process ... for unknown reasons,
even though it appears to exist
```

本 managed sandbox 同时禁止 `ps`（`Operation not permitted`）。因此当前证据
指向会话级进程检查权限，而不是 PID 猜错；没有生成 `.sample`，所以不能继续
collapse 或 flamegraph，也没有伪造 `.folded` / `.svg` 产物。

在不受该 sandbox 限制的本机终端，可复现完整链路：

```text
cargo bench --profile profiling --bench frame_parse --no-run

BENCH=target/profiling/deps/frame_parse-b150cfc5f9bfc65e
"$BENCH" --bench --profile-time 15 \
  frame_pipeline_breakdown/parse/128 &
PID=$!
sleep 2
sample "$PID" 10 -file frame-parse-128.sample
wait "$PID"
inferno-collapse-sample frame-parse-128.sample > frame-parse-128.folded
inferno-flamegraph --colors red \
  frame-parse-128.folded > frame-parse-128.svg
```

因此：

- “存在逐 bulk 分配/复制”是代码路径确定事实；
- “这些分配占 parse CPU 的具体百分比”没有被 profiler 验证；
- 不能把约 72% 到 75% 的整个 parse 阶段都归因给 allocator/copy。

### 下一单变量实验

下一候选是假设：

> 让一个完整 frame 共享一个 owned `Bytes` backing，并让每个 `Frame::Bulk`
> 使用 O(1) `Bytes::slice`，能否让 128 元素 parse median 至少改善 25%，
> 同时 1 元素不回归超过 5%，且不增加不可接受的 retained memory？

实现前必须先锁：

- `Frame` 值和错误分类与当前实现一致；
- partial frame 仍不分配最终 Frame；
- pipeline 后只消费一个 frame；
- 小 bulk 不因引用整个大 backing buffer 造成无界内存保留；
- 分配次数、parse CPU、server p99、峰值内存和 shutdown 分别复测。

## 微基准不能证明的事情

这个 Criterion 基准不能证明：

- 真实 Redis 请求的端到端延迟、吞吐量或尾延迟；
- TCP 分片、半帧多次读取、pipeline、backpressure 和 Tokio 调度下的表现；
- 多连接下的 allocator contention、缓存行为和内存峰值；
- x86_64、Linux、stable Rust、其他 LLVM 或生产编译参数上的结果；
- 解析器对所有 RESP2/RESP3 输入都正确或安全；
- 不存在栈耗尽、超大长度内存 DoS、panic 或其他恶意输入问题；
- 统计显著性等同于业务显著性，更不能仅凭一次 A/B 建立因果归因。

要回答这些问题，需要分别增加 property/fuzz testing、分片输入集成测试、
多连接服务器负载测试、内存/分配 profiling，以及目标生产平台上的重复测量。

## 未修改的后续问题

为了遵守“一次只改一个变量”，以下只记录、不修改：

- `Frame::Integer(u64)` 与官方 RESP2 signed integer 语义不完整一致；
- null array `*-1\r\n` 未被当前数组路径支持；
- 官方 simple string 不允许 CR/LF，但当前未提交测试锁定了 lone CR 可存在；
- `Frame::parse` 文档要求先经过 `check`，但未知类型分支仍是 `unimplemented!()`；
- bulk/array 没有项目级最大长度或最大嵌套深度限制。

## 决策

- bulk trailer：**接受正确性修复候选；拒绝“性能非回归已证明”。**
- inline CRLF：**接受 `memchr` 作为当前平台、当前 CPU 微基准上的优化。**
- pipeline 分解：**拒绝“parse 至少占 80%”；把共享 backing / 消除逐 bulk
  copy 列为下一优先实验，但收益尚未验证。**

若 bulk 的 5% 性能门是发布硬门，当前整体证据仍不支持发布；应先在空闲、可固定
CPU/电源状态的目标机上重复 bulk 成对测量，并补真实 server round-trip /
pipelined workload。若协议正确性优先，可以保留 bulk 修复，并同时保留已经通过
独立门槛的 `memchr` 优化，但需要显式接受 bulk 成本的不确定性。
