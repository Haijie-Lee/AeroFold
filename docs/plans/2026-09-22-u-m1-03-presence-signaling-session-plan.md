# U-M1-03 在线状态、配对信令与会话状态机 — 实现计划（caliber ML）v2

> 单元：aerofold-m1 / U-M1-03。brief：`.campaign/program/U-M1-03-brief.md`。验收锚 AC-04（服务端 409 侧）。预算 100800s。
> v2 修订（2026-09-22）：双声部 ritual（A: plan-reviewer 16 项 / B: voice-b 13 项）合并裁定 22 项收编；R-Q7 撤销（SRS 图注误引证伪）；R-Q5 残留 5 处清理；ConsumeByKeyID 通路补齐。修订执行留痕：`.caliber/exec/2026-09-22-u-m1-03-presence-signaling-session-plan/process-log.md`
> 引擎：caliber:coding-forge（代码主导 + git）。执行者按本 plan 逐字执行；歧义即停（NEEDS_CONTEXT）。
> 过程日志：**启用**（`<ws>/process-log.md`；承接 U-M1-02 通宵执行形态，黑匣子价值高——声明启用）。
> plan-stem = `2026-09-22-u-m1-03-presence-signaling-session-plan`。
> 选材出处（**行号口径 = `docs/AeroFold-需求规格与技术架构方案.md`**，与 U-M1-02 plan 同口径；HTML 报告为同版生成物，引用一律以 md 行为准）：
> C23 口径（:93）、FR-4.6a–4.6e（:249-254）、NFR-3.4/3.5（:398-399）、FR-7.1–7.3（:301-303）、§5.3 流程 A/B（:1533-1601）、§5.4 会话状态机（:1631-1665；边表 :1635-1662、图注 :1665）、§6.1.1 固定密钥四条件与使用记录（:1673-1690）、§6.1.2 防爆破限流表（:1725-1731，全局限流 = :1729）、§6.1.3 会话票据（:1737）、§6.3 安全设计（:1833-1851）、§6.4 数据模型 sessions/transfer_events（:1894-1920、:1993-2000）、§6.5 API 契约摘要（:2004-2103；/pair 请求示例 :2042-2055、prepare 响应 :2059-2068、RECEIVER_OFFLINE 示例 :2074-2079、pending 示例 :2084-2091）、§6.6 WebSocket 事件（:2104-2138）、§6.7 技术栈（:2140-2160，在线状态 = :2153，HTTP 框架 = :2155）、§7.1 部署形态（:2168）、§8.3 验收项 4（:2325）、附录 A（:2433-2434、:2495、:2506、:2509、:2514、:2526）。
> 契约源：`.campaign/evidence/m0/u02-api-contract.md`（v1.0，规范源 R-CONTRACT-1）+ U-M1-02 plan REVISION v1.1。
> 实测版本（2026-09-22 承接 U-M1-02，go 1.27.1）：chi/v5 v5.3.2、jwt/v5 v5.3.1、pgx/v5 v5.11.0、goose/v3 v3.28.0、x/crypto v0.57.0。
> **新增依赖（本单元）**：`github.com/redis/go-redis/v9 v9.22.0`（编排者 pre-staging 2026-09-22；Task 1 起 direct）。
> **新增依赖（本单元第二项，R-Q5 裁定）**：`github.com/coder/websocket v1.8.15`（编排者 pre-staging 2026-09-22；Task 2 起 direct。SRS §6.7 :2155 指定 nhooyr.io/websocket——该库已归档，coder/websocket 为其维护续作、API 兼容）。
> learnings 命中：`2026-09-22-plan-dictated-text-propagation.md` 规则 A/B/C/D/E/F/G/H 全应用（逐字串独立核查；负向断言；FAIL 分诊协议；commit 时点操作化；禁用绝对行号导航；数值链双向哨兵）。
> **裁定输入落账（编排者 R1–R5，逐条在本 plan 有对应节）**：R1 Redis 引入 → §7 Redis 数据面 + Task 1/3；R2 Argon2 信号量 → Task 1（在 /pair 之前）；R3 consume temp 门 → §4 契约矩阵 + Task 5（SRS 明确定义，已写死）；R4 challenge-401 Record 复议 → §12 开放问题 Q3（默认路径已写死，任务不阻塞）；R5 WS 鉴权 → §4 + Task 3（契约/SRS 双侧明示「首帧设备签名」，非静默）。

## §1 对齐快照节

**目标重推**：在 U-M1-02 骨架上交付「在线状态 + 配对信令 + 会话状态机」三段：
① **Redis presence**（`af:presence:{device_id}` TTL 键，心跳 15 s / 判定 ≤45 s = C23 口径「15 s × 连续 3 次丢失」，判定实现 = 每连接定时器而非轮询，见 Review Focus 1）；
② **WS 端点 `GET /api/v1/ws`**（契约 §4.1：首帧设备签名鉴权、失败 close 4401；信封 `{type,seq,ts,payload}`；出站 7 事件 / 入站 1 事件，全部逐字 SRS §6.6 子集）；
③ **配对与会话状态机**：`POST /pair/prepare`（不下发凭证、不消耗密钥）+ `POST /pair`（**FR-4.6c 二次在线校验 → `409 RECEIVER_OFFLINE`**，服务端 409 侧 = AC-04）+ `GET /devices/{id}/presence` + `/sessions/{id}`（GET/accept/reject）+ `sessions`/`transfer_events` 表 + 13 状态 23 边状态机（SRS §5.4 逐字，含 `connecting`）。
同时兑现 U-M1-02 三条挂起项：① Redis 引入、⑤ FR-3.9 消费门控（接收端暂停接收 → `/pair` 拒绝路径）、⑥ receiver 维限流（10/60s）接线；并兑现 ⑧ allowlist `last_delivered_at`。

**道层条款**：
- 价值排序：**AC-04 可实录（45 s 判定精确 + 409 必拒）> 契约逐字合规（事件名/状态名/码值零自造）> 门证据可复现 > 实现节俭**。
- 不可妥协项（本单元 F1–F5）：
  - **F1 45 s 精确性**：判定阈值 = `PresenceTTL`（常量表唯一出处），实现为「每次入站帧重置的每连接定时器」——**禁用轮询式判定**（轮询粒度会把端到端压到 48 s 预算之外，§8.3 条目 4 :2325）。
  - **F2 二次校验时点**：`/pair` 的在线校验必须发生在**会话创建之前**（:2022、:1583「二次在线校验」；NFR-3.5「误放行率为 0」:399）；离线 → 409 + 不落任何会话行。
  - **F3 temp 密钥消耗时点**：`/pair` 只做定态校验（`VerifyPlaintext`），**消耗发生在 `POST /sessions/{id}/accept`**（流程 B :1588-1589「标记临时密钥已使用，session → accepted」）；fixed 密钥**永不消耗**（§6.1.1 :1681、:1683「长期有效」+「记录最近 N 次使用」⇒ 多次可用）。
  - **F4 状态机零自造**：状态名与迁移边逐字 SRS §5.4（边表 :1635-1662 共 28 行 = 23 条转移 + 5 行终态注记（终态不计边）），非法边一律 `SESSION_STATE_CONFLICT`/409；**不得新增 SRS 之外的边或状态**。
  - **F5 依赖面最小**：代码零新增外部依赖，例外仅两项 = `github.com/redis/go-redis/v9`（R1）+ `github.com/coder/websocket`（编排 R-CONTRACT-3；WS 帧级协议由库承担，`internal/ws` 只做薄适配，见 Q5）。

**开放决策点 + 方案选定记录（本 plan 起草期裁定；全部附默认路径，任务块不阻塞）**：
- **R-ID-FORM**：会话 id 形态 = `sess_` + 22 字符 base64url 随机（与 U-M1-02 的 `dev_`/`key_` 同构）。SRS §6.4 用 `UUID`（:1894-1896），冲突以本仓既有 TEXT 口径为准（U-M1-02 已整体落 TEXT + 前缀形态并过 CI/终审）。
- **R-PRESENCE-STORE**：presence = **Redis TTL 键**（非 sorted set）。理由：TTL 语义天然映射「连续 3 窗口丢失」（C23 :93）；判定 = `EXISTS`/`GET` 单命令 O(1)；sorted set 的价值在「按分数范围列举在线集合」（FR-7.3 看板 P2），非本单元，触发器 = 看板落地。
- **R-SIGNAL-BUS**：pairing 信令 = **进程内 Hub 逐连接写**（非 Redis Pub/Sub）。理由：SRS §7.1 初期形态为**单实例**（:2168）；Pub/Sub 会引入自订阅重复投递与订阅生命周期复杂度，收益（水平扩展）属 M5。挂起：跨实例信令通道（Q1）。
- **R-SESSION-STORE**：会话状态**只存 PG `sessions`**（FR-7.1 :301「服务端记录会话生命周期」），Redis 不双写会话状态（避免双写不一致）。
- **R-PRESENCE-SUB**：presence 推送订阅 = **进程内订阅表**，订阅建立点 = `/pair/prepare` 与 `/pair` 成功解析出目标接收端时（watcher = Bearer 主体），订阅随 watcher 的 WS 连接关闭而清除。**不新增 WS 事件名**（订阅走既有 REST 调用，满足「事件名逐字」硬约束）。
- **R-PAIR-KEYSCOPE**：`/pair`、`/pair/prepare` 的键解析 = **按 key prefix 全局扫描**（`WHERE prefix = $1` + 逐候选 Argon2 校验），不按请求体 `device_id` 作用域。理由：SRS :2053 的 `device_id` 字段语义（发送端自报 vs 接收端 id）在 SRS/契约双侧均未定义，全局扫描使两种客户端解读行为一致（零 403 误杀）；该字段仅作审计留痕，不参与任何拒绝判定（Q8）。
- **R-WS-AUTH**：WS 鉴权 = **首帧设备签名**（挑战-响应），逐字契约 §4.1「首帧设备签名（挑战-响应），失败关闭 4401」+ SRS §6.6 :2106「首帧发送设备签名完成鉴权」。**不复用 device_token JWT 作 WS 凭证**（契约 R-CONTRACT-1 优先）。首帧载荷 = 与 `POST /devices/auth/token` 请求体同形三字段（U-M1-02 契约矩阵逐字），nonce 由既有 `POST /devices/auth/challenge` 取得（单次消耗）。
- **R-WS-NOACK**：鉴权成功后**不发送专用回执帧**（避免自造事件名）。客户端成功判据 = 连接在鉴权窗口后仍保持打开且能收到后续事件；失败判据 = close 4401。回执帧列为 REVISION v1.2 提案 A2（Q6）。
- **R-WS-CLOSE**：心跳超时关连接用 **1001（going away，RFC 6455 标准码）**；鉴权失败用 **4401**（契约 §1 已登记）。**不新增自定义 close code**（1001 属 RFC 标准码，非业务码；登记 REVISION v1.2 注记 A1）。
- **R-ORIGIN**：**不做 Origin 白名单校验**（鉴权基于设备签名，无环境凭证，Origin 不构成安全边界；校验会误杀 Tauri/浏览器多形态客户端）。Q11 列裁定项。
- **R-PAIR-STATUS-404**：`GET /devices/{id}/presence` 对未知 device_id 返回 200 + `online:false` + `last_seen_at:null`（不泄露存在性；契约 §3.2 响应形状逐字，`last_seen_at` 可空）。
- **R-RECEIVER-LIMIT**：receiver 维限流（10/60s，契约 §2.3 :69 / SRS :1729）接线点 = `/pair/prepare` 与 `/pair` **两处**（均为密钥校验尝试）；Check 顺序 = IP 维 → prefix 廉价扫描（取候选 `device_id` 集）→ receiver 维逐候选 Check → Argon2 校验 → 业务校验 → Record（落命中的 receiver `device_id`）。理由：Check 需要 receiver 主体，而主体只能由廉价 prefix 扫描获得；顺序保证被限流的请求不消耗 Argon2 CPU。

**挂起项（带触发器）**：
- ⑨ 跨实例信令通道（Redis Pub/Sub 或 NATS）→ 触发器 = SRS §7.1 扩展形态（水平扩展）落地。
- ⑩ `files` 表与 `/sessions/{id}/files`、`/sessions/{id}/candidates|path`、`connect.*`/`path.*` 事件与 `connecting`/`transferring` 的**进入触发点** → U-M1-04（单元边界逐字对齐 m1-draft）。
- ⑪ 客户端驱动的暂停（`transferring → paused` 的「用户暂停 / 网络中断」两触发器）→ 契约 v1.0 无对应 REST/WS 入口（**契约缺口**，Q9）→ 触发器 = M2 发送端暂停 UI 落地时补 REVISION。
- ⑫ 白名单条目的 `设备名 / 平台`（FR-3.11 :236）→ 触发器 = M2 白名单管理 UI 落地。
- ⑬ presence 指标（在线设备数 gauge，FR-7.3 看板）→ 触发器 = 看板/压测单元。
- ⑭ `transfer_events.file_id` 的外键约束 → 触发器 = U-M1-04 建 `files` 表后由 0003 迁移补 FK。
- ⑮ prefix 全局扫描的候选行数上界（Argon2 放大面）→ 触发器 = 压测单元（Q12）。
- ⑯ Hub 订阅表对「REST-only watcher」（仅经 /pair/prepare//pair Subscribe、从未持 WS 连接）无回收路径，长期运行单调增长（终审 Minor；M1 <500 设备可忽略；生命周期口径系 R-PRESENCE-SUB 逐字属 plan 级缺口）→ 触发器 = 水平扩展落地/压测单元（可与挂起⑨合并处置）。

