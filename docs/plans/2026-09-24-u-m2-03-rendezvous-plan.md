# U-M2-03 会合面 plan：candidates WS 入站半程 + 中继票 minter 集成 + STUN 观测端点

> 引擎：coding-forge（代码主导+git）。分支：`2026-09-24-u-m2-03-rendezvous`（自 main fe5b651 起）。
> 选材（工序 1）：.caliber/routing.yaml（api-design 回归；TDD/golang-patterns/golang-testing/contract-first/error-handling/deployment-patterns/security-review）。
> 台账：.caliber/exec/2026-09-24-u-m2-03-rendezvous/progress.md。v2 = R1 双声部（A20+B14，去重 27 项）全落修。

## §0 对齐快照

**目标重推**：两设备经服务器会合——①candidates 补 WS 入站半程（SRS §6.6「双向经 C 转发」，M1 只有 REST 上报→WS 推送）；②server 成为中继票唯一 minter（wire-contract-relay.md C.10 SessionOffer；accept 即推角色裁剪载荷，GET 兜底重铸）；③服务端 UDP 观测端点（手写 STUN Binding 子集、3478/3479 双端口 mapping 维）。验收王牌 = 信令会合→拿真票→复用 U-M2-02 conformance 打通 m2relay /pair 数据面。

**道层条款**：价值序 = 会合正确性 > 可观测性 > 时延。不可妥协 = G2 零新增 Go 依赖；G4 票/凭据不入日志指标 git；候选 ≤24；信令鉴权不弱化（首帧 ed25519 签名）；候选 store 单实例不扩散（挂起⑨）；D8 服务端真值；未知入站类型忽略不断链（ws.go §0 既有契约）。失败的形状 = 候选丢失不可归因 / 票面旁路（未 accepted 拿票、一方持双票烧 max_attach）/ UDP 面被滥用为放大器。

**开放决策点+方案选定记录**（详证 .caliber/exec/2026-09-24-u-m2-03-rendezvous/stage1-alignment.md；两处裁定后经 R1 修订，变更注记见该文件尾）：双轨收敛采「信令面内生」A 方案；**角色裁剪**载荷（每方只拿本角色票）冻结；**sid=HMAC(key,"sid:"+session_id) 派生** + mint 时 slog.Info 一行 session_id↔sid 映射（D8 归因，sid=%.8s 口径）；事件名 `connect.session_offer` 冻结于 wire-contract C.12（**不改 SRS**——修订归 spec 域另行收编，此处修订 stage1 原「SRS §6.6 补行」裁定）；公网地址**唯一来源 = env AEROFOLD_PUBLIC_ORIGIN**（R1 裁定废除 Host 头兜底：现实入口 :8080 明文直发，Host 头必产坏值）；UDP filtering 维单 IP 出清（U-M2-04 只吃 mapping 维 lite 口径，声明落 wire-contract C.12）；票 TTL 3600s、Verify 只在 attach 时点（T6 复核行钉死）。

**挂起项**：双公网 IP（filtering 维，触发器=U-M2-04 双端口不够定案）；Rust 信令客户端+向量双吃（触发器=U-M2-05）；key 轮换不扰在飞（触发器=ops 需求，届时 sid 改随机+PG 列）。

**前提清单**：ECS 安全组放行 3478/3479/udp 为用户侧动作（未放行则 ECS 公网 UDP 实测降级为宿主机本地验证+注明）；客户端入口现状 = `http://203-0-113-10:8080`（compose 直发）——本单元不加公网暴露面；公网 TLS 面 = `wss://203-0-113-10.sslip.io/m2relay/pair`（U-M2-02 实证）。

## §0.5 编号速查与实施顺序

T0（侦察+契约冻结+向量）→ T1（relayoffer 包）→ T2（accept 集成+REST 兜底端点）→ T3（WS 入站路由）→ T4（stunobs 包）→ T5（装配+验收仪器）→ T6（ECS 部署+全链验收）→ T7（gate 证据+收尾）。依赖：T2←T0/T1；T3←T0；T4←T0；T5←T1/T2/T3/T4；T6←T5；T7←T6。T1/T3/T4 相互独立可并行。

## §1 Global Constraints

