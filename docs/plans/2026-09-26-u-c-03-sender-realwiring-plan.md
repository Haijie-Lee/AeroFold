# U-C-03 发送端 UI 全真接线 plan（caliber ML · campaign aerofold-client 单元 3/4）

- 日期：2026-09-26
- 单元分支：`2026-09-26-u-c-03-sender-realwiring`（基于 U-C-02 末笔 39788b3）
- brief：`.campaign/program/U-C-03-brief.md`
- 台账：`.caliber/exec/2026-09-26-u-c-03-sender-realwiring/progress.md`
- 门证据（完工时落盘）：`.campaign/evidence/client/c03-sender-realwiring.md`

## §1 对齐快照（五段）

**目标重推**：把发送流程从「pair→pending 后由 mock 剧本推进」切换为「真引擎全链」——UI 触发 → Rust 壳组装 manifest/镜像缓存 → transport-relay 建连（relay ticket）→ aerofold-send run_send 完整环 → SendEvent 桥回 UI 进度/终态；relay-usage 上报重试策略定案落地；demo/mock 态从生产路径退场（判定闸化）；真链判据按 KI-018b 现实处置（live_smoke 扩展 + 换网移交）。单元不含 FR-8.8 严格直连（U-C-04）、不含接收端（aerofold-recv）。