**前提清单**：① 单实例部署（SRS §7.1 初期形态）；② PG 时间一律 UTC，Redis 值一律 RFC3339Nano UTC；③ 本机 Windows 无 Docker——本地只跑无 tag 单测，集成测试（需 PG+Redis）在 CI 与 ecs-prod；④ `AEROFOLD_*` 与 `DATABASE_URL` 装配语义沿用 U-M1-02（本单元新增 `REDIS_ADDR`/`REDIS_PASSWORD`）；⑤ 客户端在 M1 阶段不存在——所有「客户端上报」类触发点（connect/transfer/resume）由 curl 或 `cmd/wsprobe` 扮演。

## §2 Global Constraints

1. **R-CONTRACT-1（准绳）**：契约 v1.0 + REVISION v1.1 + 本 plan REVISION v1.2（编排裁定后）为唯一接口准绳。错误码字面值**只取**契约 :44-61 表 16 码 + v1.1 已登记的 `KEY_SLOT_LIMIT_REACHED`。**本单元零新码**（`RECEIVER_OFFLINE` 已在 :46；`SESSION_STATE_CONFLICT` :53；`SESSION_NOT_FOUND` :52；`CONFIRM_TIMEOUT` :51；`KEY_ALREADY_USED` :49；`KEY_EXPIRED` :48；`KEY_INVALID` :47）。禁造任何码字面值（U-M1-01 F4 先例）。
2. **R-CONTRACT-2（逐字面）**：WS 事件名、会话状态名、错误码值一律逐字 SRS/契约——**出站 7 事件**（`device.presence`/`pair.request`/`pair.accepted`/`pair.rejected`/`pair.timeout`/`transfer.incoming`/`transfer.paused`）、**入站 1 事件**（`device.online`）、**13 状态**、**23 边**、close code（4401/1001）。禁造事件名、禁造状态、禁造边。
3. **R-CONTRACT-3（依赖面，R-Q5 裁定修订）**：**新增外部依赖仅两项 = `github.com/redis/go-redis/v9`（R1）+ `github.com/coder/websocket`（SRS §6.7 :2155 指定 nhooyr.io/websocket 的维护续作，API 兼容；编排裁定放行）**。`internal/ws` 在 coder/websocket 之上做薄适配（Conn 语义 + 读限 + close code 映射），协议帧级正确性由库承担、语义面由适配测试钉死。除此之外零新增依赖。
4. **R-CONTRACT-4（数值唯一出处）**：`15 / 45 / 120 / 30min / 7d / 9 / 500 / 4 / 10s` 等数值只在 §5 常量表出现一次，其余章节与代码一律引用常量名；45 与 15 的**双向哨兵**（规则 H）见 Review Focus 1；**豁免**：测试断言/期望值中的字面数值不在此限（断言即文档）。
5. **R-CONTRACT-5（时间与时钟）**：PG 列一律 `timestamptz`；写入时间一律 UTC。**所有定时判定（45 s 离线、120 s 确认超时、30 min 空闲、7 d 弃置）必须经注入时钟**（`ws.Clock`）——集成测试**零 sleep**（fakeClock 手动推进）；唯一允许的真实等待 = Task 7 门证据的 45 s 实测一次。
6. **R-CONTRACT-6（TDD 与提交）**：每任务先写红测试再实现；**每任务验证通过后立即 commit 再进下一任务**（规则 F：commit 时点操作化）；集成测试文件一律 `//go:build integration` 且置于对应包。
7. **R-CONTRACT-7（继承 U-M1-02 边界）**：私钥不出客户端；服务端零存储（无文件字节落盘）；日志/审计/WS 载荷不落密钥明文与 device_token（仅 prefix）；F6 每请求校验 `devices.revoked_at` 由既有中间件承担。
8. **R-CONTRACT-8（包位）**：新增包全部挂 `server/internal/`（`redisc`/`presence`/`session`/`ws`）+ `server/cmd/wsprobe`（门证据实测工具，非生产路径，随 `go build ./...` 构建）。
9. **R-CONTRACT-9（零冲突）**：U-M1-02 既有签名**只增不改**（新增方法/新文件）；既有测试与 CI 三 job 必须持续全绿；`keys.Hasher` 内部加信号量后，`internal/keys` 既有向量测试必须逐字不变通过。

> **执行期裁定（2026-09-22，编排者，U-M1-03 plan v1 裁定，效力等同绑定约束）**
> - **R-Q5（推翻起草默认）**：WS 依赖放行——采纳 `github.com/coder/websocket`（SRS §6.7 :2155 指定 nhooyr.io/websocket 的意图 = 成熟 WS 库而非自实现协议；nhooyr.io 已归档，coder/websocket 为其维护续作、API 兼容）。R-CONTRACT-3 已按此修订；Task 2 重定义为「库接入 + 语义适配测试」（帧级协议测试移交库，语义面保留）。错了的代价 = 若需零依赖回退自实现（internal/ws 接口已隔离，零涟漪）。
> - **R-Q2（挂起⑤⑥了结）**：SRS §6.1.1 :1681、:1683 固定密钥「长期有效 + 记录最近 N 次使用」⇒ 多次可用；仅 temp 标「单次有效」——**fixed 永不消耗**已按 SRS 写死（/pair 与 accept 对 fixed 仅 VerifyPlaintext；temp 仅 accept 消耗）。
> - **R-Q7（撤销原裁定）**：原『宽容边集』裁定前提被声部 A 证伪——SRS 图注 :1665 无『恢复时需重新经过 connecting』句（grep 实证零命中，起草者误引）。边集 = SRS 边表 :1635-1662 的 **23 条转移逐字**（终态行不计边、Can 恒 false）；`paused → connecting` 边不存在。
> - **R-Q1/R-Q3/R-Q4/R-Q6/R-Q8/R-Q9/R-Q10/R-Q11/R-Q12**：全部采纳起草默认——进程内 Hub（触发器=水平扩展挂起⑨）；challenge-401 不收紧（IP 维已全计数）；WS 仅设备签名（首帧）；无鉴权成功回执帧；`/pair` 的 device_id 不参与判定（M1 收口物理回写）；客户端暂停缺口登记（触发器=M2 暂停 UI，挂起⑪）；`last_seen_at` 置信封 `details`；WS Origin 不校验（设备签名鉴权）；prefix 4 字符上界接受（触发器=压测挂起⑮，逃逸 4→6 字符）。
> - **R-REV12**：REVISION v1.2 提案 **A1-A9 全部放行**（内容 = 各行默认路径；A2 鉴权成功回执帧明确**不实现**；A9 = 编排更正注记，会话边集按 SRS 边表 23 条转移逐字）。物理回写 M1 收口。
> - **终审（fresh agent，agent_a9207a11）**：✅ Approved；0 Critical/Important + 2 Minor——C2 常量落位已按 §5 名上移 internal/ws（本 commit）；Hub 订阅 REST-only 回收登记挂起⑯。7 条 deferred minors 全部 accept-defer（1 stderr 噪声 / 2 REDIS_ADDR 双值实为 main+compose 分工正确 / 3 SetReadDeadline 注释 / 4 Create 空 keyID 无触发路径 / 5 recordSuccess 先于 Create 系 plan 字面序 / 6 A7 复合索引随压测 / 7 wsOpTimeout 注入化随 flake 观测）；4 微偏差全部核对一致。
> - **R4 复议结论（Q3）**：challenge 401 维持不 Record（IP 维已全计数）；`/pair` 失败路径 Record 属端点自身语义（见 Task 5 校验序失败出口），两者不冲突。

## §3 Review Focus（≤5，本单元最易错面）

1. **45 s 判定口径与数值链**（最易错）：
   - 判据 = `now - lastInbound >= PresenceTTL`，`PresenceTTL = HeartbeatInterval × MissedHeartbeatWindows = 15 s × 3 = 45 s`（C23 :93 逐字「15 s 心跳 × 连续 3 次丢失 = 45 s 上限」）。
   - **实现 = 每连接 `Clock.AfterFunc(PresenceTTL, ...)`，每次入站帧 `Stopper.Stop()` + 重建**；判定触发时刻 = 最后入站 + 45 s（调度抖动 ≪ 1 s）。**禁用 ticker 轮询判定**：15 s 粒度 → 判定 ≤60 s，端到端 >48 s，直接违反 §8.3 条目 4（:2325「48 s 内变灰 = 45 s 判定 + ≤3 s UI」）。
   - 双向哨兵（规则 H）：`go test ./internal/presence/` 须同时断言 `PresenceTTL == 45*time.Second` 与 `HeartbeatInterval == 15*time.Second`（防「统一成 45 s 心跳」类反向改动）。
   - Redis 键 TTL 与定时器同源同值（`Touch` 每次 SET 且 TTL = `PresenceTTL`）；`/pair` 的二次校验读 Redis `EXISTS`（跨路径一致）。
2. **WS 逐字面**：出站 7 / 入站 1 事件名逐字；信封字段逐字 `{type,seq,ts,payload}`（契约 §4.1 :174）；close 4401（契约 :26）/1001（R-WS-CLOSE）。负向断言：**响应体不得出现任何自造事件名**（测试用白名单枚举：收到的每个 `type` 必须 ∈ 7 事件集合）。
3. **二次校验时点与 409 形状**：`/pair` 在**创建会话之前**校验在线；离线 → 409 `RECEIVER_OFFLINE` + `details.last_seen_at`，**且 `sessions` 表零新行**（成对断言：409 响应 + `SELECT count(*)` 不变）。temp 密钥消耗必须在 `accept`（F3），`/pair` 后 `used_at IS NULL` 仍成立（成对断言）。
4. **状态机边集与并发**：13 状态 × 23 边表驱动全覆盖（每条 SRS 边一条用例 + 至少 6 条非法边拒绝用例）；`Transition` 走 `WHERE session_id=$1 AND state=$from` 条件 UPDATE（0 行 → `SESSION_STATE_CONFLICT`），并发双迁移恰一成功（`-race`）；`KEY_ALREADY_USED` 的 accept 失败**不得改会话状态**（pending 保持，无 SRS 边可走）。
5. **Argon2 信号量接线顺序**（终审强制触发器）：`MaxConcurrentVerify=4` 必须在 Task 1 落地且接线于 `Hasher.derive`（`Hash`/`Verify` 共用唯一路径）；**在 Task 5 的 `/pair` 消费路径之前**（Task 序号即证据）；白盒测试断言「占满 4 槽后第 5 个 derive 不进入临界区」（钩子 + 无 sleep）。

## §4 契约矩阵

### REVISION v1.2 提案（本单元新增；**提案单独列，编排裁定后才算数**；默认路径已在各任务写死）

| 编号 | 类型 | 提案内容 | 默认路径（不裁定即可执行） |
|---|---|---|---|
| A1 | WS 注记 | 心跳超时关闭连接用 close code `1001`（RFC 6455 going away）；握手失败用 HTTP `426 Upgrade Required` + `Sec-WebSocket-Version: 13`（RFC 6455 §4.2.2）。二者均非契约错误码 | 按默认路径实现 |
| A2 | WS 帧（可选） | 鉴权成功回执帧（避免客户端「保持打开」猜测）。**R-Q6 裁定不实现** | **不实现**；客户端以「连接未被 4401 关闭」为成功判据 |
| A3 | WS 字段 | 补发请求的承载位：仅鉴权首帧可选字段 `last_seq`（数值，缺省 0） | 按默认路径实现（仅首帧字段） |
| A4 | WS 载荷形状 | `pair.request`/`pair.accepted`/`pair.rejected`/`pair.timeout`/`transfer.incoming` 的具体 JSON 形状（SRS 仅给散文描述）→ 见下表「出站事件逐字表」 | 按本表形状实现 |
| A5 | REST 响应形状 | `GET /sessions/{id}` 响应 schema（契约 §3.6 未给）→ 见端点表增量 | 按本表形状实现 |
| A6 | DDL 增量 | `sessions.pause_reason TEXT`（SRS §6.4 未列；FR-4.6d 要求 `paused(peer_offline)` 可查询）；`transfer_events.type='session.state'` + `payload={from,to,reason}` 约定 | 按默认路径实现 |
| A7 | REST 字段 | `GET /allowlist` 条目新增 `last_delivered_at`（挂起⑧ 兑现；MINOR 兼容增量） | 按默认路径实现 |
| A8 | 语义注记 | ① `RECEIVER_OFFLINE` 的 `last_seen_at` 置于信封 `details` 内（SRS :2074-2079 示例置于顶层；契约 §2.1 信封优先，R-CONTRACT-1）；② `KEY_INVALID` 语义扩为「密钥错误 / 已吊销 / **接收端暂停接收**（FR-3.9）」；③ `POST /pair` 固定密钥直通响应仅 `{session_id}`（逐字契约 §3.5），pending 响应逐字含 `state/expires_at/confirm_timeout_seconds`；④ **`pair.accepted` 的候选数组键名取契约的 `candidates`**（SRS 流程 A/B :1549/:1590 写作 `receiver_candidates`，契约 §4.2 :185 为 `candidates`——R-CONTRACT-1 契约优先）；⑤ `CONFIRM_TIMEOUT`/409 本期**无 HTTP 出口**（确认超时经 WS `pair.timeout` 表达；超时后客户端 `GET /sessions/{id}` 见 `state="expired"`），保留码表条目不动 | 按默认路径实现 |
| A9 | 语义注记 | 会话状态机边集 = SRS §5.4 边表 23 条转移逐字；图注恢复路径表述以边表为准（编排更正起草误引） | 按边表 23 条实现 |

