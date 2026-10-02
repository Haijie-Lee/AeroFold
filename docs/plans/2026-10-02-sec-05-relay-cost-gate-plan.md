# SEC-05 plan — 中继成本闸（shaper 出厂封顶 + breaker 默认开 + per-sid 权威计量 + per-IP 并发闸）

- program：.campaign/program/sec-ui-hardening.yaml SEC-05（depends SEC-04 已 done）
- 定级：ML ｜ 引擎：coding-forge ｜ 数据面铁律豁免凭 = program yaml SEC-05 title 显式授权 server/internal/relay/
- 审计溯源：docs/reports/2026-10-01-deep-audit-findings.md SEC-S4 + SEC-S5 前半
- 侦察两轮实录：.caliber/exec/2026-10-02-sec-05-relay-cost-gate-plan/（本 plan 的选材证据链）

## 对齐快照

**目标重推**：中继面四件成本/滥用收口——①shaper 出厂 Max 非零（现 0=无界爬坡）②breaker 出厂开（现 0=off 且 compose 未暴露）③per-sid 服务端权威计量落库（现账面 100% 客户端自报可绕过；m2relay 权威字节只进 Prometheus 不落库）④m2relay per-IP 并发连接闸（现 /pair 升级前仅 breaker 一道）。附 KI-031 顺修（hub 注释两处 + CloseAll×半程重挂用例）。

**道层条款**：价值排序=防滥用/成本上界 > 向后兼容 > 性能。不可妥协：P0-1（Done 非 nil）/P0-2（不持锁写 conn）/hub 锁序；G3 数据面铁律（relay/ diff 凭 charter）；compose base 零真实机密（SEC-03 裁定延续——report token 空=特性关）。失败的形状=breaker 误触正常负载、per-IP 闸误伤 NAT 合法并发、权威计量双计/漏计、m2relay 因上报阻塞泵线程。

**开放决策点已定**（裁定记录）：
- D-A 权威计量通道 = m2relay→srv 内部 HTTP 端点（弃 m2relay 直连 PG：票据无设备标识、sid HMAC 不可逆、m2relay 保持无 DB 纯度）。
- D-B 记账主体 = sender（镜像自报面现状：仅 host 报、记 caller；EvaluatePair 双方判定不动）。
- D-C 防双计 = replace 语义：权威 Record 时已存同会话 host 自报行则按差额修正（可为负修正）；自报面见权威行存在即不入账（recorded:false + 200）。
- D-D 字节口径 = 每腿 ingress 求和（WS 消息域=密文域，U-M2-08 实证 4096→4112；与客户端明文域不可比——校验面只记偏差日志不做拒绝判定）。
- D-E per-IP 键 = TRUST_PROXY=true（默认，base 部署恒在 Caddy 后）取 XFF **末值**（Caddy 追加的真实 IP，客户端伪造的前段不可选）；false 取 TCP RemoteAddr（直连 dev）。
- D-F 出厂值：shaper Max=100 Mbps（=12_500_000 B/s 十进制）；breaker 250_000_000 B/s（=2Gbps，>单 IP 合法上界 32 连≈16 会话×12.5MB/s=200MB/s，不误触）；per-IP 并发=32。
- D-G SEC-S5 残余子句「consumeAttach 计数点在停靠后」划界关闭：SEC-04 上限 4 已把停靠放大面封顶（重放停靠 ≤4 且即时拒第 5+），不再移计数点。

**挂起项（带触发器）**：①CI 实证全挂（TODO 41 push 阻塞）——migration/SQL/端点 integration 本地 skip，CI 首跑闭合；②ECS 启用权威计量（override 两行 token）=部署侧动作，触发器=下次 ECS 重部署轮；③compose.override.yaml.example 增补 report token 示例。

**前提清单**（侦察实录背书）：relayquota.Service 持 store.Pool 直跑 SQL（service.go:30-33）；relayoffer.Service 无 DB（纯 minter，service.go 头注）；session.Service.Get 带鉴权参数（service.go:92）需内部取数面；hub 泵调 Metrics.LegBytes 于 hub.go:1034/1162；compose 全服务默认网络互通（m2relay→server:8080/postgres 可达）；Caddyfile:20-21 反代 /m2relay*；docker 本地不可用（u-m2-06 实证）。

## Global Constraints

