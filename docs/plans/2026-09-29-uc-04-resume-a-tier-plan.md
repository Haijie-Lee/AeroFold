# UC-04 续传 A 档（手动续传·纯中继）实现 plan

> program: client-021 / unit: UC-04。依据：docs/reports/2026-09-29-resume-feasibility-assessment.md（可行性评估）。
> 彩排：2026-09-29 plan-reviewer FIX-FIRST 三 P0 已全部回写（接收端主动 answer 腿 / sendStart 全参 / lastSendPaths 快照），锚 11 条逐一实读核对。
> 级别：ML（跨 crates/aerofold-recv + client 壳 + UI 三层，服务端零改动）。执行者逐字执行本 plan，不留「显然」。

## §1 目标与范围

**目标**：接收端 GUI 可对 paused（对端离线中断）会话发起手动续传：收件箱出现待续收卡 → 点「继续」→ 服务端状态 paused→transferring → **接收端自己主动取 offer 并 answerStart 挂起等待** → 发送端收到提示后点「继续发送」重跑 → 已收分片按位图跳过，文件最终完整落盘。

**A 档范围（做）**：
1. recv 引擎新增会话枚举+位图导出（E2）
2. client 新增 `pending_recv_list`（C2）与 `resume_state`（C1）两条 Tauri 命令
3. 收件箱待续收表挂「继续」按钮 + 接收端主动续跑编排（U1+C4）
4. 发送端会话卡「继续发送」按钮 + 编排（U2）
5. 版本三源 bump 0.2.2 + 双端打包（沿用 UC-02 路线）
6. MacMini+本机真环境一轮「中断→继续」验收

**A 档边界（明确不做，记入 result 边界节）**：
- S1 修复（candidates gate 只认 accepted/connecting，strict 直连续传 409）——A 档全程 relay 路径绕开；B 档再修
- C3 发送端 file_paths 跨重启持久化——发送端重启后无续传入口（本 plan 用 `lastSendPaths` 会话快照覆盖「进程存活」场景）
- 自动续传（任一方上线自动触发）、strict 直连续传、多文件聚合上报协议
- **不存在「自动应答链」可复用**（全仓 answerStart 唯一调用点 = AwaitingConsentDialog.tsx:160-169 用户点「接受」后；本 plan 的接收端续跑腿是新增主动调用，非复用弹窗链）

## §2 现状与事实锚（已对源核实；彩排复检 11/11 命中）