**道层条款**：价值排序 = 生产路径真实性 > 状态机忠实 > 退场彻底 > 交付速度。不可妥协项：①crates/* 数据面零回归（本单元对 crates/ 只允许接口适配性最小增量，且须逐项登记）；②ticket/session_id 脱敏纪律延伸到壳层事件面（G4）；③每任务恰一 commit。失败形状 = 壳层重写引擎逻辑（应纯组装）/UI 状态机与 SendEvent 映射漂移/demo 退场不彻底留隐性依赖/跨 workspace 依赖解析炸点带病上线。

**方案确认（折叠记录）**：程序级方案已由三程序 DAG 批准覆盖；fold_grant: srs_frozen 已声明；接线层设计决策（本 plan §4 各 C 节）经彩排审查后冻结。

**五维复量**：影响面 = client/src + client/src-tauri + （如需）crates 三件微增；不可逆 = 低（新接线代码，UI 改动可回退）；模糊 = 中（触发时序/事件映射/退场判据已在 §4 钉死）；风险 = 中（跨 workspace path dep 解析、Tauri 事件桥背压）；验收 = 前端 build/test + src-tauri 三闸 + workspace 原样绿 + 真链判据处置档。维持 ML。

**前提清单**：①U-C-02 gate PASS（run_send/SendEvent/MirrorCache/SendConfig 公共面已冻结，签名含 session_id: &str；connect_with_params 返回具体 RelayConn）；②U-C-01 四命令面在（invoke.ts/commands.rs/identity/rest）；③UI 线遗产 store.ts 已有 RelayOffer 消费位与 SessionPhase 十一相位；④src-tauri 独立 [workspace]（空表）+ 既有钉版（reqwest 0.12 rustls-ring/tokio-tungstenite 0.30——与根表同版同 feature，彩排核对一致）；⑤火绒 cargo 直调路径（同 U-C-02）；⑥client/ node_modules 由 npm 装（package-lock.json），脚本经 `pnpm run` 调用可行（彩排 F11）；scripts 无 test（format:check 在）。

## §2 Global Constraints

- **GC1 编排约束**：D1-D4 同 campaign；**任何工作树修改一律派 caliber:coder**（用户 2026-09-26 裁定）；docs 治理面（plan/台账/证据/TODO/KI/learnings）归编排者。
- **GC2 CONVENTIONS 全条**（钉版/类型化错误/G4 脱敏 sid %.8s——壳层事件载荷禁带完整 ticket 与完整 session_id 之外字段随意扩散；每任务一 commit/显式路径 add/禁 -A）。
- **GC3 壳/核边界**：send 接线 = 纯组装（manifest+cache+connect+run_send+事件桥），**禁在壳层重写窗口/重传/位图逻辑**；crates/* 改动仅限「接线必需的接口适配」，每处须在 plan §9 登记（改了什么/为什么非改不可/影响面）；违此边界 = 返工。
- **GC4 真链判据处置**：本机真链冒烟按 KI-018b 预期 BLOCKED-ENV——先跑（留痕），失败即登记续档，**禁为「让本机绿」改任何网络/协议代码**；换网人工判据移交 U-R-04；live_smoke 扩展为换网一键复验资产。
- **GC5 验证闸**（收尾全量）：①workspace：`cargo test --workspace` 全绿（132 基线）；②src-tauri：`cargo test`（cwd=client/src-tauri，无 -p）+ `cargo clippy --all-targets -- -D warnings` + `cargo fmt --check` 全绿；③前端：`pnpm build` 成功 + `npx prettier --check .`（.prettierignore 口径，T5 落盘后）+ `pnpm check:no-mock`（无 test script——记录跳过）；④白名单两段式：`git diff 39788b3 --name-only` 逐行比对白名单；⑤aws-lc：src-tauri `cargo tree | findstr /i aws-lc` 零命中；⑥demo runner 代码依赖面不回归（?demo=1..3 浏览器形态保留，录屏不属本单元门）。
- **GC6 白名单**：`client/`（src + src-tauri + 配置）、`crates/aerofold-send/`、`crates/aerofold-wire/`、`crates/aerofold-transport-relay/`（三 crate 仅 GC3 口径的适配增量）、`docs/TODO.md`、`docs/known-issues.md`、`docs/learnings/`、`docs/plans/本 plan`、`client/src-tauri/Cargo.lock`。**禁碰**：`server/`、`tools/`、`wire/vectors/`、`crates/aerofold-transport*/`（transport 与 transport-quic）、`crates/aerofold-report/`、`docs/architecture/wire-contract-transfer.md`（契约页已冻结，本单元零改）。
- **GC7 commit 纪律**：T0-T8 每任务恰一 commit（前缀 feat(U-C-03)/fix(U-C-03)/docs(U-C-03)/test(U-C-03)）；T9 证据零 commit（.campaign gitignored）；coder 不 push。
- **GC8 FAIL 分诊**：同 U-C-02（flake 两次独立复现+TODO 行才豁免；禁改断言凑绿）。
- **GC9 锚纪律**：任务指令锚用节号/符号名/逐字串。
- **GC10 skip ≠ evidence**：真链 BLOCKED-ENV 属「处置档」非 skip，须有实跑留痕（命令+输出摘要）进证据。
- **GC11 UI 回归底线**：demo runner 三剧本的代码依赖面（rest.ts mock 封装/store/data-demo 锚）不被破坏——退场是「生产路径零 mock 调用 + transferring 真驱动」，不是删 demo 工具。

## §3 Review Focus（阶段 5 定向面）

1. **跨 workspace 依赖健康**：path dep 解析正确（crates 的 workspace=true 从根表解析）、无循环、feature 冲突面（tokio/tokio-tungstenite 双侧版本一致性）、aws-lc 零命中、构建时长无异常膨胀。
2. **壳/核边界**：壳层是否纯组装（无窗口/重传/位图逻辑复刻）；crates 增量是否最小且已登记。
3. **状态机映射忠实**：SendEvent→store 字段映射表逐条对账（ChunkConfirmed→progress、FileDone→per-file、SessionStarted→transferring、Retrying→UI 可见、错误变体→failed+lastReason）；终态清理路径与 UI 复位。
4. **G4 延伸**：事件载荷/ticket 传递链无泄露点（emit 载荷、console.log、错误串）。
5. **退场彻底性**：生产路径 grep 闸（runScenario/mockReceiverOnline 零命中，demoRun.ts 豁免）；transferring 无残留 mock 驱动分支。

## §4 接线契约矩阵（C-1..C-10）

### C-1 src-tauri 依赖接线

`client/src-tauri/Cargo.toml` `[dependencies]` 追加**四件** path 依赖（版本/特性字段禁写——path 依赖禁版本双源；ConnectOpts 归属 aerofold-transport，transport-relay 未 re-export——彩排 F7 定论）：
```toml
aerofold-transport = { path = "../../crates/aerofold-transport" }
aerofold-transport-relay = { path = "../../crates/aerofold-transport-relay" }
aerofold-send = { path = "../../crates/aerofold-send" }
aerofold-wire = { path = "../../crates/aerofold-wire" }
```
不引 aerofold-transport-quic（U-C-04 面）与 aerofold-report（C-5 裁定）。crates 侧 workspace=true 从根 workspace 解析（彩排已旁证：临时外部 workspace 挂四件 path deps `cargo metadata` exit 0）；T0 以 `cargo check` 实跑定论，失败停手上报。**GC6 禁碰 `crates/aerofold-transport*/` 指禁改其目录文件；path dep 引用只改 src-tauri 侧文件，不违白名单。**
【锚】裁定 D-C1（彩排 F7 回填：四件齐）。

### C-2 壳层发送引擎模块（send_engine.rs）

新文件 `client/src-tauri/src/send_engine.rs`，纯组装：
- `pub struct SendHandle { cancel: tokio::sync::oneshot::Sender<()>, session_short: String }`
- `pub async fn start_send(app: tauri::AppHandle, session_id, relay_offer 核心字段（ticket/relay_urls/sid/rate_hint）, 源文件绝对路径列表, cache_root: PathBuf)` → 组装：`build_manifest(paths, 8MiB)` → `MirrorCache::new(cache_root, session_id)` → `SessionState::load(cache.state_path())` 恢复 → 建连**用具体类型 API**：`aerofold_transport_relay::connect_with_params(ConnectOpts{url, ticket, hint_mbps, resolve: None}, Params::default())` 返回具体 `RelayConn`（`Box<dyn TransportConn>` 无 Unpin 传不进 run_send——彩排 F2 定论；relay_urls 逐个尝试，全败返错）→ `tokio::spawn(async move { tokio::select! { _ = sig => {}, r = run_send(conn, session_id, manifest, cache, prior, SendConfig::default(), BridgeSink{app, …}) => 终态处理(C-5) } })`（sig 分支 drop run_send future = abandoned，镜像保留）。
- `BridgeSink`：实现 `aerofold_send::EventSink`，`on_event` 内 `app.emit(SEND_EVENT, SafePayload::from(ev))`（emit 失败吞——事件非关键路径）；**壳层字节累计表** `HashMap<(u8,u32), u64>`（ChunkConfirmed 时按公式 `bytes = min(chunk_size, file_size − chunk_index × chunk_size)` 从 manifest 尺寸表算该分片字节并累加——引擎 inflight 门保证每 (file_id,chunk_index) 恰发一次 ChunkConfirmed，直接累加安全无重复；末帧以 send-report 的 bytes_confirmed 校正）。
- 取消：全局 `Mutex<HashMap<session_short, SendHandle>>`；`cancel_send(session_id)` → oneshot 发信号。
- relay-usage 上报（C-5）挂在 run_send 终态处理。
【锚】GC3；裁定 D-C2（彩排 F2/F13 回填：connect_with_params + app_handle 入参 + bytes 公式）。

### C-3 事件载荷映射（SafePayload，G4 口径）

| SendEvent | payload.type | 附带字段（全部可安全入 UI） | UI store 映射 |
|---|---|---|---|
| SessionStarted | session-started | files, total_bytes | state=transferring; progress.total_bytes |
| ChunkConfirmed | chunk-confirmed | file_id, chunk_index, acked_in_file, total_in_file（**字节由壳层累计表算，见 C-2 公式**） | progress.bytes_sent 累计 |
| FileDone | file-done | file_id | —（SessionCard 用） |
| Retrying | retrying | file_id, chunk_index, attempt, delay_ms | lastReason="重试中(#attempt)"（或 pathType 不动） |
| ResumedFromState | resumed | skipped_chunks | resumeHint |
| ServedFromCache | served-from-cache | file_id, chunk_index | — |
| ProtocolNote | protocol-note | note | lastEvent 调试位 |
| TerminalCleaned | terminal-cleaned | kept_state | — |
| run_send Ok(report) | send-report | report 六字段 + result:"ok" | state=completed |
| run_send Err(e) | send-report | result:"error", error_code(变体名，**禁 io 错误全文含路径**) | state=failed; lastReason=error_code |

载荷禁含：完整 session_id（用 sid %.8s 短号）、ticket、绝对路径。事件名常量 `SEND_EVENT = "send-event"` 单源。
【锚】C-12 事件面 + G4；裁定 D-C3（bytes_delta 壳层累计表——SendEvent 不改，crates 零增量）。

### C-4 命令面、触发链、文件路径采集与身份归一

- commands.rs 新三命令（lib.rs invoke_handler 注册；Tauri 2 自有命令**不需** capabilities 条目——彩排定论）：`send_start(sessionId, ticket, relayUrls, sid, rateHint, filePaths)`、`send_cancel(sessionId)`、`send_status(sessionId) -> "idle|running|done"`。
- invoke.ts 对应三封装 + `onSendEvent(cb)` → `listen(SEND_EVENT)` 返回 unlisten。
- **文件路径采集**（彩排 F6 定论）：Tauri 形态走 `getCurrentWebview().onDragDropEvent`（载荷自带绝对 paths，零新插件零 capabilities 变更）——SendScreen 挂 dual handler：`isTauri()` 时 onDragDropEvent 收集 `{abs_path, name, size}` 进 senderStore（新增 abs_path 字段），send_start 传绝对路径；浏览器 dev 形态保留 HTML5 drop（rel_path，demo 线专用）。
- **身份与基址归一**（彩排 F5 定论，Onboarding.tsx R-2 注记「全迁=U-C-03」的消费）：①基址单源：rest.ts/ws.ts 的 API 基址在 Tauri 形态统一取 `invoke get_server_base()`（Rust 侧常量 TAURI_DEFAULT_SERVER=https://203-0-113-10.sslip.io，env AEROFOLD_SERVER_URL 可覆盖），浏览器形态保留 location.host 相对路径；②身份归一：apiFetch 的 Authorization 在 Tauri 形态取 `invoke get_device_token()`（U-C-01 Rust identity 面，新增只读命令），浏览器形态保留 TS localStorage ensureDevice——**pair/WS/relay-usage 与 send_start 全链同一 token 源**（配对设备=壳内设备，relay-usage party 校验可过）。
- **触发闸**（彩排 F1 重设计）：真服务端 WS 事件集无 `session.status`（实测仅 connect.*/pair.*/resume.*/transfer.* 八类）——触发点 = **`connect.session_offer` 事件到达**（ws.ts 已解析写 store.relayOffer）即触发 effect：`relayOffer !== null && senderStore.files 含 abs_path && send_status()==="idle"` → `send_start`（幂等闸）。degraded/consent 弹窗（AwaitingConsentDialog）为 awaiting_consent 相位消费，真链 relay-only 路径无降级决策点**不触发弹窗**（彩排 F8 裁定：fallback.verdict 为 mock-only 事件，真链降级知情面属 U-C-04 strict-direct 批）。
【锚】store.ts 既有相位；裁定 D-C4 修订（F1/F5/F6/F8 四项彩排回填）。

### C-5 relay-usage 上报重试策略（TODO 2026-09-26 行消费，定案）

- 定案：**通知语义轻退避**——run_send 终态（Ok 或 Err 非取消）后上报一次 `POST /api/v1/sessions/{id}/relay-usage` body `{"reporter":"host","bytes":<bytes>}`（壳内 reqwest，token 取 Rust identity 面——C-4 归一后同源）；bytes：Ok 取 report.bytes_confirmed，Err 取壳层累计表当前值（彩排 F14）；**bytes==0 跳过上报不重试**（服务端 bytes≤0 → 400，重试空转）；HTTP 非 2xx 或网络错 → 退避 1s/4s/16s 共 ≤3 次（幂等重放由服务端吸收——Key 幂等面）；仍败 → emit `usage-report-failed`，**不上抛、不阻塞终态、不重连**。取消（abandoned）不上报。
- 关闭 docs/TODO.md 2026-09-26 relay-usage 行（登记定案与本单元证据指针）。
【锚】R8 延期决策细化裁定 D-C5（轻退避 ≤3 次）+彩排 F14 回填（reporter=host 已核实：sender 只能报 host）。

### C-6 demo/mock 退场（判定闸）

- 生产路径判定闸：`grep -rn "runScenario\|mockReceiverOnline" client/src --include="*.ts" --include="*.tsx"` 输出仅允许 `demo/demoRun.ts` 与 `lib/api/rest.ts`（封装定义处）两文件命中；App.tsx/screens/components 生产组件零命中。
- transferring 驱动源切换后，demo runner 的 scenarioA/B（happy/degraded 剧本）依赖 mock 端点推进 transferring——**保留原样**（浏览器 dev 形态，对 client-mock/或内网 server demo 面，不进 Tauri 生产路径）；demoRun.ts 头注释补「mock 剧本，生产传输链见 send-event」。
- rest.ts 两个 mock 封装加 `/** @internal demo-only——生产路径禁用（U-C-03 退场闸）*/` 标注。
【锚】yaml title「demo/mock 态退场」操作化；裁定 D-C6（退场=生产零依赖+闸化，非删除工具）。

### C-7 真链判据处置（KI-018b）

1. `client/src-tauri/tests/live_smoke.rs` 扩展 send 链剧本（AEROFOLD_LIVE gated，彩排 F3 重设计——单机自环双设备形态）：注册**第二设备**（独立 identity dir）+ PresenceCore 令其在线（接收端角色）→ 主设备 pairPrepare+pair（对端在线故过）→ REST acceptSession（以接收端 token）→ accepted 后 GET relay-offer 拿票 → `connect_with_params` relay 握手级连接（连上即证 ClientHello 面通/不通；不跑 run_send 全环——无真接收端引擎，全环属 U-R-04 e2e）。
2. 本机实跑一次（预期 schannel/rustls 过滤形态复现）→ 留痕进证据（BLOCKED-ENV 续档 KI-018b 行内追加 U-C-03 采样）。
3. 换网一键复验 runbook（手机热点步骤）落 `.campaign/evidence/client/c03-sender-realwiring.md` 附录；真双端 e2e 判据移交 U-R-04（既有 ruling ③）。
【锚】U-C-01 result ruling ①②；裁定 D-C7。

### C-8 杂项修复批

- `npx prettier --write src/lib/api/ws.ts src/components/session/AwaitingConsentDialog.tsx`（U-C-01 遗留 TODO 行关闭——纯格式化零语义变更，diff 自查确认）。
- **新建 `client/.prettierignore`**（彩排 F4：`--check .` 现命中 459 文件必红）：内容四行 = `dist/`、`node_modules/`、`src-tauri/target/`、`src-tauri/gen/`（package-lock.json 由 prettier 默认不理，实测确认后可不含）。
- R-8 事件权限联调：live_smoke 中验证 device token WS 面事件订阅（C-7 剧本含 session_offer/WS 消费即证）；不单独立任务。
【锚】U-C-01 result ruling ①；彩排 F4 回填。

### C-9 cache_root 与身份目录

cache_root = `{app_data_dir}/mirror-cache`（AEROFOLD_IDENTITY_DIR 环境 override 沿用 U-C-01 identity 三分支形态：同源目录派生）；`send_status`/目录创建在 start_send 首次调用时 mkdir -p。
【锚】C-9 FR-6.17 缓存路径不与接收路径共用（本端无接收路径，天然满足）；裁定 D-C9。

### C-10 非目标

不做 FR-8.8 严格直连/路径切换（U-C-04）；不做接收端（aerofold-recv）；不改契约页/wire 向量（已冻结）；不做 cache_root 生命周期治理（TODO 挂起项，本单元只建目录与写入）；不做 QUIC 多流。

## §5 任务序列（T0-T9；执行者 = caliber:coder）

> 通用条款同 U-C-02 plan §5 头注（cargo 直调路径/显式路径 add/白名单/锚纪律/汇报格式）。

### T0 依赖接线 + 解析实证
- C-1 三件（或四件，彩排定）path deps；`cargo check`（src-tauri 目录）实证跨 workspace 解析；`cargo tree | findstr aws-lc` 零命中；构建时长记录。
- commit：`feat(U-C-03): T0 src-tauri path 依赖接线`。

### T1 send_engine.rs（壳层组装 + BridgeSink + 取消表 + usage 钩子位）
- C-2/C-3 全量；字节累计表（min 公式）；SafePayload；错误变体名映射（禁全文）。单测：SafePayload 序列化脱敏断言（无完整 session_id/ticket/路径）、字节累计表公式（尾分片/小文件边界）、取消路径（组装层）。
- commit：`feat(U-C-03): T1 壳层发送引擎组装`。

### T2 命令注册 + invoke.ts + relay-usage 定案实现 + 身份/基址归一
- C-4 命令三件 + `get_server_base`/`get_device_token` 两只读命令；C-5 上报（退避+bytes 分支+0 跳过）；invoke.ts 封装 + onSendEvent；rest.ts/ws.ts 基址与 Authorization 双态归一（Tauri→invoke，浏览器→既有）；TODO relay-usage 行关闭。
- commit：`feat(U-C-03): T2 命令面+relay-usage 定案+身份基址归一`。

### T3 UI 触发链 + 文件路径采集 + 状态映射
- C-4 触发闸（session_offer effect）+ SendScreen dual drop handler（onDragDropEvent/HTML5）+ TransferScreen/SessionCard 消费 send-event（progress 差分沿用 prev 机制）+ 错误终态复位。
- commit：`feat(U-C-03): T3 UI 全真接线+路径采集`。

### T4 退场闸 + 标注
- C-6 grep 闸（package.json script `check:no-mock`，**grep 路径用 `src`（script cwd=client/）**，彩排 F12）+ rest.ts 标注 + demoRun.ts 头注。
- commit：`feat(U-C-03): T4 demo/mock 退场闸`。

### T5 fmt 两文件 + .prettierignore + src-tauri 既有债清理 + 前端全闸
- C-8 两文件 prettier --write + 新建 .prettierignore；**src-tauri 既有 clippy/fmt 债清理**（T1 实证 HEAD 预存：7 clippy 点全在既有测试码 + 4 文件 18 fmt 点，U-C-01 遗留——cargo clippy --fix 与 cargo fmt -p 定点修，机械批；§9-1 登记）；`pnpm build` + `npx prettier --check .` 全绿（无 test script——记录跳过）。
- commit：`fix(U-C-03): T5 fmt 批+src-tauri 既有 clippy/fmt 债清理`。

### T6 live_smoke send 扩展
- C-7 剧本（AEROFOLD_LIVE gated：pair→pending→relay-offer→transport-relay connect 握手）；本机实跑留痕。
- commit：`test(U-C-03): T6 live_smoke relay 握手级扩展`。

### T7 壳层组装层测试（fake_relay 不可复用定案）
- 彩排 F10 定论：transport-relay 的 fake_relay 是 `#[cfg(test)]` 模块，外部 crate（含 dev-dep）不可见——**连接级冒烟降级**：T7 = send_engine 组装层单测（manifest/cache/connect 参数组装/SafePayload 映射/取消表），连接级真面由 T6 live_smoke（AEROFOLD_LIVE）+ U-C-02 九集成场景背书。验证命令 `cargo test`（cwd=client/src-tauri，无 -p——包名 aerofold-ui）。
- commit：`test(U-C-03): T7 壳层组装层测试`。

