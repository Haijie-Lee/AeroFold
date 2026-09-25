# U-M2-06 Plan — 限速准入计量配额与成本熔断（D20 出清）

> 单元：aerofold-m2 / U-M2-06（program 文件=.campaign/program/aerofold-m2.yaml U-M2-06 块；gate 锚=.campaign/evidence/m2/u06-limits-metering.md 与该文件 gate 行逐字一致）。
> goal-drift 对照基准=.caliber/exec/2026-09-25-u-m2-06-limits-metering/stage1-alignment.md（deep-probe 对齐快照，双轨收敛产物）。
> 引擎路由=coding-forge；预分配表免产。

## §0 对齐快照（五段；源=stage1-alignment.md 执行版浓缩）

### 目标重推

在已建成 Go 中继面（CREDIT+shaper、relay_leg_bytes_total、relay-offer minter、SessionOffer.rate_hint 恒 0）之上，交付中继带宽成本项的**可观测、可限额、可熔断**：单设备中继流量配额（FR-8.11）、服务端总带宽成本闸、rate_hint 策略填充（D12 下发语义子集）、C10 探针单列计量核销。D20 已于 U-M1-07 挂起（触发器=通道可用性恢复）——本单元交付**不依赖实测的可做面+策略占位**。一句话：**服务端能看见花了多少带宽、能设上限、能自动关门，关门时用户与运维都知道为什么。**

### 道层条款

- 价值排序：①中继数据面零回归（hub/shaper/CREDIT 语义不动，G3 哑管不破）②熔断保守性（绝不误伤正常小流量；计数系统性偏向少算；禁预授权/预扣）③配额拒绝前置（建会话前；禁中途砍在途会话）④观测完整（被拒/余量/熔断态皆可查）⑤rate_hint 非绑定（0=无建议；客户端可忽略）。
- 不可妥协项：Go 零新增依赖（G2）；G4 脱敏（sid %.8s）；m2relay 哑管不破（零新增 DB 连线——配额闸不进 m2relay 进程）；close code 注册表 9 值不动（挑战案实证 Rust 断言钉死）；契约载荷变更=向量纪律（session_offer.json 金样 rate_hint:0 保持合法）。
- 失败的形状：最恶劣=熔断/配额误伤正常用户且无观测可查；其次=执行点落数据面（中途砍会话）；再次=配额语义含糊（客户端行为分歧）。

### 开放决策点+方案选定记录

- 双轨收敛：**选定挑战案 A（双闸分离）**——①单设备配额=server 侧 PG 账本（月账+幂等事件表）+relay-offer mint 门槛（HTTP 429 层，不进 close code 注册表）+relay-usage 上报 REST 端点（Go 全交付；Rust 发送侧挂 U-M2-08 Scope Change）；②成本熔断=m2relay **进程内** breaker（单实例拓扑=进程内计数即全局；WS 升级前 503 先例通道，零新增 DB 连线）；③rate_hint=mint 时纯函数策略（配额关/余量足→0；金样 0 自洽）；④C10=核销并入统一账（probe_bytes_via_relay 已在 U-M1-05 落地）。对照表 12 行详见 stage1-alignment.md；主轨 3 前提被挑战者事实证伪替换（m2relay 无 DB 线/C10 已大半交付/ratelimit=PG 先例）。
- 分歧裁定：持久化=PG 否 Redis（ratelimit PG 先例+低频账不值第二存储）；默认 quota=0=关（把误伤形状设计性消除）；429=QUOTA_EXCEEDED 扩行不新造码（契约 MINOR）；D20 占位=配置位+分支点不重建测量程序（U-M1-07 plan v3.1 已钉测量程序）。

### 挂起项（带触发器）

