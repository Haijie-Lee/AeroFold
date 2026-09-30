# AeroFold「断点续传」开发难度评估调研报告

**日期：** 2026-09-29
**调研问题：**
1. 接收引擎现状：.part/位图持久化、崩溃恢复、按 session_id 恢复入口
2. 发送引擎现状：send_start 对已存在会话行为、chunk-confirmed 位图持久化、sendCancel 后重发
3. 服务端现状：resume-state 端点、paused 生命周期、各端点状态门缺口
4. 配对与密钥约束：临时密钥一次性、固定密钥路径、session_id 复用形态
5. 客户端命令面：answer_start/send_start 改造面、Bridge 状态机容忍度
6. 测试与验证现状：中断-恢复用例覆盖度

**方法说明：** 全部结论取自仓库源码与文档原文（只读调研，未改任何代码）；每条断言带 `文件:行` 证据锚；工作量估算为「推断」并附依据；查不到的明确写「未找到」。

---

## §1 结论先行

**总评难度：M（中）** —— 数据面续传协议（双端引擎的位图对账、.part/镜像恢复）**已经建成并有中断-恢复互喂测试**，服务端 resume-state/paused 状态机也已就位；真正缺的是**产品编排层**（待续收卡、续传触发链、resume-state 上报调用）外加一个**真实的状态门冲突**（strict 直连重链时 candidates 上报在 transferring/paused 态必 409，见 §3.1）——不涉及协议与引擎重写，因此到不了 L；但横跨 UI/命令/服务端五层且无产品级 e2e 兜底，也不是 S。

一句话理由：**引擎是现成的、服务器是现成的，缺的是把它们串起来的「继续」按钮及其触发链，外加一处状态门修正。**

---

## §2 现状盘点（六问逐答）

### Q1 接收引擎（crates/aerofold-recv）——续传底座已建成 ✅

**recv.db schema（位图持久化）**：会话域库 `<root>/<san(session_id)>/recv.db`，三张表：
- `files(file_id, name, size, blake3, done, verified)`、`chunks(file_id, idx, crc)`、`meta(key, value)`（`crates/aerofold-recv/src/store.rs:54-75`）
- 位图粒度 = **分片级**（(file_id, idx, crc) 行，PRIMARY KEY (file_id, idx)），稀疏导出升序 + contiguous 洞截断语义（store.rs:159-184）
- 落盘序契约 C-5：`.part write+sync_data → SQLite commit → ACK`，WAL + synchronous=FULL 钉死（store.rs:7-10；partfile.rs:4-7）

**.part 文件**：`<root>/<san>/f{file_id}.part`，held-handle seek 定位写、逐片 fsync、转正 rename（partfile.rs:1-30）；**open 为 create+write 不 truncate** —— 恢复重开时已有分片不被覆盖（partfile.rs:33-34）。

**崩溃恢复路径**：`run_recv` 内建恢复判定表 `reconcile` —— meta+files 与 HELLO 三元组（session_id/chunk_size/files 清单）比对，全符 = 恢复态（BITMAP 从 chunks 表出），任一不符 = StateCorrupt 禁静默（session.rs:509-529；BITMAP 从 store 出的时序在 session.rs:88-106）；done 位与已收计数预填自 store（session.rs:111-119）；转正幂等两分支（verified=1 补 rename / rename-commit 崩溃窗补 commit）在 session.rs:325-340。

**核心问题逐答：**
- **中断重启后 answer 流程能否发现已有 .part 并续传？** 能，且是内建行为：`RecvStore::open(&root, &hello.session_id)` 按 HELLO 自带 session_id 直接定位既有会话目录（session.rs:83），恢复态 BITMAP 从库出、只补缺失分片——**不是全量覆盖**。测试实证：`resume_state_bitmaps_from_store`（session.rs:833）预置位图+.part 后重入，`bytes_total` 只计补传分片（session.rs:873-880）；互喂级 `scenario2_interop_resume_fills_only_missing`（crates/aerofold-recv/tests/recv_loop.rs:391）。
- **有没有「按 session_id 恢复既有传输状态」的入口？** 有：`run_recv(stream, root, session_hint, config, sink)`（session.rs:50-56）——恢复不需专门 API，只要同一 session_id + 同一清单的 HELLO 重入即自动续传；`session_hint` 供壳层校验期望会话（session.rs:73-77）。
- **缺口**：recv crate 与客户端**均无「枚举 recv_root 下既有会话」的入口**（全仓仅测试里有一处 `fs::read_dir`，store.rs:368）——FR-5.10「待续收会话清单」目前无数据源（见 §3.3）。