### 请求体（逐字字段名 + 编码；A1 纪律沿用 U-M1-02）

| 端点 | 请求体（JSON，字段逐字） |
|---|---|
| `POST /api/v1/pair/prepare` | `{key: string}`（canonical Crockford，可含连字符与大小写变体，服务端 `Canonicalize` 归一） |
| `POST /api/v1/pair` | `{key: string, device_id: string, files: [{rel_path: string, size: int, hash: string}], path_preference?: [string], strict_direct?: bool, ipv6_enabled?: bool, health_check_profile?: string}`（SRS :2042-2055 逐字；`device_id`（:2045）仅审计留痕，不参与判定 —— R-PAIR-KEYSCOPE） |
| `POST /api/v1/sessions/{id}/accept` | 无 body |
| `POST /api/v1/sessions/{id}/reject` | `{reason: string}`（契约 §3.6 :130；非空、≤256 字符） |
| WS 首帧（非事件） | `{device_id: string, nonce: string, signature: base64std(64B)}` + 可选 `last_seq: uint64`（A3） |

`/pair` 的 `files[]` 校验：`1 ≤ len(files) ≤ MaxBatchFiles(9)`（FR-4.3 :246 + 附录 A :2495）、`rel_path` 非空且 ≤1024 字符、`size > 0`；越界 → `VALIDATION_FAILED`/400 + `details.fields`。`total_bytes` = `sum(size)`。

### HTTP 端点 × 方法 × 鉴权 × 响应（本单元增量）

| 端点 | 方法 | 鉴权 | 成功响应 | 错误（码/HTTP） |
|---|---|---|---|---|
| `/api/v1/ws` | GET | **首帧设备签名**（升级后鉴权；失败 close 4401） | `101 Switching Protocols` | 非 GET → 405（纯状态码）；握手头不合法 → 400（纯状态码）；`Sec-WebSocket-Version != 13` → 426 + `Sec-WebSocket-Version: 13`；鉴权失败/超时 → close 4401 |
| `/api/v1/devices/{id}/presence` | GET | Bearer | 200 `{"device_id","online","last_seen_at"}`（`last_seen_at` 可空，RFC3339 UTC） | `DEVICE_AUTH_FAILED`/401；`RATE_LIMITED`/429（IP 维） |
| `/api/v1/pair/prepare` | POST | Bearer | 200 `{"receiver":{"device_id","name","platform"},"online","last_seen_at","key_type","need_confirm","allowed"}`（SRS :2059-2068 逐字） | `KEY_INVALID`/403；`KEY_EXPIRED`/403；`KEY_ALREADY_USED`/409；`VALIDATION_FAILED`/400；`RATE_LIMITED`/429 |
| `/api/v1/pair` | POST | Bearer | fixed+白名单+在线 → 200 `{"session_id"}`（逐字契约 §3.5）；temp 或 fixed 降级 → 200 `{"session_id","state":"pending","expires_at","confirm_timeout_seconds":120}`（SRS :2084-2091 逐字） | `RECEIVER_OFFLINE`/409（+`details.last_seen_at`）；`KEY_INVALID`/403；`KEY_EXPIRED`/403；`KEY_ALREADY_USED`/409；`VALIDATION_FAILED`/400；`RATE_LIMITED`/429 |
| `/api/v1/sessions/{id}` | GET | Bearer（须为 sender 或 receiver） | 200 `{"session_id","state","key_type","total_bytes","transferred_bytes","pause_reason","reject_reason","created_at","accepted_at","ended_at"}`（A5） | `SESSION_NOT_FOUND`/404（含非当事方——不泄露存在性）；`DEVICE_AUTH_FAILED`/401 |
| `/api/v1/sessions/{id}/accept` | POST | Bearer（须为 receiver） | 200 `{}` | `SESSION_NOT_FOUND`/404；`SESSION_STATE_CONFLICT`/409（非 pending）；`KEY_ALREADY_USED`/409（temp 消耗败者，会话状态不变）；`DEVICE_AUTH_FAILED`/401 |
| `/api/v1/sessions/{id}/reject` | POST | Bearer（须为 receiver） | 200 `{}` | `SESSION_NOT_FOUND`/404；`SESSION_STATE_CONFLICT`/409；`VALIDATION_FAILED`/400；`DEVICE_AUTH_FAILED`/401 |

`RATE_LIMITED` 响应 `details.retry_after_seconds`（int 秒，沿用 `writeRateLimited`）。错误响应一律 `writeError` 信封（契约 §2.1）。

### 出站 WS 事件逐字表（A4；方向记号 C=云端 / S=发送端 / R=接收端）

| 事件（逐字） | 方向 | payload（逐字键名） | 触发点 |
|---|---|---|---|
| `device.presence` | C→S | `{"device_id","online","last_seen_at"}`（SRS :2111 逐字） | 目标设备上线/离线，推给订阅者（R-PRESENCE-SUB） |
| `pair.request` | C→R | `{"session_id","sender":{"device_id","name","platform"},"ip","files":[{"rel_path","size","hash"}],"total_bytes"}`（SRS :2112「发送方设备名、IP、文件清单、总大小」） | `/pair` 落库后（temp 或 fixed 降级） |
| `pair.accepted` | C→S | `{"session_id","candidates":[]}`（SRS :1590/:2113；`candidates` 恒存在为空数组，**由 U-M1-04 填充**） | `POST /sessions/{id}/accept` 成功 |
| `pair.rejected` | C→S | `{"session_id","reason"}`（SRS :2114） | `POST /sessions/{id}/reject` 成功 |
| `pair.timeout` | C→S/R | `{"session_id"}`（SRS :2115「确认超时」） | sweeper：`pending` 超 `ConfirmTimeout` → `expired` |
| `transfer.incoming` | C→R | `{"session_id","sender":{"device_id","name"},"files":[{"rel_path","size"}],"total_bytes"}`（SRS :2133「固定密钥免确认投递通知（仅提示，无需操作）」） | `/pair` fixed+白名单+在线直通 |
| `transfer.paused` | 双向 | `{"session_id","reason":"peer_offline"}`（契约 §4.2 :207 的 `reason` 枚举逐字，本单元只产 `peer_offline`） | 接收端离线 → 其 `transferring` 会话转 `paused`（FR-4.6d :253） |

### 入站 WS 事件（本单元处理 1 个）

| 事件（逐字） | 方向 | 处理 | 未处理者 |
|---|---|---|---|
| `device.online` | S/R→C | 刷新该连接 presence（等价 `Touch`）；**payload 不参与判定**（接受任意 JSON） | 其余 30 个事件类型（SRS §6.6 全 31）：读 `type` → debug 日志 → **忽略且不关连接**（契约 §0 :14 健壮性原则） |

## §5 常量表（单一出处）

| 常量 | 值 | 出处 |
|---|---|---|
| `presence.HeartbeatInterval` | `15 * time.Second` | SRS §6.6 :2106 + 附录 A `heartbeat_interval = 15`（:2433）与 `presence_heartbeat_seconds = 15`（:2526） |
| `presence.MissedHeartbeatWindows` | `3` | C23 :93「15 s 心跳 × 连续 3 次丢失」 |
| `presence.PresenceTTL` | `HeartbeatInterval * MissedHeartbeatWindows`（= 45 s） | C23 :93 + NFR-3.4 :398 + §6.7 :2153 |
| `presence.PresencePollInterval` | `5 * time.Second` | 附录 A `presence_poll_interval = 5`（:2434）；**客户端侧，服务端不消费**（登记防口径漂移） |
| `ws.AuthTimeout` | `10 * time.Second` | 本 plan 裁定（SRS/契约静默：首帧鉴权窗口） |
| `ws.OutboundBuffer` | `500` | 契约 §4.1 :174 补发窗（【假设·验证=待】，本单元回验） |
| `ws.MaxMessageBytes` | `1 << 20`（1 MiB） | 本 plan 裁定（SRS 静默；入站消息上限，超出 close 1009） |
| `ws.CloseAuthFailed` / `ws.CloseHeartbeatTimeout` | `4401` / `1001` | 契约 §1 :26（4401 逐字）/ RFC 6455 going away（A1） |
| `ws.CloseInternalError` | `1011` | RFC 6455 internal error（C2 裁定入账：鉴权成功后基础设施失败路径） |
| `ws.OpTimeout` | `5 * time.Second` | C2 裁定入账：内部 I/O 操作超时（与 coder/websocket Close 内部 5s 同口径；redisc.New Ping 5s 先例） |
| `session.ConfirmTimeout` | `120 * time.Second` | 附录 A `confirm_timeout_seconds = 120`（:2506）+ SRS 响应示例 :2089 |
| `session.IdleTimeout` | `30 * time.Minute` | 附录 A `session_idle_timeout_minutes = 30`（:2514）；对应 `transferring → expired`（:1657「空闲超时」） |
| `session.AbandonedRetention` | `7 * 24 * time.Hour` | C21 :91 + 附录 A `abandoned_retention_days = 7`（:2509） |
| `session.SweepInterval` | `15 * time.Second` | 本 plan 裁定（与 `HeartbeatInterval` 同值但**语义独立**：sweeper 粒度 vs 心跳周期；数值唯一出处 = 本表） |
| `keys.MaxConcurrentVerify` | `4` | U-M1-02 plan 风险登记终审强制触发器（本单元兑现，编排 R2） |
| `keys.FixedKeyPrefixChars` | `4` | U-M1-02 plan Task 5 步骤①（`prefix` = canonical 前 4 字符，键解析索引列）；= 既有 `keys/service.go` `prefixChars(4)` 的导出别名（单一出处不双写） |
| `presence.PresenceKeyPrefix` | `"af:presence:"` | 本 plan 裁定（SRS 静默；Redis 键命名） |
| `session.IDPrefix` | `"sess_"` | 本 plan 裁定（R-ID-FORM，与 `dev_`/`key_` 同构） |
| `httpapi.MaxBatchFiles` | `9` | FR-4.3 :246 + 附录 A `max_batch_files = 9`（:2495） |
| `ratelimit.ReceiverLimit` | `10`/60 s | 契约 §2.3 :69 + SRS :1729（U-M1-02 已落常量，本单元**接线**） |
| `ratelimit.IPLimit` | `20`/60 s | 契约 §2.3 :68（既有） |
| `ratelimit.DeviceFailLimit` / `Lock` | `5`/60 s → 锁 `900 s` | 契约 §2.3 :67（既有） |

## §6 内部包签名（合法 Go；各任务 Interfaces 与此逐字一致；★ = 本单元新增，其余为既有资产）