- **G1 触碰面**：server/internal/relay/{hub.go,hub_test.go,shaper.go,shaper_test.go} + server/cmd/m2relay/{main.go,breaker_test.go,main_test.go,新文件 reporter.go,reporter_test.go,perip.go,perip_test.go} + server/internal/httpapi/{relayusage.go,router 装配处,新文件 internal_relayusage.go,_test} + server/internal/relayquota/{service.go,service_test.go,relayquota_integration_test.go} + server/internal/session/{service.go,_test} + server/internal/store/{migrations/0006_relay_sid_map.sql,sid_map.go,_test 或挂靠既有测试文件} + server/compose.yaml + server/compose.dev.yaml + docs/api/contract-v1.md + docs/known-issues.md（收尾批）。此清单外零触碰。
- **G2 TDD**：每任务 RED（断言失败或编译错误实录）→ GREEN → 全量回归 FAIL=0。
- **G3 commit**：一任务恰一 commit，显式路径 git add（禁 -A）；relay/ 面 diff 以 charter title 授权语为凭。
- **G4 零新依赖**：Go std + 既有模块内依赖。
- **G5 hub 不变量**：P0-1/P0-2/锁序；OnSessionEnd 必须 hub.mu 释放后调用（仿 pendingGrants/flushGrants 模式）；回调内禁再入 Hub 方法。
- **G6 gofmt**：收口 `gofmt -l` 零输出。
- **G7 SQL 模板**：DO UPDATE 一律表别名限定（`AS dru ... dru.col + EXCLUDED.col`，u-m2-06 陷阱 1 勘误形态已在 Record :69-70 落地，新 SQL 同形）。
- **G8 验证锚纪律**：锚 token 必须本次新引入且 plan 标注基线值（u-m2-06 陷阱 2）；diff 负向判据基线=任务起点 HEAD（u-m2-08 ④）；计数判据用结构锚非子串 grep（②）。

## Review Focus（≤5）

1. **breaker/shaper 出厂值误触正常负载**（伤真实用户最险）：250MB/s > 单 IP 合法上界 200MB/s 的论证链进 T1 验证注释；TestBreakerOnByDefault 钉 250000000。
2. **权威计量双计**：D-C replace 语义两方向（先自报后权威=差额修正；先权威后自报=recorded:false 不入账）都有测试锚（T3/T4）。
3. **m2relay 上报阻塞中继泵**：queue 有界 256 + drop+warn + 消费者单 goroutine，OnSessionEnd 仅 enqueue（T5）。
4. **per-IP 闸误伤既有测试与 NAT**：32 默认 + 既有 main_test 并发数实测 <32（侦察清点：最大并发双腿 2）；闸测试显式 t.Setenv 小上限。
5. **sid_map 无界增长**：一人规模日增百行量级可接受，登记 KI 带触发器（T6 收尾），不做 GC（防超范围）。

## 契约矩阵（跨任务签名逐字）

| 契约 | 定义 | 消费 |
|---|---|---|
| `DefaultMaxMbps = 100` | relay/shaper.go 常量（原 0） | T1 改、main.go:149 默认链透传、compose `:-100` |
| `defaultBreakerBytesPerS = 250000000` | m2relay/main.go 新常量 | T1 装配 + 测试钉 |
| `type SessionEndStats struct { SID string; HostIn, GuestIn int64 }` | relay/hub.go 新类型 | T2 产、T5 消费 |
| `Config.OnSessionEnd func(SessionEndStats)`（nil=不回调；hub 实配类型名=hub.go:177 `Config`，非 hubConfig） | relay/hub.go Config 新字段 | T2 产、T5 装配 |
| `session.hostIn / session.guestIn atomic.Int64`（**session 级**按角色入账——tombstone 重挂不丢账；nil 腿天然 0 零值） | relay/hub.go session struct 新字段 | T2 泵增量+removeSession 读 |
| migration `0006_relay_sid_map.sql`：`CREATE TABLE IF NOT EXISTS relay_sid_map (sid TEXT PRIMARY KEY, session_id TEXT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now())` | store/migrations | T3 产 |
| `store.Pool.InsertSIDMap(ctx, sid, sessionID string) error`（ON CONFLICT (sid) DO NOTHING） | store/sid_map.go | T3 产、httpapi offer 调用面消费 |
| `store.Pool.LookupSIDMap(ctx, sid string) (sessionID string, err error)`——`SELECT session_id FROM relay_sid_map WHERE sid=$1`，ErrNoRows 如实上抛 | store/sid_map.go | T3 产、T4 端点消费 |
| `session.Service.GetParties(ctx, sessionID string) (sender, receiver string, err error)`（无鉴权内部面） | session/service.go | T3 产、T4 消费 |
| `relayquota.Service.RecordAuthoritative(ctx, deviceID, sessionID string, bytes int64, now time.Time) (recorded bool, err error)`——replace 语义：事件表 INSERT (reporter='relay') ON CONFLICT DO NOTHING；插入成功才继续：读同 session 'host' 事件 bytes（无则 0），月账 upsert `dru.bytes_used + (EXCLUDED.bytes_used - hostBytes)` | relayquota/service.go | T3 产、T4 端点消费 |
| `relayquota.Service.AuthoritativeBytes(ctx, sessionID string) (bytes int64, exists bool, err error)`——SELECT bytes FROM relay_usage_events WHERE session_id=$1 AND reporter='relay' | relayquota/service.go | T3 产、T4 自报校验面消费 |
| `POST /api/v1/internal/relay-usage`，Bearer `AEROFOLD_RELAY_REPORT_TOKEN`，body `{"sid":string,"bytes_total":int64}`；空 token=路由不注册（404）；响应 `{"recorded":bool}` | httpapi/internal_relayusage.go + router 装配 | T4 产、T5 客户端消费 |
| 自报面改造：`recorded:false` + 200 当且仅当 AuthoritativeBytes.exists；偏差（req.Bytes vs 权威值） slog warn 一行 `relay usage superseded sid=%.8s reported=%d authoritative=%d` | httpapi/relayusage.go | T4 |
| `reporter.go`：`newReporter(url, token string) *reporter`——queue chan SessionEndStats cap 256、单消费者、POST 5s 超时、失败 1 次重试（2s 退避）后 drop+slog warn；token 空=返回 nil（特性关） | cmd/m2relay/reporter.go | T5 产 |
| `perip.go`：`type ipGate struct`——`acquire(ip string) bool` / `release(ip string)`；`newIPGate(limit int64)`（limit<=0=恒放行）；sync.Map[string]*atomic.Int64，release 归零删键 | cmd/m2relay/perip.go | T5 产、handlePair 消费 |
| env 新增：`M2RELAY_PER_IP_CONNS`（int64 默认 32，0=关）、`M2RELAY_TRUST_PROXY`（bool 默认 true，复用 E4 的 bool 解析助手——T5 实读其名）、`M2RELAY_REPORT_URL`（默认 `http://server:8080/api/v1/internal/relay-usage`）、`M2RELAY_REPORT_TOKEN`（默认空=关） | m2relay/main.go loadConfig | T5 |
| env 新增（srv 侧）：`AEROFOLD_RELAY_REPORT_TOKEN`（默认空=端点不注册） | httpapi 装配处 | T4 |
| compose：base m2relay 块 +5 行（MAX_MBPS:-100、BREAKER_BYTES_PER_S:-250000000、BREAKER_WINDOW_S:-10、BREAKER_MIN_OPEN_S:-30、PER_IP_CONNS:-32）；dev 层 +2 行（M2RELAY_REPORT_TOKEN 与 AEROFOLD_RELAY_REPORT_TOKEN 同值 dev 字面量 `dev-only-relay-report-token`） | compose.yaml/compose.dev.yaml | T1（base 五行）/T4（dev 两行） |

