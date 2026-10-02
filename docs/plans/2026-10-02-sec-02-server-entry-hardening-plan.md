# SEC-02 服务端入口加固 plan（2026-10-02）

> campaign 程序 sec-ui-hardening 单元 SEC-02 ｜ caliber ML 级 ｜ 引擎路径 = coding-forge
> brief = .campaign/program/SEC-02-brief.md（未落盘——本 plan 即需求真源）｜ 发现档案 = docs/reports/2026-10-01-deep-audit-findings.md §一 SEC-S2/S3/S8
> 契约真源 = docs/api/contract-v1.md（v1.4 → v1.5，修订随行为同窗）

## 对齐快照

### 目标重推
register 免鉴权面三缺口：①零限流（challenge/token 收 Limiter 唯独 register 不收，IP 可无限打 upsert+nonce 签发）；②`ON CONFLICT (public_key) DO UPDATE SET revoked_at = NULL` 使被吊销设备（DELETE /me 自吊销）重注册即复活，吊销语义失效；③decodeJSON 全局无 body 上限（全仓仅 idempotency 三端点 1MiB），超长 JSON 可打内存。装配面：server/m2relay 两处 http.Server 缺 Read/Write/Idle 超时（server 仅 ReadHeaderTimeout、m2relay 零超时）——慢连接可无限占连接表。

### 道层条款
- 价值排序：免鉴权面封顶 > 吊销语义正确 > 既有客户端零破坏 > 改动面最小。
- 不可妥协项：既有 TestRegisterValidation 九例零回归；idempotency 三端点（体已重置 ≤1MiB）零破坏；tus PATCH 64MiB 与 WS 长连接不受新超时误伤。
- 失败的形状：合法 register/challenge/token 任一被新限流误伤；新设备注册被 403；1MiB 内合法 JSON 收 413；大文件上传被超时截断。

### 开放决策点 + 方案选定（阶段 1 折叠：①用户「后续所有单元自主决策」授权 ②四方案均已裁定 ③纯服务端控制面可逆）
- D1 revoked 重注册 = **403 DEVICE_REVOKED 新码**（fail-fast：不发 nonce、不落 nonce 垃圾行；新码=契约 MINOR 增量），SQL 不再 `SET revoked_at = NULL`，`RETURNING device_id, revoked_at` 判后拒。新插路径 revoked_at 恒 NULL（列默认）不误伤。
- D2 register 限流 = **并入既有 KindIP 桶**（IPLimit=200/60s，2026-09-28 用户裁定值；不新开维度/常量）。**Check 先于 decodeJSON**（超限 IP 不读体——S2+S3 叠加面；challenge 是先 decode 后 Check，本处反向系有意偏离，注释锚明示）。成功路径 `Record(ok=true)` 镜像 challenge；403 路径 `Record(ok=false)`（镜像 KI-008「可疑尝试计数」语义）。
- D3 body 上限 = **http.MaxBytesReader(w, r.Body, 1MiB) + errors.As(*http.MaxBytesError) → 413 PAYLOAD_TOO_LARGE**（复用契约 §2.2 既有码与 idempotency 同款 message「request body exceeds 1 MiB」）。不用 LimitReader+ReadAll 重塑（decodeJSON 是流式 Decode，保形态）。
- D4 超时值 = server `ReadTimeout/WriteTimeout 5m + IdleTimeout 120s`（tus PATCH 64MiB@4Mbps≈134s 需 ≥3min 窗，5min=2.2× 裕度；WS 经 coder/websocket 在 h1.1 反代（Caddy 默认）下 hijack，超时不触及）；m2relay 主服 `ReadHeader 10s/Read 30s/Write 30s/Idle 120s`（/pair 即时 WS 升级无停靠等待，attach 后 hijack；REST 应答均瞬时）；m2relay metrics `ReadHeader 5s/Read 10s/Write 10s/Idle 60s`（本机 Prometheus 抓取面）。

### 挂起项（带触发器）
- 集成测试红绿 CI-deferred：本地无 PG（netstat :5432=0）无 docker——revoked 不复活/429 两例只写测试不跑红绿，CI 首跑（随 TODO 41 push 通道恢复）或 ECS 验证窗口补证。触发器：CI integration job 首跑绿/红。me_integration 旧复活钉已随 c2-fix 改钉新语义（编排者 Ruling 扩面）。
- WS over HTTP/2 流式形态（未启用）：若未来 Caddy→backend 开 h2c，coder/websocket 不 hijack、WriteTimeout 会杀长连接。触发器：反代协议变更时复核。
- §2.3 限流表 20→200 契约漂移随 c2 同步（代码 2026-09-28 已放宽，契约页未跟）。

