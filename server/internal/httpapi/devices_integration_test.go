//go:build integration

// 设备注册与挑战-响应全链集成测试：需真实 PG（本地无 Docker/PG，CI integration job
// 注入 DATABASE_URL 真跑；DATABASE_URL 未设时 skip）。
package httpapi_test

import (
	"bytes"
	"context"
	"crypto/ed25519"
	"crypto/rand"
	"encoding/base64"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/allowlist"
	"github.com/Haijie-Lee/AeroFold/server/internal/audit"
	"github.com/Haijie-Lee/AeroFold/server/internal/auth"
	"github.com/Haijie-Lee/AeroFold/server/internal/history"
	"github.com/Haijie-Lee/AeroFold/server/internal/httpapi"
	"github.com/Haijie-Lee/AeroFold/server/internal/keys"
	"github.com/Haijie-Lee/AeroFold/server/internal/presence"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
)

// newIntegrationServer 组装真实栈：NewPool → Migrate → 随机 seed Signer → NewRouter → httptest。
func newIntegrationServer(t *testing.T) (*httptest.Server, *store.Pool) {
	t.Helper()
	dsn := os.Getenv("DATABASE_URL")
	if dsn == "" {
		t.Skip("DATABASE_URL not set") // CI 必设；本地无 PG 跳过属预期
	}
	ctx := context.Background()
	pool, err := store.NewPool(ctx, dsn)
	if err != nil {
		t.Fatalf("NewPool: %v", err)
	}
	t.Cleanup(pool.Close)

	db, err := pool.SQLDB()
	if err != nil {
		t.Fatalf("SQLDB: %v", err)
	}
	defer func() { _ = db.Close() }()
	if err := store.Migrate(ctx, db); err != nil {
		t.Fatalf("Migrate: %v", err)
	}

	seed := make([]byte, 32)
	if _, err := rand.Read(seed); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	signer, err := auth.NewSignerFromSeedB64(base64.StdEncoding.EncodeToString(seed))
	if err != nil {
		t.Fatalf("NewSignerFromSeedB64: %v", err)
	}
	// keys/audit 装配（Task 5）：pepper 用固定测试值（≥32B，与生产 env 无关）
	hasher := &keys.Hasher{Pepper: []byte("aerofold-integration-pepper-0123456789abcdef")}
	keySvc := &keys.Service{DB: pool, Hasher: hasher}
	auditor := &audit.Logger{DB: pool}
	// Limiter/allowlist 装配（Task 6）：限流 429 与白名单端点均依赖二者才挂载/生效
	limiter := &ratelimit.Limiter{DB: pool}
	allowSvc := &allowlist.Service{DB: pool}
	// History 注入（UR-01）：integration 自建 Router 不经 main.go——缺席则
	// /api/v1/history 在测试栈静默不挂载（生产接线盲区的测试侧镜像，彩排 F1）
	historySvc := &history.Service{DB: pool}
	// 会话三件注入（UR-05 补，main.go:266-272 生产判例同形）：/api/v1/sessions
	// 组挂载门槛 = Sessions/Hub/Presence 非 nil——缺席则整个会话路由组在测试栈
	// 不挂载，会话 HTTP 面全部落 chi 默认 404（completion 集成测试首打即暴露）。
	// presence.Redis 留空：completion 面不触 Redis，presence 端点不在本测试射程
	sessionSvc := &session.Service{DB: pool}
	hub := ws.NewHub()
	presenceSvc := &presence.Service{DB: pool}
	mux, err := httpapi.NewRouter(httpapi.Config{
		Version: "it-v1", Pool: pool, Signer: signer, Limiter: limiter,
		Keys: keySvc, Allowlist: allowSvc, Auditor: auditor, History: historySvc,
		Sessions: sessionSvc, Presence: presenceSvc, Hub: hub,
	})
	if err != nil {
		t.Fatalf("NewRouter: %v", err)
	}
	ts := httptest.NewServer(mux)
	t.Cleanup(ts.Close)
	return ts, pool
}

// deviceKey 一台设备的 ed25519 密钥对（私钥仅存测试内——F8 服务端只见公钥）。
type deviceKey struct {
	pubB64 string
	priv   ed25519.PrivateKey
	pub    ed25519.PublicKey
}