## 任务块

### T1 — 出厂值批（shaper Max=100 + breaker 默认 250MB/s + compose 五行 + 测试 re-pin）

画像: 性质=配置+修bug; 难度=机械; 领域词=[shaper, breaker, compose, env 默认值]

步骤：
1. relay/shaper.go:20 `DefaultMaxMbps = 0` → `= 100`，注释改写：`// M2RELAY_SHAPER_MAX_MBPS：100=出厂封顶（12.5MB/s，SEC-S5 成本上界）；0=显式不限`。基线 grep `DefaultMaxMbps` = 3 处（shaper.go:20/:69、main.go:125——彩排实核），改后仍 3。
2. m2relay/main.go:156 区：`c.breakerBytesPerS = envInt64("M2RELAY_BREAKER_BYTES_PER_S", 0)` → 默认值换新常量；常量块加 `defaultBreakerBytesPerS int64 = 250000000 // 2Gbps：>单 IP 合法上界（32 连≈16 会话×12.5MB/s=200MB/s），正常负载不误触（SEC-S5）`。
3. compose.yaml m2relay 块（:121-136 区）：**改一行**——既有 `M2RELAY_SHAPER_MAX_MBPS: ${M2RELAY_SHAPER_MAX_MBPS:-0}`（:129）的 `:-0` → `:-100`；**追加四行**（BREAKER_BYTES_PER_S:-250000000 / BREAKER_WINDOW_S:-10 / BREAKER_MIN_OPEN_S:-30 / PER_IP_CONNS:-32，契约矩阵值，对齐块缩进——禁与既有行重复键）。
4. 测试 re-pin：shaper_test.go `TestShaperDefaultConfigUnitContract`（:187 实名）中 DefaultMaxMbps 断言——注意断言域为**字节**（DefaultShaper 换算 Mbps→Bps 后 `s.Max`）：期望 0 → `12_500_000`（=100×1,000,000/8）；breaker_test.go:184 `TestBreakerOffByDefault` 改名 `TestBreakerOnByDefault`：断言 loadConfig（无 env）breakerBytesPerS==250000000 且 newBreaker 非 nil；新增断言：显式 `M2RELAY_BREAKER_BYTES_PER_S=0`（t.Setenv）→ newBreaker nil（逃生口保留）；main_test.go `TestLoadConfigEnv`（:306）增一组 `M2RELAY_SHAPER_MAX_MBPS=7` → c 值 7（env 覆盖链不因默认变化断）。**（Ruling R1 增补第 4 条）** breaker_test.go `TestBreakerEnvInvalidFallsBack`（:298-334）：坏值回落期望 0 → `defaultBreakerBytesPerS`（250000000），:310-312 Fatalf 文案同步；:317-320 nil 断言改「非 nil（坏值回落出厂默认=开）」；:6 文件头「（off）」→「（出厂默认）」——依据：坏值→warn+default 为 envInt64 既定语义，default 变则回落随之变（实现席实跑证伪彩排漏列后裁定）。**过时注释五处随批同步**：main.go:353-354（与新增常量直接矛盾，必须）、shaper.go:69 尾注、main.go:112 块注、shaper_test.go:55 前提措辞（:185-186/:2 具名清单随断言自然携带）。
5. 验证：`cd server && go test ./internal/relay/ ./cmd/m2relay/ -count=1` 全 ok；`git grep -c 'M2RELAY_BREAKER_BYTES_PER_S' -- server/compose.yaml` = 1（基线 0 实测）；`git grep -c 'M2RELAY_SHAPER_MAX_MBPS:-100' -- server/compose.yaml` = 1（**Ruling R1 锚改写**——原 `:-100` 被 :127 `:-1000` 子串污染基线实为 1；key 前缀口径基线 0 实测）。
6. commit：`feat(SEC-05): 出厂值批——shaper Max 100Mbps 三源同步+breaker 默认开 250MB/s+compose 改一行加四行+测试 re-pin（SEC-S4/S5 前半成本上界）`，add 路径 = 本任务四处代码/测试 + compose.yaml。
技能消费: [test-driven-development, verification-before-completion, flash-model-code-discipline]（工序 4 预绑定）