### 前提清单（选材出处，全部亲核 2026-10-02）
- 审计锚：devices.go:100（register 免限流）、:130-132（revoked_at=NULL upsert）、:72-78（decodeJSON 无上限）、cmd/server/main.go:347-351（仅 ReadHeaderTimeout）、cmd/m2relay/main.go:691（零超时）。
- challenge 全 pattern（devices.go:176-233）：Check→429 / Record(false)@401 / Record(true)@200 / `limiter != nil` 容忍——register 接线逐形态镜像。
- idempotency 413 先例：idempotency.go:131-139（LimitReader+1 探越界→413 PAYLOAD_TOO_LARGE「request body exceeds 1 MiB」）。
- mountDevicesRoutes（devices.go:362-372）已收 limiter 形参——router.go 零改动；挂载点 :363 `r.Post("/register", registerHandler(pool, nonces))`。
- store.Pool = 具体结构（store.go:22）无 fake 面 → SQL 语义测试归集成层（//go:build integration + DATABASE_URL skip，CI 注入真跑）。
- ratelimit 契约：Check(ctx, KindIP, clientIP(r), now) 只读 / Record(ctx, KindIP, clientIP(r), ok, now) 写入（ratelimit.go:47-53 注释）。
- writeError 码表纪律：errors.go:12「code 字面值一律取自契约 §2.2」——DEVICE_REVOKED 新码须随契约行同窗（G5/G6）。
- tus PATCH 挂 server mux（router.go:324-332 uploads 组）承载 64MiB 体 → server ReadTimeout 下界推得。
- /pair = websocket.Accept 即时升级（m2relay/main.go:595）无 HTTP 停靠 → m2relay WriteTimeout 30s 安全。
- learnings INDEX 命中：u-m2-08（plan 文本缺陷三形态/负向 diff 基线=任务起点）、KI-008 已闭（401 计数语义今复用）、bundle-first（点修不扫面——不触 relay hub）。
- 彩排预核补钉（2026-10-02，全部亲核）：Go 1.27.1（server/go.mod:3，MaxBytesError≥1.19 满足）；decodeJSON 其余九调用点（allowlist/candidates/diag/keys×2/relayusage/devices×3/pair）均为小结构体请求（无文件体字段），1MiB 上限零误伤面；DELETE /me = 200 + struct{}{}（me.go:167-172）；clientIP 无 XFF 时取 RemoteAddr host = httptest 回环 "127.0.0.1"（helpers.go:17-26）；devices_integration_test.go import 基线已含 ed25519/rand/base64/json/httptest（:14-33，零新增 import 预期）；Check/Record arity 与 KindIP 常量已对齐 devices.go:176-233 实文；base64.StdEncoding.DecodeString 即现码（:104）。

## Global Constraints

- G1 触碰面白名单（此外一律禁动）：`server/internal/httpapi/devices.go`、`server/internal/httpapi/devices_test.go`、`server/internal/httpapi/devices_integration_test.go`、`server/internal/httpapi/me_integration_test.go`、`server/internal/httpapi/me.go`、`server/internal/httpapi/me_test.go`（终审 I-1 扩）、`server/cmd/server/main.go`、`server/cmd/m2relay/main.go`、`docs/api/contract-v1.md`。**server/internal/relay/ 零改动**（数据面铁律，本单元 charter = 控制面与装配面）。
- G2 TDD：单元面本地 RED→GREEN（1MiB 用例本地可跑）；集成面测试写全但红绿 CI-deferred（挂起项①，报告如实分层，禁虚称已跑）。**ledger** = `.caliber/exec/2026-10-02-sec-02-server-entry-hardening-plan/progress.md` 执行过程账（每任务即时追加；与收口证据文件是两物；两者皆永不入 git）。
- G3 每任务恰一个 commit，显式路径暂存，禁 `git add -A`。
- G4 零新增依赖：Go stdlib（http.MaxBytesReader/errors.As/time）+ 既有 pgx/chi；禁新 module。
- G5 错误码全取自契约 §2.2：复用 PAYLOAD_TOO_LARGE；新增 DEVICE_REVOKED 须与契约行同 commit（errors.go 码表纪律）。
- G6 契约同窗：c1 带 §2.2 PAYLOAD_TOO_LARGE 行语义扩展（§2.1 是错误信封代码块，上限声明归 §2.2）；c2 带 §2.2 DEVICE_REVOKED 行 + §2.3 IP 20→200 同步 + §3.2 register 行改写 + 版本头 v1.5 行（契约头部为多行版本历史形态——新行加最上、旧行保留，v1.2/1.3/1.4 三行并存先例）。
- G7 gofmt 即时：每任务收尾 `gofmt -l <触碰文件>` 输出为空。