| 项 | 触发器 |
|---|---|
| D20 探针时长实测裁决（5s vs 30s） | 中继通道可用性恢复（KI-018 触发；测量程序已钉 U-M1-07 plan v3.1） |
| rx 8MiB/s 中继限速裁决 | 同上（shaper 默认参数本单元不动） |
| 客户端 relay-usage 上报发送侧（Rust） | U-M2-08 真链路集成（Scope Change 已裁定） |
| **WS 自动推送面（connect.session_offer）的配额闸** | 本单元执行点=server REST GET relay-offer（429）+m2relay /pair 升级前 breaker；m2relay 进程无 DB 无法查 per-device 账——WS 推送面的配额闸挂 U-M2-08（届时客户端上报闭环+闸面重评）；本单元证据诚实登记此残余口径 |
| m2relay per-sid 权威计量导出 | 配额规避行为/审计需求出现 |
| breaker 降速模式（throttle） | 拒斥式熔断生产实证过钝 |
| m2relay 多实例化 | 单实例拓扑假设失效（进程内 breaker 需重设计） |
| mid-session 配额行为（在途会话降速/砍） | 产品面诉求出现（道层③禁中途砍） |
| 计费/审计账本 | 产品面需求出现 |

### 前提清单

1. 配额拒绝走 HTTP 429 层（QUOTA_EXCEEDED 扩行）——不进 close code 注册表（9 值钉死）。
2. m2relay 无 DB 连线（compose 实证）——配额闸不进 m2relay；breaker=进程内 legBytes 滑窗聚合，单实例=全局。
3. ratelimit PG 窗口计数先例（auth_attempts 表+Check/Record 签名）与 diag.Submit「窗口 SUM+严格大于」配额先例可直接借鉴。
4. per-device 归属=session 双列谓词（sender_device_id/receiver_device_id，session.Get 实文）；票 claims 无 device_id（实证）——上报端点当事方校验复用 session.Get 同款谓词。
5. hint_mbps（/pair clamp [1,1000] 存而不用）与 rate_hint 同域：rate_hint=服务端策略建议（主），hint_mbps=客户端请求（辅）。
6. m2relay 503 纯文本拒绝先例在（ticket key 未配段 main.go:393-398）；Retry-After HTTP 头全仓无先例——本单元新增为**标准头新用**（非信封、非注册表），plan 钉死语义。

## Global Constraints

- 本 plan 唯一权威；与 stage1-alignment.md 冲突以本文件为准（偏差记 §8）。
- G2：Go 零新增第三方依赖（标准库+既有 go.mod 依赖内实现）。
- G4：sid %.8s、票值/device_id 全文不入日志明文（device_id 属内部标识可入库/可入 details?——**钉：日志不记 device_id 明文**，details 里允许（客户端自 Own 值）；票值/sid>8hex 禁）。
- G7：`go test -race ./...` 全绿；既有 hub/shaper 测试套件零红零删改（数据面零回归硬证据）。
- Rust 面零改动：`git diff --stat main -- crates/ tools/quicprobe` 为空（本单元纯 Go）。
- 契约变更=向量纪律：session_offer.json 金样 rate_hint:0 不动（策略默认关恒 0 与金样自洽）；note 行更新+Rust 消费面核验声明（Rust 不消费该文件——plan 期已实证，证据留一行核验）。
- 断言 FAIL 分诊协议：先复核期望值推导再定改实现/断言；改断言留痕。
- commit 时点：每任务验证通过后立即 commit。
- 锚定：文本锚/代码块边界，禁绝对行号。负向断言对称。
- fail-open 纪律：PG 不可用→配额判定**放行**+warn 一次+计数（限额是成本闸非安全闸）；breaker env 坏值→回落默认 off。

## Review Focus（≤5）

1. **PG 抖动打挂 offer 主路径**（fail-open 失效=误伤放大）→ T2 谓词 fail-open 分支+具名测试（PG 错误注入→放行+计数），钉 T2。
2. **幂等缺口致重复计数**（多算方向=误伤）→ 事件表唯一键 ON CONFLICT DO NOTHING+同请求重放测试，钉 T1。
3. **breaker 振荡**（503 风暴）→ 滞回（open/close 双阈值+最小 open 时长）+跨阈值振荡测试，钉 T4。
4. **WS 推送面配额盲区被误读为已覆盖** → 证据挂起登记行+README 单页「覆盖面」节明示，钉 T0/T6。
5. **shaper/hub 零回归** → 既有 31 测试零红零删改断言（31=hub 23+shaper 8），钉 T6。