### T2 — hub 每会话字节计量 + OnSessionEnd 回调（锁外、恰一次）

画像: 性质=新增; 难度=集成; 领域词=[hub, teardown, 字节计量, 回调, 并发]

步骤：
1. relay/hub.go：**session struct**（非 leg——彩排裁定：tombstone 重挂换新腿会丢每腿账，计数器必须 session 级）加 `hostIn, guestIn atomic.Int64` 两字段；ingress 泵（hub.go:1034 区 Metrics.LegBytes 调用点同函数内，leg 变量实名 `lg`）在计数调用旁按 leg 角色入账：host 腿→`s.hostIn.Add(n)`、guest 腿→`s.guestIn.Add(n)`（实读泵函数取 session/role 变量名；n=同一次 Len 口径——密文域，注释一句「SEC-S5 权威计量口径=每腿 ingress 求和（U-M2-08 密文域实证）；session 级计数=tombstone 重挂累计不丢账」）。nil 腿/单腿会话天然 0（零值），无特判。
2. Config（hub.go:177 实名，非 hubConfig）加 `OnSessionEnd func(SessionEndStats)` 字段 + SessionEndStats 类型（契约矩阵逐字）；NewHub 现有构造链零改（零值 nil=不回调）。
3. removeSession 改造（实读现文后落；:259 区，自持 mu、`cur==s` 判首删）：持 mu 删 map 项成功（首次删除方）时收集 stats——`SessionEndStats{SID: s.sid, HostIn: s.hostIn.Load(), GuestIn: s.guestIn.Load()}`；返回值从现签名扩为同时返回 `*SessionEndStats`（nil=非首删或未删）。全部调用面（实读清点：:732/:842 两处区）改为：解锁后 `if st != nil && h.cfg.OnSessionEnd != nil { h.cfg.OnSessionEnd(*st) }`。**禁在持 mu 时调用**（G5；仿 Attach 的 flushGrants 位置模式——动手前先读该实现）。session struct 上加 `endFired bool`（mu 内置位）兜底恰一次，双保险。
4. hub_test.go 新三用例（fixture 复用 newHubFixture 既有假 conn/票链）：
   - `TestHubSessionEndStats`：host+guest 双腿挂载，**host 腿写** K=3 条每条 L 字节（L=实际投递单条长，断言值=3×L 精确写出），断腿终局后 OnSessionEnd 收到 {SID 对, HostIn=3×L, GuestIn=0}（guest 不写）；**重挂累计段**：host 断（入 TOMBSTONE）→**host 同角色重挂**（dead slot 可重挂，:345-347 语义）→再写 2 条→host 再断→session GC→OnSessionEnd.HostIn=5×L（session 级累计直接验证）。
   - `TestHubSessionEndExactlyOnce`：CloseAll 与 expireTombstone 竞态（两 goroutine 并发触发，起跑屏障），OnSessionEnd 恰被调 1 次（atomic 计数==1）。
   - `TestHubSessionEndNilConfig`：OnSessionEnd=nil 时全流程无 panic（回归保底）。
