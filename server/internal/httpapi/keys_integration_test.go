//go:build integration

// 接收密钥端点集成测试（brief 步骤③清单 + plan Task 5）：需真实 PG（DATABASE_URL
// 未设时 skip——本地无 PG 属预期，CI integration job 真跑）。
// 复用 devices_integration_test.go 的 newIntegrationServer/registerAndGetToken/
// authedJSON/expectCode/cleanupDevice（fixture 已装配 Keys/Auditor）。
package httpapi_test

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/keys"
)

// authedRaw 带 Bearer 的请求，返回原始响应体字节（规则 H 负断言按子串扫描用）。
func authedRaw(t *testing.T, ts *httptest.Server, method, path, token, body string) (int, []byte) {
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
	raw, err := io.ReadAll(resp.Body)
	if err != nil {
		t.Fatalf("%s %s read body: %v", method, path, err)
	}
	return resp.StatusCode, raw
}

// createKey 便捷签发并断言 201，返回响应 map。
func createKey(t *testing.T, ts *httptest.Server, token, body string) map[string]any {
	t.Helper()
	code, resp := authedJSON(t, ts, http.MethodPost, "/api/v1/receive/keys", token, body)
	expectCode(t, code, http.StatusCreated, resp)
	return resp
}

// expectCrockford 断言串非空且全部落在 Crockford 字母表（无 I/L/O/U）。
func expectCrockford(t *testing.T, s string, chars int) {
	t.Helper()
	if len(s) != chars {
		t.Errorf("len = %d, want %d", len(s), chars)
	}
	const alphabet = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"
	for i := 0; i < len(s); i++ {
		if !strings.ContainsRune(alphabet, rune(s[i])) {
			t.Fatalf("char %q at %d not in Crockford alphabet (s=%q)", s[i], i, s)
		}
	}
}

// TestKeysCreateFixedShape 步骤③-1：fixed 生成 26 字符且响应体含 plaintext；
// 响应形状恰 5 字段；expires_at = NeverExpires 的 UTC Z 形态（parked 指针出口纪律）。
func TestKeysCreateFixedShape(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)
	deviceID, token := registerAndGetToken(t, ts, key, "keys-fixed-shape")
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	code, raw := authedRaw(t, ts, http.MethodPost, "/api/v1/receive/keys", token, `{"type":"fixed"}`)
	if code != http.StatusCreated {
		t.Fatalf("status = %d, want 201 (body: %s)", code, raw)
	}
	resp := mustDecodeJSON(t, raw)
	want := []string{"key_id", "type", "prefix", "plaintext", "expires_at"}
	if len(resp) != len(want) {
		t.Fatalf("create response has %d fields (%v), want exactly %d", len(resp), resp, len(want))
	}
	plain, _ := resp["plaintext"].(string)
	expectCrockford(t, plain, keys.FixedKeyChars)
	if resp["type"] != "fixed" {
		t.Errorf("type = %v, want fixed", resp["type"])
	}
	if prefix, _ := resp["prefix"].(string); prefix != plain[:4] {
		t.Errorf("prefix = %v, want first 4 chars %q", resp["prefix"], plain[:4])
	}
	keyID, _ := resp["key_id"].(string)
	if len(keyID) != len("key_")+22 || !strings.HasPrefix(keyID, "key_") {
		t.Errorf("key_id = %q, want key_+22", keyID)
	}
	// parked 指针：expires_at 出口必须 UTC Z 形态，且值即 NeverExpires 哨兵
	if got, _ := resp["expires_at"].(string); got != "9999-12-31T23:59:59Z" {
		t.Errorf("expires_at = %q, want NeverExpires RFC3339 UTC", got)
	}
}

// mustDecodeJSON 解码响应体为通用对象（失败即 Fatal）。
func mustDecodeJSON(t *testing.T, raw []byte) map[string]any {
	t.Helper()
	var m map[string]any
	if err := json.Unmarshal(raw, &m); err != nil {
		t.Fatalf("decode body %s: %v", raw, err)
	}
	return m
}

