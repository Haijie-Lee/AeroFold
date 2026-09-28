//go:build integration

// 限流接线集成测试：需真实 PG（本地无 PG，CI integration job 真跑）。
// 覆盖 brief 步骤④锁定实录链与 IP 维触发（Task 6 challenge/token 接线）。
package httpapi_test

import (
	"bytes"
	"context"
	"crypto/ed25519"
	"encoding/base64"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"strconv"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/auth"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// postJSONAsIP 与 postJSON 同形，但以 X-Forwarded-For 指定固定限流主体（A2 取法：
// 首跳优先）——IP 维触发测试需要同桶累计；TESTNET-3 段与 postJSON 自动注入的
// TESTNET-2 唯一主体（198.51.100.x）跨二进制天然隔离。
func postJSONAsIP(t *testing.T, ts *httptest.Server, path string, body any, ip string) (int, map[string]any) {
	t.Helper()
	raw, err := json.Marshal(body)
	if err != nil {
		t.Fatalf("marshal: %v", err)
	}
	req, err := http.NewRequest(http.MethodPost, ts.URL+path, bytes.NewReader(raw))
	if err != nil {
		t.Fatalf("new request: %v", err)
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("X-Forwarded-For", ip)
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

// wrongSig 对错误内容签名（格式合法、验签必败 → 401 路径计入 device 失败数）。
func wrongSig(t *testing.T, k deviceKey, nonce string) string {
	t.Helper()
	bogus := ed25519.Sign(k.priv, []byte(auth.CanonicalNoncePrefix+"wrong:"+nonce))
	return base64.StdEncoding.EncodeToString(bogus)
}

// cleanupIPSubject 按 IP 主体清限流表（auth_attempts/lockouts 均无外键）：
// TestIPLimitTriggers429 用固定主体，跨运行残留会使 IP 桶计数虚高（终审 B 项）。
func cleanupIPSubject(t *testing.T, pool *store.Pool, ip string) {
	t.Helper()
	ctx := context.Background()
	if _, err := pool.Exec(ctx,
		`DELETE FROM auth_attempts WHERE subject_kind = 'ip' AND subject = $1`, ip); err != nil {
		t.Logf("cleanup auth_attempts: %v", err)
	}
	if _, err := pool.Exec(ctx,
		`DELETE FROM lockouts WHERE subject_kind = 'ip' AND subject = $1`, ip); err != nil {
		t.Logf("cleanup lockouts: %v", err)
	}
}

// challenge 换一个新 nonce（成功挑战计入 IP 维；device 维不受挑战影响）。
func challenge(t *testing.T, ts *httptest.Server, deviceID string) string {
	t.Helper()
	code, ch := postJSON(t, ts, "/api/v1/devices/auth/challenge", map[string]any{"device_id": deviceID})
	expectCode(t, code, http.StatusOK, ch)
	return ch["nonce"].(string)
}

// TestDeviceLockoutChain 锁定实录链（brief 步骤④逐条）：同一 60s 窗口内 5 次错签
// （各自 401）→ 第 6 次 429 RATE_LIMITED 且 details.retry_after_seconds > 0 →
// 锁内正确签名也 429 → SQLDB 回拨 lockouts.until → 正确签名恢复 200。
// 第 5 次失败请求本身 401，锁自下一请求 Check 生效（R-RATELIMIT-SURFACE）。
func TestDeviceLockoutChain(t *testing.T) {
	dsn := os.Getenv("DATABASE_URL")
	if dsn == "" {
		t.Skip("DATABASE_URL not set")
	}
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)

	code, reg := postJSON(t, ts, "/api/v1/devices/register", map[string]any{
		"public_key": key.pubB64, "platform": "windows", "name": "lockchain",
	})
	expectCode(t, code, http.StatusOK, reg)
	deviceID := reg["device_id"].(string)
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	// 5 次错签：每次先 challenge（200），token 回 401
	for i := 0; i < 5; i++ {
		nonce := challenge(t, ts, deviceID)
		code, body := postJSON(t, ts, "/api/v1/devices/auth/token", map[string]any{
			"device_id": deviceID, "nonce": nonce, "signature": wrongSig(t, key, nonce),
		})
		expectCode(t, code, http.StatusUnauthorized, body)
		if body["error"] != "DEVICE_AUTH_FAILED" {
			t.Fatalf("attempt #%d error = %v, want DEVICE_AUTH_FAILED", i+1, body["error"])
		}
	}

	// 第 6 次：device 维 lockouts 命中 → 429，retry_after_seconds = until-now（≈900s）
	nonce := challenge(t, ts, deviceID)
	code, body := postJSON(t, ts, "/api/v1/devices/auth/token", map[string]any{
		"device_id": deviceID, "nonce": nonce, "signature": wrongSig(t, key, nonce),
	})
	if code != http.StatusTooManyRequests {
		t.Fatalf("6th attempt status = %d, want 429 (body: %v)", code, body)
	}
	if body["error"] != "RATE_LIMITED" {
		t.Fatalf("6th attempt error = %v, want RATE_LIMITED", body["error"])
	}
	details, _ := body["details"].(map[string]any)
	secs, ok := details["retry_after_seconds"].(float64)
	if !ok || secs <= 0 || secs > 900 {
		t.Fatalf("retry_after_seconds = %v, want int in (0, 900]", details["retry_after_seconds"])
	}

	// 锁内正确签名同样 429（Check 先于验签，nonce 不被烧）
	nonce = challenge(t, ts, deviceID)
	code, body = postJSON(t, ts, "/api/v1/devices/auth/token", map[string]any{
		"device_id": deviceID, "nonce": nonce, "signature": key.signNonce(t, nonce),
	})
	if code != http.StatusTooManyRequests || body["error"] != "RATE_LIMITED" {
		t.Fatalf("correct signature while locked = %d %v, want 429 RATE_LIMITED", code, body)
	}

	// 回拨 until（测试直连 SQLDB()，等价锁自然滑出）→ 正确签名恢复 200
	db, err := pool.SQLDB()
	if err != nil {
		t.Fatalf("SQLDB: %v", err)
	}
	defer func() { _ = db.Close() }()
	if _, err := db.Exec(`UPDATE lockouts SET until = $1 WHERE subject_kind = 'device' AND subject = $2`,
		time.Now().UTC().Add(-time.Second), deviceID); err != nil {
		t.Fatalf("rollback until: %v", err)
	}

	nonce = challenge(t, ts, deviceID)
	code, body = postJSON(t, ts, "/api/v1/devices/auth/token", map[string]any{
		"device_id": deviceID, "nonce": nonce, "signature": key.signNonce(t, nonce),
	})
	expectCode(t, code, http.StatusOK, body)
	if body["token_type"] != "Bearer" {
		t.Errorf("token_type = %v, want Bearer", body["token_type"])
	}
}

// TestIPLimitTriggers429 IP 维触发：同 XFF 主体的 IPLimit 次挑战（成功也全计数）各自
// 200 → 第 IPLimit+1 次 429，retry_after_seconds = BackoffSteps[min(IPLimit,4)] = 60。
func TestIPLimitTriggers429(t *testing.T) {
	if os.Getenv("DATABASE_URL") == "" {
		t.Skip("DATABASE_URL not set")
	}
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)

	code, reg := postJSON(t, ts, "/api/v1/devices/register", map[string]any{
		"public_key": key.pubB64, "platform": "windows", "name": "iplimit",
	})
	expectCode(t, code, http.StatusOK, reg)
	deviceID := reg["device_id"].(string)
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	const ip = "203.0.113.66"
	// 固定主体跨运行清理：残留计数会让下一运行的触发点漂移（终审 B 项）
	t.Cleanup(func() { cleanupIPSubject(t, pool, ip) })
	for i := 0; i < ratelimit.IPLimit; i++ {
		code, body := postJSONAsIP(t, ts, "/api/v1/devices/auth/challenge", map[string]any{"device_id": deviceID}, ip)
		if code != http.StatusOK {
			t.Fatalf("challenge #%d status = %d, want 200 (body: %v)", i+1, code, body)
		}
	}
	code, body := postJSONAsIP(t, ts, "/api/v1/devices/auth/challenge", map[string]any{"device_id": deviceID}, ip)
	if code != http.StatusTooManyRequests || body["error"] != "RATE_LIMITED" {
		t.Fatalf("challenge beyond IPLimit = %d %v, want 429 RATE_LIMITED", code, body)
	}
	details, _ := body["details"].(map[string]any)
	if secs, _ := details["retry_after_seconds"].(float64); int(secs) != 60 {
		t.Fatalf("retry_after_seconds = %v, want 60 (BackoffSteps top)", details["retry_after_seconds"])
	}

	// 其他 IP 主体不受该桶影响：postJSON 自动注入另一唯一主体，挑战照常 200
	code, body = postJSON(t, ts, "/api/v1/devices/auth/challenge", map[string]any{"device_id": deviceID})
	expectCode(t, code, http.StatusOK, body)
}

// ─── KI-008 关闭断言（U-C-01 T1）：验签前 401 四分支计 IP 维 ───
// 计数推导（四处共用）：challenge 走 postJSON 进程内唯一 XFF（计数落各自唯一桶，
// 不污染固定主体）；固定桶每轮恰得 1 条 Record(false)。N=ratelimit.IPLimit
// 次 401 后，下一次请求 Check 窗口计数 ≥ IPLimit → 429 RATE_LIMITED——与
// TestIPLimitTriggers429 同构，只是每次响应为 401（修复前 401 不留痕，超限后仍 401）。
// F-11：每轮先 challenge 取新鲜 nonce（nonce 单次即烧）；message 逐字断言防分支混打。

// TestChallenge401CountsTowardIPLimit challenge 401 分支（device 查无/revoked）。
func TestChallenge401CountsTowardIPLimit(t *testing.T) {
	if os.Getenv("DATABASE_URL") == "" {
		t.Skip("DATABASE_URL not set")
	}
	ts, pool := newIntegrationServer(t)

	const ip = "203.0.113.70"
	t.Cleanup(func() { cleanupIPSubject(t, pool, ip) })
	for i := 0; i < ratelimit.IPLimit; i++ {
		code, body := postJSONAsIP(t, ts, "/api/v1/devices/auth/challenge",
			map[string]any{"device_id": "dev_doesnotexist0000000000"}, ip)
		if code != http.StatusUnauthorized {
			t.Fatalf("challenge #%d status = %d, want 401 (body: %v)", i+1, code, body)
		}
		if body["message"] != "device not found or revoked" {
			t.Fatalf("challenge #%d message = %v, want exact branch message", i+1, body["message"])
		}
	}
	code, body := postJSONAsIP(t, ts, "/api/v1/devices/auth/challenge",
		map[string]any{"device_id": "dev_doesnotexist0000000000"}, ip)
	if code != http.StatusTooManyRequests || body["error"] != "RATE_LIMITED" {
		t.Fatalf("challenge beyond IPLimit = %d %v, want 429 RATE_LIMITED", code, body)
	}
}

// TestTokenNonceInvalidCountsTowardIPLimit token 分支①「nonce invalid or consumed」
// （Consume 失败，验签前）：乱数 nonce 每轮唯一，逐轮真实落本分支。
func TestTokenNonceInvalidCountsTowardIPLimit(t *testing.T) {
	if os.Getenv("DATABASE_URL") == "" {
		t.Skip("DATABASE_URL not set")
	}
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)

	code, reg := postJSON(t, ts, "/api/v1/devices/register", map[string]any{
		"public_key": key.pubB64, "platform": "windows", "name": "ki008-nonce",
	})
	expectCode(t, code, http.StatusOK, reg)
	deviceID := reg["device_id"].(string)
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	const ip = "203.0.113.71"
	t.Cleanup(func() { cleanupIPSubject(t, pool, ip) })
	for i := 0; i < ratelimit.IPLimit; i++ {
		_ = challenge(t, ts, deviceID) // F-11：每轮必取（本分支虽不需要，保持三 token 用例同构防漂移）
		code, body := postJSONAsIP(t, ts, "/api/v1/devices/auth/token", map[string]any{
			"device_id": deviceID,
			"nonce":     "ki008-bogus-" + strconv.Itoa(i),
			"signature": wrongSig(t, key, "ki008"),
		}, ip)
		if code != http.StatusUnauthorized {
			t.Fatalf("token #%d status = %d, want 401 (body: %v)", i+1, code, body)
		}
		if body["message"] != "nonce invalid or consumed" {
			t.Fatalf("token #%d message = %v, want nonce invalid or consumed", i+1, body["message"])
		}
	}
	code, body := postJSONAsIP(t, ts, "/api/v1/devices/auth/token", map[string]any{
		"device_id": deviceID, "nonce": "ki008-bogus-final", "signature": wrongSig(t, key, "ki008"),
	}, ip)
	if code != http.StatusTooManyRequests || body["error"] != "RATE_LIMITED" {
		t.Fatalf("token beyond IPLimit = %d %v, want 429 RATE_LIMITED", code, body)
	}
}

