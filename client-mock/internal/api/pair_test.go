// 配对族测试 — T2-A1/A2/A3：密钥表表驱动、offline 竞态拦截、幂等逐字节重放。
package api

import (
	"bytes"
	"encoding/json"
	"io"
	"net/http"
	"testing"
)

// postJSON — 真客户端 POST JSON 快捷（附 Idempotency-Key 头）。
func postJSON(t *testing.T, url, token, idemKey string, body []byte) (int, []byte) {
	t.Helper()
	req, err := http.NewRequest("POST", url, bytes.NewReader(body))
	if err != nil {
		t.Fatalf("构造请求 %s: %v", url, err)
	}
	if token != "" {
		req.Header.Set("Authorization", "Bearer "+token)
	}
	if idemKey != "" {
		req.Header.Set("Idempotency-Key", idemKey)
	}
	req.Header.Set("Content-Type", "application/json")
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatalf("POST %s: %v", url, err)
	}
	defer resp.Body.Close()
	b, err := io.ReadAll(resp.Body)
	if err != nil {
		t.Fatalf("读响应: %v", err)
	}
	return resp.StatusCode, b
}

// TestT2A1_PrepareKeyTable — 表驱动：两把有效密钥的 need_confirm 分野 + 表外 403。
func TestT2A1_PrepareKeyTable(t *testing.T) {
	cases := []struct {
		name           string
		key            string
		wantStatus     int
		wantErr        string
		wantNeedCfm    bool
		hasNeedConfirm bool
	}{
		{"临时密钥 need_confirm_true", "AF7K-2M9Q", 200, "", true, true},
		{"固定密钥 need_confirm_false", "AF-2M9QX8VHKND4TQEC7RJ1PW5", 200, "", false, true},
		{"表外密钥 403 KEY_INVALID", "AF-BAD", 403, "KEY_INVALID", false, false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			ts, _ := newTestServer(t)
			dev := registerDevice(t, ts.URL)
			body, _ := json.Marshal(map[string]string{"key": tc.key})
			status, respBody := postJSON(t, ts.URL+"/api/v1/pair/prepare", dev.Token, "", body)
			if status != tc.wantStatus {
				t.Fatalf("status = %d, want %d（resp=%s）", status, tc.wantStatus, respBody)
			}
			if tc.wantErr != "" {
				var env struct {
					Error string `json:"error"`
				}
				_ = json.Unmarshal(respBody, &env)
				if env.Error != tc.wantErr {
					t.Fatalf("error = %q, want %q", env.Error, tc.wantErr)
				}
				return
			}
			var out struct {
				Receiver struct {
					DeviceID string `json:"device_id"`
				} `json:"receiver"`
				Online      bool `json:"online"`
				NeedConfirm bool `json:"need_confirm"`
			}
			if err := json.Unmarshal(respBody, &out); err != nil {
				t.Fatalf("prepare 响应解码: %v", err)
			}
			if out.Receiver.DeviceID != "dev-receiver-01" {
				t.Fatalf("receiver.device_id = %q, want dev-receiver-01", out.Receiver.DeviceID)
			}
			if out.NeedConfirm != tc.wantNeedCfm {
				t.Fatalf("need_confirm = %v, want %v", out.NeedConfirm, tc.wantNeedCfm)
			}
		})
	}
}

// TestT2A2_PairOfflineIntercept — offline → 409 + last_seen_at 非空；store 直切 online 后
// 同流程可建会话（T4 将补 /__mock 路径复验）。固定密钥走 accepted 直建分支。
func TestT2A2_PairOfflineIntercept(t *testing.T) {
	ts, st := newTestServer(t)
	dev := registerDevice(t, ts.URL)
	pairBody := func(key string) []byte {
		b, _ := json.Marshal(map[string]any{
			"key":   key,
			"files": []map[string]any{{"rel_path": "a.txt", "size": 10}},
		})
		return b
	}

	// 初始 offline：pair → 409 RECEIVER_OFFLINE 且 details.last_seen_at 非空
	status, respBody := postJSON(t, ts.URL+"/api/v1/pair", dev.Token, "idem-off-1", pairBody("AF7K-2M9Q"))
	if status != http.StatusConflict {
		t.Fatalf("offline pair status = %d, want 409（resp=%s）", status, respBody)
	}
	var env struct {
		Error   string `json:"error"`
		Details struct {
			LastSeenAt string `json:"last_seen_at"`
		} `json:"details"`
	}
	if err := json.Unmarshal(respBody, &env); err != nil {
		t.Fatalf("409 响应解码: %v", err)
	}
	if env.Error != "RECEIVER_OFFLINE" {
		t.Fatalf("error = %q, want RECEIVER_OFFLINE", env.Error)
	}
	if env.Details.LastSeenAt == "" {
		t.Fatal("details.last_seen_at 非空断言失败")
	}

	// store 直切 online（/__mock 在 T4 才有）：temp → pending 形态
	st.SetReceiverOnline(true)
	status, respBody = postJSON(t, ts.URL+"/api/v1/pair", dev.Token, "idem-on-1", pairBody("AF7K-2M9Q"))
	if status != http.StatusOK {
		t.Fatalf("online pair status = %d, want 200（resp=%s）", status, respBody)
	}
	var tempResp struct {
		SessionID             string `json:"session_id"`
		State                 string `json:"state"`
		ExpiresAt             string `json:"expires_at"`
		ConfirmTimeoutSeconds int    `json:"confirm_timeout_seconds"`
	}
	_ = json.Unmarshal(respBody, &tempResp)
	if tempResp.SessionID == "" || tempResp.State != "pending" || tempResp.ExpiresAt == "" || tempResp.ConfirmTimeoutSeconds != 120 {
		t.Fatalf("temp pair 响应 = %s, want session_id+pending+expires_at+120", respBody)
	}

	// 固定密钥 → accepted 直建，响应仅 {session_id}
	status, respBody = postJSON(t, ts.URL+"/api/v1/pair", dev.Token, "idem-on-2", pairBody("AF-2M9QX8VHKND4TQEC7RJ1PW5"))
	if status != http.StatusOK {
		t.Fatalf("fixed pair status = %d, want 200（resp=%s）", status, respBody)
	}
	var fixedResp map[string]any
	_ = json.Unmarshal(respBody, &fixedResp)
	if fixedResp["session_id"] == nil {
		t.Fatalf("fixed pair 响应缺 session_id: %s", respBody)
	}
}

