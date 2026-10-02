package httpapi

import (
	"context"
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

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

// TestPatchMeBodyTooLarge SEC-02 终审 I-1：PATCH /me 体上限与全 API 统一 1 MiB 对齐
// （map 解码形态历史上不经 decodeJSON——此处补闸；超限 413 先于一切校验与 DB）。
func TestPatchMeBodyTooLarge(t *testing.T) {
	pool := newMeTestPool(t)
	big := strings.Repeat("a", (1<<20)+1)
	rec := patchMeRequest(t, pool, `{"name":"`+big+`"}`)
	if rec.Code != http.StatusRequestEntityTooLarge {
		t.Fatalf("status = %d, want 413 (body head: %.80s)", rec.Code, rec.Body.String())
	}
	if code := errorCode(t, rec); code != "PAYLOAD_TOO_LARGE" {
		t.Errorf("error = %q, want PAYLOAD_TOO_LARGE", code)
	}
	okBig := strings.Repeat("a", (1<<20)-512)
	rec2 := patchMeRequest(t, pool, `{"name":"`+okBig+`"}`)
	if rec2.Code != http.StatusBadRequest || errorCode(t, rec2) != "VALIDATION_FAILED" {
		t.Errorf("near-limit body: status=%d code=%q, want 400 VALIDATION_FAILED（129 长度检查）", rec2.Code, errorCode(t, rec2))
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

// fixedRow 实现 pgx.Row（单方法接口），向 scanMeRow 注入固定行做单测。
type fixedRow struct{ vals []any }

func (f fixedRow) Scan(dest ...any) error {
	for i, d := range dest {
		switch v := d.(type) {
		case *string:
			s, ok := f.vals[i].(string)
			if !ok {
				return errors.New("fixedRow: type mismatch")
			}
			*v = s
		case *bool:
			b, ok := f.vals[i].(bool)
			if !ok {
				return errors.New("fixedRow: type mismatch")
			}
			*v = b
		case *time.Time:
			tm, ok := f.vals[i].(time.Time)
			if !ok {
				return errors.New("fixedRow: type mismatch")
			}
			*v = tm
		default:
			return errors.New("fixedRow: unsupported dest")
		}
	}
	return nil
}

// TestScanMeRowCreatedAtUTC 契约 §2.4 created_at = RFC 3339 UTC（Z 后缀）：
// pgx 从 timestamptz 扫出的 time 落 time.Local（TZ=Asia/Shanghai 即 +08:00 形态），
// 服务端必须归一 UTC 再序列化。固定非 UTC 时刻使断言在任意主机时区下确定性红：
// 未归一实现会原样输出 +08:00 形态。
func TestScanMeRowCreatedAtUTC(t *testing.T) {
	// 2026-01-02 03:04:05 +08:00（北京）= 2026-01-01T19:04:05Z
	loc := time.FixedZone("CST", 8*3600)
	row := fixedRow{vals: []any{
		"dev_x", "n", "windows", false, time.Date(2026, 1, 2, 3, 4, 5, 0, loc),
	}}
	resp, err := scanMeRow(row)
	if err != nil {
		t.Fatalf("scanMeRow: %v", err)
	}
	want := "2026-01-01T19:04:05Z"
	if resp.CreatedAt != want {
		t.Fatalf("created_at = %q, want %q (must be UTC Z form regardless of host TZ)", resp.CreatedAt, want)
	}
}