// TestTokenDeviceNotFoundCountsTowardIPLimit token 分支②「device not found or revoked」：
// 真实 nonce（A 换得）+ 不存在 device_id——Consume 成功烧 nonce 后查无设备。
func TestTokenDeviceNotFoundCountsTowardIPLimit(t *testing.T) {
	if os.Getenv("DATABASE_URL") == "" {
		t.Skip("DATABASE_URL not set")
	}
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)

	code, reg := postJSON(t, ts, "/api/v1/devices/register", map[string]any{
		"public_key": key.pubB64, "platform": "windows", "name": "ki008-nodev",
	})
	expectCode(t, code, http.StatusOK, reg)
	deviceID := reg["device_id"].(string)
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	const ip = "203.0.113.72"
	t.Cleanup(func() { cleanupIPSubject(t, pool, ip) })
	for i := 0; i < ratelimit.IPLimit; i++ {
		nonce := challenge(t, ts, deviceID) // F-11：nonce 单次即烧，逐轮取新
		code, body := postJSONAsIP(t, ts, "/api/v1/devices/auth/token", map[string]any{
			"device_id": "dev_doesnotexist0000000000", "nonce": nonce,
			"signature": key.signNonce(t, nonce),
		}, ip)
		if code != http.StatusUnauthorized {
			t.Fatalf("token #%d status = %d, want 401 (body: %v)", i+1, code, body)
		}
		if body["message"] != "device not found or revoked" {
			t.Fatalf("token #%d message = %v, want device not found or revoked", i+1, body["message"])
		}
	}
	nonce := challenge(t, ts, deviceID)
	code, body := postJSONAsIP(t, ts, "/api/v1/devices/auth/token", map[string]any{
		"device_id": "dev_doesnotexist0000000000", "nonce": nonce,
		"signature": key.signNonce(t, nonce),
	}, ip)
	if code != http.StatusTooManyRequests || body["error"] != "RATE_LIMITED" {
		t.Fatalf("token beyond IPLimit = %d %v, want 429 RATE_LIMITED", code, body)
	}
}

