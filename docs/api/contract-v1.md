# AeroFold API 契约 v1.8（定版）

> 版本：v1.8（2026-10-03，PC-02 REVISION/MINOR：§3.6 candidates 载荷增可选 `probe_port`——体检探针端口随候选交换，1-65535 域校验入契；§3.9 新增 `POST /checkup/relay-offer`——体检伪会话票对端点，C9）
> 版本：v1.7（2026-10-03，PC-01 REVISION/MINOR：§3.6 resume-state file_id 查表收紧——M1 纯转发→归属校验，404/400 负例三入契）
> 版本：v1.6（2026-10-02，SEC-05 MINOR：§2.2 新增 AUTH_FAILED（服务间内部面）/§3.6 relay-usage recorded=false 权威取代行为注/新增 §3.10 internal relay-usage（服务间内部面，非客户端契约））
> 版本：v1.5（2026-10-02，SEC-02：§2.2 PAYLOAD_TOO_LARGE 语义扩展与新增 DEVICE_REVOKED/§2.3 IP 限额同步 200/§3.2 register 吊销语义）
> 版本：v1.4（2026-09-29，UR-05 MINOR：§3.6 completion 端点首载）
> 版本：v1.3（2026-09-28，UR-01 REVISION/MINOR：§3.8 /history 响应 schema 首载）
> 版本：v1.2（2026-09-26，U-C-01 REVISION/MINOR：§2.2 新增 IDEMPOTENCY_CONFLICT/§2.4 Idempotency-Key 实施状态翻正/§3 /sessions/{id}/path measured_mbps 上界）
> 基线：AeroFold SRS v0.7 §6.5 / §6.6 / §6.1 / §8.2；本文档为接口**规范源**，SRS §6.5/§6.6 降级为摘要——冲突以本契约为准（裁决 R-CONTRACT-1）。
> 两态标记：直接来自 SRS 的条目不带标记；本契约新增/补全的条目带【新增·G2】（用户裁定 2026-09-21）或【假设·验证=待】。
> 追溯：端点 → SRS ID 的映射见 §6 追溯矩阵。

> **出仓派生声明（2026-09-24，ADR-0002）**
> 本文件 = `.campaign/evidence/m0/u02-api-contract.md` 当前态的逐字固化（契约出仓，双线并行启动包主线步 1；裁定见 `docs/adr/ADR-0002-contract-export.md`）。**权威身份随本快照移交**：工程区内以本文件为契约权威副本，`.campaign/` 原件不动、降为历史证据；UI 线（aerofold-ui 程序）对本文件**只读**，漂移一律写 `docs/api/DRIFT-LOG.md`。

## 0. 版本与兼容性策略

| 项 | 约定 |
|---|---|
| 契约版本 | 独立于产品版本，SemVer：`MAJOR.MINOR`。MAJOR = 不兼容变更（删字段/改语义/改错误码含义）；MINOR = 兼容增量（加端点/加可选字段/加事件） |
| 路径版本 | URL 前缀 `/api/v1`；MAJOR 升级时升 `/api/v2`，v1 至少并行维护一个 MINOR 周期 |
| 客户端兼容 | 服务端必须忽略未知请求字段；客户端必须忽略未知响应字段与未知 WS 事件类型（健壮性原则） |
| 变更流程 | 契约修订走 campaign REVISION 模式（B4）：diff + revision_scope 涟漪 + 双声部审计后落账 |

## 1. 传输与鉴权

| 项 | 约定 | 来源 |
|---|---|---|
| 控制面传输 | HTTP/2 + TLS 1.3（后续可平滑升级 HTTP/3） | SRS §4.4 行 1338 |
| 实时通道 | `wss://<host>/api/v1/ws` | SRS §6.6 |
| 鉴权豁免 | 仅 `GET /health` 与 `POST /devices/register` 免鉴权 | SRS §6.5 |
| 设备鉴权 | **设备签名（Ed25519 挑战-响应）**：客户端对服务端下发的 nonce 签名，换取访问令牌；REST 携带 `Authorization: Bearer <device_token>` | SRS §6.1.3（票据换取） |
| 会话票据 | JWT（EdDSA 签名），有效期 10 分钟，绑定 `session_id` + `device_id`；仅对所属会话资源有访问权；过期后凭设备签名换新 | SRS §6.1.3 |
| WS 鉴权 | 连接首帧发送设备签名（同挑战-响应），鉴权失败即关闭（close code `4401`）【新增·G2 补 close code】 | SRS §6.6 |
| 密钥（业务） | 接收密钥（固定/临时）**仅用于配对握手**，不作 API 鉴权凭证；握手成功后会话票据接管 | SRS §6.1 |