### Q2 发送引擎（crates/aerofold-send）——续传底座已建成 ✅

**chunk-confirmed 位图持久化：有，且可复用。**
- `state.json`（契约 C-10）：`SessionState.files[].acked: Vec<u32>` = 已确认分片集（state.rs:23-34），每次 ACK 处理后 `store_atomic` 落盘（session.rs:147 注、:661、:679、:732、:762）；`SessionState::load` 不存在 = 新会话，损坏 = StateCorrupt（state.rs:80-93）。
- `MirrorCache`：分片镜像 `<cache>/<san>/f<id>/<idx八位>.bin` + state.json 同目录（cache.rs:5-6）；首读先入镜像再上线（session.rs:466-469）；源变更/丢失时从镜像补发（acquire_chunk，session.rs:455-480）。

**send_start 对已存在会话的行为**：壳层 `assemble_transfer` **每次调用都 `SessionState::load` 读 prior** 并传入 `run_send(conn, &session_id, manifest, cache, prior, ...)`（send_engine.rs:422、:493、:523-536）。引擎侧 `check_prior` 核 session_id + manifest 三元组（chunk_size/files 逐字段），不符 = StateCorrupt（session.rs:223-234）；`diff_queue` **跳过集唯一权威 = 对端 BITMAP**（收齐的 BITMAP 帧驱动，本地 acked 只计 skipped 不参与剔除，session.rs:351-373），`init_xfers` 预填 prior acked + 对端位图（session.rs:377-398），发 `ResumedFromState{skipped_chunks}` 事件（session.rs:21-22、:790-793）。测试实证：`scenario2_bitmap_intersection_sends_only_missing`（tests/push_ack_loop.rs:401）、`scenario4_source_moved_resumes_from_mirror_cache`（push_ack_loop.rs:533，取消→删源→同 session 重跑从镜像恢复，断言 `ResumedFromState{skipped_chunks:10}` push_ack_loop.rs:616）。
- **sendCancel 后同会话可否重发？** 引擎层可以：取消 = drop future = abandoned，**镜像/state 保留**（send_engine.rs:294-296、:488-490），同 session_id 重跑即走 prior 恢复（上述 scenario4 即此路径）。防重入只挡「运行中」，终态后同 id 可重入（send_engine.rs:285 mark_done 清册）。
- **产品层否**：当前「重发」入口走 `pair()` → 服务端新建 session_id（SendScreen.tsx:351、:362），cache 目录键随之变化 → prior 恒 None → 从头传。这正是「用户重发=新密钥新会话从头传」的机制根源（**产品编排缺口，非引擎缺口**）。

### Q3 服务端——resume-state 端点已建成，但零消费方 + 一处状态门冲突 ⚠️

**POST /sessions/{id}/resume-state 语义**（server/internal/httpapi/sessions.go:562-664）：
- 请求体四键 `file_id/contiguous_offset/bitmap_ranges/verified_ok`（sessions.go:456-461，SRS :2136 逐字）；`bitmap_ranges` 上限 4096（MaxResumeBitmapRanges，sessions.go:81、:611）
- **receiver 专属**（sender/非当事方同 404 不泄露，sessions.go:591-594）
- 状态门 = **paused/transferring/connecting** 可报（sessions.go:617-619）；**仅 paused 迁移** paused→transferring 并清 pause_reason（sessions.go:626-627）
- 落库后经 Hub 向 sender 转发 `resume.state` 事件（五键载荷，sessions.go:642-648）
- **消费方现状：客户端零调用**。全仓 client 侧 grep `resume-state` 无任何 POST 调用点；仅 ws.ts 收 `resume.state` 事件做**纯提示条**（"state 不变，仅提示条"，client/src/lib/api/ws.ts:383-387 → store.ts resumeHint:138）。集成测试覆盖端点全语义（httpapi/candidates_integration_test.go:227-308 含 paused→transferring 迁移+转发+幂等再报；:412 sender 404；:443 pending 409）。

