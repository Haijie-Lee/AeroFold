# U-M1-05 Plan — tus 降级接口与 /diag/* 体检信令（含探针计量配额）（plan v2）

> SRS = docs/AeroFold-需求规格与技术架构方案.md（行号 v0.5 版本）；**契约 = .campaign/evidence/m0/u02-api-contract.md（R-CONTRACT-1：契约是接口规范源，SRS §6.5/§6.6 降级为摘要——两者冲突时契约赢）**。错误码只取契约 §2.2 表 16 码（本单元用 VALIDATION_FAILED(400)/SESSION_NOT_FOUND(404)/SESSION_STATE_CONFLICT(409)/PAYLOAD_TOO_LARGE(413)/RATE_LIMITED(429)/QUOTA_EXCEEDED(429)/UPLOAD_OFFSET_MISMATCH(409)/INTERNAL_ERROR(500)，全部在册）。

## §1 单元目标（M1 草案行逐字）

tus 兼容接口（仅降级路径，§6.5 `Upload-Offset-Authority` 语义）+ `/diag/*` 体检信令 + `link_checks` 表 + 探针流量单列计量与配额（FR-9.11 / C10 / D17 默认关闭）。gate 证据：`.campaign/evidence/m1/u05-tus-diag.md`。

## §2 Global Constraints

- D1 事实源：状态只认落盘文件；D2 不实现：程序层只编排；D3 门：证据齐才迁移；D4 不稀释：不折叠 caliber 停止点。
- R-CONTRACT-1 延续：错误码字面值只取契约表 16 码。
- R-ID-FORM 延续：外露资源 id = `<prefix>_` + 22 字符 base64url（dev_/key_/sess_/file_ 判例）。
- 文档红线：token/密钥/个人信息不进 docs/；evidence 脱敏（JWT/签名仅留前缀+REDACTED）。

## §3 执行期裁定（Q1-Q16；调查实证 2026-09-22）

- **Q1 tus 数据面深度 = M1 信令计量口径**。PATCH 收到的 body 丢弃不缓冲（io.Copy(io.Discard) 计数推进偏移）——服务端零存储（C3）+ M1 定位「信令骨架」（SRS :2270 M1 交付物「可 curl 跑通的云端服务（零存储）」）。字节→接收端的中转面挂起（触发：客户端降级路径实现单元，U-M1-07 后评估）。偏移/计量落点 = files 表既有列（upload_id 回填 + transferred_bytes 推进），**零新表**。
- **Q2 upload 创建端点 = POST /api/v1/uploads**（tus Creation 语义：Upload-Length 头必填 + 请求体 {session_id, file_id}）。契约 §3.7 表只有 PATCH/HEAD/DELETE/downloads 四行、SRS §4.2 写 `POST /files`——两处均不可直接执行（契约缺创建行；POST /files 与既有 POST /sessions/{id}/files 混淆）。本裁定补契约缺口，REVISION v1.4 提案登记（§11）。创建后回填 files.upload_id，201 + Location: /api/v1/uploads/{upload_id} + Upload-Offset: 0。
- **Q3 GET /downloads/{file_id} M1 不挂载**。理由：M1 无数据面，挂一个恒错端点比不挂更误导；router.go 挂载位注释「随端点包落地逐一追加」是既定分期模式。挂起清单登记（触发：降级数据面单元）。router tus 组注释留挂载位一行。
- **Q4 /diag 端点集 = 契约 G2 三端点逐字**：POST /diag/checks（发起）、GET /diag/checks/{id}（结果快照）、GET /diag/policy（档位与配额下发）。
- **Q5 体检结果上报通道 = POST /diag/checks 双语义**。契约缺口：diag.completed 方向「本地→UI/C」的 C 侧消费通道未闭合（契约只有发起 POST + 查询 GET）。裁定：请求体带 check_id = 结果上报（更新该行测量列）；不带 check_id = 发起（建行返回新 check_id + 预估）。零新端点、幂等键天然 = check_id。REVISION 提案登记（§11）。Ruling：M2 客户端联调若 REVISION 另有裁定再回写。
- **Q6 WS diag.* 事件服务端不实现**。SRS §6.6 :2127-2132 方向列「本地→UI」（仅 completed :2130 多「/C」= Q5 上报通道）——进度事件不经服务端；契约 :163「进度走 WS」指客户端本地 WS 通道形态，非服务端转发。服务端 WS 白名单零新增。
- **Q7 link_checks 主键 = check_id UUID**。0002 迁移已建 sessions.link_check_id UUID 列——TEXT 主键会逼出 ALTER；应用侧 crypto/rand 生成 UUIDv4（go.mod 无 google/uuid，手写 v4 十行，不引依赖）。**R-ID-FORM 显式豁免**：check_id 为 UUID 列型（sessions.link_check_id FK 约束系于此）+ 值形态随列型，不适用 <prefix>_ 22 字符判例——外露资源 id 判例豁免仅此一处，Q7 裁定留痕。0004 内补 sessions.link_check_id → link_checks(check_id) FK（U-M1-04 挂起⑭「目标表后建则后补 FK」判例）。
- **Q8 profile 枚举 = 契约三值 quick|standard|deep**。契约 §3.9 是规范源；link_checks.profile 列 CHECK 照三值建（SRS :1929 注释两值属摘要降级，迁移注释记更正）。est 常量仅 quick/deep 两档有参数（standard 沿用 quick 预估——SRS §4.1.9 档位表只有快速/深度两档；Ruling 留痕）。
- **Q9 探针配额 = 设备 24h 滚动窗累计 probe_bytes_via_relay**。SUM(probe_bytes_via_relay) WHERE device_id=$1 AND started_at >= now-24h + 本次上报值 > quota → 429 QUOTA_EXCEEDED（拒绝落表）。默认 quota = 2_147_483_648 B（2 GiB = 2^31 精确值；依据 SRS §4.1.9 成本估算「深度档含中继基线单次 440 MB、每设备每月约 1 次」→ 2 GiB/日为宽松防滥用上限）。GET /diag/policy 响应 relay_quota_bytes 暴露。**机制在 M1 落地，数值调整挂 REVISION**。
- **Q10 tus 鉴权与状态门**。JWT auth.Middleware 全组（契约 :23「鉴权豁免 仅 GET /health 与 POST /devices/register 免鉴权」——其余全鉴权）。当事方校验：Create/Patch = sender 专属（上传是发送端行为）；Head/Delete = 双当事方。会话状态门：Create 要求 state=transferring（降级路径已定，SRS §5.4 状态机降级链终点）；Patch 允许 transferring+paused（断点续传恢复语义）；Head 双态同 Patch；Delete 允许 transferring+paused。**Patch/Delete 不触发会话状态迁移**（与 resume-state 触发点解耦，最小面）。
- **Q11 tus 组零限流**。契约 §2.3 限流域 = 配对/密钥域；PATCH 是数据面高频（60s/20 次 IP 桶会直接打断分片上传）。diag POST /diag/checks 用 IP 维 Check + ip 维全计数 Record（拒绝/400/409/429 Record(false)、404 不计、成功 Record(true)——R-I7 判例即全计数口径，详见 §4.2/§7；低频控制面）。GET 不限流（既有口径）。
- **Q12 upload_id 形态 = upl_ + 22 字符 base64url**（R-ID-FORM 判例；NewID 归 internal/tus）。幂等：目标 file 已有 upload_id（非 NULL）→ 409 SESSION_STATE_CONFLICT（复用在册码；16 码表无 UPLOAD_EXISTS，不造码）。
- **Q13 file.state 触发点 = Patch 首片**。files.state pending→transferring 在 Patch 推进且当前 state=pending 时同条件 UPDATE 触发（U-M1-04「POST candidates→accepted→connecting」同构判例）；transferring 态再 Patch 仅推进 transferred_bytes。**Create 重置计量**：SetUploadIDAndReset 成功路径同 UPDATE 置 transferred_bytes=0（新上传从 0 开票——DELETE 后复创语义自洽：201 Upload-Offset: 0 与库内计量一致；file.state 已 transferring 则保持，AdvanceOffset 的 pending 触发自然跳过）。Delete 不回滚 file.state（裁定：只清 upload_id 绑定——file 可能已 transferring 过半，回滚 pending 属语义伪造）。
- **Q14 need_confirm = profile==deep 恒 true**。契约 :159 判定输入「蜂窝网络」服务端不可知（请求体无 network 字段）——保守安全向：深度档恒标记，客户端按本地网络类型决定是否弹二次确认（policy.cellular_confirm_required=true 同步下发）。「确认后 WS 才会推 diag.started」不适用——diag.started 本地→UI 不经服务端（Q6，SRS 方向列权威）。Ruling 留痕。
- **Q15 mbps 上界 = 解析值 ≤ 999999.99 且小数位 ≤ 2**（**KI-015 登记表消费义务**：NUMERIC(8,2) 上界 10^6-0.01；「< 10^6」不够——"999999.995" 过 ParseFloat 且 < 10^6，写库四舍五入为 1000000.00 溢出 500，故收紧到列精度内；diag uplink_mbps/downlink_mbps 是新入口，不在 KI-015 触发条件「M2 契约负例集」内就先守住——超界 400 VALIDATION_FAILED fields=["uplink_mbps"]/["downlink_mbps"]，服务端不再新增同型 known-issue）。
- **Q16 peer_device_id 引用校验**。link_checks.peer_device_id NOT NULL REFERENCES devices——发起时值不存在会违反 FK 炸 500。发起路径校验设备存在性（SELECT devices WHERE device_id=$2），不存在 → 400 VALIDATION_FAILED fields=["peer_device_id"]（值域校验含引用存在性；不造新码）。