// TestT2A3_IdempotencyReplay — 同 Idempotency-Key 两次 POST /pair：响应体逐字节相等且
// session_id 相同；不同 key → 不同 session。
func TestT2A3_IdempotencyReplay(t *testing.T) {
	ts, st := newTestServer(t)
	st.SetReceiverOnline(true)
	dev := registerDevice(t, ts.URL)
	body, _ := json.Marshal(map[string]any{
		"key":   "AF7K-2M9Q",
		"files": []map[string]any{{"rel_path": "a.txt", "size": 10}},
	})

	s1, b1 := postJSON(t, ts.URL+"/api/v1/pair", dev.Token, "smoke-key-1", body)
	s2, b2 := postJSON(t, ts.URL+"/api/v1/pair", dev.Token, "smoke-key-1", body)
	if s1 != 200 || s2 != 200 {
		t.Fatalf("幂等两次 status = %d/%d, want 200/200", s1, s2)
	}
	if !bytes.Equal(b1, b2) {
		t.Fatalf("幂等重放响应体不逐字节相等:\n first=%s\n second=%s", b1, b2)
	}
	var r1, r2 struct {
		SessionID string `json:"session_id"`
	}
	_ = json.Unmarshal(b1, &r1)
	_ = json.Unmarshal(b2, &r2)
	if r1.SessionID == "" || r1.SessionID != r2.SessionID {
		t.Fatalf("session_id 不一致: %q vs %q", r1.SessionID, r2.SessionID)
	}

	// 不同 Idempotency-Key → 新会话
	s3, b3 := postJSON(t, ts.URL+"/api/v1/pair", dev.Token, "smoke-key-2", body)
	if s3 != 200 {
		t.Fatalf("不同 key status = %d, want 200", s3)
	}
	var r3 struct {
		SessionID string `json:"session_id"`
	}
	_ = json.Unmarshal(b3, &r3)
	if r3.SessionID == "" || r3.SessionID == r1.SessionID {
		t.Fatalf("不同 Idempotency-Key 应得不同 session: %q vs %q", r3.SessionID, r1.SessionID)
	}
}

// TestT2PairMissingIdemKey — Idempotency-Key 缺失 → 400 VALIDATION_FAILED fields=["Idempotency-Key"]。
func TestT2PairMissingIdemKey(t *testing.T) {
	ts, st := newTestServer(t)
	st.SetReceiverOnline(true)
	dev := registerDevice(t, ts.URL)
	body, _ := json.Marshal(map[string]any{
		"key":   "AF7K-2M9Q",
		"files": []map[string]any{{"rel_path": "a.txt", "size": 10}},
	})
	status, respBody := postJSON(t, ts.URL+"/api/v1/pair", dev.Token, "", body)
	if status != http.StatusBadRequest {
		t.Fatalf("缺 Idempotency-Key status = %d, want 400", status)
	}
	var env struct {
		Error   string `json:"error"`
		Details struct {
			Fields []string `json:"fields"`
		} `json:"details"`
	}
	_ = json.Unmarshal(respBody, &env)
	if env.Error != "VALIDATION_FAILED" || len(env.Details.Fields) != 1 || env.Details.Fields[0] != "Idempotency-Key" {
		t.Fatalf("响应 = %s, want VALIDATION_FAILED fields=[Idempotency-Key]", respBody)
	}
}