func newDeviceKey(t *testing.T) deviceKey {
	t.Helper()
	pub, priv, err := ed25519.GenerateKey(rand.Reader)
	if err != nil {
		t.Fatalf("GenerateKey: %v", err)
	}
	return deviceKey{
		pubB64: base64.StdEncoding.EncodeToString(pub),
		priv:   priv,
		pub:    pub,
	}
}

// testIPSeq postJSON 自动注入 XFF 主体的进程内递增序号（IP 维限流以首跳 XFF
// 为主体，A2）：每请求唯一主体使任何测试的限流计数互不共享——`go test ./...`
// 并行 package 二进制共用同一 DATABASE_URL 时亦无共享主体可互踩。
var testIPSeq int64

// nextTestIP 进程内唯一 TESTNET-2 地址（%250 防越段；即使回绕也无断言依赖
// 自动主体桶——唯一依赖桶态的 TestIPLimitTriggers429 用显式固定主体）。
func nextTestIP() string {
	n := atomic.AddInt64(&testIPSeq, 1)
	return "198.51.100." + strconv.Itoa(int(n)%250+1)
}

// postJSON 发 POST 并解码 JSON 响应；自动注入进程内唯一 XFF（见 testIPSeq），
// 与 ratelimit_test 的 TESTNET-3 固定主体（203.0.113.x）天然隔离。
func postJSON(t *testing.T, ts *httptest.Server, path string, body any) (int, map[string]any) {
	t.Helper()
	raw, err := json.Marshal(body)
	if err != nil {
		t.Fatalf("marshal: %v", err)
	}
	req, err := http.NewRequest(http.MethodPost, ts.URL+path, bytes.NewReader(raw))
	if err != nil {
		t.Fatalf("POST %s: %v", path, err)
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("X-Forwarded-For", nextTestIP())
	resp, err := ts.Client().Do(req)
	if err != nil {
		t.Fatalf("POST %s: %v", path, err)
	}
	defer func() { _ = resp.Body.Close() }()
	var out map[string]any
	if err := json.NewDecoder(resp.Body).Decode(&out); err != nil {
		t.Fatalf("POST %s body not JSON: %v", path, err)
	}
	return resp.StatusCode, out
}

func expectCode(t *testing.T, got, want int, body map[string]any) {
	t.Helper()
	if got != want {
		t.Fatalf("status = %d, want %d (body: %v)", got, want, body)
	}
}

// signNonce 用设备私钥对 CanonicalNonce（prefix+nonce UTF-8 字节）签名，返回 base64std。
func (k deviceKey) signNonce(t *testing.T, nonce string) string {
	t.Helper()
	sig := ed25519.Sign(k.priv, []byte(auth.CanonicalNoncePrefix+nonce))
	return base64.StdEncoding.EncodeToString(sig)
}

// cleanupDevice 按外键序清数据（receive_keys → device_auth_challenges → devices；
// key_audit_log 无外键但随 actor_device_id 一并清），幂等。
// auth_attempts/lockouts 同随 device 主体清（Task 6：限流表均无外键）。
func cleanupDevice(t *testing.T, pool *store.Pool, deviceID string) {
	t.Helper()
	ctx := context.Background()
	if _, err := pool.Exec(ctx, `DELETE FROM receive_keys WHERE device_id = $1`, deviceID); err != nil {
		t.Logf("cleanup receive_keys: %v", err)
	}
	if _, err := pool.Exec(ctx, `DELETE FROM key_audit_log WHERE actor_device_id = $1`, deviceID); err != nil {
		t.Logf("cleanup key_audit_log: %v", err)
	}
	if _, err := pool.Exec(ctx, `DELETE FROM device_auth_challenges WHERE device_id = $1`, deviceID); err != nil {
		t.Logf("cleanup challenges: %v", err)
	}
	if _, err := pool.Exec(ctx,
		`DELETE FROM auth_attempts WHERE subject_kind = 'device' AND subject = $1`, deviceID); err != nil {
		t.Logf("cleanup auth_attempts: %v", err)
	}
	if _, err := pool.Exec(ctx,
		`DELETE FROM lockouts WHERE subject_kind = 'device' AND subject = $1`, deviceID); err != nil {
		t.Logf("cleanup lockouts: %v", err)
	}
	if _, err := pool.Exec(ctx, `DELETE FROM devices WHERE device_id = $1`, deviceID); err != nil {
		t.Logf("cleanup device: %v", err)
	}
}

// TestFullChainRegisterChallengeToken 步骤①：register → challenge → token 全链 200，
// 逐字段钉响应形状（device_id 形态 / nonce 32B / expires_at RFC3339 / token_type Bearer）。
func TestFullChainRegisterChallengeToken(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)

	code, reg := postJSON(t, ts, "/api/v1/devices/register", map[string]any{
		"public_key": key.pubB64, "platform": "windows", "name": "it-device",
	})
	expectCode(t, code, http.StatusOK, reg)
	deviceID, _ := reg["device_id"].(string)
	serverNonce, _ := reg["server_nonce"].(string)
	if !strings.HasPrefix(deviceID, "dev_") || len(deviceID) != len("dev_")+22 {
		t.Fatalf("device_id = %q, want dev_+22 chars", deviceID)
	}
	if raw, err := base64.StdEncoding.DecodeString(serverNonce); err != nil || len(raw) != 32 {
		t.Fatalf("server_nonce not base64std(32B): err=%v len=%d", err, len(raw))
	}
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	code, ch := postJSON(t, ts, "/api/v1/devices/auth/challenge", map[string]any{"device_id": deviceID})
	expectCode(t, code, http.StatusOK, ch)
	nonce, _ := ch["nonce"].(string)
	if raw, err := base64.StdEncoding.DecodeString(nonce); err != nil || len(raw) != 32 {
		t.Fatalf("nonce not base64std(32B): err=%v", err)
	}
	if _, err := time.Parse(time.RFC3339, ch["expires_at"].(string)); err != nil {
		t.Fatalf("expires_at not RFC3339: %v", err)
	}

	code, tok := postJSON(t, ts, "/api/v1/devices/auth/token", map[string]any{
		"device_id": deviceID, "nonce": nonce, "signature": key.signNonce(t, nonce),
	})
	expectCode(t, code, http.StatusOK, tok)
	if tok["token_type"] != "Bearer" {
		t.Errorf("token_type = %v, want Bearer", tok["token_type"])
	}
	if dt, _ := tok["device_token"].(string); dt == "" {
		t.Error("device_token empty")
	}
	if _, err := time.Parse(time.RFC3339, tok["expires_at"].(string)); err != nil {
		t.Fatalf("expires_at not RFC3339: %v", err)
	}
}