## Review Focus（spec 隐含但无任务验证覆盖的失效模式，≤5）

1. **idempotency 叠加兼容**：三端点体已被中间件重置为 ≤1MiB NopCloser，MaxBytesReader 再包一层不误伤（等长内体零截断）——T1 用例「1MiB-ε 合法体仍 400/正常路径」+ 既有 idempotency 测试全绿。
2. **413/400 判序**：超限体必须 413 非 400（MaxBytesError 分支在泛 400 分支之前判）；非 JSON 小体必须仍 400 VALIDATION_FAILED——TestRegisterValidation 九例零回归即证。
3. **revoked 判序与误伤**：403 分支在 nonce Issue 之前（吊销设备零票据签发）；RETURNING 新插路径 revoked_at=NULL → 指针 nil → 不误伤新设备（集成用例双断言）。
4. **Check 先于 decodeJSON**：超限 IP 收 429 不读体——既有单测 env Limiter=nil 跳过不回归；接线后 handler 首行即 Check。
5. **tus/WS 不误伤**：decodeJSON 零触 tus.go（PATCH 裸体流）；server 超时值 ≥ tus 最坏上传时长（64MiB@4Mbps≈134s < 5min）；WS hijack 注释锚在超时代码旁。

## 契约矩阵

| 契约 | 定义点 | 消费点 | 形态 |
|---|---|---|---|
| `decodeJSON(w, r, dst)` 签名不变；体内加 MaxBytesReader 1MiB + MaxBytesError→413 | devices.go:72 | 全 httpapi 17 调用点（sessions×5/pair×2/tus×1/allowlist/candidates/diag/keys/relayusage/devices——终审 M-1 勘正） | 既有函数改体 |
| `registerHandler(pool, nonces, limiter)` 签名 +1 形参 | devices.go:100 | mountDevicesRoutes:363（同文件） | 签名扩展 |
| upsert SQL：SET 去 `revoked_at = NULL`；`RETURNING device_id, revoked_at` | devices.go:127-136 | registerHandler 单点 | SQL 改写 |
| 新错误码 `DEVICE_REVOKED`（403） | 契约 §2.2 新行 | registerHandler 403 分支 writeError | 契约+代码同窗 |
| `RATE_LIMITED`（429）既有 | 契约 §2.2 既有行 | registerHandler Check 分支 writeRateLimited | 复用 |
| server `http.Server{ReadTimeout, WriteTimeout, IdleTimeout}` | cmd/server/main.go:347 | 进程装配 | 字段追加 |
| m2relay 主服+metrics 两 `http.Server` 超时 | cmd/m2relay/main.go:681,691 | 进程装配 | 字段追加 |

## 任务块

### T1：decodeJSON 统一 1MiB 上限（413）

画像: 性质=修bug; 难度=集成; 领域词=[MaxBytesReader, PAYLOAD_TOO_LARGE, body cap]
技能消费: test-driven-development + flash-model-code-discipline(编辑纪律) + security-review(参考)

**步骤**

1. **RED 测试**（devices_test.go 追加，port-1 pool 形态下 413 先于一切 DB 触碰）：

