package httpapi

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/go-chi/chi/v5"
	"github.com/go-chi/chi/v5/middleware"
)

// TestWriteErrorEnvelope 钉契约 §2.1 信封形状：{error,message,details,request_id}，
// request_id 来自 chi RequestID 中间件。本测试同时是 writeError 的唯一调用方——
// 后续单元接入业务错误时按契约 §2.2 取码。
func TestWriteErrorEnvelope(t *testing.T) {
	r := chi.NewRouter()
	r.Use(middleware.RequestID)
	var got map[string]any
	r.Get("/boom", func(w http.ResponseWriter, req *http.Request) {
		writeError(w, req, http.StatusForbidden, "DEVICE_NOT_ALLOWED", "设备不在白名单", map[string]any{"k": "v"})
	})
	rec := httptest.NewRecorder()
	r.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/boom", nil))

	if rec.Code != http.StatusForbidden {
		t.Fatalf("status = %d, want 403", rec.Code)
	}
	if err := json.Unmarshal(rec.Body.Bytes(), &got); err != nil {
		t.Fatalf("body not valid JSON: %v\n%s", err, rec.Body.String())
	}
	for _, key := range []string{"error", "message", "request_id"} {
		if _, ok := got[key]; !ok {
			t.Errorf("envelope missing %q: %v", key, got)
		}
	}
	if got["error"] != "DEVICE_NOT_ALLOWED" {
		t.Errorf("error = %v, want DEVICE_NOT_ALLOWED", got["error"])
	}
	if _, ok := got["request_id"].(string); !ok {
		t.Errorf("request_id not a string: %v", got["request_id"])
	}
}
