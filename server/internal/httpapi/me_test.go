package httpapi

import (
	"context"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"github.com/Haijie-Lee/AeroFold/server/internal/auth"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// newMeTestPool 不可达池（端口 1，与 devices_test.go devicesTestEnv 同口径）：
// PATCH 校验失败必须发生在任何 DB 访问之前，因此 400 断言不触网。
func newMeTestPool(t *testing.T) *store.Pool {
	t.Helper()
	pool, err := store.NewPool(t.Context(),
		"postgres://aerofold:aerofold_dev@127.0.0.1:1/aerofold?sslmode=disable")
	if err != nil {
		t.Fatalf("NewPool: %v", err)
	}
	t.Cleanup(pool.Close)
	return pool
}

// patchMeRequest 直接调 patchMeHandler（不经路由/中间件）：校验路径只需 handler 本体，
// context 注入 device_id 模拟 auth.Middleware 成功后的产物。
func patchMeRequest(t *testing.T, pool *store.Pool, body string) *httptest.ResponseRecorder {
	t.Helper()
	req := httptest.NewRequest(http.MethodPatch, "/api/v1/devices/me", strings.NewReader(body))
	req.Header.Set("Content-Type", "application/json")
	req = req.WithContext(context.WithValue(req.Context(), auth.CtxDeviceID, "dev_unittest000000000000"))
	rec := httptest.NewRecorder()
	patchMeHandler(pool).ServeHTTP(rec, req)
	return rec
}

// TestPatchMeValidation PATCH 白名单校验（400 VALIDATION_FAILED，全部先于 DB 访问）：
// 空体、两字段全缺、null 视同未出现（plan 裁定）、未知字段、类型非法、空名、129 字符名。
func TestPatchMeValidation(t *testing.T) {
	pool := newMeTestPool(t)
	cases := []struct {
		name string
		body string
	}{
		{"empty body", ``},
		{"all missing", `{}`},
		{"name null counts as absent", `{"name":null}`},
		{"paused null counts as absent", `{"receiving_paused":null}`},
		{"unknown field alone", `{"bogus":true}`},
		{"unknown field beside valid name", `{"name":"x","bogus":1}`},
		{"name wrong type", `{"name":123}`},
		{"paused wrong type", `{"receiving_paused":"yes"}`},
		{"name empty string", `{"name":""}`},
		{"name 129 chars", `{"name":"` + strings.Repeat("n", 129) + `"}`},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			rec := patchMeRequest(t, pool, tc.body)
			if rec.Code != http.StatusBadRequest {
				t.Fatalf("status = %d, want 400 (body: %s)", rec.Code, rec.Body.String())
			}
			if code := errorCode(t, rec); code != "VALIDATION_FAILED" {
				t.Errorf("error = %q, want VALIDATION_FAILED", code)
			}
		})
	}
}

// TestPatchMeWithoutAuthContext 中间件缺位（context 无主体）→ 401 兜底，
// 不得因装配疏漏走 500 泄露内部形态。
func TestPatchMeWithoutAuthContext(t *testing.T) {
	pool := newMeTestPool(t)
	req := httptest.NewRequest(http.MethodPatch, "/api/v1/devices/me", strings.NewReader(`{"name":"x"}`))
	rec := httptest.NewRecorder()
	patchMeHandler(pool).ServeHTTP(rec, req)
	if rec.Code != http.StatusUnauthorized {
		t.Fatalf("status = %d, want 401", rec.Code)
	}
	if code := errorCode(t, rec); code != "DEVICE_AUTH_FAILED" {
		t.Errorf("error = %q, want DEVICE_AUTH_FAILED", code)
	}
}

// TestMeRoutesRequireAuth 挂载回归：/me 三方法必须经 auth.Middleware（坏 token →
// 401 而非 404，证明路由存在且被包裹）；nil Config 下 /me 不挂载（404，A3 容忍）。
func TestMeRoutesRequireAuth(t *testing.T) {
	env := newDevicesTestEnv(t)
	for _, method := range []string{http.MethodGet, http.MethodPatch, http.MethodDelete} {
		var body io.Reader
		if method == http.MethodPatch {
			body = strings.NewReader(`{}`)
		}
		req := httptest.NewRequest(method, "/api/v1/devices/me", body)
		req.Header.Set("Authorization", "Bearer not-a-real-token")
		rec := httptest.NewRecorder()
		env.router.ServeHTTP(rec, req)
		if rec.Code != http.StatusUnauthorized {
			t.Fatalf("%s /me with bad token = %d, want 401 (mounted behind middleware)", method, rec.Code)
		}
	}

	h, err := NewRouter(Config{Version: "test-v1"})
	if err != nil {
		t.Fatalf("NewRouter nil config: %v", err)
	}
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/api/v1/devices/me", nil))
	if rec.Code != http.StatusNotFound {
		t.Fatalf("nil config GET /me = %d, want 404 (must not mount)", rec.Code)
	}
}
