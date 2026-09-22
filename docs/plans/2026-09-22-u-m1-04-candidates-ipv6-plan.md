# U-M1-04 Plan — 候选交换、地址过滤与 IPv6 埋点（plan v2）

> 预算 72000s；级别 L（plan + 双声部 ritual + coding-forge）。
> 依赖：U-M1-03（complete，@740e2bd）。分支基线：2026-09-22-u-m1-04-candidates-ipv6（自 740e2bd 切出）。
> SRS = docs/AeroFold-需求规格与技术架构方案.md（行号 v0.5 版本）；零新错误码（R-CONTRACT-1 延续，本单元用 VALIDATION_FAILED(400)/SESSION_NOT_FOUND(404)/SESSION_STATE_CONFLICT(409)/INTERNAL_ERROR(500)，全部在契约 16 码内）。
> 兑现挂起：⑩（files 表+端点/connect.*/进入触发点）、⑭（transfer_events.file_id FK）。
> v2 = 双声部 ritual 27 项收编（声部 A：3C+8I+9M；声部 B：5I+2M；裁定见 §3 与文末收编块）。

## §1 单元目标（M1 草案行逐字）

`connect.candidates`（Trickle 语义、候选上限 24、`ipv6_enabled=false` 时不含 ipv6 项）+ Teredo/6to4 幽灵地址过滤 + NFR-2.11「地址可得 vs 入站可达」两口径埋点。验收锚 AC-26（服务端侧）。

服务端交付边界（与 U-M1-03 同口径）：M1 无客户端——「客户端上报」由 curl/wsprobe 扮演；服务端做**转发、过滤、落库与埋点**，不做连通性探测（探测是客户端 FR-8.13 职责）。

## §2 Global Constraints

- D1 事实源：状态只认落盘文件；D2 程序层只编排；D3 证据齐才迁移；D4 不折叠停止点。
- R-CONTRACT-1 延续：错误码字面值只取契约表 16 码（含 INTERNAL_ERROR——u02-api-contract.md:61 在册）。
- R-CONTRACT-2 延续：WS 出站事件名逐字。本单元新增 2 个出站事件（§4 逐字），入站保持 1 个（device.online）不变——candidates/path/resume-state 全走 REST（SRS :2023-2027 端点表逐字）。
- 状态机闭世界：只允许 23 边集内迁移（Can 谓词 + 条件 UPDATE，U-M1-03 判例）；`paused→connecting` 不存在（R-Q7 撤销裁定钉死）。
- 当事方 404 口径：非当事方访问会话资源 → 404 `SESSION_NOT_FOUND` 不泄露存在性；**角色不符的同理**（sender 调 resume-state → 404，B6/R-B6）。
- 前提：单实例（挂起⑨）；本机无 Docker——集成测试真跑在 CI 与 ecs-prod；零 sleep（fakeClock）。

## §3 执行期裁定（Q1-Q11；v2 已回填双声部结论）

- **Q1 candidates 存储形态**：SRS §6.4 无 candidates 表（schema 权威）。裁定 = **进程内存储**（per-session per-party，RWMutex，随会话终态清理），登记与挂起⑨同源的局限（重启丢失、多实例不可用——候选是瞬态转发数据，客户端 Trickle 会重报）。
- **Q2 Trickle 上限 24**：per (session, 上报方) 累计 24 条（**去重键 = type+ip+port，重复保留首条**——R-M1）；超限批 → 400 `VALIDATION_FAILED` details.fields=["candidates"]。常量 `MaxCandidatesPerParty=24` 唯一出处 §5（数值另有 SRS FR-8.16 :324 与 config :2452 `candidate_max_count=24` 双证）。
- **Q3 resume.state（v2 事实更正，R-C1）**：SRS **§6.6 :2136 已有该事件行**（v1 误判漏列——起草时只查到 :2130）：`resume.state | R→C→S | {file_id, contiguous_offset, bitmap_ranges, verified_ok}，转发给发送端用于计算缺失分片`。实现按 :2136 载荷四键 + 服务端转发补 `session_id` 键（两处 SRS 均无该键，补键登记 REVISION v1.3 A1 修正式）；REST 请求体同含 `verified_ok`（bool，客户端自证位图完整性）。原 A1「补表」提案撤销。
- **Q4 path 上报当事人范围**：双当事方均可上报，后写覆盖列值（成本归因以最终值为准）。
- **Q5 进入触发点精确映射**（23 边集内，逐边已对 state.go edges 核实）：
  - `POST candidates`：state==accepted → `Transition(accepted→connecting)`（幂等：已 connecting 不动）；connecting → 无迁移；其余 → 409。
  - `POST path`：connecting → `Transition(connecting→transferring)` + 写列；transferring → **仅写列**（后写覆盖，无迁移无事件）；paused → `Transition(paused→transferring)`（FR-4.6e 触发点）+ 写列；accepted → 409（**无 accepted→transferring 边**——未报候选不得建链完成）；其余 → 409。
  - `POST resume-state`（接收端专属，sender → 404）：paused → `Transition(paused→transferring)` + 转发；connecting/transferring → 仅转发；其余 → 409。
  - 迁移冲突（条件 UPDATE 0 行）→ 409 `SESSION_STATE_CONFLICT`，已生效副作用不回滚（U-M1-03 Consume 判例延续）。