| # | 事实 | 锚 |
|---|---|---|
| A1 | 服务端 resume-state 端点已存在：receiver-only（:591），仅 paused 迁移 transferring（:626-627），状态门 paused/transferring/connecting（:618-619），成功 200 `{}`（:662）；**请求体**四键 file_id/contiguous_offset/bitmap_ranges/verified_ok | server/internal/httpapi/sessions.go:456-461（resumeStateRequest）+ :562-664（handler）；转发载荷结构（含 session_id）在 :463，勿与请求体混淆 |
| A2 | resume.state 前端处理：仅置 resumeHint 文案，不改会话状态 | client/src/lib/api/ws.ts:383-388 |
| A3 | resumeHint 横幅已在会话卡渲染 | client/src/components/session/SessionCard.tsx:275-279 |
| A4 | `fetchRelayOffer(server, sessionId)` 已存在；GET relay-offer 状态门 transferring/paused 均放行；receiver 角色返回 guest 票 | client/src/lib/api/invoke.ts:178-180；server/internal/httpapi/relayoffer_handler.go:50-52,57-62,109-183（**只返回给调用方，不向对端推送**） |
| A5 | WS `connect.session_offer` → store.relayOffer 宽容解析八字段 | client/src/lib/api/ws.ts:293-309（注意：续传编排**不得**写 store.relayOffer，见 §3） |
| A6 | `answer_start` 壳签名：session_id/ticket/relay_urls/sid/rate_hint/strict/stun_servers，recv_root 壳内派生（:839） | client/src-tauri/src/commands.rs:829；再入卫 recv_answer.rs:360-362（二次 answerStart 返 "answer already running"，不双跑） |
| A7 | `SendStartArgs` 七参全必填；send_start 壳是零逻辑薄壳（:778-808），直接转 send_engine::start_send（:402-472 用传入 ticket 建连），**全程不访问服务端、不重取 offer** | client/src/lib/api/invoke.ts:186-211 |
| A8 | `RecvStore::open(root,session_id)` / `load_meta_files()→Option<(String,u32,Vec<FileRow>)>` / `bitmap(file_id)→Vec<(u32,u32)>`（(idx,crc32c) 二元组）/ `contiguous(file_id)→u32`（**连续分片个数，非字节**）/ `verified(file_id)→bool` | crates/aerofold-recv/src/store.rs:44,115,160,175,215 |
| A9 | HELLO reconcile 三元组（sid/chunk_size/files）；.part 不截断 | crates/aerofold-recv/src/session.rs:509-529；partfile.rs:33-34 |
| A10 | RecvBridge session-done → sessionComplete 上报钩子在 | client/src/App.tsx:311-337 |
| A11 | 镜像补发兜底已实证（源缺失同 session 重跑从 MirrorCache 恢复） | acceptance/ac-12-process-restart.py:11、ac-02-resume-5gb.py:15 引用 scenario4 |
| A12 | recv_root 目录布局可写死：`<root>/<session_san>/f{file_id}.part` + 同目录 `recv.db` | partfile.rs:3,25-30 + store.rs:3 |
| A13 | 现成会话 GET = `session_get_core(client,dir,server,session_id) -> SessionInfo`（commands.rs:156；`.state` 即过滤字段）；**rest.rs 无 sessionGet 实名**，只有泛型 get_json | client/src-tauri/src/commands.rs:142-156 |
| A14 | 带鉴权+401 刷新的 POST 现成面 = `authed_post_json<T>`；响应体 `{}` 不能用 `()` 承接（send() 要求 DeserializeOwned） | client/src-tauri/src/rest.rs:126,213-236 |
| A15 | senderStore.files 是**扁平暂存清单，无 session_id 关联**（可被用户随时增删）——不得作为续传 file_paths 来源 | client/src/state/store.ts:168-200 |
| A16 | InboxScreen 已有基于 getHistory 过滤 state==="paused" 的「待续收」只读表 | client/src/screens/InboxScreen.tsx:174-204 |
| A17 | SendBridge 触发闸消费 store.relayOffer 自动起跑 | client/src/App.tsx:198-240（落档点 :218-228） |
| A18 | 版本三源现值 0.2.1；UC-02 bump 判例 358900a | tauri.conf.json:4 / src-tauri/Cargo.toml:6 / package.json:4 |
| A19 | mock server 测试判例 = fetch_relay_offer_core（commands.rs:2371+） | 同左 |
| A20 | 服务端 bitmap_ranges 上限 MaxResumeBitmapRanges=4096；分片 8MB（send_engine.rs:44）→ 单文件 32GB 内安全 | candidates_test.go:79 |

## §3 设计裁定（三设计点 + 编排时序，唯一权威序）

1. **S1 修法**：不修。A 档编排全程 relay-offer 路径（GET 门对 transferring/paused 放行，A4），不触 strict candidates gate。
2. **resume-state 上报粒度**：逐文件 POST×N。端点本身单文件粒度（A1），零服务端改动；聚合协议留 B/C 档。
3. **发送端 file_paths 来源**：不持久化文件系统；新增 `sessionStore.lastSendPaths: string[] | null` **会话级快照**——SendBridge 起跑处（App.tsx:218-228 既有落档点旁）把本次 sendStart 的 file_paths 存入；「继续发送」按钮只消费该快照，与 senderStore 暂存区（A15）彻底解耦。快照 null → 按钮不渲染。源文件被删/移动不阻塞——A11 镜像兜底补片。

**编排时序（手动档，收端主动腿）**：