5. 验证：RED 实录（先写用例：编译错 SessionEndStats 未定义→加类型后断言失败 callback 未收到）；GREEN `go test ./internal/relay/ -count=1` 全 ok；`go test ./internal/relay/ -race -count=1` 全 ok（恰一次用例在 race 下过）。
6. commit：`feat(SEC-05): hub 每会话 ingress 字节计量+OnSessionEnd 锁外恰一次回调（session 级计数 tombstone 重挂累计；SEC-S4 权威计量数据源）`，add = hub.go+hub_test.go。
技能消费: [test-driven-development, verification-before-completion, flash-model-code-discipline]（工序 4 预绑定）

### T3 — srv 存储面：sid_map 迁移 + 内部取数 + RecordAuthoritative replace 语义

画像: 性质=新增; 难度=集成; 领域词=[migration, SQL, relayquota, 事务, 幂等]

步骤：
1. 新建 server/internal/store/migrations/0006_relay_sid_map.sql（契约矩阵逐字单语句）。
2. store/sid_map.go 新建（本任务产**两方法**——矩阵 LookupSIDMap 归属 T3）：`func (p *Pool) InsertSIDMap(ctx context.Context, sid, sessionID string) error`——`INSERT INTO relay_sid_map (sid, session_id) VALUES ($1,$2) ON CONFLICT (sid) DO NOTHING`，Exec 即返（幂等重铸同 sid 吸收）；`func (p *Pool) LookupSIDMap(ctx context.Context, sid string) (string, error)`——`SELECT session_id FROM relay_sid_map WHERE sid=$1`，ErrNoRows 如实上抛。文件头注一行「SEC-S5：sid=HMAC 派生不可逆，srv 侧唯一 sid→session 解析面」。
3. session/service.go 加 `GetParties`（契约矩阵逐字；SQL：`SELECT sender_device_id, receiver_device_id FROM sessions WHERE session_id=$1`，ErrNoRows→返回 ("","", err) 如实）。加薄单测放 session 包既有测试形态（DB 门控则进 integration 家族——实读该包测试文件现状定形）。
4. relayquota/service.go 加两方法（契约矩阵逐字；G7 别名限定）。RecordAuthoritative 事务体：BEGIN → INSERT 事件 (sessionID,'relay',bytes,now) ON CONFLICT DO NOTHING → RowsAffected==0 → COMMIT 返回 (false,nil) → 否则 `SELECT bytes FROM relay_usage_events WHERE session_id=$1 AND reporter='host'`（ErrNoRows→hostBytes=0）→ 月账 upsert 增量 = `bytes - hostBytes`（**允许负值修正**，SQL 直接加变量）→ COMMIT → (true,nil)。头注三行说明 D-C replace 语义与方向覆盖。**SQL 提取为包级常量** `recordAuthEventSQL` / `recordAuthHostSQL` / `recordAuthLedgerSQL`（彩排裁定——为纸面锚提供稳定断言对象，同文件内联改常量引用）。
5. 测试：relayquota_integration_test.go 加两用例（本家族 docker 门控 skip 模式逐字照抄现有 TestQuotaRecordIdempotentReplay 的 skip 谓词，:31 区）：`TestQuotaRecordAuthoritativeReplacesSelfReport`（先 Record(host,500) → RecordAuthoritative(490) → Remaining==490；再 RecordAuthoritative(600) 重放→(false,nil) 且 Remaining 仍 490）；`TestQuotaRecordAuthoritativeFresh`（无自报→Remaining==bytes）。单测层：service_test.go 加 `TestRecordAuthoritativeSQLShape`——断言三常量字符串包含关键形态（`ON CONFLICT (session_id, reporter) DO NOTHING` / `reporter = 'host'` / `AS dru ... dru.bytes_used + EXCLUDED.bytes_used`），防模板漂移（纸面锚，注明「真库语义=CI 首跑闭合」）。
6. 验证：`go build ./...` 过；`go vet ./...` 过；integration 用例本地 SKIP 计数实录（skip≠证据，CI-deferred 声明进报告）；`ls server/internal/store/migrations/0006_relay_sid_map.sql` 存在且 `git grep -c 'relay_sid_map' -- server/internal/store/` ≥3（基线 0；迁移+两方法+头注）。
7. commit：`feat(SEC-05): srv 存储面——relay_sid_map 迁移+GetParties 内部取数+RecordAuthoritative replace 语义（权威计量防双计，integration CI-deferred）`。
技能消费: [test-driven-development, verification-before-completion, flash-model-code-discipline]（工序 4 预绑定）

### T4 — srv 端点面：internal relay-usage 端点 + 自报校验面 + 契约 v1.6

画像: 性质=新增; 难度=集成; 领域词=[httpapi, Bearer, 路由装配, 契约, handler]