## 2. 通用约定

### 2.1 错误信封（全接口统一）

```json
{
  "error": "MACHINE_READABLE_CODE",
  "message": "面向用户的可读描述",
  "details": { "任意补充字段": "可选" },
  "request_id": "srv-生成的请求 ID，排障用"
}
```

### 2.2 错误码表（全量入契，用户裁定 2026-09-21）

| 错误码 | HTTP | 语义 | 来源 |
|---|---|---|---|
| `RECEIVER_OFFLINE` | 409 | 接收端离线（竞态拦截），附 `last_seen_at` | SRS §6.5 |
| `KEY_INVALID` | 403 | 密钥错误或已吊销 | SRS §6.1 推全 |
| `KEY_EXPIRED` | 403 | 临时密钥过期（含宽限期外） | SRS §6.1.2 |
| `KEY_ALREADY_USED` | 409 | 临时密钥单次使用已消耗 | SRS §6.1.2 |
| `NOT_IN_ALLOWLIST` | 403 | 固定密钥流程：发送端设备不在白名单（降级为需人工确认时以 `need_confirm` 表达，非本错误） | SRS §6.1.1 |
| `CONFIRM_TIMEOUT` | 409 | 临时密钥确认超时 | SRS §6.5 `confirm_timeout_seconds` |
| `SESSION_NOT_FOUND` | 404 | 会话不存在或不属于本设备 | 通用 |
| `SESSION_STATE_CONFLICT` | 409 | 当前会话状态不允许该操作（如已 completed 再 accept） | 通用 |
| `IDEMPOTENCY_CONFLICT` | 409 | 同 Idempotency-Key 异请求体重放，或同 key 请求在途并发 | 通用（U-C-01） |
| `TICKET_EXPIRED` | 401 | 会话票据过期，需凭设备签名换新 | SRS §6.1.3 |
| `DEVICE_AUTH_FAILED` | 401 | 设备签名校验失败 | §1 |
| `AUTH_FAILED` | 401 | 服务间内部面鉴权失败（relay 权威计量上报 Bearer token 缺失/不匹配，SEC-05；该面不挂设备 JWT） | SEC-05 |
| `RATE_LIMITED` | 429 | 触发限流（见 §2.3），附 `retry_after_seconds` | SRS §6.1.2 限流 |
| `DEVICE_REVOKED` | 403 | 设备已吊销（DELETE /me 后同 key 重注册不复活，不签发 nonce） | SEC-02 |
| `QUOTA_EXCEEDED` | 429 | 体检中继流量配额超限（D17/C10）或单设备中继流量配额超限（FR-8.11） | SRS §8.2 |
| `UPLOAD_OFFSET_MISMATCH` | 409 | tus 续传偏移与服务端记录不一致 | SRS §6.5 tus |
| `PAYLOAD_TOO_LARGE` | 413 | 超出接口声明的大小上限；全 API JSON 请求体统一 1 MiB（SEC-02 起；tus PATCH 裸体流与 WS 帧流除外，各自上限见 §3） | 通用 |
| `VALIDATION_FAILED` | 400 | 请求字段校验失败，`details.fields` 指明字段 | 通用 |
| `INTERNAL_ERROR` | 500 | 服务端内部错误，附 `request_id` | 通用 |

### 2.3 限流（配对/密钥域，SRS §6.1.2 原值）

| 维度 | 限额 |
|---|---|
| 单设备失败（密钥校验） | 60 s 内 ≤ 5 次，超出锁定 15 分钟 |
| 单 IP | 60 s 内 ≤ 200 次尝试（2026-09-28 放宽裁定，register 自 SEC-02 起计入） |
| 单接收端 `device_id` | 60 s 内 ≤ 10 次 |
| 连续失败退避 | 0 s → 2 s → 5 s → 15 s → 60 s |