- **G1 既有语义零回归**：ws.go 未知入站类型忽略不断链、`device.online` 语义、REST candidates 行为、sessions 状态机迁移、healthz/metrics、/api/v1 既有端点鉴权——回归断言钉住（T3/T5/T6）。
- **G2 零新增 Go 依赖**：STUN 编解码、令牌桶、票派生全标准库+既有 golang-jwt/relayticket；**验证锚 = `git diff --stat main -- server/go.mod server/go.sum` 为空**（V8）。
- **G3 会话授权边界**：offer 只发当事双方（sender=host、receiver=guest，单点常量 `relayoffer.RoleMapping`）；**非当事方一律 404（复用既有 `partyOr404`「不泄露存在性」口径，candidates.go:132/sessions.go:161-174 先例）；终态或未 accepted → 409（当事方可见）**。
- **G4 观测与凭据纪律**：票只经 TLS/信封传输、不落日志/指标/git；日志 sid 一律 `%.8s`；mint 映射日志行只含 session_id 与 sid（无票值）；证据文件入 git 前票值脱敏（前 8 字符+…）。
- **G5 候选语义不变**：24 上限、type+ip+port 去重、AC-26 幽灵过滤、ipv6_enabled 剔除——REST 与 WS 双通道共享同一核心函数 `reportCandidates`，语义单源。
- **G6 入站健壮性**：WS 入站坏帧（解析失败/校验失败/状态门槛拒绝）**不断链**——warn + Prometheus counter 静默继续读；每连接入站限流（手写令牌桶默认 20 msg/s）超限同静默计数。
- **G7** `go test -race ./...` 全绿门槛。
- **G8** 每任务恰一 commit、显式路径暂存。
- **G9 env 可调**：`AEROFOLD_WS_INBOUND_RATE`(20)、`AEROFOLD_STUN_RATE`(10)、`AEROFOLD_STUN_BURST`(30)、`AEROFOLD_STUN_PORTS`("3478,3479")、`AEROFOLD_RELAY_TICKET_TTL_S`(3600)、`AEROFOLD_PUBLIC_ORIGIN`（六项，逐处引用以此为准）。

## §2 Review Focus

1. WS 入站坏帧/恶意大 payload 不断链（读限 1MiB 既有 ws.go:64 + G6；钉 T3 集成用例）。
2. 角色映射颠倒（host=sender 冻结点单处 relayoffer.RoleMapping；钉 T1 专测）。
3. HMAC 派生 sid 与 relayticket 形态吻合（32 小写 hex + Verify 环回；钉 T1）。
4. UDP 防放大（只回源、per-IP 限流、非 Binding 静默丢；钉 T4/T6）。
5. relay-offer 端点授权（auth.Middleware + partyOr404 + 409；钉 T2）。

## §3 契约矩阵

### 3.1 端点表（新增 1；其余沿用）

| 端点 | 方法 | 鉴权 | 语义 |
|---|---|---|---|
| `/api/v1/sessions/{id}/relay-offer` | GET | auth.Middleware（设备 JWT） | 当事方 → 200 `OfferPayload`（本角色，3.3），**状态集合：accepted 及其后全部非终态（connecting/transferring/relay_verifying/awaiting_consent/paused/verifying——session/state.go 13 态中除 pending 与 Terminal 外全部）**；**非当事方 404（复用 partyOr404 口径）**；pending 态或任一终态 → 409；key 未配 → 503 文本 `ticket key not configured`（同 m2relay） |

### 3.2 WS 信封消息注册表（入站新增 1）

入站（client→server）：`{"type":"connect.candidates","payload":{"session_id":"<uuid>","candidates":[...],"ipv6_enabled":true}}`——**WS 专用外层结构 `wsCandidatesRequest`（新增定义：SessionID string `json:"session_id"` + 内嵌既有 `candidatesReportRequest` 字段 Candidates/IPv6Enabled）**；注意既有 REST body `candidatesReportRequest`（candidates.go:43-46）**不含 session_id**（REST 会话 id 来自 URL param），两形态并存：REST body 不变，核心函数签名统一为 `reportCandidates(ctx context.Context, deps, deviceID, sessionID string, req candidatesReportRequest) (reportResult, error)`，其中 **`type reportResult struct{ Kept int }`；错误为 typed error 携带 `kind`∈shape|state_gate|state_conflict|notfound|internal**（state 细分 gate/conflict 以还原既有两种 409 message 体：candidates.go:142 vs :185——REST 壳层按 kind 还原原码与 message，语义逐字不变）。`device.online` 保留内联语义；未注册 type → 既有「忽略不断链」。出站新增：`connect.session_offer`（3.3）。

### 3.3 SessionOffer（出站事件 + REST 响应同形；向量 `wire/vectors/session_offer.json` 金样）

```json
{"session_id":"<uuid>","sid":"<32hex>","role":"host|guest","ticket":"<JWT>",
 "relay_urls":["wss://<host>/m2relay/pair"],"stun_servers":["<host>:3478","<host>:3479"],
 "expires_at":"<RFC3339>","rate_hint":0}
```
- `sid = hex(HMAC-SHA256(key, "sid:"+session_id) 前 16 字节)`（32 小写 hex）；`fp = hex(HMAC(key,"fp:"+session_id) 前 16 字节)`（只入票）。
- **Claims 填值钉死**：`V=relayticket.Version`、`MaxAttach=16`、`jti`=每票独立随机 16hex、`fp` 如上（沿 cmd/m2relay-ticket 先例 main.go:28,66-74；**MaxAttach 漏填 0 会在 m2relay attach 侧 4005——T1 环回断言防**）。
- `relay_urls`/`stun_servers` **唯一来源 = `AEROFOLD_PUBLIC_ORIGIN`**（构造期注入 Service；未配置 → 两数组为空，契约注明客户端回退已知配置）；**无 Host 头兜底**（R1 裁定废除）。
- `rate_hint` 恒 0（U-M2-06 填充）。**角色裁剪**：载荷只含本角色 role/ticket（host=sender、guest=receiver，`relayoffer.RoleMapping` 单点）。
- C.10 [MODIFIED]：minter 产出物=票对；投递载荷=单角色裁剪（最小授权）。