步骤：
1. httpapi 新文件 internal_relayusage.go：handler（契约矩阵逐字）——读 Bearer（`strings.TrimPrefix(r.Header.Get("Authorization"), "Bearer ")`）恒等比较 token（`subtle.ConstantTimeCompare`，防时序侧信道）；不匹配 401 `AUTH_FAILED`。body `{"sid","bytes_total"}`（struct 解码 + MaxBytesReader 1MiB 同 SEC-02 形态）；bytes_total<=0 → 400 VALIDATION_FAILED。流程：InsertSIDMap 不在此（已落 offer 面，见步骤 3）——本端点：`SELECT session_id FROM relay_sid_map WHERE sid=$1`（store 加 `LookupSIDMap(ctx, sid) (string, error)`，ErrNoRows→404 SESSION_NOT_FOUND）→ GetParties → RecordAuthoritative(sender, sessionID, bytes_total, now) → 200 `{"recorded":<bool>}`。
2. 自报校验面（relayusage.go handler 内，partyOr404/reporter 检查后、Record 前）：`if ab, exists, err := d.RelayQuota.AuthoritativeBytes(...); err == nil && exists { slog warn 偏差行（契约矩阵逐字）; respond 200 {"recorded":false,"left":<Remaining 现算>} ; return }`——err!=nil 走原路径（fail-open 同包纪律）。响应结构体加 recorded 字段已存在（现 `{"recorded":bool,"left":int64}`）——仅取值变化，零形状变更。
3. offer 调用面落 sid_map：实读 relayoffer_handler（GET relay-offer / Pair 调用点），在拿到 (sid,...) 后调 `store.InsertSIDMap(sid, sessionID)`，错误 slog warn+继续（降级=该会话权威上报 404→m2relay drop→自报兜底）。httpapi Deps 若无直接 Pool 则经已有服务暴露（实读 Deps 结构定注入形）。
4. 路由装配：实读 router 装配文件；`token := os.Getenv("AEROFOLD_RELAY_REPORT_TOKEN")`；非空才 mux.HandleFunc("POST /api/v1/internal/relay-usage", ...)（空=不注册=404）。
5. compose.dev.yaml：现文件**仅 server 块**（彩排实核）——新增顶层 `  m2relay:` 服务键下 `    environment:` 块，加两行 dev token（契约矩阵逐字同值 `dev-only-relay-report-token`）；server-ci.yml 若 smoke 断言路由清单则同步（实读 CI 文件，无则零动）。
6. 测试：internal_relayusage_test.go（httptest，无需 DB 的部分）：空 token→构造路由→POST 该路径=404；错 token=401；无 DB 路径用例仅到解码层（404/401/400 三态）。DB 相依（200/记账号）进 relayusage_integration_test.go 家族：`TestInternalRelayUsageEndToEnd`（token 对+sid_map 有行→200 recorded:true+Remaining 反映；自报后置路径 `TestUsageReportSupersededByAuthoritative`（RecordAuthoritative 先行→POST 自报→recorded:false+月账不变）——两用例本地 skip 实录。
7. 契约：docs/api/contract-v1.md 版本行 v1.5→v1.6 + §3.6 relay-usage 行为注一句「recorded=false=已被服务端权威计量取代（m2relay 上报，非客户端可观测错误）」+ **（Ruling R2：§3.7 已被 tus 节占用——contract:151 被 tus.go×2/追溯表/历史 plan 引用，顺移超 G1）**新小节取下一可用号 §3.10 internal relay-usage（端点/token/404 语义，标注「服务间内部面，非客户端契约」）+ §2.2 错误码表加 `AUTH_FAILED 401` 行（服务间内部面鉴权失败，随 v1.6 同窗入契——SEC-02 v1.5 加码同例）。锚：`git grep -c 'v1.6' -- docs/api/contract-v1.md` ≥1（基线 0）。
8. 验证：`go test ./internal/httpapi/ -count=1` 全 ok（DB 用例 skip）；`go vet ./...`；`git grep -n 'internal/relay-usage' -- server/internal/httpapi/ | wc -l` ≥2（基线 0）。
9. commit：`feat(SEC-05): srv 端点面——internal relay-usage Bearer 端点（空 token 404）+自报校验面 recorded:false+offer 面落 sid_map+契约 v1.6（SEC-S4 权威计量通道）`。
技能消费: [test-driven-development, verification-before-completion, flash-model-code-discipline]（工序 4 预绑定；空 token→404 负空间用例须先立占位恒注册再断言消失，防天然绿）

### T5 — m2relay 接线：reporter 队列消费者 + per-IP 并发闸

画像: 性质=新增; 难度=集成; 领域词=[m2relay, 并发闸, XFF, httptest, 队列]