// TestKeysCreateTempTTLValidation temp ttl 规则（端点表请求体逐字）：缺省 600、
// 范围 60–3600、fixed 带 ttl_seconds → 400 VALIDATION_FAILED。
func TestKeysCreateTempTTLValidation(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)
	deviceID, token := registerAndGetToken(t, ts, key, "keys-ttl")
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	// 缺省 600：expires_at ≈ now+600s（全栈时钟），8 字符 plaintext
	code, raw := authedRaw(t, ts, http.MethodPost, "/api/v1/receive/keys", token, `{"type":"temp"}`)
	if code != http.StatusCreated {
		t.Fatalf("default temp status = %d, want 201 (%s)", code, raw)
	}
	resp := mustDecodeJSON(t, raw)
	expectCrockford(t, resp["plaintext"].(string), keys.TempKeyChars)
	exp, err := time.Parse(time.RFC3339, resp["expires_at"].(string))
	if err != nil {
		t.Fatalf("expires_at not RFC3339: %v", err)
	}
	if delta := time.Until(exp); delta > 605*time.Second || delta < 595*time.Second {
		t.Errorf("default ttl delta = %v, want ~600s", delta)
	}
	if !strings.HasSuffix(resp["expires_at"].(string), "Z") {
		t.Errorf("expires_at = %q, want UTC Z suffix", resp["expires_at"])
	}

	// 显式下界 60：expires_at ≈ now+60s
	code, raw = authedRaw(t, ts, http.MethodPost, "/api/v1/receive/keys", token, `{"type":"temp","ttl_seconds":60}`)
	if code != http.StatusCreated {
		t.Fatalf("ttl=60 status = %d, want 201 (%s)", code, raw)
	}
	resp = mustDecodeJSON(t, raw)
	exp, err = time.Parse(time.RFC3339, resp["expires_at"].(string))
	if err != nil {
		t.Fatalf("expires_at not RFC3339: %v", err)
	}
	if delta := time.Until(exp); delta > 65*time.Second || delta < 55*time.Second {
		t.Errorf("ttl=60 delta = %v, want ~60s", delta)
	}

	// 越界与非法组合 → 400 VALIDATION_FAILED
	for _, tc := range []struct {
		name, body string
	}{
		{"ttl below min", `{"type":"temp","ttl_seconds":59}`},
		{"ttl above max", `{"type":"temp","ttl_seconds":3601}`},
		{"ttl zero", `{"type":"temp","ttl_seconds":0}`},
		{"ttl negative", `{"type":"temp","ttl_seconds":-60}`},
		{"fixed with ttl", `{"type":"fixed","ttl_seconds":600}`},
		{"bogus type", `{"type":"bogus"}`},
		{"missing type", `{}`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			code, raw := authedRaw(t, ts, http.MethodPost, "/api/v1/receive/keys", token, tc.body)
			if code != http.StatusBadRequest {
				t.Fatalf("status = %d, want 400 (%s)", code, raw)
			}
			body := mustDecodeJSON(t, raw)
			if body["error"] != "VALIDATION_FAILED" {
				t.Errorf("error = %v, want VALIDATION_FAILED", body["error"])
			}
		})
	}
}

// TestKeysListRuleH 步骤③-2（规则 H）：GET 列表响应体不含 "plaintext" 与
// "key_hash" 子串；条目恰 7 字段；state 派生；rotated_from null。
func TestKeysListRuleH(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)
	deviceID, token := registerAndGetToken(t, ts, key, "keys-list-h")
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	createKey(t, ts, token, `{"type":"fixed"}`)
	createKey(t, ts, token, `{"type":"temp","ttl_seconds":600}`)

	code, raw := authedRaw(t, ts, http.MethodGet, "/api/v1/receive/keys", token, "")
	if code != http.StatusOK {
		t.Fatalf("status = %d, want 200 (%s)", code, raw)
	}
	// 规则 H 负断言按原始子串扫描（解码后的 map 查不到也防不住字段名泄露）
	for _, banned := range []string{"plaintext", "key_hash"} {
		if strings.Contains(string(raw), banned) {
			t.Errorf("list body leaks %q: %s", banned, raw)
		}
	}
	list := mustDecodeJSON(t, raw)
	items, ok := list["keys"].([]any)
	if !ok || len(items) != 2 {
		t.Fatalf("keys = %v, want 2 items", list["keys"])
	}
	if cursor, ok := list["cursor"].(string); !ok || cursor != "" {
		t.Errorf("cursor = %v, want empty string on sole page", list["cursor"])
	}
	for _, it := range items {
		m, _ := it.(map[string]any)
		want := []string{"key_id", "type", "prefix", "created_at", "expires_at", "state", "rotated_from"}
		if len(m) != len(want) {
			t.Fatalf("item has %d fields (%v), want exactly %d", len(m), m, len(want))
		}
		for _, k := range want {
			if _, ok := m[k]; !ok {
				t.Errorf("item missing field %q", k)
			}
		}
		if m["state"] != "active" {
			t.Errorf("state = %v, want active", m["state"])
		}
		if m["rotated_from"] != nil {
			t.Errorf("rotated_from = %v, want null for fresh key", m["rotated_from"])
		}
		if _, err := time.Parse(time.RFC3339, m["created_at"].(string)); err != nil {
			t.Errorf("created_at not RFC3339: %v", err)
		}
		if !strings.HasSuffix(m["created_at"].(string), "Z") || !strings.HasSuffix(m["expires_at"].(string), "Z") {
			t.Errorf("timestamps must be UTC Z form, got %v / %v", m["created_at"], m["expires_at"])
		}
	}
}