// TestNonceReplayRejected 步骤②：同一 nonce 第二次 token 必须 401（F3/F4 原子一次性）。
func TestNonceReplayRejected(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)

	code, reg := postJSON(t, ts, "/api/v1/devices/register", map[string]any{
		"public_key": key.pubB64, "platform": "windows", "name": "replay",
	})
	expectCode(t, code, http.StatusOK, reg)
	deviceID := reg["device_id"].(string)
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	code, ch := postJSON(t, ts, "/api/v1/devices/auth/challenge", map[string]any{"device_id": deviceID})
	expectCode(t, code, http.StatusOK, ch)
	nonce := ch["nonce"].(string)

	tokReq := map[string]any{"device_id": deviceID, "nonce": nonce, "signature": key.signNonce(t, nonce)}
	code, tok := postJSON(t, ts, "/api/v1/devices/auth/token", tokReq)
	expectCode(t, code, http.StatusOK, tok)

	code, body := postJSON(t, ts, "/api/v1/devices/auth/token", tokReq)
	expectCode(t, code, http.StatusUnauthorized, body)
	if body["error"] != "DEVICE_AUTH_FAILED" {
		t.Errorf("replay error = %v, want DEVICE_AUTH_FAILED", body["error"])
	}
}

// TestTamperedSignatureRejected 步骤③：对错误内容签名的 token 请求必须 401。
func TestTamperedSignatureRejected(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)

	code, reg := postJSON(t, ts, "/api/v1/devices/register", map[string]any{
		"public_key": key.pubB64, "platform": "windows", "name": "tamper",
	})
	expectCode(t, code, http.StatusOK, reg)
	deviceID := reg["device_id"].(string)
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	code, ch := postJSON(t, ts, "/api/v1/devices/auth/challenge", map[string]any{"device_id": deviceID})
	expectCode(t, code, http.StatusOK, ch)
	nonce := ch["nonce"].(string)

	// 签名串换成 prefix+另一 nonce——内容与挑战不符即验签失败
	bogus := ed25519.Sign(key.priv, []byte(auth.CanonicalNoncePrefix+"not-the-issued-nonce"))
	code, body := postJSON(t, ts, "/api/v1/devices/auth/token", map[string]any{
		"device_id": deviceID, "nonce": nonce,
		"signature": base64.StdEncoding.EncodeToString(bogus),
	})
	expectCode(t, code, http.StatusUnauthorized, body)
	if body["error"] != "DEVICE_AUTH_FAILED" {
		t.Errorf("tampered error = %v, want DEVICE_AUTH_FAILED", body["error"])
	}
}

