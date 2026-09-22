//go:build integration

// 白名单端点集成测试：需真实 PG（本地无 PG，CI integration job 真跑；
// DATABASE_URL 未设时 skip）。覆盖 brief 步骤④白名单清单：
// 增删列 + Allows true/false + fingerprint 64 hex 小写校验 + 游标/limit 行为。
// 复用 me_integration_test.go 的 registerAndGetToken/authedJSON。
package httpapi_test

import (
	"context"
	"encoding/json"
	"net/http"
	"strings"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/allowlist"
)

// itFingerprint 64 位小写 hex 判例基准（sha256 形态；恰 4×16 字符）。
const itFingerprint = "a1b2c3d4e5f60718" + "293a4b5c6d7e8f90" + "1122334455667788" + "99aabbccddeeff00"

// allowlistPostBody 组装 POST 请求体字符串（authedJSON 吃 string 体）。
func allowlistPostBody(t *testing.T, sender, fingerprint string) string {
	t.Helper()
	raw, err := json.Marshal(map[string]any{
		"sender_device_id": sender, "public_key_fingerprint": fingerprint,
	})
	if err != nil {
		t.Fatalf("marshal: %v", err)
	}
	return string(raw)
}

// TestAllowlistCRUDAndAllows 增删列全链：POST 201 {} → GET 列含该项且 created_at
// 为 UTC Z 后缀（parked 指针钉断言）→ Allows true → DELETE 200 {} → GET 空 →
// Allows false → 重复 DELETE 幂等仍 200（端点表无 404 行）。
func TestAllowlistCRUDAndAllows(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	ctx := context.Background()
	key := newDeviceKey(t)
	ownerID, token := registerAndGetToken(t, ts, key, "allowlist-owner")
	t.Cleanup(func() { cleanupDevice(t, pool, ownerID) })

	sender := "dev_sender00000000000001"
	code, body := authedJSON(t, ts, http.MethodPost, "/api/v1/allowlist", token,
		allowlistPostBody(t, sender, itFingerprint))
	expectCode(t, code, http.StatusCreated, body)
	if len(body) != 0 {
		t.Errorf("POST body = %v, want {}", body)
	}

	// GET：形状逐字（U-M1-02 恰 3 字段 + A7 增量 last_delivered_at = 恰 4 字段——规则 E
	// 分解：仅追加第 4 字段断言，原 3 字段断言逐条保留）+ created_at Z 后缀
	//（pgx timestamptz 回程必须 UTC 出口）
	code, body = authedJSON(t, ts, http.MethodGet, "/api/v1/allowlist", token, "")
	expectCode(t, code, http.StatusOK, body)
	entries, _ := body["entries"].([]any)
	if len(entries) != 1 {
		t.Fatalf("entries = %v, want exactly 1", body["entries"])
	}
	e := entries[0].(map[string]any)
	if len(e) != 4 {
		t.Errorf("entry fields = %v, want exactly 4 (3 legacy + last_delivered_at)", e)
	}
	if e["sender_device_id"] != sender {
		t.Errorf("sender_device_id = %v, want %v", e["sender_device_id"], sender)
	}
	if e["fingerprint"] != itFingerprint {
		t.Errorf("fingerprint = %v, want %v", e["fingerprint"], itFingerprint)
	}
	createdAt, _ := e["created_at"].(string)
	if !strings.HasSuffix(createdAt, "Z") {
		t.Errorf("created_at = %q, want UTC Z suffix", createdAt)
	}
	if _, err := time.Parse(time.RFC3339, createdAt); err != nil {
		t.Errorf("created_at %q not RFC3339: %v", createdAt, err)
	}
	// A7：键恒存在（本 owner 无任何会话 → 值必须为 null——键缺席才是违约）
	if _, ok := e["last_delivered_at"]; !ok {
		t.Errorf("last_delivered_at key missing: %v", e)
	}
	if e["last_delivered_at"] != nil {
		t.Errorf("last_delivered_at = %v, want null (no sessions for owner)", e["last_delivered_at"])
	}

	// Allows（U-M1-03 消费面，直连 Service 验证）
	svc := &allowlist.Service{DB: pool}
	if ok, err := svc.Allows(ctx, ownerID, itFingerprint); err != nil || !ok {
		t.Fatalf("Allows after add = %v (err=%v), want true", ok, err)
	}

	// 删除 → 列空 → Allows false；再删幂等 200
	code, body = authedJSON(t, ts, http.MethodDelete, "/api/v1/allowlist/"+sender, token, "")
	expectCode(t, code, http.StatusOK, body)
	if len(body) != 0 {
		t.Errorf("DELETE body = %v, want {}", body)
	}
	code, body = authedJSON(t, ts, http.MethodGet, "/api/v1/allowlist", token, "")
	expectCode(t, code, http.StatusOK, body)
	if got, _ := body["entries"].([]any); len(got) != 0 {
		t.Errorf("entries after delete = %v, want empty", body["entries"])
	}
	if ok, err := svc.Allows(ctx, ownerID, itFingerprint); err != nil || ok {
		t.Fatalf("Allows after delete = %v (err=%v), want false", ok, err)
	}
	code, body = authedJSON(t, ts, http.MethodDelete, "/api/v1/allowlist/"+sender, token, "")
	expectCode(t, code, http.StatusOK, body) // 幂等：无 404 码，重复删除仍 200 {}
}