```
[接收端] 收件箱待续收表（历史 paused 行 ∪ 磁盘残留行，见 T3）
   ↓ 用户点「继续」
[接收端] resume_state(session_id, files[]) ——逐文件 POST /api/v1/sessions/{id}/resume-state
         服务端 paused→transferring + WS resume.state→发送端
   ↓ （接收端不等发送端，立即主动续跑）
[接收端] fetchRelayOffer(base, session_id)   ←——GET 门 transferring 放行，guest 票（A4）
         answerStart({session_id, ticket, relay_urls, sid, rate_hint>0?:null,
                      strict:settings.strict_direct, stun_servers})
         ←——AwaitingConsentDialog.tsx:160-169 同形；再入卫 A6 兜底
         引擎挂起等 sender attach（既有流程本就是收端先 answer、发端后 start）
[发送端] 会话卡 resumeHint 横幅出现；paused 卡「继续发送」按钮（lastSendPaths 快照在）
   ↓ 用户点「继续发送」
[发送端] fetchRelayOffer(base, session_id) → sendStart(七参全给：session_id,
         ticket/relay_urls/sid/rate_hint/stun_servers 取自 offer，file_paths=lastSendPaths)
         ★ 禁把该 offer 写入 store.relayOffer——否则 SendBridge 触发闸（A17）竞态自动双起跑
[双端]   relay 会合 → HELLO reconcile（A9）.part 复用+位图跳过 → 续跑 → completed
         → 既有完成上报/收件箱链路（A10）
```

**防御条款**：
- pending_recv_list 只列「磁盘有 recv.db+残片 且 服务端态=paused」的会话；非 paused 不进列表。
- 前端「继续」判重：`sessionStore.state === "transferring" && sessionStore.sessionId === 该会话` → 拒绝并提示；Rust 侧 recv_answer.rs:360 再入卫为最后防线。
- resume_state 逐文件串行 POST，任一失败即整体 Err（带第几个文件）；已成功的文件不回滚（服务端 transferring 态幂等可重入，A1 状态门含 transferring）。

## §4 改动清单（任务分解，执行序即编号）

### T1 recv 引擎：会话枚举+位图导出（E2）
- `crates/aerofold-recv/src/store.rs`（或新文件 `enum_sessions.rs`，lib.rs 导出）：新增
  `pub fn list_part_sessions(root: &Path) -> Result<Vec<PartSessionSummary>, RecvError>`：
  - 只扫 root 下**含 recv.db 文件**的一级子目录（目录布局 A12 写死，无需再核对）；无 recv.db 的目录一律跳过、**禁 open**（open 有 create_dir_all+建库副作用，store.rs:44-49）
  - 对入选目录 `RecvStore::open` → `load_meta_files()`：返 None（半初始化库）= 跳过；open/load 出错 = 跳过该目录继续枚举并留日志，**禁整表 Err**（store.rs:509-528 判例钉死禁静默重建）
  - session_id 取 load_meta_files 三元组第一元素（meta 权威，不用目录名反推）；chunk_size 取第二元素
  - 逐文件（第三元素 FileRow 列表）：`bitmap`/`contiguous`/`verified`；跳过 verified_ok=true 或零分片的文件；全部文件都无续传价值的会话不返回
  - 返回 `PartSessionSummary { session_id, files: Vec<PartFileState> }`；
    `PartFileState { file_id: u8, name: String, size: u64, contiguous_offset: u64, bitmap_ranges: Vec<(u32,u32)>, verified_ok: bool }`
  - **换算公式**：`contiguous_offset = contiguous(file_id) as u64 * chunk_size as u64`（contiguous 是分片个数不是字节）；bitmap_ranges = bitmap() 返回值原样透传
- 单测（tempdir 沿 store.rs 既有测试判例建库）：种两会话——会话甲 `record_chunk(0,0,11)` + `record_chunk(0,1,22)`，会话乙 `set_verified(0)`；断言：只枚举出甲；甲 files==1；`bitmap_ranges == vec![(0,11),(1,22)]`；`contiguous_offset == 2 * chunk_size`（chunk_size 用建库时 init_files 的实值算出期望数字，写死进断言）。

### T2 client 命令：pending_recv_list（C2）+ resume_state（C1）
- `client/src-tauri/src/rest.rs`：新增
  `pub async fn resume_state(&self, session_id: &str, body: &ResumeStateFile) -> Result<serde_json::Value, …>`：
  走 `RestClient::with_identity` + `authed_post_json::<serde_json::Value>`（A14），路径 `/api/v1/sessions/{id}/resume-state`。
  `ResumeStateFile` 四键**逐字照抄 sessions.go:456-461 resumeStateRequest**（file_id/contiguous_offset/bitmap_ranges/verified_ok，serde rename_all="snake_case"；bitmap_ranges 序列化为 `[[idx,crc],…]` 数组对，与服务端二元组语义一致）。响应体即 `{}`，200 即成功，**禁 `()` 承接**。