超限一律返回 `RATE_LIMITED` + `retry_after_seconds`。

### 2.4 其他约定

| 项 | 约定 |
|---|---|
| 时间 | RFC 3339 UTC（`2026-09-20T11:32:04Z`） |
| 字节数 | 整数，单位 byte |
| 速率 | `mbps` = 十进制兆比特每秒（10⁶ bit/s） |
| 幂等 | 变更类 POST 支持 `Idempotency-Key` 头（24 h 内重放返回首次结果）；`/pair`、`/sessions/{id}/candidates`、`/diag/checks` 强制（缺头 400 VALIDATION_FAILED，details.fields[0]="Idempotency-Key"）【新增·G2】**实施状态：服务端已执法（2026-09-26 U-C-01：Redis SET NX EX 24h 快照重放/同 key 异体或在途并发 409 IDEMPOTENCY_CONFLICT）** |
| 分页 | 列表接口（`/history`、`/receive/keys`、`/allowlist`）支持 `cursor` + `limit`（默认 50，上限 200）【新增·G2】 |

## 3. REST 接口（前缀 `/api/v1`）

### 3.1 健康与能力

| 方法 | 路径 | 说明 |
|---|---|---|
| `GET` | `/health` | 免鉴权。返回 `{version, time, capabilities:[...]}`；`capabilities` 枚举：`pair / fixed_key / temp_key / tus_fallback / diag / stun / relay`【新增·G2 枚举值】 |

### 3.2 设备

| 方法 | 路径 | 说明 |
|---|---|---|
| `POST` | `/devices/register` | 免鉴权。提交 `{public_key(ed25519), platform, name}` → `{device_id, server_nonce}`；已吊销设备同 key 重注册 → 403 DEVICE_REVOKED（吊销不因重注册解除） |
| `GET` | `/devices/me` | 本设备信息与在线状态 |
| `GET` | `/devices/{id}/presence` | 目标设备在线状态（发送端解锁/置灰「发送」按钮，FR-4.6b）→ `{device_id, online, last_seen_at}` |

### 3.3 接收密钥

| 方法 | 路径 | 说明 |
|---|---|---|
| `POST` | `/receive/keys` | 生成密钥：`{type:"fixed"\|"temp", ttl?}`（temp 默认 600 s，60–3600 s 可配） |
| `GET` | `/receive/keys` | 列出本设备密钥（仅前缀与元信息，不回明文/哈希） |
| `POST` | `/receive/keys/{id}/rotate` | 轮换：`{immediate:true}` = 手动刷新（旧密钥立即失效）；否则旧密钥进 `grace`（默认 120 s） |
| `DELETE` | `/receive/keys/{id}` | 吊销，即时生效，不影响进行中会话 |

### 3.4 白名单（C2 强制）

| 方法 | 路径 | 说明 |
|---|---|---|
| `GET` | `/allowlist` | 列出发送端设备公钥指纹（Ed25519 SHA-256） |
| `POST` | `/allowlist` | 新增：`{sender_device_id, public_key_fingerprint}` |
| `DELETE` | `/allowlist/{sender_device_id}` | 移除；不影响进行中会话 |

### 3.5 配对

| 方法 | 路径 | 说明 |
|---|---|---|
| `POST` | `/pair/prepare` | 发送前预检：提交密钥 → 目标信息/在线状态/是否需人工确认；**不下发凭证、不消耗密钥次数**。响应 schema 见 SRS §6.5 示例（定版照收） |
| `POST` | `/pair` | 提交密钥 + 文件清单；服务端二次校验在线状态 → `{session_id}` 或 `{state:"pending", expires_at, confirm_timeout_seconds:120}`。请求 schema 见 SRS §6.5 示例（定版照收，字段含 `path_preference / strict_direct / ipv6_enabled / health_check_profile`） |

### 3.6 会话与打洞

> 候选交换端点/语义已随 U-M2-03（会合面）定版（WS 入站半程、relay-offer 等）；信令载荷权威=docs/architecture/wire-contract-relay.md C.12。

