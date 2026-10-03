# relay-limits — 中继限速准入计量配额与成本熔断（U-M2-06）

> 域当前真相单页：双闸架构/覆盖面/env/D20 占位。唯一真源 = docs/plans/2026-09-25-u-m2-06-limits-metering-plan.md（契约矩阵）。修订 = 原地更新 + [MODIFIED 日期]。

## 双闸架构

```
            ┌──────────────── server（配额闸①，PG 账本面）────────────────┐
 POST ──────▶ /sessions/{id}/relay-usage  上报 → relay_usage_events（幂等键
 GET  ──────▶ /sessions/{id}/relay-usage  余量 → device_relay_usage 月账）
 GET  ──────▶ /sessions/{id}/relay-offer ─[EvaluatePair 双方余量 min]─▶ 200
            │                                        └─ left<=0 ─▶ 429 QUOTA_EXCEEDED
            └────────────────────────────────────────────────────────────┘
            ┌──────────────── m2relay（成本熔断闸②，进程内）──────────────┐
 WS /pair ─▶ 升级前滑窗聚合（promMetrics.LegBytes 环形秒桶）─超阈▶ 503
            │   纯文本 + Retry-After；恢复滞回（0.5×阈值持续窗+minOpen）    │
            └────────────────────────────────────────────────────────────┘
```

- 闸①持久化 = PG（单设备月账 + 幂等事件表，0005_relay_usage.sql）；m2relay 无 DB 连线，闸②纯进程内（单实例拓扑 = 进程内计数即全局）。
- fail-open 纪律：PG 不可用 → 配额判定放行 + warn + 计数（限额是成本闸非安全闸）；上报/查询路径如实 503（fail-open 只保护判定路径）。
- rate_hint：mint 时纯函数策略（relayoffer 包），默认关/unlimited → 恒 0；四钉语义见 wire-contract-relay.md C.12。

## 覆盖面（WS 推送面 D-15 裁定，原盲区已收口）

| 面 | 配额闸 | rate_hint |
|---|---|---|
| server REST `GET relay-offer` | 429（U-M2-06 T2） | 策略填充（U-M2-06 T3） |
| relay-usage 上报/查询（REST） | 记账+余量面（T1） | 不适用 |
| m2relay `/pair` WS 升级前 | breaker 503（T4） | 不适用 |
| **WS 自动推送面（`connect.session_offer`）** | **配额不前置执法——执法点维持三处（pair accept/relay-offer GET/relay-usage 记账），D-15 裁定** | **rate_hint 已填充（U-M2-08）** |
| `POST /checkup/relay-offer`（PC-02 C9） | 429（每设备限流+relayquota 双方任一超额，mint 前置门槛） | 不适用（伪会话票对无 rate_hint 消费面） |

> WS 推送面裁定（2026-09-26 U-M2-08，D-15）：推送面已补 rate_hint 填充；配额不前置执法——执法点维持 pair accept / relay-offer GET / relay-usage 记账三处。

## 体检面（PC-02，[MODIFIED 2026-10-04]）

体检（checkup）中继对照腿进入双闸与计量口径——探针流量不豁免、不旁路：

- **环回路径经 shaper**：Layer C solo 环回 = 本机双 RelayConn（host+guest）经 m2relay 真中继路径，环回流量**经 shaper 整形**——测得的中继对照吞吐即整形后画像（非裸中继能力上限，报告解读口径）。
- **计量口径 `kind='checkup'`**：checkup 伪会话票对（`POST /checkup/relay-offer` 铸，伪 sid 与真实会话 sid 恒异）经 m2relay 走 internal relay-usage（§3.10 契约面）上报时，解析链命中 `0007_checkup_relay_offers` 表 → `relay_usage_events` 落 **`kind='checkup'` 独立幂等槽**（与真实会话 `(session_id,'relay')` 权威槽互不占用——sid_map 禁指真实 session_id，占槽毁权威计量）。
- **月账归请求设备**：checkup 字节归属 = `requester_device_id`（mint 时记录，跳过 GetParties）——`device_relay_usage` 月账与配额同池扣减（防体检旁路配额）。

## env 表

| env | 默认 | 语义 | 交付 |
|---|---|---|---|
| `AEROFOLD_RELAY_DEVICE_QUOTA_BYTES` | 0=off（恒装配，判定 unlimited；记账不受 off 影响） | 单设备月度中继流量配额（bytes） | T1 |
| `AEROFOLD_RELAY_HINT_MAX_MBPS` | 0=关（恒 0） | rate_hint 策略上限，clamp [1,1000] | T3 |
| `AEROFOLD_RELAY_ACCEPT_PROBE_SECONDS` | 5 | **D20 占位**：探针时长配置位+分支点，本单元无消费点 | T0 读取位 |
| `M2RELAY_BREAKER_BYTES_PER_S` | 0=off | m2relay breaker 阈值（bytes/s） | T4 |
| `M2RELAY_BREAKER_WINDOW_S` | 10 | 滑窗秒数 | T4 |
| `M2RELAY_BREAKER_MIN_OPEN_S` | 30 | 最小 open 时长（防振荡） | T4 |

## D20 占位

D20 探针时长实测裁决（5s vs 30s）挂起（触发器 = 中继通道可用性恢复，KI-018；测量程序已钉 U-M1-07 plan v3.1）。本单元交付 = 配置位 `AEROFOLD_RELAY_ACCEPT_PROBE_SECONDS` + 分支点，不重建测量程序；实测恢复时经该值接入 accept 探针分支。

> [MODIFIED 2026-09-25] U-M2-07 T3：D20 已定案——维持 5s（`AEROFOLD_RELAY_ACCEPT_PROBE_SECONDS` 默认 5，零配置 diff）；裁决/依据/重审条件见 `docs/adr/ADR-0009-d20-relay-probe-duration.md`（挂起项表勾销由 U-M2-07 T4 收口盘点统一处理）。

## 挂起项（带触发器）

| 项 | 触发器 |
|---|---|
| D20 探针时长实测裁决（5s vs 30s） | 中继通道可用性恢复（KI-018 触发；测量程序已钉 U-M1-07 plan v3.1）——**【2026-09-25 勾销→ADR-0009：维持 5s】** |
| rx 8MiB/s 中继限速裁决 | 同上（shaper 默认参数本单元不动）——**【2026-09-25 U-M2-07 终裁：维持（三网实测 4.19Mbps≪67Mbps）】** |
| 客户端 relay-usage 上报发送侧（Rust） | U-M2-08 真链路集成（Scope Change 已裁定） |
| **WS 自动推送面（connect.session_offer）的配额闸** | ——**【2026-09-26 U-M2-08 T7 终裁：配额不前置执法（D-15）——执法点维持 pair accept / relay-offer GET / relay-usage 记账三处】** |
| **WS 自动推送面的 rate_hint**（原推送载荷恒 0，R1-F12） | ——**【2026-09-26 U-M2-08 T7 已填充：推送面消费同一 Hint 闭包（与 GET relay-offer 同源同短路）；默认部署 hint 关=0】** |
| m2relay per-sid 权威计量导出 | 配额规避行为/审计需求出现 |
| breaker 降速模式（throttle） | 拒斥式熔断生产实证过钝 |
| m2relay 多实例化 | 单实例拓扑假设失效（进程内 breaker 需重设计） |
| mid-session 配额行为（在途会话降速/砍） | 产品面诉求出现（道层③禁中途砍） |
| 计费/审计账本 | 产品面需求出现 |