## §4 契约形状（逐字）

### 4.1 tus 组（契约 §3.7 + Q2 补创建行）

```
POST /api/v1/uploads          Bearer JWT; sender 专属
  请求头: Upload-Length: <int64 必填>
  请求体: {"session_id": "sess_...", "file_id": "file_..."}
  201 响应头: Location: /api/v1/uploads/{upload_id}
             Upload-Offset: 0
             Tus-Resumable: 1.0.0
  错误: 400 VALIDATION_FAILED(缺头/缺字段) | 404 SESSION_NOT_FOUND(session/file 不存在或非当事方)
       | 409 SESSION_STATE_CONFLICT(state 门/file.state 门/已有 upload_id/size 不一致)

PATCH /api/v1/uploads/{upload_id}   Bearer JWT; sender 专属
  请求头: Upload-Offset: <int64 必填>; Content-Type: application/offset+octet-stream 必填
  请求体: 原始字节流（服务端丢弃计数，M1 零数据面——Q1）
  204 响应头: Upload-Offset: <推进后的新偏移>; Tus-Resumable: 1.0.0
  错误: 400 VALIDATION_FAILED(缺头/Content-Type 不符) | 404 SESSION_NOT_FOUND(upload_id 无主或非 sender)
       | 409 UPLOAD_OFFSET_MISMATCH(头偏移≠当前偏移) | 409 SESSION_STATE_CONFLICT(state 门)
       | 413 PAYLOAD_TOO_LARGE(单次 body 超 64 MiB，或 当前偏移+body 字节数超 Upload-Length——累计上界)

HEAD /api/v1/uploads/{upload_id}    Bearer JWT; 双当事方
  200 响应头: Upload-Offset: <当前偏移>; Upload-Length: <files.size>
             Upload-Offset-Authority: receiver-reported（SRS :2100 逐字；M1 实为 server-counted，头值照契约定版）
             Tus-Resumable: 1.0.0
  错误: 404 SESSION_NOT_FOUND | 409 SESSION_STATE_CONFLICT
  （SRS :2100 示例中的 Upload-Expires 头契约 §3.7 未定版 → 不返回，Q1 挂起过期机制）

DELETE /api/v1/uploads/{upload_id}  Bearer JWT; 双当事方
  204 响应头: Tus-Resumable: 1.0.0（tus 1.0 全响应口径；body 空）。副作用: files.upload_id 置 NULL
        （Q13：file.state 不动、transferred_bytes 不清——Create 复创时重置）
  错误: 404 SESSION_NOT_FOUND | 409 SESSION_STATE_CONFLICT

GET /downloads/{file_id}            M1 不挂载（Q3）——chi 默认 404
```

