# U-C-02 发送传输引擎 plan（caliber ML · campaign aerofold-client 单元 2/4）

- 日期：2026-09-26
- 单元分支：`2026-09-26-u-c-02-send-engine`（已建）
- brief：`.campaign/program/U-C-02-brief.md`（CONVENTIONS 截断注入 WARN 同 U-C-01 例，合法；全文 = CONVENTIONS.md 27 行）
- 台账：`.caliber/exec/2026-09-26-u-c-02-send-engine/progress.md`
- 门证据（完工时落盘）：`.campaign/evidence/client/c02-send-engine.md`

## §1 对齐快照（五段）

**目标重推**：在 Rust workspace 内交付产品级发送传输引擎本体——aerofold-wire 扩展 chunk/bitmap/ack 传输协议编解码 + 新 crate aerofold-send 实现「HELLO→位图对账→窗口化分片推送→写穿透 ACK→指数退避重试→FR-6.17 镜像缓存」全环，并立唯一真源契约页 `docs/architecture/wire-contract-transfer.md` 供 aerofold-recv 程序实现对端。单元不含 UI/壳接线（U-C-03）、不含接收端（aerofold-recv）、不跑真链（KI-018b 环境受限，判据在 U-C-03/U-R-04）。

**道层条款**：价值排序 = 协议正确性 > 状态机健壮性 > 缓存语义忠实 > 交付速度。不可妥协项：①GC6 白名单外零 diff（数据面零回归铁律，本单元授权面仅限 §2 GC6 枚举）；②协议字节级与契约页逐字一致（recv 程序将按同一真源实现对端）；③引擎零日志依赖（可观测性全走事件面，G4 天然免疫）；④每任务恰一个 commit。失败形状 = 协议过度设计（QUIC 多流诱惑）/ 窗口状态机死锁 / 镜像缓存与断点语义互相打架 / 测试用 fake receiver 自欺（不模拟写穿透延迟与丢 ack）。

**方案确认（折叠记录）**：程序级 deep-probe 双轨 + 用户 2026-09-26 批准三程序 DAG；yaml meta `fold_grant: srs_frozen` 已声明；方案确认按 D4 折叠。协议层设计决策（本 plan §4 各 C 节）为本单元制坯新产，逐条带 SRS 锚或裁定标记，经彩排审查后冻结。

**五维复量**：影响面 = aerofold-wire 扩展 + 新 aerofold-send + 新契约页 + 根钉版表；不可逆 = 低（全新代码，wire 扩展为纯增量）；模糊 = 中（帧格式/窗口语义/缓存规则裁定点已在 §4 全部钉死）；风险 = 中高（数据面核心，但无真链面）；验收 = 本地 cargo 全绿 + fake receiver 场景集成。复量维持 ML。

**前提清单**：①U-C-01 已 gate PASS（命令面/rest.rs 资产在，本单元不消费 src-tauri）；②根 Cargo.toml `[workspace.dependencies]` 唯一钉版口机制在（T0 沿用）；③wire/vectors 双吃机制在（aerofold-wire 测试 CARGO_MANIFEST_DIR 锚定模式可镜像）；④tokio 全特性钉版已在根表（引擎异步直接用）；⑤火绒环境 cargo 直调路径 = `C:/Users/Administrator/.rustup/toolchains/stable-x86_64-pc-windows-msvc/bin/cargo.exe`（全 plan 内 `cargo` 均指此）；⑥python 在 PATH（T2 向量条数验证命令用；本机实测 3.14.3）。

## §2 Global Constraints

- **GC1 编排约束**：D1 状态只认落盘；D2 程序层只编排——**任何工作树修改一律派 caliber:coder（用户 2026-09-26 裁定，一行级也不例外）**；D3 证据齐才迁移；D4 停止点不折叠（fold_grant 仅覆盖方案确认）。
- **GC2 CONVENTIONS 全条**：钉版唯一口 = 根 `[workspace.dependencies]`，crate 侧 `workspace = true`，禁旁路直写；类型化错误枚举；G4 脱敏（session_id 只出前 8 字符；文件名/路径可入事件载荷但禁入服务端日志面——本单元无服务端面）；每任务恰一 commit、显式路径暂存、禁 `git add -A`；表驱动测试 + 用例具名。
- **GC3 壳/核切分**：aerofold-send 为纯 workspace crate，**禁依赖 tauri/reqwest/ed25519-dalek 等壳层族**；src-tauri 本单元零改动（U-C-03 才接线）。引擎取消语义 = 调用方 drop future（select! 包装），引擎内不引 CancellationToken 新 dep。
- **GC4 观测面**：引擎零日志依赖（不引 log/tracing）；一切可观测性走 `SendEvent` 事件面（sink 由调用方注入，模式镜像 client/src-tauri/src/presence.rs EventSink）。
- **GC5 验证闸**（收尾全量，单命令可复跑）：`cargo test --workspace` 全绿；**fmt 闸 = 新代码面**（`cargo fmt --check -p aerofold-send` 零输出 + `rustfmt --edition 2021 --check crates/aerofold-wire/src/transfer.rs` 零输出——既有 lib.rs/report 等全仓 rustfmt style_edition 漂移为既往面（toolchain 1.98.1 规则变迁，T3 实证 131/169 行 diff），登记 TODO toolchain 对齐批，本单元不重排既有文件（GC6 最小 diff 优先））；`cargo clippy -p aerofold-wire -p aerofold-send --all-targets -- -D warnings` 零告警；`git diff main --stat` 白名单外为空（GC6 复核命令见 §6）。Rust 无 CI workflow，本地闸即权威；push 后 server-ci 应照旧绿（server/ 零改动，绿了仅作旁观记录，红了按 GC8 分诊）。
- **GC6 数据面零回归铁律（本单元授权白名单）**：允许触碰恰为——`crates/aerofold-wire/`（纯增量：新 module + lib.rs 三行 + Cargo.toml 依赖行 + doc header）、`crates/aerofold-send/`（新建）、`wire/vectors/transfer-*.json`（新建 5 件）、`docs/architecture/wire-contract-transfer.md`（新建）、根 `Cargo.toml`/`Cargo.lock`、`docs/TODO.md`、`docs/known-issues.md`、`docs/learnings/`、`docs/plans/本 plan`。**其余一律禁碰**，特别地：`server/`、`client/`（含 src-tauri）、`tools/`、`crates/aerofold-transport/`、`crates/aerofold-transport-relay/`、`crates/aerofold-transport-quic/`、`crates/aerofold-report/`、`wire/vectors/credit.json`、`wire/vectors/closecodes.json`。既有 wire 测试（credit/closecode 六+九向量）必须原样绿。
- **GC7 commit 纪律**：每任务恰一 commit（T0–T8；T9 证据文件 gitignored 零 commit 为例外），message 前缀 `feat(U-C-02)` / `docs(U-C-02)` / `test(U-C-02)`；显式路径 add；coder 不 push（编排者统一 push）。
- **GC8 FAIL 分诊**：测试红先分诊（真缺陷 / 断言期望错 / flake / 环境），flake 须两次独立复现证据 + docs/TODO.md 登记行才得豁免；禁改断言凑绿。
- **GC9 锚引用纪律**：plan 内文件引用用 `文件:行` 仅作选材证据；任务指令锚用节号/符号名/逐字串，禁用「第 N 行」作操作锚。
- **GC10 skip ≠ evidence**：任何「跳过」必须落盘理由进证据文件；门证据 `.campaign/evidence/client/c02-send-engine.md` 非空且含 §6 验证矩阵全绿实录。
- **GC11 双端一致性预支**：契约页文本即 aerofold-recv 程序实现对端的唯一真源；任何任务中发现的协议文本歧义/错误，改契约页 + 改实现同窗进行（单任务内），禁只改一侧。
- **GC12 dep 禁表**：aws-lc-rs 经任何 feature unification 路径混入 = 红线（2026-09-24 learnings）；blake3 禁开 `rayon` 特性（测试确定性）；禁引 hex crate（测试内手写 hex，镜像 aerofold-wire 既有 `decode_hex` 模式）。

## §3 Review Focus（阶段 5 独立审查定向面）