```go
// ★ 新增：internal/redisc —— go-redis 客户端包装（新增依赖之一；另一项 = coder/websocket，见同节 ws 块）
package redisc

type Client struct{ /* *redis.Client */ }
func New(ctx context.Context, addr, password string) (*Client, error) // 建连 + PING 探活（5s 超时）；失败返回 err
func (c *Client) Close() error
func (c *Client) Ping(ctx context.Context) error
func (c *Client) SetString(ctx context.Context, key, val string, ttl time.Duration) error
func (c *Client) GetString(ctx context.Context, key string) (val string, ok bool, err error) // ok=false 表示键不存在
func (c *Client) Del(ctx context.Context, keys ...string) error
func (c *Client) TTL(ctx context.Context, key string) (time.Duration, error)

// ★ 新增：internal/presence —— presence 服务（Redis 键 + devices.last_seen_at）
package presence

const (
    HeartbeatInterval      = 15 * time.Second
    MissedHeartbeatWindows = 3
    PresenceTTL            = HeartbeatInterval * MissedHeartbeatWindows
    PresencePollInterval   = 5 * time.Second // 客户端侧；服务端不消费
    PresenceKeyPrefix      = "af:presence:"
)
func Key(deviceID string) string // PresenceKeyPrefix + deviceID
type Service struct {
    Redis *redisc.Client
    DB    *store.Pool
}
func (s *Service) Connect(ctx context.Context, deviceID string, now time.Time) error    // Redis SET(now, TTL=PresenceTTL) + devices.last_seen_at=now
func (s *Service) Touch(ctx context.Context, deviceID string, now time.Time) error      // Redis SET(now, TTL=PresenceTTL) only（心跳路径零 PG 写）
func (s *Service) Disconnect(ctx context.Context, deviceID string, lastSeen time.Time) error // Redis DEL + devices.last_seen_at=lastSeen
func (s *Service) Status(ctx context.Context, deviceID string) (online bool, lastSeen *time.Time, err error)
// Status：Redis GET 命中 → (true, &值)；未命中 → 查 devices.last_seen_at → (false, 可空)；device 不存在 → (false, nil, nil)

// ★ 新增：internal/ws —— coder/websocket 薄适配（Conn 语义 + 读限 + close code 映射）+ 出站信封 + Hub
package ws

// 协议帧级正确性由库承担（握手 / 掩码 / 分片 / 控制帧 / 关闭握手）；本包只做语义适配与信封。
// MessageKind 为库消息类型的薄封装（text/binary）；ping/pong 由库内部处理，不经 ReadMessage 上浮。
type MessageKind int
const (
    MessageText MessageKind = iota
    MessageBinary
)
const (
    AuthTimeout           = 10 * time.Second
    OutboundBuffer        = 500
    MaxMessageBytes       = 1 << 20
    CloseAuthFailed       = 4401
    CloseHeartbeatTimeout = 1001
)

type Conn struct{ /* 库 *websocket.Conn 的薄封装 + 适配字段 */ }
func Accept(w http.ResponseWriter, r *http.Request) (*Conn, error) // 薄封装库 Accept（握手 / 426 + Sec-WebSocket-Version: 13 / 版本校验由库完成）；失败：405/400/426（纯状态码，无信封）
type DialOptions struct{ /* 库 DialOptions 薄封装（HTTP header 等） */ }
func Dial(ctx context.Context, url string, opts *DialOptions) (*Conn, error) // 测试客户端与 cmd/wsprobe 用；薄封装库 Dial
func (c *Conn) ReadMessage(ctx context.Context) (kind MessageKind, payload []byte, err error) // 仅上浮 text/binary 消息；ping/pong/close 由库内部处理；协议违例 → 带 close code 的 error
func (c *Conn) WriteText(ctx context.Context, p []byte) error
func (c *Conn) WritePing(ctx context.Context) error
func (c *Conn) WriteClose(ctx context.Context, code int, reason string) error
func (c *Conn) Close(ctx context.Context) error
func (c *Conn) SetReadLimit(n int64) // 库读限接线点（MaxMessageBytes）
func (c *Conn) SetReadDeadline(t time.Time) error // 兜底：库读超时（context deadline）的薄封装；主路径用 clock.AfterFunc（Task 3）

// Clock 抽象时间源：生产 = time；测试 = fakeClock（手动 Advance，零 sleep）
type Clock interface {
    Now() time.Time
    AfterFunc(d time.Duration, f func()) Stopper
}
type Stopper interface{ Stop() }
func NewRealClock() Clock

type Envelope struct {
    Type    string          `json:"type"`
    Seq     uint64          `json:"seq"`
    TS      time.Time       `json:"ts"`
    Payload json.RawMessage `json:"payload"`
}
type Outbound struct{ /* conn; mu; seq uint64; ring [OutboundBuffer]Envelope; head int; clock Clock */ }
func NewOutbound(c *Conn, clock Clock) *Outbound
func (o *Outbound) Send(eventType string, payload any) error // seq++（自 1 起）；ts=clock.Now().UTC()；写环形缓冲后投递
func (o *Outbound) Replay(lastSeq uint64) error              // 补发 ring 内 seq > lastSeq 的条目（≤ OutboundBuffer 条）
func (o *Outbound) Seq() uint64

type Hub struct{ /* mu; conns map[string]map[*Outbound]struct{}; subs map[string]map[string]struct{} */ }
func NewHub() *Hub
func (h *Hub) Add(deviceID string, o *Outbound)
func (h *Hub) Remove(deviceID string, o *Outbound) // 该设备最后一条连接移除时，清理其作为 watcher 的全部订阅（C1 裁定：多连接不误清不泄漏；Task 3 实现注释同口径）
func (h *Hub) Send(deviceID, eventType string, payload any) int          // 本机投递，返回投递连接数
func (h *Hub) Subscribe(watcher, target string)
func (h *Hub) NotifyPresence(target string, online bool, lastSeen time.Time) int // 推 device.presence 给 target 的订阅者
func (h *Hub) Online(deviceID string) bool
func (h *Hub) Stats() (conns, subs int) // 测试与日志用

// ★ 新增：internal/session —— 会话状态机（13 状态 / 23 边逐字 SRS §5.4）
package session

const (
    StatePending, StateAccepted, StateRejected, StateExpired        = "pending", "accepted", "rejected", "expired"
    StateConnecting, StateTransferring, StateRelayVerifying         = "connecting", "transferring", "relay_verifying"
    StateAwaitingConsent, StatePaused, StateVerifying               = "awaiting_consent", "paused", "verifying"
    StateCompleted, StateFailed, StateAbandoned                     = "completed", "failed", "abandoned"
)
const (
    ConfirmTimeout     = 120 * time.Second
    IdleTimeout        = 30 * time.Minute
    AbandonedRetention = 7 * 24 * time.Hour
    SweepInterval      = 15 * time.Second
    IDPrefix           = "sess_"
)
var (
    ErrNotFound   = errors.New("session: not found")
    ErrConflict   = errors.New("session: state conflict")   // 映射 SESSION_STATE_CONFLICT/409
    ErrTransition = errors.New("session: illegal transition") // 同上码
)
type Record struct {
    ID, SenderDeviceID, ReceiverDeviceID, KeyID, KeyType, State string
    PauseReason, RejectReason *string
    TotalBytes, TransferredBytes int64
    CreatedAt, LastActivityAt time.Time
    AcceptedAt, EndedAt       *time.Time
}
func ValidState(s string) bool
func Terminal(s string) bool                       // completed/rejected/failed/expired/abandoned
func Can(from, to string) bool                     // 23 边表（§7 图；终态行不计边，Can 恒 false）
func NewID() (string, error)                       // "sess_" + 22 字符 base64url 随机
type Service struct{ DB *store.Pool }
func (s *Service) Create(ctx context.Context, sender, receiver, keyID, keyType, state string, totalBytes int64, now time.Time) (Record, error)
func (s *Service) Get(ctx context.Context, sessionID, deviceID string) (Record, error) // 非当事方 → ErrNotFound
func (s *Service) Transition(ctx context.Context, sessionID, from, to, pauseReason, rejectReason string, now time.Time) (Record, error)
// 先 Can(from,to) 校验（非法 → ErrTransition），再条件 UPDATE ... WHERE session_id=$1 AND state=$from
// （0 行 → ErrConflict）；同事务 INSERT transfer_events(type='session.state', payload={from,to,reason})；
// ended_at 仅在 Terminal(to) 时写 now；accepted_at 仅在 to==StateAccepted 时写 now；last_activity_at 恒写 now
func (s *Service) PauseByPeerOffline(ctx context.Context, receiverDeviceID string, now time.Time) ([]Record, error)
// 仅 state='transferring' 的该接收端会话 → paused（pause_reason='peer_offline'）；返回被迁移的会话（供推送）
func (s *Service) Sweep(ctx context.Context, now time.Time) (SweepResult, error)
// ① pending 且 now-created_at > ConfirmTimeout → expired；② transferring 且 now-last_activity_at > IdleTimeout → expired；
// ③ paused 且 now-last_activity_at > AbandonedRetention → abandoned；返回各桶 ID 列表（供推送 pair.timeout）

// ★ 新增：internal/httpapi 的聚合注入结构体（不跨包泄漏；字段全 nil 容忍）
type pairDeps struct {
    Pool      *store.Pool
    Keys      *keys.Service
    Allowlist *allowlist.Service
    Sessions  *session.Service
    Presence  *presence.Service
    Hub       *ws.Hub
    Limiter   *ratelimit.Limiter
}
type sessionDeps struct {
    Pool     *store.Pool
    Sessions *session.Service
    Keys     *keys.Service
    Presence *presence.Service
    Hub      *ws.Hub
    Limiter  *ratelimit.Limiter
}
type wsDeps struct {
    Pool     *store.Pool
    Signer   *auth.Signer
    Nonces   *auth.NonceStore
    Presence *presence.Service
    Hub      *ws.Hub
    Limiter  *ratelimit.Limiter
    Clock    ws.Clock
    // OnPeerOffline 为「本机某设备判定离线」钩子（Task 6 注入具体实现：
    // session.PauseByPeerOffline + transfer.paused 推送）。nil → 跳过（T3 独立可测，
    // 不反向依赖 session 包——任务序解耦）。
    OnPeerOffline func(ctx context.Context, deviceID string, lastSeen time.Time)
}
func pairPrepareHandler(d pairDeps) http.HandlerFunc
func pairHandler(d pairDeps) http.HandlerFunc
func getSessionHandler(d sessionDeps) http.HandlerFunc
func acceptSessionHandler(d sessionDeps) http.HandlerFunc
func rejectSessionHandler(d sessionDeps) http.HandlerFunc
func devicePresenceHandler(p *presence.Service) http.HandlerFunc
func wsHandler(d wsDeps) http.HandlerFunc
func StartSweeper(ctx context.Context, d sessionDeps, clock ws.Clock) // Task 6

// ★ 新增：internal/keys 的追加方法（既有签名零改动）
type Candidate struct{ KeyID, DeviceID, Type string }
func (s *Service) PrefixCandidates(ctx context.Context, plaintext string) ([]Candidate, error)
// Canonicalize → prefix = canonical[:4] → SELECT key_id, device_id, type FROM receive_keys WHERE prefix=$1
// （廉价 SQL，不跑 Argon2；供 receiver 维限流在 Argon2 之前取主体）；Canonicalize 失败 → ErrNotFound
func (s *Service) ResolveByPlaintext(ctx context.Context, plaintext string, now time.Time) (state, keyID, deviceID string, err error)
// 按 prefix 全局作用域逐候选 Hasher.Verify（信号量内）；命中终态行返回对应 Err*；查无 → ErrNotFound
func (s *Service) ConsumeByKeyID(ctx context.Context, keyID string, now time.Time, meta ActorMeta) error
// 条件 UPDATE receive_keys SET used_at=$now WHERE key_id=$1 AND used_at IS NULL AND revoked_at IS NULL RETURNING key_id；
// 0 行 → 重查该行定态并返回对应 Err*（ErrUsed / ErrRevoked / ErrExpired）；同事务 audit action="consume"（result=终态）。
// accept 路径服务端零存明文（GC7）——按 key_id 消耗，明文不进入本方法。
func (h *Hasher) derive(canonical string, salt []byte) []byte // 既有签名不变；内部加信号量（Task 1）
var MaxConcurrentVerify = 4                                   // Task 1 落地（常量表单一出处）
```

## §7 Redis 数据面（key 命名 / TTL / 结构逐字）与会话状态机图

### Redis（R1；本单元起 server 真连 `redis:7-alpine`）

| 项 | 逐字规定 |
|---|---|
| 键名 | `af:presence:{device_id}`（`presence.PresenceKeyPrefix` + device_id；例 `af:presence:dev_3F_bv2U9pMr4sNMRqXch-A`） |
| 类型 | Redis string |
| 值 | 该设备最近一次入站帧时刻，**UTC RFC3339Nano**（例 `2026-09-22T00:29:05.123456789Z`） |
| TTL | `PresenceTTL`（45 s），**每次 `Connect`/`Touch` 重设** |
| 在线判定 | `EXISTS`/`GET` 命中 → online=true；未命中 → 读 PG `devices.last_seen_at` → online=false |
| 写入点 | ① WS 首帧鉴权成功（`Connect`）② **仅 `ReadMessage` 上浮的 text/binary 消息计 `Touch`**（服务端 ping / 客户端 pong 仅保活，不参与判定）③ 入站 `device.online`（等价 `Touch`） |
| 删除点 | ① 连接正常关闭 ② 心跳超时判定触发 ③ 服务端优雅停机（`srv.Shutdown` 后逐连接清理）。**注**：hijacked WS 连接不经 `http.Server.Shutdown` 关闭——stale presence 键由 45 s TTL 自然过期兜底（fail-open 有界） |
| **不落 Redis** | 会话状态（PG 权威，R-SESSION-STORE）、pairing 信令（进程内 Hub，R-SIGNAL-BUS）、限流计数（PG 既有表） |
| 不依赖 | Redis keyspace notification（不需要 `notify-keyspace-events` 配置——判定由内存定时器驱动，见 Review Focus 1） |
| env | `REDIS_ADDR`（默认 `redis:6379`；CI/本地 `localhost:6379`）、`REDIS_PASSWORD`（默认空）；**装配失败 = 启动退出** |

### 会话状态机（逐字 SRS §5.4 边表 :1635-1662 = 23 条转移（R-Q7 撤销裁定后）；★ = 本单元接线，☆ = 挂 U-M1-04/05/客户端）