### 4.2 diag 组（契约 §3.9 为基座 + 三项扩展：Q5 双语义、Q16 peer_device_id 必填、Q14 need_confirm 保守化——均为契约面变更，§11 A2/A7/A8 登记 REVISION）

```
POST /api/v1/diag/checks       Bearer JWT; IP Check 前置（`cfg.Limiter.Check(ctx, ratelimit.KindIP, clientIP(r), now)`——限值 = ratelimit.IPLimit 既有常量 20/60s，零新常量）+ ip 维全计数 Record（口径与 candidates.go 同：拒绝/400/409/429 均 Record(false)，404 不计，成功 Record(true)——Q11）
  发起（body 无 check_id）: {"profile":"quick"|"standard"|"deep","include_relay_baseline":false,"peer_device_id":"dev_..."}
      （peer_device_id 引用存在性校验 Q16：设备不存在 → 400 fields=["peer_device_id"]）
    → 201 {"check_id":"<uuid-v4>","est_bytes":<int>,"est_seconds":<int>,"need_confirm":<bool>}
      est_bytes = §5 常量函数（include_relay_baseline=true 时 bytes 翻倍、seconds 不变）；
      est_seconds = profile 对应秒（quick/standard=10、deep=30，与 relay 标志无关）；
      need_confirm = Q14。include_relay_baseline 不落表（发起响应瞬时值，客户端自存——无列）
  上报（body 带 check_id）: {"check_id":"<uuid-v4>","nat_type":...,"cgnat":...,"multi_layer_nat":...,
      "udp_outbound":...,"ipv6_present":...,"ipv6_inbound_reachable":...,
      "uplink_mbps":"<十进制串>","downlink_mbps":"<十进制串>",
      "probe_bytes":{"up":<int64>,"down":<int64>,"via_relay":<int64>},
      "path_results":[...],"bottleneck":"uplink|qos_throttle|downlink|disk|none",
      "recommended_path":"lan|ipv4_punch|tcp_punch|ipv6|relay"}
    → 200 {}（行更新）
  校验: check_id UUID 格式（畸形 400 fields=["check_id"]——check_id 列型 UUID，畸形串直查会
       pgx 语法错炸 500）；
       mbps 上界 Q15（解析值 ≤ 999999.99 且小数位 ≤ 2，超界 400 fields=["uplink_mbps"]/["downlink_mbps"]）——
       mbps 以 *string 承接（pathHandler 判例：float→最短十进制串写 NUMERIC，规避浮点精度）；校验归属
       httpapi 包 helper `validateMbps(s string) (normalized string, ok bool)`（ParseFloat 解析 + ≤999999.99
       且小数位 ≤2 判定，Task 3 交付，§9 断言消费）；校验通过后原串写库；probe_bytes 三值任一 < 0 → 400 fields=["probe_bytes"]——负值可冲抵 24h 累计绕配额；
       nat_type 非空 ⇒ ∈ 五值闭集 nat1|nat2|nat3|nat4|unknown（越界 400 fields=["nat_type"]——DDL CHECK 前置校验，空串=不更新）；
       bottleneck/recommended_path 空串 = 不更新该列（保持 NULL），非空才闭集校验（越界 400）——
       部分上报合法——测量结论允许只报子集；path_results 省略/空 = 不更新（保持发起时 '{}'），非空须合法 JSON（400）
  错误: 400 VALIDATION_FAILED | 404 SESSION_NOT_FOUND(check_id 无主) | 429 RATE_LIMITED(IP Check)
       | 429 QUOTA_EXCEEDED(via_relay 超 Q9) | 409 SESSION_STATE_CONFLICT(已 completed 的行再上报)
  completed 统一谓词（Submit 复检与 GET 派生同式）：uplink_mbps IS NOT NULL OR downlink_mbps
  IS NOT NULL OR bottleneck IS NOT NULL OR recommended_path IS NOT NULL → completed
  peer_device_id 必填（link_checks.peer_device_id NOT NULL）；发起请求体校验 profile ∈ 三值闭集

GET /api/v1/diag/checks/{id}   Bearer JWT; 本设备专属（device_id 匹配行）
  200 {"check_id","status":"in_progress"|"completed","recommended_path":<可空>,"bottleneck":<可空>,
       "uplink_mbps":<可空>,"downlink_mbps":<可空>,"est_seconds","probe_bytes":{"up","down","via_relay"}}
  status 派生 = §4.2 completed 统一谓词（四字段任一非 NULL → "completed"，否则 "in_progress"）；
  RecommendedPath/Bottleneck 以 *string 承接（NULL → JSON null，in_progress 态的常态呈现）
  错误: 400 VALIDATION_FAILED(check_id 畸形——同发起校验) | 404 SESSION_NOT_FOUND

GET /api/v1/diag/policy        Bearer JWT
  200 {"default_profile":"quick","relay_baseline_default":false,"relay_quota_bytes":2147483648,
       "cellular_confirm_required":true}
  （relay_baseline_default=false = D17 定版；SRS :2532 diag_relay_baseline_default 配置名对应）
```

### 4.3 health capabilities 扩充

`healthResponse.Capabilities` 骨架期空数组（health.go 注释「随能力上线追加，词表见契约 :90」）→ 本单元一次补全五个已上线值：`["pair","fixed_key","temp_key","tus_fallback","diag"]`（pair/fixed_key/temp_key 为 U-M1-03 已上线未消费词表值，顺手补全；stun/relay 留 U-M1-06）。health_test 断言同步改。

### 4.4 迁移 0004 完整 DDL（link_checks 20 列逐字口径——SRS :1924-1948 列集 + 三项更正）

