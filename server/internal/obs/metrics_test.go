package obs

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

// TestMetricsHandler 钉 NFR-5.2：/metrics 输出 Prometheus 文本格式，
// 且默认 registry 含 go_ 运行时指标（门证据的抓取实录断言与此同源）。
func TestMetricsHandler(t *testing.T) {
	rec := httptest.NewRecorder()
	MetricsHandler().ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/metrics", nil))

	if rec.Code != http.StatusOK {
		t.Fatalf("status = %d, want 200", rec.Code)
	}
	if ct := rec.Header().Get("Content-Type"); !strings.HasPrefix(ct, "text/plain") {
		t.Errorf("Content-Type = %q, want text/plain (Prometheus exposition)", ct)
	}
	if !strings.Contains(rec.Body.String(), "\ngo_goroutines ") {
		t.Errorf("metrics body missing go_goroutines sample")
	}
}
