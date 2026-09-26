// 设备族真栈冒烟 — T1-A3：httptest 真服务器 + 真 HTTP 客户端（禁 fake conn）。
package api

import (
	"bytes"
	"crypto/ed25519"
	"crypto/rand"
	"encoding/base64"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"regexp"
	"testing"

	"github.com/Haijie-Lee/AeroFold/client-mock/internal/store"
)

// newTestServer — 每用例独立 store 的真 HTTP 服务器（后台 goroutine 由 Close 收敛）；
// store 一并返回（如 T2-A2 的「/__mock 不可用前 store 直切在线态」）。
func newTestServer(t *testing.T) (*httptest.Server, *store.Store) {
	t.Helper()
	st := store.New()
	ts := httptest.NewServer(NewServer(st).Handler())
	t.Cleanup(ts.Close)
	return ts, st
}

// testDevice — 测试设备全套材料：Priv 供 WS 首帧签名（T4），Token 供 REST Bearer。
type testDevice struct {
	Priv    ed25519.PrivateKey
	ID      string
	Nonce   string
	Token   string
	BaseURL string
}

// registerDevice — 全 plan 测试共用的受保护端点前置 helper（T3 注明）：真服务器上
// register 一次，返回 token/nonce/私钥。
func registerDevice(t *testing.T, baseURL string) *testDevice {
	t.Helper()
	pub, priv, err := ed25519.GenerateKey(rand.Reader)
	if err != nil {
		t.Fatalf("生成 ed25519 密钥对: %v", err)
	}
	body, _ := json.Marshal(map[string]string{
		"public_key": base64.StdEncoding.EncodeToString(pub),
		"platform":   "windows",
		"name":       "test-sender",
	})
	resp, err := http.Post(baseURL+"/api/v1/devices/register", "application/json", bytes.NewReader(body))
	if err != nil {
		t.Fatalf("register: %v", err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("register status = %d, want 200", resp.StatusCode)
	}
	var out struct {
		DeviceID    string `json:"device_id"`
		ServerNonce string `json:"server_nonce"`
		Token       string `json:"token"`
	}
	if err := json.NewDecoder(resp.Body).Decode(&out); err != nil {
		t.Fatalf("register 响应解码: %v", err)
	}
	return &testDevice{Priv: priv, ID: out.DeviceID, Nonce: out.ServerNonce, Token: out.Token, BaseURL: baseURL}
}

// authedReq — 带 Bearer 的 JSON 请求快捷。
func authedReq(t *testing.T, method, url, token string, body []byte) *http.Response {
	t.Helper()
	var rd *bytes.Reader
	if body == nil {
		rd = bytes.NewReader(nil)
	} else {
		rd = bytes.NewReader(body)
	}
	req, err := http.NewRequest(method, url, rd)
	if err != nil {
		t.Fatalf("构造请求 %s %s: %v", method, url, err)
	}
	req.Header.Set("Authorization", "Bearer "+token)
	if body != nil {
		req.Header.Set("Content-Type", "application/json")
	}
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatalf("%s %s: %v", method, url, err)
	}
	return resp
}