```sql
-- +goose Up
-- link_checks 链路体检结果（U-M1-05 Task 1；列集逐字 SRS §6.4「链路体检结果」表，
-- 按 plan 裁定做以下更正，其余逐字）：
--   ① id UUID → check_id UUID PRIMARY KEY（Q7 + R-ID 判例①同构：0002 sessions→session_id、
--      0003 files→file_id；0002 已建 sessions.link_check_id UUID 列，TEXT 主键会逼出 ALTER；
--      应用侧 crypto/rand UUIDv4——go.mod 无 google/uuid，不引依赖）；
--   ② device_id/peer_device_id/adopted_by_session 的 UUID REFERENCES devices(id)/sessions(id)
--      → TEXT REFERENCES devices(device_id)/sessions(session_id)（0002 判例⑤同口径：全库 TEXT
--      主键，UUID FK 指 TEXT PK 类型不兼容，goose 迁移直接失败）；
--   ③ profile CHECK 三值 quick|standard|deep（Q8：契约 §3.9 规范源；SRS :1929 注释两值属摘要降级）；
--   ④ sessions.link_check_id 补 FK（0002 建列时本表未建暂不加——U-M1-04 挂起⑭判例）；
--   ⑤ files.upload_id 补索引（PATCH 数据面高频按 upload_id 点查，无索引全表扫）。
CREATE TABLE link_checks (
  check_id               UUID PRIMARY KEY,
  device_id              TEXT NOT NULL REFERENCES devices(device_id),
  peer_device_id         TEXT NOT NULL REFERENCES devices(device_id),
  started_at             TIMESTAMPTZ NOT NULL,
  profile                TEXT NOT NULL CHECK (profile IN ('quick','standard','deep')),
  -- Layer A 本机网络画像（测量列全部可空：发起时未知，上报后落值）
  nat_type               TEXT CHECK (nat_type IN ('nat1','nat2','nat3','nat4','unknown')),
  cgnat                  BOOLEAN,
  multi_layer_nat        BOOLEAN,
  udp_outbound           BOOLEAN,
  ipv6_present           BOOLEAN,
  ipv6_inbound_reachable BOOLEAN,
  -- Layer C 带宽实测
  uplink_mbps            NUMERIC(8,2),
  downlink_mbps          NUMERIC(8,2),
  -- 流量计量（FR-9.11）
  probe_bytes_up         BIGINT NOT NULL DEFAULT 0,
  probe_bytes_down       BIGINT NOT NULL DEFAULT 0,
  probe_bytes_via_relay  BIGINT NOT NULL DEFAULT 0,
  -- 结论
  path_results           JSONB NOT NULL,    -- 发起时 '{}'
  bottleneck             TEXT CHECK (bottleneck IN ('uplink','qos_throttle','downlink','disk','none')),
  recommended_path       TEXT CHECK (recommended_path IN ('lan','ipv4_punch','tcp_punch','ipv6','relay')),
  adopted_by_session     TEXT REFERENCES sessions(session_id)  -- M1 不写（NULL），消费方后续单元
);
-- 前置防御：link_check_id 列 0002 建列后无写入方（C7 消费方后续单元才上线），存量值应恒 NULL；
-- 迁移内显式清一次，杜绝存量脏值炸 FK（B-R3-4）。
UPDATE sessions SET link_check_id = NULL WHERE link_check_id IS NOT NULL;
ALTER TABLE sessions ADD CONSTRAINT fk_sessions_link_check
  FOREIGN KEY (link_check_id) REFERENCES link_checks(check_id) ON DELETE SET NULL;
CREATE INDEX idx_files_upload_id ON files(upload_id);
CREATE INDEX idx_link_checks_device_started ON link_checks(device_id, started_at DESC);
```

> **无 DOWN 节**：本库迁移 forward-only（0001-0003 判例：全部只有 `-- +goose Up`），0004 同构不写 Down。

> 外露面（POST 响应键 / GET 路径参数）= `check_id`（§4.2 契约逐字）；列名 check_id 与外露键同形，零映射。

## §5 常量与命名（唯一出处）

| 常量 | 值 | 出处 |
|---|---|---|
| tus.IDPrefix / NewID | "upl_" + 22 字符 base64url | R-ID-FORM 判例（files.NewID 同构） |
| tus.MaxPatchBytes | 64 * 1024 * 1024（64 MiB） | plan 裁定（Q10 413 面禁滥用；单分片惯例 ≤64 MiB） |
| tus.TusVersion / TusExtension | "1.0.0" / 不实现扩展（无 Tus-Extension 头） | tus 1.0 官方版本号；Q1 M1 面 |
| diag.EstQuickBytes / EstQuickSeconds | 30_000_000 / 10 | SRS §8 成本表（~:2250）参数精确积：10s × 12 Mbps × 2 向 ÷ 8 |
| diag.EstDeepBytes / EstDeepSeconds | 225_000_000 / 30 | 同上：30s × 30 Mbps × 2 向 ÷ 8（SRS "≈110 MB/向"为粗约，取精确积） |
| diag.RelayQuotaBytes | 2_147_483_648 | Q9 裁定（2 GiB = 2^31 精确值） |
| diag.QuotaWindow | 24 * time.Hour | Q9 裁定 |
| diag.DefaultProfile / RelayBaselineDefault / CellularConfirmRequired | "quick" / false / true | D17 + SRS :2532 + 契约 :161 |
| diag profile 枚举 | quick \| standard \| deep | 契约 §3.9 三值（Q8） |
| nat_type 枚举 | nat1 \| nat2 \| nat3 \| nat4 \| unknown | SRS :1931 列注释逐字（§4.2 上报校验 + DDL CHECK 同源） |
| bottleneck 枚举 | uplink \| qos_throttle \| downlink \| disk \| none | SRS :1946 列注释逐字 |
| recommended_path 枚举 | lan \| ipv4_punch \| tcp_punch \| ipv6 \| relay | SRS :1947 列注释逐字 |

## §6 新增/扩展签名（跨包按 U-M1-03 SessionDeps 判例）

