package httpapi

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

// TestClientIP 钉 A2 裁定：X-Forwarded-For 首跳存在则取首跳（生产仅经 Caddy 反代，
// 首跳 = Caddy 注入的客户端 IP）；否则取 RemoteAddr 的 host 部分（8080 仅 dev/CI 直连）。
func TestClientIP(t *testing.T) {
	cases := []struct {
		name       string
		xff        string
		remoteAddr string
		want       string
	}{
		{"xff single hop", "203.0.113.7", "192.0.2.5:51000", "203.0.113.7"},
		{"xff first hop of many", "203.0.113.7, 70.41.3.18", "192.0.2.5:51000", "203.0.113.7"},
		{"no xff takes remote host", "", "192.0.2.5:51000", "192.0.2.5"},
		{"no xff remote without port", "", "192.0.2.5", "192.0.2.5"},
		{"empty xff treated as absent", "   ", "198.51.100.9:443", "198.51.100.9"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			r := httptest.NewRequest(http.MethodPost, "/", nil)
			r.RemoteAddr = tc.remoteAddr
			if tc.xff != "" || tc.name == "empty xff treated as absent" {
				r.Header.Set("X-Forwarded-For", tc.xff)
			}
			if got := clientIP(r); got != tc.want {
				t.Errorf("clientIP = %q, want %q", got, tc.want)
			}
		})
	}
}

// TestUserAgent UA = User-Agent 头原值（A2 逐字），缺失为空串。
func TestUserAgent(t *testing.T) {
	r := httptest.NewRequest(http.MethodPost, "/", nil)
	if got := userAgent(r); got != "" {
		t.Errorf("missing UA = %q, want empty", got)
	}
	r.Header.Set("User-Agent", "AeroFold-Client/1.0")
	if got := userAgent(r); got != "AeroFold-Client/1.0" {
		t.Errorf("UA = %q, want AeroFold-Client/1.0", got)
	}
}

// TestClientIPWhitespaceTrim XFF 首跳带空格时必须 TrimSpace（限流主体不能混入 " ip" 形态）。
func TestClientIPWhitespaceTrim(t *testing.T) {
	r := httptest.NewRequest(http.MethodPost, "/", nil)
	r.Header.Set("X-Forwarded-For", "\t203.0.113.7 , 70.41.3.18")
	if got := strings.TrimSpace(clientIP(r)); got != clientIP(r) {
		t.Errorf("clientIP = %q has surrounding whitespace", got)
	}
	if got := clientIP(r); got != "203.0.113.7" {
		t.Errorf("clientIP = %q, want 203.0.113.7", got)
	}
}