```go
// TestRegisterBodyTooLarge SEC-S3：JSON 体统一上限 1 MiB（MaxBytesReader），
// 超限 = 413 PAYLOAD_TOO_LARGE（先于 pool 触碰——port-1 env 即 newDevicesTestEnv
// 的 DSN 指向 127.0.0.1:1 不可达端口，任何 DB 触碰必 500：收 413/400 即证未达 DB）。
func TestRegisterBodyTooLarge(t *testing.T) {
	env := newDevicesTestEnv(t)
	big := strings.Repeat("a", (1<<20)+1)
	rec := postDeviceJSON(t, env.router, "/api/v1/devices/register",
		`{"public_key":"`+big+`","platform":"windows","name":"n"}`)
	if rec.Code != http.StatusRequestEntityTooLarge {
		t.Fatalf("status = %d, want 413 (body head: %.80s)", rec.Code, rec.Body.String())
	}
	if code := errorCode(t, rec); code != "PAYLOAD_TOO_LARGE" {
		t.Errorf("error = %q, want PAYLOAD_TOO_LARGE", code)
	}
	// 1MiB-ε 内的合法大体不过上限（走到 400 VALIDATION_FAILED 公钥校验）——防误伤近界
	okBig := strings.Repeat("a", (1<<20)-512)
	rec2 := postDeviceJSON(t, env.router, "/api/v1/devices/register",
		`{"public_key":"`+okBig+`","platform":"windows","name":"n"}`)
	if rec2.Code != http.StatusBadRequest || errorCode(t, rec2) != "VALIDATION_FAILED" {
		t.Errorf("near-limit body: status=%d code=%q, want 400 VALIDATION_FAILED", rec2.Code, errorCode(t, rec2))
	}
}
```

   `cd server && go test ./internal/httpapi/ -run TestRegisterBodyTooLarge -count=1 2>&1 | tail -8` 期望 RED：超限体现收 400 VALIDATION_FAILED（`status = 400, want 413` 失败——'a'×(1MiB+1) 是合法 JSON 且合法 base64 字符集，现状走到公钥长度校验回 400）。**摘录进 ledger**。若 RED 观测为 500 或其他形态 = 前提失效，停下上报（BLOCKED），禁继续实现。
2. **实现**（devices.go decodeJSON 改体；文件头 import 区补 `"errors"` 若缺——devices.go 已有 errors（pgx.ErrNoRows 判定用）则零 import 改动）：

```go
// maxJSONBodyBytes JSON 请求体统一上限 1 MiB（SEC-S3；idempotency 三端点同值先例
// idemBodyMaxBytes——idempotency 中间件已重置体 ≤1MiB，本闸再包一层不截断）。
const maxJSONBodyBytes = 1 << 20

// decodeJSON 解码 JSON 请求体；体超 1 MiB → 413 PAYLOAD_TOO_LARGE（SEC-S3），
// 其余解码失败 → 400 VALIDATION_FAILED 并返回 false。
func decodeJSON(w http.ResponseWriter, r *http.Request, dst any) bool {
	r.Body = http.MaxBytesReader(w, r.Body, maxJSONBodyBytes)
	if err := json.NewDecoder(r.Body).Decode(dst); err != nil {
		var maxErr *http.MaxBytesError
		if errors.As(err, &maxErr) {
			writeError(w, r, http.StatusRequestEntityTooLarge, "PAYLOAD_TOO_LARGE",
				"request body exceeds 1 MiB", nil)
			return false
		}
		writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "request body is not valid JSON", nil)
		return false
	}
	return true
}
```

3. **GREEN + 回归**：`go test ./internal/httpapi/ -count=1 2>&1 | tail -5` 全绿（含 TestRegisterValidation 九例与 idempotency 既有测试——idempotency.go 及其测试均在 httpapi 同包，本命令覆盖；Review Focus ①②）；`gofmt -l internal/httpapi/devices.go internal/httpapi/devices_test.go` 空。devices_test.go 的 `strings`/`net/http` import 既有（:86 strings.Repeat 先例），零 import 改动。
4. **契约 §2.2 行语义扩展**（contract-v1.md；§2.1 是错误信封代码块非表格——上限声明归 §2.2 既有 PAYLOAD_TOO_LARGE 行语义列）：

```
| `PAYLOAD_TOO_LARGE` | 413 | 超出接口声明的大小上限；全 API JSON 请求体统一 1 MiB（SEC-02 起；tus PATCH 裸体流与 WS 帧流除外，各自上限见 §3） | 通用 |
```

5. **提交 c1**：`git add server/internal/httpapi/devices.go server/internal/httpapi/devices_test.go docs/api/contract-v1.md && git commit -m "fix(SEC-02): decodeJSON 统一 1MiB 上限——MaxBytesReader+MaxBytesError→413 PAYLOAD_TOO_LARGE（契约 §2.2 行语义扩展同窗）"`。