**paused 生命周期**：
- 产生：接收端 WS 离线钩子 `OnPeerOffline` → `PauseByPeerOffline` **仅 transferring→paused**（pause_reason='peer_offline'，session/service.go:324-329；router.go:180-202 接线并推 `transfer.paused` 给 sender）
- 恢复：paused→transferring 是**唯一出边**（state.go:69）；paused→connecting 不存在（R-Q7 裁定，state.go:60）
- 消亡：sweep 桶③ paused→abandoned，超 `AbandonedRetention = 7*24h`（state.go:47 注「C21 :91」；service.go:402-404）；abandoned 为终态（state.go:78-85）
- 另注：`reportPathBranch` 也承载 paused→transferring（FR-4.6e 触发点，service.go:222-241）

**各端点状态门盘点（paused 是否可用是续传关键）**：

| 端点 | 状态门 | paused 可用？ | 证据锚 |
|---|---|---|---|
| GET relay-offer | 非 pending 非终态全收 | **✅ 可用** | relayoffer_handler.go:50-52、:123-126 |
| POST resume-state | paused/transferring/connecting | ✅ 可用 | sessions.go:618-619 |
| POST path | connecting/transferring/paused（paused→transferring 迁移） | ✅ 可用 | service.go:222-241 |
| POST accept | 仅 pending（temp 密钥先烧） | ❌ | sessions.go:232-240 |
| POST reject | 仅 pending | ❌ | sessions.go:311 |
| POST files（元数据） | accepted/connecting/transferring | ❌（paused 不收） | sessions.go:403-408 |
| POST candidates | **仅 accepted/connecting** | ❌ | candidates.go:206-207 |
| POST completion | accepted/connecting/transferring/verifying | ❌（paused 不收） | service.go:181-184 |

**关键缺口排查结论：**
1. **paused 会话可以重新拿 relay-offer** ✅（relayoffer_handler.go:50-52；GET 幂等重铸同 sid 新 jti/exp，relayoffer_handler.go:111-112；sid 由 session_id 确定性派生——"重挂场景同 sid"，relayoffer/service.go:5、:103-126，故续传重取 offer 不换 punch tag）。
2. **⚠️ 硬缺口：candidates 状态门与续传重链冲突**。strict 直连七步流步②必报候选（strict_direct.rs:316 `report_candidates(...).await?`），而 candidates 门仅收 accepted/connecting（candidates.go:206-207），accepted→connecting 迁移也只发生在首次候选上报（candidates.go:242）。续传时会话已在 transferring（resume-state 迁移后）或 paused，**POST candidates 必 409，且 `report_candidates` 对任何非 2xx 直接 Err 上抛**（strict_direct.rs:595-600）→ 七步流步②即失败 → strict 重链必挂。状态机亦无 transferring→connecting 回边（state.go:68）。非 strict（纯中继）路径不经候选上报，不受影响。
3. **⚠️ Hub 无离线缓冲**（relayoffer_handler.go:66 注）：`resume.state`/`transfer.paused` 推送只达当前连接——sender 离线时收不到续传信号，需 GET 兜底或 presence 触发重取（现无此编排）。
4. resume-state 是**单文件粒度**（file_id 一个 + contiguous_offset 一条）：多文件会话的上报约定（逐文件多次 POST？聚合？）**未找到**任何规格或调用方定义。

### Q4 配对与密钥约束——续传不需要重新配对 ✅（但超期后需要）