```go
// internal/diag/service.go
type Service struct{ DB *store.Pool }
func NewService(db *store.Pool) *Service
func NewCheckID() (string, error)                    // UUIDv4 字符串（crypto/rand 手写，Q7）
type StartInput struct { Profile string; IncludeRelayBaseline bool; PeerDeviceID string }
type StartResult struct { CheckID string; EstBytes int64; EstSeconds int; NeedConfirm bool }
func (s *Service) Start(ctx context.Context, deviceID string, in StartInput, now time.Time) (StartResult, error)
type SubmitInput struct { CheckID string; NATType string /* 空串 = 不更新；非空已过五值闭集校验 */; CGNAT, MultiLayerNAT, UDPOutbound, IPv6Present, IPv6InboundReachable *bool;
    UplinkMbps, DownlinkMbps *string; // pathHandler 判例：十进制串写 NUMERIC（handler 校验格式+上界后原串落库，规避浮点精度）
    ProbeBytesUp, ProbeBytesDown, ProbeBytesViaRelay *int64; // nil = 不更新该列（int64 零值无法表达「不更新」——分段上报二报省略 probe_bytes 时防首报计量被清零）
    PathResults json.RawMessage;     // nil/空 = 不更新该列（保持发起时 '{}'）
    Bottleneck, RecommendedPath string } // 空串 = 不更新该列（保持 NULL）；非空已过 handler 闭集校验
func (s *Service) Submit(ctx context.Context, deviceID string, in SubmitInput, now time.Time) error
//   ErrQuotaExceeded / ErrNotFound / ErrConflict 哨兵（httpapi 映射 429/404/409）
type Snapshot struct { CheckID, Status string; RecommendedPath, Bottleneck *string; // NULL → JSON null（in_progress 态常态）
    UplinkMbps, DownlinkMbps *string; // 同 Submit 口径：NUMERIC 读出十进制串
    EstSeconds int; // 派生值非列：EstBytesFor(row.profile, false) 的 seconds 返回值（表无 est 列、无 relay 标志列）
    ProbeBytesUp, ProbeBytesDown, ProbeBytesViaRelay *int64 }
func (s *Service) Snapshot(ctx context.Context, checkID, deviceID string) (Snapshot, error) // ErrNotFound
type Policy struct { DefaultProfile string; RelayBaselineDefault bool; RelayQuotaBytes int64; CellularConfirmRequired bool }
func DefaultPolicy() Policy                                           // §5 常量纯函数（函数名避让 type Policy，同包重名=编译错）
func EstBytesFor(profile string, includeRelay bool) (int64, int, bool) // bytes, seconds, ok（unknown profile → false）；
    // bytes 随 includeRelay 翻倍，seconds 恒 profile 对应值不翻倍（§4.2 est 裁定）
func needConfirm(profile string) bool   // Q14：profile=="deep" → true（§9 断言矩阵消费）
func statusOf(uplink, downlink *string, bottleneck, recommendedPath string) string
    // completed 统一谓词：任一非空/非 NULL → "completed" 否则 "in_progress"（Submit 复检与 Snapshot 同式）
func quotaExceeded(sum24h, incoming, quota int64) bool // sum24h+incoming > quota（Q9；§9 配额断言注入点）

// internal/obs/metrics_business.go 追加（Task 1；sync.Once 判例同文件）：
func CountChecks(profile string)              // aerofold_diag_checks_total{profile} +1
func CountProbeBytes(up, down, viaRelay *int64) // aerofold_diag_probe_bytes_total{direction} 各非 nil 才 Add（零增量不产生样本）

// internal/tus/service.go
type Service struct{ DB *store.Pool; Files *files.Service } // Files 注入（tus 全程经 files 扩展方法落库——不做跨包 SQL 复制）
func NewService(db *store.Pool, filesSvc *files.Service) *Service
func NewID() (string, error)                                          // upl_ + 22 字符（R-ID-FORM）
func (s *Service) Create(ctx context.Context, deviceID, sessionID, fileID string, uploadLength int64, now time.Time) (string, error)
    // → uploadID；ErrNotFound/ErrConflict 哨兵（404/409）
func (s *Service) Patch(ctx context.Context, deviceID, uploadID string, reqOffset int64, body io.Reader, now time.Time) (int64, error)
    // → 新偏移；ErrNotFound/ErrOffsetMismatch/ErrConflict/ErrTooLarge
func (s *Service) Head(ctx context.Context, deviceID, uploadID string) (offset, length int64, err error) // ErrNotFound/ErrConflict
func (s *Service) Delete(ctx context.Context, deviceID, uploadID string, now time.Time) error            // ErrNotFound/ErrConflict

// internal/files/service.go 扩展（tus 依赖）
type FileRow struct { FileID, SessionID, SenderDeviceID, ReceiverDeviceID string; Size int64; State string; UploadID *string; TransferredBytes int64 }
    // Sender/ReceiverDeviceID 供 sender 专属校验（Create/Patch）与当事方复核（Head/Delete）——JOIN sessions 本就取到
func (s *Service) ByIDForParty(ctx context.Context, fileID, deviceID string) (FileRow, error)
    // JOIN sessions 校验 deviceID ∈ {sender,receiver}；ErrNotFound
func (s *Service) ByUploadID(ctx context.Context, uploadID string) (FileRow, error) // ErrNotFound
func (s *Service) SetUploadID(ctx context.Context, fileID string, uploadID *string) error  // NULL = 清绑（Delete）
func (s *Service) SetUploadIDAndReset(ctx context.Context, fileID string, uploadID string) error
    // Create 专用：upload_id=$2 + transferred_bytes=0 同 UPDATE（Q13 复创语义——201 Upload-Offset:0 与库内一致）；
    // WHERE upload_id IS NULL 守卫并发双 Create，0 行受影响 → ErrConflict（R8 缓解落点）
func (s *Service) AdvanceOffset(ctx context.Context, fileID string, newOffset int64) error
    // transferred_bytes=$2 + state='pending'→'transferring' 同条件 UPDATE（Q13 触发点；WHERE file_id=$1
    // AND upload_id IS NOT NULL——upload 已 DELETE 的迟到 PATCH 静默失效）
```