- **Q6 幽灵地址过滤（v2 单一规则，R-I4/R-M7）**：**任何 type 的 IPv6 候选一律要求** `netip.Addr.Is6()` 且属 GUA `2000::/3`（数学上已隐含排除 ULA fc00::/7、fe80::/10、loopback、组播、IPv4-mapped），再显式剔除 Teredo `2001::/32` 与 6to4 `2002::/16`；**ISATAP 服务端不滤**（GUA 前缀 ISATAP 归客户端 FR-8.13 探测职责，豁免登记）。IPv4 规则：`lan` 允许私网 IPv4（RFC1918）+ 公网 IPv4；`ipv4_srflx`/`relay` 须公网 IPv4（非私网/环回/组播）。违规条目**剔除该条不拒整批**（Trickle 语义）+ `slog.Warn`（不含地址值）+ `CountGhostFiltered(n)`。
- **Q7 NFR-2.11 埋点载体**：prometheus 三计数器（obs 包注册，NFR-5.2 面板）：
  - `aerofold_sessions_ipv6_candidates_total`（口径①「IPv6 地址可得」= 首次出现有效 ipv6 候选的会话数；由 `Store.Add` 返回 `firstIPv6` 触发，per session 恰一次）
  - `aerofold_sessions_ipv6_established_total`（口径②「入站实际可达」= **本次 path_type==ipv6 且 prevPathType != "ipv6"**（R-B3 近似会话级去重；病态翻转多计可接受，REVISION 注记））
  - `aerofold_candidates_ghost_filtered_total`（被剔幽灵/ipv6_enabled 剔除条数）
  - 落库事实（sessions.path_type）本身可 SQL 裁决（D15 数据源）；counter 只做运行时面板。
- **Q8 files 行创建时点**：`/pair` 成功建会话后**同请求内、推送之前**插入 files 行（`rel_path/size/hash` 来自 pair 请求逐字，`hash_algo` 默认 `blake3`、`state=pending`、`transferred_bytes=0`；mime 请求体无 → NULL）；fixed 直通与 pending 两路径同 Behavior；`CreateForSession` 失败 → 500 `INTERNAL_ERROR` **且不推送**（I6 裁定：不可逆副作用排在前，对齐 accept Consume 判例；接收端未获通知由发送端 GET /sessions/{id} 对账或重建会话兜底）。
- **Q9 candidates GET 响应形状**：`{"candidates":[{type,ip,port,priority}]}`（对端累计列表，按上报序去重）+ REVISION v1.3 提案。
- **Q10 候选项校验两级分离（v2 重排，R-I3）**：shape 级（`type ∈ lan|ipv4_srflx|ipv6|relay`、`ip` netip 可解析、`port` 1-65535、`priority` 非负 int）任一非法 → 400 `VALIDATION_FAILED` **整批拒**；过滤级（Q6 幽灵 + R-B1 ipv6_enabled）只剔条不拒批。**shape 校验先于 Filter**（Filter 假定可解析）。
- **Q11 ipv6_enabled 服务端化（v2 新增，R-B1）**：`POST candidates` 请求体增可选字段 `ipv6_enabled`（bool，缺省 true）；为 false 时服务端剔除批内 type=ipv6 条目（与 Q6 剔除同口径：warn + `CountGhostFiltered`，不拒批）——草案行「ipv6_enabled=false 时不含 ipv6 项」的服务端可观测实现；SRS REST 体未定义该字段（:2116 为客户端行为语义），服务端化迁移登记 REVISION v1.3 提案。