// TestChallengeUnknownDevice 步骤④：不存在 device_id 的 challenge → 401（不泄露存在性）。
func TestChallengeUnknownDevice(t *testing.T) {
	ts, _ := newIntegrationServer(t)
	code, body := postJSON(t, ts, "/api/v1/devices/auth/challenge",
		map[string]any{"device_id": "dev_doesnotexist0000000000"})
	expectCode(t, code, http.StatusUnauthorized, body)
	if body["error"] != "DEVICE_AUTH_FAILED" {
		t.Errorf("error = %v, want DEVICE_AUTH_FAILED", body["error"])
	}
}

// TestRegisterIdempotent 步骤⑤：同公钥重注册 → device_id 不变 + 拿到新 nonce 可换新 token
// （幂等语义：platform/name 覆盖 + 新 nonce；SEC-02 起 revoked_at 不重置——
// 吊销态重注册走 403，见 TestRegisterRevokedNotRevived）。
func TestRegisterIdempotent(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)

	code, reg1 := postJSON(t, ts, "/api/v1/devices/register", map[string]any{
		"public_key": key.pubB64, "platform": "windows", "name": "first-name",
	})
	expectCode(t, code, http.StatusOK, reg1)
	deviceID := reg1["device_id"].(string)
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	code, reg2 := postJSON(t, ts, "/api/v1/devices/register", map[string]any{
		"public_key": key.pubB64, "platform": "macos", "name": "renamed",
	})
	expectCode(t, code, http.StatusOK, reg2)
	if reg2["device_id"] != deviceID {
		t.Fatalf("re-register device_id = %v, want same %v", reg2["device_id"], deviceID)
	}

	// 覆盖语义落库核对：platform/name 必须是第二次的值
	db, err := pool.SQLDB()
	if err != nil {
		t.Fatalf("SQLDB: %v", err)
	}
	defer func() { _ = db.Close() }()
	var platform, name string
	if err := db.QueryRowContext(context.Background(),
		`SELECT platform, name FROM devices WHERE device_id = $1`, deviceID).Scan(&platform, &name); err != nil {
		t.Fatalf("device row: %v", err)
	}
	if platform != "macos" || name != "renamed" {
		t.Errorf("platform/name = (%q,%q), want (macos,renamed)", platform, name)
	}

	// 新 nonce 可换新 token（fresh nonce 生命周期独立于重注册前）
	code, ch := postJSON(t, ts, "/api/v1/devices/auth/challenge", map[string]any{"device_id": deviceID})
	expectCode(t, code, http.StatusOK, ch)
	nonce := ch["nonce"].(string)
	code, tok := postJSON(t, ts, "/api/v1/devices/auth/token", map[string]any{
		"device_id": deviceID, "nonce": nonce, "signature": key.signNonce(t, nonce),
	})
	expectCode(t, code, http.StatusOK, tok)
}