步骤：
1. cmd/m2relay/reporter.go 新建（契约矩阵逐字）：`newReporter(url, token)` token 空→nil；非 nil 起 goroutine 消费 queue（chan cap 256）；`func (r *reporter) Report(st relay.SessionEndStats)`——**首行 `if r == nil { return }`**（彩排裁定：nil *reporter 的方法值合法但须自查接收者，否则首会话收尾 panic）；非阻塞 select-default：满则 drop+slog warn `relay usage report dropped sid=%.8s`；消费者：POST JSON `{"sid":st.SID,"bytes_total":st.HostIn+st.GuestIn}` + Bearer；`http.Client{Timeout:5s}`；非 2xx 或错误→2s 后重试一次→再败 drop+warn。`Close()`：向消费者发停信号，等待在途 POST 完成（等待上限 7s=5s 客户端超时+2s 退避），超时放弃剩余队列直接退出（实读 gracefulShutdown :656 区编排接入）。
2. cmd/m2relay/perip.go 新建（契约矩阵逐字；**彩排裁定形态**——sync.Map 非泛型，禁字面照抄矩阵旧写法）：`type ipGate struct { mu sync.Mutex; m map[string]*atomic.Int64; limit int64 }`，`newIPGate(limit int64)` 初始化 m；acquire：limit<=0 恒 true；否则锁内查建计数、`<limit` 才 Add(1) 返 true；release：锁内 Sub(1)，归零删键。键解析函数 `clientIP(r *http.Request, trustProxy bool) string`：trustProxy 且 XFF 非空→`strings.TrimSpace` 后取**最后一个**逗号段；否则 `net.SplitHostPort(r.RemoteAddr)` 的 host（失败裸返 RemoteAddr）。
3. main.go loadConfig 加四 env（契约矩阵；bool 解析复用 E4 现成助手——实读其函数名）；app struct 接线：`c.OnSessionEnd = reporter.Report`（reporter nil 时零值 nil 天然不回调）；handlePair 在 breaker admit 后、ticket 解析前插闸：`ip := clientIP(w-facing request...)`——实读 handlePair 签名（w http.ResponseWriter, r *http.Request）→`if !a.ipGate.acquire(ip) { w.Header().Set("Retry-After","1"); http.Error(w, "too many connections", http.StatusTooManyRequests); return }` + `defer a.ipGate.release(ip)`。limit<=0 时 acquire 恒 true（关=逃生口）。
4. 测试 reporter_test.go（httptest.Server 扮 srv，断言 Bearer 头/路径/body JSON 逐字节/非 2xx 重试一次后 drop——用带计数 handler + 短退避注入或直接断言第二次发生）；perip_test.go：`TestIPGateCapRelease`（limit 2：a,a→第三次 false；release 后再 a→true）；`TestIPGateOff`（limit 0 恒 true）；`TestClientIPXFFLastHop`（XFF `"1.1.1.1, 2.2.2.2"`+trust→`2.2.2.2`；无 XFF→RemoteAddr host；trust=false 有 XFF→RemoteAddr host）；main_test.go 加 `TestPairPerIPGate429`（t.Setenv M2RELAY_PER_IP_CONNS=2，直接构造 app{ipGate:newIPGate(2)} 对 handlePair 前置段做 HTTP 层断言：两 acquire 占位后第三次请求=429+Retry-After:1；用例头注一行「闸面单测=handlePair 前置段直测，不经票据升级链」）；`TestLoadConfigEnv` 扩四 env 默认断言（32/true/默认 URL/空 token）。
5. 验证：`go test ./cmd/m2relay/ -count=1` 全 ok；`-race` 同绿；`git grep -c 'M2RELAY_PER_IP_CONNS' -- server/cmd/m2relay/` ≥3（基线 0：loadConfig 定义+handlePair 无关——此变量只在 loadConfig/测试出现，断言基础=定义 1+测试 ≥2）。**空 token 端到端取证**：t.Setenv M2RELAY_REPORT_TOKEN="" 构造 app→模拟会话收尾→无 panic 无 POST（httptest 计数 0）。
6. commit：`feat(SEC-05): m2relay 接线——reporter 有界队列消费（空 token 关+nil 接收者自查）+per-IP 并发闸 32（XFF 末跳键；429+Retry-After）（SEC-S4 通道落地+SEC-S5 前半）`。
技能消费: [test-driven-development, verification-before-completion, flash-model-code-discipline]（工序 4 预绑定）

### T6 — KI-031 顺修 + 收尾登记批

画像: 性质=修bug+文档; 难度=机械; 领域词=[hub 注释, CloseAll, known-issues, KI]