## §4 契约形状（逐字）

### REST 端点（均 Bearer；会话当事方校验 partyOr404；限流：POST candidates/path = IP 维 Check 前置 + 成功 Record（R-I7）；GET candidates/resume-state 之外的 GET 不限流——与 sessions 组既有端点一致）

| 端点 | 请求体 | 成功响应 | 状态门槛（Q5） |
|---|---|---|---|
| `POST /api/v1/sessions/{id}/candidates` | `{"candidates":[{type,ip,port,priority}], "ipv6_enabled":true?}`（1-24 条/批） | `200 {}` | accepted/connecting |
| `GET /api/v1/sessions/{id}/candidates` | — | `{"candidates":[...]}`（对端累计；**全状态可拉，终态经 Drop 返回空列表**——R-C3） | 无（当事方即可） |
| `POST /api/v1/sessions/{id}/path` | `{"path_type":"lan\|ipv4_punch\|tcp_punch\|ipv6\|relay","measured_mbps":N?,"selected_reason":"fastest\|relay_faster_than_direct\|strict_direct\|health_prior\|only_available"?}` | `200 {"state":"<迁移后状态>"}` | connecting/transferring/paused |
| `POST /api/v1/sessions/{id}/resume-state` | `{"file_id":"...","contiguous_offset":N,"bitmap_ranges":[[idx,crc32c],...],"verified_ok":bool}`（:2136 逐字键名 + 补 session_id 于 WS 载荷） | `200 {}` | paused/transferring/connecting |
| `POST /api/v1/sessions/{id}/files`（R-C2 新增认领） | `{"files":[{rel_path,size,hash?}]}`（1-9 条/批，MaxBatchFiles 复用） | `200 {}` | accepted/connecting/transferring（元数据声明） |

- path 枚举值 = `:1901 sessions.path_type 列注释 + 0002 迁移列注释`逐字（**注意 SRS :2025 写 `udp_punch` 与 :1901 `ipv4_punch` 系 SRS 内部不一致**，REVISION v1.3 A5 登记建议统一 ipv4_punch——本单元按已建迁移取 ipv4_punch）。`measured_mbps`/`selected_reason` 可空（不覆盖对应列）；`path_type` 必填且 ∈ 5 值。
- resume-state `bitmap_ranges` 长度 ≤ `MaxResumeBitmapRanges=4096`，超限 400 `VALIDATION_FAILED` details.fields=["bitmap_ranges"]（B4 落点）；`file_id` **M1 不查表校验**（纯转发语义，M2 收紧登记）。
- resume-state 限流：receiver 维 Check/Record 对齐 **pairHandler KindReceiver 口径**（R-M5 更正判例引用）；candidates POST 失败路径计数对齐 pairHandler 两路全计数口径。

### WS 出站事件（信封 {type,seq,ts,payload} 不变）

| 事件 | 方向 | 载荷（逐字键名） | 触发 |
|---|---|---|---|
| `connect.candidates` | C→对端 | `{"session_id","candidates":[{type,ip,port,priority}]}`（本批 kept 原文；**kept==0 不转发空批**，照常 200） | POST candidates 成功后转发（:2116 逐字） |
| `resume.state` | C→发送端 | `{"session_id","file_id","contiguous_offset","bitmap_ranges","verified_ok"}` | POST resume-state 成功后转发（:2136 逐字 + 补 session_id，R-C1） |

`pair.accepted` 的 `candidates` 字段保持 `[]`（真实候选经 connect.candidates 交换，U-M1-03 判例不变）。

### DDL（0003_files.sql，goose）