| 方法 | 路径 | 说明 |
|---|---|---|
| `GET` | `/sessions/{id}` | 会话状态与进度 |
| `POST` | `/sessions/{id}/accept` | 接收端接受（临时密钥流程） |
| `POST` | `/sessions/{id}/reject` | 接收端拒绝：`{reason}` |
| `POST` | `/sessions/{id}/candidates` | 上报本端候选列表（C5）：`{candidates:[{type, ip, port, priority}]}`，`type ∈ lan\|ipv4_srflx\|ipv6\|relay`；`probe_port` 可选整数（PC-02：体检探针端口随候选交换，1-65535，缺省/0=不上报=现行为；域外→400 `VALIDATION_FAILED` details.fields[0]="probe_port"；非整数走 JSON 反序列化失败通用 400 形；转发/回读 kept 原文透传）；**仅地址，不含密钥材料**（§4.1.3 安全约束）；`ipv6_enabled=false` 时不得含 `ipv6` 项（C6） |
| `GET` | `/sessions/{id}/candidates` | 拉取对端候选列表 |
| `POST` | `/sessions/{id}/path` | 建链结果上报（C5）：`{path_type, measured_mbps, rtt_ms}`，`path_type ∈ lan\|ipv6\|udp_punch\|tcp_punch\|relay`；`measured_mbps ∈ [0, 100000]`，违则 400 VALIDATION_FAILED（details.fields[0]="measured_mbps"）；用于成本归因/排障/配额 |
| `POST` | `/sessions/{id}/resume-state` | 接收端上报续传状态：`{file_id, contiguous_offset, bitmap_ranges, verified_ok}`，云端转发发送端。`file_id` 须属该会话且 deviceID 为当事方（M2 收紧，PC-01）：不存在/跨会话→404 `SESSION_NOT_FOUND`；空串→400 |
| `POST` | `/sessions/{id}/files` | 声明文件元数据 `{rel_path, size, hash}`；直连路径仅控制面登记，数据不经此接口 |
| `POST` | `/sessions/{id}/completion` | 完成上报（当事方皆可，幂等）：`{"transferred_bytes": ≥0 整数}` → `200` 会话记录（同 GET 形）；活态（accepted/connecting/transferring/verifying）直迁 completed 并落 ended_at/transferred_bytes；pending/paused/awaiting_consent/relay_verifying 及终态 `409 SESSION_STATE_CONFLICT`；非当事方 `404`；body 缺/负/非整数 `400` |
| `GET` | `/stun/credentials` | （可选）自建 STUN 临时凭据；STUN 本身走标准协议不经业务网关 |
| `POST` | `/sessions/{id}/relay-usage` | 上报本端中继用量（FR-8.11，U-M2-06）：`{reporter:"host"\|"guest", bytes:<int64>0}`；`reporter` 为闭集且必须与调用方会话角色一致（sender 只能报 `host`，receiver 只能报 `guest`，防代报多算）。→ `200 {recorded:true, left:<int64>}`；同会话同报告方重放 = 幂等吸收 `200 {recorded:false, left:<int64>}`（left 与成功态对称恒返回——终审 Minor 处置）（上报语义是「通知」非「创建资源」，故 200 非 409）；`recorded:false` 亦可 = 已被服务端权威计量取代（m2relay 上报，非客户端可观测错误，SEC-05）。错误：404 非当事方/会话不存在；400 `VALIDATION_FAILED`（`reporter` 闭集外/角色不匹配/`bytes`≤0）；503 `INTERNAL_ERROR`（PG 不可用，账未落，客户端可重试——上报路径不做 fail-open） |
| `GET` | `/sessions/{id}/relay-usage` | 当事方中继配额余量查询（FR-8.11，U-M2-06）→ `200 {quota_bytes:<int64>, used:<int64>, left:<int64>, unlimited:<bool>}`；`used` 为当月账面直出、`quota_bytes` 为配置值直出（禁 used+left 反推）；配额未配置（quota=0）→ `unlimited:true`。错误：404 非当事方/会话不存在；503 `INTERNAL_ERROR`（PG 不可用——查询路径如实错误面，不做 fail-open 假 200） |