**验证期望**
- `go test ./internal/httpapi/ -count=1` 全绿；
- `gofmt -l server/internal/httpapi/` 输出空；
- `grep -n "maxJSONBodyBytes" server/internal/httpapi/devices.go` ≥2 行（常量+消费）。

### T2：register 限流接线 + 吊销不复活（403 DEVICE_REVOKED）

画像: 性质=修bug; 难度=集成; 领域词=[ratelimit KindIP, ON CONFLICT, DEVICE_REVOKED]
技能消费: test-driven-development + flash-model-code-discipline + security-review(参考)

**步骤**

1. **集成测试**（devices_integration_test.go 追加两用例；CI 注入 DATABASE_URL 真跑，本地 skip——G2 挂起项①分层）：

```go
// TestRegisterRevokedNotRevived SEC-S2：DELETE /me 自吊销后同 key 重注册不复活——
// 403 DEVICE_REVOKED、revoked_at 不重置、challenge 仍 401（吊销语义闭环）。
func TestRegisterRevokedNotRevived(t *testing.T) {
	srv, pool := newIntegrationServer(t)
	// ① 首次注册 → 200
	pub, priv, err := ed25519.GenerateKey(rand.Reader)
	//（pubB64 = base64...；POST register 三段式——现场复用既有 integration 辅助函数形态，
	//  若无 register 辅助则以 httptest.Client 直发 JSON，遵循本文件既有 http.Client 用法）
	// ② 取 device_token（challenge 签名+token 换发——复用本文件既有 challenge/token 辅助）
	// ③ DELETE /api/v1/devices/me（自吊销）→ 断言 200（me.go:172 writeJSON struct{}{} 实文钉死）
	// ④ 同 key 再 POST register → 断言 403 且 error=DEVICE_REVOKED
	// ⑤ 直查 DB：SELECT revoked_at FROM devices WHERE device_id=$1 → 非 NULL
	// ⑥ POST challenge 该 device → 401 DEVICE_AUTH_FAILED
	_ = srv; _ = pool; _ = priv; _ = err
}

// TestRegisterRateLimited SEC-S2：同 IP 超 IPLimit(200)/60s → 429 RATE_LIMITED。
// 形态=SQL 注入计数+单发验证+Cleanup 清账（对齐 pair_integration_test.go:861 注入先例；
// 禁 201 连发实打——回环桶会污染后续测试）。已核 newIntegrationServer:72,85 已装配
// Limiter{DB: pool}，env 直用。注入主体 = 真实 clientIP(r) 回环源（httptest 固定）；
// t.Cleanup 删注入行恢复桶（列名/表名现场读 ratelimit.Record 的 SQL 对齐）。
func TestRegisterRateLimited(t *testing.T) {
	// ① 注入 IPLimit 行 subject_kind='ip', subject=<回环IP>, created_at=now（窗口内）
	// ② 单发 POST register（合法体）→ 断言 429 + error=RATE_LIMITED + details.retry_after_seconds ≥ 1
	// ③ t.Cleanup：DELETE 注入行（桶复原，不染后续测试）
}
```

   注：两用例骨架如上，**现场以本文件既有辅助函数实名落地**（不许留注释桩进 commit——骨架仅示断言集：403+码、DB revoked_at 非空、challenge 401、429+retry_after_seconds）。`go vet -tags=integration ./... 2>&1 | tail -3` 编译过即「测试就绪」，红绿 CI-deferred（ledger 记分层）。
2. **实现 registerHandler**（devices.go，接线形态逐字镜像 challenge :176-233 pattern）：

