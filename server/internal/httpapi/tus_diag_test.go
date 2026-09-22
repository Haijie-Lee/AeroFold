package httpapi

import (
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/Haijie-Lee/AeroFold/server/internal/tus"
)

// TestValidateMbps Q15 上界矩阵（plan §9 mbps 边界五格逐字 + 判例补充格）：
// "0" 落表、"999999.99" 落表（NUMERIC(8,2) 上界恰值）、"1000000" 拒、
// "999999.995" 拒（过 ParseFloat 且 < 10^6，但小数位 3 超列精度——舍入溢出缺口）、
// "abc" 拒（格式）。归一串 = 原串（校验通过后原串写库——plan §4.2）。
func TestValidateMbps(t *testing.T) {
	cases := []struct {
		in      string
		wantOK  bool
		wantVal string
	}{
		{"0", true, "0"},
		{"999999.99", true, "999999.99"},
		{"3.5", true, "3.5"},
		{"42", true, "42"},
		{"1000000", false, ""},
		{"999999.995", false, ""},
		{"abc", false, ""},
		{"NaN", false, ""}, // NaN 过 ParseFloat 且双比较均 false → 双边界短路放行缺口（FR-1 回归钉）
		{"", false, ""},
		{"  3.5  ", true, "3.5"},
	}
	for _, tc := range cases {
		got, ok := validateMbps(tc.in)
		if ok != tc.wantOK || (ok && got != tc.wantVal) {
			t.Errorf("validateMbps(%q) = (%q, %v), want (%q, %v)", tc.in, got, ok, tc.wantVal, tc.wantOK)
		}
	}
}

// TestWriteHeadHeaders R2 钉子：HEAD 响应专用出口直设四头 + WriteHeader(200)，
// 不写 body（Go 对 HEAD 剥 body 但勿依赖——handler 出口本身零 body 写）。
func TestWriteHeadHeaders(t *testing.T) {
	rec := httptest.NewRecorder()
	writeHeadHeaders(rec, 123, 456)
	if rec.Code != http.StatusOK {
		t.Errorf("code = %d, want 200", rec.Code)
	}
	if rec.Body.Len() != 0 {
		t.Errorf("body = %q, want empty（HEAD 不写 body——R2）", rec.Body.String())
	}
	h := rec.Header()
	if got := h.Get("Upload-Offset"); got != "123" {
		t.Errorf("Upload-Offset = %q, want 123", got)
	}
	if got := h.Get("Upload-Length"); got != "456" {
		t.Errorf("Upload-Length = %q, want 456", got)
	}
	if got := h.Get("Upload-Offset-Authority"); got != "receiver-reported" {
		t.Errorf("Upload-Offset-Authority = %q, want receiver-reported（SRS :2100 逐字）", got)
	}
	if got := h.Get("Tus-Resumable"); got != tus.TusVersion {
		t.Errorf("Tus-Resumable = %q, want %q", got, tus.TusVersion)
	}
}