### T8 登记（TODO/KI/learnings）
- KI-018b 追加 U-C-03 采样行；TODO 关闭/新增按执行实况；learnings 若有可复用教训落档。
- commit：`docs(U-C-03): T8 登记批`。

### T9 门证据 + §6 全量
- 证据落盘（验证矩阵/真链处置档/换网 runbook 附录）；零 commit。

## §6 验证总纲（收尾，全绿才 result）

1. workspace `cargo test --workspace` 全绿（132 基线不降）。
2. src-tauri：`cargo test` + `cargo clippy --all-targets -- -D warnings` + `cargo fmt --check` 全绿（cwd=client/src-tauri，cargo 直调路径）。
3. 前端：`pnpm build` 成功 + `npx prettier --check .`（.prettierignore 口径）+ `pnpm check:no-mock` 全绿。
4. 白名单两段式：`git diff 39788b3 --name-only` 逐行比对 GC6。
5. src-tauri `cargo tree | findstr /i aws-lc` 零命中。
6. 退场闸：grep 生产路径零 mock 命中（C-6 口径）。
7. 契约页零改动：`git diff 39788b3 -- docs/architecture/wire-contract-transfer.md` 空输出。

## §7 风险与挂起

- R-1 跨 workspace path dep 解析失败/feature 冲突 → T0 实证先行，失败停手上报改方案（如 vendored 复制——最后手段，须登记）。
- R-2 Tauri 事件桥背压/线程 → BridgeSink emit 异步丢弃策略已定（非关键路径）；App handle 跨线程 Clone。
- R-3 UI 状态机时序竞态（session_offer vs status transferring 先后）→ 触发闸 effect 双条件与幂等（send_status 查重）。
- R-4 fake_relay 复用不确定 → 彩排核实；不可用则 T7 降级组装层（登记 skip 理由，GC10）。
- R-5 本机真链预期 BLOCKED-ENV → C-7 处置档，禁改代码凑绿。
- R-6 pnpm build 因新增依赖零变化（纯前端改动）——若 build 炸查既有 baseline（先在 main 分支跑基线对照）。
- R-7 src-tauri 构建时长膨胀（crates 三件编入）→ 记录基线对比，超 2 倍上报。

