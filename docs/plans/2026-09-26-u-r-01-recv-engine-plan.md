# U-R-01 接收引擎核心 plan（caliber ML · campaign aerofold-recv 单元 1/4）

- 日期：2026-09-26 夜；分支 `2026-09-26-u-r-01-recv-engine`（基于 U-C-04 末笔 65e9f2a）
- brief `.campaign/program/U-R-01-brief.md`；台账 `.caliber/exec/2026-09-26-u-r-01-recv-engine/progress.md`；门证据 `.campaign/evidence/recv/r01-recv-engine.md`

## §1 对齐快照

**目标重推**：纯 Rust 无 UI 的接收引擎 crate——aerofold-recv：按契约页（docs/architecture/wire-contract-transfer.md，U-C-02 冻结真源）实现对端：HELLO 消费→本地位图（SQLite 持久化）→BITMAP 上报→CHUNK 接收（crc32c 校验+seek 定位写 .part）→写穿透 ACK（批量 N=16/1s）→DONE→整文件 BLAKE3→VERIFY→失败刷新位图环；.part+位图宕机恢复（FR-5.9/6.10/6.2）；位图权威方语义（C-5/C-10 对偶）。含 frame_io 共用提取（新 crate aerofold-frameio，U-C-02 TODO 触发=recv 收编；aerofold-send 改引并删自有拷贝）。不含 UI（U-R-03）、不含打洞应答/探针（U-R-02）、不跑真链（U-R-04）。

**道层**：协议字节级与契约页/向量逐字一致（与 aerofold-send 同源双吃）；位图=接收端权威（宕机/重启后位图即真相）；写穿透=ACK 只在落盘后；每任务一 commit。失败形状 = 位图与 .part 失步（ACK 了没写/写了没记）/恢复路径静默重传浪费/SQLite 锁面死锁/向 send crate 反向依赖。

**方案确认**：折叠（fold_grant: srs_frozen + 契约页已冻结=程序级方案覆盖；接收端设计=契约页对偶，无新架构决策）。

**五维复量**：影响面 = 新 crate aerofold-recv + aerofold-frameio（新）+ aerofold-send（frame_io 收编改引）+ 根钉版表（rusqlite）；风险 = 中高（数据面核心对偶+SQLite 新 dep）；维持 ML。

**前提**：①契约页+transfer 五向量冻结在案（C-0..C-14）；②aerofold-send 41+9 测试基线（收编 frame_io 后必须原样绿）；③rusqlite bundled 形态（libsqlite3-sys cc 编译，MSVC 在位；aws-lc 零风险——无 crypto 依赖链，T0 tree 证）；④SQLite 文件=会话域（`<root>/<session_san>/recv.db`），FR-6.2 三层持久化=库表承载；⑤cargo 直调+CARGO_TARGET_DIR 纪律同前。

## §2 Global Constraints（沿 U-C-02/03 同名条，特列如下）

- **GC-A 白名单**：`crates/aerofold-recv/`（新）、`crates/aerofold-frameio/`（新）、`crates/aerofold-send/`（**frame_io 收编面**：删 src/frame_io.rs、src/session.rs 错误映射改写+`codec_err` 迁址、src/error.rs（codec_err 落位）、lib.rs 模块行/pub use、Cargo.toml 依赖行、frame_io 自带 9 单测随迁改写——其余零触碰）、根 `Cargo.toml`/`Cargo.lock`、`docs/{TODO,known-issues,learnings,plans/本 plan}`。**禁碰**：aerofold-wire/transport*/report、server/、client/、tools/、wire/vectors/、契约页。
- **GC-B 向量双吃**：aerofold-recv 测试必须直吃 `wire/vectors/transfer-*.json` 五件 29 向量（CARGO_MANIFEST_DIR 锚定，镜像 wire crate 模式）——recv 侧 codec 校验与 send 同源。
- **GC-B2 零自有编解码**：recv 禁自写 transfer 编解码（JSON/帧字节一律经 aerofold-wire；实测 transfer.rs 公共面已全覆盖 recv 所需——decode_hello 内建九项校验/decode_chunk/decode_done/encode_bitmap/encode_ack/encode_verify/encode_frame/decode_frame_header）。
- **GC-C 验证闸**：workspace `cargo test --workspace` 全绿（132+新增基线不降；send 41+9 收编后原样）；`cargo clippy -p aerofold-recv -p aerofold-frameio --all-targets -- -D warnings`；`cargo fmt --check` 新 crate 面；aws-lc 三 crate tree 零；白名单两段式（基线锚 65e9f2a）。
- **GC-D 人工项顺延**（用户夜班裁定）：本单元全可自测（duplex 回环）；真链归 U-R-04。

## §3 Review Focus

1. 位图/落盘失步面（ACK 时序 vs SQLite commit vs .part flush 的崩溃窗口）；2. 恢复语义（重启后位图重载→BITMAP 上报→send 交集重传不丢不重）；3. SQLite 并发/锁（单连接 WAL？同步 pragma 钉死）；4. 写穿透批量（N=16/1s 双触发）；5. frame_io 收编零回归（send 41+9 原样）；6. 契约对偶完备（六帧型全实现+三码 N/A）。

