// WS 真栈测试 — T4-A1（4401 真连接）、A2（authed+presence）、A3（真并发×10 轮×3 客户端）、
// A4（degraded+consent）+ reject/timeout/resume 场景 + T2-A2 的 /__mock 复验。
// learnings 纪律：全部真 WS 客户端（coder/websocket dial httptest 服务器），禁 fake conn；
// 并发用起跑屏障 + 10 轮（单轮无证据力）。
package api

import (
	"bytes"
	"context"
	"crypto/ed25519"
	"crypto/rand"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/coder/websocket"
)

// wsURL — http(s):// → ws(s):// 并拼 WS 路径。
func wsURL(httpURL string) string {
	return "ws" + strings.TrimPrefix(httpURL, "http") + "/api/v1/ws"
}

// authFrameBytes — device.auth 首帧：sig = base64(Sign(priv, nonce hex 串))。
func authFrameBytes(devID string, priv ed25519.PrivateKey, nonce string) []byte {
	sig := base64.StdEncoding.EncodeToString(ed25519.Sign(priv, []byte(nonce)))
	b, _ := json.Marshal(map[string]any{
		"type":    "device.auth",
		"payload": map[string]any{"device_id": devID, "sig": sig},
	})
	return b
}

// wsFrame — 信封 {type, seq, ts, payload}。
type wsFrame struct {
	Type    string         `json:"type"`
	Seq     int            `json:"seq"`
	Ts      string         `json:"ts"`
	Payload map[string]any `json:"payload"`
}

// dialWS — 真 WS 客户端拨真服务器。
func dialWS(t *testing.T, url string) *websocket.Conn {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	c, _, err := websocket.Dial(ctx, url, nil)
	if err != nil {
		t.Fatalf("WS dial %s: %v", url, err)
	}
	t.Cleanup(func() { _ = c.Close(websocket.StatusNormalClosure, "") })
	return c
}

// readWSFrame — 带超时读一帧（主测试 goroutine 专用，失败即 Fatal）。
func readWSFrame(t *testing.T, c *websocket.Conn, timeout time.Duration) wsFrame {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), timeout)
	defer cancel()
	_, data, err := c.Read(ctx)
	if err != nil {
		t.Fatalf("读 WS 帧: %v", err)
	}
	var f wsFrame
	if err := json.Unmarshal(data, &f); err != nil {
		t.Fatalf("帧解码: %v（data=%s）", err, data)
	}
	return f
}

// dialAndAuth — 拨号 + 首帧验签 + 断言 device.authed（seq=1，载荷回显 device_id）。
func dialAndAuth(t *testing.T, baseURL string, dev *testDevice) *websocket.Conn {
	t.Helper()
	c := dialWS(t, wsURL(baseURL))
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	if err := c.Write(ctx, websocket.MessageText, authFrameBytes(dev.ID, dev.Priv, dev.Nonce)); err != nil {
		t.Fatalf("写 auth 帧: %v", err)
	}
	f := readWSFrame(t, c, 3*time.Second)
	if f.Type != "device.authed" || f.Seq != 1 {
		t.Fatalf("首帧 = %s seq=%d, want device.authed seq=1", f.Type, f.Seq)
	}
	if f.Payload["device_id"] != dev.ID {
		t.Fatalf("authed payload = %v, want device_id=%s", f.Payload, dev.ID)
	}
	return c
}

// TestT4A1_WSAuthFailClose4401 — 非法签/未知设备 → 真 WS 客户端读到 close 帧 code=4401。
func TestT4A1_WSAuthFailClose4401(t *testing.T) {
	cases := []struct {
		name  string
		frame func(dev *testDevice) []byte
	}{
		{"非法签_换私钥签名", func(dev *testDevice) []byte {
			_, wrong, err := ed25519.GenerateKey(rand.Reader)
			if err != nil {
				t.Fatalf("生成错误私钥: %v", err)
			}
			return authFrameBytes(dev.ID, wrong, dev.Nonce)
		}},
		{"未知设备", func(dev *testDevice) []byte {
			return authFrameBytes("dev-nonexistent000", dev.Priv, dev.Nonce)
		}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			ts, _ := newTestServer(t)
			dev := registerDevice(t, ts.URL)
			c := dialWS(t, wsURL(ts.URL))
			ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
			defer cancel()
			if err := c.Write(ctx, websocket.MessageText, tc.frame(dev)); err != nil {
				t.Fatalf("写 auth 帧: %v", err)
			}
			// 读直到连接被服务端关闭，断言 close code
			_, _, err := c.Read(context.Background())
			var ce websocket.CloseError
			if !errors.As(err, &ce) {
				t.Fatalf("want CloseError, got %v", err)
			}
			if ce.Code != 4401 {
				t.Fatalf("close code = %d, want 4401", ce.Code)
			}
		})
	}
}