1. **字节级正确性**：帧信封 len 语义（含 type 字节）、大端序、CHUNK 9 字节头偏移、len 上界判别（恰等 MAX 合法 / +1 拒）、JSON 控制帧 `v` 字段与未知字段容忍。
2. **窗口/重试状态机**：in-flight 泄漏（ack 丢失后永挂）、retry 预算跨 BITMAP 对账周期是否正确复位、VERIFY-fail 重传环上界、DONE 判定的竞态（末 ack 与新入队交错）。
3. **镜像缓存语义**：terminal 清理保 state.json 删分片镜像的边界、source-stale 判定（size+mtime 双键）、CacheLowSpace 先于任何写盘、断点恢复时 state.json 与 HELLO manifest 的一致性校验。
4. **fake receiver 真实性**：是否真模拟写穿透延迟（ack 不在 chunk 到达瞬间回）、丢 ack（触发退避重传 + 幂等去重断言）、位图预置（交集重传只补缺失）；脚本与契约页语义逐条对账。
5. **零回归面**：GC6 白名单 diff 复核、既有 credit/closecode 向量测试原样绿、根钉版表新增条目注释带实测回填。

## §4 契约矩阵（= docs/architecture/wire-contract-transfer.md 正文，C-1..C-14 逐字落盘）

> 本节文字即契约页正文（T1 逐字搬入，仅加 E1 页眉）。每节末尾【锚】= 设计依据（SRS 条款 / 本 plan 裁定编号 D-Cx），不入契约页。

### C-0 页定位

本页 = AeroFold 客户端↔客户端文件传输协议（chunk/bitmap/ack）唯一真源。承载 = 任意「机密、认证的字节流」（`AsyncRead + AsyncWrite`；relay E2E 腿与 QUIC 直连腿同契约，见 crates/aerofold-transport）。服务端不在本协议路径上（C5/C3 架构裁定：纯流式管道）。发送端实现 = crates/aerofold-send（U-C-02）；接收端实现 = aerofold-recv 程序（按本页逐字实现）。编解码共享面 = crates/aerofold-wire `transfer` module + `wire/vectors/transfer-*.json`（双 crate 测试同吃，改向量必两侧同步）。

### C-1 帧信封

全部帧统一信封：`[len:u32 BE][type:u8][payload: len-1 字节]`。`len` 计数含 type 字节（最小值 1）。`MAX_FRAME_LEN = 33_619_968`（= 32 MiB + 64 KiB = 33_554_432 + 65_536 = 0x02010000）：len 恰等上界合法，超出即 `FrameTooLarge` 协议错，读方必须关闭流。len < 1（= 0）同判协议错。多帧顺序无约束（除 C-8 会话阶段序）；读方按 type 分发，未知 type = `UnknownType` 协议错并关闭流。
【锚】裁定 D-C1：len 含 type 字节使「空 payload 控制帧」可表达且下界判别唯一；上界 = FR-6.1 最大分片 32 MiB + C-4 头 9 B + type 1 B 取整余量。

### C-2 type 注册表

| type | 名 | 方向 | payload 编码 |
|---|---|---|---|
| 0x01 | HELLO | sender→receiver | JSON（C-3） |
| 0x02 | BITMAP | receiver→sender | JSON（C-5） |
| 0x03 | CHUNK | sender→receiver | 二进制（C-4） |
| 0x04 | ACK | receiver→sender | JSON（C-6） |
| 0x05 | DONE | sender→receiver | JSON（C-7） |
| 0x06 | VERIFY | receiver→sender | JSON（C-7） |

表外值 = UnknownType。JSON 控制帧公共约定：UTF-8、serde compact 产出（读方必须容忍任意合法 JSON 空白与键序）；未知字段忽略（前向兼容）；`v` 字段必须恰为整数 1，否则 `BadVersion` 协议错并关闭流。
【锚】裁定 D-C2：控制帧 JSON（结构演化友好，manifest/位图为结构化数据），数据帧二进制（GB 级流量禁 base64 33% 税，SRS 流量敏感条款）。

### C-3 HELLO（会话清单）

```json
{"v":1,"session_id":"<不透明串>","chunk_size":8388608,"files":[{"file_id":0,"name":"a.bin","size":123,"blake3":"<64 小写 hex>"}]}
```