- `client/src-tauri/src/commands.rs`：
  - `pending_recv_list_core/shell`：recv_root 用 `crate::recv_answer::default_recv_root(&app)`（与 answer_start 同源，禁另起派生）→ 调 T1 → 逐会话 `session_get_core`（A13）→ 只留 `state == "paused"` → 返回 `Vec<PartSessionSummary>`。
  - `resume_state_core/shell`：入参 (app, server, session_id, files: Vec<PartFileStateIn>)；`PartFileStateIn` 与 T1 `PartFileState` 同构（serde camelCase 桥面）。串行逐文件 POST，任一失败返 Err 带「第 N 个文件 + 错误原文」。
  - 壳测试沿 fetch_relay_offer_core mock server 判例（A19）。
- invoke.ts：`PendingRecvSession/PendingRecvFile` 类型 + `pendingRecvList(): Promise<PendingRecvSession[]>` + `resumeState(sessionId, files): Promise<void>` 薄层（snake_case 入参、camelCase 桥映射，沿 answerStart 判例 invoke.ts:332-355）。

### T3 收件箱「继续」+ 接收端主动续跑（U1+C4）
- `client/src/screens/InboxScreen.tsx`：
  - 既有「待续收」只读表（A16）升级为动作面：行数据 = getHistory paused 行 ∪ pendingRecvList 磁盘残留行，按 session_id 去重合并（历史行缺位图信息时以 pendingRecvList 补 contiguous/size）。
  - 仅当该 session_id 在 pendingRecvList 有磁盘数据时渲染「继续」按钮；纯服务端 paused 无磁盘残留的行保持只读（无续传物理基础）。
  - 三态沿本屏 :161-178 既有形态（error 出 code+message+重试钮、loading 居中占位、空出灰字文案）——**屏内无 vitest 设施，渲染正确性归 T6 真环境目测项**。
  - 点「继续」：先判重（§3 防御 2）→ `resumeState(sessionId, files)` → 成功后**本端立即续跑**：`fetchRelayOffer(await getServerBase(), sessionId)` → `answerStart({session_id, ticket: offer.ticket, relay_urls: offer.relay_urls, sid: offer.sid, rate_hint: offer.rate_hint > 0 ? offer.rate_hint : null, strict: (await getSettings()).strict_direct, stun_servers: offer.stun_servers})`（AwaitingConsentDialog.tsx:160-169 同形；getServerBase/getSettings 沿屏内/全局既有用法，执行者 grep 实名）。按钮转 loading；answerStart 成功后行内提示「已挂起等待发送端」；任何一步失败 toast 错误原文。
- 无新增 nav（收件箱入口已在，UC-01 c0226c0）。

### T4 发送端「继续发送」（U2）
- `client/src/state/store.ts`：sessionStore 增 `lastSendPaths: string[] | null`（默认 null）。
- `client/src/App.tsx` SendBridge 起跑落档点（:218-228 旁）：sendStart 成功发起时把本次 file_paths 写入 `lastSendPaths`；会话 completed/failed/cancelled 清 null。
- `client/src/components/session/SessionCard.tsx`：`state === "paused"` 且 `lastSendPaths !== null` 时渲染「继续发送」按钮（快照 null 不渲染，不留灰按钮）；resumeHint 横幅（:275-279）保持纯文案。
  - 点击两步：① `fetchRelayOffer(await getServerBase(), sessionStore.sessionId)`；② `sendStart({session_id, ticket, relay_urls, sid, rate_hint: offer.rate_hint > 0 ? offer.rate_hint : null, file_paths: lastSendPaths, strict, stun_servers: offer.stun_servers})`——**七参一个不缺**（A7；send_start 壳零逻辑，不会自己取 offer）。strict 沿本端 settings。
  - **禁把 offer 写 store.relayOffer**（SendBridge 触发闸 A17 会竞态双起跑）。
  - 按钮 loading 至 sendStart resolve；失败 toast 原文；成功后卡态由 WS 事件自然驱动回 transferring。

