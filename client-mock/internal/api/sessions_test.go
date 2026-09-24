// 会话族测试 — T3-A1：全 8 端点正例 + 冲突/404/C6/KI-015 负例（表驱动具名）。
package api

import (
	"encoding/json"
	"fmt"
	"net/http"
	"testing"
)

// createSessionFor — 指定设备的会话创建（T4-A3 每客户端独立设备/会话用）。
func createSessionFor(t *testing.T, env *apiTestEnv, dev *testDevice, ipv6Enabled bool) string {
	t.Helper()
	body, _ := json.Marshal(map[string]any{
		"key":          "AF7K-2M9Q",
		"files":        []map[string]any{{"rel_path": "a.txt", "size": 10}},
		"ipv6_enabled": ipv6Enabled,
	})
	status, respBody := postJSON(t, env.URL+"/api/v1/pair", dev.Token, fmt.Sprintf("t3-%d", env.nextIdem()), body)
	if status != http.StatusOK {
		t.Fatalf("pair status = %d, want 200（resp=%s）", status, respBody)
	}
	var out struct {
		SessionID string `json:"session_id"`
	}
	_ = json.Unmarshal(respBody, &out)
	if out.SessionID == "" {
		t.Fatalf("pair 响应缺 session_id: %s", respBody)
	}
	return out.SessionID
}

// createSession — 用环境默认设备建会话。
func createSession(t *testing.T, env *apiTestEnv, ipv6Enabled bool) string {
	t.Helper()
	return createSessionFor(t, env, env.Dev, ipv6Enabled)
}

// apiTestEnv — 一个用例的完整前置（真服务器 URL + 已注册设备 + idem 序列）。
type apiTestEnv struct {
	URL     string
	Dev     *testDevice
	idemSeq int
}

func (e *apiTestEnv) nextIdem() int {
	e.idemSeq++
	return e.idemSeq
}

// newAPIEnv — 组合 helper：服务器、store、设备一步到位（receiver 置 online）。
func newAPIEnv(t *testing.T) *apiTestEnv {
	t.Helper()
	ts, st := newTestServer(t)
	st.SetReceiverOnline(true)
	dev := registerDevice(t, ts.URL)
	return &apiTestEnv{URL: ts.URL, Dev: dev}
}