// TestKeysRotateGraceAndImmediate 步骤③-3：rotate 后 old state="grace"、
// immediate 后="revoked"；响应 key 内层含新 plaintext（形状逐字）。
func TestKeysRotateGraceAndImmediate(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)
	deviceID, token := registerAndGetToken(t, ts, key, "keys-rotate")
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	// 宽限轮换
	created := createKey(t, ts, token, `{"type":"fixed"}`)
	oldID, _ := created["key_id"].(string)
	code, resp := authedJSON(t, ts, http.MethodPost, "/api/v1/receive/keys/"+oldID+"/rotate", token, `{"immediate":false}`)
	expectCode(t, code, http.StatusOK, resp)
	newKey, ok := resp["key"].(map[string]any)
	if !ok {
		t.Fatalf("key = %v, want object", resp["key"])
	}
	oldKey, ok := resp["old_key"].(map[string]any)
	if !ok {
		t.Fatalf("old_key = %v, want object", resp["old_key"])
	}
	if len(newKey) != 5 {
		t.Errorf("key fields = %d (%v), want exactly 5 incl plaintext", len(newKey), newKey)
	}
	if _, ok := newKey["plaintext"].(string); !ok {
		t.Error("rotate response must carry fresh plaintext exactly once")
	}
	if len(oldKey) != 2 {
		t.Errorf("old_key fields = %d (%v), want exactly 2", len(oldKey), oldKey)
	}
	if oldKey["key_id"] != oldID {
		t.Errorf("old_key.key_id = %v, want %v", oldKey["key_id"], oldID)
	}
	if oldKey["state"] != "grace" {
		t.Errorf("old_key.state = %v, want grace", oldKey["state"])
	}

	// 立即轮换
	created2 := createKey(t, ts, token, `{"type":"fixed"}`)
	oldID2, _ := created2["key_id"].(string)
	code, resp2 := authedJSON(t, ts, http.MethodPost, "/api/v1/receive/keys/"+oldID2+"/rotate", token, `{"immediate":true}`)
	expectCode(t, code, http.StatusOK, resp2)
	oldKey2 := resp2["old_key"].(map[string]any)
	if oldKey2["state"] != "revoked" {
		t.Errorf("immediate old_key.state = %v, want revoked", oldKey2["state"])
	}
}

// TestKeysSixthFixedConflict 步骤③-5：第 6 把 fixed → 409 KEY_SLOT_LIMIT_REACHED。
func TestKeysSixthFixedConflict(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)
	deviceID, token := registerAndGetToken(t, ts, key, "keys-slots")
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	for i := 0; i < keys.FixedKeyMaxSlots; i++ {
		createKey(t, ts, token, `{"type":"fixed"}`)
	}
	code, resp := authedJSON(t, ts, http.MethodPost, "/api/v1/receive/keys", token, `{"type":"fixed"}`)
	expectCode(t, code, http.StatusConflict, resp)
	if resp["error"] != "KEY_SLOT_LIMIT_REACHED" {
		t.Errorf("error = %v, want KEY_SLOT_LIMIT_REACHED", resp["error"])
	}
	// temp 不受 fixed 槽位约束
	code, temp := authedJSON(t, ts, http.MethodPost, "/api/v1/receive/keys", token, `{"type":"temp","ttl_seconds":600}`)
	expectCode(t, code, http.StatusCreated, temp)
}

