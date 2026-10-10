# AN-05 aerofold-core facade 抽取 — 执行 plan（M/ML）

> 单元：AN-05（aerofold-android 程序）｜定级：M 主级 / ML 子档（缺席默认，可翻盘）
> 执行形态：T1-T2/T6-T7 inline（判断类收回），T3-T5 机械迁移批（coder 派发或 inline，见 §6 预分配表）
> 硬约束（brief 逐字）：桌面双端既有闸全绿零行为变；壳留平台适配；鸿蒙 FFI 边界预留（本程序不消费）
> 行尾：LF｜G4 纪律随行：票据与 payload 不入日志/指标/git

## 0. 头号发现（阶段 1 双轨收口，改变工作量判断）

**壳/核切分已完成约 90%**——`commands.rs:1-3` 模块头明文「壳/核切分：`*_command` 壳只解 dir + 调内核；`*_core` 内核为纯逻辑（&reqwest::Client + &Path 注入）」；约 30 个 `*_core` 已零 tauri（register_device_core:86 / session_get_core:163 / pair_prepare_core:332 / pair_core:494 / fetch_relay_offer_core:547 / session_accept|reject|complete_core / sign_ws_nonce_core:733 / ws_auth_frame_core:780 / keys_list_core:1156 / keys_create_fixed_core:1208 / allowlist_*_core / history_list_core:1556 / device_id_get_core:1599 / pending_recv_list_core:1650 / diag_trace_core:1474 / checkup_run_core:576 等）；`identity.rs`/`rest.rs`/`strict_direct.rs`/`testutil.rs` 四文件 grep tauri=0；`settings.rs` `load_from/save_to/update_with`（:87/:97/:126）与 `send_sessions.rs` dir 核、`presence.rs` `PresenceCore<S: EventSink>`（:62）已是注入缝形态；`start_send` 已收 `cache_root: PathBuf`、`answer_start` 已收 `recv_root: PathBuf`。

**真工作量 = 4 处残余 AppHandle 穿透注入化 + 已解耦代码物理归位**，非「解耦 50 命令」。

## 1. 方案确认记录（阶段 1 双轨对照）

| 维度 | A：core 落 crates/ 根 workspace | B：原地解耦先行（零新 crate） | C：壳内兄弟 crate（src-tauri workspace 第二成员） |
|---|---|---|---|
| 风险 | **高**：R1 构建炸点+闸环境变更+静态桥分叉 | 低：每 commit 闸可验 | 低-中：lock 不动，迁移纯机械 |
| 工作量 | 大（迁移+三条红线重议+闸机装 cmake/NASM） | 中（4 处 trait 化） | 中（≈B+git mv+路径修复，约 7k 行搬家） |
| 可逆性 | 差：lock/树污染回滚脏 | 优：不迁即可停 | 良：crate 整删即回原状 |
| 验证难度 | 高：六步闸全重对基线 | 低：79 绿原样 | 低：三闸同命令，仅绿数分布回写 runbook |

**A 被三条既定红线否决（实证）**：①根 `Cargo.lock` 零 reqwest/aws-lc（grep 实证 0 vs 壳 lock 9），根 `Cargo.toml` rustls 钉 ring 特性注释逐字「防 aws-lc-rs 经 feature unification 混入（**R1，Windows 构建炸点**）」——core 含 `rest.rs`(reqwest)+`tls_pq.rs`(aws-lc-rs) 进根 workspace = 闸环境契约变更，「零行为变」第一步即假；②`crates/aerofold-report/Cargo.toml` G1「禁引第三方 HTTP 客户端族」+`aerofold-checkup`「引擎零 HTTP」= crates/ 既定纪律「引擎零 HTTP、REST 归壳」；③`client/src-tauri/Cargo.toml:2` 逐字「独立于根 workspace……本壳不得并入」——双 lock 是 feature unification 隔离墙。

**裁定（缺席默认，可翻盘）：B+C 合并**——先做 B 的 4 处穿透注入化（diff 零逻辑改动），同批接 C 的物理落位（`client/src-tauri/core/`，crate 名 `aerofold-core`/lib 名 `aerofold_core`，src-tauri workspace `members = [".", "core"]`）。落点说明：任务字面只写「不依赖 tauri 的 core crate」未指定 workspace 归属；crates/ 落点被上列红线否决，取壳内兄弟 crate。判据=core 内零 tauri 符号（grep 级可验收），鸿蒙 FFI 边界真实成立。**若用户裁定必须落 crates/，需先立项重议 R1/G1/壳独立三纪律**（此为唯一翻盘路径）。