### 3.7 降级上传/下载（tus 兼容，仅降级路径）

| 方法 | 路径 | 说明 |
|---|---|---|
| `PATCH` | `/uploads/{upload_id}` | tus 写分片：`Upload-Offset` 头 |
| `HEAD` | `/uploads/{upload_id}` | tus 查偏移（**非权威**，`Upload-Offset-Authority: receiver-reported`） |
| `DELETE` | `/uploads/{upload_id}` | 取消上传并清理会话缓冲 |
| `GET` | `/downloads/{file_id}` | 接收端拉取分片流，`offset` 参数续收 |

> **直连路径下本组接口完全不参与数据传输**（C5 接口层变化，SRS §6.5 注记定版照收）。

### 3.8 历史

| 方法 | 路径 | 说明 |
|---|---|---|
| `GET` | `/history` | 传输历史，`cursor`/`limit` 分页（本设备为 sender **或** receiver 的会话双向投影）。查询参数：`cursor`（不透明分页游标，首页省略）、`limit`（缺省 50，上限 200，超出钳制）。响应 `200`：`{"items":[{session_id, role:"sender"\|"receiver", peer_device_id, key_type, state, path_type:null\|"lan"\|"ipv4_punch"\|"tcp_punch"\|"ipv6"\|"relay", total_bytes, transferred_bytes, created_at, accepted_at:null, ended_at:null}], "next_cursor":null\|"..."}`；`items` 按 `created_at` 倒序；无更多页 `next_cursor:null`。错误：401 未鉴权；400 `VALIDATION_FAILED`（`cursor` 畸形 message="malformed cursor"/`limit` 非整数）【UR-01 2026-09-28 首载】。state=completed 由完成上报落定（UR-05），transferred_bytes 为上报权威值；其下历史账面为服务端已知态 |

### 3.9 体检（/diag/*，【新增·G2】用户裁定 2026-09-21）

| 方法 | 路径 | 说明 |
|---|---|---|
| `POST` | `/diag/checks` | 发起体检：`{profile:"quick"\|"standard"\|"deep", include_relay_baseline?:bool}`（`include_relay_baseline` 默认 `false`，用户显式开启，D17）→ `{check_id, est_bytes, est_seconds}`；深度档且蜂窝网络 → 服务端标记 `need_confirm:true`（FR-9.11/C10），客户端须二次确认后 WS 才会推 `diag.started` |
| `GET` | `/diag/checks/{id}` | 查询体检结果快照：`{check_id, status, recommended_path, bottleneck, uplink_mbps, downlink_mbps, est_seconds, probe_bytes:{up,down,via_relay}, nat_type}`；`nat_type` ∈ `nat1\|nat2\|nat3\|nat4\|unknown`（MINOR 兼容增量——客户端须忽略未知响应字段，§0；来源 = U-M2-04 diag NAT 分类） |
| `GET` | `/diag/policy` | 服务端下发体检默认档位与单设备中继流量配额（SRS §8.2）：`{default_profile, relay_quota_bytes, cellular_confirm_required}` |
| `POST` | `/checkup/relay-offer` | 体检中继对照腿取票（PC-02 C9，2026-10-03 首载）：`{session_id}`（须为本设备当事方的既有会话）→ `200 {relay_urls:[...], host_ticket, guest_ticket}`——**checkup 伪会话票对**：服务端以 crypto/rand 新伪会话 id 经中继票 minter 同路派生 sid/fp（非真实会话凭证，票对双露合法；exp 短窗 ≤120s；伪 sid 与真实会话 sid 恒异——真实会话票面不外露不变量保持，禁从真实会话 UUID 直铸双票）；`relay_urls` 与 `GET /sessions/{id}/relay-offer` 同源同构。错误：404 `SESSION_NOT_FOUND`（非当事方/会话不存在，不泄露存在性）；400 `VALIDATION_FAILED`（`session_id` 缺失，details.fields=["session_id"]）；429 `RATE_LIMITED`（每设备限流，§2.3 receiver 维）或 429 `QUOTA_EXCEEDED`（relayquota 门槛，双方任一超额即拒，details.left）；503 文本 `ticket key not configured`（票 key 未配） |

