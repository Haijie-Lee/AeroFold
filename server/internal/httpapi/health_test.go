package httpapi

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

// TestHealthHandler 钉契约 §3.1 响应形状：200 + {version,time,capabilities}，
// time 可被 RFC3339 解析（F8），capabilities 骨架期如实空数组。
func TestHealthHandler(t *testing.T) {
	rec := httptest.NewRecorder()
	healthHandler("test-v1").ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/api/v1/health", nil))

	if rec.Code != http.StatusOK {
		t.Fatalf("status = %d, want 200", rec.Code)
	}
	var body struct {
		Version      string   `json:"version"`
		Time         string   `json:"time"`
		Capabilities []string `json:"capabilities"`
	}
	if err := json.Unmarshal(rec.Body.Bytes(), &body); err != nil {
		t.Fatalf("body not valid JSON: %v\n%s", err, rec.Body.String())
	}
	if body.Version != "test-v1" {
		t.Errorf("version = %q, want %q", body.Version, "test-v1")
	}
	if _, err := time.Parse(time.RFC3339, body.Time); err != nil {
		t.Errorf("time %q not RFC3339: %v", body.Time, err)
	}
	if body.Capabilities == nil || len(body.Capabilities) != 0 {
		t.Errorf("capabilities = %v, want empty non-nil array (骨架期如实空)", body.Capabilities)
	}
	if ct := rec.Header().Get("Content-Type"); !strings.HasPrefix(ct, "application/json") {
		t.Errorf("Content-Type = %q, want application/json", ct)
	}
}

// TestLiveness 探活端点：200 + ok（wget --spider 只看状态码）。
func TestLiveness(t *testing.T) {
	rec := httptest.NewRecorder()
	livenessHandler(rec, httptest.NewRequest(http.MethodGet, "/healthz", nil))
	if rec.Code != http.StatusOK {
		t.Fatalf("status = %d, want 200", rec.Code)
	}
}

// TestRouterRoutes 路由级：契约路径 /api/v1/health 可达；未知路径 404 走框架默认
// 纯状态码（F4 裁定——响应体不含私造错误码信封）。
func TestRouterRoutes(t *testing.T) {
	h, err := NewRouter(Config{Version: "test-v1"})
	if err != nil {
		t.Fatalf("NewRouter: %v", err)
	}

	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/api/v1/health", nil))
	if rec.Code != http.StatusOK {
		t.Fatalf("GET /api/v1/health = %d, want 200", rec.Code)
	}
	if !strings.Contains(rec.Body.String(), `"version"`) {
		t.Errorf("health body missing version field: %s", rec.Body.String())
	}

	rec = httptest.NewRecorder()
	h.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/definitely-not-here", nil))
	if rec.Code != http.StatusNotFound {
		t.Fatalf("GET unknown = %d, want 404", rec.Code)
	}
	if strings.Contains(rec.Body.String(), `"error"`) {
		t.Errorf("404 body must not carry invented error envelope (F4): %s", rec.Body.String())
	}
}