### 3.4 relayoffer 包接口（`server/internal/relayoffer`）

- `type URLs struct{ RelayBase string; STUNServers []string }`（main 构造期由 `AEROFOLD_PUBLIC_ORIGIN` 预组装——**变换规则钉死（litmus C5）：origin 形如 `https://host` → RelayBase = origin 中 scheme `https`→`wss` 替换后 + `/m2relay/pair`；STUNServers = [URL.Host+":"+p for p in STUN_PORTS]；origin 非 http(s) 开头 → 视为裸 host，RelayBase=`wss://<host>/m2relay/pair`**；未配置 → 零值 URLs 空数组）。
- `type Service struct{ Key []byte; TTL time.Duration; URLs URLs; Now func() time.Time }`；`Configured() bool`（Key 非空）；**Now nil → time.Now（构造处兜底，stunobs RateLimiter 同判例）**。
- `(s) Pair(sessionID string) (sid, hostTicket, guestTicket string, expiresAt time.Time, err error)`——HMAC 派生 sid/fp + relayticket.Mint×2（3.3 Claims 填值；无状态重铸=同 sid 新 jti/exp）；**副作用：`slog.Info("relay offer minted","session_id",sessionID,"sid",fmt.Sprintf("%.8s",sid))` 映射行（D8 归因；无票值）**；key 空 → ErrNotConfigured。
- `(s) Payload(sessionID, role string) (OfferPayload, error)`——role ∉{host,guest} → ErrBadRole。
- 常量 `RoleMapping = map[string]string{"sender":"host","receiver":"guest"}`（单点）。
- 错误 sentinel：`ErrNotConfigured`、`ErrBadRole`。

### 3.5 STUN Binding 子集（`server/internal/stunobs`；向量 `wire/vectors/stun_binding.json`）

- `type Handler func(packet []byte, srcIP net.IP, srcPort int) (resp []byte, ok bool)`。
- 编解码纯函数：`IsBindingRequest(b []byte) bool`（≥20B、类型 0x0001、cookie 0x2112A442）；`MappedAddress(srcIP net.IP, srcPort int, txnID [12]byte) []byte`（Response 0x0101 + XOR-MAPPED-ADDRESS 0x0020，端口异或 cookie 高 16 位、IPv4 异或 cookie）。
- `ProcessRequest(b []byte, srcIP, srcPort) (resp []byte, ok bool)`——非 Binding/畸形静默丢（ok=false）。
- `RateLimiter`：per-源 IP 令牌桶，`NewRateLimiter(rate, burst int, now func() time.Time)`（now nil→time.Now——fake clock 注入点），`Allow(ip) bool`。
- `Serve(conn net.PacketConn, h Handler, limiter *RateLimiter, stop <-chan struct{})`——读循环+限流+ProcessRequest+只回源写；计数分流：respond/drop（非 Binding 或限流）/malformed 在此接线 `stun_requests_total`。
- 向量 schema：`{"name","request_hex","src_ip","src_port","expect":"respond|drop","response_hex"}`，**文件内 ≥6 条**（正常 bind×2[异 txn/异 src]、短包 drop、坏 cookie drop、非 Binding 类型 drop、截断属性 drop；限流用例不进向量文件、在单测内）。

### 3.6 限流/参数（G9 六项，逐处引用此名单）

`AEROFOLD_WS_INBOUND_RATE`(20，**桶容量=速率=20：连发第 21 条触发 slow**)、`AEROFOLD_STUN_RATE`(10)、`AEROFOLD_STUN_BURST`(30)、`AEROFOLD_STUN_PORTS`("3478,3479")、`AEROFOLD_RELAY_TICKET_TTL_S`(3600)、`AEROFOLD_PUBLIC_ORIGIN`。

### 3.7 env 总表（compose server 服务增透传）

`M2RELAY_TICKET_KEY`（空=relay-offer 503 + accept 推送跳过 + warn 一次，主面不受损；与 m2relay 同名同值 .env 同源）、§3.6 六项。compose `ports` 增 `"3478:3478/udp"`、`"3479:3479/udp"`。

### 3.8 指标

`ws_inbound_total{type,result}`（ok|bad|slow；**type label：已注册类型记注册名，未注册记字面 `unknown`（不取原始字符串——防 label 基数爆炸，litmus C8）**）、`stun_requests_total{result}`（respond|drop|malformed——limited 计入 drop）、`relay_offers_total{result}`（minted|not_configured）。

### 3.9 既有接口复用点（不重写）