```go
// registerHandler POST /api/v1/devices/register（免鉴权）。
// 幂等 upsert by public_key：存在 → 复用 device_id + platform/name 覆盖 + last_seen_at=now；
// **revoked_at 不重置**（SEC-02：吊销态不随免鉴权 register 复活）——已吊销 → 403
// DEVICE_REVOKED（fail-fast：不签发 nonce）。不存在 → 新 device_id（revoked_at 列默认 NULL）。
// 单条 INSERT ... ON CONFLICT (public_key) DO UPDATE 实现，天然免并发注册竞态。
// 限流（SEC-02 接线）：IP 维 Check 先于读体（超限 IP 不进入 JSON 解析——S2+S3 叠加面；
// 与 challenge 的 decode-先序相反系有意：register 是唯一免鉴权写路径）；成功 Record(true)
// 镜像 challenge、403 路径 Record(false)（KI-008 语义：可疑尝试计数）。
func registerHandler(pool *store.Pool, nonces *auth.NonceStore, limiter *ratelimit.Limiter) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		now := time.Now().UTC()
		if limiter != nil {
			allowed, retryAfter, err := limiter.Check(r.Context(), ratelimit.KindIP, clientIP(r), now)
			if err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
			if !allowed {
				writeRateLimited(w, r, retryAfter)
				return
			}
		}
		var req registerRequest
		if !decodeJSON(w, r, &req) {
			return
		}
		pub, err := base64.StdEncoding.DecodeString(req.PublicKey)
		switch {
		case err != nil || len(pub) != ed25519.PublicKeySize:
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "public_key must be base64std of 32-byte ed25519 public key", nil)
			return
		case req.Platform == "" || len(req.Platform) > 64:
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "platform is required and must be at most 64 characters", nil)
			return
		case req.Name == "" || len(req.Name) > 128:
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "name is required and must be at most 128 characters", nil)
			return
		}

		deviceID, err := newDeviceID()
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		// 冲突分支复用既有 device_id（RETURNING 取真实落库值）；EXCLUDED.* = 本次请求值。
		// SEC-02：SET 去 revoked_at=NULL——吊销态存续由 RETURNING revoked_at 判定收口
		upsert := `INSERT INTO devices (device_id, public_key, fingerprint, platform, name, last_seen_at)
		           VALUES ($1, $2, $3, $4, $5, $6)
		           ON CONFLICT (public_key) DO UPDATE
		             SET platform = EXCLUDED.platform,
		                 name = EXCLUDED.name, last_seen_at = EXCLUDED.last_seen_at
		           RETURNING device_id, revoked_at`
		var revokedAt *time.Time
		err = pool.QueryRow(r.Context(), upsert,
			deviceID, pub, fingerprintHex(pub), req.Platform, req.Name, now).Scan(&deviceID, &revokedAt)
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		if revokedAt != nil {
			// 吊销设备重注册：计 IP 维可疑尝试（KI-008 语义）后 403，不签发 nonce
			if limiter != nil {
				if err := limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), false, now); err != nil {
					writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
					return
				}
			}
			writeError(w, r, http.StatusForbidden, "DEVICE_REVOKED", "device is revoked", nil)
			return
		}

		nonce, _, err := nonces.Issue(deviceID, now)
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		if limiter != nil {
			if err := limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), true, now); err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
		}
		writeJSON(w, http.StatusOK, registerResponse{DeviceID: deviceID, ServerNonce: nonce})
	}
}
```

   挂载点 :363 同步：`r.Post("/register", registerHandler(pool, nonces, limiter))`。
3. **GREEN + 回归**：`go test ./internal/httpapi/ -count=1` 全绿（Limiter=nil 路径九例零回归——Review Focus ④）；`go vet -tags=integration ./...` 过；`gofmt -l` 空。
4. **契约四编辑**（contract-v1.md）：① 版本头最上加 `> 版本：v1.5（2026-10-02，SEC-02：§2.2 PAYLOAD_TOO_LARGE 语义扩展与新增 DEVICE_REVOKED/§2.3 IP 限额同步 200/§3.2 register 吊销语义）`（多行版本历史形态，旧行保留——v1.2/1.3/1.4 先例）；② §2.2 表 `RATE_LIMITED` 行后插 `| `DEVICE_REVOKED` | 403 | 设备已吊销（DELETE /me 后同 key 重注册不复活，不签发 nonce） | SEC-02 |`；③ §2.3 表 `单 IP` 行 `60 s 内 ≤ 20 次尝试` → `60 s 内 ≤ 200 次尝试（2026-09-28 放宽裁定，register 自 SEC-02 起计入）`；④ §3.2 register 行说明改 `免鉴权。提交 {public_key(ed25519), platform, name} → {device_id, server_nonce}；已吊销设备同 key 重注册 → 403 DEVICE_REVOKED（吊销不因重注册解除）`。
5. **提交 c2**：`git add server/internal/httpapi/devices.go server/internal/httpapi/devices_integration_test.go docs/api/contract-v1.md && git commit -m "fix(SEC-02): register IP 限流接线（Check 先于读体）+ 吊销不随重注册复活（403 DEVICE_REVOKED）+ 契约 v1.5 四处同窗"`。