// TestT4A2_AuthedThenPresence — 合法握手收 device.authed；POST /__mock/receiver/online
// 后 ≤2s 内收到 device.presence{online:true}。
func TestT4A2_AuthedThenPresence(t *testing.T) {
	ts, _ := newTestServer(t)
	dev := registerDevice(t, ts.URL)
	c := dialAndAuth(t, ts.URL, dev)

	status, respBody := postJSON(t, ts.URL+"/__mock/receiver/online", "", "", []byte(`{"online":true}`))
	if status != http.StatusNoContent {
		t.Fatalf("receiver/online = %d, want 204（resp=%s）", status, respBody)
	}
	start := time.Now()
	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
	defer cancel()
	_, data, err := c.Read(ctx)
	if err != nil {
		t.Fatalf("2s 内未收到 presence 帧: %v", err)
	}
	var f wsFrame
	_ = json.Unmarshal(data, &f)
	if f.Type != "device.presence" {
		t.Fatalf("帧 = %s, want device.presence", f.Type)
	}
	if f.Payload["device_id"] != "dev-receiver-01" || f.Payload["online"] != true {
		t.Fatalf("presence payload = %v, want dev-receiver-01 online:true", f.Payload)
	}
	if elapsed := time.Since(start); elapsed > 2*time.Second {
		t.Fatalf("presence 延迟 %v > 2s", elapsed)
	}
}

// happyClientResult — 并发客户端的独立结果槽（每 goroutine 只写自己的槽，无共享写）。
type happyClientResult struct {
	allSeqs      []int
	progressCnt  int
	lastProgress int64
	err          error
}

// runHappyClient — 单客户端全流程：起跑屏障后握手 → 触发 happy 场景 → 读帧到 completed，
// 沿途记录 seq 严格递增与 progress 帧数/bytes 递增。
func runHappyClient(dev *testDevice, sid, baseURL string, start <-chan struct{}, res *happyClientResult) {
	<-start // 起跑屏障：3 客户端同时进入握手
	ctx, cancel := context.WithTimeout(context.Background(), 20*time.Second)
	defer cancel()
	c, _, err := websocket.Dial(ctx, wsURL(baseURL), nil)
	if err != nil {
		res.err = fmt.Errorf("dial: %w", err)
		return
	}
	defer c.Close(websocket.StatusNormalClosure, "")
	if err := c.Write(ctx, websocket.MessageText, authFrameBytes(dev.ID, dev.Priv, dev.Nonce)); err != nil {
		res.err = fmt.Errorf("写 auth: %w", err)
		return
	}
	// 首帧必须 device.authed
	_, data, err := c.Read(ctx)
	if err != nil {
		res.err = fmt.Errorf("读 authed: %w", err)
		return
	}
	var f wsFrame
	_ = json.Unmarshal(data, &f)
	if f.Type != "device.authed" {
		res.err = fmt.Errorf("首帧 = %s, want device.authed", f.Type)
		return
	}
	res.allSeqs = append(res.allSeqs, f.Seq)

	// 触发自己的 happy 场景
	body, _ := json.Marshal(map[string]string{"name": "happy", "session_id": sid})
	req, err := http.NewRequestWithContext(ctx, "POST", baseURL+"/__mock/scenario", bytes.NewReader(body))
	if err != nil {
		res.err = fmt.Errorf("构造 scenario 请求: %w", err)
		return
	}
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		res.err = fmt.Errorf("POST scenario: %w", err)
		return
	}
	resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		res.err = fmt.Errorf("scenario status = %d", resp.StatusCode)
		return
	}

	// 读到 transfer.completed 为止
	for {
		_, data, err := c.Read(ctx)
		if err != nil {
			res.err = fmt.Errorf("读帧: %w", err)
			return
		}
		var fr wsFrame
		if err := json.Unmarshal(data, &fr); err != nil {
			res.err = fmt.Errorf("帧解码: %w", err)
			return
		}
		if n := len(res.allSeqs); n > 0 && fr.Seq <= res.allSeqs[n-1] {
			res.err = fmt.Errorf("seq 不严格递增: %d after %d", fr.Seq, res.allSeqs[n-1])
			return
		}
		res.allSeqs = append(res.allSeqs, fr.Seq)
		switch fr.Type {
		case "transfer.progress":
			res.progressCnt++
			bs, _ := fr.Payload["bytes_sent"].(float64)
			if int64(bs) <= res.lastProgress {
				res.err = fmt.Errorf("bytes_sent 不递增: %d after %d", int64(bs), res.lastProgress)
				return
			}
			res.lastProgress = int64(bs)
		case "transfer.completed":
			return
		}
	}
}

