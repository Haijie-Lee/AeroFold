package auth

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// unreachablePool 返回可构建但连不上（端口 1 → 拒绝）的池，用于钉 DB 错误路径：
// 中间件对 DB 故障必须 500 INTERNAL_ERROR，不得伪装成 401。
func unreachablePool(t *testing.T) *store.Pool {
	t.Helper()
	p, err := store.NewPool(context.Background(),
		"postgres://aerofold:aerofold_dev@127.0.0.1:1/aerofold?sslmode=disable")
	if err != nil {
		t.Fatalf("NewPool: %v", err)
	}
	t.Cleanup(p.Close)
	return p
}

// TestMiddlewareRejectsUnauthorized 四类鉴权前置失败全部 401 + DEVICE_AUTH_FAILED 信封：
// 无 Authorization 头、非 Bearer 前缀、垃圾 token、过期 token。这些路径都在触达 DB 前短路。
func TestMiddlewareRejectsUnauthorized(t *testing.T) {
	s := newTestSigner(t)
	h := Middleware(s, unreachablePool(t))

	expired, _, err := s.Issue("dev_abc", time.Now().UTC().Add(-2*TokenTTL))
	if err != nil {
		t.Fatalf("Issue: %v", err)
	}
	cases := []struct {
		name string
		auth string
	}{
		{"missing header", ""},
		{"not bearer", "Basic dXNlcjpwYXNz"},
		{"garbage token", "Bearer not.a.jwt"},
		{"expired token", "Bearer " + expired},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			req := httptest.NewRequest(http.MethodGet, "/api/v1/devices/me", nil)
			if tc.auth != "" {
				req.Header.Set("Authorization", tc.auth)
			}
			rec := httptest.NewRecorder()
			h(http.NotFoundHandler()).ServeHTTP(rec, req)

			if rec.Code != http.StatusUnauthorized {
				t.Fatalf("status = %d, want 401", rec.Code)
			}
			var body struct {
				Error string `json:"error"`
			}
			if err := json.Unmarshal(rec.Body.Bytes(), &body); err != nil {
				t.Fatalf("body not JSON: %v\n%s", err, rec.Body.String())
			}
			if body.Error != "DEVICE_AUTH_FAILED" {
				t.Errorf("error = %q, want DEVICE_AUTH_FAILED", body.Error)
			}
		})
	}
}

// TestMiddlewareDBErrorIs500 DB 故障（池不可达）→ 500 INTERNAL_ERROR 信封；
// 若此处误报 401 会把基础设施故障错归为客户端问题（误导客户端重注册）。
func TestMiddlewareDBErrorIs500(t *testing.T) {
	s := newTestSigner(t)
	tok, _, err := s.Issue("dev_abc", time.Now().UTC())
	if err != nil {
		t.Fatalf("Issue: %v", err)
	}

	req := httptest.NewRequest(http.MethodGet, "/api/v1/devices/me", nil)
	req.Header.Set("Authorization", "Bearer "+tok)
	rec := httptest.NewRecorder()
	Middleware(s, unreachablePool(t))(http.NotFoundHandler()).ServeHTTP(rec, req)

	if rec.Code != http.StatusInternalServerError {
		t.Fatalf("status = %d, want 500", rec.Code)
	}
	var body struct {
		Error string `json:"error"`
	}
	if err := json.Unmarshal(rec.Body.Bytes(), &body); err != nil {
		t.Fatalf("body not JSON: %v\n%s", err, rec.Body.String())
	}
	if body.Error != "INTERNAL_ERROR" {
		t.Errorf("error = %q, want INTERNAL_ERROR", body.Error)
	}
}

// TestDeviceIDFrom context 注入契约：Middleware 成功路径写入的键可被
// DeviceIDFrom 还原；无键/空串一律 (\"\", false)。
func TestDeviceIDFrom(t *testing.T) {
	if id, ok := DeviceIDFrom(context.Background()); ok || id != "" {
		t.Fatalf("empty ctx = (%q,%v), want (\"\",false)", id, ok)
	}
	ctx := context.WithValue(context.Background(), CtxDeviceID, "dev_xyz")
	id, ok := DeviceIDFrom(ctx)
	if !ok || id != "dev_xyz" {
		t.Fatalf("DeviceIDFrom = (%q,%v), want (dev_xyz,true)", id, ok)
	}
	// 空串视为未注入：防止空 device_id 下游误用
	if _, ok := DeviceIDFrom(context.WithValue(context.Background(), CtxDeviceID, "")); ok {
		t.Fatal("empty device_id must report ok=false")
	}
}

// TestBearerPrefixShape 防呆：Bearer 前缀契约长度 7（"Bearer "含空格），
// 被 Verify 前的截取逻辑依赖此形状。
func TestBearerPrefixShape(t *testing.T) {
	if len(bearerPrefix) != 7 || bearerPrefix != "Bearer " {
		t.Fatalf("bearerPrefix = %q, want %q", bearerPrefix, "Bearer ")
	}
}