// TestTokenNonceOwnerMismatchCountsTowardIPLimit token 分支③「nonce does not belong
// to device」：A 换 nonce、以 B 的 device_id 提交——归属交叉核对 401。
func TestTokenNonceOwnerMismatchCountsTowardIPLimit(t *testing.T) {
	if os.Getenv("DATABASE_URL") == "" {
		t.Skip("DATABASE_URL not set")
	}
	ts, pool := newIntegrationServer(t)
	keyA := newDeviceKey(t)
	keyB := newDeviceKey(t)

	code, reg := postJSON(t, ts, "/api/v1/devices/register", map[string]any{
		"public_key": keyA.pubB64, "platform": "windows", "name": "ki008-owner-a",
	})
	expectCode(t, code, http.StatusOK, reg)
	deviceA := reg["device_id"].(string)
	t.Cleanup(func() { cleanupDevice(t, pool, deviceA) })
	code, reg = postJSON(t, ts, "/api/v1/devices/register", map[string]any{
		"public_key": keyB.pubB64, "platform": "windows", "name": "ki008-owner-b",
	})
	expectCode(t, code, http.StatusOK, reg)
	deviceB := reg["device_id"].(string)
	t.Cleanup(func() { cleanupDevice(t, pool, deviceB) })

	const ip = "203.0.113.73"
	t.Cleanup(func() { cleanupIPSubject(t, pool, ip) })
	for i := 0; i < ratelimit.IPLimit; i++ {
		nonce := challenge(t, ts, deviceA) // F-11：nonce owner 恒 A，逐轮取新
		code, body := postJSONAsIP(t, ts, "/api/v1/devices/auth/token", map[string]any{
			"device_id": deviceB, "nonce": nonce,
			"signature": keyA.signNonce(t, nonce),
		}, ip)
		if code != http.StatusUnauthorized {
			t.Fatalf("token #%d status = %d, want 401 (body: %v)", i+1, code, body)
		}
		if body["message"] != "nonce does not belong to device" {
			t.Fatalf("token #%d message = %v, want nonce does not belong to device", i+1, body["message"])
		}
	}
	nonce := challenge(t, ts, deviceA)
	code, body := postJSONAsIP(t, ts, "/api/v1/devices/auth/token", map[string]any{
		"device_id": deviceB, "nonce": nonce,
		"signature": keyA.signNonce(t, nonce),
	}, ip)
	if code != http.StatusTooManyRequests || body["error"] != "RATE_LIMITED" {
		t.Fatalf("token beyond IPLimit = %d %v, want 429 RATE_LIMITED", code, body)
	}
}