## 契约矩阵（跨任务唯一真源）

### PG 迁移 `0005_relay_usage.sql`（goose；forward-only）

```sql
-- +goose Up
CREATE TABLE device_relay_usage (
    device_id  TEXT NOT NULL,
    month      TEXT NOT NULL,            -- 'YYYY-MM'（UTC 日历月；窗口键）
    bytes_used BIGINT NOT NULL DEFAULT 0,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (device_id, month)
);
CREATE TABLE relay_usage_events (
    session_id  TEXT NOT NULL,
    reporter    TEXT NOT NULL,           -- 'host'|'guest'|'diag'（closed label 集）
    bytes       BIGINT NOT NULL,
    reported_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (session_id, reporter)   -- 幂等键：同会话同报告方恰一次
);
-- +goose Down 不提供（forward-only 先例）
```

### 新包 `server/internal/relayquota/`（PG 账本+谓词）

```go
type Service struct{ DB *store.Pool }                    // 注入面照 diag.Service 判例
func NewService(db *store.Pool) *Service
// 月键：now.UTC().Format("2006-01")
// Record：INSERT 事件表 ON CONFLICT (session_id,reporter) DO NOTHING；
//   仅当插入行数=1 时 upsert 月账（bytes_used = bytes_used + EXCLUDED.bytes）——幂等双保险。
//   返回 (recorded bool, err error)：recorded=false=重复上报（幂等吸收）。
func (s *Service) Record(ctx, deviceID, sessionID, reporter string, bytes int64, now time.Time) (bool, error)
// Remaining：月账余量（配额-已用；quota<=0 → 返回 (math.MaxInt64, unlimited=true)）。
//   PG 错误→return (0, unlimited=true, err)？否——fail-open 语义在谓词层处理（见下），
//   Service 层如实返回 err，谓词层判 err!=nil → 放行。
func (s *Service) Remaining(ctx, deviceID string, quotaBytes int64, now time.Time) (left int64, unlimited bool, err error)
// 谓词（fail-open 在此层）：err!=nil → allowed=true + 上层计数 warn；
//   unlimited → allowed=true；left<=0 → allowed=false。
type Verdict struct{ Allowed bool; Left int64; Unlimited bool; Degraded bool } // Degraded=PG 错误放行
func Evaluate(v Verdict, err error) Verdict               // 纯函数可单测
```

### 上报端点（httpapi 挂 /api/v1/sessions 组，auth 中继既有）

```go
// POST /api/v1/sessions/{id}/relay-usage   body: {"reporter":"host|guest","bytes":<int64>>0}
// 校验链：auth 设备（既有 middleware）→ session.Get(id, deviceID)（当事方+存在性，非当事方/查无同 404 先例）
//   → reporter ∈ {host,guest}（闭集，非→400 BAD_REQUEST 先例形态）→ bytes>0（非→400）
//   → relayquota.Record(deviceID, sessionID, reporter, bytes, now)
// 响应：200 {"recorded":true,"left":<int64>} / 幂等重放 200 {"recorded":false,...}（POST 幂等吸收=200 非 409——
//   上报语义是「通知」非「创建资源」，与 REST 409 幂等冲突语义不同，plan 钉死此裁定）
// 错误：404 partyOr404 同款 / 400 BAD_REQUEST / 503 PG 不可用（此时账未落，客户端可重试——fail-open 只保护
//   判定路径，上报路径如实 503）
// GET /api/v1/sessions/{id}/relay-usage   → 200 {"quota_bytes":<int64>,"used":<int64>,"left":<int64>,
//   "unlimited":<bool>}（当事方余量查询；quota env 关→unlimited:true）
```

### mint 门槛（httpapi/relayoffer_handler.go 组合层；relayoffer.Service 结构零改动）

```go
// GET /{id}/relay-offer 既有链：Configured→relayOfferStateAllowed→Payload 之后插入：
//   if sdeps.RelayQuota != nil { v := sdeps.RelayQuota.Evaluate(...双方 Remaining min...) }
//   host/guest 任一方 left<=0 → 429 QUOTA_EXCEEDED（扩行：message="relay quota exceeded for session party"）
//   + obs.CountRelayQuotaRejection("quota")；Degraded→放行+CountRelayQuotaRejection("degraded")
// relayoffer 哨兵零新增（门槛在 handler 层组合，Service 纯 mint 不知配额——歧义最小化）
```