// TestRegisterRevokedNotRevived SEC-S2：DELETE /me 自吊销后同 key 重注册不复活——
// 403 DEVICE_REVOKED、revoked_at 不重置、challenge 仍 401（吊销语义闭环）。
// registerAndGetToken/authedJSON 为 me_integration_test.go 同包实名辅助
// （register→challenge→token 全链前置通路 + Bearer 任意方法请求）。
func TestRegisterRevokedNotRevived(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)

	// ①② 首次注册 + challenge 签名换发 → device_id 与有效 Bearer token
	deviceID, token := registerAndGetToken(t, ts, key, "revoked-no-revive")
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	// ③ DELETE /me 自吊销 → 200 {}（me.go writeJSON struct{}{} 实文钉死）
	code, del := authedJSON(t, ts, http.MethodDelete, "/api/v1/devices/me", token, "")
	expectCode(t, code, http.StatusOK, del)
	if len(del) != 0 {
		t.Errorf("DELETE body = %v, want empty object {}", del)
	}

	// ④ 同 key 再 register → 403 DEVICE_REVOKED（不复活、不签发 nonce）
	code, body := postJSON(t, ts, "/api/v1/devices/register", map[string]any{
		"public_key": key.pubB64, "platform": "windows", "name": "revoked-no-revive",
	})
	expectCode(t, code, http.StatusForbidden, body)
	if body["error"] != "DEVICE_REVOKED" {
		t.Errorf("re-register error = %v, want DEVICE_REVOKED", body["error"])
	}

	// ⑤ 直查 DB：revoked_at 不被重注册重置（upsert SET 已无 revoked_at = NULL）
	var revokedAt *time.Time
	if err := pool.QueryRow(context.Background(),
		`SELECT revoked_at FROM devices WHERE device_id = $1`, deviceID).Scan(&revokedAt); err != nil {
		t.Fatalf("device row: %v", err)
	}
	if revokedAt == nil {
		t.Error("revoked_at is NULL after re-register, want non-NULL (revocation survives)")
	}

	// ⑥ challenge 该 device → 401 DEVICE_AUTH_FAILED（吊销语义闭环）
	code, ch := postJSON(t, ts, "/api/v1/devices/auth/challenge", map[string]any{"device_id": deviceID})
	expectCode(t, code, http.StatusUnauthorized, ch)
	if ch["error"] != "DEVICE_AUTH_FAILED" {
		t.Errorf("challenge error = %v, want DEVICE_AUTH_FAILED", ch["error"])
	}
}

// TestRegisterRateLimited SEC-S2：同 IP 超 IPLimit(200)/60s → 429 RATE_LIMITED。
// 形态=SQL 注入计数+单发验证+Cleanup 清账（对齐 pair_integration_test.go
// injectReceiverAttempts 注入先例；禁 201 连发实打——回环桶会污染后续测试）。
// 主体 = 无 XFF 直发时 clientIP(r) 的 RemoteAddr host（httptest 固定回环 127.0.0.1，
// helpers.go 取法）；Check 拒绝路径无 Record 点，桶计数不因本请求变化。
func TestRegisterRateLimited(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)
	const ip = "127.0.0.1"

	// 回环桶是全进程共享主体（pair/ws 测试注释同警），跨运行残留一并清（对齐
	// cleanupIPSubject 先例：auth_attempts/lockouts 均无外键）
	t.Cleanup(func() { cleanupIPSubject(t, pool, ip) })

	// ① 注入 IPLimit 行 ip/127.0.0.1（created_at=now-1s 恒在 60s 窗口内）
	for i := 0; i < ratelimit.IPLimit; i++ {
		if _, err := pool.Exec(context.Background(),
			`INSERT INTO auth_attempts (subject_kind, subject, ok, created_at) VALUES ('ip', $1, true, $2)`,
			ip, time.Now().UTC().Add(-time.Second)); err != nil {
			t.Fatalf("inject attempt #%d: %v", i+1, err)
		}
	}

	// ② 单发 register（合法体）→ 429 + RATE_LIMITED + details.retry_after_seconds ≥ 1
	raw, err := json.Marshal(map[string]any{
		"public_key": key.pubB64, "platform": "windows", "name": "register-rl",
	})
	if err != nil {
		t.Fatalf("marshal: %v", err)
	}
	req, err := http.NewRequest(http.MethodPost, ts.URL+"/api/v1/devices/register", bytes.NewReader(raw))
	if err != nil {
		t.Fatalf("new request: %v", err)
	}
	req.Header.Set("Content-Type", "application/json")
	// 刻意不设 X-Forwarded-For：限流主体必须经 clientIP 的 RemoteAddr 分支落到回环
	resp, err := ts.Client().Do(req)
	if err != nil {
		t.Fatalf("POST register: %v", err)
	}
	defer func() { _ = resp.Body.Close() }()
	var body map[string]any
	if err := json.NewDecoder(resp.Body).Decode(&body); err != nil {
		t.Fatalf("register body not JSON: %v", err)
	}
	if resp.StatusCode != http.StatusTooManyRequests {
		t.Fatalf("register status = %d, want 429 (body: %v)", resp.StatusCode, body)
	}
	if body["error"] != "RATE_LIMITED" {
		t.Errorf("error = %v, want RATE_LIMITED", body["error"])
	}
	details, _ := body["details"].(map[string]any)
	if secs, _ := details["retry_after_seconds"].(float64); secs < 1 {
		t.Errorf("retry_after_seconds = %v, want >= 1", details["retry_after_seconds"])
	}
}
