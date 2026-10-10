# AN-05 aerofold-core facade 抽取 — 执行 plan（M/ML）

> 单元：AN-05（aerofold-android 程序）｜定级：M 主级 / ML 子档（缺席默认，可翻盘）
> **修订版 2**（2026-10-10）：双席汇总裁定（architect FIX-FIRST 13 条 + litmus 28 条困惑点，交叉印证合并）——字面级补全零 WHAT 变更；修订 1=冻结前自审 4 修。原冻结 b1c34f6。
> 执行形态：T1-T2/T6-T7 inline（判断类收回），T3 coder 派发（附可见性清单），T4-T5 **inline**（判断密集——双席一致裁定升格，撤「机械批」标签）
> 硬约束（brief 逐字）：桌面双端既有闸全绿零行为变；壳留平台适配；鸿蒙 FFI 边界预留（本程序不消费）
> 行尾：LF｜G4 纪律随行：票据与 payload 不入日志/指标/git

**验证口径（全 plan 通用，防字面陷阱）**：①grep 零命中闸按**输出文本**判别（计数 0/行数 0），禁用退出码判闸（grep 零命中 exit 1 反相）；②多文件 `grep -c` 输出为逐文件列表——统一用 `grep -rn … <目录>/ | wc -l` 形态取总数；③§0 行号供参考，执行定位一律「按名 grep」（迁移期行号必漂）。

## 0. 头号发现（阶段 1 双轨收口，改变工作量判断）

**壳/核切分已完成约 90%**——`commands.rs:1-3` 模块头明文「壳/核切分：`*_command` 壳只解 dir + 调内核；`*_core` 内核为纯逻辑（&reqwest::Client + &Path 注入）」；**24 个非测试 `*_core`**（清点命令：`grep -nE "pub(\(crate\))? (async )?fn [a-z_0-9]+_core" client/src-tauri/src/commands.rs`；register_device_core/session_get_core:163/pair_prepare_core:332/pair_core:494/fetch_relay_offer_core:547/sign_ws_nonce_core:733/ws_auth_frame_core:780/keys_list_core/keys_create_fixed_core/allowlist_*_core/history_list_core/device_id_get_core/pending_recv_list_core/diag_trace_core 等）+checkup.rs 内 checkup_run_core（checkup.rs:578，非 commands.rs）已零 tauri；`identity.rs`/`rest.rs`/`strict_direct.rs`/`testutil.rs`/`tls_pq.rs` 五文件按 GC-N3 pattern（`tauri::|AppHandle|use tauri`）=0 命中（注释含「src-tauri」字样不触发 pattern，禁过度改写）；`settings.rs` `load_from/save_to/update_with`（:87/:97/:126）与 `send_sessions.rs` 的 `upsert_from/clear_from/paths_from/list_from`（:75/:95/:104/:112）、`presence.rs` `PresenceCore<S: EventSink>`（:62）已是注入缝形态；`start_send` 已收 `cache_root: PathBuf`、`answer_start` 已收 `recv_root: PathBuf`。

**真工作量 = 4 处残余 AppHandle 穿透注入化 + 已解耦代码物理归位 + pub(crate)→pub 可见性提升（修订 2 新增，见 CTR-N9）**，非「解耦 50 命令」。

## 1. 方案确认记录（阶段 1 双轨对照）

| 维度 | A：core 落 crates/ 根 workspace | B：原地解耦先行（零新 crate） | C：壳内兄弟 crate（src-tauri workspace 第二成员） |
|---|---|---|---|
| 风险 | **高**：R1 构建炸点+闸环境变更+静态桥分叉 | 低：每 commit 闸可验 | 低-中：lock 不动，迁移纯机械+可见性判定 |
| 工作量 | 大（迁移+三条红线重议+闸机装 cmake/NASM） | 中（4 处 trait 化） | 中（≈B+git mv+路径修复） |
| 可逆性 | 差：lock/树污染回滚脏 | 优：不迁即可停 | 良：crate 整删即回原状 |
| 验证难度 | 高：六步闸全重对基线 | 低：基线原样 | 低：三闸同命令，仅绿数分布回写 runbook |