### rate_hint 策略（relayoffer 包内纯函数；表驱动）

```go
// func RateHint(hostLeft, guestLeft int64, unlimited bool, cfg HintConfig) int
// HintConfig{ MaxMbps int /*env AEROFOLD_RELAY_HINT_MAX_MBPS 默认 0=关→恒 0*/ }
// 策略表：MaxMbps<=0 或 unlimited → 0；否则 min(双方派生 Mbps 上界, MaxMbps) clamp [1,1000]；
//   派生 Mbps = left/月窗秒数(2592000)*8/1e6 的整除下取整（保守向；够 1Mbps 才给值，否则 0）
// 填充点：service.go:153 RateHint: 0 → Payload 增加 hintFn 依赖？——**钉：Payload 签名不变**，
//   Service 结构加可选字段 Hint func(hostLeft, guestLeft int64, unlimited bool) int（nil→恒 0，零回归），
//   装配点 buildRelayOffer 注入；handler 门槛判定后以余量调 Hint 更新 payload.RateHint。
// 契约注记（C.12 措辞）：rate_hint 单位 Mbps；0=无建议（客户端自决）；非绑定；与 /pair hint_mbps 同域 [1,1000]。
```

### m2relay breaker（cmd/m2relay/main.go app 结构+handlePair 前置；hub/shaper 零触碰）

```go
// type breaker struct { win []*int64 环形秒桶; openSince time.Time; mu }
// 聚合：LegBytes 既有调用点同步累加环形桶（纯进程内，锁粒度=每秒桶原子+切换 mu）
// 判定（handlePair 升级前，ticket key 检查之后）：滑窗 Σbytes/窗秒 > env 阈值 → open
//   → http.Error 503 纯文本 "relay bandwidth breaker open" + Retry-After: <剩余秒>（新标准头）
//   + CountPairRejected("breaker_open")（新 CounterVec{reason} 闭集 label：breaker_open|not_configured）
//   + breakerGauge（0/1）
// 恢复滞回：open 后需连续 closeWindow 秒内速率 < closeThreshold（=openThreshold×0.5）且
//   最小 open 时长 minOpen（30s）→ close（防振荡）
// env：M2RELAY_BREAKER_BYTES_PER_S（默认 0=off）、M2RELAY_BREAKER_WINDOW_S（默认 10）、
//   M2RELAY_BREAKER_MIN_OPEN_S（默认 30）——坏值 warn+default（envInt64 先例）
// D20 占位：server 侧 env AEROFOLD_RELAY_ACCEPT_PROBE_SECONDS（默认 5，读取+注释钉触发器，
//   本单元无消费点——配置位+分支点，挂起登记）
```

### 观测三件套（obs/metrics_business.go 增量；命名/闭集/懒注册纪律照抄）

```go
// aerofold_relay_quota_rejections_total{reason} — label 闭集 {"quota","degraded"}，调用点字面值
// （m2relay 侧）relay_pair_rejected_total{reason="breaker_open"} + relay_breaker_open gauge
// diag policy 投影零改动（relay_quota_bytes 已在；device 级余量走 GET relay-usage 不进 policy）
```

### 契约文档修订（T0 一并）

- docs/api/contract-v1.md：QUOTA_EXCEEDED 行 61 行语义扩为「体检中继流量配额超限（D17/C10）**或单设备中继流量配额超限（FR-8.11）**——429」；新增端点两行（POST/GET relay-usage）+追踪表行。
- docs/architecture/wire-contract-relay.md：C.12 rate_hint 措辞修订（四钉语义）+session_offer 金样 note 同步+「配额覆盖面注记」（WS 推送面挂 U-M2-08 残余口径）。
- wire/vectors/session_offer.json：note 行更新（金样 rate_hint:0 值不动——默认关策略恒 0 自洽）；Rust 消费核验声明（aerofold-wire 不消费此文件——证据留一行）。
- 新单页 docs/architecture/relay-limits.md：双闸架构图/覆盖面（含 WS 盲区明示）/env 表/D20 占位/挂起表。