**验证期望**
- `go test ./internal/httpapi/ -count=1` 全绿；
- `go vet -tags=integration ./... 2>&1 | tail -1` 无诊断；
- `grep -n "DEVICE_REVOKED" docs/api/contract-v1.md server/internal/httpapi/devices.go` 各 ≥1 行；
- `grep -c "revoked_at = NULL" server/internal/httpapi/devices.go` = 0；
- `grep -c "registerHandler(" server/internal/httpapi/devices.go` = 2（定义 + :363 挂载恰一处，彩排四「调用点唯一性」）。

### T3：http.Server 超时补齐（server + m2relay×2）

画像: 性质=新增; 难度=机械; 领域词=[ReadTimeout, WriteTimeout, IdleTimeout, slowloris]
技能消费: flash-model-code-discipline(编辑纪律)

**步骤**

1. **server**（cmd/server/main.go:347-351 改体。**合并保字段纪律**：snippet 未列的既有字段（若有 ErrorLog/MaxHeaderBytes 等）一律保留——本处现值恰 Addr/Handler/ReadHeaderTimeout 三字段为 snippet 子集，纪律防后续漂移）：

```go
	srv := &http.Server{
		Addr: *addr,
		Handler: mux,
		// SEC-S8 超时补齐：ReadHeader 10s（slowloris 头相）；Read/Write 5min——tus PATCH
		// 64MiB 体 @受限上行 4Mbps≈134s 需 ≥3min 窗（5min=2.2× 裕度）；Idle 120s 收
		// keep-alive 空闲连接。WS 经 coder/websocket 在 h1.1 反代（Caddy 默认）下
		// hijack，超时不触及 hijacked 连接（h2c 流式形态未启用——启用时须复核）。
		ReadHeaderTimeout: 10 * time.Second,
		ReadTimeout:       5 * time.Minute,
		WriteTimeout:      5 * time.Minute,
		IdleTimeout:       120 * time.Second,
	}
```

2. **m2relay 主服**（main.go:691）：

```go
	// SEC-S8：/pair 即时 WS 升级（attach 后 hijack）+ REST 应答瞬时——30s 读窗/写窗
	// 足容；Idle 120s 收空闲。零超时=慢连接可无限占连接表。
	a.srv = &http.Server{Addr: cfg.addr, Handler: a.handler(),
		ReadHeaderTimeout: 10 * time.Second,
		ReadTimeout:       30 * time.Second,
		WriteTimeout:      30 * time.Second,
		IdleTimeout:       120 * time.Second}
```

3. **m2relay metrics**（main.go:681）：

```go
		a.metricsSrv = &http.Server{Addr: cfg.metricsAddr, Handler: a.metricsHandler(),
			ReadHeaderTimeout: 5 * time.Second,
			ReadTimeout:       10 * time.Second,
			WriteTimeout:      10 * time.Second,
			IdleTimeout:       60 * time.Second}
```

4. **验证 + 提交 c3**：`go build ./... && go vet ./... 2>&1 | tail -3` 干净（main 包不可单测——验证=编译+审读，诚实记录）；`gofmt -l server/cmd/` 空；`git add server/cmd/server/main.go server/cmd/m2relay/main.go && git commit -m "fix(SEC-02): server/m2relay 三 http.Server 补 Read/Write/Idle 超时（tus 5min 窗/relay 30s/metrics 10s——SEC-S8）"`。

**验证期望**
- `go build ./...` exit 0；`go vet ./...` 无输出；
- `grep -c "IdleTimeout" server/cmd/server/main.go server/cmd/m2relay/main.go` = 1 / 2。

## 单元收口验证