- `CREATE TABLE files`（SRS :1972-1983 逐字列；`id UUID` → `file_id TEXT PRIMARY KEY`（R-ID-FORM 判例延续，**ID 格式 `file_` + 22 字符 base64url，NewID 归 internal/files**——R-M3）；`session_id TEXT NOT NULL REFERENCES sessions(session_id) ON DELETE CASCADE`；`hash_algo TEXT NOT NULL DEFAULT 'blake3'`；`state TEXT NOT NULL CHECK (state IN ('pending','transferring','verifying','completed','failed'))`；`upload_id TEXT`（U-M1-05 tus 用，本单元只建列））。不加 (session_id, rel_path) 唯一约束（SRS schema 逐字；重复 rel_path 允许，M1 无害）。
- 挂起⑭兑现：`ALTER TABLE transfer_events ADD CONSTRAINT fk_transfer_events_file FOREIGN KEY (file_id) REFERENCES files(file_id) ON DELETE SET NULL`（0002 该列 TEXT 可空——类型匹配、SET NULL 前提满足）。
- 索引：`CREATE INDEX idx_files_session ON files(session_id)`。

## §5 常量与命名（唯一出处）

- `MaxCandidatesPerParty = 24`（**internal/candidates/store.go 导出——终审勘误**：v2 写 httpapi/candidates.go，实落 store.go；累计上限由 Store.Add 内聚执行、依赖方向 httpapi→candidates 不可逆，单批校验引同常量保持单一事实源）
- `MaxResumeBitmapRanges = 4096`（httpapi/sessions.go；B4 校验落点 = Task 3 ②）
- 过滤规则常量：GUA `2000::/3`、Teredo `2001::/32`、6to4 `2002::/16`、RFC1918 三段（internal/candidates/net.go 表驱动 + 每条一测；ISATAP 豁免注释登记）
- `file_` ID 前缀（internal/files.NewID，R-M3）
- prometheus 计数器：`aerofold_sessions_ipv6_candidates_total` / `aerofold_sessions_ipv6_established_total` / `aerofold_candidates_ghost_filtered_total`（obs/metrics_business.go，MustRegister 经 sync.Once 幂等）
- 去重键：candidates = type+ip+port（保留首条，R-M1）

## §6 新增/扩展签名（跨包导出按 U-M1-03 SessionDeps 判例）

```
internal/candidates:
  Candidate{Type, IP string; Port int; Priority uint32}
  Store: New() / Add(sessionID, partyID string, batch []Candidate) (added int, firstIPv6 bool, err)
        / Peer(sessionID, partyID string) []Candidate   // 对端列表（去重累计）
        / Drop(sessionID string)                         // 终态清理，幂等
  Filter(batch []Candidate) (kept []Candidate, ghost int)   // Q6；纯函数表驱动；前置=已过 shape 校验
internal/files:
  InputFile{RelPath string; Size int64; Hash string}        // R-M2
  Service: NewID() string
           CreateForSession(ctx, sessionID string, in []InputFile, now) error
internal/session（R-I2 新增——Task 3 认领）:
  Service.ReportPath(ctx, sessionID, pathType string, mbps, reason *string, now)
      → (Record, prevPathType string, err)
      // 事务内：读行 → 按 Q5 分支（connecting→transferring 迁移 / transferring 仅列更新 / paused→transferring 迁移 /
      // 其他态 ErrConflict）→ 条件 UPDATE（状态+path_* 列同语句）→ 真迁移才写 transfer_events → 返回迁移后行 + 旧 path_type
internal/httpapi:
  pairDeps.Files *files.Service（R-I5：Task 1 装配）
  sessionDeps.Candidates *candidates.Store（Task 3 装配）
internal/obs:
  CountIPv6CandidateSession() / CountIPv6Established() / CountGhostFiltered(n int)   // sync.Once 注册
```

## §7 状态迁移与数据写入时序（v2 修正序；Task 3 实现契约）

1. **POST candidates**：decode → party → 状态门槛**读取**（Q5；不迁移）→ **shape 校验（Q10，先于 Filter）** → **Filter（Q6 幽灵 + Q11 ipv6_enabled 剔除）** → `CountGhostFiltered(ghost)` + slog.Warn（有剔除才打）→ `Transition(accepted→connecting)`（仅 accepted 时；冲突 409）→ `Store.Add`（去重+上限 Q2；超限在 Add 前按批校验）→ `firstIPv6 → CountIPv6CandidateSession()` → kept>0 时 `hub.Send(peer, "connect.candidates", batch)`（0 投递 warn 既有口径）→ Record(IP) → 200。
   - **不可逆排序纪律（R-I3）**：400（shape/上限）不得留下状态迁移或计数——全部校验先于 Transition。