## §3 运行上下文

- Go 命令 cwd=server/ 且 `export GOCACHE=F:/workspaces/AeroFold/.gotmp/.gocache`；文档 cwd=仓库根。
- CI：integration job 真库 PG（compose --wait）；本单元新表迁移随 Migrate 自动执行（goose Up 全量）。
- m2relay 验证：本机 `go run ./cmd/m2relay`（合成 WS 腿测试照 hub_test 手写 conn 先例）——不需 ECS 部署（breaker 是进程内纯逻辑）；**T5 无 ECS 部署面**（与 U-M2-04/05 不同：零部署单元，集成测试+真库 CI 即实链）。

## §4 任务块

### T0 — 迁移+契约修订+单页

画像: 性质=配置; 难度=机械; 领域词=[goose 迁移, 契约修订, 架构单页, D20 占位]
技能消费: 无

步骤：1. migrations/0005_relay_usage.sql（矩阵 DDL 逐字）+确认 migrations.go embed 通配已覆盖。2. contract-v1.md QUOTA_EXCEEDED 扩行+两端点行+追踪表；wire-contract-relay.md C.12 措辞+金样 note+覆盖面注记；session_offer.json note 行更新。3. docs/architecture/relay-limits.md 单页（≤80 行：双闸图/覆盖面含 WS 盲区/env 表/D20 占位/挂起表照 §0）。4. server 侧 env AEROFOLD_RELAY_ACCEPT_PROBE_SECONDS 读取位（buildRelayOffer 附近，恒默认 5+D20 注释；无消费点）。

验证期望：`ls server/internal/store/migrations/0005_relay_usage.sql`；`grep -c "relay-usage" docs/api/contract-v1.md` ≥3；`grep -c "relay_quota\|配额" docs/architecture/relay-limits.md` ≥1；`grep -c "AEROFOLD_RELAY_ACCEPT_PROBE_SECONDS" server/cmd/server/main.go` =1；`git diff --stat main -- crates/ tools/quicprobe` =空。

### T1 — PG 配额账本+上报端点

画像: 性质=新增; 难度=集成; 领域词=[PG 账本, 幂等键, 月窗, REST 端点, fail-open]
技能消费: [test-driven-development, systematic-debugging（断言分诊）]

步骤（TDD）：1. relayquota 包（Service/Record/Remaining/Evaluate 照矩阵；Record 用 BEGIN+事件表 INSERT ON CONFLICT+`INSERT ... ON CONFLICT (device_id,month) DO UPDATE SET bytes_used = bytes_used + EXCLUDED.bytes, updated_at = now()`+RowsAffected 判定）。2. httpapi 两端点（校验链照矩阵；sessionDeps 加 RelayQuota *relayquota.Service）。3. diag.Submit 成功路径尾部同步 Record(deviceID, sessionID, "diag", probeBytes, now)（C10 并账；诊断账与月账独立判定并存——Submit 既有 24h 配额判定不动）。4. 具名测试（集成，真库）：quota_record_idempotent_replay（同键重放 recorded=false 且账不增）/quota_month_window_reset（注钟跨月账重置旧月留存）/quota_remaining_unlimited_when_zero（quota=0→unlimited）/usage_endpoint_party_only（非当事方 404）/usage_endpoint_rejects_bad_reporter（guest2→400）/usage_endpoint_bytes_must_be_positive（0/-1→400）/diag_submit_feeds_device_ledger（Submit 后月账含 probe bytes）/quota_evaluate_fail_open（PG 错误注入→Allowed=true+Degraded=true）。

验证期望：`go test -race -count=1 ./internal/relayquota/... ./internal/httpapi/... 2>&1 | grep -c "^ok"` ≥2；`--list | grep -c "TestQuota\|TestUsage\|TestDiagSubmitFeeds"` ≥8（具名在场）；integration 全绿。

### T2 — mint 门槛+429

画像: 性质=新增; 难度=集成; 领域词=[门槛谓词, 429, QUOTA_EXCEEDED, 拒绝前置, 组合层]
技能消费: [test-driven-development, systematic-debugging]