| # | from → to | 触发者 / 条件（逐字） | 本单元 |
|---|---|---|---|
| 1 | `[*]` → `pending` | 临时密钥配对请求 | ★ `/pair`（temp 或 fixed 降级） |
| 2 | `[*]` → `accepted` | 固定密钥配对成功（需通过白名单校验） | ★ `/pair`（fixed + 白名单 + 在线） |
| 3 | `pending` → `accepted` | 接收端接受 | ★ `POST /sessions/{id}/accept` |
| 4 | `pending` → `rejected` | 接收端拒绝 | ★ `POST /sessions/{id}/reject` |
| 5 | `pending` → `expired` | 超过确认超时 | ★ sweeper（`ConfirmTimeout`） |
| 6 | `accepted` → `connecting` | 开始建链（并行候选竞速） | ☆ U-M1-04 |
| 7 | `connecting` → `transferring` | 直连建立且速率达标 | ☆ U-M1-04 |
| 8 | `connecting` → `relay_verifying` | 直连全部失败 → 中继候选池短探 | ☆ U-M1-04/C8 |
| 9 | `connecting` → `failed` | 严格直连模式下无可用路径 | ☆ U-M1-04 |
| 10 | `relay_verifying` → `transferring` | 中继验收通过（≥ 保底门槛） | ☆ C8 |
| 11 | `relay_verifying` → `awaiting_consent` | 低于门槛但高于绝对下限 | ☆ C8 |
| 12 | `awaiting_consent` → `transferring` | 用户确认继续 | ☆ C8 |
| 13 | `awaiting_consent` → `failed` | 用户取消 | ☆ C8 |
| 14 | `relay_verifying` → `failed` | 候选全部不达标 | ☆ C8 |
| 15 | `transferring` → `relay_verifying` | 直连劣化 → 降级中继（须重新验收） | ☆ U-M1-04/C8 |
| 16 | `transferring` → `paused` | 用户暂停 / 网络中断 / **接收端离线** | ★ **仅「接收端离线」**（`pause_reason='peer_offline'`，FR-4.6d）；另两触发器 = Q9 契约缺口 |
| 17 | `paused` → `transferring` | 恢复（断点续传 · 需接收端在线） | ☆ 边已登记；进入触发点 = U-M1-04 的 `resume-state`/`path` 上报 |
| 18 | `paused` → `abandoned` | 超过保留期（默认 7 天） | ★ sweeper（`AbandonedRetention`） |
| 19 | `transferring` → `verifying` | 全部分片到位 | ☆ U-M1-05 |
| 20 | `verifying` → `completed` | 哈希校验通过 | ☆ U-M1-05 |
| 21 | `verifying` → `transferring` | 校验失败，重传异常分片 | ☆ U-M1-05 |
| 22 | `transferring` → `failed` | 重试超限 | ☆ U-M1-05 |
| 23 | `transferring` → `expired` | 空闲超时 | ★ sweeper（`IdleTimeout`） |
| 24 | 终态 → `[*]` | `completed`/`rejected`/`failed`/`expired`/`abandoned` | ★ `Terminal()` |

**持久化点（逐字）**：`sessions` 表为唯一权威；`Create` 落初态行（`state ∈ {pending, accepted}`）；`Transition` 走条件 UPDATE（`WHERE session_id=$1 AND state=$from`）+ 同事务 `transfer_events`（`type='session.state'`，`payload={from,to,reason}`）；`last_activity_at` 每次迁移写 `now`；`ended_at` 仅终态写；`accepted_at` 仅 `to=accepted` 写。Redis 不参与会话状态。

## §8 任务块（TDD；每任务验证通过后立即 commit；集成测试文件 `*_integration_test.go` + `//go:build integration`）

### Task 1 — Redis 依赖与装配 + Argon2 并发信号量（R2）+ 裁定落账
`画像: 性质=配置+加固; 难度=集成; 领域词=[go-redis, 信号量, buffered chan, compose, 并发上限]`
- 步骤：
  ① `cd server && go get github.com/redis/go-redis/v9@latest && go mod tidy` → **把实际版本回填 plan 头部「新增依赖」行**（规则 C）；`go mod why github.com/redis/go-redis/v9` 必须输出含本仓包（依赖真用，成对证据）。
  ② 新增 `internal/redisc/redisc.go`（签名按 §6）：`New` 内部 `redis.NewClient` + `Ping`（5 s 超时）；`GetString` 用 `redis.Nil` 区分「键不存在」（`ok=false, err=nil`）。
  ③ 新增 `internal/keys/verify_limiter.go`：`var MaxConcurrentVerify = 4` + `var verifySem = make(chan struct{}, MaxConcurrentVerify)` + `var verifyHook func(stage string)`（生产 nil，测试注入）；`Hasher.derive` 改为：`hook("before")` → `verifySem <- struct{}{}` → `defer func(){ <-verifySem }()` → `hook("after")` → `argon2.IDKey(...)`（**唯一接线点**，`Hash`/`Verify` 共用）。
  ④ `internal/redisc/redisc_test.go`（无 tag，仅 `New` 的失败路径：非法地址 → err）+ `internal/keys/verify_limiter_test.go`（**package keys 白盒**）：
     - `TestVerifySemaphoreCapacity`：占满 `MaxConcurrentVerify` 槽后 `select { case verifySem <- struct{}{}: t.Fatal } default:` 断言不可再入；随后释放。
     - `TestDeriveGoesThroughSemaphore`：注入 `verifyHook` 记录 "before"/"after"；占满 4 槽 → 起 goroutine 调 `h.Hash(...)` → 等到 "before" 已到达（用 channel）→ 断言 "after" **未**到达（`select default`）→ 释放一槽 → 断言 "after" 到达。**零 sleep**。
  ⑤ compose（`server/compose.yaml`）：`server.environment` 增 `REDIS_ADDR: ${REDIS_ADDR:-redis:6379}`；`redis` 服务增 `ports: ["127.0.0.1:6379:6379"]`（与 postgres 同口径：仅绑 loopback，CI integration job 经 runner 本机直连）。
  ⑥ CI（`.github/workflows/server-ci.yml`）`integration` job：`docker compose ... up -d --wait postgres redis`；测试命令前置 `REDIS_ADDR=localhost:6379`。
  ⑦ **裁定落账（R4，默认路径已写死）**：按 §12 Q3 的**建议方案 = 不收紧**执行——`challengeHandler` 的 401 分支**维持不 Record**（该分支现有注释「IP 维 Record(ok=true)（接线点只定义成功路径留痕）：401/429 的挑战不计数」，在其后追加一行「U-M1-03 复议结论：维持不 Record，理由见 plan Q3」）。**若编排在 dispatch 前裁定为采纳**，则本步骤追加：challenge 401 分支补 `limiter.Record(ctx, ratelimit.KindIP, clientIP(r), false, now)`，并重跑 `go test -tags=integration ./internal/httpapi/ -count=1`，仅在确有失败时按规则 E 附分解留痕调整断言。（定位一律按符号名 `challengeHandler`，不用行号——规则 G。）
  ⑧ main.go 装配：`REDIS_ADDR`/`REDIS_PASSWORD` → `redisc.New` → **失败即 `os.Exit(1)`**（编排 R1 硬要求）；**本任务只装配 Redis**（Hub 属 Task 3 产物，不可前向引用；`presence.Service`/`session.Service` 的构造与 Config 注入在 Task 3/4 落地）。
- Interfaces Produces：`redisc.Client`、`keys.MaxConcurrentVerify`、`verifySem`、env 契约（`REDIS_ADDR`/`REDIS_PASSWORD`）。
- 验证期望：`go test ./... -count=1` 全绿（含 U-M1-02 既有全部测试）；`go test -race ./internal/keys/ -count=1` 干净；`go vet ./...` 干净；`go mod why github.com/redis/go-redis/v9` 含本仓包；`go build ./...` 通过。commit `feat(server): Redis 依赖与装配、Argon2 并发信号量（R2 兑现）`。

### Task 2 — WS 连接层（coder/websocket 接入 + 语义适配测试；R-Q5 裁定后收窄）
`画像: 性质=新增; 难度=集成; 领域词=[coder/websocket, WS 语义适配, close code 映射, 表驱动]`
- 步骤：
  ① `go get github.com/coder/websocket@latest`，**回填 plan 头部版本行**（规则 C）；`go mod tidy`。
  ② `internal/ws/conn.go`：在 coder/websocket 之上实现 §6 锁定的 `Conn` 接口（`ReadMessage`/`WriteText`/`WritePing`/`WriteClose`/deadline/`Close`/`SetReadLimit`）。语义映射：`MaxMessageBytes` → 库读限（超限由库关连接，close 1009——测试实证库的实际行为并在注释登记）；text 非 UTF-8 / 帧级违例由库处理（协议正确性移交库）；`WriteClose(4401, reason)` 与 `WriteClose(1001, reason)`（心跳超时用）为应用层两个 close code；收到 close 帧后 `ReadMessage` 返回 error 且连接已关（库语义，测试钉死）。
  ③ `internal/ws/handshake.go`：`Accept(w, r)` 封装库 Accept——非 GET/版本不符等协议拒绝由库完成（HTTP 426 + `Sec-WebSocket-Version: 13` 等，测试实证）；**不做 Origin 校验**（R-Q11）；握手成功返回适配 `*Conn`。
  ④ `internal/ws/conn_test.go`（无 tag；`httptest.Server` + 同库 `Dial` 客户端，**零 sleep**，全部用 context deadline）：
     - text 消息往返；ping/pong（库自动或显式，实证后钉注释）；
     - close 往返：服务端 `WriteClose(4401)` → 客户端收到 close status 4401；反向同理；
     - 读限：客户端发 > MaxMessageBytes 消息 → 连接被关闭且状态为 1009（实证库行为；若库行为不同以实测为准并在注释登记，不硬编码假设）；
     - 握手负向（规则 H）：非 GET 请求响应**不含** 101；`Sec-WebSocket-Version: 8` 响应**不含** 101 且含 426（或库等效拒绝——实证后断言）。
  ⑤ 验证：`go test ./internal/ws/ -count=1 -v` 全 PASS；`go test -race ./internal/ws/ -count=1` 干净。commit `feat(server): WS 连接层（coder/websocket 接入 + 语义适配）`。

### Task 3 — WS 端点、Hub、心跳与 45 s 判定（presence 接线）
`画像: 性质=新增; 难度=集成; 领域词=[WebSocket 生命周期, Hub, 心跳, 45 s 判定, Redis presence, 时钟注入]`
- 步骤：
  ① `internal/ws/hub.go` + `outbound.go`（签名按 §6）：Hub 注册表 `map[deviceID]map[*Outbound]struct{}` + 订阅表 `map[target]map[watcher]struct{}`（`Remove` 同步清理该设备作为 watcher 的订阅）；`Outbound.Send` 造信封（`seq` 自 1 起、`ts = clock.Now().UTC()`）+ 写环形缓冲（容量 `OutboundBuffer`）+ 投递；`Replay(lastSeq)` 补发。
  ② `internal/presence/presence.go`（签名按 §6）+ `presence_test.go`（无 tag，断言数值链双向哨兵：`PresenceTTL == 45*time.Second`、`HeartbeatInterval == 15*time.Second`、`Key("dev_x") == "af:presence:dev_x"`）。
  ③ `internal/httpapi/ws.go`：`wsHandler(d wsDeps)` 逐字流程：
     - `ws.Accept` → 起 `clock.AfterFunc(ws.AuthTimeout, close4401)`（与 45 s 离线判定同机制、fakeClock 可推进；`SetReadDeadline` 仅作兜底）→ `ReadMessage(ctx)` 取首帧（**必须为 text 消息**）→ JSON 解 `{device_id, nonce, signature, last_seq?}` → 三字段非空 + signature base64std(64B) → 限流 `Check(device)` + `Check(IP)` → `nonces.Consume(nonce, now)` → 查 `devices.public_key`（`revoked_at IS NULL`）→ 归属核对（`nonceOwner == device_id`）→ `ed25519.Verify(pub, []byte(auth.CanonicalNoncePrefix+nonce), sig)` → `Record(device, ok)` + `Record(IP, ok)`；**任一步失败 → `WriteClose(CloseAuthFailed, "auth failed")` 并返回**（统一码，不区分原因，防探测；**不写 HTTP 信封**——连接已升级）。窗口超时（`clock.AfterFunc(AuthTimeout, ...)` 触发；`SetReadDeadline` 兜底到期）同样 close 4401。
     - 成功 → `presence.Connect(ctx, deviceID, now)` → `hub.Add(deviceID, outbound)` → `outbound.Replay(lastSeq)`（若 `last_seq > 0`）→ `hub.NotifyPresence(deviceID, true, now)` → 进读循环。
     - 读循环：每次 `ReadMessage(ctx)` 成功（**仅库上浮的 text/binary 消息计 `Touch`**；服务端 ping / 客户端 pong 由库内部处理、不上浮，仅保活不参与判定）→ `lastInbound = clock.Now()` → `presence.Touch` → `offlineTimer.Stop()` + 重建（`clock.AfterFunc(PresenceTTL, fire)`）；`type == "device.online"` → 同上（等价 Touch）；其他 type → `slog.Debug` 忽略。
     - `fire`（`sync.Once` 保护，与读循环退出共用同一清理函数）：`presence.Disconnect(deviceID, lastInbound)` → `hub.Remove(deviceID, outbound)` → `hub.NotifyPresence(deviceID, false, lastInbound)` → `conn.WriteClose(CloseHeartbeatTimeout, "heartbeat timeout")` → **最后**调 `d.OnPeerOffline(ctx, deviceID, lastInbound)`（`wsDeps` 注入的钩子；**nil 容忍**：nil 时跳过）。
       > **钩子而非直调（任务序解耦）**：`session.Service` 属 Task 4，本任务（T3）不得反向依赖它。`OnPeerOffline` 的具体实现（`session.PauseByPeerOffline` + `transfer.paused` 推送）由 **Task 6 步骤③** 在路由装配处注入；T3 只保证钩子被调用一次且携带正确参数（T3 测试用计数闭包断言）。
     - 服务端心跳：读循环旁路起 `clock.AfterFunc(HeartbeatInterval, ...)` 周期 `WritePing`（**同一 clock**，测试可注入）。
  ④ `internal/httpapi/router.go`：`Config` 增 `Redis *redisc.Client; Presence *presence.Service; Hub *ws.Hub; Clock ws.Clock`（**本任务只加这四个**——`Sessions` 字段由 Task 5 加入，避免本任务引用尚不存在的 `session` 包）；挂载 `GET /api/v1/ws`（要求 `Pool && Signer && Redis && Hub && Presence` 齐备；`Clock == nil` → `ws.NewRealClock()`）；**nil 容忍口径沿用 A3**（缺一不挂，既有零值 Config 单测不受影响）。
  ⑤ 集成测试 `internal/httpapi/ws_integration_test.go`（真 PG + 真 Redis，fakeClock 注入零 sleep）：
     - 鉴权成功：challenge（HTTP）→ 首帧签名 → 连接保持 + Redis `af:presence:<id>` 存在且 `TTL ∈ (0, 45]`；
     - 鉴权失败矩阵（错签 / 重放 nonce / 伪造 device_id / `fakeClock.Advance(AuthTimeout)` 未发首帧——**fakeClock 推进，不真等 10 s**）→ 全部 close 4401（负向：断言**未**收到任何信封帧）；
     - 45 s 判定：连接建立 → `fakeClock.Advance(PresenceTTL)` → 断言 close 1001 + Redis 键被删 + `devices.last_seen_at` = 最后入站时刻 + 订阅者收到 `device.presence{online:false}` + **`OnPeerOffline` 钩子被调用恰 1 次且参数 = (deviceID, lastInbound)**（计数闭包，零 sleep）；
     - 正常关闭路径：客户端主动 close → 同一清理函数执行（`sync.Once` 幂等）→ 断言钩子恰 1 次（**不**因 close 与 timer 双触发而调 2 次）；
     - 心跳刷新：`Advance(HeartbeatInterval)` → 发一帧（lastInbound=t0+15s）→ 再 `Advance(PresenceTTL - 1s)`（累计 t0+59s < lastInbound+45s=t0+60s）→ 断言仍在线（不误杀；步序自洽化更正——原字面「Advance 前发帧」合计必触发与断言矛盾，审查 Minor-5 裁定）；
     - 出站事件白名单负向：收集所有收到帧的 `type` → 断言 ⊆ 7 事件集合（规则 H）。