## §7 时序与数据写入（Task 2/3 实现契约；响应头一律按 §4.1 逐字，时序不重复列头——B13 兜底）

**Create**：JWT → 解码请求体+Upload-Length 头校验 → files.ByIDForParty(fileID, deviceID)（404 面）→ **sender 专属比对：file.SenderDeviceID != deviceID → 404**（receiver 不可创建——不泄露资源存在性）→ 校验 file.SessionID == body.session_id（不一致 400）→ 校验 uploadLength == file.Size（不一致 409）→ session 状态读 + 门（state==transferring，否则 409）→ **file.state 门（∈ {pending, transferring}，否则 409——多文件会话中已 completed/verifying 的文件禁止复创，防终态文件计量被清零）** → file.UploadID != nil → 409 → tus.NewID() → files.SetUploadIDAndReset(fileID, id)（upload_id 回填 **+ transferred_bytes=0 同 UPDATE**——Q13 复创语义；签名 string 非指针，0 行受影响 → ErrConflict）→ 201（Location + Upload-Offset: 0 + Tus-Resumable）。
**Patch**：JWT → 头校验（Upload-Offset ≥0、Content-Type 前缀 `application/offset+octet-stream` 比对）→ files.ByUploadID（404 面）→ **sender 专属比对：file.SenderDeviceID != deviceID → 404** → 状态门（transferring|paused）→ reqOffset != file.TransferredBytes → 409 UPLOAD_OFFSET_MISMATCH → io.Copy(io.Discard, io.LimitReader(body, MaxPatchBytes+1)) 计数 n（Service 层不触 http.ResponseWriter；w 由 handler 持有）；n > MaxPatchBytes → 413；**old+n > file.Size → 413**（累计上界——Upload-Length 已锁 size，超传即脏计量）→ files.AdvanceOffset(fileID, old+n) → 204（头按 §4.1）。
**Head**：JWT → ByUploadID → 当事方复核（file 行经 ByUploadID 后比对 session 当事方：deviceID ∈ {sender,receiver}，否则 404）→ 状态门（transferring|paused，Q10）→ 200 **四头**（§4.1 逐字：Upload-Offset/Upload-Length/Upload-Offset-Authority/Tus-Resumable）。
**Delete**：JWT → ByUploadID → 当事方复核（同 Head）→ 状态门（transferring|paused，Q10）→ SetUploadID(fileID, nil) → 204（Tus-Resumable 头）。
**diag Start**：JWT → **IP Check 前置（拒绝 → Record(false) + 429 RATE_LIMITED；对齐 candidates.go：Check 先于 decode）** → 解码 → profile 闭集 + peer_device_id 非空（400）→ peer 存在性（SELECT devices，不存在 400——Q16）→ EstBytesFor → NewCheckID → INSERT link_checks（check_id/device_id/peer_device_id/started_at=now/profile 五列，path_results='{}'）→ obs CountChecks(profile) → **Record(true)** → 201。
**diag Submit**：JWT → **IP Check 前置（拒绝 → Record(false) + 429 RATE_LIMITED——双语义分支共用，与 Start 同位）** → 解码（check_id 必填）→ check_id UUID 格式校验（畸形 400——列型 UUID，畸形串直查 pgx 语法错 500）→ 行归属校验（check_id+device_id，404 面）→ completed 统一谓词复检（statusOf——已 completed → 409）→ 校验归一（mbps 格式+Q15 上界、probe_bytes 非负、闭集、path_results 合法 JSON——§4.2 校验行）→ 配额判定（quotaExceeded(SUM 24h, via_relay, quota) → **429 QUOTA_EXCEEDED 不落表 + Record(false)**；ProbeBytesViaRelay 为 nil 时 incoming 按 0 计）→ UPDATE 测量列（nil/空串字段不更新）→ obs CountProbeBytes（三 direction 各自仅非 nil 才 Add——零增量不产生样本）→ Record(true) → 200。**Record 口径 = ip 维全计数（candidates.go 判例逐字）：Check 拒绝 Record(false)、400/409 Record(false)、404 不计、成功 Record(true)**。
**diag Snapshot/Policy**：JWT → 只读查询 → 200。不限流（Q11）。

## §8 Task 分解（coding-forge 任务环）

- **Task 1（新增×迁移 0004 + internal/diag 包 + obs 扩充）**：0004 迁移按 §4.4 DDL 逐字落盘（更正注释已内嵌）+ diag Service 全方法（§6，含纯函数 needConfirm/statusOf/quotaExceeded/EstBytesFor + UUIDv4 手写）+ obs 两 CounterVec（aerofold_diag_checks_total{profile} / aerofold_diag_probe_bytes_total{direction}，metrics_business.go 同文件追加 sync.Once 模式；CountChecks/CountProbeBytes 导出函数——§7 Start/Submit 消费）+ 单测（TDD：迁移集成测试 INSERT 最小行 + est/needConfirm/statusOf/quotaExceeded 纯函数矩阵 + UUIDv4 位断言）。
  画像: 性质=新增; 难度=集成; 领域词=[migration, postgres, prometheus]
- **Task 2（新增×internal/tus 包 + files 包扩展）**：tus Service 四方法（§6/§7）+ files 六扩展（ByIDForParty/ByUploadID/SetUploadID/SetUploadIDAndReset/AdvanceOffset——五方法 + FileRow 结构扩展）+ 单测（偏移对账矩阵/状态门矩阵/LimitReader 边界两格：恰 64 MiB 合法、+1 拒/累计超 size 413/触发点幂等/复创重置）。
  画像: 性质=新增; 难度=集成; 领域词=[tus, postgres, files]
- **Task 3（集成×httpapi 七端点 + 装配 + health）**：tus 组四端点四 handler 挂载（Create/Patch/Head/Delete——downloads 留注释挂载位）+ diag 组三端点 + router Config 扩 Diag/Tus 字段（nil 容忍判例）+ main.go 装配（NewService 双参注入）+ health capabilities 五值 + **router.go 头注释挂载位更正（`/api/v1/tus` → `/api/v1/uploads`，Q2 裁定对齐）** + **docs/TODO.md 补 Idempotency-Key 三端点统补行（§11 A5 认领落盘）** + 集成测试（真实 DB：全端点信封/错误码/鉴权 401/当事方 404/状态门 409/配额 429/IP Check 429 实库断言）。
  画像: 性质=新增; 难度=集成; 领域词=[http, chi, integration-test]