`relayticket.Mint/Verify`；`candidates.Store`（Add 去重/24/Peer/过滤）；`auth.Middleware`；`ws.Hub.Send(deviceID, type, payload)`（hub.go:73）；`ws.MaxMessageBytes=1MiB`（ws.go:64 已设）；`partyOr404`（candidates.go:132、sessions.go:161-174）；`acceptSessionHandler` 成功路径（sessions.go:196 起，推送插入点=pair.accepted 发出后）；`sessionDeps`（sessions.go:43-58，**增 RelayOffer 字段，nil 不挂 relay-offer 路由与 accept 推送**）。

## §4 任务块

### T0 侦察 + 契约冻结 + 向量
画像: 性质=文档; 难度=判断; 领域词=[契约冻结, wire-contract, 向量, 侦察]
步骤：①摘录入口事实：compose :25-26（8080 直发）+ wsprobe 实录 URL 形态（.campaign/evidence/m1/u03/u04 证据）入 T6 引用；②`docs/architecture/wire-contract-relay.md`：C.10 增 [MODIFIED 2026-09-24] 注记（角色裁剪/HMAC sid/mint 映射日志/废除 Host 兜底）+ 追加 **C.12「信令面消息注册表与 STUN 观测口径」**节（3.2 入站注册表+外层结构、`connect.session_offer` 出站、3.3 载荷逐字、RoleMapping 冻结、**STUN 双端口 mapping 维 + filtering 维出清声明**）——原地追加不改旧行；③写 `wire/vectors/session_offer.json`（3.3 金样，ticket 字段 `<jwt-sample>` 占位+note 声明）与 `wire/vectors/stun_binding.json`（**≥6 条**：正常 bind×2[异 txn/异 src]、短包 drop、坏 cookie drop、非 Binding drop、截断属性 drop；3.5 schema，hex 用 Python `struct` 手工编码逐条复核）。
验证期望：`grep -c 'MODIFIED 2026-09-24' docs/architecture/wire-contract-relay.md` **≥5（基线 4**，R1 实测——恒真守卫）且 `grep -c 'C.12' docs/architecture/wire-contract-relay.md` ≥1；`grep -c 'connect.session_offer' docs/architecture/wire-contract-relay.md` ≥2；`grep -c 'filtering' docs/architecture/wire-contract-relay.md` ≥1；`python -c "import json; json.load(open('wire/vectors/session_offer.json')); json.load(open('wire/vectors/stun_binding.json')); print('OK')"` → OK（litmus C4 可执行化）且 stun 向量数 ≥6（python 计数）。
Interfaces: Produces C.12（T2/T3/T5 消费）+ 两向量（T1/T4）。