- Interfaces Consumes：`ws.*`、`presence.Service`、`redisc.Client`、`auth.NonceStore`、`ratelimit.Limiter`；Produces：`/api/v1/ws`、`hub`、`Outbound`、`Config` 四字段（`Redis/Presence/Hub/Clock`）、`wsDeps.OnPeerOffline` 钩子（实现由 Task 6 注入）。
- 验证期望：`go test ./internal/ws/ ./internal/presence/ -count=1` 全绿（无 tag）；`go test -tags=integration ./internal/httpapi/ ./internal/presence/ -count=1` 全 PASS；`go test -race -tags=integration ./internal/httpapi/ -count=1` 干净。commit `feat(server): WS 端点、Hub 与 45 s 在线判定（Redis presence 接线）`。

### Task 4 — sessions/transfer_events 迁移 + 会话状态机包
`画像: 性质=新增; 难度=集成; 领域词=[goose 迁移, 状态机, 条件 UPDATE, 乐观并发, 表驱动]`
- 步骤：
  ① `internal/store/migrations/0002_sessions.sql`（首行 `-- +goose Up`）：`CREATE INDEX idx_keys_prefix ON receive_keys(prefix);` + `CREATE TABLE sessions (...)`（列 = SRS §6.4 :1894-1920 逐字，其中 `id UUID` → `session_id TEXT PRIMARY KEY`（R-ID-FORM）、`sender_device_id/receiver_device_id TEXT REFERENCES devices`、`key_id TEXT REFERENCES receive_keys`、**新增 `pause_reason TEXT`**（A6）；`state TEXT NOT NULL CHECK (state IN (...13 状态...))`；C5/C8 列全量建出（U-M1-04 用，本单元不写）+ `CREATE TABLE transfer_events (...)`（SRS :1993-2000 逐字；其中 `session_id UUID REFERENCES sessions(id)` → `session_id TEXT NOT NULL REFERENCES sessions(session_id) ON DELETE CASCADE`（**SRS 类型漂移更正**：SRS :1995 的 UUID 逐字不可执行——plan 已裁定 `sessions` 主键 TEXT，R-ID-FORM）；`file_id TEXT` **暂不加 FK**——`files` 表挂 U-M1-04，挂起⑭）+ 三个索引（sender+created_at DESC / receiver+state / state+last_activity_at）。
  ② `internal/session/state.go`：13 状态常量 + `ValidState` + `Terminal` + `Can`（**23 边表逐字 §7 图**，用 `map[string]map[string]bool` 或邻接表）+ `NewID`。
  ③ `internal/session/service.go`：`Create`/`Get`/`Transition`/`PauseByPeerOffline`/`Sweep` 按 §6 签名；`Transition` 先 `Can` 再条件 UPDATE，同事务写 `transfer_events`。
  ④ 测试：`state_test.go`（无 tag）：13 状态 × 23 边全覆盖（每条边 `Can(from,to) == true`）+ ≥7 条非法边（含 `pending → failed`、`completed → transferring`、`rejected → accepted`、`paused → completed`、`expired → pending`、`abandoned → paused`、**`paused → connecting`（钉死 R-Q7 撤销——该边不存在）**）断言 false + `Terminal` 五态 + `ValidState` 全 13 + 拼写负向（`"Pending"`/`"connecting "` → false）。
  ⑤ `session_integration_test.go`（真 PG）：`Create` 落 `pending`/`accepted` 两入口；`Transition` 合法路径全绿；非法边 → `ErrTransition`；`WHERE state=$from` 并发（两 goroutine 同时 `pending→accepted` 恰一成功一 `ErrConflict`，`-race`）；`transfer_events` 行数 = 迁移次数（成对断言）；`Sweep` 三桶（注入 `now` 构造边界：`created_at = now-ConfirmTimeout-1s` → expired；`= now-ConfirmTimeout` → **不** expired（严格大于）；`transferring` 空闲 `IdleTimeout+1s` → expired；`paused` 超 `AbandonedRetention` → abandoned）；`ended_at` 仅终态写、`accepted_at` 仅 accepted 写（负向：其余状态两列 IS NULL）。
- 验证期望：`go test ./internal/session/ -count=1` 全绿；`go test -tags=integration -race ./internal/session/ -count=1` 全 PASS。commit `feat(server): 会话状态机与 sessions/transfer_events 迁移`。

### Task 5 — 键解析扩展 + `/pair/prepare` + `/pair`（409 二次校验 + receiver 维限流）
`画像: 性质=新增; 难度=集成; 领域词=[配对, 白名单降级, 二次在线校验, 409, 限流接线, Argon2]`
- 步骤：
  ① `internal/keys/resolve_global.go`：`PrefixCandidates` + `ResolveByPlaintext` 按 §6 签名（走 `Hasher.Verify`，故自动受 Task 1 信号量约束）；`Canonicalize` 失败 → `ErrNotFound`。
  ② `internal/httpapi/pair.go`：`pairPrepareHandler(d pairDeps)` / `pairHandler(d pairDeps)`。**共用校验序（逐字）**：
     1) IP 维 `Check`（429）；
     2) `PrefixCandidates`（廉价前缀扫描；`ErrNotFound` → 403 `KEY_INVALID`）；
     3) receiver 维 `Check`（对候选去重后的每个 `device_id` 逐一 Check，任一拒绝 → 429）；
     4) `ResolveByPlaintext` → 命中 `state/err`：`ErrExpired` → 403 `KEY_EXPIRED`；`ErrUsed` → 409 `KEY_ALREADY_USED`；`ErrRevoked`/`ErrNotFound` → 403 `KEY_INVALID`；
     5) 查接收端 `devices`（`revoked_at IS NULL`）与 `receiving_paused` → 已吊销或暂停接收 → 403 `KEY_INVALID`（FR-3.9，A8②）；
     6) 白名单（仅 fixed）：`allowlist.Allows(receiver, sender_fingerprint)`——**非白名单不拒绝**，置 `need_confirm=true`（FR-3.8 :233）；
     7) 在线校验（**仅 `/pair`**，FR-4.6c F2）：`presence.Status(receiver)` → 离线 → 409 `RECEIVER_OFFLINE` + `details.last_seen_at`（A8①），**不建会话行**；
     8) `Record(receiver 维, ok=true)`（成功路径留痕）+ `Record(IP, ok=true)`。
     - **失败路径计数（与成功同窗）**：各失败出口返回前一律 `Record(IP, ok=false)`——含 400 `VALIDATION_FAILED`、403 `KEY_INVALID`/`KEY_EXPIRED`、409 `KEY_ALREADY_USED`/`RECEIVER_OFFLINE`、429 `RATE_LIMITED` 前置拒绝；候选接收端已识别（key 解析 + 归属成功）的失败另加 `Record(receiver, ok=false)`。对齐既有 `tokenHandler` 两路全计数口径；成功路径 `Record(ok=true)` 保持。
     - `prepare` 专属：响应逐字 SRS :2059-2068（`key_type` = 命中的 `type`；`allowed` = fixed 且白名单命中；`need_confirm` = temp 或 fixed 非白名单；`online`/`last_seen_at` 取 `presence.Status`）；**不消耗密钥**（负向断言：调用后 `used_at IS NULL`）；`last_delivered_at` 不在此响应；**成功解析出接收端后补 `hub.Subscribe(senderDeviceID, receiverDeviceID)`**（watcher = Bearer 主体；FR-4.6b 上线自动提醒的建立点，与 R-PRESENCE-SUB「prepare 与 `/pair` 双点」对齐）。
     - `pair` 专属：`files[]` 校验（`MaxBatchFiles`）；`session.NewID` + `session.Create`（fixed 白名单在线 → `accepted`；否则 → `pending`）；`hub.Subscribe(sender, receiver)`；落库后推送：`accepted` → `transfer.incoming` 给接收端；`pending` → `pair.request` 给接收端（含 `sender{device_id,name,platform}`、`ip = clientIP(r)`、`files`、`total_bytes`）；响应按端点表（fixed 直通 `{"session_id"}` 逐字 / pending 四字段逐字）。
  ③ `internal/httpapi/router.go` 挂载 `/api/v1/pair` 组（Bearer，要求 `Pool+Signer+Keys+Allowlist+Sessions+Presence+Hub` 齐备）。
  ④ 集成测试 `internal/httpapi/pair_integration_test.go`（真 PG+Redis）：
     - **409 路径（AC-04 服务端侧）**：接收端无 WS 连接（无 presence 键）→ `POST /pair` → 409 `RECEIVER_OFFLINE` + `details.last_seen_at` 存在 + **`sessions` 表行数不变**（成对断言）；
     - fixed 全绿直通：白名单内 + 在线 → 200 `{"session_id"}`（**负向：响应体不含 `"state"` 键**，逐字契约）+ `sessions.state='accepted'` + 接收端 WS 收到 `transfer.incoming`；
     - 白名单移除后同一设备 → `state='pending'`（FR-3.8 降级）+ 接收端收到 `pair.request`（§8.3 条目 8 的服务端侧）；
     - temp 密钥 → `pending` + 响应四字段逐字（含 `confirm_timeout_seconds:120`）+ **`used_at IS NULL`**（F3 成对断言）；
     - 错误矩阵：坏键 → 403 `KEY_INVALID`；过期 → 403 `KEY_EXPIRED`；已消耗 → 409 `KEY_ALREADY_USED`；`receiving_paused=true` → 403 `KEY_INVALID`；`files` 10 个 → 400 `VALIDATION_FAILED` + `details.fields` 含 `files`；
     - receiver 维限流：同一接收端 60 s 内第 11 次尝试（注入 `created_at`）→ 429 + `retry_after_seconds`；**负向**：`prepare` 与 `pair` 合并计数（两接口共享 receiver 桶）；失败路径计数与成功同窗（同一 60 s 窗口内的 403/409/429 失败尝试同样落 receiver/IP 桶）；
     - `prepare` 不消耗密钥 + 不下发凭证（负向：响应体不含 `"plaintext"`/`"device_token"`/`"session_id"`）。
- 验证期望：`go test -tags=integration ./internal/httpapi/ ./internal/keys/ ./internal/allowlist/ -count=1` 全 PASS；`go test -race -tags=integration ./internal/httpapi/ -count=1` 干净；`go test ./... -count=1`（无 tag）全绿。commit `feat(server): 配对预检与 /pair（409 二次校验 + receiver 维限流）`。