**A 被三条既定红线否决（architect 席实物复核成立）**：①根 `Cargo.lock` grep reqwest|aws-lc=**0** vs 壳 lock=**9**；根 `Cargo.toml` rustls ring 钉版注释逐字「防 aws-lc-rs 经 feature unification 混入（**R1，Windows 构建炸点**）」——core 含 `rest.rs`(reqwest)+`tls_pq.rs`(aws-lc-rs) 进根 workspace = 闸环境契约变更，「零行为变」第一步即假；②`crates/aerofold-report/Cargo.toml` G1「禁引第三方 HTTP 客户端族」+`aerofold-checkup`「引擎零 HTTP」= crates/ 既定纪律；③`client/src-tauri/Cargo.toml:2` 逐字「独立于根 workspace……本壳不得并入（空表即脱离）」。

**裁定（缺席默认，可翻盘）：B+C 合并**——先做 B 的 4 处穿透注入化（diff 零逻辑改动），同批接 C 的物理落位（`client/src-tauri/core/`，crate 名 `aerofold-core`/lib 名 `aerofold_core`，version=0.3.0 对齐壳）。落点说明：任务字面只写「不依赖 tauri 的 core crate」未指定 workspace 归属；crates/ 落点被上列红线否决。判据=core 内零 tauri 符号（grep 级可验收），鸿蒙 FFI 边界真实成立。**若用户裁定必须落 crates/，需先立项重议 R1/G1/壳独立三纪律**（唯一翻盘路径）。

反直觉路线留档：按域拆多 crate（自否：共享 CmdError/RestClient 脊柱，11.7k 行拆 5+ crate 只增版本对账面）；纯函数层最小抽取（自否：不碰 rest.rs 则无第二消费者，crate 化失去理由）。

## 2. 前提与挂起

- 前提（**已复测留档 2026-10-10，本 plan 绿数锚定此值，79/188 旧字面全部作废**）：根 `cargo test --workspace` = **279 passed / 22 targets 全 ok**；`cd client/src-tauri && cargo test` = **147 passed / 7 targets 零失败**。runbook「188 绿」「79 绿」系滞后旧值（同 KI-046 同族）——T6 回写实测数。
- 挂起：live smoke（AEROFOLD_LIVE）网络闸不进本单元必跑面；T5 后可选跑一轮 PQ 回归（R-N5 触发器）。

## 3. GC（全局约束）

- **GC-N1 零行为变**：既有闸全绿（对照 §2 实测基线 279/147 不减）；`client/src-tauri/tests/` 与 `examples/` **零 diff**（import 路径靠再出口保活）；根 workspace 闸零变化。
- **GC-N2 根扰动零**：`git diff --stat` 对仓根 `Cargo.toml`/`Cargo.lock` = 空。
- **GC-N3 core 零 tauri 符号**：`grep -rn "tauri::\|AppHandle\|use tauri" client/src-tauri/core/src/ | wc -l` → `0`。注释同口径（自嵌断言家族）：core 内注释含该三 pattern 字面的随迁改写为「壳/平台层」表述；「src-tauri」路径字样不触发 pattern 不改。
- **GC-N4 单一钉版口**：壳 workspace 内三方依赖唯一钉版口 = `client/src-tauri/Cargo.toml [workspace.dependencies]`（逐字搬现有规格含 default-features/features）；crate 侧 `workspace = true` 引用，禁旁路直写+禁相对路径双源。
- **GC-N5 静态桥不迁**：`TRAY_PENDING`/`WINDOW_FOCUSED`（lib.rs:31-32）与 `pending_flash_set`（commands.rs:1105）同留壳；禁 core 出现同名静态。keyring 自有 `PAUSED`（keyring.rs:254）**随主体进 core**（set_paused/paused 已是 pub fn:258/:262，跨 crate 调用无碍）。
- **GC-N6 装配时序不变量**：`aerofold_core::tls_pq::install_pq_provider()` 必须为 `run()` 首行、先于一切网络面（KI-018b 切点）；迁移不改调用序。
- **GC-N7 G4 照旧**：票据/payload 不入日志/指标/git；迁移禁新增日志行。
- **GC-N8 runtime 所有权**：产品面 `tokio::spawn` 五点（checkup:650/commands:963/send_engine:503/recv_answer:453/presence:258）**全随原文件迁留**（均在 tauri 命令 async 上下文，宿主持 runtime 语义不变）；唯一 `tauri::async_runtime::spawn`（keyring.rs:305）归壳 start 薄壳；core lib.rs doc 注明「调用方须持 tokio runtime」。
- **GC-N9 pub(crate)→pub 提升（修订 2 新增，architect F1）**：凡跨壳↔核边界消费的 `pub(crate)` 件随迁一律升 `pub`（已知清单：rest.rs 四 DTO:60/65/70/77+http_client_test:365、各 *_core、identity_or_missing:245、to_cmd_error:219、cache_and_payload:290、short_id:186、cancel_running_checkup:378、checkup_run_core:578）；**每批迁移前先 `grep -n "pub(crate)" <本批文件>` 列跨界消费清单**，升 pub 后注释原可见性语义（「壳层调用面」）。三闸红于 E0603 = 本条未做，禁 revert 反复。