步骤（TDD）：1. relayoffer_handler.go 组合层门槛（矩阵逐字；Configured/StateAllowed 之后、Payload 之前；双方 Remaining min 判定；fail-open Degraded 放行）。2. obs.CountRelayQuotaRejection（label 闭集 {"quota","degraded"}+懒注册）。3. 具名测试：quota_gate_blocks_over_quota_party（一方超额→GET 429 QUOTA_EXCEEDED+details 含 left）/quota_gate_allows_other_party（仅 host 超额→guest 侧 GET 也 429——**双方任一超额即拒，语义钉死：会话是共享成本**）/quota_gate_fail_open_on_db_error（错误注入→200+degraded 计数）/quota_gate_default_off_never_blocks（quota=0 任意账→恒 200）/quota_gate_state_checks_unchanged（pending/terminal 仍 409 先行——门槛叠加不破坏既有校验序）。

验证期望：具名 ≥5 在场；`grep -c "QUOTA_EXCEEDED" server/internal/httpapi/relayoffer_handler.go` ≥1；既有 relayoffer_test 全绿零删改。

### T3 — rate_hint 策略填充

画像: 性质=新增; 难度=机械; 领域词=[纯函数策略, 表驱动, 契约注记, 金样自洽]
技能消费: test-driven-development

步骤（TDD）：1. relayoffer.RateHint 纯函数+HintConfig（矩阵逐字；表驱动测试：默认关恒 0/unlimited 恒 0/余量派生下取整/clamp 边界 1 与 1000/双方取 min）。2. Service.Hint 可选字段（nil→恒 0）+handler 门槛判定后更新 payload.RateHint。3. 装配点 buildRelayOffer 注入（env AEROFOLD_RELAY_HINT_MAX_MBPS 默认 0=关）。4. 金样核验：session_offer.json rate_hint:0 与默认关自洽+note 更新（T0 已做，此处断言）。

验证期望：`--list | grep -c "TestRateHint"` ≥5；`go test -race ./internal/relayoffer/...` 全绿；`grep -c '"rate_hint": 0' wire/vectors/session_offer.json` =1（金样不动）；既有 relayoffer_service_test 零红。

### T4 — m2relay breaker

画像: 性质=新增; 难度=判断; 领域词=[滑动窗聚合, 滞回, 503 熔断, 哑管不破, env 钉扎]
技能消费: [test-driven-development, systematic-debugging（振荡类竞态 ≥3 次失败升级）]

步骤（TDD）：1. main.go app 加 breaker（矩阵逐字；环形秒桶+LegBytes 调用点同步累加+handlePair 升级前判定插入 ticket key 检查之后）。2. 503+Retry-After 头+CountPairRejected("breaker_open")+breakerGauge。3. env 三件（默认 off；坏值 warn+default）。4. 具名测试（main_test.go 先例形态/或拆 breaker_test.go 同包）：breaker_off_by_default（env 缺→任意流量不 503）/breaker_opens_over_threshold（合成推流越阈→503+Retry-After 头在+计数+gauge=1）/breaker_hysteresis_no_flap（超阈开→降流至 close 阈×0.5 以下持续 closeWindow→恢复；开窗期内即使瞬时低速率不恢复）/breaker_min_open_time（降流即刻仍 open 直至 minOpen）/breaker_env_invalid_falls_back（坏值→off+warn）/breaker_shaper_untouched（熔断开期间既有腿 CREDIT 授予序列不变——shaper 测试套件回归锚）。5. 振荡类测试 ≥3 次修复失败→升级上报（禁死磕）。

验证期望：具名 ≥6 在场；`go test -race -count=1 ./cmd/m2relay/...` 全绿；hub_test 23+shaper_test 8 零红零删改（`git diff --stat main -- server/internal/relay/` =空）。

### T5 — 集成核验+证据

画像: 性质=文档; 难度=集成; 领域词=[真库集成, 观测核销, gate 证据, 负向断言]
技能消费: code-review（可选双轴走查）