### Task 6 — 会话端点、`pair.*` 信令与 FR-4.6d/e（掉线转 paused / 上线推送）
`画像: 性质=新增; 难度=集成; 领域词=[REST 端点, 状态迁移, 信令推送, sweeper, 断点续传语义]`
- 步骤：
  ① `internal/httpapi/sessions.go`：`getSessionHandler`（当事方校验；`ErrNotFound` → 404 `SESSION_NOT_FOUND`；响应 A5 形状）、`acceptSessionHandler`（receiver 专属；`Transition(pending→accepted)`；**temp 密钥 `keys.ConsumeByKeyID` 原子消耗（按 key_id，服务端零存明文）**，`ErrUsed` → 409 `KEY_ALREADY_USED` 且**会话保持 pending**（无 SRS 边可走，F4）——消耗失败时**不得**已迁移状态：实现顺序 = 先 `ConsumeByKeyID` 后 `Transition`，两者都成功才返回 200；`ConsumeByKeyID` 成功但 `Transition` 冲突 → 409 `SESSION_STATE_CONFLICT`（ConsumeByKeyID 已生效，属接受端重试场景，留 Ruling）；成功 → 推 `pair.accepted{"session_id","candidates":[]}` 给发送端）、`rejectSessionHandler`（receiver 专属；`Transition(pending→rejected, rejectReason)`；推 `pair.rejected{"session_id","reason"}` 给发送端）。
  ② `internal/httpapi/sweeper.go`：`StartSweeper(ctx, d sessionDeps, clock ws.Clock)`——ticker = `session.SweepInterval`（经 clock）；每轮 `session.Sweep` → 对 `pending→expired` 的会话推 `pair.timeout{"session_id"}` 给 sender 与 receiver；对 `transferring→expired`、`paused→abandoned` 只迁移不推送（本单元无对应 WS 事件，登记挂起——编号 M1 收口统一分配）。
  ③ FR-4.6d/e 接线（**兑现 Task 3 预留的 `wsDeps.OnPeerOffline` 钩子**）：
     - 在 `router.go` 装配处构造钩子实现：`OnPeerOffline = func(ctx, deviceID, lastSeen) { recs, err := sessions.PauseByPeerOffline(ctx, deviceID, clock.Now()); if err != nil { slog.Error(...) ; return }; for _, r := range recs { hub.Send(r.SenderDeviceID, "transfer.paused", map[string]any{"session_id": r.ID, "reason": "peer_offline"}) } }`（错误只记日志不 panic——离线路径不得因 DB 抖动而崩连接 goroutine）。
     - FR-4.6d：掉线 → `PauseByPeerOffline` 只迁移 `transferring` 会话（F4：`accepted`/`connecting` 不动）→ 向发送端推 `transfer.paused{"session_id","reason":"peer_offline"}`。
     - FR-4.6e（**服务端侧交付边界，逐字**）：接收端上线 → `hub.NotifyPresence(target, true, now)` 推 `device.presence` 给订阅者；会话**保持 `paused` 不销毁**、不自动改写状态；`paused → transferring` 边在 23 条边集中可用（`paused → connecting` 边不存在——R-Q7 撤销裁定），**进入触发点 = U-M1-04**（`resume-state`/`path` 上报）。「自动续传 vs 点击继续」的决策与重发在客户端（FR-4.6e :254），M1 无客户端故不实现。
  ④ 挂起⑧ 兑现：`GET /allowlist` 条目新增 `last_delivered_at`（A7）——`internal/allowlist` 的 List SQL 增 `LEFT JOIN` 聚合（`SELECT max(s.created_at) FROM sessions s WHERE s.receiver_device_id=$owner AND s.sender_device_id=al.sender_device_id`，无 → NULL）；**同步更新 U-M1-02 既有 allowlist 集成测试的形状断言（仅新增字段，不删既有字段；改动附分解留痕，规则 E）**。
  ⑤ 集成测试 `internal/httpapi/sessions_integration_test.go`（真 PG+Redis，fakeClock）：
     - accept 全链：temp pending → accept → 200 `{}` + `sessions.state='accepted'` + `used_at` 非空 + 发送端收到 `pair.accepted`（`candidates` 为 `[]`）；
     - 双花：同一 temp 密钥两个 pending 会话 → 先 accept 成功、后 accept → 409 `KEY_ALREADY_USED`（`ConsumeByKeyID` 条件 UPDATE 0 行路径）且**后者 state 仍为 `pending`**（F4 成对断言）；
     - reject 全链：reason 落 `reject_reason` + 发送端收到 `pair.rejected`；
     - 非当事方 `GET /sessions/{id}` → 404；非 receiver 调 accept → 404（不泄露存在性）；
     - sweeper：`fakeClock.Advance(ConfirmTimeout+1s)` → pending → `expired` + 双方收到 `pair.timeout`（**零 sleep**）；
     - FR-4.6d：会话置 `transferring`（测试内直调 `session.Transition`，证明边表可用）→ 接收端连接心跳超时（`Advance(PresenceTTL)`）→ `sessions.state='paused'`、`pause_reason='peer_offline'` + 发送端收到 `transfer.paused{reason:"peer_offline"}`（逐字断言）；
     - FR-4.6e：接收端重连 → 发送端收到 `device.presence{online:true}` + 会话仍为 `paused`（负向：状态未被自动改写）；
     - 挂起⑧：`GET /allowlist` 条目含 `last_delivered_at` 键，无会话时值为 null、有会话时非 null。
- 验证期望：`go test -tags=integration -race ./internal/httpapi/ ./internal/session/ ./internal/allowlist/ -count=1` 全 PASS。commit `feat(server): 会话端点、pair 信令与掉线/上线状态联动`。

### Task 7 — 全链集成实测与门证据
`画像: 性质=操作; 难度=集成; 领域词=[compose 部署, ecs-prod, wsprobe, 45 s 实录, CI]`
- 步骤：
  ① 新增 `server/cmd/wsprobe/main.go`（门证据工具，~150 行）：flags `-url`（wss/ws 地址）、`-seed`（base64std 32B ed25519 seed）、`-device`、`-api`（REST 基址）、`-listen`（秒）、`-no-heartbeat`（不发心跳，用于 45 s 实录）、`-send-online`；流程 = `POST /devices/auth/challenge` → 签名 `CanonicalNoncePrefix+nonce` → 经 `ws.Dial` 封装拨号 → 发首帧 → 打印每帧 `[ts] type=... payload=...` 与本地打点。
  ② push 分支到 origin（**分支 push 非主分支**）→ `gh workflow run server-ci --ref <branch>` → CI 三 job 绿（run URL 进证据）。
  ③ ecs-prod 部署（沿用 U-M1-02 远端部署附录：端口 80/443/5432/6379/8080 空闲核对 → rsync → 远端 env → `docker compose up -d --wait`；**新增核对 6379**）。
  ④ 实录（顺序：全链成功路径先行，45 s 判定与 409 路径最后集中执行）：
     - pair 全流程：注册 A/B → challenge+token → B 开 `wsprobe`（心跳正常）→ A `POST /pair/prepare`（fixed，响应逐字）→ A `POST /pair`（`{"session_id"}`）→ B 收到 `transfer.incoming` → temp 密钥全链：`prepare` → `pair`（pending 四字段）→ B 收到 `pair.request` → B `POST /sessions/{id}/accept` → A 收到 `pair.accepted` → `GET /sessions/{id}`（state=accepted）；
     - **45 s 判定实录**：B 以 `-no-heartbeat` 重连 → 记录 t0（最后入站，`date -u +%Y-%m-%dT%H:%M:%SZ`）→ A 的 `wsprobe` 收到 `device.presence{online:false}` 的到达时刻 t1 → 断言 `t1 - t0 ∈ [45, 47] s`（服务端判定 ≤45 s + 推送延迟）；
     - **409 路径实录**：B 离线判定后，绕过 UI 直接 `POST /pair` → `409 RECEIVER_OFFLINE` + `details.last_seen_at`（§8.3 条目 4 :2325 的服务端侧）；
     - 掉线联动实录：会话置 transferring（SQL/接口驱动）→ B 断开 → `transfer.paused{reason:"peer_offline"}` 到达 A + `GET /sessions/{id}` 显示 `paused`。
  ⑤ 门证据 `.campaign/evidence/m1/u03-presence-signaling.md`：实录（脱敏：device_token/nonce/signature/plaintext 仅留前缀 + REDACTED）+ 本地/CI 测试输出摘要 + 45 s 实测时间戳对 + REVISION v1.2 提案全文 + 挂起项兑现/新挂起清单 + 结论行；`docker compose ps` **四容器**（server/postgres/redis/caddy）healthy + `docker compose exec redis redis-cli TTL af:presence:<在线设备id>` 实录（∈ (0,45]）。
  ⑥ K21 result：`.campaign/program/U-M1-03-result.md`。
- 验证期望：CI run URL 绿；实录含逐字断言串 `"RECEIVER_OFFLINE"`、`"last_seen_at"`、`"device.presence"`、`"pair.request"`、`"pair.accepted"`、`"transfer.paused"`、`"peer_offline"`、`409`、`4401`。commit：无（部署实测不产码；修补走 `fix(server):`）。

## §9 路由装配增量（Config 字段 / nil 容忍 / main.go）

`httpapi.Config` 增字段（**只增不改**，nil 容忍口径沿用 A3）：

```go
// Redis/presence 相关（Task 3 加入 Config；包本体 Task 1/3）
Redis    *redisc.Client
Presence *presence.Service
// 会话状态机（包本体 Task 4；Config 字段由 Task 5 加入——T3 不得引用尚不存在的包）
Sessions *session.Service
// WS（Task 3）
Hub   *ws.Hub
Clock ws.Clock // nil → ws.NewRealClock()
```
> 装配分期表（**T1 只装配 Redis——Hub 属 Task 3 产物，不可前向引用**）：T1 = Redis；T3 = Hub + `presence.Service` + Clock，并挂 `/api/v1/ws`；T4 = `session.Service` 构造；T5 = `Sessions` 字段，并挂 `/api/v1/pair`；T6 = 挂 `/api/v1/sessions`、注入 `OnPeerOffline`、启动 sweeper。

| 挂载组 | 前置条件（齐备才挂，缺一不挂） | 路由 |
|---|---|---|
| `/api/v1/ws` | `Pool && Signer && Redis && Hub && Presence != nil` | `GET /` |
| `/api/v1/pair` | `Pool && Signer && Keys && Allowlist && Sessions && Presence && Hub` | Bearer 中间件下：`POST /prepare`、`POST /pair` |
| `/api/v1/sessions` | `Pool && Signer && Sessions && Keys && Hub && Presence` | Bearer 中间件下：`GET /{id}`、`POST /{id}/accept`、`POST /{id}/reject` |
| `/api/v1/devices`（既有组内追加） | 既有 `Pool && Signer` + `Presence` | Bearer 子组内追加 `GET /{id}/presence` |

`main.go` 装配段（在既有 `Limiter/allowSvc` 之后，**按任务分阶段注释块**）：

```go
// [T1] REDIS_ADDR（默认 redis:6379）/ REDIS_PASSWORD（默认空）→ redisc.New → 失败 os.Exit(1)
//      （编排 R1：Redis 装配失败 = 启动退出）；T1 只装配 Redis（Hub 属 Task 3 产物，不可前向引用）
// [T3] hub := ws.NewHub()；presenceSvc := presence.Service{Redis: redis, DB: pool}；clock := ws.NewRealClock() → 挂 /api/v1/ws
// [T4] sessionSvc := session.Service{DB: pool}
// [T5] Config.Sessions = sessionSvc → 挂 /api/v1/pair
// [T6] 注入 OnPeerOffline 钩子 → go httpapi.StartSweeper(ctx, sessionDeps, clock) → 挂 /api/v1/sessions
NewRouter(Config{...})
```

优雅停机：`srv.Shutdown` 后 `redis.Close()`（连接清理路径已由各连接 goroutine 承担）。

## §10 执行编排（coding-forge）

**免产**——引擎 = caliber:coding-forge；实现者 = 每任务 fresh dispatch（agent_type 链 `coder`→`general-purpose`），审查者 = fresh 独立 reviewer，终审 = fresh 独立 agent（审查槽 fresh 上下文，规则 D：审查者须有 Bash 才能跑 `go test`/`git diff`，无 Bash 的审查结论由编排者补跑）。

任务依赖与串行序：**T1 → T2 → T3 → T4 → T5 → T6 → T7**（全串行）。
- T2（库接入/语义适配）与 T1 无代码依赖，但与 T3 强耦合（T3 消费其 API）——按上表串行，避免 `internal/ws` 两处并发修改。
- T4（session 包）与 T2/T3 无依赖，可提前；本 plan 保持串行以简化 dispatch 与 review 顺序（若编排要压缩墙钟时间，唯一安全并行 = T2 ∥ T4）。
- T5 的 `/pair` 消费路径**必须**在 T1 之后（R2 硬要求，Review Focus 5）。
- T6 的 sweeper 依赖 T4 的 `Sweep` 与 T3 的 Hub。

CI 触发时点：每任务 commit 后**本地**跑无 tag 测试；T3/T4/T5/T6 完成后各推一次分支并 `gh workflow run server-ci --ref <branch>`（integration job 需真 PG+Redis，本地无 Docker）→ 绿后才进下一任务；T7 收口时 CI 三 job 全绿为门。

