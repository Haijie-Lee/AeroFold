# U-M2-06 Plan — 限速准入计量配额与成本熔断（D20 出清）

> 单元：aerofold-m2 / U-M2-06（program 文件=.campaign/program/aerofold-m2.yaml U-M2-06 块；gate 锚=.campaign/evidence/m2/u06-limits-metering.md 与该文件 gate 行逐字一致）。
> goal-drift 对照基准=.caliber/exec/2026-09-25-u-m2-06-limits-metering/stage1-alignment.md（deep-probe 对齐快照，双轨收敛产物）。
> 单元分支=2026-09-25-u-m2-06-limits-metering（基线=99312ab=U-M2-05 merge 后的 main）。R1-F7：本单元全部产物在单元分支提交，`git diff main` 基线自此有效（plan v1 误提 main 事故已补救归位）。
> 引擎路由=coding-forge；预分配表免产。

## §0 对齐快照（五段；源=stage1-alignment.md 执行版浓缩）

### 目标重推

在已建成 Go 中继面（CREDIT+shaper、relay_leg_bytes_total、relay-offer minter、SessionOffer.rate_hint 恒 0）之上，交付中继带宽成本项的**可观测、可限额、可熔断**：单设备中继流量配额（FR-8.11）、服务端总带宽成本闸、rate_hint 策略填充（D12 下发语义子集）、C10 探针单列计量核销。D20 已于 U-M1-07 挂起（触发器=通道可用性恢复）——本单元交付**不依赖实测的可做面+策略占位**。一句话：**服务端能看见花了多少带宽、能设上限、能自动关门，关门时用户与运维都知道为什么。**

### 道层条款

- 价值排序：①中继数据面零回归（hub/shaper/CREDIT 语义不动，G3 哑管不破）②熔断保守性（绝不误伤正常小流量；计数系统性偏向少算；禁预授权/预扣）③配额拒绝前置（建会话前；禁中途砍在途会话）④观测完整（被拒/余量/熔断态皆可查）⑤rate_hint 非绑定（0=无建议；客户端可忽略）。
- 不可妥协项：Go 零新增依赖（G2）；G4 脱敏（sid %.8s）；m2relay 哑管不破（零新增 DB 连线——配额闸不进 m2relay 进程）；close code 注册表 9 值不动（挑战案实证 Rust 断言钉死）；契约载荷变更=向量纪律（session_offer.json 金样 rate_hint:0 保持合法）。
- 失败的形状：最恶劣=熔断/配额误伤正常用户且无观测可查；其次=执行点落数据面（中途砍会话）；再次=配额语义含糊（客户端行为分歧）。

### 开放决策点+方案选定记录

- 双轨收敛：**选定挑战案 A（双闸分离）**——①单设备配额=server 侧 PG 账本（月账+幂等事件表）+relay-offer mint 门槛（HTTP 429 层，不进 close code 注册表）+relay-usage 上报 REST 端点（Go 全交付；Rust 发送侧挂 U-M2-08 Scope Change）；②成本熔断=m2relay **进程内** breaker（单实例拓扑=进程内计数即全局；WS 升级前 503 先例通道，零新增 DB 连线）；③rate_hint=mint 时纯函数策略（默认关/unlimited→恒 0；余量足→派生值 clamp [1,1000]——R1-B11 勘误：余量足不是给 0；金样 0 与默认关自洽）；④C10=核销并入统一账（probe_bytes_via_relay 已在 U-M1-05 落地）。对照表 13 行详见 stage1-alignment.md（R1-B10：收敛增记一行）；主轨 3 前提被挑战者事实证伪替换（m2relay 无 DB 线/C10 已大半交付/ratelimit=PG 先例）。
- 分歧裁定：持久化=PG 否 Redis（ratelimit PG 先例+低频账不值第二存储）；默认 quota=0=关（把误伤形状设计性消除）；429=QUOTA_EXCEEDED 扩行不新造码（契约 MINOR）；D20 占位=配置位+分支点不重建测量程序（U-M1-07 plan v3.1 已钉测量程序）。

### 挂起项（带触发器）