- `session_id`：服务端会话 id 的不透明转发（引擎不解释其格式；仅用于镜像缓存目录名与对账日志面，脱敏口径 = 前 8 字符）。
- `chunk_size`：整数，闭区间 [1_048_576, 33_554_432]（1–32 MiB，FR-6.1）；默认 8_388_608。
- `files`：长度 1–9（SRS §4.2 清单上限）；`file_id` = 数组下标（0 起，u8 域）。
- `name`：纯文件名，禁含 `/`、`\`、`NUL`；长度 ≤ 255 UTF-8 字节（接收方写入侧校验，格式违例 = BadManifest 协议错）。
- `size`：文件字节数，**≥ 1**（size=0 = BadManifest——零字节文件为退化形态本协议不承运）；u64 域，JSON 数 ≤ 2^53-1 接收方须拒超出（JSON 数精度界）。
- `blake3`：整文件 BLAKE3 哈希，64 字符小写 hex（FR-6.7 默认算法）。

【锚】FR-6.1/FR-6.7/SRS §4.2；裁定 D-C3：blake3 在 HELLO 全量给出（接收方免二次协商）。

### C-4 CHUNK（数据帧）

payload 二进制布局：`[file_id:u8][chunk_index:u32 BE][crc32c:u32 BE][分片字节 …]`，头恰 9 字节；分片字节数 = len − 10。`crc32c` = CRC-32/Castagnoli（iSCSI 多项式），对分片字节计算。**编解码层不校验 crc 正确性仅透传**；校验责任 = 接收端写入前（失败分片不得入位图，等重传）。`chunk_index` 从 0 起按 chunk_size 切；末分片可短；`chunk_index` 上界 = ceil(size/chunk_size) − 1，越界 = 协议错。同一 (file_id, chunk_index) 重复到达 = 幂等去重（FR-6.8），接收端已确认者直接重ack不重写。
【锚】FR-6.7/FR-6.8；裁定 D-C4：crc 随帧带（SRS §4.2 位图条目同构）。

### C-5 BITMAP（接收端权威位图）

```json
{"v":1,"file_id":0,"contiguous":3,"chunks":[[0,2882400001],[1,1234567890]]}
```

- 语义：本文件**已写盘确认**的分片集合。`chunks` = 稀疏条目 `[chunk_index, crc32c]`（crc 为该分片写盘值的复算，信息面；发送端信任接收端位图，FR-6.13）。`contiguous` = 从 0 起连续已确认分片数（信息面，SRS「连续偏移」以分片为单位表达）。
- 发送端语义：chunks 列出的 = 跳过；未列出且 < 分片总数的 = 待（重）传。空 `chunks: []` = 全新传。
- 时序：接收端必须在收到 HELLO 后对每个文件各发恰一帧 BITMAP（含空位图）；此后仅在 VERIFY ok=false 后跟随一帧刷新 BITMAP（C-7）。其余时点的 BITMAP：发送端忽略并发 ProtocolNote 事件（非致命）。
- `chunks` 内 chunk_index 重复 = 协议错（codec 可判）；chunk_index 越 u32 域 = codec 协议错；chunk_index ≥ ceil(size/chunk_size)（越分片总数，codec 无上下文判不了）= **会话层**协议错（接收 BITMAP 时按本文件 manifest 校验）。

【锚】FR-6.3/FR-6.13/SRS §4.2 位图格式；裁定 D-C5：contiguous 以分片为单位（位图天然稀疏，连续偏移折算字节是冗余信息）。

### C-6 ACK（写穿透回执，批量）

```json
{"v":1,"acks":[[0,12],[0,13]]}
```

- 条目 = `[file_id, chunk_index]`。接收端**必须在分片写盘完成后**才将其计入 ACK（写穿透语义，FR-6.14——该回执即续传凭证）；批量策略 = 每积累 N 条或每 1 s 一帧（接收端实现侧策略，N 建议 16；发送端不依赖批量节奏）。
- 发送端收到 ACK：对应分片从 in-flight 移除、记入已确认位图、持久化 state.json（C-10）、发进度事件。对未知/重复条目：忽略并发 ProtocolNote 事件（容忍重连前在途 ack）。**优先级：越界条目（chunk_index ≥ ceil(size/chunk_size)）= 协议错并关闭会话，先于未知/重复忽略规则判定**。
- ack 条目越 u32 域 = codec 协议错。

【锚】FR-6.14/SRS §4.2「每写入 N 个分片或每 1 s 回传一批」。

### C-7 DONE 与 VERIFY（文件级终局）

```json
{"v":1,"file_id":0}
{"v":1,"file_id":0,"ok":true}
```

- DONE（sender→receiver）：本文件当前已知的全部分片已推送完毕（后续 VERIFY 失败周期内仍可能有重传）。
- VERIFY（receiver→sender）：接收端在收齐某文件全部分片（位图满）且 DONE 已到时，复算整文件 BLAKE3 比对 HELLO，回 VERIFY。`ok=false` 后**必须紧跟**一帧 BITMAP（已剔除校验失败怀疑集合的刷新位图，最小形态 = 清空 chunks），随后进入重传周期。
- 重传周期：发送端按新 BITMAP 重传缺失 → 再 DONE → 再 VERIFY；单文件 VERIFY-fail 周期数上界 = retry_max（默认 8），超限 = VerifyFailed 会话错。
- 会话完成判定：全部文件 DONE 已发 + 全部分片 ACK 已收 + 全部文件 VERIFY ok=true。

【锚】FR-6.7/NFR-3.3；裁定 D-C7：VERIFY 失败以位图刷新驱动重传（复用 C-5 语义，不造新帧型）。

### C-8 会话阶段序与窗口语义

阶段序：`HELLO →（每文件）BITMAP → 分片推送/ACK 交织 →（每文件）DONE → VERIFY`；BITMAP 等待超时 `BITMAP_WAIT_TIMEOUT = 15 s`（收不齐 = 会话错 Timeout）；DONE+全 ACK 后 VERIFY 等待超时 `VERIFY_WAIT_TIMEOUT = 15 s`（**收到任何合法帧即重置计时**——接收端复算整文件 BLAKE3 期间以空 ACK 帧保活（C-6 空批量合法），大文件复算不触假超时）。**VERIFY ok=false 后等刷新 BITMAP 复用 BITMAP_WAIT_TIMEOUT**（15 s，超时 = Timeout 会话错）。

窗口：每文件 in-flight（已发未 ACK）分片数 ≤ `window`（默认 4，FR-6.5「默认每文件 4 并发」的确定性语义 = 4 个分片同时在途；单字节流上为流水线深度，非并行流）。发送循环：待传队列非空且 in-flight < window 即取队首发送；窗口满即等 ACK/超时事件。多文件间窗口独立，发送顺序 = 先低 file_id 优先、同文件按 chunk_index 升序（公平性非目标，确定性是目标）。

分片 ACK 超时：单分片自发完起 `ack_timeout`（默认 10 s）未确认 → 退避重传：第 n 次重试前等待 `delay_n = min(2^(n-1), 30)` 秒（n 从 1 起，序列 = 1/2/4/8/16/30/30/30），重试 ≤ retry_max（默认 8）次，超限 = RetriesExhausted{file_id, chunk_index} 会话错。重试计数按 (file_id, chunk_index) 独立；分片被 ACK 即清零。VERIFY 周期不改变分片级计数。
【锚】FR-6.5/单元 title「指数退避重试」；裁定 D-C8：窗口=在途深度（SRS §4.2「QUIC 多条单向流」为承载层未来优化，本协议不依赖——QUIC 多流挂起项见 §7 R-7）；退避序列对齐 presence.rs 1/2/5/10/30 风格但取纯指数封顶形。

### C-9 镜像缓存（FR-6.17/C12）

目录布局：`<cache_root>/<session_id_san>/f<file_id>/<chunk_index 八位十进制零填充>.bin` + `<cache_root>/<session_id_san>/state.json`。`session_id_san` = session_id 剔除 `[A-Za-z0-9_-]` 外字符（防路径穿越）。

- 写入时机：分片**首次从源文件读出时**（即首次发送前）写入镜像；镜像写失败 = CacheIo 会话错（C12：不自动降级为无缓存续传）。
- 重传取源：发送侧维护源文件快照（size + mtime，建清单时落 state.json）；每次重读源文件前比对，**不一致即弃源读缓存**；缓存亦无该分片（= 该分片从未发送且源已变）= SourceLost{file_id, chunk_index} 会话错（暂停语义：调用方可恢复源文件后同 session_id 重跑）。
- 终态清理：会话进入任一终态（completed/failed/abandoned；rejected/expired 为服务端态经调用方传入）→ 删除 `f*` 镜像目录，**保留 state.json**（位图元数据，FR-6.17 原文）。**例外三变体**：SourceLost / CacheLowSpace / StateCorrupt 错误路径**不清理**（镜像与 state 全留，供恢复源文件/扩容/修态后同 session_id 续跑）；abandoned（调用方 drop future）同样不清理。
- 空间守门：会话准备期（build 清单后、首发前）查 cache_root 可用空间 < 需求字节 → CacheLowSpace{need, avail} 会话错（暂停新会话 + 提示由壳层呈现；引擎只报错不降级）。**需求字节 = 清单总字节 − 已镜像字节**（断点恢复时已镜像分片占用空间不得双重计数——CacheLowSpace 恰是不清理例外，双计会越恢复越死锁）。实现 = fs2 `available_space`（跨平台实证面，R-6）。

【锚】FR-6.17/C12 逐字映射；裁定 D-C9：镜像时机 = 首读（「已传分片」的操作化 = 已读出待传/已传）。

### C-10 state.json（发送端会话态）

```json
{"v":1,"session_id":"...","chunk_size":8388608,"files":[{"file_id":0,"name":"a.bin","size":123,"blake3":"...","source_size":123,"source_mtime_ms":1727000000000,"acked":[0,1],"done":false}],"created_at":"2026-09-26T12:00:00Z","updated_at":"..."}
```

- 写入：每次 ACK 处理后 + 每次状态变迁后，原子写（`state.json.tmp` 写闭后 rename 覆盖）；rename 在同目录保证原子性（Windows/NTFS 与 Linux 同语义面）。
- 恢复：run_send 启动时 state.json 存在 → 载入并与本次 manifest 逐字段比对（session_id/chunk_size/files 三元组），不一致 = StateCorrupt 会话错（调用方决定清缓存重开或放弃）；一致 → acked 集合用于进度预填与 ResumedFromState 事件计数（skipped_chunks = |acked ∩ BITMAP|）。**跳过集唯一权威 = 对端 BITMAP**（FR-6.3/FR-6.13 的操作化）：待传队列 = 全分片 − 对端 BITMAP.chunks——acked 中有而对端 BITMAP 无（对端丢盘）的分片照常重传（对端幂等去重兜底，FR-6.8），健康态下 acked ⊆ BITMAP 两公式等价零代价。
- state.json 损坏（JSON 解析失败/v≠1）= StateCorrupt 会话错，禁静默丢弃。
- 时间戳：RFC 3339 UTC 秒级。

【锚】FR-6.2/FR-6.3/FR-6.17；裁定 D-C10：JSON 文本格式（调试可读 + serde_json 已在钉版表，零新 dep）。

### C-11 错误分类（SendError 变体集）

`Io(std::io::Error)` / `Protocol(&'static str)`（帧层/JSON 层协议违例，含 FrameTooLarge/UnknownType/BadVersion/BadManifest/越界——带静态描述串）/ `Timeout(&'static str)`（bitmap/verify 等待）/ `RetriesExhausted{file_id,chunk_index}` / `VerifyFailed{file_id}` / `SourceLost{file_id,chunk_index}` / `CacheLowSpace{need,avail}` / `CacheIo(std::io::Error)` / `StateCorrupt(&'static str)`。全部会话错 = run_send 返回 Err 且流被关闭/放弃；引擎不重连（重连 = 调用方以同 session_id 重新 run_send，镜像 transport-relay reattach 分层）。
【锚】CONVENTIONS 错误处理条（类型化枚举）；裁定 D-C11。

### C-12 事件面（SendEvent 变体集）

`SessionStarted{files,total_bytes}` / `ChunkConfirmed{file_id,chunk_index,acked_in_file,total_in_file}` / `FileDone{file_id}` / `Retrying{file_id,chunk_index,attempt,delay_ms}` / `ResumedFromState{skipped_chunks}` / `ServedFromCache{file_id,chunk_index}` / `ProtocolNote(&'static str)` / `TerminalCleaned{kept_state:bool}`。引擎零日志（GC4）；事件面 = sink 直调（同步 `on_event`），通知语义——**sink 实现必须非阻塞**（阻塞即拖慢发送环，属调用方实现责任）；`SendReport.events_dropped` 为保留字段恒 0（直调不丢事件）。
【锚】GC4/裁定 D-C12。

### C-13 边界与非目标

引擎不建路（ticket/打洞/candidates = 既有 transport crate 与壳层职责）；不做 REST/WS 信令（U-C-01/U-C-03 面）；不实现接收端（aerofold-recv 程序）；不做 QUIC 多流并行（挂起项 R-7）；不做服务端变更（协议对服务端透明——relay 视之为不透明字节流，计量口径不变）。异步帧读写助手（frame_io）本版驻 aerofold-send；recv 程序收编时提取共用（挂起项登记，禁现在过度设计）。**cache_root 生命周期治理（容量上限/LRU/过期清扫）非本协议面**——abandoned 与例外路径的镜像残留由壳层治理（挂起项 = U-C-03，TODO 已登记）。
【锚】单元 title 边界；裁定 D-C13。

### C-14 向量名单（wire/vectors/transfer-*.json，5 件 29 向量）

| 文件 | 向量数 | 覆盖 |
|---|---|---|
| transfer-hello.json | 6 | accept×3（1 文件最小/9 文件上限/32MiB chunk_size）+ reject×3（v=2 / 10 文件 / name 含 `/`） |
| transfer-bitmap.json | 6 | accept×3（空 chunks/稀疏+contiguous/单条目零值 crc）+ reject×3（v=2 / chunk_index 重复 / 越界） |
| transfer-chunk.json | 6 | accept×3（1 字节 payload/8MiB 声明长头字段 round-trip/末分片短包）+ reject×3（头截断 8B/len=0/len 超上界+1） |
| transfer-ack.json | 5 | accept×3（空批量/16 条批量/单条）+ reject×2（v=2 / 条目越界） |
| transfer-verify-done.json | 6 | accept×4（DONE 正常/VERIFY ok=true/VERIFY ok=false/键序乱序容忍）+ reject×2（v=2 / ok 缺字段） |

向量 JSON 统一信封：hex 类（chunk）= `[{"name":"...","hex":"<帧字节小写hex>","expect":"accept|reject","note":"..."}]`（hex 帧内含 type 字节，无需另标）；**payload_json 类（JSON 控制帧）= `{"name","frame_type":<1|2|4|5|6>,"payload_json","expect","note"}`——frame_type 为解码路由键（同一 payload 在 DONE/VERIFY 下判定不同，E6 即两用例）**。crc/blake3 字段在 accept 向量中用格式合法占位值（全零 hex / 任意 u32），编解码层不验真值（C-4）。
【锚】CONVENTIONS 向量双吃条（本协议双实现 = send/recv 两 Rust crate，无 Go 面——裁定 D-C14）；名单锁定防漂移（镜像 credit.json 六向量模式）。

## §5 任务序列（T0–T9；执行者 = caliber:coder，每任务一 commit）

> 通用执行条款（每任务 prompt 必带）：火绒环境 cargo 直调路径（§1 前提⑤）；`git add` 显式路径；禁碰 GC6 白名单外路径；本文件引用锚用节号/符号名；完成 = 任务验证命令全绿 + commit 落盘 + 汇报（改了什么/验证输出要点/偏差）。

### T0 钉版：根 [workspace.dependencies] 增四件 + 实测回填

- 根 Cargo.toml 追加（注释行须含出处=本 plan §4 与实测回填位）：
  - `serde = { version = "1", features = ["derive"] }`（wire 控制帧 + send state.json）
  - `blake3 = { version = "1", default-features = false, features = ["std"] }`（GC12：禁 rayon/pure 以外特性面——default-features=false 去 rayon 联动，`std` 保 simd 内建路径；解析后回填实测版本）
  - `crc = "3"`（CRC-32/Castagnoli = `crc::CRC_32_ISCSI` 算法常量——**禁 crc32fast：它是 IEEE 多项式，与 C-4 Castagnoli 语义静默分叉**（彩排 F2）；解析后回填实测版本）
  - `fs2 = "0.4"`（C-9 available_space；解析后回填实测版本）
- crates/aerofold-wire/Cargo.toml：`dependencies` 增 `serde = { workspace = true, features = ["derive"] }` 与 `serde_json = { workspace = true }`（dev-dependencies 既有 serde_json 行如重复则移除 dev 行）。
- 新建 crates/aerofold-send/ 骨架：`Cargo.toml`（package name=aerofold-send，edition 2021；dependencies = aerofold-wire(path)/tokio(workspace)/serde(derive)/serde_json/blake3/crc/fs2 全 workspace 引用——**恰七件，禁预铺 aerofold-transport/futures**（C-13 反过度设计：run_send 吃泛型 AsyncRead+AsyncWrite 不 import transport；split/select! 全在 tokio 内）；dev-dependencies 恰一行 `tokio = { workspace = true, features = ["test-util"] }`（T6 虚拟时钟用））+ `src/lib.rs` 占位（`//! AeroFold 发送传输引擎（U-C-02；契约真源 = docs/architecture/wire-contract-transfer.md）。`）。
- 验证：`cargo metadata --format-version 1` 见 aerofold-send；`cargo tree -p aerofold-send | findstr /i "aws-lc"` 零命中（Windows findstr）；`cargo tree -p aerofold-wire | findstr /i "aws-lc"` 零命中；四件实测版本回填进根 Cargo.toml 注释；`cargo build -p aerofold-send` 过。
- commit：`feat(U-C-02): T0 钉版四件+aerofold-send 骨架`（add 路径：Cargo.toml Cargo.lock crates/aerofold-wire/Cargo.toml crates/aerofold-send/）。

### T1 契约页落盘

- 新建 `docs/architecture/wire-contract-transfer.md`：E1 页眉 + 本 plan §4 的 C-0..C-14 逐字搬入（不含各节「【锚】」行——锚行是 plan 内设计依据，不入契约页）。
- E1 页眉逐字：
  ```
  # Wire 契约：客户端↔客户端文件传输协议（chunk/bitmap/ack，U-C-02）

  > 唯一真源。发送端实现 = crates/aerofold-send；接收端实现 = aerofold-recv 程序。
  > 编解码共享 = crates/aerofold-wire `transfer` module；向量 = wire/vectors/transfer-*.json（双 crate 同吃）。
  > 承载 = 任意机密认证字节流（AsyncRead+AsyncWrite；relay E2E 腿 / QUIC 直连腿同契约）。
  > 修订纪律：改本页必须同步改实现与向量（同窗单任务）；歧义发现回写本页 + 实现，禁只改一侧。
  ```
- 验证：`grep -c '^### C-' docs/architecture/wire-contract-transfer.md` = 15；`grep -c '【锚】' docs/architecture/wire-contract-transfer.md` = 0。
- commit：`docs(U-C-02): T1 wire-contract-transfer 契约页`。

### T2 向量五件落盘（内容 = E2–E6 逐字）

- E2 `wire/vectors/transfer-hello.json`：

```json
[
  {"name":"hello-minimal-one-file","frame_type":1,"payload_json":"{\"v\":1,\"session_id\":\"s1\",\"chunk_size\":8388608,\"files\":[{\"file_id\":0,\"name\":\"a.bin\",\"size\":123,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"}]}","expect":"accept","note":"单文件最小合法"},
  {"name":"hello-nine-files-max","frame_type":1,"payload_json":"{\"v\":1,\"session_id\":\"s1\",\"chunk_size\":8388608,\"files\":[{\"file_id\":0,\"name\":\"f0\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"},{\"file_id\":1,\"name\":\"f1\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"},{\"file_id\":2,\"name\":\"f2\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"},{\"file_id\":3,\"name\":\"f3\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"},{\"file_id\":4,\"name\":\"f4\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"},{\"file_id\":5,\"name\":\"f5\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"},{\"file_id\":6,\"name\":\"f6\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"},{\"file_id\":7,\"name\":\"f7\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"},{\"file_id\":8,\"name\":\"f8\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"}]}","expect":"accept","note":"9 文件上限（SRS §4.2）"},
  {"name":"hello-chunk-size-32mib","frame_type":1,"payload_json":"{\"v\":1,\"session_id\":\"s1\",\"chunk_size\":33554432,\"files\":[{\"file_id\":0,\"name\":\"a\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"}]}","expect":"accept","note":"FR-6.1 上界"},
  {"name":"hello-bad-version-2","frame_type":1,"payload_json":"{\"v\":2,\"session_id\":\"s1\",\"chunk_size\":8388608,\"files\":[{\"file_id\":0,\"name\":\"a\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"}]}","expect":"reject","note":"BadVersion"},
  {"name":"hello-ten-files","frame_type":1,"payload_json":"{\"v\":1,\"session_id\":\"s1\",\"chunk_size\":8388608,\"files\":[{\"file_id\":0,\"name\":\"f0\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"},{\"file_id\":1,\"name\":\"f1\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"},{\"file_id\":2,\"name\":\"f2\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"},{\"file_id\":3,\"name\":\"f3\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"},{\"file_id\":4,\"name\":\"f4\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"},{\"file_id\":5,\"name\":\"f5\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"},{\"file_id\":6,\"name\":\"f6\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"},{\"file_id\":7,\"name\":\"f7\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"},{\"file_id\":8,\"name\":\"f8\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"},{\"file_id\":9,\"name\":\"f9\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"}]}","expect":"reject","note":"超 9 文件上限"},
  {"name":"hello-name-with-slash","frame_type":1,"payload_json":"{\"v\":1,\"session_id\":\"s1\",\"chunk_size\":8388608,\"files\":[{\"file_id\":0,\"name\":\"a/b\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"}]}","expect":"reject","note":"BadManifest：路径分隔符"}
]
```

- E3 `wire/vectors/transfer-bitmap.json`：

```json
[
  {"name":"bitmap-empty-fresh","frame_type":2,"payload_json":"{\"v\":1,\"file_id\":0,\"contiguous\":0,\"chunks\":[]}","expect":"accept","note":"全新传空位图"},
  {"name":"bitmap-sparse-with-contiguous","frame_type":2,"payload_json":"{\"v\":1,\"file_id\":0,\"contiguous\":2,\"chunks\":[[0,2882400001],[1,1234567890],[5,42]]}","expect":"accept","note":"稀疏含洞（2 连续+index 5）"},
  {"name":"bitmap-zero-crc-entry","frame_type":2,"payload_json":"{\"v\":1,\"file_id\":3,\"contiguous\":1,\"chunks\":[[0,0]]}","expect":"accept","note":"crc=0 合法（透传不验）"},
  {"name":"bitmap-bad-version-2","frame_type":2,"payload_json":"{\"v\":2,\"file_id\":0,\"contiguous\":0,\"chunks\":[]}","expect":"reject","note":"BadVersion"},
  {"name":"bitmap-duplicate-index","frame_type":2,"payload_json":"{\"v\":1,\"file_id\":0,\"contiguous\":2,\"chunks\":[[0,1],[0,2]]}","expect":"reject","note":"chunk_index 重复"},
  {"name":"bitmap-index-out-of-range","frame_type":2,"payload_json":"{\"v\":1,\"file_id\":0,\"contiguous\":1,\"chunks\":[[4294967296,1]]}","expect":"reject","note":"chunk_index 越 u32 界（2^32）"}
]
```

- E4 `wire/vectors/transfer-chunk.json`：

```json
[
  {"name":"chunk-one-byte-payload","hex":"0000000b0300000000000000002a41","expect":"accept","note":"len=11=type+9B头+1B payload：file0/idx0/crc 0x0000002a/数据 0x41('A')（全帧 15B=4+11）"},
  {"name":"chunk-header-fields-roundtrip","hex":"0000000a03010000000200ffffff","expect":"accept","note":"len=10=type+9B头+0B payload：file1/idx2/crc 0x00ffffff（0 字节分片编解码层允许，引擎层不出现；全帧 14B=4+10）"},
  {"name":"chunk-last-short-fragment","hex":"0000000b0302000000000000beef7b","expect":"accept","note":"file2/idx0/crc 0x0000beef+1B 数据 0x7b：末分片短包形态（全帧 15B=4+11）"},
  {"name":"chunk-truncated-header-8b","hex":"000000090300000000012a0000","expect":"reject","note":"len=9 → payload 8B < 9B 头 = BadChunkHeader"},
  {"name":"chunk-len-zero","hex":"0000000003","expect":"reject","note":"len=0 < 1 协议下界 = LenZero（头 5 字节即判，body 不读）"},
  {"name":"chunk-len-over-max","hex":"0201000103","expect":"reject","note":"len=0x02010001=MAX_FRAME_LEN+1 → FrameTooLarge（头 5 字节即判）"}
]
```

  E4 字节自验（彩排 plan-reviewer 程序化复核六向量全过：len 字段 = 全帧字节数 − 4；reject 两向量只含头 5 字节属预期——头即判错不读 body）。

- E5 `wire/vectors/transfer-ack.json`：

```json
[
  {"name":"ack-empty-batch","frame_type":4,"payload_json":"{\"v\":1,\"acks\":[]}","expect":"accept","note":"空批量合法（保活形）"},
  {"name":"ack-single","frame_type":4,"payload_json":"{\"v\":1,\"acks\":[[0,12]]}","expect":"accept","note":"单条"},
  {"name":"ack-batch-16","frame_type":4,"payload_json":"{\"v\":1,\"acks\":[[0,0],[0,1],[0,2],[0,3],[0,4],[0,5],[0,6],[0,7],[0,8],[0,9],[0,10],[0,11],[0,12],[0,13],[0,14],[0,15]]}","expect":"accept","note":"N=16 建议批量"},
  {"name":"ack-bad-version-2","frame_type":4,"payload_json":"{\"v\":2,\"acks\":[]}","expect":"reject","note":"BadVersion"},
  {"name":"ack-index-out-of-range","frame_type":4,"payload_json":"{\"v\":1,\"acks\":[[0,4294967296]]}","expect":"reject","note":"chunk_index 越 u32 界"}
]
```

- E6 `wire/vectors/transfer-verify-done.json`：

```json
[
  {"name":"done-normal","frame_type":5,"payload_json":"{\"v\":1,\"file_id\":0}","expect":"accept","note":"DONE"},
  {"name":"verify-ok-true","frame_type":6,"payload_json":"{\"v\":1,\"file_id\":0,\"ok\":true}","expect":"accept","note":"VERIFY 通过"},
  {"name":"verify-ok-false","frame_type":6,"payload_json":"{\"v\":1,\"file_id\":2,\"ok\":false}","expect":"accept","note":"VERIFY 失败（后随 BITMAP，C-7）"},
  {"name":"verify-key-order-tolerant","frame_type":6,"payload_json":"{\"ok\":true,\"file_id\":1,\"v\":1}","expect":"accept","note":"键序乱序容忍（C-2 公共约定）"},
  {"name":"verify-bad-version-2","frame_type":6,"payload_json":"{\"v\":2,\"file_id\":0,\"ok\":true}","expect":"reject","note":"BadVersion"},
  {"name":"verify-missing-ok","frame_type":6,"payload_json":"{\"v\":1,\"file_id\":0}","expect":"reject","note":"按 VERIFY 解析缺 ok = 形态违例（DONE 与 VERIFY 由帧 type 区分：本向量钉 type=0x06 时 ok 必填）"}
]
```

- 验证：五件解析通过且向量条数 = 6/6/6/5/6：`python -c "import json; [print(f, len(json.load(open('wire/vectors/'+f, encoding='utf-8')))) for f in ['transfer-hello.json','transfer-bitmap.json','transfer-chunk.json','transfer-ack.json','transfer-verify-done.json']]"`（python 在 PATH，§1 前提⑥）。
- commit：`test(U-C-02): T2 transfer 向量五件`。

### T3 aerofold-wire transfer module（编解码 + 向量测试）

- 新文件 `crates/aerofold-wire/src/transfer.rs`，公共面（符号名逐字）：
  - `pub const MAX_FRAME_LEN: u32 = 33_619_968;`（= 0x02010000 = 32 MiB + 64 KiB，C-1）
  - `pub const CHUNK_HEADER_LEN: usize = 9;`
  - `pub enum TransferError { FrameTooLarge{len:u32}, LenZero, UnknownType(u8), BadVersion(u8), Json(serde_json::Error), BadChunkHeader, BadManifest(&'static str), IndexOutOfRange, DuplicateIndex, MissingField(&'static str) }`（Display/Error 实现；Json 变体透传源错——TransferError 不派生 PartialEq（serde_json::Error 无之），测试断言用 `matches!`）。
  - `pub enum FrameType { Hello=0x01, Bitmap=0x02, Chunk=0x03, Ack=0x04, Done=0x05, Verify=0x06 }`（TryFrom<u8>，表外 = UnknownType）。
  - `pub struct Hello { pub session_id: String, pub chunk_size: u32, pub files: Vec<HelloFile> }`；`pub struct HelloFile { pub file_id: u8, pub name: String, pub size: u64, pub blake3: String }`；`decode_hello(&[u8]) -> Result<Hello, TransferError>`（校验集：v=1 / files 1..=9 / **files[i].file_id == i**（不等 = BadManifest）/ chunk_size ∈ [1MiB,32MiB] / name 无 `/` `\` NUL 且 ≤255B / blake3 = 64 小写 hex / **size ≥ 1**（=0 → BadManifest）/ size ≤ 2^53-1）；`encode_hello(&Hello) -> Vec<u8>`。
  - `pub struct Bitmap { pub file_id: u8, pub contiguous: u32, pub chunks: Vec<(u32, u32)> }`；`decode_bitmap`（重复/越 u32 界拒）；`encode_bitmap`。
  - `pub struct ChunkHeader { pub file_id: u8, pub chunk_index: u32, pub crc32c: u32 }`；`decode_chunk(&[u8]) -> Result<(ChunkHeader, &[u8]), TransferError>`（payload < 9 = BadChunkHeader；返回分片切片借用）；`encode_chunk(&ChunkHeader, payload: &[u8]) -> Vec<u8>`。
  - `pub struct AckBatch { pub acks: Vec<(u8, u32)> }`；decode/encode（越界拒）。
  - `pub struct Done { pub file_id: u8 }`；`pub struct Verify { pub file_id: u8, pub ok: bool }`；decode_done/decode_verify（verify 缺 ok = MissingField；encode 对称）。
  - 帧信封：`pub fn encode_frame(t: FrameType, payload: &[u8]) -> Result<Vec<u8>, TransferError>`（len 上界判）；`pub fn decode_frame_header(header: &[u8; 5]) -> Result<(u32, FrameType), TransferError>`（len=0 → LenZero；> MAX → FrameTooLarge；type 查表）。
- lib.rs 变更恰三处：doc header 首行改为「AeroFold wire 契约 Rust 侧编解码（relay 面 U-M2-02 T6；transfer 面 U-C-02）。」+ 真源行追加 transfer 页指针 + `pub mod transfer;`。
- 测试（transfer.rs 内 `#[cfg(test)]` 或 tests/ 均可，镜像既有向量加载模式 CARGO_MANIFEST_DIR）：五向量文件各一测试函数——**payload_json 类按 `frame_type` 字段路由 decoder**（1→decode_hello/2→decode_bitmap/4→decode_ack/5→decode_done/6→decode_verify；hex 类直接走帧信封+decode_chunk）（accept 逐项过 + reject 逐项拒 + accept round-trip）；另结构性测试：MAX 恰等合法/MAX+1 拒、len=0 拒、name 恰 255B 过/256B 拒、blake3 非小写 hex 拒、chunk_size 恰 1MiB 过 / 1MiB−1 拒 / 32MiB 过 / 32MiB+1 拒、**size=0 拒 / file_id≠下标拒**。
- 验证：`cargo test -p aerofold-wire` 全绿（含既有 credit/closecode 原样绿）；`cargo fmt --check -p aerofold-wire`；`cargo clippy -p aerofold-wire --all-targets -- -D warnings`。
- commit：`feat(U-C-02): T3 aerofold-wire transfer 编解码+向量消费`。

### T4 aerofold-send 类型层 + manifest + state

- 模块布局（src/ 下）：`lib.rs`（公共面 re-export + crate doc）、`config.rs`、`manifest.rs`、`state.rs`、`error.rs`、`event.rs`。
- `error.rs`：`pub enum SendError` 变体集 = C-11 逐字（Io/Protocol/Timeout/RetriesExhausted/VerifyFailed/SourceLost/CacheLowSpace/CacheIo/StateCorrupt）；Display/Error；`From<std::io::Error>`。
- `config.rs`：`pub struct SendConfig { pub window: usize, pub ack_timeout: Duration, pub retry_max: u32, pub chunk_size: u32, pub bitmap_wait_timeout: Duration, pub verify_wait_timeout: Duration }`；`Default` = 4 / 10s / 8 / 8MiB / 15s / 15s。
- `manifest.rs`：`pub struct FileEntry { pub file_id: u8, pub name: String, pub size: u64, pub blake3: [u8; 32], pub source: PathBuf, pub source_mtime_ms: u64 }`；`pub fn build_manifest(paths: &[PathBuf], chunk_size: u32) -> Result<Vec<FileEntry>, SendError>`（1..=9 判；流式 blake3 64KiB 缓冲；name = file_name 拒绝含分隔符（PathBuf file_name 天然无分隔符，但拒绝 None/非 UTF-8）；size/mtime 快照）。
- `state.rs`：`pub struct SessionState`（C-10 JSON 逐字段）+ `load(path) -> Result<Option<SessionState>, SendError>`（不存在=Ok(None)，损坏=StateCorrupt）+ `store_atomic(&self, path)`（tmp+rename）+ `matches_manifest(&self, manifest, chunk_size) -> bool`。
- `event.rs`：`pub enum SendEvent` = C-12 逐字；`pub trait EventSink: Send { fn on_event(&mut self, ev: SendEvent); }`；`pub struct VecSink(pub Vec<SendEvent>)` 测试用实现（events_dropped 计数面在 session 层，T7）。
- 单测：build_manifest（3 文件哈希对照 blake3 CLI 已知值——测试内嵌 `blake3::hash(b"")` 等库内已知向量对照，禁外部进程）、超限 10 文件拒、state round-trip/损坏拒/matches_manifest 正负。
- 验证：`cargo test -p aerofold-send` 全绿 + fmt/clippy 两 crate。
- commit：`feat(U-C-02): T4 aerofold-send 类型/manifest/state 层`。

### T5 MirrorCache（FR-6.17）

- `cache.rs`：`pub struct MirrorCache { root: PathBuf, session_id_san: String }`；`pub fn new(root: &Path, session_id: &str) -> Result<Self, SendError>`（san 化 + mkdir -p session 目录）；`ensure_space(need_bytes: u64) -> Result<(), SendError>`（fs2::available_space(root) < need → CacheLowSpace{need, avail}——**入参即 C-9「需求字节」，核减公式（清单总字节 − mirrored_bytes()）在 session 层 T6 组装**）；`mirrored_bytes() -> u64`（遍历 `f*` 目录求和 .bin 文件大小，供断点恢复核减）；`mirror_chunk(file_id, chunk_index, bytes) -> Result<(), SendError>`（写 `f{file_id}/{chunk_index:08}.bin`，tmp+rename）；`read_chunk(file_id, chunk_index) -> Result<Option<Vec<u8>>, SendError>`；`cleanup_terminal() -> Result<(), SendError>`（删 `f*` 目录保 state.json，发 TerminalCleaned 由调用层）；`session_dir()`/`state_path()` 访问器。
- 单测：san 化（`a/b:c` → `abc`）、mirror/read round-trip、cleanup 删 bin 保 state.json、ensure_space 用 `u64::MAX` 触发 CacheLowSpace（不依赖真实盘满）。
- 验证：同 T4 闸。
- commit：`feat(U-C-02): T5 镜像缓存`。

### T6 会话核心：HELLO→BITMAP 对账→diff 入队

- `session.rs`（上）：`pub struct SendSession`（持有 manifest/state/cache/config/sink）；`pub async fn run_send<S>(stream: S, manifest: Vec<FileEntry>, cache: MirrorCache, prior: Option<SessionState>, config: SendConfig, sink: impl EventSink) -> Result<SendReport, SendError> where S: AsyncRead + AsyncWrite + Unpin`（**符号名逐字 run_send——契约页 C-10/C-11 以此指称，U-C-03 按名接线**）——本任务只交付**准备+对账段**：①准备段 `cache.ensure_space(清单总字节 − cache.mirrored_bytes())`（C-9 核减公式，断点恢复不双计）→ ②frame_io 写 HELLO（state 恢复时 ResumedFromState 事件 + acked 进度预填）→ ③读循环收齐每文件 BITMAP（bitmap_wait_timeout；迟到=Timeout；非 BITMAP 帧按 C-5 时序规则处理；**会话层校验 chunk_index < ceil(size/chunk_size)，越界 = Protocol 会话错**）→ ④diff = 全分片 − 对端 BITMAP.chunks（**跳过集唯一权威=对端 BITMAP，C-10 现行文本；本地 acked 只用于进度预填与 skipped_chunks=|acked∩BITMAP| 计数，不参与剔除**）→ 待传队列（低 file_id 优先、index 升序）。推送/ACK 环在 T7（本任务 run_send 在 diff 完成后返回 `Ok(SendReport::stub())` 占位——**T6/T7 同 crate，T7 合入完整环，占位 stub 在 T7 删除**，plan 明示防字面执行者留 stub）。
- `frame_io.rs`：`write_frame<W: AsyncWrite + Unpin>(w, FrameType, payload) -> io::Result<()>`（encode_frame + write_all + flush）；`read_frame<R: AsyncRead + Unpin>(r, buf: &mut Vec<u8>) -> Result<Option<(FrameType, Vec<u8>)>, SendError>`（5 字节头 + len−1 body；EOF 于头前 = Ok(None)，头/body 中途 EOF = Io UnexpectedEof）。
- `report.rs`：`pub struct SendReport { pub files: usize, pub chunks_confirmed: u64, pub bytes_confirmed: u64, pub retransmits: u64, pub from_cache: u64, pub events_dropped: u64 }`。
- 单测：diff 三种（空位图全传/半位图交集/满位图零传——交集用「本地 acked 有但对端 BITMAP 无」条目验证重传不跳过（C-10 权威公式））；BITMAP 迟到超时与 BITMAP 越界拒（tokio::time::pause + advance，tokio test-util——T0 dev-dependencies 行已备）；ensure_space 核减公式（预置 mirrored_bytes 后 need 核减正确性）；frame_io round-trip + 截断 EOF。
- 验证：同 T4 闸。
- commit：`feat(U-C-02): T6 对账核心+frame_io`。

### T7 推送/ACK 环：窗口化 + 写穿透确认 + 退避重传

- session.rs 合入完整环（删 T6 stub）：读任务/写循环单任务 select! 形（禁 spawn 多任务共享态——单任务 select! 读帧 vs 发送 tick vs 分片超时 tick，状态全在 SendSession 本体，确定性可测）；发送前取源（mtime/size 复核 → 源变走 cache → ServedFromCache；双无 = SourceLost）；发后入 in-flight（带发送时刻）；ACK 处理（C-6：出 in-flight/入 acked/store_atomic/ChunkConfirmed/窗口放行；**越界条目判协议错优先于未知/重复忽略**）；分片超时扫描（每 250ms tick 或过期间隔，退避延迟按 C-8 `delay_n = min(2^(n-1), 30)`，Retrying 事件，retry_max 超限 = RetriesExhausted）；文件完成（队列空+in-flight 空+全 acked → DONE → FileDone）；VERIFY 等待（verify_wait_timeout，**收到任何合法帧重置计时**——接收端大文件复算以空 ACK 保活；ok=false → 等刷新 BITMAP **复用 bitmap_wait_timeout 超时臂** → 重传周期 ≤ retry_max → VerifyFailed）；全文件完成 → Ok(report) + cleanup_terminal。错误路径清理纪律按 C-9 例外：run 返回 Err 时先 cleanup_terminal 再返回，**SourceLost / CacheLowSpace / StateCorrupt 三变体例外不清理**（裁定 D-C15 已入 C-9 正文）。
- 事件通道：sink 直调（同步 on_event，按 C-12 现行文本）；events_dropped 恒 0 保留字段。
- 集成测试（tests/，tokio::io::duplex 64KiB 缓冲 + 脚本化 fake receiver——receiver 为测试内 async fn，按脚本表驱动：位图预置/写延迟（sleep 模拟写穿透）/丢 ack 清单）：
  1. happy-path 单文件 **11 分片（chunk_size=1MiB——协议下界，fake receiver 可用真 decode_hello 不撞校验；源文件 10MiB+13B=10 满分片+13B 尾包**，内容确定性字节 `b[i] = (i % 251) as u8`）：全 ack、report 计数、DONE/VERIFY 时序、TerminalCleaned。
  2. 位图交集：预置 chunks [0,1,5] → 只发 2,3,4,6.. → fake receiver 断言收到集合恰为差集。
  3. 丢 ack 重传：receiver 丢 chunk 3 首次 ack → 触发 Retrying(attempt=1) → 重发到账 → receiver 幂等去重断言（写盘计数不增）。
  4. 源移走补发：首发中断后删源文件 → 同 session 重跑 → 已镜像分片 ServedFromCache 事件 + 全量完成。
  5. 多文件 2 件窗口独立 + file_id 序。
  6. VERIFY 失败环：receiver 首轮回 ok=false+清位图 → 全量重传 → 二轮 ok=true（retry 预算内）。
  7. CacheLowSpace：ensure_space 预注入 → 首帧未发即错。
- 验证：`cargo test -p aerofold-send`（含 7 集成）全绿 + fmt/clippy。测试超时预算：全套 < 120s（time::pause 驱动虚拟时钟，禁真实 sleep 长等——fake receiver 写延迟用 advance）。
- commit：`feat(U-C-02): T7 推送/ACK/重传完整环+集成测试`。

### T8 文档收尾：TODO/known-issues 登记

- docs/TODO.md 增行：①QUIC 多流并行挂起（R-7；触发=实测吞吐不达 NFR 或 recv 程序收编时）；②frame_io 共用提取挂起（触发=recv 程序收编）；③blake3/crc/fs2 实测回填版本号若与钉版漂移需复核（触发=下一次根表变更）；④cache_root 生命周期治理挂起（C-13：容量上限/LRU/过期清扫——abandoned 与 SourceLost/CacheLowSpace/StateCorrupt 例外路径镜像残留无引擎内清理路径；归属=壳层；触发=U-C-03 接线批）；⑤全仓 rustfmt style_edition 漂移（T3 实证：aerofold-wire lib.rs 131 行/aerofold-report 169 行 rustfmt --check diff，toolchain 1.98.1 规则变迁所致既往面，GC5 fmt 闸已收窄为新代码面；触发=toolchain 对齐批/下一次 rust crate 大改——届时整仓重排单批落地）。
- docs/known-issues.md：无新 KI（本单元无真链面）；若执行期发现即按既有格式登记。
- commit：`docs(U-C-02): T8 挂起登记`。

### T9 门证据 + 全量验证

- 落盘 `.campaign/evidence/client/c02-send-engine.md`：§6 验证矩阵实录（命令+结果+测试计数）、白名单 diff 复核输出、T0-T8 commit 列表、排雷记录（如有）、残余与移交。
- 验证 = §6 全量。
- **本任务无 git commit**（`.campaign/` 在 .gitignore，证据文件本地落盘由编排者核对；GC7「每任务恰一 commit」以 T0–T8 为域）。

## §6 验证总纲（收尾单命令序列，全绿才 result）

1. `cargo test --workspace` → 全 ok（既有 crates 原样绿 + 新两 crate 绿）。
2. fmt 闸（新代码面，GC5 现行口径）：`cargo fmt --check -p aerofold-send` 零输出 + `rustfmt --edition 2021 --check crates/aerofold-wire/src/transfer.rs` 零输出。
3. `cargo clippy -p aerofold-wire -p aerofold-send --all-targets -- -D warnings` → 零告警。
4. 白名单复核（两段式）：`git diff main --name-only` 全量输出 → 逐行比对须全部落在 GC6 白名单前缀内（`crates/aerofold-wire/`、`crates/aerofold-send/`、`wire/vectors/transfer-`、`docs/architecture/wire-contract-transfer.md`、`Cargo.toml`、`Cargo.lock`、`docs/TODO.md`、`docs/known-issues.md`、`docs/learnings/`、`docs/plans/`）；白名单外任何一行 = FAIL（反向扫描盲区已堵，彩排 F17）。
5. `cargo tree -p aerofold-send | findstr /i "aws-lc"` 与 `cargo tree -p aerofold-wire | findstr /i "aws-lc"` → 零命中。
6. 契约一致性抽验：`grep -c '^### C-' docs/architecture/wire-contract-transfer.md` = 15；`grep -n 'MAX_FRAME_LEN' crates/aerofold-wire/src/transfer.rs docs/architecture/wire-contract-transfer.md` 两处同值。
7. 测试计数基线（写入门证据）：aerofold-wire ≥ 既有 6+9 向量断言 + transfer 新增 ≥ 29 向量 + 结构测试 ≥ 8；aerofold-send 单测 ≥ 12 + 集成 7。

## §7 风险与挂起

- R-1 协议过度设计（QUIC 多流/控制帧膨胀）→ C-13 非目标清单锁死；审查面 §3-1 复核。
- R-2 新 dep 解析漂移 → T0 实测回填 + aws-lc findstr 闸。
- R-3 测试慢/平台差异（Windows 文件锁/mtime 粒度）→ 集成测试 chunk_size 取协议下界 1MiB（更小会撞 decode_hello 校验，彩排 F7）；mtime 比较容差 ±2s（FAT 遗留粒度，NTFS 无此虞但 WSL 跨面曾有案——测试断言用整秒截断）；虚拟时钟驱动禁真实长 sleep。
- R-4 state.json 损坏 → StateCorrupt 显式错（C-10），禁静默重建。
- R-5 fake receiver 与真 recv 漂移 → 契约页唯一真源 + 向量双吃预支（recv 程序首任务 = 吃同向量）。
- R-6 fs2 available_space 在 Windows 语义 → T5 单测以 u64::MAX 注入触发，不依赖真实盘；真机抽验写入门证据（打印一次真实 available 值）。
- R-7 单流窗口吞吐天花板（QUIC 多流挂起）→ TODO 登记（T8）；NFR 性能判据在 U-R-04 三网档。
- R-8 T6 占位 stub 被字面执行者遗留 → plan 已明示 T7 删除；审查面 §3-2 复核 run 完整性。

## §8 skill 映射（工序 4 第二阶段产物回填位）

| 任务 | 主绑定 skill | 关键工序 |
|---|---|---|
| T0 钉版 |（轻任务，直派 coder）| 实测回填纪律 |
| T1 契约页 | —（契约工序直派 coder；本环境无 contract-first 具名 skill，彩排 F16） | 真源先行 |
| T2 向量 | —（同上） | 名单锁定 |
| T3 wire codec | TDD（superpowers:test-driven-development） | 向量先行后实现 |
| T4 类型层 | TDD | 红绿循环 |
| T5 缓存 | TDD | 失败面先行 |
| T6 对账 | TDD + systematic-debugging | 虚拟时钟 |
| T7 完整环 | TDD + verification-before-completion | 集成场景表 |
| T8/T9 文档 |（轻任务）| 落盘纪律 |

## §9 勘误（执行期登记）

| # | 位置 | 原文 | 修正 | 来源 |
|---|---|---|---|---|
| §9-0 | C-1/T3/E4/C-8/C-9/C-12/E3 | 制坯初稿五处硬伤：MAX_FRAME_LEN 三处互不一致（33_816_576 vs 0x02014001 vs 正确值 33_619_968）；E4 三条 accept hex 的 len/头字段与字节数不符、truncated 向量 len 错误；C-8 退避序列误写 15（min(16,30)=16）；E3 越界向量用 u32::MAX（合法值）；C-9/C-12 靠 T7 勘误补例外与直修 | 全部已于写入后自审直接改正（现行文本即正确值；C-9 例外/C-12 直调已入正文，T7 无勘误负担） | plan 作者自审（彩排前预修，2026-09-26） |
| §9-1 | 全文 20 处 | 彩排（caliber:plan-reviewer）20 发现：F1 E4 向量 1/2 hex 仍各短一字节（P1）；F2 crc32fast=IEEE≠Castagnoli（P1，换 `crc` crate CRC_32_ISCSI）；F3 C-10/T6 恢复语义三公式互斥（P1，裁定：跳过集唯一权威=对端 BITMAP，acked 仅进度预填）；F4 E6 向量缺 frame_type 路由键（P1，payload_json 类信封全补）；F5 ack 越界 vs 未知忽略优先级；F6 刷新 BITMAP 无超时臂（复用 BITMAP_WAIT_TIMEOUT）；F7/F8 测试 chunk_size 撞 1MiB 下界+分片数算错（改 1MiB/10MiB+13B/11 分片）；F9 size=0 判 BadManifest；F10 越界两义拆分（codec u32 域/会话层分片总数）；F11 空间守门恢复双计（需求=总−已镜像）；F12 缓存治理挂起（T8④）；F13 VERIFY 大文件假超时（空 ACK 保活+合法帧重置）；F14 行数→条数+python 前提⑥；F15 T9 零 commit 例外；F16 contract-first 非具名 skill；F17 白名单两段式全量复核；F18 run→run_send 统一；F19 骨架禁预铺 transport/futures；F20 校验集补 file_id==下标 | 20/20 全部回写（P1×4 修+裁定；P2×4 修；P3×12 修）；零发现面（任务结构/前提实测/算术复核/平台事实）见其审查报告逐项记录 | caliber:plan-reviewer 彩排（2026-09-26，agent_4e4370ff；verdict FIX-FIRST→本轮修复后放行） |
| §9-2 | §5 T2 E4 向量 3 | `chunk-last-short-fragment` hex 少一字节：idx 与 crc 字段间塌缩（28 字符，len=11 声明 15B 实 14B）——彩排审查者声明「15 字节全对」为算术滑手，编排者 T2 落盘后机器抽验（declared vs actual len）逮住 | hex 补一字节对 `00`：…`02`+`00000000`+`0000beef`+`7b` = 30 字符（plan E4 与 wire/vectors/transfer-chunk.json 同窗修，coder 单 commit 勘误 d6c4b7c） | 编排者机器抽验（2026-09-26，T2 收账后 T3 派遣前）；教训=hex 向量一律机器复算不信人肉 |
| §9-3 | GC5/§6.2/T8 | fmt 闸原口径 `cargo fmt --check -p aerofold-wire -p aerofold-send` 零输出不可达：既有 lib.rs（131 行）/aerofold-report（169 行）rustfmt style_edition 漂移先于本单元存在（toolchain 1.98.1 规则变迁，T3 coder 实证 git show HEAD 同炸）——整文件重排违 GC6 最小 diff | 闸收窄为新代码面（`cargo fmt --check -p aerofold-send` + `rustfmt --edition 2021 --check transfer.rs`）；既往面登记 T8 TODO⑤ toolchain 对齐批 | T3 coder 偏差上报（agent_86b37b24），编排者裁定 2026-09-26 |
| §9-4 | T4/T5 | 两处 plan 未明文边界，coder 防御性裁定后提请追认：①build_manifest 对 chunk_size 做 [1MiB,32MiB] fail-fast 校验（参数非哑化，C-3 同区间）；②MirrorCache::new 对 san 化后空串拒绝（防 C-9 布局被空目录名击穿） | 两裁定追认入档（语义与 C-3/C-9 一致，零冲突）；时间戳口径 = 手写 civil_from_days（Hinnant 算法）RFC 3339 UTC 秒级（零新 dep 约束下保 C-10 逐字段契约），state.rs doc 已钉 | T4/T5 coder 报告（agent_75dd2f4f，eb1dc53/6ffb525），编排者追认 2026-09-26 |
| §9-5 | T6 | coder 四项执行期裁定报备：①sink `impl EventSink + 'static` 上界（Box<dyn> 默认 'static，调用方零感）+ await 跨持 &mut（dyn EventSink Send 非 Sync）；②read_frame 的 buf = 跨帧复用载荷暂存（返回所有权副本）；③位图收齐前流干净收尾 = Protocol（会话不可完成）；④事件序钉死 = SessionStarted 在 HELLO 后、ResumedFromState 在 BITMAP 收齐后（skipped 带真值）；另 run_send 落地形态 = 第 2 位独立入参 `session_id: &str`（§9-4 预裁定缺口兑现） | 四裁定全部追认（与 C-5/C-10/C-12 语义一致）；session_id 形态固化进 T7/U-C-03 接线面 | T6 coder 报告（agent_30a55eb7，842f795），编排者追认 2026-09-26 |
| §9-6 | T7 | 两项结构性发现：①select! 取消会撕裂 read_frame 多段 await 的帧界 → coder 新增 `FrameReader` 状态机（半截帧进度驻本体，任意 await 点取消后重入即续；write_all 同理留臂体内完整执行）；②plan 隐含死锁：对端 BITMAP 预置分片被跳过后本轮永无 ACK，DONE 门（全分片 acked）永不满足 → init_xfers 将对端 BITMAP 条目并入确认集（FR-6.13 发送端信任位图=对端已确认；同时修复恢复会话同类死锁面），report.chunks_confirmed 仍只计本轮真实 ACK（场景 2 计 8 不计 11） | 两项均追认：①为正确性必要面（取消安全是 run_send 生存条件）；②与 C-5「跳过」+C-7「DONE=全部分片已推送完毕」语义自洽——跳过集即视同已确认，属 C-5/C-7 的操作化补全而非语义变更；契约页无需改（发送端内部状态机实现面） | T7 coder 报告（agent_552ccc51，86a02cf），编排者追认 2026-09-26 |
| §9-7 | 阶段5 审查 | 独立审查（code-reviewer）APPROVE-with-fixes 六项：P1 重试计数双杀（push_chunk 覆盖归零 + apply_bitmap 清表 → 退避永不升级/RetriesExhausted 死代码/永久丢 ack 永挂）；P2 build_manifest 漏 size≥1/name≤255B fail-fast（空文件上线即被对端 BadManifest 关流）；P3×4（串行推进未登记/错误清理无事件/updated_at 死字段/契约页首行缩进） | fix loop 单 commit cdca0b5：计数迁独立 HashMap（仅确认清零，C-8 周期不变性兑现）+场景 8/9（RetriesExhausted 可达、Retrying 序列 1/2/3×1000/2000/4000）；manifest 双判定+边界测试；TerminalCleaned 补发；updated_at store 时刷新；页眉顶格。**串行推进裁定**：多文件完全串行（file_id 序）为 C-8「窗口独立」的合法收缩落法（接收端视角无违约，吞吐优化挂 R-7 同批），追认入档 | code-reviewer 报告（agent_ac7fb8cc）+ coder fix（agent_614ac996，cdca0b5），编排者验收 2026-09-26 |