> 请求体含 `peer_device_id`（string，对端设备 ID，必填——缺失 400 VALIDATION_FAILED，实测锚=TODO 2026-09-25 行）。
> 体检分层进度、单路径结果与失败归因走 WS `diag.*` 事件（§4），REST 只做发起与查询——与 SRS「WS 以事件推送为主」形态一致。

### 3.10 internal relay-usage（服务间内部面，【新增·SEC-05】）

> **本节为服务间内部面（m2relay → srv），非客户端契约**：客户端不经此端点，设备 JWT `auth.Middleware` 不覆盖本面。

| 方法 | 路径 | 说明 |
|---|---|---|
| `POST` | `/internal/relay-usage` | 中继会话权威计量上报（SEC-S4 权威计量通道 srv 侧收口，防双计）：Bearer `AEROFOLD_RELAY_REPORT_TOKEN`（恒时比较防时序侧信道）；请求体 `{"sid":string, "bytes_total":<int64>0}`。→ `200 {"recorded":<bool>}`（`recorded:false` = 权威事件幂等吸收；上报语义是「通知」非「创建资源」，故 200 非 409）。错误：401 `AUTH_FAILED`（token 缺失/不匹配）；400 `VALIDATION_FAILED`（body 畸形/`bytes_total`≤0）；404 `SESSION_NOT_FOUND`（sid 反查无映射或会话行不存在）。**报告 token env 未配置时路由不注册，同路径恒 404**——端点存在性即密钥配置状态（负空间语义） |

## 4. WebSocket 协议

### 4.1 连接与生命周期

| 项 | 约定 | 来源 |
|---|---|---|
| 地址 | `wss://<host>/api/v1/ws` | SRS §6.6 |
| 鉴权 | 首帧设备签名（挑战-响应），失败关闭 `4401` | SRS §6.6 |
| 心跳 | 15 s 双向心跳；服务端连续 45 s 未收到判定离线，触发对端 `device.presence` 推送 | SRS §6.6 |
| 事件信封 | `{type, seq, ts, payload}`；`seq` 服务端单调递增，重连后客户端可带 `last_seq` 请求补发（窗口 ≤ 500 条）【新增·G2 补发窗】 | 信封字段为定版补全 |

### 4.2 事件表（定版照收 SRS §6.6 全量 31 事件）

> WS 信令段已随 U-M2-03（会合面）定版：`connect.candidates` 入站半程、`connect.session_offer` 事件（载荷见 docs/architecture/wire-contract-relay.md C.12）。

方向记号：C=云端，S=发送端，R=接收端，UI=本地界面。