2. **POST path**：decode → party → `ReportPath`（Q5 分支在 session 包事务内，R-I2）→ `path_type==ipv6 && prevPathType!="ipv6" → CountIPv6Established()`（R-B3）→ 200 {"state": 迁移后状态}。
3. **POST resume-state**：decode → receiver 专属（sender → 404）→ bitmap_ranges 上限校验（B4）→ 状态门槛（Q5）→ `Transition(paused→transferring)`（仅 paused）→ `hub.Send(sender, "resume.state", ...)` → Record(receiver) → 200。
4. **POST /sessions/{id}/files**（R-C2）：decode → party → 批量上限（≤9）→ `UpsertMetadata`（plain INSERT）→ 200 {}。
5. **sweeper**：终态迁移后 `candidates.Store.Drop(sessionID)`（错误仅日志；Task 4 接线）。

## §8 Task 分解

### Task 1 — 0003 迁移 + files Service + /pair 落 files 行 + POST files 端点（挂起⑩⑭）
① `internal/store/migrations/0003_files.sql`（§4 DDL 逐字；goose 首行规范）。② `internal/files/service.go`：`NewID` + `CreateForSession`（单事务批量 INSERT）+ `UpsertMetadata`（plain INSERT，供 POST files 端点）。③ **装配面（R-I5）**：pairDeps 增 `Files *files.Service`；router.Config 增 `Files`；router pair 组构造处传入；main.go 构造 files.Service 并注入。④ pair.go：两路径 Create 成功后、Subscribe/Send 前 `CreateForSession`（失败 → 500 INTERNAL_ERROR 不推送，Q8）。⑤ sessions.go 增 `POST /sessions/{id}/files` handler（§4 表逐字；partyOr404；accepted/connecting/transferring 门槛，其余 409；上限 9 → 400）。⑥ router.go sessions 组挂载。⑦ 集成测试：/pair 后 files 行数与载荷逐字（fixed/temp 两路径）、hash_algo 默认 blake3、FK 生效（transfer_events 合法 file_id 插入成功 / 野值被拒）、POST files 端点落行与 409/404 负断言。commit `feat(server): files 表迁移、/pair 落文件行与元数据声明端点（挂起⑩⑭）`。

### Task 2 — candidates 包（Store + Filter）+ obs 计数器
① `internal/candidates/store.go`（Q1：map+RWMutex+per-party 去重键 type+ip+port 保留首条+累计上限+firstIPv6 一次性标记+Drop 幂等；Add 签名含 firstIPv6）。② `internal/candidates/net.go`（Q6 表驱动 Filter：GUA 前置 + Teredo/6to4 显式剔 + IPv4 私网/公网规则；ISATAP 豁免注释；前置=已过 shape 校验）。③ obs `metrics_business.go`（Q7 三计数器 + sync.Once MustRegister）。④ 单测：Filter 全幽灵族逐项（AC-26：fe80::/10、2001::/32、2002::/16、ULA fd00::/8、loopback、组播、IPv4-mapped 负断言 + 2000::/3 GUA 正例 + lan 私网 IPv4 正例 + ipv4_srflx 私网负例）+ Store 上限 24/去重/Drop/firstIPv6 一次性/并发（-race）+ obs sync.Once 重复调用不 panic。commit `feat(server): 候选存储与幽灵地址过滤（AC-26 服务端侧）`。