## §8 skill 映射

T0（直派+实证纪律）/T1-T3（TDD 红绿：脱敏断言先行）/T4-T5（轻任务）/T6-T7（verification-before-completion：场景表）/T8-T9（落盘纪律）。

## §9 勘误（执行期登记）

| # | 位置 | 原文 | 修正 | 来源 |
|---|---|---|---|---|
| §9-0 | 全文 14 处 | 彩排（caliber:plan-reviewer）14 发现：F1 触发闸事件 session.status 不存在且 transferring 需先建链（语义死锁）；F2 RelayTransport::connect 返 Box<dyn> 无 Unpin 传不进 run_send（临时 crate 实编译证 E0277）；F3 live_smoke「pair 到 pending」不可能（对端离线 409 不建会话+pending 态拿不到 relay-offer）；F4 prettier --check . 命中 459 文件（无 .prettierignore）；F5 身份双源全迁缺口（Onboarding R-2 注记明写全迁=U-C-03，pair/WS/上报仍 TS 身份+相对基址）；F6 filePaths 无来源（HTML5 File 无绝对路径）；F7 ConnectOpts 未 re-export 四件齐；F8 真链 degraded 触发源悬空（fallback.verdict mock-only）；F9 bytes 公式未给；F10 fake_relay cfg(test) 不可复用+-p 包名错；F11 无 test script+pnpm 叙述失实；F12 grep 闸 cwd 漂移；F13 start_send 缺 AppHandle；F14 Err 终态 bytes 来源+0 字节 400 空转 | 14/14 全部回写：触发闸改 session_offer 事件+F5 身份基址归一入 C-4/T2+F6 onDragDropEvent 入 C-4/T3+F2 connect_with_params+F3 双设备自环剧本+F4 .prettierignore+F8 consent 真链不弹（U-C-04 面）+F9 min 公式+F10 T7 降级组装层+F11-F14 各就位；零发现面（跨 workspace path dep 解析旁证 exit 0/契约面对账/取消语义/capabilities）见审查报告 | caliber:plan-reviewer 彩排（2026-09-26，agent_3718b8b8；verdict FIX-FIRST→本轮修复后放行） |
| §9-1 | T1/GC5② | src-tauri clippy -D warnings 与 fmt --check 两闸在 HEAD（613b4ce）即不过：预存债 = 7 clippy 点（commands.rs redundant_pattern_matching/identity.rs 同/presence.rs assert_eq! 布尔字面量×4 与 == false）+ 4 文件 18 fmt 点，全为 U-C-01 遗留测试码 | 裁定：并入 T5 机械清理批（client/ 白名单内；与 U-C-02 §9-3 rustfmt 全仓漂移不同案——非 toolchain 规则变迁，是自家新码小债，清后 GC5② 两闸可达零）；T1 交付物自身两闸零命中（stash 实证） | T1 coder 偏差上报（agent_e227dce1，5723376），编排者裁定 2026-09-26 |
| §9-2 | T2/C-4/C-5 | 两项报备：①WS 鉴权腿未闭合——真服务端 WS 首帧 = {device_id,nonce,signature} ed25519 签名（ws.go wsAuthFrame），无 Bearer 通路；Tauri 壳内无 TS localStorage 身份 → WS 签名不过 → session_offer 永不到达（全链死锁）；②relay-usage 退避读法「首发+3 重试=4 POST 上限」vs「共 3 次」 | ①裁定：并入 T3——新增 Rust 命令 `sign_ws_nonce(deviceId, nonce)`（identity 私钥签名，前缀同 rest 面）；ws.ts Tauri 分支鉴权帧走 invoke 签名（浏览器分支保留 TS crypto.subtle）——C-4「全链同一 token 源」WS 腿就此闭合；②读法一采纳（三档退避全用上自洽，代码注释已锚） | T2 coder 偏差上报（agent_88664ab5，8924e1c），编排者裁定 2026-09-26 |