- **临时密钥一次性消费**：accept 时 `ConsumeByKeyID` 条件 UPDATE 原子烧毁 used_at（sessions.go:239-240；keys/consume.go:83-99）；重花 → 409 KEY_ALREADY_USED（sessions.go:243-244）。服务端明示「接受端重试场景下发送端可重建会话、接收端不双花」的不对称裁定（sessions.go:256-258）——即今日重发模型 = 新 pair 新会话。
- **固定密钥+白名单**：pair 直建 accepted 直通（pair.go:263-269，FR-3.8），非白名单降 pending。**每次 pair 都 `NewID()` 新建 session_id**（session/state.go:93-99），不存在同 id 复用面。
- **session_id 复用形态（设计稿口径）**：FR-4.6e「『重发』复用同一会话与已确认位图，而非重建会话」（docs/AeroFold-需求规格与技术架构方案.md:254）→ **同一 server session_id 续传**，不是「新会话+位图迁移」。引擎层天然支持此形态：recv.db 目录与 send state.json/镜像目录都以 session_id 为键（store.rs:44-49；cache.rs:26-43），同 id 重入即恢复，**零迁移逻辑**。
- **续传路径的密钥面**：resume 态会话已存在，accept/pair 均无调用点 → **不需要密钥、不需要重新配对**；需要的只是重取 relay-offer（paused 可拿）+ 同 session_id 重跑 answer_start/send_start。但 **abandoned（7 天保留期尽，state.go:47）是终态** → 只能新 pair 新会话，此时临时密钥已消费、须新密钥/固定密钥重走配对。
- wire 层 session_id = 服务端 session_id：send_start 透传入 `run_send` 组 HELLO（send_engine.rs:493；session.rs:238-240），recv 侧按 HELLO.session_id 定位库（recv session.rs:83）。

### Q5 客户端命令面——签名几乎不用改，缺的是新命令与编排 🔶

**现有签名（续传可直接复用）**：
- `send_start(session_id, ticket, relay_urls, sid, rate_hint, file_paths, strict, stun_servers)`（commands.rs:783-808；invoke.ts SendStartArgs:186-201）
- `answer_start(session_id, ticket, relay_urls, sid, rate_hint, strict, stun_servers)`（commands.rs:829-852；invoke.ts AnswerStartArgs:332-347）
- 二者已含 session_id + ticket：**同 session_id + 新 ticket 重调即续传**（引擎 prior/reconcile 自动生效）；`answer_start` 的 `run_recv(conn, recv_root, Some(&hint), ...)` hint 校验在恢复态天然通过（recv_answer.rs:436-445）。防重入只挡运行中会话（recv_answer.rs:358-364）。

**需要新增的命令面（均不存在，改造面 = 新增而非重构）**：
1. `resume_state` POST 封装（现零调用方）；
2. 「待续收会话列表」枚举命令（数据源缺口见 Q1）；
3. 续传编排命令/前端流程：resume-state 上报 →（对端 signal）→ 重取 relay-offer（fetch_relay_offer 已有，commands.rs:536-558）→ 重跑 answer_start/send_start；
4. 发送端会话上下文持久化：`send_start` 的 `file_paths` 来自 UI 内存清单（store.ts senderStore），**重启后无源**；state.json 不落源路径（FileState 仅 name/size/blake3/source_size/source_mtime_ms，state.rs:25-34）→ 进程重启后的发送端续传拿不回文件路径（缺口，见 §3.4）。

**Bridge 状态机容忍度**：SendBridge/RecvBridge 按事件 reduce、`session-started` 随会话起清零防跨会话串扰（App.tsx:101、:260 附近注）；重跑同 session_id 会再发 session-started → 正常重置。接收侧进度预填自 store（recv session.rs:111-119）→ 恢复后 UI 进度直接显示已收量。UI 状态机已有 `"paused"` 相（store.ts:37-48）、SessionCard paused 展示「等待对端上线 · 进度保留」（SessionCard.tsx:199-210），**但无「继续」按钮、无待续收卡**。

### Q6 测试与验证现状——引擎级充分，产品级为零 ⚠️

**已有覆盖：**
- 引擎互喂中断-恢复：recv `scenario2_interop_resume_fills_only_missing`（recv_loop.rs:391）；send `scenario2_bitmap_intersection_sends_only_missing`（push_ack_loop.rs:401）、`scenario4_source_moved_resumes_from_mirror_cache`（push_ack_loop.rs:533）
- 引擎单测恢复面：`resume_state_bitmaps_from_store`（recv session.rs:833）、恢复幂等两分支（session.rs:1677、:1720）、位图洞形态（store.rs:461）
- 服务端 resume-state 集成测试（candidates_integration_test.go:227-308、:407-446）
- acceptance 绑定：ac-02-resume-5gb.py、ac-05-offline-resume.py 把上述引擎测试绑为验收探针（自注「engine-level」，真网维度转 runbooks）；另有 ac-06-crash-consistency.py、ac-12-process-restart.py