### Task 3 — 四端点 + ReportPath + 状态触发点 + WS 转发（本单元核心）
① candidates.go：POST/GET handler（§4 表逐字 + §7 时序 1 + Q2/Q9/Q10/Q11）。② session 包：`Service.ReportPath`（R-I2 签名与事务语义；Q5 分支；`connecting→transferring`/`paused→transferring` 迁移写 transfer_events、transferring 仅列更新）+ 单测（分支矩阵 + 并发迁移 -race）。③ sessions.go 增 pathHandler / resumeStateHandler / filesUpsertHandler（§4 表逐字 + Q4/Q5 + §7 时序 2/3/4；bitmap_ranges 上限校验；resume-state receiver 专属 sender→404；限流 R-I7/R-M5 口径）。④ router.go：sessions 组挂载四路由 + sessionDeps 增 Candidates（挂载前置 Candidates 非 nil，缺一不挂口径）+ main.go 构造注入。⑤ 集成测试（真 PG+Redis+fakeClock 零 sleep）：accepted→connecting（candidates 后状态翻转）→connecting→transferring（path 后）全链；paused+resume-state→transferring（FR-4.6e 逐字）；paused+path→transferring；transferring+path 仅列更新无新 transfer_event；accepted+path→409 负断言；pending+candidates→409；shape 非法批 400 **且零迁移零计数**（R-I3 成对断言）；非当事方→404；sender 调 resume-state→404；对端双端收 connect.candidates/resume.state（WS 帧逐字载荷含 verified_ok/session_id）；GET 返回对端列表（含全状态可拉）；上限 24 第 25 条→400；幽灵族剔除不拒批 + `CountGhostFiltered` 差值断言（testutil.ToFloat64 前后差，R-M8）；ipv6_enabled=false 剔除 ipv6 条目；ipv6 两口径计数器差值各恰一次。commit `feat(server): 候选交换/path 上报/resume-state 端点与建链触发点`。

### Task 4 — sweeper 清理接线 + wsprobe 扩展
① sweeper.go 终态迁移后 `Drop(sessionID)`（§7 时序 5；错误仅日志）。② wsprobe 增 `-post-candidates/-post-path/-post-resume` 一次性上报 flags（实录用；仍非生产路径）。③ 集成测试补：会话 expired 后 `Peer` 返回空列表（Drop 生效；GET 全状态可拉语义下返回空——R-C3 一致面）。commit `feat(server): 候选缓存终态清理与 wsprobe 实录扩展`。

### Task 5 — 编排者亲自：push/CI 分诊（workflow_dispatch）→ ECS 部署 → 实录链 → 门证据 u04-candidates-ipv6.md → K21 result
实录链：双端建会话（temp 全链）→ A/B 交替 POST candidates（含幽灵地址批 + ipv6_enabled=false 批——断言转发载荷无幽灵项/无 ipv6 项）→ GET 对端候选 → POST path（ipv6 场景断言 counter 差值与 GET state=transferring）→ paused 会话 resume-state → 发送端收 resume.state 帧（verified_ok/session_id 逐字）→ AC-26 五前缀逐字实录。脱敏红线同 U-M1-03。

## §9 测试与验证期望（全 Task 通则）

- 每任务：`go build ./... && go vet ./... && go vet -tags=integration ./... && go test ./... -count=1 && gofmt -l .`（server/ 下）零输出；涉并发包加 `-race`；集成测试真跑在 CI（workflow_dispatch）。
- TDD：先红（具名 undefined / 断言失败）后绿；测试文件与实现同 commit。
- 禁绝对行号引用 SRS（规则 G）；负断言 + 对称哨兵成对（规则 H）。

## §10 风险表（终审评估输入）

| 风险 | 触发 | 影响 | 缓解 |
|---|---|---|---|
| /pair 建 files 行失败不回滚 | DB 抖动 | 500 + 会话行已建 + 接收端未获通知 | 发送端可 GET /sessions/{id} 对账或重建会话；warn 日志（R-I6 改写） |
| 候选内存存储重启丢失 | 进程重启 | 对端 GET 空列表 | Trickle 客户端重报；挂起⑨ 同源 |
| path 双方后写覆盖竞争 | 双端并发上报 | 归因列非最终值 | M1 接受；M5 体检/择优再收紧 |
| transition 冲突不回滚 | 并发状态迁移 | 409 幂等重试 | U-M1-03 判例；条件 UPDATE 原子 |
| prometheus counter 重复注册 | 测试重复 init | panic | obs 包 sync.Once 单例 |
| ipv6 口径②病态翻转多计 | lan→ipv6→lan→ipv6 | counter 高估 | 近似去重登记 REVISION 注记；SQL 面（sessions.path_type）可纠 |

## §11 REVISION v1.3 提案（本单元新增；M1 收口物理回写）