// TestT1A3_RegisterAuthSmoke — register 200 三字段 → 无 token /me 401 → health 免鉴权 200 →
// receiver presence 固定值（契约矩阵「设备/密钥 mock 值」行）。
func TestT1A3_RegisterAuthSmoke(t *testing.T) {
	ts, _ := newTestServer(t)

	// register：合法 ed25519 公钥 base64（测试内生成）
	dev := registerDevice(t, ts.URL)
	if !regexp.MustCompile(`^dev-[0-9a-f]{12}$`).MatchString(dev.ID) {
		t.Fatalf("device_id = %q, want dev-+12hex", dev.ID)
	}
	if !regexp.MustCompile(`^[0-9a-f]{32}$`).MatchString(dev.Nonce) {
		t.Fatalf("server_nonce = %q, want 32hex", dev.Nonce)
	}
	if !regexp.MustCompile(`^mocktok-[0-9a-f]{16}$`).MatchString(dev.Token) {
		t.Fatalf("token = %q, want mocktok-+16hex", dev.Token)
	}

	// /devices/me 无 token → 401 DEVICE_AUTH_FAILED
	resp := authedReq(t, "GET", ts.URL+"/api/v1/devices/me", "", nil)
	defer resp.Body.Close()
	var env struct {
		Error string `json:"error"`
	}
	if resp.StatusCode != http.StatusUnauthorized {
		t.Fatalf("无 token /me status = %d, want 401", resp.StatusCode)
	}
	_ = json.NewDecoder(resp.Body).Decode(&env)
	if env.Error != "DEVICE_AUTH_FAILED" {
		t.Fatalf("error = %q, want DEVICE_AUTH_FAILED", env.Error)
	}

	// /devices/me 带 token → 200 online:true
	resp2 := authedReq(t, "GET", ts.URL+"/api/v1/devices/me", dev.Token, nil)
	defer resp2.Body.Close()
	var me struct {
		DeviceID string `json:"device_id"`
		Online   bool   `json:"online"`
	}
	if resp2.StatusCode != http.StatusOK {
		t.Fatalf("带 token /me status = %d, want 200", resp2.StatusCode)
	}
	_ = json.NewDecoder(resp2.Body).Decode(&me)
	if me.DeviceID != dev.ID || !me.Online {
		t.Fatalf("me = %+v, want device_id=%s online=true", me, dev.ID)
	}

	// health 免鉴权 → 200 含 capabilities
	respH, err := http.Get(ts.URL + "/api/v1/health")
	if err != nil {
		t.Fatalf("health: %v", err)
	}
	defer respH.Body.Close()
	var h struct {
		Version      string   `json:"version"`
		Capabilities []string `json:"capabilities"`
	}
	if respH.StatusCode != http.StatusOK {
		t.Fatalf("health status = %d, want 200", respH.StatusCode)
	}
	_ = json.NewDecoder(respH.Body).Decode(&h)
	if h.Version == "" || len(h.Capabilities) == 0 {
		t.Fatalf("health 响应缺 version/capabilities: %+v", h)
	}

	// receiver presence：固定值 offline + last_seen 2026-09-25T00:00:00Z
	respP := authedReq(t, "GET", ts.URL+"/api/v1/devices/dev-receiver-01/presence", dev.Token, nil)
	defer respP.Body.Close()
	var p struct {
		DeviceID   string  `json:"device_id"`
		Online     bool    `json:"online"`
		LastSeenAt *string `json:"last_seen_at"`
	}
	if respP.StatusCode != http.StatusOK {
		t.Fatalf("presence status = %d, want 200", respP.StatusCode)
	}
	_ = json.NewDecoder(respP.Body).Decode(&p)
	if p.DeviceID != "dev-receiver-01" || p.Online || p.LastSeenAt == nil || *p.LastSeenAt != "2026-09-25T00:00:00Z" {
		t.Fatalf("receiver presence = %+v, want offline + 2026-09-25T00:00:00Z", p)
	}

	// 未知 device presence → 200 原样回显 + null（mock 简化，契约矩阵「devices 读面」行）
	respU := authedReq(t, "GET", ts.URL+"/api/v1/devices/dev-unknown-99/presence", dev.Token, nil)
	defer respU.Body.Close()
	var u struct {
		DeviceID   string  `json:"device_id"`
		Online     bool    `json:"online"`
		LastSeenAt *string `json:"last_seen_at"`
	}
	_ = json.NewDecoder(respU.Body).Decode(&u)
	if respU.StatusCode != http.StatusOK || u.DeviceID != "dev-unknown-99" || u.Online || u.LastSeenAt != nil {
		t.Fatalf("未知设备 presence = %d %+v, want 200 回显 offline null", respU.StatusCode, u)
	}
}

// TestRegisterDevSimplification — dev 简化：非法 base64 公钥注册也 200（T6 smoke 依赖此形态）。
func TestRegisterDevSimplification(t *testing.T) {
	ts, _ := newTestServer(t)
	body := []byte(`{"public_key":"dGVzdC1rZXk","platform":"windows","name":"smoke-sender"}`)
	resp, err := http.Post(ts.URL+"/api/v1/devices/register", "application/json", bytes.NewReader(body))
	if err != nil {
		t.Fatalf("register: %v", err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("伪 key register status = %d, want 200（dev 简化）", resp.StatusCode)
	}
	t.Log("pseudo-key register ok")
}