| 事件 | 方向 | 载荷要点 |
|---|---|---|
| `device.online` | S/R→C | 设备上线刷新状态 |
| `device.presence` | C→S | `{device_id, online, last_seen_at}` |
| `pair.request` | C→R | 发送方设备名/IP/文件清单/总大小 |
| `pair.accepted` | C→S | `{session_id, candidates}` |
| `pair.rejected` | C→S | `{reason}` |
| `pair.timeout` | C→S/R | 确认超时 |
| `connect.candidates` | 双向（经 C 转发） | `{session_id, candidates:[{type,ip,port,priority}]}` |
| `connect.progress` | 本地→UI | `{step, label}` |
| `connect.established` | 本地→C（可选） | `{session_id, path_type, measured_mbps, rtt_ms, selected_reason}` |
| `connect.failed` | 本地→UI | `{reason: all_direct_failed\|strict_mode_blocked\|udp_blocked}` |
| `path.changed` | 双向（经 C 转发） | `{session_id, from, to, reason: degraded\|throttled\|nat_expired\|profile_stale}` |
| `fallback.pool_probed` | 本地→UI | `{session_id, candidates:[{region,rtt_ms,coarse_mbps,ranking}], chosen}` |
| `fallback.verifying` | 本地→UI | `{session_id, relay_region, probe_seconds}` |
| `fallback.verdict` | 本地→UI | `{session_id, relay_region, measured_mbps, verdict: accepted\|below_floor\|unusable}`（`below_floor` 触发前置确认弹窗，FR-10） |
| `fallback.node_switched` | 本地→C（可选） | `{session_id, from_region, to_region, reason}` |
| `path.failback` | 本地→C（可选） | `{session_id, from_relay, to_direct, measured_mbps, ratio}` |
| `degrade.narrative` | 本地→UI | `{session_id, steps:[{stage,outcome,detail}], eta_seconds, server_bytes_est}`（FR-10.10 因果链直渲） |
| `diag.started` | 本地→UI | `{check_id, profile, est_bytes, est_seconds}`（蜂窝必确认，FR-9.11/C10） |
| `diag.layer` | 本地→UI | `{check_id, layer:"A"\|"B"\|"C", status, progress, detail}` |
| `diag.path_result` | 本地→UI | `{check_id, path, reachable, rtt_ms, punch_ms, mbps, via_server}` |
| `diag.completed` | 本地→UI/C | `{check_id, recommended_path, bottleneck, uplink_mbps, downlink_mbps, est_seconds, probe_bytes:{up,down,via_relay}}` |
| `diag.failed` | 本地→UI | `{check_id, layer, reason: udp_outbound_blocked\|peer_offline\|probe_aborted}` |
| `diag.profile_invalidated` | 本地→UI | `{reason: network_changed\|ip_changed\|resume_from_sleep\|ttl_expired\|deviation_exceeded}` |
| `transfer.incoming` | C→R | 固定密钥免确认投递通知 |
| `transfer.progress` | 双向 | 会话/文件级进度（节流 500 ms） |
| `transfer.paused` | 双向 | 必须带 `reason: user\|network\|peer_offline\|receiver_disk_full` |
| `resume.state` | R→C→S | `{file_id, contiguous_offset, bitmap_ranges, verified_ok}` |
| `transfer.completed` | C→S/R | 完成 |
| `transfer.failed` | C→S/R | 失败，附错误码（§2.2 表内值） |
| `key.revoked` | C→R | 多端同步 |
| `key.rotated` | C→R | `{old_id, new_id, new_prefix, expires_at, grace_expires_at}` |

## 5. 定版裁决记录

| 编号 | 裁决 | 依据 |
|---|---|---|
| R-CONTRACT-1 | 本文档为接口规范源，SRS §6.5/§6.6 降级为摘要 | 单元目标「定版」的语义落实 |
| G1 | `/diag/policy` 补入 REST 表（SRS §8.2 行 2239 有引用而 §6.5 表缺失） | 机械收编，用户裁定 2026-09-21 |
| G2 | `/diag/*` 接口族定版为 REST 入口式（`POST /diag/checks` + `GET /diag/checks/{id}` + `GET /diag/policy`），进度走 WS；错误码表全量入契 | 用户裁定 2026-09-21（两问均推荐项） |
| 【假设·验证=待】 | 事件信封 `seq`/补发窗口 ≤ 500 条、WS close code `4401`、`capabilities` 枚举值、分页 `cursor/limit` 默认值——四项为契约工程补全，无 SRS 直接出处，M1 服务端骨架实现期回验 | spec-forge K14 两态纪律 |

## 6. 追溯矩阵

| 契约条目 | SRS 锚点 |
|---|---|
| 密钥生成/轮换/吊销（§3.3） | FR-3.x、C1、§6.1.1/6.1.2 |
| 白名单（§3.4） | C2、§6.1.1 |
| 配对预检与配对（§3.5） | FR-4.x、FR-4.6b、Q5（已决） |
| 候选交换/路径上报（§3.6） | C5、C6、FR-8.2、FR-8.19、§4.1.3 安全约束 |
| 会话票据（§1） | §6.1.3、NFR-4.x |
| tus 降级（§3.7） | C8、FR-10.x、§6.5 注记 |
| 体检族（§3.9 + `diag.*`） | C7、C10、D17、FR-9.4、FR-9.11、§8.2 |
| 体检伪会话票对端点（§3.9 `/checkup/relay-offer`） | FR-9.6～FR-9.8（Layer C 中继对照腿，PC-02） |
| 降级叙事/前置确认（§4.2） | C8、FR-10.10、NFR-2.12～2.14 |
| 限流（§2.3） | §6.1.2、NFR-4.3 |
| 错误码 `QUOTA_EXCEEDED` | C10、§8.2 配额 |
| 中继用量上报与配额余量（§3.6 `relay-usage` 两端点） | FR-8.11、C10、§8.2 配额 |
| 会话完成上报（§3.6 `completion` 端点） | C3（收端权威终态账本）；直迁边为 UR-05 增量、非 SRS 边（0.2.0 回归实证补落） |