步骤：
1. hub.go:415-416 区注释改写为现况：「CloseAll 对 TOMBSTONE 态会话走 teardown 判别（SEC-04）：cause=nil→非 passive→即刻 GC；半程重挂腿收 close 码而非 4007——基线孤儿腿严格改善（KI-031 顺修）」（替换原「TOMBSTONE 会话已收尾，不动」句，实读原文逐字替换）。
2. hub.go:522-530 区超限注释「返回 nil」句补一句：「transient 窗（第 5 guest 读 nil 后 host 建会）可返回非 nil——调用方 Attach :307 分流语义等价，返回真值即正确」。
3. hub_test.go 新用例 `TestHubCloseAllTombstoneHalfReattach`：复用 7b fixture（断→重挂 guest 腿）→CloseAll→waitFor sessionCount==0→重挂腿 Done 关闭（2s 上界）无 panic。
4. docs/known-issues.md 收尾批两行：KI-032 `relay_sid_map 无 GC（一人规模日增百行量级；触发器=表行数>10 万或清理单元立项）`；KI-033 `M2RELAY_TRUST_PROXY=true 且直连暴露时 XFF 前段伪冒不可防（部署前提=恒经 Caddy；触发器=m2relay 宿主端口发布需求出现）`。
5. 验证：`go test ./internal/relay/ -run 'TestHubCloseAllTombstoneHalfReattach' -count=1 -v` 恰 1 用例 PASS（新件；既有族回归由整包 `-count=1` 全 ok 覆盖）；`git grep -c 'KI-031 顺修' -- server/internal/relay/hub.go` = 1（基线 0）。
6. commit：`chore(SEC-05): KI-031 顺修（CloseAll×TOMBSTONE 注释两处+用例）+KI-032/033 登记（sid_map GC/XFF 直连伪冒）`。
技能消费: [test-driven-development, verification-before-completion, flash-model-code-discipline]（工序 4 预绑定；本任务 TDD 形态=回归锚——预期直接绿，报告注明「RED 不成立=锚定既有行为，plan 意图即回归锚」）

## 执行编排

coding-forge 路径（免预分配表）；任务串行 T1→T6（T2 产 T5 消费、T3 产 T4 消费）；每任务 brief 提取 + caliber:coder dispatch + caliber:code-reviewer 审查门。技能消费裁定节 = 工序 4 彩排后回写（见占位）。

## 风险登记

| 风险 | 触发 | 爆炸半径 | 可逆 | 处置 |
|---|---|---|---|---|
| RecordAuthoritative SQL 真库炸（模板类） | CI 首跑 | T3-T5 返工 | 可逆 | G7 别名限定+纸面形态锚+CI-deferred 声明（u-m2-06 纪律） |
| breaker 250MB/s 误触多 IP 合法并发 | >20 条饱和会话 | 新 pair 503 | env 可调 | 出厂值论证进注释；M2RELAY_BREAKER_BYTES_PER_S 显式调 |
| per-IP 32 误伤大 NAT | 单 IP >32 并发腿 | 429 拒服务 | env 可调 | Retry-After 1s；KI 不登记（env 一行解） |
| OnSessionEnd 回调死锁/重入 | 实现违 G5 | hub 全局楔死 | 可逆 | T2 审查门 Review Focus⑤ 锁外调用点逐面核 |
| reporter 队列满/目标挂 | srv 不可达 256 深 | 丢上报→自报兜底记账 | 特性级 | drop+warn+fail-open（D-C 设计内） |
| sid_map 无界增长 | 长期运行 | 表膨胀（查询走 PK 无性能面） | 可逆 | KI-032 触发器 |
| DefaultMaxMbps 行为变化（原部署无 env 从无限→100） | 升级既有部署 | 大文件会话降速 | env 显式 0 回退 | compose 注释+result 文档运维公告行 |
| XFF 直连伪冒 | 违部署前提直连暴露 | per-IP 键伪造 | 配置级 | KI-033 + D-E 文档 |

## 技能消费裁定（工序 4 彩排回写，2026-10-02）

| 任务 | 建议 | 裁定 | 理由 |
|---|---|---|---|
| T1-T6 | test-driven-development | 采用（预绑定全任务） | G2 硬性 RED→GREEN；re-pin/负空间/回归锚三形态的 RED 设计均按其例外条款留痕 |
| T1-T6 | verification-before-completion | 采用（预绑定全任务） | 锚现跑取证、skip≠证据、confidence≠evidence（彩排实证：plan 抄录基线 6 处实为 3——继承的基线必须现跑） |
| T1-T6 | flash-model-code-discipline | 采用（预绑定全任务） | 多文件批编辑读验改、复用模式前读实现（G5 仿 flushGrants 前提）、锁序区结构保护 |
| T1-T6（编排层） | executing-plans | 弃用 | 其前提=会话内联自执行无 subagent；本 plan 为 brief+caliber:coder dispatch 形态，台账体系冲突。摘借两机制入编排规程（不改 skill）：开工前共享接口 pre-flight 扫描（彩排 T3→T4 LookupSIDMap 归属矛盾实证其价值）、Ruling 台账留痕纪律 |
| T1-T6 | code-review | 非 skill 消费 | 审查席由 caliber:code-reviewer subagent 承担（执行编排钦定） |

彩排四类点位全处置：一类 3（T1 字节域 12_500_000 钉死/T2 session 级计数器重构/T5 nil 接收者自查）｜二类 4（compose 改一行加四行/SQL 常量提取/ipGate 互斥锁 map 形态/重挂同角色钉死）｜三类 5（基线 3 处/用例实名/Config 实名/-run 钉新件/grep 断言基础改写）｜四类 3（LookupSIDMap 归 T3.2/dev 层新建 m2relay 块/nil 腿零值天然）。审计文件：本节内联（ML 级无独立 review-logs 轮次）。