### T5 版本与打包
- 版本三源 bump 0.2.1→0.2.2（A18 三处 + src-tauri/Cargo.toml；判例 358900a）。
- 本机 NSIS 出包 + MacMini dmg 出包（hdiutil 路线，docs/runbooks/bundle-ops.md §7 要领）。
- 指纹登记 bundle-ops.md §7 表。

### T6 测试与验收
- 单测：T1 枚举（必做，§4-T1 具体断言值）；T2 两命令壳测试（A19 判例）。**client 无 vitest 设施（package.json 无 test 项），不引入**——前端验收 = `npm run build` + `npm run lint` + `npm run check:no-mock` 全绿 + T6 真环境目测。
- **真环境验收（本机+MacMini，执行者主跑）**：
  1. 反向链路造中断：MacMini 发 → 本机收，传输中本机杀 GUI 进程 → 服务端会话转 paused（等 presence 离线判超时，或本机禁网加速）
  2. 本机重开 GUI → 收件箱待续收行出现且带「继续」 → 点「继续」→ 行转「已挂起等待发送端」
  3. MacMini 发送端会话卡 paused + 横幅 + 「继续发送」按钮出现 → 点按钮
  4. 传输续跑至完成，本机收件 SHA256 与源一致（MATCH）；核对跳片（若中断前已收 N 片，重跑不发全量）
  5. 服务端 history 该会话终态 completed、事件链含 resume.state
- 全部 PASS 才许 collect。

## §5 验收标准
1. `cargo test -p aerofold-recv` + client `npm run build`/`lint`/`check:no-mock` + 双端 clippy 全绿
2. T6 真环境五步全过（SHA MATCH + 跳片证据 + history 链完整）
3. 收件箱对 completed 会话不出「继续」；无磁盘残留的 paused 行只读
4. CI（server-ci/client-ci/e2e-ci）绿
5. 0.2.2 双产物指纹入 bundle-ops.md §7

## §6 风险与回退
| 风险 | 处置 |
|---|---|
| 接收端先 answer、发送端迟后 attach 的会合窗口 | 既有流程本就是此序（收端 answer 先于发端 start），引擎等 attach 是常态路径；T6 步骤 3-4 直接验证 |
| send_start 重入对 transferring 会话被服务端 409 | 发送端腿只调 GET relay-offer（A4 门放行）+ 薄壳 sendStart（不触服务端会话端点）；若 T6 仍 409 → 停止点 §7-2 |
| recv_root 目录布局 | A12 已写死（partfile.rs:3,25-30 + store.rs:3），执行者无需臆测 |
| 载荷字段错 | 请求体锚 = sessions.go:456-461（勿抄 :463 转发载荷——多 session_id 键；服务端 decodeJSON 宽容不炸但语义脏） |
| 单位换算 | contiguous_offset=字节（分片数×chunk_size）；bitmap_ranges=(idx,crc32c) 二元组数组**原样透传禁合并**（压缩会丢 crc 维）；上限 4096 组 → 8MB 分片下 32GB 内安全（A20），A 档不处理超限 |
| 枚举副作用 | 只 open 含 recv.db 的目录；损坏目录跳过不炸整表（T1 硬条款） |
| 回退 | 整单元单分支，revert merge commit 即净退；无 schema/协议变更（服务端零改动） |

## §7 停止点（执行中遇即停，报 orchestrator）
- T6 步骤 1 中断造法不可复现（paused 态等不到）→ 停，改提服务端 mock paused 注入方案再议
- 发送端 sendStart 重入触发服务端 409 且 relay-offer 路径无法绕开 → 停（越出 A 档「服务端零改动」边界，升级裁决）
- MacMini 侧发送端 GUI 无法自动化驱动 → 该步转用户手测，不阻塞其余验收

## §8 执行序
T1 → T2 →（T3、T4 可并行）→ T5 → T6。coder 单派单分支 `uc-04-resume-a`，worktree 串行，禁 push/merge；gate PASS 后 orchestrator 合并。

## §9 证据与归档
- 证据：.campaign/evidence/client-021/c04-resume-a.md（单测/CI/真环境五步实录+SHA+跳片证据）
- result：.campaign/program/UC-04-result.md（五行 + 边界节：S1/C3 跨重启/自动档/strict 直连均记 B 档待办）
- learnings 候选：若 T6 暴露新陷阱按三级回写纪律处置