### T1 relayoffer 包
画像: 性质=新增; 难度=集成; 领域词=[go, hmac, jwt, 幂等, 会话授权]
步骤：按 3.4 建 `server/internal/relayoffer`（service.go）。TDD 先红后绿。表驱动 ≥9 具名：①DeriveSID 32 小写 hex 形态 ②Deterministic 同输入同输出 ③Pair 环回（relayticket.Verify 两票 role/sid/**MaxAttach=16** 正确）④重铸同 sid 异 jti 异 exp ⑤Payload 角色裁剪（host 载荷无 guest 票字面）⑥ErrBadRole ⑦ErrNotConfigured ⑧URLs 组装（STUNServers 端口对注入）⑨金样序列化逐字段（ticket 占位替换）。**映射日志用例**：Pair 后捕获 slog 输出断言含 `"sid"` 键且值 `%.8s` 形态、不含票前缀 `eyJ`。RoleMapping 单点断言（host=sender）。
验证期望：`cd server && go test -race ./internal/relayoffer/` 全 PASS；`go vet ./internal/relayoffer/` 干净。
Interfaces: Consumes relayticket、T0 向量；Produces relayoffer.Service（T2/T5）。

### T2 accept 集成 + REST 兜底端点
画像: 性质=新增; 难度=集成; 领域词=[go, sessions, handler, 推拉结合]
步骤：①`sessionDeps` 增 `RelayOffer *relayoffer.Service`（**nil → 不挂 relay-offer 路由、accept 推送跳过**——沿「nil 容忍」判例）；accept 成功路径（`acceptSessionHandler`，sessions.go:196 起，插入点=pair.accepted 推送后）：sender→host、receiver→guest 各组 Payload 并 `Hub.Send`；Configured=false → 跳过+`relay_offers_total{result="not_configured"}`+首次 warn；②新文件 `relayoffer_handler.go`：GET 路由挂 auth.Middleware 下（sessions 组内）——**当事方判定用 `Record.SenderDeviceID/ReceiverDeviceID`（session/service.go:32），非当事方复用 `partyOr404` 口径 404**；终态或未 accepted → 409；ErrNotConfigured → 503 文本 `ticket key not configured`；③router.go sessions 组 cfg 透传 RelayOffer。
验证期望：集成测试 ≥7 具名：accept→双方各收 offer 且 role 与当事方匹配（裁剪反向断言：host 载荷无 guest 票）；GET 当事方 200+Verify 环回（含 MaxAttach=16）；重铸同 sid 异 jti；**非当事方 404**；终态 409；未 accepted（pending）409；**connecting 态 GET → 200（兜底主场景——报候选后已迁移，R2 修）**；key 未配 503。`go test -race ./internal/httpapi/ -run 'TestRelayOffer|TestAccept' -v` 全 PASS。
Interfaces: Consumes T1；Produces 端点/推送（T5/T6）。

### T3 WS 入站路由
画像: 性质=重构; 难度=集成; 领域词=[go, websocket, 路由表, trickle, 限流]
步骤：①`candidates.go` 提取共享核心 `reportCandidates(ctx context.Context, deps, deviceID, sessionID string, req candidatesReportRequest) (reportResult, error)`——**errKind 五值分类返回（shape|state_gate|state_conflict|notfound|internal，逐字对齐 §3.2——exit-gate F5 修：四类旧文作废）**；REST POST handler 改薄壳（语义逐字不变：429/400/409/404 码体与 Record 时序保持，两种 409 message 体按 state_gate/state_conflict 分别还原）；②`ws.go`：`wsDeps` 增 `Inbound map[string]InboundHandler`，`type InboundHandler func(ctx context.Context, deviceID string, payload json.RawMessage)`；读循环：`device.online` 内联保留 → 其余查表 → 未命中/Unmarshal 失败 → 既有「忽略不断链」+`ws_inbound_total{result="bad"}` → 命中 → 限流桶（每连接手写，**速率与时钟均经构造参数注入——复用 wsDeps 既有 Clock，fakeClock 推进可确定性测「恰 5 slow」**，exit-gate F6）→ 超限 `result="slow"` 静默 → 调 handler（同步调）；③注册闭包在 router.go ws 挂载段构造（捕获 cfg.Sessions/candidates store/Limiter 可用件——闭包内解 payload 为 `wsCandidatesRequest` 调 `reportCandidates`，错误分类仅 warn+计数，不回错误帧——G6）；④router ws 挂载段 cfg 透传。
验证期望：集成测试 ≥6 具名：WS 上报→对端收出站推送；REST+WS 双通道重报→Store 去重恰一次推送；**连发 25 条 → 前 20 ok、恰 5 slow 计数**（桶容量=速率=20）；坏 payload 缺 session_id→连接存活+bad 计数；未知 type→连接存活（§0 回归）；device.online→presence Touch 正常（G1 回归）。`go test -race ./internal/httpapi/ ./internal/candidates/` 全 PASS。
Interfaces: Consumes T0 C.12；Produces Inbound 注册表（T5）。

### T4 stunobs 包
画像: 性质=新增; 难度=集成; 领域词=[go, stun, udp, xor, 限流]
步骤：按 3.5 建 `server/internal/stunobs`（codec.go/handler.go/limiter.go）。TDD 先红后绿。表驱动：向量 ≥6 条全消费（XOR 值以 Python 独立编码断言）；限流桶（容量 30 速率 10/s，fake clock：同 IP 连发 31 → 第 31 drop）；畸形边界值表（永不 panic）；`Serve` 计数分流断言（respond/drop/malformed）。
验证期望：`go test -race ./internal/stunobs/` 全 PASS；`go vet` 干净。
Interfaces: Consumes T0 stun 向量；Produces Handler/Serve/RateLimiter（T5/T6）。

### T5 装配 + 验收仪器
画像: 性质=配置; 难度=集成; 领域词=[go, compose, env, 优雅停机, wsprobe, stunprobe]
步骤：①`cmd/server/main.go`：relayoffer.Service 构造（key 空→Configured=false+warn）；URLs 由 `AEROFOLD_PUBLIC_ORIGIN` 预组装（未配→零值 URLs，空数组）；STUN 双口 Serve goroutine（`AEROFOLD_STUN_PORTS` 解析；**单口打开失败 warn+跳过该口，主面不退**）；优雅停机关 UDP；指标注册；六项 env 解析。②compose.yaml：server env 增 M2RELAY_TICKET_KEY+六项+ports 两条 udp。③**验收仪器（T6 依赖，本任务交付；下列 ①-⑤ 为场景子步序号，非任务层步骤——litmus C6 消撞号）**：`cmd/wsprobe` 增 `-scenario rendezvous` 模式——**自含双设备编排（不再依赖外部脚本），时序逐字（exit-gate F1-F3 修正后形态）**：①设备 A、B 各自 `POST /api/v1/devices/register` 注册（内收 wsprobe main.go:38 前例的外部脚本逻辑）→ ②**每设备两次独立 challenge**：challenge①→签名→`POST /api/v1/devices/auth/token` 得 REST token（A=token①、B=token②；prepare/pair/accept/relay-offer/keys 用）；challenge②→签名→**WS 首帧鉴权**（nonce 单次，REST 与 WS 禁复用——main.go:208-209 陷阱）；②b **A、B 先各建 WS 连接（首帧各用 challenge② 签名）——必须在 prepare 之前**（presence 在线仅由 WS 鉴权路径设置 ws.go:233/:294；/pair 有 receiver 在线二次校验 pair.go:246-253；accept 时点 offer 推送只达当前连接集 ws.Hub 无离线缓冲——晚建连则 offer 永收不到）；③REST 序列（**行为者钉死**：prepare 与 /pair 是 sender 端点、accept 是 receiver 端点，pair.go:167-180/218-232、sessions.go:207-211）：**B（receiver，token②）`POST /api/v1/receive/keys` 建 temp key（keys.go:43，明文仅回显一次，进程内变量交 A）** → A（token①）`POST /api/v1/pair/prepare`（req.Key=明文）→ A（token①）`POST /api/v1/pair`（key+files 照 pairRequest 结构）→ **响应含 session_id，记 `$SESSION_ID`** → B（token②）`POST /api/v1/sessions/{id}/accept`；同步点：**A 旁听收 `pair.accepted`（accept 只推 sender，sessions.go:255-259），B 以自身 accept 的 200 响应为同步点（B 收不到 pair.accepted——G1 禁改投递面）**；④accept 时点双方各收 `connect.session_offer`（WS 前置建连保证在册）→ 各解析本角色票；⑤**stdout 五行 NAME=value：`SESSION_ID=<uuid>`、`SID=<票面 sid>`、`HOST_TICKET=<jwt>`、`GUEST_TICKET=<jwt>`、`TOKEN_A=<设备 REST JWT>`（每变量一行；SESSION_ID 与 SID 语义不同——前者=会话 UUID 供 relay-offer URL，后者=票面 HMAC sid；GUEST_TICKET 经 GET relay-offer 以 token② 拉取兜底通道实测；TOKEN_A=A 的 REST token 供运维侧 curl 复验——litmus C1；凭据通道=stdout 终端回显允许、证据文件一律脱敏）**；WS 连接地址推导规则钉死（litmus C2）：由 `-api` 推导——`http://H:P` → `ws://H:P/api/v1/ws`、`https://H:P` → `wss://H:P/api/v1/ws`；帧 dump 中 ticket/token 值截断前 8 字符。新增 `cmd/stunprobe`（server module 内，复用 stunobs codec）：`stunprobe -host <h> -ports 3478,3479` 发 Binding（随机 txn）→ 解 XOR-MAPPED-ADDRESS → 每口输出一行 `<port> <ip>:<port>`；④本地 `go build ./...` 全量。
验证期望：`go build ./...` 成功；`go test -race ./cmd/server/ ./cmd/wsprobe/ ./cmd/stunprobe/ ./internal/httpapi/` 全 PASS；`grep -c 'M2RELAY_TICKET_KEY' server/compose.yaml` ≥2；`grep -c '3478:3478/udp' server/compose.yaml` =1；`go vet ./cmd/... ./internal/...` 干净。
Interfaces: Consumes T1-T4；Produces 部署面+两仪器（T6）。

### T6 ECS 部署 + 全链验收
画像: 性质=操作; 难度=集成; 领域词=[ecs, deploy, 实链, stun, conformance]
步骤：总则同 U-M2-02 T8（ssh 别名/单引号包裹/判据 ECS 侧）。**步 0 工具链前置**：`ssh ecs-prod 'go version && cd /opt/aerofold/server && go env GOPROXY'` → 无 go 或 GOPROXY 不可用时 fallback=两 probe 经 golang docker 镜像跑（`docker run --rm -v /opt/aerofold:/ao -w /ao -e GOPROXY=https://goproxy.cn,direct golang:1.27 sh -c 'go run ./cmd/…'`——ecs-environment.md :25-26 境内真相）或本地侧对公网入口跑。①部署：`git archive HEAD server/ | gzip > /tmp/m2c.tgz` → scp → `tar xzf -C /opt/aerofold` → `.env` 追加幂等行 `AEROFOLD_PUBLIC_ORIGIN`（`grep -q '^AEROFOLD_PUBLIC_ORIGIN=' .env || echo "AEROFOLD_PUBLIC_ORIGIN=https://203-0-113-10.sslip.io" >> .env`；TICKET_KEY 已在 U-M2-02 配置）→ `docker compose config` CFG_OK → `up -d --build server` → healthz ok；②STUN 监听：`ssh ecs-prod 'ss -lunp | grep -E "347[89]"'` 两口在听；公网探：**`go run ./cmd/stunprobe -host 203.0.113.10 -ports 3478,3479`（本地家宽侧）** → 两行各含映射地址——**记录型观测：两行原值入证据；相同→注明 EIM；不同→注明映射依赖 NAT 并联动挂起项（filtering/双 IP）——不设「必相同」硬断言（R2 修：非 EIM NAT 非缺陷）**——**SG 未放行（超时/拒绝）则降级 ECS 宿主机 `go run ./cmd/stunprobe -host 127.0.0.1 -ports 3478,3479` + 证据注明「公网面待 SG 放行」并上报用户**；③全链王牌（ECS 侧）：`go run ./cmd/wsprobe -scenario rendezvous -api http://127.0.0.1:8080`（compose 直发口）→ stdout **五行** NAME=value → `eval "$(…)"` 得 `$SESSION_ID/$SID/$HOST_TICKET/$GUEST_TICKET/$TOKEN_A`（值不落盘不回显；**$TOKEN_A 仅供 ⑦，不入证据——litmus C1**）→ conformance 复用 **U-M2-02 T8⑤ 全段命令形态（含 base64 rsproxy cargo config 前缀——docker run 不持久 CARGO_HOME registry 缓存，缺此步 cargo 拉取必挂死，ecs-environment.md :26）** → 期望键名级：`upgrade`/`e2e`/`pattern_host_to_guest`/`pattern_guest_to_host`/`clean_close` 全 "PASS"、`first_second_ramp`="skipped"；④**P6 复核行**：conformance 传输窗口（数秒）< TTL 3600s 即为 attach 后传输不查 exp 的行为背书（m2relay Verify-only-at-attach 实现事实，U-M2-02 代码审查锚）；⑤G4 断言：`ssh ecs-prod 'cd /opt/aerofold/server && docker compose logs server | grep -c "eyJhbGciOi" || true'` → **输出恰为 0**（grep 零命中退出码 1 经 ssh 传播会假红——R2 修）；`grep -rn --include='*.go' 'sid=%s' server/ | wc -l` → 0（本地）；⑥既有回归：healthz ok、**`curl -sk https://203-0-113-10.sslip.io/api/v1/health` → 404（经 Caddy 公开面口径；直连 :8080 为 200 属正常——exit-gate F7 钉判据对象）**、m2relay 计量面 `relay_sessions_active` 回落 0、conformance 后 `relay_sessions_created_total` 增 1（信令票→数据面闭环计数）；⑦**offer 载荷逐字断言**：`curl -s -H "Authorization: Bearer $TOKEN_A" http://127.0.0.1:8080/api/v1/sessions/$SESSION_ID/relay-offer`（**URL 用 $SESSION_ID=会话 UUID——exit-gate F4 修：非票面 sid；鉴权用 $TOKEN_A——litmus C1**）→ `relay_urls` 逐字 `["wss://203-0-113-10.sslip.io/m2relay/pair"]` 且 `stun_servers` 为 host:port 两口形态。
验证期望：全链 conformance 键名级 5 PASS+1 skipped；STUN 两行记录入证据（或降级注明）；G4 断言「恰 0」/0；offer 载荷断言过；回归断言过。
Interfaces: Consumes T5 + U-M2-02 conformance；Produces 全链证据（T7）。

### T7 gate 证据 + 收尾
画像: 性质=文档; 难度=机械; 领域词=[证据, gate, 收尾]
步骤：写 `.campaign/evidence/m2/u03-rendezvous.md`（全链 conformance JSON 键名级结果、STUN 实测两行/降级注明、G4 断言、SG 状态、V1-V8 核销表；**wsprobe 实录若入证据：session_offer 的 ticket 字段截断前 8 字符+…**——RAW 全文留 .caliber/exec/ 不入 git）；SRS §6.6 差异说明（connect.session_offer 新增事件；SRS 修订走 spec 域另行收编——**登记落点=evidence 文件「差异与待办」节 + 本台账各一行，litmus C7**）。
验证期望：`test -f .campaign/evidence/m2/u03-rendezvous.md`；证据含上列锚。
Interfaces: Produces gate 证据。

## §5 验证总清单

- V1 契约冻结：C.10 [MODIFIED]（总计数 ≥5 含基线 4）+ C.12 节 + filtering 出清行 + `connect.session_offer` ≥2 处；两向量文件存在且 Go 测试消费
- V2 minter 正确性：accept 双推角色裁剪 + GET 重铸同 sid 异 jti + Verify 环回 MaxAttach=16 + 映射日志行（T1/T2 用例）
- V3 Trickle 双向：WS 入站→对端推送 + 双通道去重恰一次 + 限流/坏帧不断链（T3 用例）
- V4 STUN：向量全 PASS + 实测双口**三种合格终态任一：两行相同（注明 EIM）/两行不同（注明映射依赖 NAT，联动挂起项）/降级注明（SG 未放行）**（litmus C3 口径对齐 T6②）
- V5 全链王牌：wsprobe scenario→真票→conformance 键名级 5 PASS+1 skipped（ECS）
- V6 G4：`docker logs | grep -c "eyJhbGciOi" || true` 输出恰为 0；`grep -rn 'sid=%s' server/ --include='*.go'`=0；映射日志无票值（T1 用例锚）；证据脱敏
- V7 G1 回归网：§0 未知类型忽略、device.online、REST candidates、healthz/404 维持
- V8 G7+G2：`go test -race ./...` 全绿（新两包 relayoffer/stunobs）+ `git diff --stat main -- server/go.mod server/go.sum` 为空

## §6 风险登记

| # | 风险 | 触发 | 半径 | 可逆 | 处置 |
|---|---|---|---|---|---|
| R1 | ws.go 读循环改造破坏 §0 契约 | T3 | presence/信令回归 | 可逆 | 未命中分支逐字保留+T3 两回归用例 |
| R2 | 角色映射颠倒 | T1/T2 | 票 role 错→attach 4005/4003 | 可逆 | RoleMapping 单点+T1 专测+T2 裁剪断言 |
| R3 | SG 未放行 3478/3479 | T6 | 公网 UDP 不可达 | 可逆 | 降级宿主机验证+注明+上报用户 |
| R4 | HMAC sid 形态/MaxAttach 与 m2relay 不合 | T1 | attach 全 4004/4005 | 可逆 | T1 环回+MaxAttach=16 断言（Verify 不查 MaxAttach——环回测试必须显式断言它） |
| R5 | 双容器 key 不一致 | T6 | offer 503/attach 4004 | 可逆 | compose 同名透传+T6 全链即时验证 |
| R6 | UDP 面滥用 | 上线后 | 带宽/放大 | 可逆 | 只回源+per-IP 限流+静默丢+计数 |
| R7 | 入站候选风暴 | 上线后 | server CPU | 可逆 | 每连接令牌桶+Store 24 上限第二道堤+计数 |
| R8 | AEROFOLD_PUBLIC_ORIGIN 未配→offer 空 URLs | T6 | 客户端不知道连哪 | 可逆 | T6 ①幂等落值步+GET 响应 relay_urls 逐字断言=wss://203-0-113-10.sslip.io/m2relay/pair |

## §7 技能消费裁定节

（工序 4 litmus 彩排后预绑定——**默认消费**，dispatch 边界偏离须记 ledger Ruling。litmus：8 条执行级困惑全落修（C1 TOKEN_A 通道/C2 WS 地址推导/C3 V4 三终态/C4 断言可执行化/C5 URLs 变换规则/C6 撞号/C7 登记落点/C8 label 基数），总体判断修正后「可一次走通」。）

| 任务 | 预绑定组件（routing.yaml 名） | 用途 |
|---|---|---|
| T0 | contract-first | C.12 信令注册表+两向量 schema 冻结 |
| T1 | test-driven-development; golang-testing | 先红后绿；表驱动 ≥9+-race |
| T2 | api-design; error-handling; golang-testing | relay-offer 端点幂等/错误语义；typed error kind→码还原；集成 ≥7 |
| T3 | golang-patterns; error-handling; golang-testing | Inbound 注册表+限流接线；坏帧分级不回错误帧；fakeClock 确定性 |
| T4 | test-driven-development; golang-testing; golang-patterns | 编解码先红后绿；向量表驱动+fake clock；UDP 生命周期 |
| T5 | deployment-patterns; golang-patterns | compose env/端口发布；双 UDP goroutine 优雅关停 |
| T6 | deployment-patterns; systematic-debugging（触发式：实链异常时） | ECS 步序/健康检查/回滚锚；根因归因 |
| T7 | （无——机械证据写作） | — |

审查面（分席消费，不属执行者）：code-review、security-review（routing stages=[review]）。

## §8 交接

引擎 = coding-forge。审查分席缺省（dispatch 派工）。喂 U-M2-04：STUN 双端口映射观测口径 + filtering 维出清（wire-contract C.12）；喂 U-M2-05：connect.session_offer 载荷（Rust 双吃挂序）+ relay_urls/stun_servers 字段 + session_offer.json 向量。

## 执行期勘误（2026-09-25，gate 后回写；出处=evidence §6 与终审）

- **V6 grep 判据**：`grep -rn 'sid=%s' server/ --include='*.go'`=0 字面恒不可达——非 _test.go 仍有 wsprobe/rendezvous.go:477 一处（实参 truncate8 已截断，非泄漏）；有效口径=「非 _test.go 仅此一处截断实参 + mint 日志 %.8s」。原式抄 U-M2-02 时丢 `--exclude='*_test.go'`。
- **T6 步 0 fallback 命令两处**：`-w /ao` → `-w /ao/server`（容器内 /ao 无 go.mod，字面必败）；probe 运行需 `--network host`（127.0.0.1 在 bridge 网络下不可达）。
- **T6 操作间隔**：wsprobe 任何重跑需与前次间隔 >60s（IP 维限流 20 次/60s，被拒也计数）。
- **T3 语义张力存档**：G1「薄壳语义逐字不变」与 §4-T3「去重恰一次推送」在转发门槛上相容解=added>0（终审裁定）；残余口径（首轮推送丢失后重报不重推，GET /candidates 兜底）见 evidence §6 #7。