// TestT4A3_ConcurrentFanout — 真并发×10 轮：每轮 3 客户端各自 register+pair（唯一
// Idempotency-Key）→ 起跑屏障 → 同时握手 authed → 各自 happy 场景 → 各收 ≥3 帧
// seq 严格递增的 transfer.progress。
func TestT4A3_ConcurrentFanout(t *testing.T) {
	const rounds, clients = 10, 3
	for round := 1; round <= rounds; round++ {
		t.Run(fmt.Sprintf("round_%02d", round), func(t *testing.T) {
			env := newAPIEnv(t)
			type target struct {
				dev *testDevice
				sid string
			}
			targets := make([]target, clients)
			for i := 0; i < clients; i++ {
				dev := registerDevice(t, env.URL)
				targets[i] = target{dev: dev, sid: createSessionFor(t, env, dev, false)}
			}

			results := make([]happyClientResult, clients)
			start := make(chan struct{})
			var wg sync.WaitGroup
			for i := 0; i < clients; i++ {
				i := i
				wg.Add(1)
				go func() {
					defer wg.Done()
					runHappyClient(targets[i].dev, targets[i].sid, env.URL, start, &results[i])
				}()
			}
			close(start) // 起跑屏障放行
			wg.Wait()

			for i := range results {
				r := &results[i]
				if r.err != nil {
					t.Fatalf("client %d: %v", i, r.err)
				}
				if r.progressCnt < 3 {
					t.Fatalf("client %d: progress 帧数 %d < 3", i, r.progressCnt)
				}
			}
		})
	}
}

// TestT4A4_DegradedConsentFlow — degraded → fallback.verdict{below_floor}；consent
// continue → GET 立即可断言 transferring/relay（consent 处理器同步置态）→ 推进到 completed。
func TestT4A4_DegradedConsentFlow(t *testing.T) {
	env := newAPIEnv(t)
	sid := createSession(t, env, false)
	c := dialAndAuth(t, env.URL, env.Dev)

	status, respBody := postJSON(t, env.URL+"/__mock/scenario", "", "",
		[]byte(`{"name":"degraded","session_id":"`+sid+`"}`))
	if status != http.StatusOK {
		t.Fatalf("scenario = %d（resp=%s）", status, respBody)
	}
	// 读到 fallback.verdict
	var verdict map[string]any
	for {
		f := readWSFrame(t, c, 10*time.Second)
		if f.Type == "fallback.verdict" {
			verdict = f.Payload
			break
		}
	}
	if verdict["verdict"] != "below_floor" || verdict["relay_region"] != "cn-east-1" {
		t.Fatalf("verdict = %v, want below_floor + cn-east-1", verdict)
	}
	if mb, ok := verdict["measured_mbps"].(float64); !ok || mb != 3.2 {
		t.Fatalf("measured_mbps = %v, want 3.2", verdict["measured_mbps"])
	}

	// consent continue → transferring（同步置态，GET 确定性可断言）
	status, _ = postJSON(t, env.URL+"/__mock/consent", "", "",
		[]byte(`{"session_id":"`+sid+`","decision":"continue"}`))
	if status != http.StatusNoContent {
		t.Fatalf("consent = %d, want 204", status)
	}
	resp := authedReq(t, "GET", env.URL+"/api/v1/sessions/"+sid, env.Dev.Token, nil)
	var g struct {
		State    string  `json:"state"`
		PathType *string `json:"path_type"`
	}
	_ = json.NewDecoder(resp.Body).Decode(&g)
	resp.Body.Close()
	if g.State != "transferring" || g.PathType == nil || *g.PathType != "relay" {
		t.Fatalf("consent 后会话 = state=%s path_type=%v, want transferring/relay", g.State, g.PathType)
	}

	// 推进链收口：completed
	for {
		f := readWSFrame(t, c, 15*time.Second)
		if f.Type == "transfer.completed" {
			break
		}
	}
	resp = authedReq(t, "GET", env.URL+"/api/v1/sessions/"+sid, env.Dev.Token, nil)
	_ = json.NewDecoder(resp.Body).Decode(&g)
	resp.Body.Close()
	if g.State != "completed" {
		t.Fatalf("最终 state = %s, want completed", g.State)
	}
}