| 项 | 触发器 |
|---|---|
| D20 探针时长实测裁决（5s vs 30s） | 中继通道可用性恢复（KI-018 触发；测量程序已钉 U-M1-07 plan v3.1） |
| rx 8MiB/s 中继限速裁决 | 同上（shaper 默认参数本单元不动） |
| 客户端 relay-usage 上报发送侧（Rust） | U-M2-08 真链路集成（Scope Change 已裁定） |
| **WS 自动推送面（connect.session_offer）的配额闸** | 本单元执行点=server REST GET relay-offer（429）+m2relay /pair 升级前 breaker；WS 推送面（server httpapi pushSessionOffers，有 DB 可查账）的配额闸挂 U-M2-08——闸面设计随客户端上报闭环一并裁定（单侧闸=半覆盖语义，R2-A9）；本单元证据诚实登记此残余口径 |
| **WS 自动推送面的 rate_hint**（推送载荷恒 0 无策略面，R1-F12） | 同上——hint 仅 REST GET 策略面生效；推送面闸随 U-M2-08 闸面重评一并（理由同配额行 R2-A9） |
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
6. m2relay 503 纯文本拒绝先例在（main.go ticket key 未配段的 http.Error 503 段，禁绝对行号——R1-F10）；Retry-After HTTP 头全仓无先例——本单元新增为**标准头新用**（非信封、非注册表），plan 钉死语义。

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
4. **WS 推送面配额盲区被误读为已覆盖** → 证据挂起登记行+relay-limits.md 单页「覆盖面」节明示，钉 T0/T5。
5. **shaper/hub 零回归** → 既有 31 测试零红零删改断言（31=hub 23+shaper 8），钉 T4/T5。（R1-B2：本 plan 任务号 T0-T5，无 T6）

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
-- Down 段不提供（forward-only 先例；本文件任何注释行禁含 goose 注解前缀 token——见 T0 fresh-F1）
```

### 新包 `server/internal/relayquota/`（PG 账本+谓词）

```go
type Service struct{ DB *store.Pool; QuotaBytes int64 }  // 注入面照 diag.Service 判例；QuotaBytes=quotaBytes 唯一存储落点（R2-A1 钉死）
func NewService(db *store.Pool, quotaBytes int64) *Service
// env 键（R1-F1 钉死）：AEROFOLD_RELAY_DEVICE_QUOTA_BYTES——cmd/server/main.go envInt 读取
//   （返 int，NewService 实参处显式 int64(...) 转换，R3-F5；默认 0=off）
//   → **恒** NewService(pool, quotaBytes) 装配（R2-B5 钉死：env=0 也装配，RelayQuota 恒非 nil；
//   off 语义=Remaining 内 QuotaBytes<=0→unlimited；记账（POST/diag Record）无条件执行不受 off 影响，
//   判定 unlimited——quota_gate_default_off_never_blocks 两种装配读法分叉在此收口）
//   → 赋 httpapi sessionDeps.RelayQuota 与 diag.Service.RelayQuota（同一实例；唯一装配点，禁另读 env）
// 月键：now.UTC().Format("2006-01")
// Record：INSERT 事件表 ON CONFLICT (session_id,reporter) DO NOTHING；
//   仅当插入行数=1 时 upsert 月账（bytes_used = bytes_used + EXCLUDED.bytes）——幂等双保险。
//   返回 (recorded bool, err error)：recorded=false=重复上报（幂等吸收）。
func (s *Service) Record(ctx, deviceID, sessionID, reporter string, bytes int64, now time.Time) (bool, error)
// Remaining：月账余量（quota-已用；s.QuotaBytes<=0 → used=账面值, left=math.MaxInt64, unlimited=true）。
//   PG 错误→return (0, unlimited=true, err)？否——fail-open 语义在谓词层处理（见下），
//   Service 层如实返回 err，谓词层判 err!=nil → 放行。
func (s *Service) Remaining(ctx, deviceID string, now time.Time) (used, left int64, unlimited bool, err error)  // quota=s.QuotaBytes 字段
//   used=月账 bytes_used 原值直出（GET used 源——禁 quota-left 反推：unlimited 时 MaxInt64 溢出，R1-F8）
// 谓词（fail-open 在此层）：err!=nil → allowed=true + 上层计数 warn；
//   unlimited → allowed=true；left<=0 → allowed=false。
type Verdict struct{ Allowed bool; Left int64; Unlimited bool; Degraded bool } // Degraded=PG 错误放行
func Evaluate(v Verdict, err error) Verdict               // 包级纯函数可单测
// 组合入口（门槛唯一调用点，R1-F3：禁 handler 散写双方 min——形状漂移之源）：
// func (s *Service) EvaluatePair(ctx, hostDev, guestDev string, now time.Time) (Verdict, error)  // quota=s.QuotaBytes
//   内部=双方各 Remaining→left 取 min（任一 unlimited→unlimited）→复用 Evaluate 收口 fail-open：
//   PG 错误→(Verdict{Allowed: true, Degraded: true, Left: math.MaxInt64}, err)
//   （R2-B1：Left 钉 MaxInt64 对齐 quota<=0 分支——禁零值，否则 handler 的 left<=0 判定先触发变 fail-closed）
```

### 上报端点（httpapi 挂 /api/v1/sessions 组，auth 中继既有）

```go
// POST /api/v1/sessions/{id}/relay-usage   body: {"reporter":"host|guest","bytes":<int64>>0}
// 校验链：auth 设备（既有 middleware）→ session.Get(id, deviceID)（当事方+存在性，非当事方/查无同 404 先例）
//   → reporter ∈ {host,guest}（闭集，非→400 BAD_REQUEST 先例形态）
//   → reporter==调用方会话角色（R1-B4 钉死防代报多算：session.Get 双列谓词判定调用方=sender→
//     只能报 host，receiver→只能报 guest；不一致→400 角色不匹配——否则 guest 可虚报 host 名义字节多算对方）
//   → bytes>0（非→400）
//   → relayquota.Record(deviceID, sessionID, reporter, bytes, now)
// 响应：200 {"recorded":true,"left":<int64>} / 幂等重放 200 {"recorded":false,...}（POST 幂等吸收=200 非 409——
//   上报语义是「通知」非「创建资源」，与 REST 409 幂等冲突语义不同，plan 钉死此裁定）
// 错误：404 partyOr404 同款 / 400 BAD_REQUEST / 503 PG 不可用（此时账未落，客户端可重试——fail-open 只保护
//   判定路径，上报路径如实 503）
// GET /api/v1/sessions/{id}/relay-usage   → 200 {"quota_bytes":<int64>,"used":<int64>,"left":<int64>,
//   "unlimited":<bool>}（当事方余量查询；used=Remaining 的 used 直出；quota_bytes=s.QuotaBytes 字段直出、
//   禁 used+left 反推（unlimited 时 left=MaxInt64 反推溢出——R1-F8 同款陷阱堵全，R3-F3）；
//   quota env 关→unlimited:true；
//   PG 不可用→503 如实错误面——查询路径不做 fail-open 假 200，R1-F13）
```

### mint 门槛（httpapi/relayoffer_handler.go 组合层；本节门槛逻辑对 relayoffer.Service 零改动——Hint 可选字段属 rate_hint 节/T3 范围，R3-F6）

```go
// GET /{id}/relay-offer 既有校验链实序（R1-F9 校正）=partyOr404→relayOfferStateAllowed→Configured→Payload。
// 门槛两点分离（R1-B1 钉死：v1 矩阵「Payload 之后」vs T2「Payload 之前」矛盾收口）：
//   ①判定在 Payload 之前（429 早退省构造；v 函数级声明、②点复用，R2-A6；RelayQuota 恒非 nil——
//     nil 检查仅防御分支，v 缺省=**放行形态**（R3-F1/B1 钉死：禁零值缺省——零值 Left=0 会让 nil
//     路径误触 429 fail-closed，且既有 relayoffer_integration_test fixture 无 RelayQuota 字段恒走
//     nil 路径，零值缺省=CI 必红）：
//       v := relayquota.Verdict{Allowed: true, Unlimited: true, Left: math.MaxInt64}
//       if sdeps.RelayQuota != nil { v, _ = sdeps.RelayQuota.EvaluatePair(ctx, hostDev, guestDev, now) }
//     nil→放行（缺省即跳过门槛）且②点 Hint(MaxInt64, true)→unlimited 分支恒 0——与「RateHint 保持 0」同义
//     !v.Unlimited && v.Left <= 0 → 429 QUOTA_EXCEEDED（扩行：message="relay quota exceeded for session party"
//     + details 含 left=v.Left——T2 具名测试断言源，R2-B4）
//     + obs.CountRelayQuotaRejection("quota")；Degraded→放行+CountRelayQuotaRejection("degraded")
//   ②RateHint 更新在 Payload 之后、响应写出之前：payload.RateHint = Hint(...)；
//     Hint 入参=①EvaluatePair 透传的 (v.Left, v.Unlimited)——禁二次查账；
//     **Degraded→RateHint 保持 0（Hint 短路不调用）**——故障期不下发策略建议，R2-B2
// relayoffer 哨兵零新增（门槛在 handler 层组合，Service 纯 mint 不知配额——歧义最小化）
```

### rate_hint 策略（relayoffer 包内纯函数；表驱动）

```go
// func RateHint(pairLeft int64, unlimited bool, cfg HintConfig) int
//   pairLeft=EvaluatePair 的双方 min 余量（left 派生 Mbps 单调不减→与分侧派生取 min 等价，R1 合裁收口）
// HintConfig{ MaxMbps int /*env AEROFOLD_RELAY_HINT_MAX_MBPS 默认 0=关→恒 0*/ }
// 策略表：MaxMbps<=0 或 unlimited → 0；否则 min(派生 Mbps 上界, MaxMbps) clamp [1,1000]；
//   派生 Mbps = pairLeft/2592000*8/1e6 的整除下取整（够 1Mbps 才给值，否则 0）；
//   月窗秒数=固定 30 天近似 2592000，与账窗自然月（28-31 天）解耦——固定值对短月高估窗长→
//   低估 Mbps→保守向，裁定钉死（R1-B12）
// 填充点：Payload 构造中 RateHint: 0 字面行（禁绝对行号，R1-F10）→ **钉：Payload 签名不变**，
//   Service 结构加可选字段 Hint func(pairLeft int64, unlimited bool) int（nil→恒 0，零回归），
//   装配点 buildRelayOffer 注入；handler 在②点以 EvaluatePair 透传余量调 Hint 更新 payload.RateHint。
// 契约注记（C.12 措辞）：rate_hint 单位 Mbps；0=无建议（客户端自决）；非绑定；与 /pair hint_mbps 同域 [1,1000]。
```

### m2relay breaker（cmd/m2relay/main.go app 结构+handlePair 前置；hub/shaper 零触碰）

```go
// type breaker struct { win []*int64 环形秒桶; openSince time.Time; mu }
// 聚合：promMetrics.LegBytes 方法体内同步累加环形桶（cmd/m2relay/main.go；hub.go 调用点属
//   零触碰区禁改，R2-A7/R3-F2）（纯进程内，锁粒度=每秒桶原子+切换 mu）
// 判定（handlePair 升级前，ticket key 检查之后）：滑窗 Σbytes/窗秒 > env 阈值 → open
//   → http.Error 503 纯文本 "relay bandwidth breaker open" + Retry-After: <剩余秒>（新标准头）
//   + CountPairRejected("breaker_open")（新 CounterVec{reason} 闭集={"breaker_open"} 唯一调用点字面值；
//   既有 ticket/role 拒绝不并入——无调用点的 label 值违反闭集纪律，R1-B15）
//   + breakerGauge（0/1）
// 恢复滞回（唯一口径，R1-F5/B3：禁自造 closeWindow/closeThreshold——v1 矩阵与测试描述差一倍事故收口）：
//   open 后需速率 < openThreshold×0.5 **持续 WINDOW_S 秒**，且最小 open 时长 ≥ minOpen（30s）→ close
//   （防振荡；恢复检查复用同一滑窗）
// env：M2RELAY_BREAKER_BYTES_PER_S（默认 0=off）、M2RELAY_BREAKER_WINDOW_S（默认 10）、
//   M2RELAY_BREAKER_MIN_OPEN_S（默认 30）——坏值 warn+default（envInt64 先例）
// D20 占位：server 侧 env AEROFOLD_RELAY_ACCEPT_PROBE_SECONDS（默认 5，读取+注释钉触发器，
//   本单元无消费点——配置位+分支点，挂起登记）
```

### 观测三件套（obs/metrics_business.go 增量；命名/闭集/懒注册纪律照抄）

```go
// aerofold_relay_quota_rejections_total{reason} — label 闭集 {"quota","degraded"}，调用点字面值
//   （obs/metrics_business.go 本单元唯一增量=CountRelayQuotaRejection——server 抓取面）
// m2relay 侧（R1-F6 钉死：**cmd/m2relay/main.go promMetrics 私有 registry**——非 obs 包，
//   obs 懒注册指标不出现在 m2relay :9094 抓取面）：relay_pair_rejected_total{reason="breaker_open"}
//   + relay_breaker_open gauge，照 legBytes 先例 MustRegister+label 组合预初始化 0
// diag policy 投影零改动（relay_quota_bytes 已在；device 级余量走 GET relay-usage 不进 policy）
```

### 契约文档修订（T0 一并）

- docs/api/contract-v1.md：QUOTA_EXCEEDED 行（错误码表内既有行，禁绝对行号——R1-F10）语义扩为「体检中继流量配额超限（D17/C10）**或单设备中继流量配额超限（FR-8.11）**——429」；新增端点两行（POST/GET relay-usage）+追踪表行。
- docs/architecture/wire-contract-relay.md：C.12 rate_hint 措辞修订（四钉语义）+session_offer 金样 note 同步+「覆盖面注记」（WS 推送面配额+rate_hint 双盲区挂 U-M2-08 残余口径——R1-F12）。
- wire/vectors/session_offer.json：note 行更新（金样 rate_hint:0 值不动——默认关策略恒 0 自洽）；Rust 消费核验声明（aerofold-wire 不消费此文件——证据留一行）。
- 新单页 docs/architecture/relay-limits.md：双闸架构图/覆盖面（含 WS 盲区明示）/env 表/D20 占位/挂起表。

## §3 运行上下文

- Go 命令 cwd=server/ 且 `export GOCACHE=F:/workspaces/AeroFold/.gotmp/.gocache`；文档与 grep/ls 类验证命令 cwd=仓库根（R3-F9）。
- CI：integration job 真库 PG（compose --wait）；本单元新表迁移随 Migrate 自动执行（goose Up 全量）。
- 集成测试连库：DATABASE_URL/REDIS_ADDR 未设→skip（diag/relayoffer integration 头注先例；**skip≠证据**）——本地真跑先 `docker compose up -d postgres redis`（cwd=server/，compose 自动发现 server/compose.yaml）+DATABASE_URL 与 REDIS_ADDR=localhost:6379 **双设**（照 server-ci.yml integration job 同款装配取值；R3-F4：httpapi fixture 双 env skip，只起 postgres 不够）；T1/T2 的「全绿」仅在非 skip 下算数，否则以 CI integration job 取证（R2-A10）。
- m2relay 验证：本机 `go run ./cmd/m2relay`（合成 WS 腿测试照 hub_test 手写 conn 先例）——不需 ECS 部署（breaker 是进程内纯逻辑）；**T5 无 ECS 部署面**（与 U-M2-04/05 不同：零部署单元，集成测试+真库 CI 即实链）。

## §4 任务块

### T0 — 迁移+契约修订+单页

画像: 性质=配置; 难度=机械; 领域词=[goose 迁移, 契约修订, 架构单页, D20 占位]
技能消费: verification-before-completion

步骤：1. migrations/0005_relay_usage.sql（矩阵 DDL 逐字）。**警示（fresh-F1 实证）**：迁移文件任何 `--` 注释行不得含 "+goose" 注解前缀 token——goose v3.28（go.mod 钉死）sqlparser 对含该前缀的注释行做注解 EqualFold 精确匹配，未支持注解（如 Down 声明）=errInvalidAnnotation=store.Migrate 全链炸且 T0 的 grep/ls 验证抓不到（T1 连库才炸）；既有 0001-0004 仅裸 Up 注解先例。+确认 migrations.go embed 通配已覆盖。2. contract-v1.md QUOTA_EXCEEDED 扩行+两端点行+追踪表；wire-contract-relay.md C.12 措辞+金样 note+覆盖面注记（注记含 U-M2-08 字样）；session_offer.json note 行更新（含 U-M2-08 字样）。3. docs/architecture/relay-limits.md 单页（≤80 行：双闸图/覆盖面含 WS 盲区/env 表/D20 占位/挂起表照 §0）。4. server 侧 env AEROFOLD_RELAY_ACCEPT_PROBE_SECONDS 读取位（cmd/server/main.go **包级 var** `relayAcceptProbeSeconds = envInt(...)`——包级免 declared-and-not-used 编译错，R2-A11；恒默认 5+D20 触发器注释；无消费点）。

验证期望：`ls server/internal/store/migrations/0005_relay_usage.sql`；`grep -c "device_relay_usage\|relay_usage_events" server/internal/store/migrations/0005_relay_usage.sql` =2（两表在场）；`grep -c "relay-usage" docs/api/contract-v1.md` ≥3；`grep -c "U-M2-08" docs/architecture/wire-contract-relay.md` ≥1（覆盖面注记新 token，基线 0——rate_hint 基线已 5 处恒真弃用，R2-A4 假绿锚修复）；`grep -c "U-M2-08\|配额" wire/vectors/session_offer.json` ≥1（note 新 token，基线 0）；`grep -c "relay_quota\|配额" docs/architecture/relay-limits.md` ≥1；`grep -c "AEROFOLD_RELAY_ACCEPT_PROBE_SECONDS" server/cmd/server/main.go` ≥1（触发器注释若复述键名会 +1——禁钉 =1，R3-F8）；`git diff --stat main -- crates/ tools/quicprobe` =空。（写入↔验证锚对齐补三条，R1-B7）

### T1 — PG 配额账本+上报端点

画像: 性质=新增; 难度=集成; 领域词=[PG 账本, 幂等键, 月窗, REST 端点, fail-open]
技能消费: [test-driven-development, systematic-debugging（断言分诊）]

步骤（TDD）：1. relayquota 包（Service/Record/Remaining/Evaluate/EvaluatePair 照矩阵——EvaluatePair 归 T1 创建（quota_evaluate_fail_open 即测其 fail-open 收口，fresh-F2）；Record 用 BEGIN+事件表 INSERT ON CONFLICT+`INSERT ... ON CONFLICT (device_id,month) DO UPDATE SET bytes_used = bytes_used + EXCLUDED.bytes, updated_at = now()`+RowsAffected 判定）。2. httpapi 两端点（校验链照矩阵含 reporter 角色绑定；sessionDeps 加 RelayQuota *relayquota.Service）+cmd/server/main.go 唯一装配点（AEROFOLD_RELAY_DEVICE_QUOTA_BYTES→envInt→int64 转换→NewService+值打包，R1-F1/R3-F5）。3. diag.Service 加可选字段 RelayQuota *relayquota.Service（nil→跳过并账），main.go diag 装配处注入与 sessionDeps 同一实例（R2-A2 接线钉死）。Submit 成功路径（事务提交后）同步 Record，Record err→warn 不失败 Submit（少算=安全向）（C10 并账；诊断账与月账独立判定并存——Submit 既有 24h 配额判定不动）。**来源钉死（R1-F2）**：sessionID=Submit 事务内读 adopted_by_session 列值（0004 已有列；SubmitInput 无 SessionID 字段，禁传空串——空串让 PK=("","diag") 全局碰撞）；NULL→跳过 Record（探针未被会话收养即无会话键）；仅 in.ProbeBytesViaRelay != nil && *in.ProbeBytesViaRelay > 0 才 Record（nil/0 不占幂等键——0 字节先占键会让后续真实上报被幂等吸收，C10 并账系统性归零陷阱）；同会话多 check 首报钉键=少算方向（安全向）。**测试种子（litmus-C1）**：现库该列无生产写入方恒 NULL——集成测试 fixture 先 `UPDATE link_checks SET adopted_by_session=<种子会话 id>` 再 Submit（Submit 事务首个 SELECT 需扩读该列，*string 承接）；禁越界让 Submit 写该列（写入方属后续单元）。4. 具名测试（集成，真库；placement=quota_record_idempotent_replay/quota_month_window_reset/quota_evaluate_fail_open→relayquota 包，quota_remaining_unlimited_when_zero（GET 200 断言需 httpapi fixture）与 usage_endpoint_*→httpapi 包，diag_submit_feeds_device_ledger→diag 包 integration 文件（fresh-F3））：quota_record_idempotent_replay（同键重放 recorded=false 且账不增）/quota_month_window_reset（注钟跨月账重置旧月留存）/quota_remaining_unlimited_when_zero（quota=0→unlimited；GET 200 断言 quota_bytes=0/used 直出/unlimited:true——字段形状防反推取数，R3-F3）/usage_endpoint_party_only（非当事方 404）/usage_endpoint_rejects_bad_reporter（guest2→400）/usage_endpoint_reporter_must_match_role（guest 身份报 host→400 角色不匹配，R1-B4）/usage_endpoint_bytes_must_be_positive（0/-1→400）/diag_submit_feeds_device_ledger（Submit 后月账含 probe bytes）/quota_evaluate_fail_open（PG 错误注入→Allowed=true+Degraded=true；注入手段=Service 指向已关闭 pool（连接失效态），禁 DROP TABLE——真库共享面，fresh-F7）。

验证期望：`go test -tags integration -race -count=1 ./internal/relayquota/... ./internal/httpapi/... ./internal/diag/...` 全绿——**具名测试=集成 tag（//go:build integration），本地无 tag 跑不到，必须带 -tags integration；且本地无 DATABASE_URL→skip≠证据（§3 连库说明，R2-A10）**（R1-B6 实证 diag_integration_test.go 首行先例）；具名在场=全名锚定（R1-F11/B14：禁既有 TestQuotaExceeded 凑数）：`go test -tags integration -list "Test" ./internal/relayquota/... ./internal/httpapi/... ./internal/diag/... | grep -cE "^Test(QuotaRecordIdempotentReplay|QuotaMonthWindowReset|QuotaRemainingUnlimitedWhenZero|UsageEndpointPartyOnly|UsageEndpointRejectsBadReporter|UsageEndpointReporterMustMatchRole|UsageEndpointBytesMustBePositive|DiagSubmitFeedsDeviceLedger|QuotaEvaluateFailOpen)$"` =9。

### T2 — mint 门槛+429

画像: 性质=新增; 难度=集成; 领域词=[门槛谓词, 429, QUOTA_EXCEEDED, 拒绝前置, 组合层]
技能消费: [test-driven-development, systematic-debugging]

步骤（TDD）：1. relayoffer_handler.go 组合层门槛（矩阵逐字；StateAllowed/Configured 之后、Payload 之前 429 早退；EvaluatePair 唯一入口禁散写双方 min；fail-open Degraded 放行）。**②点 hint 更新归 T3**（届时 Service.Hint 才创建），T2 不动 payload.RateHint（R2-A5 任务切分正交）。quota_gate_* 五测试落**新建** server/internal/httpapi/quota_gate_integration_test.go（//go:build integration 文件头；fail_open 需真库错误注入，R2-A3/B3）——既有 relayoffer_handler_test.go/relayoffer_integration_test.go **字节级不动**（R3-F7/B2：禁追加）。**fixture 注入（litmus-C2）**：RelayQuota 注入用**新增**构造器变体（落新建 quota_gate 文件或 sessions_integration_test.go——后者不在字节级不动名单可改）；**禁改 newSessFixtureRelay 既有签名**（其调用点全在不动名单文件内，改签名=波及不动名单）。2. obs.CountRelayQuotaRejection（label 闭集 {"quota","degraded"}+懒注册）。3. 具名测试：quota_gate_blocks_over_quota_party（一方超额→GET 429 QUOTA_EXCEEDED+details 含 left）/quota_gate_rejects_both_when_one_over（仅 host 超额→guest 侧 GET 也 429——**双方任一超额即拒，语义钉死：会话是共享成本**）/quota_gate_fail_open_on_db_error（错误注入→200+degraded 计数；注入手段同 T1=已关闭 pool，fresh-F7）/quota_gate_default_off_never_blocks（quota=0 任意账→恒 200）/quota_gate_state_checks_unchanged（pending/terminal 仍 409 先行——门槛叠加不破坏既有校验序）。

验证期望：`go test -tags integration -list "Test" ./internal/httpapi/... | grep -cE "^Test(QuotaGateBlocksOverQuotaParty|QuotaGateRejectsBothWhenOneOver|QuotaGateFailOpenOnDbError|QuotaGateDefaultOffNeverBlocks|QuotaGateStateChecksUnchanged)$"` =5（全名锚定+集成 tag，照 T1 口径，R2-A3/B3）；`go test -tags integration -race -count=1 ./internal/httpapi/...` 全绿（skip≠证据，见 §3）；`grep -c "QUOTA_EXCEEDED" server/internal/httpapi/relayoffer_handler.go` ≥1（字面值形态，diag.go 先例——B 转A 实证）；既有 relayoffer_handler_test.go+relayoffer_integration_test.go 全绿零删改（R2-A12 实名）。

### T3 — rate_hint 策略填充

画像: 性质=新增; 难度=机械; 领域词=[纯函数策略, 表驱动, 契约注记, 金样自洽]
技能消费: test-driven-development

步骤（TDD）：1. relayoffer.RateHint 纯函数+HintConfig（矩阵逐字；表驱动测试：默认关恒 0/unlimited 恒 0/余量派生下取整/clamp 边界 1 与 1000/固定 2592000 窗长保守向）。2. Service.Hint 可选字段（func(pairLeft int64, unlimited bool) 签名照矩阵；nil→恒 0）+handler 矩阵②点（Payload 后）以 EvaluatePair 透传余量更新 payload.RateHint。3. 装配点 buildRelayOffer 注入（env AEROFOLD_RELAY_HINT_MAX_MBPS 默认 0=关）。4. 金样核验：session_offer.json rate_hint:0 与默认关自洽+note 更新（T0 已做，此处断言）。

验证期望：**5 个独立顶层** TestRateHint* 函数（禁 t.Run 子测试——-list 不列子测试，R2-A8）：`go test -list "TestRateHint" ./internal/relayoffer/... | grep -c "TestRateHint"` =5；`go test -race ./internal/relayoffer/...` 全绿；`grep -c '"rate_hint": 0' wire/vectors/session_offer.json` =1（金样不动）；既有 relayoffer/service_test.go 零红（R2-A12 实名）。

### T4 — m2relay breaker

画像: 性质=新增; 难度=判断; 领域词=[滑动窗聚合, 滞回, 503 熔断, 哑管不破, env 钉扎]
技能消费: [test-driven-development, systematic-debugging（振荡类竞态 ≥3 次失败升级）]

步骤（TDD）：1. main.go app 加 breaker（矩阵逐字；环形秒桶+**promMetrics.LegBytes 方法体内**同步累加（cmd/m2relay/main.go；hub.go 调用点属零触碰区禁改——否则踩 T4 自设 diff 空 断言返工，R2-A7）+handlePair 升级前判定插入 ticket key 检查之后）。2. 503+Retry-After 头+CountPairRejected("breaker_open")+breakerGauge（promMetrics 私有 registry——矩阵 R1-F6，禁 obs 包）。3. env 三件（默认 off；坏值 warn+default）。**测试时间轴（litmus-C3）**：具名测试经 env 调小 M2RELAY_BREAKER_WINDOW_S/MIN_OPEN_S（如 1/1）压缩时间轴，禁长真 sleep（-count=1 下慢且抖、白耗升级额度）；桶时间源=time.Now，禁新增注入钟面（矩阵无此契约）。4. 具名测试（main_test.go 先例形态/或拆 breaker_test.go 同包）：breaker_off_by_default（env 缺→任意流量不 503）/breaker_opens_over_threshold（合成推流越阈→503+Retry-After 头在+计数+gauge=1）/breaker_hysteresis_no_flap（超阈开→降流至 open×0.5 以下持续 WINDOW_S→恢复；开窗期内即使瞬时低速率不恢复——恢复口径=矩阵唯一口径，禁自造 close 阈，R1-F5/B3）/breaker_min_open_time（降流即刻仍 open 直至 minOpen）/breaker_env_invalid_falls_back（坏值→off+warn）/breaker_shaper_untouched（熔断开期间既有腿 CREDIT 授予序列不变——shaper 测试套件回归锚）。5. 振荡类测试 ≥3 次修复失败→升级上报（禁死磕）。

验证期望：`go test -list "Test" ./cmd/m2relay/... | grep -cE "^Test(BreakerOffByDefault|BreakerOpensOverThreshold|BreakerHysteresisNoFlap|BreakerMinOpenTime|BreakerEnvInvalidFallsBack|BreakerShaperUntouched)$"` =6（全名锚定，fresh-F4）；`go test -race -count=1 ./cmd/m2relay/...` 全绿；hub_test 23+shaper_test 8 零红零删改（`git diff --stat main -- server/internal/relay/` =空）。

### T5 — 集成核验+证据

画像: 性质=文档; 难度=集成; 领域词=[真库集成, 观测核销, gate 证据, 负向断言]
技能消费: [verification-before-completion, code-review（备选双轴走查）]

步骤：1. 端到端集成测试补齐：**新建具名** quota_e2e_report_then_gate（httpapi integration（//go:build integration 文件头）：POST relay-usage 上报至超额→GET relay-offer 429→GET relay-usage used/left 反映，真库全链——litmus-C4 根钉，防「复用 T1/T2 已覆盖=零操作过闸」读法）。2. `go test -race -count=1 ./...` 全绿+`go test -tags integration -race -count=1 ./...` 全绿+`go vet ./...` 零告警。3. 写 .campaign/evidence/m2/u06-limits-metering.md（六节照 U-M2-05 惯例：交付面/验证矩阵实录/V 核销/G4/差异与待办（挂起表全量+WS 盲区残余口径明示+Scope Change 登记）/结论提请 gate）。4. 收尾核验：`git diff --stat main -- crates/ tools/quicprobe` =空（Rust 零改动）；`git diff --stat main -- server/internal/relay/` =空（数据面零回归）；CI workflow_dispatch 取证（编排者执行，证据回填 run id）。

验证期望（逐条列举，fresh-F5）：①`go test -race -count=1 ./...` 全绿（cwd=server/）②`go test -tags integration -race -count=1 ./...` 全绿且非 skip（§3 双 env）③`go vet ./...` 零告警④`go test -tags integration -list "Test" ./internal/httpapi/... | grep -c "TestQuotaE2EReportThenGate"` =1（litmus-C4 全链具名锚）⑥`git diff --stat main -- crates/ tools/quicprobe` =空 且 `git diff --stat main -- server/internal/relay/` =空；`test -f .campaign/evidence/m2/u06-limits-metering.md`；证据含 V1-V6 核销表与挂起登记节。

## §5 验收判据 V1-V6

| # | 判据 | 锚 |
|---|---|---|
| V1 | 迁移+契约：0005 两表在场；contract-v1 扩行+两端点；C.12 四钉措辞；金样 rate_hint:0 不动+note 更新；relay-limits.md 单页含 WS 盲区（配额+rate_hint）明示 | T0 |
| V2 | 配额账本：幂等重放账不增；跨月重置旧月留存；quota=0 unlimited；fail-open（PG 错误→放行+Degraded）；diag probe 并账（adopted_by_session 源）；reporter 角色绑定代报 400 | T1 |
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

## 技能消费裁定（litmus 彩排回写，工序 4）

| 任务 | 预绑定 | 理由（挂风险形状） |
|---|---|---|
| T0 | verification-before-completion | goose 注解炸弹（fresh-F1）爆炸点在 T1 连库，本任务 grep 验证面天然弱+假绿锚有前科（R2-A4）——收尾逐条实证、确认计数非恒真是唯一防线 |
| T1 | test-driven-development + systematic-debugging（断言分诊） | 幂等键 ON CONFLICT+RowsAffected 双保险=TDD 红绿典型面；跨月注钟/fail-open 注入/adopted_by_session 种子断言密集，红灯需假设驱动分诊 |
| T2 | test-driven-development + systematic-debugging | 429 早退插序+nil 缺省陷阱（R3-F1）：blocks_over_quota_party 先红再绿；红灯区分门槛 bug vs fixture 注入缺口（C2 形状）靠分诊 |
| T3 | test-driven-development | 纯函数策略表（clamp 边界/整除/恒 0 面）=表驱动红绿最典型形状；机械难度无 debugging 面 |
| T4 | test-driven-development + systematic-debugging（振荡类竞态 ≥3 次失败升级） | 滑窗+滞回+minOpen 并发面（-race）、时间轴压缩（C3）、hub.go 禁区自设 diff 断言——竞态红灯需分诊+升级纪律防死磕 |
| T5 | verification-before-completion + code-review（备选双轴走查） | 假绿汇总层：skip≠证据、双 env、diff 空负向断言、证据六节完整性——收尾验证纪律最强匹配；code-review 做 V1-V6 对表走查 |

- 全任务不绑 superpowers:writing-plans（plan 已终稿，执行者无 plan 写作面）；不绑 resolving-merge-conflicts（单元分支基线固定，rebase/merge 属编排者收尾职责，执行期冲突升级编排者而非执行者自裁）。

## §8 执行期勘误（预留）

（本节=同域登记表检查结果与收尾期勘误回写落点（检查 plan 期已裁定，无 T0 步骤——R2-B6 悬空指针清理）。同域登记表=docs/known-issues.md 与 docs/TODO.md 的 open 项，域=限速/配额/计量/中继面。**plan 期裁定（R1-B9）**：TODO 2026-09-22「Idempotency-Key 三端点统补」不命中 relay-usage——通知型幂等端点（POST 幂等吸收 200）非 Idempotency-Key 机制域；触发器照旧。**执行期勘误（CI 36131328971 实证——skip≠证据活案例：本地无库三轮审查未抓到 SQL 列名错）**：
①矩阵月账 upsert 模板双错：`EXCLUDED.bytes` 应为 `EXCLUDED.bytes_used`（device_relay_usage 列名，42703）；裸 `bytes_used = bytes_used` 在 DO UPDATE 语境歧义（42702）→修法=`INSERT INTO device_relay_usage AS dru ... DO UPDATE SET bytes_used = dru.bytes_used + EXCLUDED.bytes_used, updated_at = now()`（relayquota/service.go 实文为准，本行即勘误后真源）。
②T2 种子 helper 同款列名勘误（quotaGateSeed：EXCLUDED.bytes_used）。
③验证面缺口：本地无 golangci-lint（CI test job 门禁独有），T0 占位包级 var 触发 unused——修法=//nolint:unused+理由注；后续单元 plan 验证矩阵考虑纳入本地 lint 面。
**stage1 偏差登记（R2-A9，Global Constraints「偏差记 §8」条款）**：①diag policy 投影 stage1 写「扩键 MINOR」→本单元钉零改动（device 级余量走 GET relay-usage 不进 policy），扩键挂 U-M2-08；②accept 推送面闸 stage1 写「accept 推送跳过」→维持跳过+挂 U-M2-08（理由见 §0 挂起行）。）

---
*审查总结（工序 3/3.5/4 完成）：R1 合裁 28 项（A13+B19 去重）→R2 16 项→R3 9 项→fresh 闸口 7 项→litmus 4 项必修+技能映射回写，累计 64 项发现全落修（10 行审计总线=.caliber/review-logs/2026-09-25-u-m2-06-limits-metering-plan.md）。版本链：v1（1fcf51d）→v2 R1 合裁（d8d45ca）→v3 R2 合裁（81345af）→v4 R3 合裁+编排者复核收敛（7cd3db2）→v5 fresh 闸口 PASS（4466cef）→v6 litmus READY。*