- A1: `resume.state` 载荷键 = :2136 四键逐字 + 服务端转发补 `session_id`（SRS 两处均无该键；v1 误判「§6.6 漏列」已撤销——声部 A C1 证伪）。
- A2: `GET /sessions/{id}/candidates` 响应形状 `{"candidates":[...]}` + **全状态可拉**（终态返回空列表）（SRS 未给）。
- A3: `MaxResumeBitmapRanges=4096` 防炸上界（SRS 静默）。
- A4: 候选服务端存储 = 进程内（单实例局限与挂起⑨同源）。
- A5: SRS :2025 `udp_punch` 与 :1901/0002 `ipv4_punch` 内部不一致，建议统一 `ipv4_punch`（本单元按迁移取值）。
- A6: `POST candidates` 请求体增可选 `ipv6_enabled`（缺省 true；:2116 客户端行为语义的服务端化迁移——Q11）。
- A7: `POST /sessions/{id}/files` 响应形状 `200 {}` + 重复 rel_path 允许（SRS 未给响应；plain INSERT 语义登记）。

## §12 双声部收编留痕（v1 → v2）

- 声部 A（plan-reviewer，agent_c5ff5bb9）：3 Critical（C1 resume.state 实在 :2136 含 verified_ok——v1 误判漏列；C2 POST files 实在 :2031——v1 假前提裁掉；C3 Task4 测试与 GET 门槛矛盾）+ 8 Important（I1 引用锚/SRS 不一致漏登、I2 ReportPath 载体缺失、I3 时序双缺陷、I4 lan-ULA 两读、I5 装配面无人认领、I6 500-推送矛盾、I7 限流维度逃逸句、I8 Add 签名断链）+ 9 Minor。全部采纳：C1→Q3 更正+载荷补键；C2→Q8 域增 POST files 端点（Task 1 ⑤）；C3→GET 全状态可拉；I1→A5 登记；I2→§6 ReportPath+Task 3 ②；I3→§7 时序重排+kept==0 裁定；I4→Q6 单一规则；I5→Task 1 ③ 装配步骤；I6→Q8 时序钉死+风险表改写；I7→§4 限流行；I8→Add 三返回值；M1-M9 全落（去重键/InputFile/file_ 前缀/INTERNAL_ERROR 入清单/判例引用更正/gofmt -l ./ISATAP 豁免/counter 差值断言/file_id 不查表登记）。
- 声部 B（voice-b r1，agent_b9026cef）：5 Important + 2 Minor。全部采纳：B1→Q11 ipv6_enabled 服务端化 + A6 提案；B2→§7 时序 2 按 Q5 分行（并入 R-I2 ReportPath 设计）；B3→口径②计数条件 prevPathType 判定；B4→bitmap_ranges 校验落点 Task 3 ② + 测试；B5→§7 时序 1 重排（并入 R-I3，CountGhostFiltered 调用步显式化）；B6→sender resume-state 404；B7→files.Service 独立定案。
- 零残留自检：§1 承诺五项（Trickle/上限24/ipv6_enabled 过滤/幽灵过滤/双口径埋点）× Task 落点逐一对应；REVISION A1-A7 与正文实现项一一对应；挂起⑩（含 :2031 端点更正）⑭ 均有兑现步骤。

## §13 终审登记（fresh agent，agent_28cf3e85，2026-09-22）

- **verdict: ✅ Approved**——0 Critical/Important；7 项遗留（a-g）全部 accept-defer（files 双 INSERT 体重复 / sweeper 测试 goroutine 收口整洁项 / teardown SASL 日志噪声 / measured_mbps 上界 / resume-state file_id 不查表 / §5 落点勘误（已改 §5）/ F-B 双调度断言无漏洞——行锁串行化钉死恰一次迁移）。
- **Minor-①（M2 backlog 登记）**：connecting 态会话无超时桶（Sweep 仅 pending/transferring/paused 三桶）——报过候选停在 connecting 的会话不入终态、候选缓存不 Drop（量级 ≤48 条/会话，与挂起⑨「重启丢失」同源，GET 语义内非违约；终态清理链本身完整）。connecting/accepted idle 桶属 SRS 超时表层裁决 → M2 backlog。
- **Minor-②（R-I3 例外注记）**：累计超限 400 可遗留 ghost 计数（CountGhostFiltered 按 §7-1 步序先于 Add；单批 400 先于一切副作用零计数——两形态分离：R-I3 括号句的「400 零计数」仅指单批 400）。语义无害（被剔条目确已过滤）；M2 若严格化可将计数移至 Add 之后。
- 完成闸 CI run 35728611433 @ 240a662 三 job 全绿（本登记仅文档，不触发 CI 复跑）。