**缺口：**
- **无产品级（客户端命令→服务端→双端引擎）中断-恢复 e2e**：e2e.rs 只做 `open_cache → SessionState::load` 常规装配（examples/e2e.rs:784-792），无专门 interrupt→resume 场景
- resume-state 从客户端发起的链路（谁调、何时调、多文件约定）零测试零实现
- UI「继续」链路零测试

---

## §3 缺口清单（让收件箱「继续」按钮真工作需要做什么）

### 3.1 服务端（小，含 1 处必修）
| # | 缺口 | 处置 | 依据 |
|---|---|---|---|
| S1 | **candidates 状态门不收 transferring/paused → strict 重链必 409** | 二选一：① 门扩收 transferring/paused（幂等语义本就是"只读不迁移"，candidates.go:204 注）；② `report_candidates` 容忍 409 SESSION_STATE_CONFLICT（视为已上报） | candidates.go:206-207、:242；strict_direct.rs:316、:595-600；state.go:68 无回边 |
| S2 | Hub 无离线缓冲：resume.state/transfer.paused 推送只达在线连接 | 编排层兜底（GET 会话态轮询或 presence 上线重取），服务端可不改 | relayoffer_handler.go:66 |
| S3 | resume-state 单文件粒度、多文件上报约定未定义 | 定约定（逐文件 POST ×N，或扩聚合）——纯规格决策 | sessions.go:456-461 |

（relay-offer 状态门、paused→transferring 边、7 天 sweep 均**无需改动**——relayoffer_handler.go:50-52；state.go:69；service.go:402-404。files/completion 门不收 paused 影响小：续传不重报文件元数据，completion 在 resume 迁移到 transferring 后即可报。）

### 3.2 发送引擎（crates/aerofold-send）
| # | 缺口 | 处置 |
|---|---|---|
| E1 | 无（prior/diff/MirrorCache/ResumedFromState 全齐） | 零改动；仅当选择「持久化源路径进 state.json」才动 C-10 契约（见 C3） |

### 3.3 接收引擎（crates/aerofold-recv）
| # | 缺口 | 处置 |
|---|---|---|
| E2 | 无会话枚举入口（FR-5.10 待续收清单数据源） | 加 `list_sessions(root) -> [(session_id, 文件清单, 已收进度, 未完成态)]`（遍历 root 下 `<san>/recv.db` 逐个 open+load_meta_files——store.rs:115-144 已有读面，纯拼装） |
| E3 | 恢复/续传本体 | 零改动 |

### 3.4 命令面 / 编排（client/src-tauri + client/src）
| # | 缺口 | 处置 |
|---|---|---|
| C1 | resume-state 零调用 | 新命令 `resume_state(session_id, file_id, contiguous_offset, bitmap_ranges, verified_ok)`（REST 封装同 session_complete 判例，commands.rs:639-653 形态） |
| C2 | 待续收列表命令 | 新命令 `pending_recv_list`（消费 E2） |
| C3 | 发送端会话上下文（file_paths）重启即失 | 新增客户端侧「session_id → file_paths」持久化（app storage 小 JSON）；或扩 state.json 落源路径（动 C-10 契约，成本高，不推荐） |
| C4 | 续传触发编排 | 「继续」流程：读本地位图 → POST resume-state → 双端重取 relay-offer → 同 session_id 重跑 answer_start/send_start；自动档再挂 presence 上线事件（FR-6.15 自动/手动双模） |
| C5 | 发送端对 resume.state 的消费 | 现只做提示条（ws.ts:383-387）；自动档需在收 resume.state 后自触发 send_start |