0. 开工前置：`git rev-parse HEAD` 实跑记 BASE 进 ledger（禁预写）；工作流 = 直提 main（SEC-01 同款 Ruling：程序 charter + 用户 DAG 批准 + 「后续所有单元自主决策」授权）；**基线绿预检**：`cd server && go test ./... -count=1` 先跑全绿才开工（红 = 停止点，先定性归属）。
1. `cd server && go vet ./... && go test ./... -count=1 2>&1 | tail -5` 全绿零 FAIL。
2. `go vet -tags=integration ./...` 编译过（集成测试就绪；红绿 CI-deferred 分层声明）。
3. `gofmt -l server/` 输出为空。
4. `git diff --stat "$BASE"..HEAD` ⊆ G1 白名单（relay/ 零改动铁律）。
5. gate 证据 `.campaign/evidence/sec-ui-hardening/s02-server-entry-hardening.md`：单元 RED 摘录、GREEN 输出、commit 清单、收口命令输出、集成测试 CI-deferred 声明。**只落盘不提交**（.campaign 永不入 git——G1 白名单只约束代码面，与收口步骤 4 的 diff 断言不冲突）。

## 风险登记

| # | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R1 | MaxBytesReader 误伤 idempotency 重置体 | 三端点 413 假错 | 可逆 | 防：体已 ≤1MiB 等长不截断（数学上界）；既有测试回归面 |
| R2 | revoked 误伤新设备（RETURNING 判序错） | 新注册全 403=注册事故 | 可逆 | 防：新插路径列默认 NULL→指针 nil；集成用例⑤双断言（CI 补证） |
| R3 | register 并入 IP 桶与 challenge/token 互相挤占 | 高频轮询客户端触发 429 | 可逆 | 评估：IPLimit=200/60s（已放宽档）；register 低频（装机一次）；Record 仅成功/403 计数 |
| R4 | server 5min 读窗仍不够极端慢上传 | 大文件上传超时断 | 可逆 | 挂起：客户端有 tus 分片续传自愈；触发器=ECS 实测超时报告再调值 |
| R5 | h2 反代启用后 WriteTimeout 杀 WS | 长连接断 | 可逆 | 挂起项②触发器：反代协议变更复核 |
| R6 | 集成测试在 CI 才首跑（本地无 PG） | 缺陷逃逸到 CI | 可逆 | 挂起项①：CI-deferred 分层如实声明；断言集已全写在测试内 |

## 技能消费裁定（工序 4 彩排后编排者回写，2026-10-02）

彩排回收检查：Phase 1 零组件名泄漏（G8 隔离 ✓）；建议表覆盖 T1-T3+收口全任务 ✓；全局清单建议附 description 摘录 ✓；弃用两条带理由 ✓；预分配席位在场（coder/code-reviewer/plan-reviewer）✓。Phase 1 有效发现 14 项全处置（ledger 定义/G6§2.1 残留矛盾/204-200 双值/版本头形态/clientIP 格式/合并保字段纪律/RED 停止指令/port-1 自释/调用点唯一性 grep/基线绿预检/直提 main 明示/imports 基线/九调用点零误伤依据/gate 文件不提交）。

| 组件 | 裁定 | 适用面 | 理由 |
|---|---|---|---|
| executing-plans | **采用** | 全任务执行框架（受阻即停不猜=彩排悬点的处置纪律） | 偏离备案：worktree/branch 子步被「直提 main + 用户自主决策授权」取代 |
| test-driven-development | **采用（范围收缩）** | T1 单元面完整 RED→GREEN；T2 收缩为「测试先写+断言集完整」 | 集成面本地无 PG——G2 挂起项①已折叠授权 CI-deferred，禁虚称红绿 |
| verification-before-completion | **采用** | 各任务验证期望 + 收口（「vet integration 编译过 ≠ 测试跑过」分层的执行器） | evidence before assertions |
| code-review | **采用** | 收口 BASE..HEAD 双轴（Spec 轴=契约矩阵/Review Focus/G1；Standards 轴=码表纪律等） | ML 收尾钦定 |
| flash-model-code-discipline | **采用** | T1-T3 全部编辑（纪律 1/3/5：读验改/模式复用先读实现/两层锚；T3 整替丢字段风险直接防线） | 全量注入 |
| security-review | **采用（review-only，限 T2）** | T2 审读阶段：§7 Rate Limiting checklist 复核「免鉴权面收口完备性」（register 是否最后一个无闸免鉴权路由） | 彩排裁定；implement 期零增量（D2 已逐字落码） |
| security-review（T1/T3 席） | **弃用** | — | T1：body-cap 决策已逐字落码零增量，栈示例不匹配；T3：十节 checklist 无 http.Server 超时/慢连接节，能力交集空 |