// TestT3A1_SessionEndpoints — 表驱动跑 8 端点正例，随后负例逐条。
func TestT3A1_SessionEndpoints(t *testing.T) {
	t.Run("正例_8端点各一", func(t *testing.T) {
		env := newAPIEnv(t)
		sid := createSession(t, env, false)

		// 1 GET /sessions/{id}
		resp := authedReq(t, "GET", env.URL+"/api/v1/sessions/"+sid, env.Dev.Token, nil)
		var get1 struct {
			SessionID string `json:"session_id"`
			State     string `json:"state"`
			Progress  struct {
				BytesSent  int64 `json:"bytes_sent"`
				TotalBytes int64 `json:"total_bytes"`
			} `json:"progress"`
			UpdatedAt string `json:"updated_at"`
		}
		_ = json.NewDecoder(resp.Body).Decode(&get1)
		resp.Body.Close()
		if resp.StatusCode != 200 || get1.SessionID != sid || get1.State != "pending" || get1.UpdatedAt == "" {
			t.Fatalf("GET session = %d %+v, want 200 pending", resp.StatusCode, get1)
		}

		// 2 POST /candidates（lan 项，ipv6_enabled=false 不含 ipv6 地址 → 过）
		candBody := `{"candidates":[{"type":"lan","ip":"192.168.1.10","port":5800,"priority":100}]}`
		status, respBody := postJSON(t, env.URL+"/api/v1/sessions/"+sid+"/candidates", env.Dev.Token, fmt.Sprintf("t3-cand-%d", env.nextIdem()), []byte(candBody))
		if status != 204 {
			t.Fatalf("POST candidates = %d, want 204（resp=%s）", status, respBody)
		}

		// 3 GET /candidates 回读上报列表
		resp = authedReq(t, "GET", env.URL+"/api/v1/sessions/"+sid+"/candidates", env.Dev.Token, nil)
		var got struct {
			Candidates []struct {
				Type string `json:"type"`
				IP   string `json:"ip"`
			} `json:"candidates"`
		}
		_ = json.NewDecoder(resp.Body).Decode(&got)
		resp.Body.Close()
		if resp.StatusCode != 200 || len(got.Candidates) != 1 || got.Candidates[0].IP != "192.168.1.10" {
			t.Fatalf("GET candidates = %d %+v, want 200 且 1 条", resp.StatusCode, got)
		}

		// 4 POST /path（纯存储）
		status, respBody = postJSON(t, env.URL+"/api/v1/sessions/"+sid+"/path", env.Dev.Token, "", []byte(`{"path_type":"lan","measured_mbps":88.5,"rtt_ms":3}`))
		if status != 204 {
			t.Fatalf("POST path = %d, want 204（resp=%s）", status, respBody)
		}

		// 5 POST /resume-state
		status, _ = postJSON(t, env.URL+"/api/v1/sessions/"+sid+"/resume-state", env.Dev.Token, "", []byte(`{"file_id":"f1","contiguous_offset":1024,"bitmap_ranges":[[0,8]],"verified_ok":true}`))
		if status != 204 {
			t.Fatalf("POST resume-state = %d, want 204", status)
		}

		// 6 POST /files
		status, _ = postJSON(t, env.URL+"/api/v1/sessions/"+sid+"/files", env.Dev.Token, "", []byte(`{"files":[{"rel_path":"a.txt","size":10,"hash":"deadbeef"}]}`))
		if status != 204 {
			t.Fatalf("POST files = %d, want 204", status)
		}

		// 7 POST /accept → 204，状态转 accepted（经 GET 复核）
		status, _ = postJSON(t, env.URL+"/api/v1/sessions/"+sid+"/accept", env.Dev.Token, "", nil)
		if status != 204 {
			t.Fatalf("POST accept = %d, want 204", status)
		}
		resp = authedReq(t, "GET", env.URL+"/api/v1/sessions/"+sid, env.Dev.Token, nil)
		var get2 struct {
			State    string  `json:"state"`
			PathType *string `json:"path_type"`
		}
		_ = json.NewDecoder(resp.Body).Decode(&get2)
		resp.Body.Close()
		if get2.State != "accepted" {
			t.Fatalf("accept 后 state = %q, want accepted", get2.State)
		}
		if get2.PathType == nil || *get2.PathType != "lan" {
			t.Fatalf("path_type = %v, want lan（/path 已存）", get2.PathType)
		}

		// 8 POST /reject 正例：新建会话走 pending→rejected
		sid2 := createSession(t, env, false)
		status, _ = postJSON(t, env.URL+"/api/v1/sessions/"+sid2+"/reject", env.Dev.Token, "", []byte(`{"reason":"user_declined"}`))
		if status != 204 {
			t.Fatalf("POST reject = %d, want 204", status)
		}
		resp = authedReq(t, "GET", env.URL+"/api/v1/sessions/"+sid2, env.Dev.Token, nil)
		var get3 struct {
			State string `json:"state"`
		}
		_ = json.NewDecoder(resp.Body).Decode(&get3)
		resp.Body.Close()
		if get3.State != "rejected" {
			t.Fatalf("reject 后 state = %q, want rejected", get3.State)
		}
	})

	t.Run("负例_reject后再accept_409", func(t *testing.T) {
		env := newAPIEnv(t)
		sid := createSession(t, env, false)
		status, _ := postJSON(t, env.URL+"/api/v1/sessions/"+sid+"/reject", env.Dev.Token, "", []byte(`{"reason":"x"}`))
		if status != 204 {
			t.Fatalf("前置 reject = %d, want 204", status)
		}
		status, respBody := postJSON(t, env.URL+"/api/v1/sessions/"+sid+"/accept", env.Dev.Token, "", nil)
		var env2 struct {
			Error string `json:"error"`
		}
		_ = json.Unmarshal(respBody, &env2)
		if status != 409 || env2.Error != "SESSION_STATE_CONFLICT" {
			t.Fatalf("reject 后 accept = %d %s, want 409 SESSION_STATE_CONFLICT", status, respBody)
		}
	})

	t.Run("负例_未知session_404", func(t *testing.T) {
		env := newAPIEnv(t)
		resp := authedReq(t, "GET", env.URL+"/api/v1/sessions/sess-00000000", env.Dev.Token, nil)
		defer resp.Body.Close()
		var e struct {
			Error string `json:"error"`
		}
		_ = json.NewDecoder(resp.Body).Decode(&e)
		if resp.StatusCode != 404 || e.Error != "SESSION_NOT_FOUND" {
			t.Fatalf("未知 session = %d %s, want 404 SESSION_NOT_FOUND", resp.StatusCode, e.Error)
		}
	})

	t.Run("负例_ipv6候选而ipv6未启用_400", func(t *testing.T) {
		env := newAPIEnv(t)
		sid := createSession(t, env, false) // ipv6_enabled=false
		body := `{"candidates":[{"type":"ipv6","ip":"fe80::1","port":5800,"priority":90}]}`
		status, respBody := postJSON(t, env.URL+"/api/v1/sessions/"+sid+"/candidates", env.Dev.Token, fmt.Sprintf("t3-c6-%d", env.nextIdem()), []byte(body))
		var e struct {
			Error   string `json:"error"`
			Details struct {
				Fields []string `json:"fields"`
			} `json:"details"`
		}
		_ = json.Unmarshal(respBody, &e)
		if status != 400 || e.Error != "VALIDATION_FAILED" {
			t.Fatalf("ipv6 候选（未启用）= %d %s, want 400 VALIDATION_FAILED", status, respBody)
		}
	})

	t.Run("负例_measured_mbps上界_400", func(t *testing.T) {
		env := newAPIEnv(t)
		sid := createSession(t, env, false)
		status, respBody := postJSON(t, env.URL+"/api/v1/sessions/"+sid+"/path", env.Dev.Token, "", []byte(`{"path_type":"lan","measured_mbps":1000000,"rtt_ms":3}`))
		var e struct {
			Error string `json:"error"`
		}
		_ = json.Unmarshal(respBody, &e)
		if status != 400 || e.Error != "VALIDATION_FAILED" {
			t.Fatalf("measured_mbps=1000000 = %d %s, want 400 VALIDATION_FAILED（KI-015）", status, respBody)
		}
	})
}