### 3.5 UI（client/src）
| # | 缺口 | 处置 |
|---|---|---|
| U1 | 收件箱「待续收」卡（FR-5.10）：会话列表 + 已收进度 + 对端设备 + 「继续」按钮 | 新组件；数据源 C2；SessionCard paused 相已有展示基座（SessionCard.tsx:199-210） |
| U2 | 发送端「等待对端上线」态的续传入口 | paused 相已有（ws.ts:380-381），加「继续发送」按钮 + 自动续传开关（FR-6.15） |
| U3 | 7 天保留期/abandoned 的过期提示 | 纯展示 |

---

## §4 三档方案与工作量估算（估算为「推断」，依据随列）

### 档 A：最小可用（手动「继续」，纯中继路径）≈ 5-8 人日（推断）
**path =** 新增待续收列表（E2+C2）→ 待续收卡（U1）→「继续」按钮编排（C4 手动档）：receiver 侧读位图 POST resume-state（C1）→ sender 侧提示条/按钮手动触发 → 双端重取 relay-offer（已有命令）→ 同 session_id 重跑 answer_start/send_start（签名零改动）。

**改动面**：recv crate +~50 行枚举；client 命令 +2；UI 卡片 +编排函数；服务端零改动（走纯中继非 strict 路径，绕开 S1）。
**风险**：
- 双端都要在线且各自操作（sender 收不到推送时靠人肉/S2 兜底）；
- sender 进程重启后 file_paths 失踪（C3 未解）→ 只支持「中断后不重启 app」场景；
- strict 直连用户续传会撞 S1（A 档应将续传临时降级中继或置灰 strict）；
- 无产品级 e2e 兜底，靠引擎级测试（ac-02/ac-05）背书。

### 档 B：完整（自动续传 + strict 路径修复 + 双端任一侧触发）≈ 12-18 人日（推断）
**= A +** S1 修（candidates 门扩收 transferring/paused 或上报容 409，含服务端集成测试）+ C3 发送端会话上下文持久化 + C5 发送端 resume.state 自触发 + presence 上线自动续传（FR-6.15 默认开）+ S3 多文件上报约定落地 + 产品级中断-恢复 e2e（新场景：断链→paused→上线→自动续传→completed，双路径直连/中继各一）。
**改动面**：服务端 1 处门 + 测试；客户端编排/持久化/UI 开关；e2e 新场景。
**风险**：
- S1 两方案的取舍：扩状态门动的是安全面语义（候选上报准入），需过一遍「transferring 态报候选是否有副作用」（candidates.go:239-242 的 accepted→connecting 迁移在续传路径不可达，需幂等化）；
- 自动续传的竞态（双端同时自动触发重链）需防重入编排（现有运行表防重入只挡同 id 并发起跑，recv_answer.rs:358-364）；
- 直连续传要求 NAT 重打洞（SRS 流程 C「续传必须重新建链、路径可以不同」，方案.md:1627 附近），punch 失败的降级链已有但未经续传语境验证。

### 档 C：理想（B + 全生命周期产品化）≈ 20-28 人日（推断）
**= B +** 7 天保留期/abandoned 到期清理与过期 UX（U3 + abandoned 后引导重新配对）+ 崩溃一致性产品级验收（ac-06/ac-12 真网化）+ 路径切换续传验证（上次直连本次中继，SRS「续传与路径解耦」宣称的产品级实证）+ 断电窗口三断点的端到端演练 + resume-state 聚合协议化（若 S3 选聚合）+ 多设备/多会话并发待续收面。
**风险**：主要在验证面（真网矩阵 e2e 三网络档）而非实现面；工期弹性大。

---

## §5 推荐档与理由

**推荐档 B（完整档），A 先行作为第一个可交付切片。**

理由：
1. **引擎与服务端的地基是验收过的真实资产**（recv session.rs:833、send push_ack_loop.rs:533、服务端 candidates_integration_test.go:227-308、ac-02/ac-05 绑定），B 档的增量集中在编排层——这是本项目风险最低的改动形态；
2. **A 档单发有价值但撑不起 FR-4.6e/6.15**（自动续传、重发复用同会话），而 S1（strict 重链 409）不修则「续传=只能走中继」与产品「P2P 直连优先」定位冲突（方案.md v0.3 修订首行）；C3 不解则「重启后续传」（FR-5.9 进程重启语义、ac-12）不成立；
3. C 档的增量多为验证与生命周期 UX，可按 B 交付后的实际故障数据再排期，不阻塞「继续」按钮上线。