// TestKeysDeleteRevokeLifecycle DELETE 200 {} → 列表 state=revoked → 再删 403、
// rotate 已撤销 403、未知 id 403（KEY_INVALID）。
func TestKeysDeleteRevokeLifecycle(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)
	deviceID, token := registerAndGetToken(t, ts, key, "keys-delete")
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	created := createKey(t, ts, token, `{"type":"fixed"}`)
	keyID, _ := created["key_id"].(string)

	code, resp := authedJSON(t, ts, http.MethodDelete, "/api/v1/receive/keys/"+keyID, token, "")
	expectCode(t, code, http.StatusOK, resp)
	if len(resp) != 0 {
		t.Errorf("DELETE body = %v, want empty object {}", resp)
	}

	// 列表反映 revoked（派生态 F5）
	_, raw := authedRaw(t, ts, http.MethodGet, "/api/v1/receive/keys", token, "")
	if !strings.Contains(string(raw), `"state":"revoked"`) {
		t.Errorf("list should contain revoked state, got %s", raw)
	}

	// 再删 / 轮换已撤销 / 未知 id → 403 KEY_INVALID
	for _, tc := range []struct {
		name, method, path, body string
	}{
		{"re-delete", http.MethodDelete, "/api/v1/receive/keys/" + keyID, ""},
		{"rotate revoked", http.MethodPost, "/api/v1/receive/keys/" + keyID + "/rotate", `{"immediate":false}`},
		{"rotate unknown", http.MethodPost, "/api/v1/receive/keys/key_unknown000000000000/rotate", `{"immediate":true}`},
		{"delete unknown", http.MethodDelete, "/api/v1/receive/keys/key_unknown000000000000", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			code, body := authedJSON(t, ts, tc.method, tc.path, token, tc.body)
			expectCode(t, code, http.StatusForbidden, body)
			if body["error"] != "KEY_INVALID" {
				t.Errorf("error = %v, want KEY_INVALID", body["error"])
			}
		})
	}
}

// TestKeysUnauthenticated 步骤③补充：无 Bearer 访问 keys 组 → 401 DEVICE_AUTH_FAILED
// （端点表 Bearer 列，路由装配 auth.Middleware 兜底）。
func TestKeysUnauthenticated(t *testing.T) {
	ts, _ := newIntegrationServer(t)
	resp, err := ts.Client().Get(ts.URL + "/api/v1/receive/keys")
	if err != nil {
		t.Fatalf("GET: %v", err)
	}
	defer func() { _ = resp.Body.Close() }()
	if resp.StatusCode != http.StatusUnauthorized {
		t.Fatalf("status = %d, want 401", resp.StatusCode)
	}
	raw, _ := io.ReadAll(resp.Body)
	body := mustDecodeJSON(t, raw)
	if body["error"] != "DEVICE_AUTH_FAILED" {
		t.Errorf("error = %v, want DEVICE_AUTH_FAILED", body["error"])
	}
}

// TestKeysListBadCursor400 损坏游标（无逗号 / 带逗号坏时间戳）→ 400 VALIDATION_FAILED：
// 客户端可控输入（?cursor=…）不得触发 500（审查 Important-3）。
func TestKeysListBadCursor400(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)
	deviceID, token := registerAndGetToken(t, ts, key, "keys-bad-cursor")
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	for _, cur := range []string{"garbage", "abc,def"} {
		code, body := authedJSON(t, ts, http.MethodGet, "/api/v1/receive/keys?cursor="+cur, token, "")
		expectCode(t, code, http.StatusBadRequest, body)
		if body["error"] != "VALIDATION_FAILED" {
			t.Errorf("cursor %q error = %v, want VALIDATION_FAILED", cur, body["error"])
		}
	}
}

// TestKeysAuditRowCountsOverWire 步骤③-6（线级 F7 证据）：create → 该 key 审计
// 恰 1 行；revoke → 2 行（审计与写路径同事务由 Service 保证）。
func TestKeysAuditRowCountsOverWire(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)
	deviceID, token := registerAndGetToken(t, ts, key, "keys-audit")
	t.Cleanup(func() { cleanupDevice(t, pool, deviceID) })

	created := createKey(t, ts, token, `{"type":"fixed"}`)
	keyID, _ := created["key_id"].(string)

	count := func() int {
		t.Helper()
		var n int
		if err := pool.QueryRow(context.Background(),
			`SELECT count(*) FROM key_audit_log WHERE key_id = $1`, keyID).Scan(&n); err != nil {
			t.Fatalf("audit count: %v", err)
		}
		return n
	}
	if got := count(); got != 1 {
		t.Fatalf("after create audit rows = %d, want 1", got)
	}
	code, resp := authedJSON(t, ts, http.MethodDelete, "/api/v1/receive/keys/"+keyID, token, "")
	expectCode(t, code, http.StatusOK, resp)
	if got := count(); got != 2 {
		t.Fatalf("after revoke audit rows = %d, want 2", got)
	}
	// C3 抽查：审计 detail 不得含明文（detail 只允许 prefix）
	var detail any
	if err := pool.QueryRow(context.Background(),
		`SELECT detail FROM key_audit_log WHERE key_id = $1 ORDER BY seq LIMIT 1`, keyID).Scan(&detail); err != nil {
		t.Fatalf("read detail: %v", err)
	}
	if detail == nil {
		t.Fatal("create audit detail should carry prefix")
	}
	if s := fmt.Sprintf("%v", detail); strings.Contains(s, created["plaintext"].(string)) {
		t.Errorf("audit detail leaks plaintext: %v", detail)
	}
}