步骤：1. 端到端集成测试补齐（httpapi integration：上报→账→门槛 429→fail-open 全链，真库）。2. `go test -race -count=1 ./...` 全绿+`go vet ./...` 零告警。3. 写 .campaign/evidence/m2/u06-limits-metering.md（六节照 U-M2-05 惯例：交付面/验证矩阵实录/V 核销/G4/差异与待办（挂起表全量+WS 盲区残余口径明示+Scope Change 登记）/结论提请 gate）。4. 收尾核验：`git diff --stat main -- crates/ tools/quicprobe` =空（Rust 零改动）；`git diff --stat main -- server/internal/relay/` =空（数据面零回归）；CI workflow_dispatch 取证（编排者执行，证据回填 run id）。

验证期望：四断言全过；`test -f .campaign/evidence/m2/u06-limits-metering.md`；go test 全绿；证据含 V1-V6 核销表与挂起登记节。

## §5 验收判据 V1-V6

| # | 判据 | 锚 |
|---|---|---|
| V1 | 迁移+契约：0005 两表在场；contract-v1 扩行+两端点；C.12 四钉措辞；金样 rate_hint:0 不动+note 更新；relay-limits.md 单页含 WS 盲区明示 | T0 |
| V2 | 配额账本：幂等重放账不增；跨月重置旧月留存；quota=0 unlimited；fail-open（PG 错误→放行+Degraded）；diag probe 并账 | T1 |
| V3 | mint 门槛：双方任一超额→429 QUOTA_EXCEEDED；fail-open 放行+计数；默认关恒通；既有状态校验序不破坏 | T2 |
| V4 | rate_hint：策略表 ≥5 具名；默认关恒 0 与金样自洽；clamp [1,1000]；Service.Hint nil 零回归 | T3 |
| V5 | breaker：默认 off；超阈 503+Retry-After+计数/gauge；滞回无振荡（具名 ≥6）；shaper/hub 零触碰（diff 空） | T4 |
| V6 | 回归与证据：go test -race 全绿+vet 零告警；Rust/数据面 diff 空；证据六节+挂起登记（含 WS 盲区+Scope Change+D20 占位）；CI 分支绿 | T5 |

## §6 风险登记

| # | 风险 | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|---|
| R1 | PG 抖动打挂 offer 主路径 | 生产 | 中继准入全停 | 可逆（fail-open） | Evaluate 层 fail-open+Degraded 计数+具名错误注入测试（T2） |
| R2 | 幂等缺口重复计数 | 客户端重试上报 | 误伤（多算） | 可逆 | 事件表 PK 唯一键+RowsAffected 门+重放测试（T1） |
| R3 | breaker 误伤正常流量 | 阈值定得过低 | 新会话 503 | 可逆（env 关闭/调阈） | 默认 off+滞回+minOpen+测试钉死；阈值属运维调参不入码 |
| R4 | WS 推送面配额盲区被误用 | 客户端只走 WS 自动推送 | 配额绕过 | 可逆 | 证据+单页覆盖面明示+挂起表（U-M2-08 闸面重评）；本单元诚实口径 |
| R5 | 月账行膨胀（device×月） | 长期 | 微（PG 常规量级） | 可逆 | PK 谓词查询 O(1)；不建 GC（挂计费需求） |
| R6 | quinn 侧 hint 消费分歧 | 客户端实现 | 行为分歧 | 可逆 | rate_hint 非绑定语义四钉（C.12）+0=无建议；U-M2-08 Rust 消费时按注记实现 |

## 技能消费裁定

（占位——litmus 彩排后回写预绑定。）

## §8 执行期勘误（预留）

（T0⑤ 同域登记表检查结果与收尾期勘误回写落点。同域登记表=docs/known-issues.md 与 docs/TODO.md 的 open 项，域=限速/配额/计量/中继面——litmus P1 勘误补定义；TODO 2026-09-22「Idempotency-Key 三端点统补」涉 relay-usage 新端点？→T0⑤ 裁定：relay-usage 为通知型幂等端点（POST 幂等吸收 200），非 Idempotency-Key 机制域，不命中；触发器照旧。）

---
*审查总结：（工序 3/3.5/4 完成后回填。）*