// TestAllowlistFingerprintValidation fingerprint 校验（契约 :114「64 hex 小写」）：
// 大写 / 非 hex / 长度错 / 缺字段 → 400 VALIDATION_FAILED。
func TestAllowlistFingerprintValidation(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)
	ownerID, token := registerAndGetToken(t, ts, key, "allowlist-validate")
	t.Cleanup(func() { cleanupDevice(t, pool, ownerID) })

	cases := []struct {
		name string
		body map[string]any
	}{
		{"uppercase", map[string]any{"sender_device_id": "dev_x", "public_key_fingerprint": strings.ToUpper(itFingerprint)}},
		{"non hex", map[string]any{"sender_device_id": "dev_x", "public_key_fingerprint": strings.Repeat("g", 64)}},
		{"63 chars", map[string]any{"sender_device_id": "dev_x", "public_key_fingerprint": itFingerprint[:63]}},
		{"65 chars", map[string]any{"sender_device_id": "dev_x", "public_key_fingerprint": itFingerprint + "a"}},
		{"empty sender", map[string]any{"sender_device_id": "", "public_key_fingerprint": itFingerprint}},
		{"missing sender", map[string]any{"public_key_fingerprint": itFingerprint}},
		{"missing fingerprint", map[string]any{"sender_device_id": "dev_x"}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			raw, err := json.Marshal(tc.body)
			if err != nil {
				t.Fatalf("marshal: %v", err)
			}
			code, body := authedJSON(t, ts, http.MethodPost, "/api/v1/allowlist", token, string(raw))
			if code != http.StatusBadRequest {
				t.Fatalf("status = %d, want 400 (body: %v)", code, body)
			}
			if body["error"] != "VALIDATION_FAILED" {
				t.Errorf("error = %v, want VALIDATION_FAILED", body["error"])
			}
		})
	}
}

// TestAllowlistPaginationAndCursor limit 钳制与游标分页：limit=1 → 单条 + 非空
// cursor（RFC3339Nano,sender 形态）→ 带 cursor 翻页取到第二条不重复；limit 非整数
// 400；损坏游标 400（ErrMalformedCursor 判例经 HTTP 映射 VALIDATION_FAILED）。
func TestAllowlistPaginationAndCursor(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	key := newDeviceKey(t)
	ownerID, token := registerAndGetToken(t, ts, key, "allowlist-pages")
	t.Cleanup(func() { cleanupDevice(t, pool, ownerID) })

	senders := []string{"dev_page0000000000000001", "dev_page0000000000000002", "dev_page0000000000000003"}
	for i, s := range senders {
		// 各条指纹互异（前 i 位保留、余位补 0），保 Allows 按指纹判定的独立性
		fp := itFingerprint[:i] + strings.Repeat("0", 64-i)
		code, body := authedJSON(t, ts, http.MethodPost, "/api/v1/allowlist", token, allowlistPostBody(t, s, fp))
		expectCode(t, code, http.StatusCreated, body)
	}

	code, body := authedJSON(t, ts, http.MethodGet, "/api/v1/allowlist?limit=1", token, "")
	expectCode(t, code, http.StatusOK, body)
	entries, _ := body["entries"].([]any)
	if len(entries) != 1 {
		t.Fatalf("page1 entries = %v, want 1", body["entries"])
	}
	page1Sender := entries[0].(map[string]any)["sender_device_id"]
	cursor, _ := body["cursor"].(string)
	if cursor == "" || !strings.Contains(cursor, ",") {
		t.Fatalf("cursor = %q, want <RFC3339Nano>,<sender_device_id>", cursor)
	}
	// 游标形态 = <RFC3339Nano>,<sender_device_id>：时间段可解析、sender 段非空
	at, id, _ := strings.Cut(cursor, ",")
	if _, err := time.Parse(time.RFC3339Nano, at); err != nil || id == "" {
		t.Fatalf("cursor %q malformed: at=%q id=%q", cursor, at, id)
	}

	code, body = authedJSON(t, ts, http.MethodGet, "/api/v1/allowlist?limit=1&cursor="+cursor, token, "")
	expectCode(t, code, http.StatusOK, body)
	entries, _ = body["entries"].([]any)
	if len(entries) != 1 {
		t.Fatalf("page2 entries = %v, want 1", body["entries"])
	}
	if entries[0].(map[string]any)["sender_device_id"] == page1Sender {
		t.Errorf("page2 repeats page1 entry %v", page1Sender)
	}

	code, body = authedJSON(t, ts, http.MethodGet, "/api/v1/allowlist?limit=abc", token, "")
	expectCode(t, code, http.StatusBadRequest, body)
	code, body = authedJSON(t, ts, http.MethodGet, "/api/v1/allowlist?cursor=garbage", token, "")
	if code != http.StatusBadRequest || body["error"] != "VALIDATION_FAILED" {
		t.Fatalf("malformed cursor = %d %v, want 400 VALIDATION_FAILED", code, body)
	}
}