## 4. 契约矩阵（CTR-N）

| # | 契约 | 内容 | 消费 |
|---|---|---|---|
| CTR-N1 | EventBridge 注入缝 | core 定义 `pub trait EventBridge: Send + Sync { fn emit(&self, event: &str, payload: serde_json::Value); }`（形制=presence.rs:45 EventSink 判例）——**落 `core/src/bridge.rs`（T2 步骤 0 建）**；壳实现 `pub struct TauriEventBridge(pub tauri::AppHandle)`——**落 `client/src-tauri/src/bridge.rs`（新壳件，lib.rs 加 `pub mod bridge;`）**，impl：`let _ = self.0.emit(event, payload);`（emit 失败吞语义逐字） | T2 |
| CTR-N2 | 目录/设置注入缝 | **统一惰性闭包形（T2 执行期细化，取代 PathBuf 直参——实证：identity 解析双失败策略，strict 臂 `?` 原错透传 vs upsert 面静默吞，PathBuf 直参表达不了「解析失败但继续」）**：`pub type DirFn = Arc<dyn Fn() -> Result<PathBuf, CmdError> + Send + Sync>;`（落 commands.rs 随 CmdError T3 同迁）；壳侧闭包 = `resolve_identity_dir` 逐字委托。start_send/answer_start/report_relay_usage/keyring rotation_loop 四面同缝。keyring 另收 `settings_of: Arc<dyn Fn() -> Settings + Send + Sync>`（第三缝：settings_dir=app_data_dir 与 identity 目录非同源，settings.rs:105-107 实证，dir_of 单闭包盖不住；壳闭包 = `settings::load(&app)` 逐字恒成功语义） | T2 |
| CTR-N3 | 壳 workspace 双成员 | `client/src-tauri/Cargo.toml [workspace] members = [".", "core"]` + `default-members = [".", "core"]`；core path=`client/src-tauri/core/`，version=0.3.0；crates/* 的 path 依赖只写壳 `[workspace.dependencies]`（基准=壳 manifest，`../../crates/*` 不变，**7 件含 transport-relay**），core 侧一律 `workspace = true` 零路径 | T1 |
| CTR-N4 | 再出口保活 | **lib.rs 模块表逐字不动**：①零壳件模块（identity/rest/strict_direct/testutil/tls_pq/**presence**〔T4 勘误：零壳件实证归 ① 形，原 ② 名单误含〕）——lib.rs 行改模块再出口 `pub use aerofold_core::<m>;`，物理文件移除；②有壳件模块（settings/send_sessions/checkup/keyring/send_engine/recv_answer/commands）——壳侧同名文件保留为**薄 shim**（**新增** `pub use aerofold_core::<m>::*;` + 壳件定义——该行现不存在系新增非「留」，glob 与本地项并存时 glob 补位被本地项遮蔽属预期）；**② 的 lib.rs `pub mod X;` 行逐字不动，禁改 `pub use`——改了 shim 文件脱挂模块树、壳件全灭（T4 字面执行陷阱实证：brief 括注与本条互斥，按本条自洽读法执行）**；commands.rs 的 glob 行语义=core 件回注（CmdError 等）。`aerofold_ui_lib::<mod>::<item>` 全路径零断（tests/、examples/ 零 diff=闸本身） | T3-T5 |
| CTR-N5 | 三闸命令终态 | fmt：`cargo fmt --check -p aerofold-ui -p aerofold-core`；clippy/test 裸跑（default-members 覆盖）；**runbook final-verify.md 回写**（三闸命令+实测绿数分布 279/147 对照+core 零 tauri 闸）+ **`.github/workflows/client-smoke.yml` 段二 fmt 补 `-p aerofold-core`**（architect F12） | T6 |
| CTR-N6 | FFI 边界形态 | core=纯 Rust lib：async fn 入口（调用方驱动）、`EventBridge` 由宿主实现、runtime 由宿主提供；不产 C-ABI（本程序不消费）；成文于 core/src/lib.rs 模块 doc | T6 |
| CTR-N7 | 错误/类型迁移 | `CmdError`（commands.rs:34）迁 core（C-4 取码注释=commands.rs:5-9 模块头 CONVENTIONS 注释逐字随迁）；`server_base`/`server_base_from`/`TAURI_DEFAULT_SERVER`/`identity_or_missing`/`to_cmd_error` 等纯件迁 core；壳留 `resolve_identity_dir`/`device_token`/`toggle_autostart`/`open_recv_dir`/`pending_flash_set`/`diag_trace` 壳 | T3-T5 |
| CTR-N8 | 迁移形态 | 优先 `git mv`（保历史）；改名/拆分处逐文件登记；测试随函数同迁；**同 commit 内完成「git mv + lib.rs 行改再出口 + import 修复」三件**（禁拆 commit 致中间态断链） | T3-T5 |
| CTR-N9 | 可见性提升 | 见 GC-N9；每批迁移前置步=`grep -n "pub(crate)"` 本批文件+跨界消费清单；升级面=pub（无 pub(crate) 语义损失——原 crate 内可见 ⊂ 新跨 crate 可见） | T3-T5 |
| CTR-N10 | *_core 迁移清单 | 闭合清单=24 个（清点命令见 §0）+checkup_run_core；DTO/纯件清单以 `grep -nE "pub(\\(crate\\))? (struct|enum|fn|type)" commands.rs` 非测试面为准逐名登记进 T5 证据（禁「~30 等」开放约数） | T5 |

## 5. 任务块

### T1 壳 workspace 双成员基建

画像：性质=构建；难度=集成；领域词=[workspace, 钉版]。
步骤：①`client/src-tauri/Cargo.toml` 立 `[workspace.dependencies]`（GC-N4）：共享件逐字搬现有规格——serde/serde_json/tokio/tokio-tungstenite/rustls〔default-features=false+features 含 ring+aws_lc_rs 逐字〕/futures/reqwest〔default-features=false+rustls-tls,json〕/url/ed25519-dalek/rand/base64/sha2/time + **7 个 aerofold-* path 件（transport/transport-relay/transport-quic/send/recv/wire/checkup；相对路径 `../../crates/*` 不变）**；壳 `[dependencies]` 同批改 `workspace = true`（tauri 族/插件/env_logger 留壳直写）；②`[workspace] members = [".", "core"]`+`default-members = [".", "core"]`；③建 `client/src-tauri/core/Cargo.toml`（name=aerofold-core，version=**0.3.0**，edition=2021）——依赖=共享件**全量 13 件 workspace=true（宁多勿少，裁剪非本任务）+7 path 件 workspace=true**；`core/src/lib.rs` 骨架（注释「aerofold-core：业务装配层（不依赖壳层平台框架）」——避开 GC-N3 三 pattern 字面）。
Interfaces：Consumes=GC-N4/CTR-N3；Produces=Cargo 三件+core 骨架。
验证期望：
- `cd client/src-tauri && cargo test` → 全绿 **=147 passed 不减**；`cargo metadata --no-deps --format-version 1 | grep -c "aerofold-core"` → ≥1（行语义：metadata 单行 JSON 计 1，只验在场）
- `git diff --stat Cargo.toml Cargo.lock`（仓根）→ 空（GC-N2）
- `git diff client/src-tauri/Cargo.lock | grep -E "^[+-]version" | sort | uniq -c` → 新增 version 行**恰 1 条属 aerofold-core**（architect F3 修订：新增包条目必带 version 行，断言形=归属核对非零断言）；第三方包 version 行零变化（`grep -cE "^[+-]version" = 1` 且 `git diff … | grep -B3 "^[+]version" | grep -c "name = \"aerofold-core\""` = 1）
- `grep -cE "^[a-z0-9_-]+ = \{ workspace = true \}" client/src-tauri/core/Cargo.toml` → 20（13 共享+7 path；T1 执行期细化——裸 `grep -c "workspace = true"` 被注释行自嵌字面多计 1，且字符类须含下划线防 serde_json 漏计；计数断言自嵌陷阱两次命中）

### T2 四穿透注入化（B 段，就地改造零搬迁）

画像：性质=重构；难度=判断；领域词=[注入缝, 事件桥, runtime]。
步骤（每点一 commit 粒度可并）：
0. **建注入缝定义**：`core/src/bridge.rs`（EventBridge trait，CTR-N1 逐字）+core lib.rs 声明；`client/src-tauri/src/bridge.rs`（TauriEventBridge）+壳 lib.rs 加 `pub mod bridge;`。此时 core 仅 bridge+lib 骨架，壳照常编译。
1. `send_engine.rs`：`start_send` 签名 `app: AppHandle` → `bridge: Arc<dyn EventBridge>, dir_of: DirFn`（bridge/dir 置原 app 位，其余参数逐字不动）；`BridgeSink` 改持 `Arc<dyn EventBridge>`（`let _ = self.app.emit(SEND_EVENT, SafePayload::from(ev));` → `if let Ok(v) = serde_json::to_value(SafePayload::from(ev)) { self.bridge.emit(SEND_EVENT, v); }`——吞语义保持，序列化失败同吞）；**select! 终态臂直 emit 点（send_engine.rs:528）**：入环前 `let bridge2 = bridge.clone();`（Arc clone），臂内改 `if let Ok(v) = …(payload) { bridge2.emit(…) }`（sink 被 run_send move 不影响 bridge2）；`device_token(&app)` → `identity_or_missing(&dir_of()?)?.token`（原错透传逐字）；upsert/clear 调用点切到**既有** `send_sessions::upsert_from/clear_from`（:75/:95，名字不动——禁新造 upsert_to/clear_at），外包 `if let Ok(dir) = dir_of()`（原 upsert 壳 `if let Some(dir)` 吞语义逐字）；`report_relay_usage(&app,…)` → 收 `bridge: &Arc<dyn EventBridge>+dir_of: &DirFn`（内部 device_token 同改 dir_of+identity_or_missing 双吞）。
2. `recv_answer.rs`：`answer_start` 同构（`RecvBridgeSink` 泛化；recv_answer.rs:461 终态臂直 emit 同 1. 处理；`recv_root` 已注入不动）。
3. `keyring.rs`：拆 `rotation_loop(dir_of: DirFn, settings_of: Arc<dyn Fn() -> Settings + Send + Sync>, bridge: Arc<dyn EventBridge>) -> impl Future`（loop 体逐字过：`server_base()`/`http_client()`/`paused()` 三件 T3 后为 core 内部件，签名不收；`tauri::async_runtime::spawn` 移出循环体归壳；「dir 上下文每轮现解」逐字保持）；`start(app)` 薄壳留壳 keyring.rs（lib.rs setup 调用面 `crate::keyring::start(app.handle().clone())` 不变；内部=构造 TauriEventBridge+dir_of/settings_of 闭包+`tauri::async_runtime::spawn(rotation_loop(…))`）；「key-rotated」emit（keyring.rs:350）走 bridge。
4. 静态桥核对（GC-N5）：`grep -c "TRAY_PENDING\|WINDOW_FOCUSED" client/src-tauri/src/*.rs` → 恰 lib.rs+commands.rs 在场、core 不存在（core 此刻仅 bridge.rs，`grep -rn … core/src/ | wc -l` = 0）。
Interfaces：Consumes=CTR-N1/N2；Produces=注入缝就位的五文件+bridge 两件。
验证期望：
- 三闸全绿（=147 不减）；`grep -n "AppHandle\|tauri::\|use tauri" client/src-tauri/src/send_engine.rs` → 恰 2 行且为 import 行+`default_cache_root(app: &AppHandle)`（architect F2 修订：薄壳永久留壳，断言形=白名单命中非零断言；T2 执行期细化——import 行随薄壳同留）；`recv_answer.rs` 同（恰 2 行：import+default_recv_root）
- `grep -c "async_runtime::spawn" client/src-tauri/src/keyring.rs` → `1`（恰在 start 薄壳内；零断言已废——spawn 归壳即留 1）
- `grep -c "upsert_to\|clear_at" client/src-tauri/src/*.rs` → `0`（禁新造名）
- `git diff --stat client/src-tauri/tests/ client/src-tauri/examples/` → 空（GC-N1）

### T3 物理迁移批 1（零 tauri 五件+共享件）

画像：性质=迁移；难度=集成+可见性判定（GC-N9）。
步骤（每文件组一 commit）：①前置：`grep -n "pub(crate)"` 五文件+commands.rs 纯件清单（已知：identity_or_missing/to_cmd_error/…，实测补全）；②`git mv` identity/rest/strict_direct/testutil/tls_pq → `core/src/`，**同 commit** core lib.rs 声明五模块+壳 lib.rs 五行改 `pub use aerofold_core::<m>;`（CTR-N4①/N8）；③`CmdError`+`server_base`/`server_base_from`/`TAURI_DEFAULT_SERVER`/`identity_or_missing`/`to_cmd_error` 等纯件自 commands.rs 迁 `core/src/commands.rs`——**core lib.rs 第六行声明 `pub mod commands;`（A5）**；壳 commands.rs **新增** `pub use aerofold_core::commands::*;`（glob 补位语义见 CTR-N4）；跨界 pub(crate) 全升 pub（GC-N9）；④`run()` 首行改 `aerofold_core::tls_pq::install_pq_provider();`（GC-N6 序不动）；⑤注释 GC-N3 pattern 改写（本批随迁注释含三 pattern 字面处）。
Interfaces：Consumes=CTR-N4/N8/N9；Produces=core 七模块就位。
验证期望：
- 三闸全绿（=147 不减）；`grep -rn "tauri::\|AppHandle\|use tauri" client/src-tauri/core/src/ | wc -l` → `0`（GC-N3 首验）
- `grep -c "install_pq_provider" client/src-tauri/src/lib.rs` → `1` 且在 run() 首段（按名定位人工核对行序）
- tests/examples 零 diff（GC-N1）；`grep -c "pub mod commands" client/src-tauri/core/src/lib.rs` → `1`

### T4 物理迁移批 2（presence/settings/send_sessions/checkup 主体）

画像：性质=迁移；难度=判断（**撤机械批标签**——StatusSink/cancel 命名/三命令去向均判断点）；inline。
步骤：①前置 pub(crate) 清单同 GC-N9；②`git mv` 四文件 → core（同 commit shim+lib.rs 再出口/声明）；③**符号定点（修订 2）**：presence 壳件=既有 `StatusSink`（commands.rs:914，已 impl presence::EventSink）随壳 commands.rs 留驻**零新造**；checkup 回调调 `aerofold_core::checkup::cancel_running_checkup`（实名，:378，升 pub）；④settings：`Settings`+`load_from/save_to/update_with` 迁 core，**load(app)/save(app)/settings_dir(app) 三壳留 settings.rs shim**（F9 定案：与 CTR-N4② 一致，recv_answer:481 调用链零重接；删「搬 commands.rs/直消」歧义）；⑤checkup 残件：**壳留四件**=register_cancel_listener+3 个 `#[tauri::command]`（network_cost_hint:344/checkup_run:684/checkup_profile_valid:709——lib.rs:196-198 注册名不变）；`windows_cost_hint_raw`/`cost_hint_from_raw`（手卷 iphlpapi FFI）**随主体进 core**（裁定：非 tauri 符号 GC-N3 不拦，cfg(windows) 门控随行，属业务数据采集面非平台壳）；⑥send_sessions 全体（upsert_from 等四核）迁 core，`identity_dir` 解析留壳。
Interfaces：Consumes=CTR-N4/N8/N9；Produces=四模块 core 就位。
验证期望：
- 三闸全绿（=147 不减）；GC-N3 复扫=0；tests/examples 零 diff
- `grep -c "fn register_cancel_listener" client/src-tauri/src/checkup.rs` → `1`（shim 在场）；`grep -c "#\[tauri::command\]" client/src-tauri/src/checkup.rs` → `3`（三命令壳留 shim）
- `grep -rn "PresenceSink" client/src-tauri/ | wc -l` → `0`（禁新造）；`grep -c "cancel_session" client/src-tauri/src/*.rs client/src-tauri/core/src/*.rs 2>/dev/null | grep -v ":0" | wc -l` → `0`（禁臆造名）

### T5 物理迁移批 3（send_engine/recv_answer/keyring 主体+commands 核面）

画像：性质=迁移；难度=判断；**inline**（B3/C5 判断点+可见性面）。
步骤：①前置 pub(crate) 清单（GC-N9，本批最大面：23 个待迁 *_core〔T4 勘误：fetch_relay_offer_core+RelayOfferInfo 已因死路缝提前迁 core/src/commands.rs，本批余 23，终态闸 core=24 不变〕多为 pub(crate)+cache_and_payload/short_id 等）；②三文件主体 `git mv` → core（同 commit shim+再出口）；壳留=TauriEventBridge 构造点+keyring start 薄壳+default_cache_root/default_recv_root 拆半（`cache_root_from(env, app_data_dir)` 纯件随迁含四分支测试，`default_cache_root(app)` 薄壳留 shim）；③commands.rs 的 **23 个待迁 *_core（CTR-N10 逐名登记）**+DTO（PairFileIn/SessionInfo/DeviceInfo/WsAuthFrame/MeInfo/PendingRecvSession/FileStat 等，`grep` 实测列名入证据）迁 `core/src/commands.rs`；壳 commands.rs 收敛=48 `#[tauri::command]` 薄壳+resolve_identity_dir/device_token/toggle_autostart/open_recv_dir/pending_flash_set/diag_trace 壳+glob 再出口行；④spawn 分类照 GC-N8（tokio::spawn 五点全随迁，tauri::async_runtime::spawn 归壳）；⑤注释 GC-N3 改写。
Interfaces：Consumes=CTR-N4/N8/N9/N10；Produces=core 全量就位。
验证期望：
- 三闸全绿（=147 不减，分布逐包记录进证据）；GC-N3=0
- `grep -c "#\[tauri::command\]" client/src-tauri/src/commands.rs` → `48`；`grep -rn "tauri::command" client/src-tauri/core/src/ | wc -l` → `0`（F13 修订：rn+wc 形态）
- tests/examples 零 diff；`grep -nE "pub(\(crate\))? (async )?fn [a-z_0-9]+_core" client/src-tauri/core/src/commands.rs | wc -l` → `24`（迁入数对账）；壳 commands.rs 同命令 → `0`

### T6 FFI 边界件 + runbook/CI 回写 + KI 收口

步骤：①core/src/lib.rs 模块 doc（CTR-N6 逐条：async fn 入口/EventBridge 宿主实现/runtime 宿主提供/不产 C-ABI/install_pq_provider 先于网络）；②`docs/runbooks/final-verify.md` 回写：**基线数 188→279 / 79→实测分布**（§2 实测值）+三闸命令行（fmt 双 -p）+core 零 tauri 闸+**:13「空 [workspace]」表述更新**（双成员后该句已假，architect F12/litmus C7）+**KI-046 触发器命中顺手修**（本单元触碰 final-verify.md=KI-046 重访触发，计数词「五件套」改「六件套」，KI-046 标 closed）；③`.github/workflows/client-smoke.yml` 段二 fmt 补 `-p aerofold-core`；④known-issues 触发扫描（本单元发现如基线滞后类已随②消化不再另立 KI；新发现按表格式登记）。
验证期望：
- `grep -c "aerofold-core" docs/runbooks/final-verify.md` → ≥1；`grep -c "279" docs/runbooks/final-verify.md` → ≥1
- `grep -c "aerofold-core" .github/workflows/client-smoke.yml` → ≥1
- `grep -c "EventBridge" client/src-tauri/core/src/lib.rs` → ≥1

### T7 全局验证 + 证据 + result 收口

步骤：
1. 复跑 T1-T6 全部验证期望（逐条独立执行）+GC-N1..N9 逐条勾对——**消费 `superpowers:verification-before-completion`（litmus Phase 2 漏用项补挂）**；grep 闸按输出文本判别（验证口径①）。
2. 全链闸：根 `cargo test --workspace`（=279/22 不减）+ 壳三闸终态（CTR-N5）全绿；可选 AEROFOLD_LIVE PQ 冒烟（R-N5，网络不可用记跳过原因）。
3. 证据落盘 `.campaign/evidence/android/an05-core-facade.md`：G 计分板（G1=GC-N1 零行为变〔三闸 279/147+tests/examples 零 diff〕/G2=GC-N3 core 零 tauri 符号/G3=GC-N2 根扰动零/G4=GC-N4 钉版口单一〔lock version 归属核对〕/G5=迁移矩阵闭合〔§7 十三行勾对〕/G6=GC-N8+GC-N9+CTR-N6 在场）+ 模块迁移矩阵表+双席审查回执摘要（architect/litmus+修订 2 处置表）+ 缺席默认清单（可翻盘）。
4. result **五行+可选第六行**（brief 契约逐字：verdict/结论/证据/实测/ruling；open_questions 独立第六行 ≤3 条「；」分隔，产不出写 -）落 `.campaign/program/AN-05-result.md`。
5. 收口 commit（有 git 可载内容，正常 commit）。

Interfaces：Consumes=CTR-N1..N10/GC-N1..N9；Produces=证据+result。

## 6. 执行编排预分配表

| 任务 | 性质 | 难度 | 形态 | 执行者 | 审查者 | 领域组件 |
|---|---|---|---|---|---|---|
| T1 | 构建 | 集成 | inline | 主线程 | code-reviewer（T1-T2 合并一席） | 无 |
| T2 | 重构 | 判断 | inline | 主线程 | code-reviewer | 无 |
| T3 | 迁移 | 集成+可见性 | coder 派发（brief 附 GC-N9 清单+CTR-N4 三件套同 commit） | coder | code-reviewer（T3-T5 合并一席全 diff） | 无 |
| T4 | 迁移 | **判断** | **inline**（双席一致：撤机械批标签） | 主线程 | 同上 | 无 |
| T5 | 迁移 | 判断 | **inline** | 主线程 | 同上 | 无 |
| T6 | 文档 | 判断 | inline | 主线程 | exec-reviewer（闸回写+文档面） | 无 |
| T7 | 验证 | 判断 | inline | 主线程 | exec-reviewer | `superpowers:verification-before-completion` |

- 执行序 T1→…→T7 串行；每任务验证过即 commit；**红闸修者=主线程 inline**（必要时派 debugger，禁无人认领）。
- 每批迁移后三闸全绿是推进闸（红则停在本批修，禁带病推进）。

## 7. 模块迁移矩阵（T7 勾对基准，13 行）

| # | 现文件（行数/测试数） | 去向 | 壳留残件 |
|---|---|---|---|
| 1 | identity.rs（337/6） | core 全文 | 无 |
| 2 | rest.rs（549/5） | core 全文 | 无 |
| 3 | strict_direct.rs（1241/17） | core 全文 | 无 |
| 4 | testutil.rs（136/0） | core 全文 | 无 |
| 5 | tls_pq.rs（21/0） | core 全文 | run() 首行调用点 |
| 6 | settings.rs（407/10） | core：Settings+load_from/save_to/update_with | **load/save(app)+settings_dir(app) 留 settings.rs shim**（F9 定案） |
| 7 | send_sessions.rs（255/5） | core 全体（既有 upsert_from/clear_from/paths_from/list_from） | identity_dir 解析 |
| 8 | presence.rs（526/5） | core 全文 | **StatusSink（commands.rs:914）留壳零新造** |
| 9 | checkup.rs（1448/14） | core 主体（含 windows_cost_hint_raw/cost_hint_from_raw——裁定进 core） | **四件**：register_cancel_listener+3 个 #[tauri::command]（network_cost_hint/checkup_run/checkup_profile_valid） |
| 10 | keyring.rs（806/16） | core 主体（rotation_loop+**PAUSED/set_paused/paused**） | start 薄壳（bridge+dir_of+async_runtime::spawn） |
| 11 | send_engine.rs（1207/14） | core 主体 | TauriEventBridge 构造（send_start 壳内）；default_cache_root 拆半（cache_root_from 随迁含四分支测试/default_cache_root(app) 薄壳留 shim） |
| 12 | recv_answer.rs（758/6） | core 主体 | TauriEventBridge 构造点；default_recv_root 同 11 拆半 |
| 13 | commands.rs（3658/39） | core：24 个 *_core（CTR-N10 清单）+DTO+纯件 | 48 薄壳+resolve_identity_dir/device_token/toggle_autostart/open_recv_dir/pending_flash_set/diag_trace+`pub use aerofold_core::commands::*;` |

lib.rs（328）/main.rs（6）留壳不动（模块表按 CTR-N4 ①改再出口/②不动）+新增 `pub mod bridge;`。

## 8. 风险登记

| # | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R-N1 | 迁移期 import 断链 | 三闸红 | git revert | 每批三闸+再出口（CTR-N4） |
| R-N2 | 测试静默缩水 | 闸假绿 | 可回 | 绿数对账=§2 实测锚（279/147）逐包分布记录进证据；「≥79」弱锚已废 |
| R-N3 | BridgeSink 泛型化 emit 语义漂移 | 事件面行为微变 | 可回 | 吞语义逐字（to_value 失败同吞）；code-reviewer 对照原码 |
| R-N4 | 静态桥分叉 | 托盘闪烁静默失效 | 可回 | GC-N5+T2 步骤 4 grep 复验 |
| R-N5 | tls_pq 装配时序回归 | ClientHello 退回无 PQ 组 | 可回 | GC-N6+T7 行序核对+live smoke 可选回归 |
| R-N6 | tokio runtime 所有权隐式 | FFI 侧 no reactor panic（未来炸点） | 可回 | GC-N8+CTR-N6 文档 |
| R-N7 | workspace.dependencies 改写引入特性漂移 | 构建/行为微变 | git revert | 逐字搬规格；T1 lock 归属核对断言 |
| R-N8 | pub(crate)→pub 遗漏（architect F1） | T3-T5 E0603 红 | 可回 | GC-N9/CTR-N9 前置清单制；红闸修者=主线程 |
| R-N9 | runbook/CI 基线陈旧误导后续单元 | 下游闸对错基线 | 可回 | T6 回写实测数+KI-046 顺手收口 |
