//go:build integration

// 设备自管理端点（me GET/PATCH/DELETE）集成测试：需真实 PG（DATABASE_URL 未设时
// skip，本地属预期；CI integration job 真跑）。复用 devices_integration_test.go
// 的 newIntegrationServer/deviceKey/postJSON/expectCode/cleanupDevice。
package httpapi_test

import (
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

// registerAndGetToken 走 register→challenge→token 全链，返回 device_id 与有效
// Bearer token（me 各用例的前置通路；私钥仅存 key 内，F8）。
func registerAndGetToken(t *testing.T, ts *httptest.Server, key deviceKey, name string) (string, string) {
	t.Helper()
	code, reg := postJSON(t, ts, "/api/v1/devices/register", map[string]any{
		"public_key": key.pubB64, "platform": "windows", "name": name,
	})
	expectCode(t, code, http.StatusOK, reg)
	deviceID := reg["device_id"].(string)
	code, ch := postJSON(t, ts, "/api/v1/devices/auth/challenge", map[string]any{"device_id": deviceID})
	expectCode(t, code, http.StatusOK, ch)
	nonce := ch["nonce"].(string)
	code, tok := postJSON(t, ts, "/api/v1/devices/auth/token", map[string]any{
		"device_id": deviceID, "nonce": nonce, "signature": key.signNonce(t, nonce),
	})
	expectCode(t, code, http.StatusOK, tok)
	return deviceID, tok["device_token"].(string)
}

// authedJSON 发送带 Bearer 的任意方法请求；body 原样发送（空串 = 无体），
// 响应解码为通用对象（DELETE {} 解码为空 map）。
func authedJSON(t *testing.T, ts *httptest.Server, method, path, token, body string) (int, map[string]any) {
	t.Helper()
	var rd io.Reader
	if body != "" {
		rd = strings.NewReader(body)
	}
	req, err := http.NewRequest(method, ts.URL+path, rd)
	if err != nil {
		t.Fatalf("NewRequest: %v", err)
	}
	req.Header.Set("Authorization", "Bearer "+token)
	if body != "" {
		req.Header.Set("Content-Type", "application/json")
	}
	resp, err := ts.Client().Do(req)
	if err != nil {
		t.Fatalf("%s %s: %v", method, path, err)
	}
	defer func() { _ = resp.Body.Close() }()
	var out map[string]any
	if err := json.NewDecoder(resp.Body).Decode(&out); err != nil {
		t.Fatalf("%s %s body not JSON: %v", method, path, err)
	}
	return resp.StatusCode, out
}

// expectMeShape GET 响应形状逐字断言：恰 5 字段（键集 = 端点表，多一字段即失败）。
func expectMeShape(t *testing.T, me map[string]any, deviceID, name, platform string, paused bool) {
	t.Helper()
	want := []string{"device_id", "name", "platform", "receiving_paused", "created_at"}
	if len(me) != len(want) {
		t.Fatalf("me has %d fields (%v), want exactly %d", len(me), me, len(want))
	}
	for _, k := range want {
		if _, ok := me[k]; !ok {
			t.Fatalf("me missing field %q (body: %v)", k, me)
		}
	}
	if me["device_id"] != deviceID {
		t.Errorf("device_id = %v, want %v", me["device_id"], deviceID)
	}
	if me["name"] != name {
		t.Errorf("name = %v, want %q", me["name"], name)
	}
	if me["platform"] != platform {
		t.Errorf("platform = %v, want %q", me["platform"], platform)
	}
	if me["receiving_paused"] != paused {
		t.Errorf("receiving_paused = %v, want %v", me["receiving_paused"], paused)
	}
	if _, err := time.Parse(time.RFC3339, me["created_at"].(string)); err != nil {
		t.Errorf("created_at not RFC3339: %v", err)
	}
	// 契约 §2.4：RFC 3339 UTC（Z 后缀）——pgx 从 timestamptz 扫出的 time 落
	// time.Local，服务端不归一的话在非 UTC 时区主机（如 Task 7 的 ecs-prod）
	// 会输出 +08:00 形态违约
	if !strings.HasSuffix(me["created_at"].(string), "Z") {
		t.Errorf("created_at = %q, want UTC Z suffix", me["created_at"])
	}
}

// TestMeGetShape 步骤②-1：GET /me 形状逐字（5 字段 + 值与注册态一致）。
func TestMeGetShape(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)
	deviceID, token := registerAndGetToken(t, ts, key, "me-shape")
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	code, me := authedJSON(t, ts, http.MethodGet, "/api/v1/devices/me", token, "")
	expectCode(t, code, http.StatusOK, me)
	expectMeShape(t, me, deviceID, "me-shape", "windows", false)
}

// TestMePatchName 步骤②-2：PATCH name 生效（响应同 GET 形状 + GET 复查落库，
// 未动字段 platform/receiving_paused 保持）。
func TestMePatchName(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)
	deviceID, token := registerAndGetToken(t, ts, key, "before-rename")
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	code, patched := authedJSON(t, ts, http.MethodPatch, "/api/v1/devices/me", token,
		`{"name":"after-rename"}`)
	expectCode(t, code, http.StatusOK, patched)
	expectMeShape(t, patched, deviceID, "after-rename", "windows", false)

	code, me := authedJSON(t, ts, http.MethodGet, "/api/v1/devices/me", token, "")
	expectCode(t, code, http.StatusOK, me)
	expectMeShape(t, me, deviceID, "after-rename", "windows", false)
}