反直觉路线留档：按域拆多 crate（自否：九处全局静态共享 CmdError/RestClient 脊柱，11.7k 行拆 5+ crate 只增版本对账面，鸿蒙消费者出现前无收益）；纯函数层最小抽取（自否：不碰 rest.rs 则无第二消费者，crate 化失去理由；FFI 消费的是 REST/会话流非纯函数）。

## 2. 前提与挂起

- 前提：`cargo test --workspace`（根，188 绿）与 `cd client/src-tauri && cargo fmt --check -p aerofold-ui && cargo clippy --all-targets -- -D warnings && cargo test`（79 绿）开工前复测一次留基线行。
- 挂起：live smoke（AEROFOLD_LIVE）网络闸不进本单元必跑面（同 final-verify 缺省口径）；T5 后可选跑一轮 PQ 回归（R-N5 触发器）。

## 3. GC（全局约束）

- **GC-N1 零行为变**：既有闸全绿；`client/src-tauri/tests/` 与 `examples/` **零 diff**（import 路径靠再出口保活）；根 workspace 闸 188 绿零变化。
- **GC-N2 根扰动零**：`git diff --stat` 对根 `Cargo.toml`/`Cargo.lock` = 空。
- **GC-N3 core 零 tauri 符号**：`grep -rn "tauri::\|AppHandle\|use tauri" client/src-tauri/core/src/` → 0。**注释同口径**（自嵌断言家族）：core 内注释禁写 `tauri::`/`AppHandle` 字面（迁移时用「壳」「平台层」表述改写，原文档注释中该字面随迁时替换）——否则 grep 自伤红。
- **GC-N4 单一钉版口**：壳 workspace 内三方依赖唯一钉版口 = `client/src-tauri/Cargo.toml [workspace.dependencies]`（T1 立口，逐字搬现有规格含 default-features/features）；crate 侧 `workspace = true` 引用，禁旁路直写（沿根 workspace CONVENTIONS 同款纪律）。
- **GC-N5 静态桥不迁**：`TRAY_PENDING`/`WINDOW_FOCUSED`（lib.rs:31-32）与 `pending_flash_set`（commands.rs:1105）同留壳（双方同 crate，无分叉面）；禁 core 出现同名静态。
- **GC-N6 装配时序不变量**：`install_pq_provider()`（迁 core 后 = `aerofold_core::tls_pq::install_pq_provider()`）必须为 `run()` 首行、先于一切网络面（KI-018b 切点）；迁移不改调用序。
- **GC-N7 G4 照旧**：票据/payload 不入日志/指标/git；迁移禁新增日志行。
- **GC-N8 runtime 所有权**：loop 类入口 spawn 归壳/宿主（core 只出 async fn/循环体）；core 内部既有 `tokio::spawn` 保留但 lib.rs doc 注明「调用方须持 tokio runtime」。

## 4. 契约矩阵（CTR-N）