## §4 契约矩阵

- **C-1 依赖**：根表 += `rusqlite = { version = "0.3x", features = ["bundled"] }`（实测回填）；aerofold-frameio = { aerofold-wire(path)+tokio(workspace) }；aerofold-recv = { aerofold-wire(path)/aerofold-frameio(path)/tokio(workspace)/serde_json/blake3/crc/rusqlite(workspace) }（**恰七件；禁引 aerofold-send（反向依赖）与 fs2**——recv 无空间守门义务；dev-dep 引 aerofold-send 仅限 tests 互喂）。
- **C-2 frameio crate**：从 aerofold-send/src/frame_io.rs 平移，**错误型重构**（原 read_frame/FrameReader 返 SendError、frameio 禁依赖 send——逐字平移编译不可能，彩排 F1）：新 `FrameError { Io(io::Error), Protocol(TransferError) }`；`write_frame`/`read_frame`/`FrameReader` 公共签名改返 FrameError；send 侧适配 = session.rs 各调用点错误映射改写（FrameError→SendError::Io/Protocol）+ `codec_err` 迁址 error.rs（或就地私有，T0 coder 钉一种报备）；frame_io 自带 9 单测随迁、断言按 FrameError 等价改写。doc 钉「U-R-01 收编，双 crate 共用」。
- **闸口径（彩排 F2）**：send = 32 单测+9 集成（逻辑零改动）、frameio = 9（错误型等价改写）、workspace 总 132 不降（9 个换包不消失）。
- **C-3 存储层 store.rs（SQLite）**：`RecvStore::open(root, session_id)`——库文件 `<root>/<session_san>/recv.db`（**session_san = 契约 C-9 同源规则：剔除 `[A-Za-z0-9_-]` 外字符**——session_id 来自 HELLO=外部输入，禁原样拼路径）；表：`files(file_id INTEGER PK, name TEXT, size INTEGER, blake3 TEXT, done INTEGER, verified INTEGER)`、`chunks(file_id INTEGER, idx INTEGER, crc INTEGER, PRIMARY KEY(file_id,idx))`、`meta(key TEXT PK, value TEXT)`（session_id/chunk_size/created）；pragma：journal_mode=WAL、synchronous=FULL（写穿透语义要求落盘才 ACK——FULL 是 ACK 语义的一部分，doc 钉）；位图查询→BITMAP 帧（chunks 表全列=稀疏位图；contiguous=从 0 连续计数）。
- **C-4 .part 语义**：`<root>/<session_san>/f{file_id}.part`；seek 定位写（chunk_index×chunk_size 偏移 write_all+flush）；**落盘序 = .part write+flush → SQLite insert+commit → ACK**（崩溃窗口任一点断电：.part 有数据而位图无 → 重启后该分片不在位图 → send 重传 → 覆写同偏移幂等安全（FR-6.8 对偶）——失步方向单向安全，doc 钉此不变量）；全文件 VERIFY ok → .part rename 为最终名 `<name>`（同目录原子）+verified=1；.part 与最终文件同目录（接收目录由调用方给 root）。
- **C-5 引擎 run_recv**：`pub async fn run_recv<S>(stream: S, root: PathBuf, session_hint: Option<&str>, config: RecvConfig, sink: impl RecvEventSink) -> Result<RecvReport, RecvError>`——流程：读 HELLO（session_hint 不符=Protocol）→**恢复态判定表（彩排 F5）**：db 文件存在 → 载 meta+files 与本次 HELLO 逐字段比对（session_id/chunk_size/files 三元组，镜像契约 C-10）——全一致=恢复态（位图从 chunks 表出）；任一不符=StateCorrupt；db 不存在=新态建库 → 每文件 BITMAP（恢复态从 chunks 表，新态空）→ 收 CHUNK：**会话层界判定先于一切**（file_id ≥ files.len() 或 chunk_index ≥ ceil(size/chunk_size) = Protocol 关闭会话——防稀疏文件磁盘炸弹，彩排 F4）→ decode→crc32c 复算错=丢弃不发 ACK（等重传）+ProtocolNote；对→.part 写→store 记→入 ACK 批；批双触发（16 条/1s）flush ACK；**VERIFY 前尾批 flush + 复算保活（彩排 F3）**：DONE+收齐后先 flush 尾部残批；BLAKE3 流式复算按 64MiB 分段，段间发空 ACK 帧（契约 C-8 保活义务，段粒度=测试可注入参数）；VERIFY ok/fail→fail:清该文件 chunks 表+发刷新 BITMAP→重收环（≤retry_max=8→VerifyFailed）；全文件 verified→**转正序（彩排 F6）：先 .part rename 最终名，后 commit verified=1；恢复幂等=verified=1 且 .part 在→补 rename；最终名已存在且 verified=1→跳过**→Ok(report)+store 保留。
- **C-6 事件面 RecvEvent**：SessionStarted{files,total_bytes}/FileProgress{file_id,acked_in_file,total_in_file}/FileVerified{file_id}/ProtocolNote(&'static str)/SessionDone{files_verified,bytes_total}——T1 钉全表含 RecvEventSink trait+VecSink；G4（sid %.8s/文件名可入载荷）。
- **C-7 错误 RecvError**：Io(std::io::Error)/Protocol(&'static str)/Timeout(&'static str)（**reserved——本版零触发路径，doc 注明 U-R-02 探针面消费**）/VerifyFailed{file_id}/StoreError(rusqlite::Error)/StateCorrupt(&'static str)；T1 钉 RecvConfig 全字段：retry_max=8/ack_batch_n=16/ack_flush_interval=1s/rehash_segment_bytes=64MiB。
- **C-8 非目标**：UI（U-R-03）/打洞应答（U-R-02）/真链（U-R-04）/加密（承载层）/多会话并发（单 run_recv 一会话——壳层可多开）。
- **C-9 测试对偶面**（tests/recv_loop.rs，duplex+fake sender 只读参照 send 测试形态）：①happy 11 分片（对 send T7 场景 1 同参数——**跨 crate 互喂**：直接用 aerofold-send 真 run_send 喂 aerofold-recv 真 run_recv（dev-dep 引 send=契约活体互证，最强对账））②断点续传：预置半位图+半 .part→BITMAP 差集→只补缺③VERIFY 失败环④crc 错分片拒+重传后过⑤重复分片幂等⑥.part 崩溃窗口模拟（写 .part 后不 commit→重载→重传覆盖安全）⑦向量双吃五件⑧**越界拒收**（file_id/chunk_index 越界帧→Protocol 会话错，彩排 F4）。

## §5 任务序列

- T0：钉版（rusqlite bundled+回填）+ aerofold-frameio 新 crate（平移+send 收编+send 测试迁移）——**send 41+9 原样绿是本任务闸**。
- T1：aerofold-recv 骨架：RecvConfig/RecvError/RecvEvent/store.rs（SQLite 全表+pragma+CRUD 单测）。
- T2：.part 写入器（seek/flush/转正 rename）+崩溃窗口单测（模拟三断点）。
- T3：run_recv 对账段（HELLO/BITMAP/恢复态重载）+向量双吃五件。
- T4：run_recv 完整环（CHUNK/ACK 批/DONE/VERIFY/刷新位图环）。
- T5：集成七场景（含 send↔recv 真互喂——dev-dep 引 aerofold-send）。
- T6：登记批（TODO/KI/learnings：frameio 收编销项+SQLite 钉版记录）。
- T7：门证据+§6 全量（零 commit）。

## §6 验证总纲

①workspace cargo test --workspace 全绿（132+recv/frameio 新增+send 原样）；②clippy/fmt 新 crate 面；③aws-lc 三 crate tree 零；④白名单两段式（基线 65e9f2a）；⑤send 集成 9 场景原样绿（收编零回归）；⑥向量双吃计数（29 向量 recv 侧断言）。

## §7 风险

R-1 rusqlite bundled 编译时长/MSVC（T0 实测记录）；R-2 WAL+FULL 性能（8MiB 分片级 commit——吞吐可接受性记入证据，劣化则 batch commit 语义再裁定=延期决策档）；R-3 send↔recv 互喂测试的时序耦合（双虚拟时钟冲突——单时钟驱动双引擎，advance 步进共享）；R-4 frame_io 收编破坏 send 基线（T0 闸拦）；R-5 .part 转正 rename 跨设备（同目录=同设备，无风险）。

## §8 skill 映射

T0（收编纪律）/T1-T4（TDD）/T5（verification-before-completion：七场景表+互喂）/T6-T7（落盘）。

## §9 勘误

| # | 位置 | 原文 | 修正 | 来源 |
|---|---|---|---|---|
| §9-0 | 全文 11 处 | 彩排 11 发现：F1 frame_io 错误型返 SendError、frameio 禁依赖 send → 逐字平移编译不可能（P1）；F2「send 41+9 原样」数值不可过（9 单测在 frame_io.rs 内，迁后 send=32+9）（P1）；F3 复算期空 ACK 保活义务缺失（契约 C-8）；F4 越界 chunk_index 会话层判定缺失（稀疏文件磁盘炸弹）；F5 恢复态判据/StateCorrupt 触发条件未钉；F6 转正两步序+恢复幂等留白；F7 Timeout「可有可无」逃逸；F8 fs2 问号+漏 rusqlite；F9 session_san 未定义（路径穿越面）；F10 RecvEventSink/RecvReport/RecvConfig 未入钉定清单；F11 零自有编解码未成禁令 | 11/11 回写：FrameError 型+GC-A 扩面（F1）；闸口径 32+9/9/132（F2）；保活=尾批 flush+64MiB 分段复算段间空 ACK（F3）；界判定先行+场景⑧（F4）；恢复判定表（F5）；转正序+幂等（F6）；Timeout reserved（F7）；清单钉死七件（F8）；C-9 同源 san（F9）；T1 全表（F10）；GC-B2 禁令（F11）；时序/乱序/dev-dep 边界/平台面零发现 | caliber:plan-reviewer 彩排（2026-09-26，agent_5977cde4；verdict FIX-FIRST→修复后放行） |