// TestMePatchReceivingPaused 步骤②-3：PATCH receiving_paused 生效且可逆，
// name 未动字段保持。
func TestMePatchReceivingPaused(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)
	deviceID, token := registerAndGetToken(t, ts, key, "pause-toggle")
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	code, patched := authedJSON(t, ts, http.MethodPatch, "/api/v1/devices/me", token,
		`{"receiving_paused":true}`)
	expectCode(t, code, http.StatusOK, patched)
	expectMeShape(t, patched, deviceID, "pause-toggle", "windows", true)

	code, me := authedJSON(t, ts, http.MethodGet, "/api/v1/devices/me", token, "")
	expectCode(t, code, http.StatusOK, me)
	expectMeShape(t, me, deviceID, "pause-toggle", "windows", true)

	// 可逆：true → false 落库复查
	code, patched = authedJSON(t, ts, http.MethodPatch, "/api/v1/devices/me", token,
		`{"receiving_paused":false}`)
	expectCode(t, code, http.StatusOK, patched)
	if patched["receiving_paused"] != false {
		t.Errorf("receiving_paused = %v, want false after revert", patched["receiving_paused"])
	}
}

// TestMePatchValidationOverWire 步骤②-4：空体 / 两字段全缺 / 未知字段 /
// null 视同未出现（plan 裁定）经全栈（路由+中间件+handler）一律 400 VALIDATION_FAILED。
func TestMePatchValidationOverWire(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)
	deviceID, token := registerAndGetToken(t, ts, key, "patch-validation")
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	cases := []struct {
		name string
		body string
	}{
		{"empty body", ``},
		{"all missing", `{}`},
		{"name null counts as absent", `{"name":null}`},
		{"unknown field", `{"bogus":true}`},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			code, body := authedJSON(t, ts, http.MethodPatch, "/api/v1/devices/me", token, tc.body)
			expectCode(t, code, http.StatusBadRequest, body)
			if body["error"] != "VALIDATION_FAILED" {
				t.Errorf("error = %v, want VALIDATION_FAILED", body["error"])
			}
		})
	}
}

// TestMeDeleteRevokesToken 步骤②-5：DELETE 200 {} → 旧 token 再访问 /me
// 401 DEVICE_AUTH_FAILED（F6：中间件每请求校验 devices.revoked_at）。
func TestMeDeleteRevokesToken(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)
	deviceID, token := registerAndGetToken(t, ts, key, "delete-me")
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	// 前置：token 先可用（排除「token 本来就坏」的假阳性）
	code, me := authedJSON(t, ts, http.MethodGet, "/api/v1/devices/me", token, "")
	expectCode(t, code, http.StatusOK, me)

	code, del := authedJSON(t, ts, http.MethodDelete, "/api/v1/devices/me", token, "")
	expectCode(t, code, http.StatusOK, del)
	if len(del) != 0 {
		t.Errorf("DELETE body = %v, want empty object {}", del)
	}

	code, body := authedJSON(t, ts, http.MethodGet, "/api/v1/devices/me", token, "")
	expectCode(t, code, http.StatusUnauthorized, body)
	if body["error"] != "DEVICE_AUTH_FAILED" {
		t.Errorf("error = %v, want DEVICE_AUTH_FAILED", body["error"])
	}
}

// TestMeDeleteReregisterSameDeviceID 步骤②-6（SEC-02 新语义）：解绑→重注册不复活——
// 同公钥重注册 = 403 DEVICE_REVOKED（upsert 不再重置 revoked_at、不签发 nonce），
// 行 device_id 不变、revoked_at 存续，challenge 被吊销拦截 401。
func TestMeDeleteReregisterSameDeviceID(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)
	deviceID, token := registerAndGetToken(t, ts, key, "rebind-loop")
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	code, _ := authedJSON(t, ts, http.MethodDelete, "/api/v1/devices/me", token, "")
	expectCode(t, code, http.StatusOK, map[string]any{})

	code, reg := postJSON(t, ts, "/api/v1/devices/register", map[string]any{
		"public_key": key.pubB64, "platform": "windows", "name": "rebind-loop",
	})
	expectCode(t, code, http.StatusForbidden, reg)
	if reg["error"] != "DEVICE_REVOKED" {
		t.Fatalf("re-register error = %v, want DEVICE_REVOKED", reg["error"])
	}

	// 行不变量：device_id 不变、revoked_at 存续（吊销不因重注册解除）
	var revokedAt *time.Time
	if err := pool.QueryRow(context.Background(),
		`SELECT revoked_at FROM devices WHERE device_id = $1`, deviceID).Scan(&revokedAt); err != nil {
		t.Fatalf("query revoked_at: %v", err)
	}
	if revokedAt == nil {
		t.Fatal("revoked_at = NULL after re-register, want non-NULL")
	}

	// challenge 被吊销拦截：401 DEVICE_AUTH_FAILED（新语义闭环终点）
	code, ch := postJSON(t, ts, "/api/v1/devices/auth/challenge", map[string]any{
		"device_id": deviceID,
	})
	expectCode(t, code, http.StatusUnauthorized, ch)
	if ch["error"] != "DEVICE_AUTH_FAILED" {
		t.Fatalf("challenge error = %v, want DEVICE_AUTH_FAILED", ch["error"])
	}
}
