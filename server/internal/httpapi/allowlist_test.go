package httpapi

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

// validFingerprint 合法判例基准：64 位小写 hex（sha256 十六进制形态）。
const validFingerprint = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"

// TestValidateFingerprint 契约 :114「64 hex 小写」逐字校验：大写/非 hex/长度错一律拒绝
// （不复用 hex.DecodeString：它放行大写与混合大小写，违契约）。
func TestValidateFingerprint(t *testing.T) {
	cases := []struct {
		name string
		in   string
		want bool
	}{
		{"valid lowercase", validFingerprint, true},
		{"all digits", strings.Repeat("0", 64), true},
		{"all letters", strings.Repeat("f", 64), true},
		{"uppercase", strings.ToUpper(validFingerprint), false},
		{"mixed case", "0123456789ABCDEF" + validFingerprint[16:], false},
		{"non hex g", strings.Repeat("g", 64), false},
		{"63 chars", validFingerprint[:63], false},
		{"65 chars", validFingerprint + "a", false},
		{"empty", "", false},
	}
	for _, tc := range cases {
		if got := validateFingerprint(tc.in); got != tc.want {
			t.Errorf("validateFingerprint(%q) [%s] = %v, want %v", tc.in, tc.name, got, tc.want)
		}
	}
}

// TestValidDeviceIDCharset U-M1-04 终审评估 #14：设备号进 DELETE 路由段，`/` 等
// 路由段字符致「可增不可删」——字符集钉死生成域 [A-Za-z0-9_-]。
func TestValidDeviceIDCharset(t *testing.T) {
	cases := []struct {
		name string
		in   string
		want bool
	}{
		{"dev prefix form", "dev_A7og9UZBvtowqDWJ6bCErg", true},
		{"bare alnum", "abcXYZ012", true},
		{"underscore dash", "a_b-c", true},
		{"slash", "dev_x/dev_y", false},
		{"space", "dev x", false},
		{"dot", "dev.x", false},
		{"percent", "dev%2Fx", false},
		{"empty", "", false},
	}
	for _, tc := range cases {
		if got := validDeviceIDCharset(tc.in); got != tc.want {
			t.Errorf("validDeviceIDCharset(%q) [%s] = %v, want %v", tc.in, tc.name, got, tc.want)
		}
	}
}

// TestWriteRateLimited 429 RATE_LIMITED 信封形状：details.retry_after_seconds
// 为 int 秒（契约 §2.2；向上取整防 <1s 序列化成 0）。
func TestWriteRateLimited(t *testing.T) {
	cases := []struct {
		d    time.Duration
		want int
	}{
		{900 * time.Second, 900},         // device 锁满额
		{899500 * time.Millisecond, 900}, // 尾数向上取整
		{60 * time.Second, 60},           // BackoffSteps 顶格
		{1500 * time.Millisecond, 2},     // 1.5s → 2s
		{0, 0},                           // 不出现负值/NaN 形态
	}
	for _, tc := range cases {
		rec := httptest.NewRecorder()
		req := httptest.NewRequest(http.MethodPost, "/", nil)
		writeRateLimited(rec, req, tc.d)
		if rec.Code != http.StatusTooManyRequests {
			t.Fatalf("d=%v status = %d, want 429", tc.d, rec.Code)
		}
		var body struct {
			Error   string         `json:"error"`
			Details map[string]any `json:"details"`
		}
		if err := json.Unmarshal(rec.Body.Bytes(), &body); err != nil {
			t.Fatalf("d=%v body not JSON: %v", tc.d, err)
		}
		if body.Error != "RATE_LIMITED" {
			t.Errorf("d=%v error = %q, want RATE_LIMITED", tc.d, body.Error)
		}
		secs, ok := body.Details["retry_after_seconds"].(float64)
		if !ok || int(secs) != tc.want {
			t.Errorf("d=%v retry_after_seconds = %v, want %d", tc.d, body.Details["retry_after_seconds"], tc.want)
		}
	}
}