**动手前必须先裁定的三个设计点（不裁定则 B 档会在中途卡住）：**
1. S1 的修法（扩状态门 vs 上报容错）——牵动候选上报的准入语义；
2. S3 多文件 resume-state 上报约定（逐文件 / 聚合）；
3. 发送端 file_paths 持久化的载体（客户端 storage vs 扩 C-10 契约）。

---

## §6 裁定记录（2026-10-01，deep-probe 四裁定，用户确认）

| 设计点 | 裁定 | 关键依据（当日代码核查） |
|---|---|---|
| S1 candidates 门 | **扩门收 transferring/paused**（服务端白名单 +2 态 + 集成测试） | 「客户端容忍 409」方案经核验证伪：strict 重链用新 socket 生成全新候选，容忍 409 = 新候选从未上达，对端只拿得到中断前死地址（sweeper 仅四终态桶 Drop 候选缓存，sweeper.go:96-100），打洞必超时——假成功真打不通。扩门面安全：`accepted→connecting` 迁移有 `rec.State == StateAccepted` 守卫（candidates.go:241），新两态走 connecting 同款幂等路径，状态机零改动；候选 per-session 鉴权 + 24 条/方上限不变；先例 = resume-state 门已收 paused/transferring/connecting 三态（sessions.go:617-619） |
| S3 多文件上报 | **维持逐文件串行**（A 档 resume_state_core 判例延伸） | 会话文件上限 9（SRS），9 请求远在 IP 限流 200/30s 内；服务端零改动；聚合协议化留 C 档挂钩（§C 档「resume-state 聚合协议化」项保留） |
| C3 file_paths 载体 | **客户端 app storage 小 JSON**（session_id→file_paths+时间戳） | 落 app 配置目录（identity.json 同目录，覆盖安装保留已有实证）；终态清理镜像 ws.ts:390-394 既有逻辑；不选扩 state.json（动 C-10 wire 契约，成本高于收益） |
| 排期 | **LAN 直连验证批先行 → B 档程序；T6 并入 UC-03 同场手测** | LAN 同网段是 strict 打洞最易通场，先行给 B 档 strict 续传 e2e 腿建信心环境；T6 五步需双机 GUI 操作，与 UC-03 手测同一场坐席双清单 |

---

## 附：关键事实速查

| 事实 | 证据锚 |
|---|---|
| recv 恢复态判定 = HELLO 与 meta 三元组比对，全符即续传 | crates/aerofold-recv/src/session.rs:509-529 |
| .part open 不 truncate，恢复重开安全 | crates/aerofold-recv/src/partfile.rs:33-34 |
| send 跳过集权威 = 对端 BITMAP，prior acked 只计数 | crates/aerofold-send/src/session.rs:351-373 |
| send state.json 每 ACK 落盘；取消保留镜像/state | crates/aerofold-send/src/session.rs:661；client/src-tauri/src/send_engine.rs:294-296 |
| resume-state：receiver 专属，paused→transferring，转发 sender | server/internal/httpapi/sessions.go:562-664 |
| paused→transferring 唯一出边；7 天→abandoned | server/internal/session/state.go:69、:47 |
| relay-offer 状态门收 paused（非 pending 非终态） | server/internal/httpapi/relayoffer_handler.go:50-52 |
| **candidates 门仅 accepted/connecting，strict 重链 409 必挂** | server/internal/httpapi/candidates.go:206-207；client/src-tauri/src/strict_direct.rs:316、:595-600 |
| temp 密钥 accept 即烧毁；重发=新会话（现行） | server/internal/httpapi/sessions.go:239-240、:256-258 |
| 客户端零调用 resume-state | client/src grep 无果；ws.ts:383-387 仅提示条 |
| 引擎级中断-恢复测试已绿、产品级 e2e 缺 | crates/aerofold-recv/tests/recv_loop.rs:391；acceptance/ac-05-offline-resume.py |
| FR-4.6e「重发复用同一会话与已确认位图」 | docs/AeroFold-需求规格与技术架构方案.md:254 |