- **Task 4（操作×编排者亲自）**：push + CI workflow_dispatch 分诊 → ECS 部署（archive HEAD → compose up --build --wait）→ 实录链 u05-chain.sh（**前置：直 SQL 置目标会话 state=transferring（Create 硬门）**；curl：tus Create→Patch×N→Head→对账负例→DELETE→复创（重置验证）→复 Patch；diag 发起→上报→查询（in_progress/completed 两态）→policy→配额 429 实测——配额造数 = 直插大 via_relay 行推近限额）→ 门证据 .campaign/evidence/m1/u05-tus-diag.md（程序化脱敏 LEAKS:0）→ K21 result → collect/gate。

## §9 测试与验证期望（全 Task 通则）

- Go 1.27.1（PATH 需 export PATH="/c/Program Files/Go/bin:$PATH"）；`go build ./... && go vet ./... && go test ./... -race -count=1`（集成测试需 DATABASE_URL，compose test 栈或本地 PG）。
- 纯函数期望值算到个位数：EstBytesFor("quick",false)=30_000_000/10s、("quick",true)=60_000_000/**10s**、("deep",false)=225_000_000/30s、("deep",true)=450_000_000/**30s**（bytes 翻倍、seconds 恒定——§4.2）、("standard",false)=30_000_000/10s（Q8 Ruling：standard 沿用 quick 参数）；needConfirm("quick")=false、("standard")=false、("deep")=true（Q14）；quotaExceeded(60,39,100)=false（99≤100 落表）、quotaExceeded(60,41,100)=true（101>100 拒）、quotaExceeded(60,40,100)=false（恰 100 边界不拒——谓词严格大于）；statusOf(nil, strPtr("3.5"), "uplink", "") = "completed"（四字段任一非空——统一谓词；strPtr = 测试内取址助手 `func strPtr(s string) *string { return &s }`）；statusOf(strPtr("0"), nil, "", "") = "completed"；statusOf(nil, nil, "", "") = "in_progress"；mbps 边界（Q15，*string 口径）："0" 落表、"999999.99" 落表、"1000000" 拒 400、"999999.995" 拒 400（超列精度——舍入溢出缺口）、"abc" 拒 400（格式）。
- 状态门矩阵逐格断言（13 态 × 四 tus 操作的期望码）。**矩阵全表内嵌**（13 态枚举逐字 state.go：pending/accepted/rejected/expired/connecting/transferring/relay_verifying/awaiting_consent/paused/verifying/completed/failed/abandoned）：
  | state | Create | Patch | Head | Delete |
  |---|---|---|---|---|
  | pending | 409 | 409 | 409 | 409 |
  | accepted | 409 | 409 | 409 | 409 |
  | rejected | 409 | 409 | 409 | 409 |
  | expired | 409 | 409 | 409 | 409 |
  | connecting | 409 | 409 | 409 | 409 |
  | transferring | 201 | 204 | 200 | 204 |
  | relay_verifying | 409 | 409 | 409 | 409 |
  | awaiting_consent | 409 | 409 | 409 | 409 |
  | paused | 409 | 204 | 200 | 204 |
  | verifying | 409 | 409 | 409 | 409 |
  | completed | 409 | 409 | 409 | 409 |
  | failed | 409 | 409 | 409 | 409 |
  | abandoned | 409 | 409 | 409 | 409 |
  （推导规则一行：Create 仅 transferring；Patch/Head/Delete 仅 transferring+paused——Q10 全量展开，52 格无一例外；失败面统一 409 SESSION_STATE_CONFLICT。当事人 404 面另断言：sender/receiver/无关三方 × 四操作。）**seed 策略**：13 态造数走直 SQL UPDATE sessions.state（状态机边不约束直写——测试是状态的搬运工不是边巡演）；前置数据链 = 设备（devices.register 流程或直插）→ JWT（测试内 Signer 直签，判例 sessions_integration_test）→ 会话 + files 行（直插 / POST /pair）。
- HEAD 响应断言走 http.Header 直读（Go 对 HEAD 剥 body 不剥头）。
- UUIDv4 位断言：36 字符带连字符形态，0 基 `s[14]=='4'`（version）、`s[19] ∈ "89ab"`（variant）——13/17 是去横线口径的陷阱位，勿用。
- 400 信封形状判例 = httpapi/errors.go writeError（`{"error":code,"message":...,"details":{"fields":[...]}}` 既有形态，零新形状）；401/403 由 auth.Middleware 判例承载。
- tus Service 内 session 状态读取 = session.Service.Get 的只读 SELECT 形态（state 列单查；去当事方谓词——当事方已由 files JOIN 校验），tus.Service 经 store.Pool 直跑，不引 session.Service 依赖（files.Service 模式）。

## §10 风险表（终审评估输入）

| # | 风险 | 缓解 |
|---|---|---|
| R1 | link_checks 20 列 NULL 口径写错（测量列可空 vs 元数据列 NOT NULL） | §4.4 完整 DDL 逐列内嵌（可空列：nat_type/五布尔/两 mbps/bottleneck/recommended_path/adopted_by_session；NOT NULL：check_id/两 device_id/started_at/profile/三 probe_bytes/path_results）；迁移集成测试 INSERT 最小行——**先 seed devices 两行（本设备 + peer）再 INSERT，NOT NULL FK 才不撞** |
| R2 | HEAD handler 误用 writeJSON（写 body）| Task 3 专用 writeHeadHeaders 直设头 + 200 |
| R3 | io.LimitReader 与 io.Copy 计数边界（恰好 64 MiB 合法 vs +1 拒） | §9/Task 2 单测两格 |
| R4 | UUIDv4 手写格式错（version/variant 位） | §9 位断言：36 字符形态 0 基 s[14]=='4'、s[19] ∈ "89ab" |
| R5 | 契约-SRS 漂移（profile 三值/Upload-Expires/创建行缺失） | §3 裁定逐条留痕；REVISION v1.4 提案 §11 |
| R6 | health_test 既有断言空数组破裂 | Task 3 同 commit 改断言（显式增量） |
| R7 | 集成测试 401 面：auth.Middleware 全组挂载遗漏某路由 | 集成测试无 token 直打七端点全 401 矩阵 |
| R8 | 并发面：同 file 并发 Create（双 INSERT 后者覆盖前者 id）/并发 Patch（丢更新）/并发 Submit（配额越限） | M1 信令面爆炸半径小（无数据面）；SetUploadIDAndReset/AdvanceOffset 走条件 UPDATE（WHERE upload_id IS NULL / WHERE upload_id IS NOT NULL），竞态窗口收窄到毫秒级；配额竞态与 Create 覆盖竞态登记挂起——触发：M2 客户端并发上传联调或 REVISION |

## §11 REVISION v1.4 提案（本单元新增；M1 收口物理回写）

- A1 契约 §3.7 补 `POST /uploads` 创建行（Q2 裁定回写）。
- A2 契约 §3.9 POST /diag/checks 标注双语义（发起/结果上报，Q5）。
- A3 SRS link_checks.profile 注释两值 → 三值（Q8，契约权威）。
- A4 SRS :2100 HEAD 示例删 Upload-Expires（M1 不实现过期机制，挂起）。
- A5 known-issues/TODO 消费留痕：KI-012 触发条件复核（tus 为 UPDATE 单行非 INSERT 批，条件未命中，保持 open——Ruling 留痕）；Idempotency-Key 三端点统补入 docs/TODO.md（前序 pair/candidates 亦未实现，单独补 diag 是伪一致性——Task 3 落盘）。
- A6 契约 §3.9 GET /diag/policy 响应补 `relay_baseline_default` 键（本单元 policy 响应四键含它——D17 定版的载体；契约 :161 原三键缺此键，属 G1 同类机械收编）。
- A7 契约 §3.9 POST /diag/checks 请求补 `peer_device_id` 必填字段（契约 :159 原二键无它——link_checks.peer_device_id NOT NULL FK 逼出，体检是对端双端行为必须有 peer 语境，Q16）。
- A8 契约 §3.9 need_confirm 判定保守化：契约 :159「深度档且蜂窝网络」→ 本单元「deep 恒 true」（服务端不可知客户端网络类型，保守多确认不少确认；客户端按本地网络自判是否弹窗——Q14 Ruling）。

## §12 双声部收编留痕（v1 → v2）与技能消费裁定

**ritual 三轮 + 闸口**（审计全文 = .caliber/review-logs/2026-09-22-u-m1-05-tus-diag-plan.md）：轮 1 五视角+双声部 40 发现（5×P1：Policy 重名编译错/link_checks DDL 缺失与 FK 类型炸迁移/FileRow 缺 sender 断链/Snapshot 可空列扫描 500/DELETE 复创 offset 矛盾）；轮 2 修复验尸+恶意字面执行者 17 发现（0×P1，Record 口径与判例相反/IP Check 错位/nat_type 校验缺/probe_bytes int64 清零洞）；轮 3 换脑子 9 发现（§4.2 mbps 旧口径回填遗漏 P1 + seed/迁移防御补强）；工序 3.5 闸口 fresh 全局复审 4×P2（行号锚点×2 + 契约面变更未登记 REVISION×2）→ 复验 PASS。三轮趋势 40→17→9 无结构性新发现。全部裁定 Mechanical/Taste 级，无 User Challenge。

**技能消费裁定**（工序 4 彩排 Phase 2 建议表逐条裁定，2026-09-22）：

| 任务 | 建议 | 裁定 | 理由 |
|---|---|---|---|
| Task 1-3 | tdd（红绿/seam/反模式） | 弃用（引擎内置承担） | coding-forge 过程骨架自带 TDD 直改纪律；plan §9 期望值矩阵即「独立期望来源」，任务画像领域词命中由判例文件注入承载 |
| Task 1 | database-migrations / postgres-patterns | 弃用 | §4.4 DDL 全文已内嵌定稿（含 Down 判例/索引/防御 UPDATE），无迁移设计决策留给执行者 |
| Task 1-3 | golang-patterns / go-test | 弃用 | 仓库 12 个 internal 包即活判例（brief 注入判例路径）；§9 已钉表驱动/race 命令 |
| Task 3 | error-handling / api-design / security-review | 弃用 | writeError/auth.Middleware/校验矩阵全部 plan 内嵌逐字 + 判例文件 |
| Task 1-3 | go-review | 弃用 | 审查槽 = coding-forge 审查门（caliber:code-reviewer），引擎职责不外购 |
| Task 4 | code-review / verification-before-completion / systematic-debugging | 弃用 | Task 4 = 编排者亲自（非 dispatch），台账纪律 + K21 契约直接承载 |

**预绑定结论：无外部 skill 预绑定**（沿 U-M1-03/04 先例：组合行命中=plan；coding-forge 过程骨架 + plan 内嵌契约 + 判例文件路径注入已足）。路由表 4 条 visible:true 与 9 条 visible:false 组件经彩排 agent 实质评估后全部不采用——非关键词未命中，而是能力面被 plan 内嵌契约与引擎内置覆盖。

## §13 终审登记

（终审后回填）

---

**plan 总结行**（2026-09-22 定稿 v2）：发现总数 = 三轮 66 + 闸口 4（分类分布：Mechanical 63 / Taste 6 / 逻辑缺口 1——User Challenge 0）；收敛轮次 = 3；闸口 = 1 次 FINDINGS 修复后复验 PASS；技能消费裁定 = 12 条建议全部弃用（理由见 §12）；未决项 = NO UNRESOLVED。审计文件 = .caliber/review-logs/2026-09-22-u-m1-05-tus-diag-plan.md。