分诊协议（规则 E）：任一断言 FAIL → **先逐行分解复核期望值推导**（是断言算错还是实现错）→ 再裁定改实现还是改断言；改断言必须留痕并附分解。commit 串（规则 F）：每任务验证通过后立即 commit 再进下一任务。

## §11 技能消费预绑定表 + 风险登记

### 技能消费裁定节（预绑定，默认消费；偏离须 ledger Ruling）

| 任务 | 预绑定组件（指令化注入摘录） | 裁定说明 |
|---|---|---|
| T1 | `redis-patterns`、`postgres-patterns`、`golang-patterns` | **U-M1-02 剔除的 `redis-patterns` 在本单元复活**（零 Redis 裁定已由 R1 撤销）；信号量/并发纪律 |
| T2 | `tdd`、`go-test`（横切基线，覆盖 T2–T6 全部 TDD 循环） | WS 库接入/语义适配口径（close code / 读限映射表驱动）；二进制边界 |
| T3 | `security-review`、`error-handling`、`redis-patterns` | WS 鉴权检查表（首帧/4401/防探测）+ TTL 语义 |
| T4 | `postgres-patterns`、`golang-patterns` | 条件 UPDATE 乐观并发 + 索引 + 状态机表驱动 |
| T5 | `security-review`、`error-handling` | 四重校验顺序、409 时点、限流接线 |
| T6 | `error-handling`、`postgres-patterns` | 信封一致化 + 聚合查询索引 |
| T7 | `verification-before-completion` | 新鲜实测证据纪律（45 s 实录必须真等一次） |

阶段级：`code-review`/`go-review`（审查面 constraints 进审查包）、`systematic-debugging`（失败时触发）、`api-design`（plan 期已消费）。

### 风险登记

| 风险 | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| **Argon2id 64 MiB × 并发 verify 内存放大** | 高并发 `/pair` 键校验 | OOM（CI runner 7G） | 可逆 | **本单元兑现**：`MaxConcurrentVerify=4` 信号量（Task 1，`derive` 唯一接线点，先于 `/pair` 消费路径）；T1 白盒测试断言上限；U-M1-06 公网暴露前复核 |
| **WS 库接入风险（nhooyr 归档→coder/websocket 续作）** | 库归档/API 漂移 / 语义映射错位（close code、读限） | 连接异常断开、潜在语义偏差 | 可逆 | `internal/ws` 接口隔离（薄适配 + 语义适配测试 T2 + `-race`）；**风险留痕**：SRS §6.7 :2155 指定 `nhooyr.io/websocket` 已归档，本单元按 R-CONTRACT-3 采纳其维护续作 `coder/websocket`（Q5 裁定项）；逃逸 = 回退自实现 `internal/ws`（接口不变，零涟漪） |
| 45 s 判定漂移（轮询粒度 / 常量被「统一」） | 实现改 ticker / 常量改动 | 违反 AC-04（端到端 >48 s） | 可逆 | Review Focus 1 双向哨兵测试（`PresenceTTL==45s` 且 `HeartbeatInterval==15s`）+ 门证据真实 45 s 实录 |
| prefix 全局扫描的 Argon2 放大面 | 同 prefix 候选行数增长（攻击者大量建键） | `/pair` 单请求 CPU 放大 | 可逆 | receiver 维 + IP 维限流 + 信号量三重约束；挂起⑮（触发器 = 压测单元；逃逸 = prefix 宽度 4→6） |
| 单实例假设（进程内 Hub/订阅表） | 水平扩展部署 | 跨实例信令丢失（`pair.request` 投递 0 条） | 可逆 | 单实例为 SRS §7.1 初期形态；`hub.Send` 返回 0 时记 warn 日志（不静默）；挂起⑨（触发器 = 扩展形态落地） |
| `sessions` 表膨胀（pending 未清 / 终态堆积） | 长期运行 | 慢查询 | 可逆 | sweeper 三桶 + 三索引；终态行清理触发器 = M5 压测 |
| `RECEIVER_OFFLINE` 的 `last_seen_at` 承载位与 SRS 示例不一致 | 客户端按 SRS 顶层读 | 客户端解析失败 | 可逆 | A8① 提案登记 + 门证据注明；物理回写 M1 收口 |
| 远端主机端口冲突（新增 6379） | T7 | compose up 失败 | 可逆 | 附录核对清单含 6379；冲突则改映射并记 Ruling |
| goose v3 迁移摩擦（0002） | T4 | 延期 | 可逆 | 兜底：手写 forward-only runner + ledger Ruling（沿用 U-M1-02 兜底） |

## §12 开放问题节（每条：问题 / SRS 依据两侧 / 编排骨牌建议 + 默认执行路径）

| # | 问题 | 依据（两侧） | 建议 + 默认执行路径 |
|---|---|---|---|
| Q1 | 跨实例信令通道（Redis Pub/Sub vs 进程内 Hub） | SRS §7.1 :2168 初期单实例 / 扩展形态无状态水平扩展 | **建议进程内 Hub**（本单元）；默认路径 = 进程内；触发器 = 水平扩展落地（挂起⑨） |
| Q2 | `fixed` 密钥可否被 `Consume` 消耗（R3/挂起⑤⑥） | SRS §6.1.1 :1681、:1683「长期有效」+「记录最近 N 次使用」⇒ 多次可用；§6.1.2 仅 temp 标「单次有效」 | **SRS 已明确定义 → 已写死**：fixed 永不消耗（`/pair` 与 accept 路径对 fixed 均只 `VerifyPlaintext`）；temp 仅在 accept 消耗。无开放问题 |
| Q3 | `challenge` 的 401 是否纳入 IP 维 `Record`（R4） | SRS :1729 全局限流 = receiver 维 10/60s；REVISION v1.1 ⑥「认证失败纳入 §2.3 限流」；U-M1-02 现状 = 不 Record（`devices.go:208` 注释留痕） | **建议不收紧**（IP 维已全计数覆盖高频尝试，401 计数只增噪声且涟漪 U-M1-02 限流测试）；默认路径 = 不收紧（Task 1 ⑦ 只补注释）；若裁定采纳 → Task 1 ⑦ 的 if 分支 |
| Q4 | WS 是否额外接受 `device_token` Bearer 作凭证（R5） | 契约 §1 :26 + SRS :2106 双侧明示「首帧设备签名」；无 JWT 通路 | **建议不额外接受**（契约 R-CONTRACT-1 优先；多凭证面 = 多攻击面）；默认路径 = 仅设备签名 |
| Q5 | WS 依赖：自实现 vs `nhooyr.io/websocket`（SRS §6.7 指定） | SRS §6.7 :2155 明示 `nhooyr.io/websocket` / 编排 R-CONTRACT-3「零新增依赖仅 go-redis」 | **建议按 R-CONTRACT-3 自实现**（依赖面最小、客户端非浏览器、可测性高）；默认路径 = 自实现；逃逸 = 加依赖 + 替换 `internal/ws` 实现（接口不变，零涟漪）。**R-Q5 已裁定采纳 coder/websocket，本行默认路径作废** |
| Q6 | 鉴权成功回执帧（A2） | 契约 §4.1 只规定失败 close 4401；成功无定义 | **建议本期不实现**（避免自造事件名）；默认路径 = 不实现；若编排命名后放行 → Task 3 追加一帧 |
| Q7 | `paused → connecting` 边是否存在（**R-Q7 撤销原裁定**） | SRS mermaid 边表 :1651 只有 `paused → transferring`（:1652 为 `paused → abandoned`）；起草期所引图注 :1665 的「恢复路径」句经 grep 证伪（:1665 实为「两个新增状态的含义（C8）」，无该句——起草者误引） | **R-Q7 撤销原裁定**：边集 = SRS 边表 :1635-1662 的 23 条转移逐字；`paused → connecting` 边不存在，本行原默认路径作废（Task 4 边表用例按 23 条登记） |
| Q8 | `/pair` 请求体 `device_id` 语义（发送端自报 vs 接收端 id） | SRS :2045 示例有该字段但无语义定义；`/pair/prepare` 请求仅 `{key}`（:1577） | **建议不参与判定**（prefix 全局解析，两种解读行为一致）；默认路径 = R-PAIR-KEYSCOPE；物理回写 M1 收口 |
| Q9 | 客户端驱动的暂停（`transferring → paused` 的「用户暂停 / 网络中断」）无契约入口 | SRS :1650 有三个触发器 / 契约 §3.6 无 pause 端点、WS 无入站 pause 事件 | **建议登记契约缺口**（不私造端点/事件名）；默认路径 = 本单元只实现「接收端离线」触发器；触发器 = M2 暂停 UI 落地时补 REVISION（挂起⑪） |
| Q10 | `RECEIVER_OFFLINE` 的 `last_seen_at` 承载位 | SRS :2074-2079 示例置于顶层 / 契约 §2.1 信封 `{error,message,details,request_id}` | **建议 `details.last_seen_at`**（契约优先，R-CONTRACT-1）；默认路径 = details；A8① 登记 |
| Q11 | WS 是否做 Origin 白名单校验 | SRS/契约静默 | **建议不校验**（设备签名鉴权，无环境凭证）；默认路径 = 不校验；若编排要求 → 加 env `AEROFOLD_WS_ALLOWED_ORIGINS`（默认空 = 不校验） |
| Q12 | prefix 全局扫描候选行数上界（DoS） | SRS 静默；MVP <500 活跃设备 | **建议本期接受**（限流 + 信号量三重约束）；默认路径 = 4 字符 prefix；触发器 = 压测单元（挂起⑮；逃逸 = 4→6 字符） |

## §13 起草期自审（Step 1 执行追踪式自审留痕）

- **逐字面核查（规则 A）**：本 plan 中被逐字交付的字符串 = 7 出站事件名、1 入站事件名、13 状态名、23 边描述、错误码 11 个（`RECEIVER_OFFLINE`/`KEY_INVALID`/`KEY_EXPIRED`/`KEY_ALREADY_USED`/`SESSION_NOT_FOUND`/`SESSION_STATE_CONFLICT`/`CONFIRM_TIMEOUT`/`RATE_LIMITED`/`VALIDATION_FAILED`/`DEVICE_AUTH_FAILED`/`INTERNAL_ERROR`）、close code 2 个、常量表 20 行——**已逐条回到 md 行号核对**（见「选材出处」行与常量表出处列），全部命中契约 §2.2 或 SRS 原文；无自造码、无自造事件名。
- **数值唯一出处核查**：45 与 15 的常量定义只在常量表两行（`PresenceTTL` 由 `HeartbeatInterval × MissedHeartbeatWindows` 派生）；字面数值另见：① 正文口径说明（对齐快照 F1、Review Focus 1 的「15 s × 3 = 45 s」推导）；② 测试断言与门证据期望值（`PresenceTTL == 45*time.Second`、`HeartbeatInterval == 15*time.Second`、45 s 实录 `t1 - t0 ∈ [45, 47] s`）——按 R-CONTRACT-4 豁免句（断言即文档）不计为第二出处；`session.SweepInterval` 与 `presence.HeartbeatInterval` 同值但已在常量表显式登记为两个独立语义常量（防 reviewer 误判为口径漂移）。
- **行号纪律（规则 G）**：本 plan 不出现「第 N 行」型导航指令；所有 SRS/契约引用为**只读文件**的行号（不因编辑而漂移），代码定位一律用符号名/文件路径（如 `challengeHandler`）。
- **任务序无前向依赖核查**：T1（Redis/信号量）→ T2（库接入/语义适配）→ T3（WS 端点，经 `OnPeerOffline` 钩子与 session 包解耦）→ T4（session 包）→ T5（/pair，消费 `session.Create` + `hub.Subscribe`）→ T6（会话端点 + sweeper + 钩子实现注入）→ T7。逐任务核对了「每个 Consumes 项的产出任务序 < 本任务序」。
- **负向断言覆盖（规则 H）**：本单元七处「该消失/不该出现」均有负向断言——① 响应体不含自造事件名（T3 白名单枚举）；② 409 路径 `sessions` 零新行（T5）；③ `/pair` 后 `used_at IS NULL`（T5）；④ fixed 直通响应不含 `"state"` 键（T5）；⑤ accept 败者 state 仍 `pending`（T6）；⑥ `prepare` 响应不含 `plaintext`/`device_token`/`session_id`（T5）；⑦ 45 s 哨兵双向（`PresenceTTL==45s` 且 `HeartbeatInterval==15s`，T3）。
- **待裁定项不阻塞核查**：Q1–Q12 每条均有「默认执行路径」，任务块**不含**任何「等裁定」步骤；R4（Q3）的采纳分支已收窄为 Task 1 ⑦ 的一个 if 子步骤，且默认路径（不采纳）下该步退化为一行注释。
- **跨任务签名一致性**：`ws.Clock`/`presence.Service`/`session.Service`/`Hub`/`Outbound`/`keys.PrefixCandidates` 在 §6 定义一次，T1–T6 的 Interfaces 引用同一签名；`pairDeps`/`sessionDeps`/`wsDeps` 三结构体为 HTTP 层聚合，不跨包泄漏。
