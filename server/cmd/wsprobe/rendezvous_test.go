package main

// rendezvous 纯函数单测（U-M2-03 T5）：WS 地址推导（litmus C2）、offer 载荷
// 解码校验、帧 dump 脱敏（ticket/sid 前 8 字符）。I/O 与 fatal 面不在单测范围
//（实链编排在 T6 ECS 侧验收，plan §4-T5/T6）。

import (
	"encoding/json"
	"strings"
	"testing"
)

// TestWSURLFromAPI litmus C2 逐字：http→ws、https→wss、路径固定 /api/v1/ws；
// 非 http(s) 前缀视为裸 host 走 ws://。
func TestWSURLFromAPI(t *testing.T) {
	cases := []struct {
		name string
		api  string
		want string
	}{
		{"http 带端口（compose 直发口）", "http://127.0.0.1:8080", "ws://127.0.0.1:8080/api/v1/ws"},
		{"https 域名（Caddy 公开面）", "https://203-0-113-10.sslip.io", "wss://203-0-113-10.sslip.io/api/v1/ws"},
		{"https 带端口", "https://host:8443", "wss://host:8443/api/v1/ws"},
		{"裸 host 视为 ws", "myhost:8080", "ws://myhost:8080/api/v1/ws"},
		{"尾部斜杠不重复拼路径", "http://h:80/", "ws://h:80/api/v1/ws"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := wsURLFromAPI(tc.api); got != tc.want {
				t.Fatalf("wsURLFromAPI(%q) = %q, want %q", tc.api, got, tc.want)
			}
		})
	}
}

// TestDecodeOffer 八字段载荷解码与凭据三键校验：缺 sid/role/ticket 任一即错
// （编排侧 fatal，此处验错误路径可达）。
func TestDecodeOffer(t *testing.T) {
	full := `{"session_id":"s-1","sid":"0123456789abcdef0123456789abcdef","role":"host",
		"ticket":"eyJfake","relay_urls":["wss://h/m2relay/pair"],"stun_servers":["h:3478"],
		"expires_at":"2026-09-25T00:00:00Z","rate_hint":0}`
	p, err := decodeOffer(json.RawMessage(full))
	if err != nil {
		t.Fatalf("full payload: %v", err)
	}
	if p.Role != "host" || p.Ticket != "eyJfake" || len(p.SID) != 32 {
		t.Fatalf("decoded = %+v", p)
	}
	for name, raw := range map[string]string{
		"缺 sid":    `{"role":"host","ticket":"t"}`,
		"缺 role":   `{"sid":"s","ticket":"t"}`,
		"缺 ticket": `{"sid":"s","role":"host"}`,
		"非 JSON":   `{`,
	} {
		if _, err := decodeOffer(json.RawMessage(raw)); err == nil {
			t.Fatalf("%s 应报错", name)
		}
	}
}

// TestDescribeFrameRedaction 帧 dump 脱敏：session_offer 的 ticket/sid 截断
// 前 8 字符+…（G4）；其它事件类型原文透传。
func TestDescribeFrameRedaction(t *testing.T) {
	offer := `{"session_id":"sess","sid":"0123456789abcdef0123456789abcdef","role":"guest",
		"ticket":"eyJhbGciOiJIUzI1NiJ9.payload.sig","relay_urls":[],"stun_servers":[],
		"expires_at":"2026-09-25T00:00:00Z","rate_hint":0}`
	got := describeFrame(eventSessionOffer, json.RawMessage(offer))
	for _, secret := range []string{"eyJhbGciOiJIUzI1NiJ9.payload.sig", "0123456789abcdef0123456789abcdef"} {
		if strings.Contains(got, secret) {
			t.Fatalf("dump 泄露凭据原文: %s", got)
		}
	}
	if !strings.Contains(got, truncate8("eyJhbGciOiJIUzI1NiJ9.payload.sig")) {
		t.Fatalf("dump 应含截断票: %s", got)
	}
	// 非 session_offer 原文透传（pair.accepted 等无凭据帧保持可比对性）
	other := `{"session_id":"sess","candidates":[]}`
	if got := describeFrame(eventPairAccepted, json.RawMessage(other)); got != other {
		t.Fatalf("普通帧应原文透传, got %s", got)
	}
	// 坏载荷 → 不 panic 且不给原文
	if got := describeFrame(eventSessionOffer, json.RawMessage(`{`)); got == "" {
		t.Fatal("坏载荷应有兜底输出")
	}
}

// TestTruncate8 截断口径：恰 8 字符不截断、超长截断加省略号、空串恒空。
func TestTruncate8(t *testing.T) {
	if got := truncate8("12345678"); got != "12345678" {
		t.Fatalf("恰 8 字符不应截断, got %q", got)
	}
	if got := truncate8("123456789"); got != "12345678…" {
		t.Fatalf("超长截断 = %q", got)
	}
	if got := truncate8(""); got != "" {
		t.Fatalf("空串 = %q", got)
	}
}