// TestT4Scenarios_RejectTimeoutResume — 剩余三场景逐字验证（reject/timeout 即时、resume 2s）。
func TestT4Scenarios_RejectTimeoutResume(t *testing.T) {
	cases := []struct {
		name       string
		scenario   string
		wantEvent  string
		wantState  string
		wantReason string // 仅 reject 校验
	}{
		{"reject场景", "reject", "pair.rejected", "rejected", "receiver_declined"},
		{"timeout场景", "timeout", "pair.timeout", "expired", ""},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			env := newAPIEnv(t)
			sid := createSession(t, env, false)
			c := dialAndAuth(t, env.URL, env.Dev)
			status, _ := postJSON(t, env.URL+"/__mock/scenario", "", "",
				[]byte(`{"name":"`+tc.scenario+`","session_id":"`+sid+`"}`))
			if status != http.StatusOK {
				t.Fatalf("scenario = %d, want 200", status)
			}
			for {
				f := readWSFrame(t, c, 5*time.Second)
				if f.Type == tc.wantEvent {
					if tc.wantReason != "" && f.Payload["reason"] != tc.wantReason {
						t.Fatalf("reason = %v, want %s", f.Payload["reason"], tc.wantReason)
					}
					break
				}
			}
			resp := authedReq(t, "GET", env.URL+"/api/v1/sessions/"+sid, env.Dev.Token, nil)
			var g struct {
				State string `json:"state"`
			}
			_ = json.NewDecoder(resp.Body).Decode(&g)
			resp.Body.Close()
			if g.State != tc.wantState {
				t.Fatalf("state = %s, want %s", g.State, tc.wantState)
			}
		})
	}

	t.Run("resume场景", func(t *testing.T) {
		env := newAPIEnv(t)
		sid := createSession(t, env, false)
		c := dialAndAuth(t, env.URL, env.Dev)
		status, _ := postJSON(t, env.URL+"/__mock/scenario", "", "",
			[]byte(`{"name":"resume","session_id":"`+sid+`"}`))
		if status != http.StatusOK {
			t.Fatalf("scenario = %d, want 200", status)
		}
		sawPaused, sawResume := false, false
		pausedAt := time.Now()
		for {
			f := readWSFrame(t, c, 10*time.Second)
			switch f.Type {
			case "transfer.paused":
				if f.Payload["reason"] != "peer_offline" {
					t.Fatalf("paused reason = %v, want peer_offline", f.Payload["reason"])
				}
				sawPaused = true
			case "resume.state":
				sawResume = true
				// plan：paused 后 2s 才推 resume.state
				if elapsed := time.Since(pausedAt); elapsed < 1500*time.Millisecond {
					t.Fatalf("resume.state 到达过早（%v < 1.5s 容差）", elapsed)
				}
			case "transfer.completed":
				if !sawPaused || !sawResume {
					t.Fatalf("completed 前缺 paused(%v)/resume(%v)", sawPaused, sawResume)
				}
				resp := authedReq(t, "GET", env.URL+"/api/v1/sessions/"+sid, env.Dev.Token, nil)
				var g struct {
					State string `json:"state"`
				}
				_ = json.NewDecoder(resp.Body).Decode(&g)
				resp.Body.Close()
				if g.State != "completed" {
					t.Fatalf("最终 state = %s, want completed", g.State)
				}
				return
			}
		}
	})
}

// TestT2A2B_PairOfflineViaMockToggle — T2-A2 遗留复验：offline 409 → /__mock 切 online →
// pair 200 pending（走真实 /__mock 端点而非 store 直切）。
func TestT2A2B_PairOfflineViaMockToggle(t *testing.T) {
	ts, _ := newTestServer(t)
	dev := registerDevice(t, ts.URL)
	body, _ := json.Marshal(map[string]any{
		"key":   "AF7K-2M9Q",
		"files": []map[string]any{{"rel_path": "a.txt", "size": 10}},
	})
	status, _ := postJSON(t, ts.URL+"/api/v1/pair", dev.Token, "t2b-1", body)
	if status != http.StatusConflict {
		t.Fatalf("offline pair = %d, want 409", status)
	}
	status, _ = postJSON(t, ts.URL+"/__mock/receiver/online", "", "", []byte(`{"online":true}`))
	if status != http.StatusNoContent {
		t.Fatalf("receiver/online = %d, want 204", status)
	}
	status, respBody := postJSON(t, ts.URL+"/api/v1/pair", dev.Token, "t2b-2", body)
	if status != http.StatusOK {
		t.Fatalf("online pair = %d, want 200（resp=%s）", status, respBody)
	}
	var out struct {
		State string `json:"state"`
	}
	_ = json.Unmarshal(respBody, &out)
	if out.State != "pending" {
		t.Fatalf("state = %q, want pending", out.State)
	}
}