| # | 契约 | 内容 | 消费 |
|---|---|---|---|
| CTR-N1 | EventBridge 注入缝 | core 定义 `pub trait EventBridge: Send + Sync { fn emit(&self, event: &str, payload: serde_json::Value); }`（形制=presence.rs:45 EventSink 判例）；壳实现 `pub struct TauriEventBridge(pub tauri::AppHandle)`——`let _ = self.0.emit(event, payload);`（emit 失败吞语义逐字保持）；G4 载荷纪律不变 | T2 |
| CTR-N2 | 目录注入缝 | 一次性解析面（start_send/answer_start）：签名增 `identity_dir: PathBuf` 参数（沿 `cache_root`/`recv_root` 既有注入判例）；循环重解面（keyring rotation_loop）：收 `dir_of: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>`（「dir 上下文每轮现解」语义逐字保持） | T2 |
| CTR-N3 | 壳 workspace 双成员 | `client/src-tauri/Cargo.toml [workspace] members = [".", "core"]` + `default-members = [".", "core"]`（裸 cargo test/clippy 覆盖两成员）；core path=`client/src-tauri/core/`；**crates/* 的 path 依赖只写在壳 `[workspace.dependencies]`（路径基准=壳 manifest，`../../crates/*` 不变），core 侧一律 `workspace = true` 零路径**（禁版本/特性字段+禁相对路径双源） | T1 |
| CTR-N4 | 再出口保活 | **lib.rs 模块表逐字不动**（GC-N1 强化）：①零壳件模块（identity/rest/strict_direct/testutil/tls_pq）——lib.rs 行改模块再出口 `pub use aerofold_core::<m>;`，物理文件移除；②有壳件模块（settings/send_sessions/presence/checkup/keyring/send_engine/recv_answer/commands）——壳侧同名文件保留为**薄 shim**（`pub use aerofold_core::<m>::*;` + 壳件定义），`pub mod` 行不动。`aerofold_ui_lib::<mod>::<item>` 全路径零断（tests/、examples/ 零 diff=闸本身） | T3-T5 |
| CTR-N5 | 三闸命令终态 | fmt：`cargo fmt --check -p aerofold-ui -p aerofold-core`；clippy/test 裸跑（default-members 覆盖）；**runbook final-verify.md 回写**：三闸命令行+绿数分布（79 拆壳/核两包合计 ≥79） | T6 |
| CTR-N6 | FFI 边界形态 | core=纯 Rust lib：async fn 入口（调用方驱动）、`EventBridge` 由宿主实现、runtime 由宿主提供；**不产 C-ABI**（本程序不消费）；成文于 core/src/lib.rs 模块 doc | T6 |
| CTR-N7 | 错误/类型迁移 | `CmdError`（commands.rs:34）迁 core（含 C-4 取码注释逐字随迁）；`server_base`/`server_base_from`/`identity_or_missing` 等纯件迁 core；壳留 `resolve_identity_dir`/`device_token`/`toggle_autostart`/`open_recv_dir`/`pending_flash_set`/`diag_trace` 壳 | T3-T5 |
| CTR-N8 | 迁移形态 | 优先 `git mv`（保历史）；改名/拆分处逐文件登记；测试随函数同迁（`#[cfg(test)]` 块跟函数走） | T3-T5 |

## 5. 任务块

### T1 壳 workspace 双成员基建

画像：性质=构建；难度=集成；领域词=[workspace, 钉版]。
步骤：①`client/src-tauri/Cargo.toml` 立 `[workspace.dependencies]`（GC-N4）：共享三方件逐字搬现有规格（serde/serde_json/tokio/tokio-tungstenite/rustls〔default-features=false+features 含 ring+aws_lc_rs 逐字〕/futures/reqwest〔default-features=false+rustls-tls,json〕/url/ed25519-dalek/rand/base64/sha2/time）+ 7 个 aerofold-* path 件（相对路径不变，仍 `../../crates/*`——workspace.dependencies 在壳 manifest 内，路径基准同文件）；壳 `[dependencies]` 同批改 `workspace = true`；tauri/插件/env_logger 留壳直写（单源自然成立）；②`[workspace] members = [".", "core"]`+`default-members = [".", "core"]`；③建 `client/src-tauri/core/Cargo.toml`（name=aerofold-core，edition=2021，依赖=共享件 workspace=true 子集+`aerofold-transport/transport-quic/send/recv/wire/checkup`）+`core/src/lib.rs` 空骨架（`// AN-05：aerofold-core——不依赖 tauri 的业务装配层`）。
Interfaces：Consumes=GC-N4/CTR-N3；Produces=Cargo 三件+core 骨架。
验证期望：
- `cd client/src-tauri && cargo test` → 全绿（79 不减）；`cargo metadata --no-deps --format-version 1 | grep -c "aerofold-core"` → ≥1
- `git diff --stat Cargo.toml Cargo.lock`（仓根）→ 空（GC-N2）
- `git diff client/src-tauri/Cargo.lock | grep -cE "^[+-]version"` → `0`（第三方版本行零变化；aerofold-core 包条目新增属预期）
- `grep -c "workspace = true" client/src-tauri/core/Cargo.toml` → ≥10（依赖全走钉版口）

### T2 四穿透注入化（B 段，就地改造零搬迁）

画像：性质=重构；难度=判断；领域词=[注入缝, 事件桥, runtime]。
步骤（逐点，每点一 commit 粒度可并）：
1. `send_engine.rs`：`start_send` 签名 `app: AppHandle` → `bridge: Arc<dyn EventBridge>, identity_dir: PathBuf`（参数序：bridge/dir 置原 app 位，其余逐字不动）；`BridgeSink` 改持 `Arc<dyn EventBridge>`（`let _ = self.app.emit(SEND_EVENT, SafePayload::from(ev));` → `if let Ok(v) = serde_json::to_value(SafePayload::from(ev)) { self.bridge.emit(SEND_EVENT, v); }`——emit 失败吞语义保持，序列化失败同吞（DTO 全 Serialize 实践不可失败，防御面））；`device_token(&app)` → `identity_or_missing(&identity_dir)?.token`；`send_sessions::upsert/clear(&app,…)` → 就地增 dir 核 `upsert_to/clear_at(dir,…)`（AppHandle 薄壳保留原名转发），调用点改传 `&identity_dir`；`report_relay_usage(&app,…)` → 收 `bridge: Arc<dyn EventBridge>+identity_dir: &Path`。
2. `recv_answer.rs`：`answer_start` 同构（`RecvBridgeSink` 泛化；`recv_root` 已注入不动）。
3. `keyring.rs`：拆 `rotation_loop(dir_of: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>, bridge: Arc<dyn EventBridge>) -> impl Future`（loop 体逐字过，`tauri::async_runtime::spawn` 移出循环体归壳；「dir 上下文每轮现解」逐字保持）；`start(app)` 薄壳归壳（lib.rs setup 调用面不变：`crate::keyring::start(app.handle().clone())` 壳签名保持，内部=构造 TauriEventBridge+dir_of 闭包（`move || resolve_identity_dir(&app).ok()`）+spawn rotation_loop）；「key-rotated」emit（:350）走 bridge。
4. 静态桥：裁定留壳记 GC-N5，零代码改动（核对 `grep -c "TRAY_PENDING" client/src-tauri/core/src/*.rs` 不存在即过——core 未建时跳过，T7 复验）。
Interfaces：Consumes=CTR-N1/N2；Produces=注入缝就位的五文件。
验证期望：
- 三闸全绿（79 不减）；`grep -c "AppHandle" client/src-tauri/src/send_engine.rs client/src-tauri/src/recv_answer.rs` → 各 `0`（签名面消净；`use tauri::` import 行随删）
- `grep -c "async_runtime::spawn" client/src-tauri/src/keyring.rs` → `0`（spawn 归壳后）
- `git diff --stat client/src-tauri/tests/ client/src-tauri/examples/` → 空（GC-N1）

### T3 物理迁移批 1（零 tauri 五件+共享件）

画像：性质=迁移；难度=集成。
步骤：`git mv` `identity.rs`/`rest.rs`/`strict_direct.rs`/`testutil.rs`/`tls_pq.rs` → `core/src/`；`core/src/lib.rs` 声明五模块；`CmdError`+`server_base`/`server_base_from`/`TAURI_DEFAULT_SERVER`/`identity_or_missing` 等纯件自 commands.rs 迁 `core/src/commands.rs`（后续批次共用）；`to_cmd_error`/`checkup_error_name` 等映射件随迁；壳侧 import 改 `aerofold_core::`；壳 `commands.rs` 留 `pub use aerofold_core::commands::*;`；`run()` 首行改 `aerofold_core::tls_pq::install_pq_provider();`（GC-N6 序不动）。
验证期望：
- 三闸全绿；`grep -rn "tauri::\|AppHandle\|use tauri" client/src-tauri/core/src/` → `0`（GC-N3 首验）
- `grep -c "install_pq_provider" client/src-tauri/src/lib.rs` → `1` 且位于 `pub fn run()` 首段（人工核对行序）
- tests/examples 零 diff（GC-N1）

### T4 物理迁移批 2（presence/settings/send_sessions/checkup 主体）

步骤：`git mv` 四文件 → core；`settings.rs`：`Settings`+`load_from/save_to/update_with` 迁 core，`load(app)/save(app)/settings_dir(app)` 薄壳留壳 commands.rs（或改调 `load_from(&dir)` 直消）；`send_sessions.rs` 全体 dir 参数化迁 core（`identity_dir(app)` 解析留壳）；`presence.rs` 全文迁 core（EventSink trait 随迁）；壳侧留 `PresenceSink(AppHandle)` 实现 `aerofold_core::presence::EventSink`（emit 失败吞逐字）；`checkup.rs` 主体迁 core（`checkup_run_core`+DTO+取消表），`register_cancel_listener(app)`（:393）留壳（tauri 事件监听=平台件），回调调 `core::checkup::cancel_session`。
验证期望：
- 三闸全绿；GC-N3 复扫=0；tests/examples 零 diff；`grep -c "fn register_cancel_listener" client/src-tauri/src/*.rs` → `1`（留壳在场）

### T5 物理迁移批 3（send_engine/recv_answer/keyring 主体+commands 核面）

步骤：三文件主体 `git mv` → core（壳侧留 BridgeSink 构造点/循环 spawn 点的薄组装——凡持 `TauriEventBridge` 的装配代码留壳）；commands.rs 的 ~30 个 `*_core`+DTO 类型（PairFileIn/SessionInfo/DeviceInfo/WsAuthFrame/MeInfo/PendingRecvSession/FileStat/CheckupProgress 等）迁 `core/src/commands.rs`；壳 `commands.rs` 收敛为 48 个 `#[tauri::command]` 薄壳+`resolve_identity_dir`/`device_token`/`toggle_autostart`/`open_recv_dir`/`pending_flash_set`/`diag_trace` 壳+`pub use aerofold_core::commands::*;`；`lib.rs` 模块表更新（壳留 commands，core 件自 lib.rs 删除改再出口）。
验证期望：
- 三闸全绿（测试随迁后合计 ≥79）；GC-N3=0；`grep -c "#\[tauri::command\]" client/src-tauri/src/commands.rs` → `48`（壳面逐字保）
- tests/examples 零 diff；`grep -rn "aerofold_ui_lib::commands::" client/src-tauri/tests/ | head` 逐行可解析（编译即证）
- `grep -c "tauri::command" client/src-tauri/core/src/*.rs` → `0`

### T6 FFI 边界件 + runbook 回写

步骤：①`core/src/lib.rs` 模块 doc：FFI 边界形态（CTR-N6 逐条：async fn 入口/EventBridge 宿主实现/runtime 宿主提供/不产 C-ABI/装配时序=install_pq_provider 先于网络）；②`docs/runbooks/final-verify.md` 三闸行回写：fmt 命令改 `-p aerofold-ui -p aerofold-core`、绿数分布记录（壳 N1+核 N2=≥79，实测填数）、core 零 tauri 符号闸命令附后；③known-issues 触发核查。
验证期望：
- `grep -c "aerofold-core" docs/runbooks/final-verify.md` → ≥1
- `grep -c "EventBridge" client/src-tauri/core/src/lib.rs` → ≥1

### T7 全局验证 + 证据 + result 收口

步骤：
1. 复跑 T1-T6 全部验证期望（逐条独立执行）+GC-N1..N8 逐条勾对。
2. 全链闸：根 `cargo test --workspace`（188 不变）+ 壳三闸终态（CTR-N5 命令）全绿；可选 AEROFOLD_LIVE PQ 冒烟（R-N5，网络不可用记跳过原因）。
3. 证据落盘 `.campaign/evidence/android/an05-core-facade.md`：G 计分板（G1=GC-N1 零行为变〔三闸+tests/examples 零 diff〕/G2=GC-N3 core 零 tauri 符号/G3=GC-N2 根扰动零/G4=GC-N4 钉版口单一〔lock 版本行零变化〕/G5=迁移矩阵闭合〔§7 十三行勾对〕/G6=GC-N8 runtime 所有权+CTR-N6 FFI 文档在场）+ 模块迁移矩阵表 + 缺席默认清单（可翻盘）。
4. result 五行 `.campaign/program/AN-05-result.md`（verdict/结论/证据/实测/ruling；open_questions ≤3：落点裁定可翻盘/KI 留档/live smoke 可选项）。
5. 收口 commit（有 git 可载内容，正常 commit）。

Interfaces：Consumes=CTR-N1..N8/GC-N1..N8；Produces=证据+result。

## 6. 执行编排预分配表

| 任务 | 性质 | 难度 | 形态 | 执行者 | 审查者 | 领域组件 |
|---|---|---|---|---|---|---|
| T1 | 构建 | 集成 | inline | 主线程 | code-reviewer（T1-T2 合并一席） | 无 |
| T2 | 重构 | 判断 | inline | 主线程 | code-reviewer | 无 |
| T3 | 迁移 | 集成 | coder 派发（机械批；上下文预算不足转 inline） | coder | code-reviewer（T3-T5 合并一席，全 diff） | 无 |
| T4 | 迁移 | 集成 | 同上 | coder | 同上 | 无 |
| T5 | 迁移 | 判断 | 同上（拆分面判断多，brief 逐字钉） | coder | 同上 | 无 |
| T6 | 文档 | 判断 | inline | 主线程 | exec-reviewer（闸回写+文档面） | 无 |
| T7 | 验证 | 判断 | inline | 主线程 | exec-reviewer | 无 |

- 执行序 T1→T2→T3→T4→T5→T6→T7 串行；每任务验证过即 commit。
- 每批迁移后三闸全绿是推进闸（红则停在本批修，禁带病推进）。

## 7. 模块迁移矩阵（T7 勾对基准，13 行）

| # | 现文件（行数/测试数） | 去向 | 壳留残件 |
|---|---|---|---|
| 1 | identity.rs（337/6） | core 全文 | 无 |
| 2 | rest.rs（549/5） | core 全文 | 无 |
| 3 | strict_direct.rs（1241/17） | core 全文 | 无 |
| 4 | testutil.rs（136/0） | core 全文 | 无 |
| 5 | tls_pq.rs（21/0） | core 全文 | run() 首行调用点 |
| 6 | settings.rs（407/10） | core：Settings+load_from/save_to/update_with | load/save(app) 薄壳+settings_dir(app) |
| 7 | send_sessions.rs（255/5） | core 全体（dir 参数化） | identity_dir 解析 |
| 8 | presence.rs（526/5） | core 全文 | PresenceSink(AppHandle) 实现 |
| 9 | checkup.rs（1448/14） | core 主体 | register_cancel_listener(app) |
| 10 | keyring.rs（806/16） | core 主体（rotation_loop） | start 薄壳（bridge+dir_of+spawn） |
| 11 | send_engine.rs（1207/14） | core 主体 | TauriEventBridge 构造（send_start 壳内）；`default_cache_root` 拆两半：`cache_root_from(env, app_data_dir)` 纯件随迁（四分支测试随行），`default_cache_root(app)` 薄壳留壳 |
| 12 | recv_answer.rs（758/6） | core 主体 | TauriEventBridge 构造点；`default_recv_root(app)` 同 11 拆两半 |
| 13 | commands.rs（3658/39） | core：~30 *_core+DTO+纯件（CheckupProgress 等 checkup DTO 已随 T4，不重复列） | 48 薄壳+resolve_identity_dir/device_token/toggle_autostart/open_recv_dir/pending_flash_set/diag_trace+`pub use aerofold_core::commands::*;` |

lib.rs（328）/main.rs（6）留壳不动（模块表+再出口更新）。

## 8. 风险登记

| # | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R-N1 | 迁移期 import 断链 | 三闸红 | git revert | 每批三闸+再出口（CTR-N4） |
| R-N2 | default-members 遗漏→测试静默缩水 | 闸假绿 | 可回 | T7 绿数对账（79 分布逐包记录进证据） |
| R-N3 | BridgeSink 泛型化 emit 语义漂移（序列化时机） | 事件面行为微变 | 可回 | 契约=emit 失败吞+SafePayload::from 先行；code-reviewer 对照原码 |
| R-N4 | 静态桥分叉 | 托盘闪烁静默失效 | 可回 | GC-N5 留壳裁定+T7 grep 复验 |
| R-N5 | tls_pq 装配时序回归 | ClientHello 退回无 PQ 组（KI-018b 切点复活） | 可回 | GC-N6+T7 行序人工核对+live smoke 可选回归 |
| R-N6 | tokio runtime 所有权隐式 | FFI 侧 no reactor panic（本程序不消费，未来炸点） | 可回 | GC-N8+CTR-N6 文档+spawn 归壳 |
| R-N7 | workspace.dependencies 改写引入特性漂移 | 构建/行为微变 | git revert | 逐字搬规格；T1 lock 版本行零变化断言 |