---
*U-M0-02 产出；2026-09-24 契约出仓固化（ADR-0002）。修订走 campaign REVISION 模式（§0 变更流程）。*

> 2026-09-25 U-M2-04（REVISION/MINOR）：§3.9 GET 快照载荷增 nat_type。

> 2026-09-25 U-M2-06（REVISION/MINOR）：§2.2 `QUOTA_EXCEEDED` 语义扩为「体检（D17/C10）或单设备中继流量配额超限（FR-8.11）」；§3.6 新增 POST/GET `/sessions/{id}/relay-usage` 两端点；§6 追溯表加行。

> 2026-09-26 U-M2-08（REVISION/MINOR）：解除 §3.6/§4.2【在途扩展】标注（U-M2-03 定版）；§4.2 标题事件数 30→31（以表体为准）；§3.9 diag checks 请求体补 `peer_device_id` 必填；§2.4 Idempotency-Key 行补实施状态注记。

> 2026-09-26 U-C-01（REVISION/MINOR）：§2.2 新增 `IDEMPOTENCY_CONFLICT` 409；§2.4 Idempotency-Key 实施状态翻正（三端点执法已上线）；§3 `/sessions/{id}/path` 增 measured_mbps ∈ [0, 100000] 上界（KI-015）。
> 2026-09-28 UR-01（REVISION/MINOR）：§3.8 `/history` 响应 schema 首次入契（11 字段行+role 双向+keyset 分页语义+错误码面）；服务端实现同批落地（internal/history 包+integration 六场景）。版本 v1.2→v1.3。

> 2026-09-29 UR-05（REVISION/MINOR）：§3.6 新增 POST `/sessions/{id}/completion` 完成上报端点（当事方皆可、语义幂等：活态 accepted/connecting/transferring/verifying 直迁 completed 并落 ended_at/transferred_bytes，门槛外态 409，非当事方 404，body 缺/负/非整数 400）；§3.8 history 行补 completed 落账语义；§6 追溯矩阵加行；服务端实现同批落地（state 三直迁边+Service.Complete+integration 五场景）。版本 v1.3→v1.4。

> 2026-10-02 SEC-05（REVISION/MINOR）：§2.2 新增 `AUTH_FAILED` 401（服务间内部面鉴权失败）；§3.6 relay-usage 行补 `recorded:false` 权威取代行为注；新增 §3.10 internal relay-usage（m2relay→srv 权威计量上报，服务间内部面非客户端契约，报告 token env 未配置=路由不注册恒 404）；服务端实现同批落地（httpapi/internal_relayusage.go+路由装配 token 门控+自报校验面 superseded 分支+offer 面 sid_map 落库）。版本 v1.5→v1.6。

> 2026-10-03 PC-01（REVISION/MINOR）：§3.6 resume-state file_id 查表收紧（M1 纯转发→归属校验，404/400 负例三入契）。版本 v1.6→v1.7。

> 2026-10-03 PC-02（REVISION/MINOR）：§3.6 candidates 载荷增可选 `probe_port`（体检探针端口随候选交换，PC-02 链路体检批；1-65535，缺省/0=缺席=现行为零语义变；域外 400 `VALIDATION_FAILED` details.fields=["probe_port"]，非整数走反序列化失败通用 400 形；kept 原文透传故 `connect.candidates` WS 载荷与 GET candidates 响应同形状携带）；§3.9 新增 `POST /checkup/relay-offer` 体检伪会话票对端点（party+每设备限流+relayquota 门槛；crypto/rand 新伪会话 id 经同 minter 派生，exp≤120s 短窗，响应 `{relay_urls, host_ticket, guest_ticket}`；伪 sid 恒异于真实会话 sid——真实会话票面不外露不变量保持；非当事方 404 不泄露存在性）。版本 v1.7→v1.8。
