package httpapi

// internal relay-usage 端点单测（SEC-05 Task 4；无 DB 无 tag——DB 相依路径
// （200 recorded:true / superseded）归 relayusage_integration_test.go）。负空间
// 编排（G2 彩排裁定）：占位恒注册断言可达（控制相，证明断言机械与路径拼写有效）
// → 真装配空 token 断言 404——路由不存在时 404 天然成立，控制相即其反证锚，
// 缺控制相的负断言为空洞绿。错 token 401 / 体校验 400 两用例在实现前因路由缺席
// 得 404 = RED 锚（本文件先于 handler 与路由装配落盘，RED 实录见 task-4-report）。

import (
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"github.com/Haijie-Lee/AeroFold/server/internal/relayquota"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// internalRelayTestToken 单测报告 token（字面值仅存于测试，不进 compose/基座）。
const internalRelayTestToken = "unit-test-relay-report-token"

// internalRelayDo 直击 internal 端点（不经 sessFixture——本面不走 auth.Middleware，
// Bearer = 报告 token 而非设备 JWT）；返回状态码与原始响应体。
func internalRelayDo(t *testing.T, h http.Handler, bearer, body string) (int, []byte) {
	t.Helper()
	var rd io.Reader
	if body != "" {
		rd = strings.NewReader(body)
	}
	req := httptest.NewRequest(http.MethodPost, "/api/v1/internal/relay-usage", rd)
	if bearer != "" {
		req.Header.Set("Authorization", "Bearer "+bearer)
	}
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	raw, err := io.ReadAll(rec.Body)
	if err != nil {
		t.Fatalf("read response body: %v", err)
	}
	return rec.Code, raw
}

// internalRelayTestRouter 装配 token 门控下的路由（零值 service struct 即可——
// 单测覆盖的链（401/400/404）全在 DB 相依点之前收口；三字段仅供挂载门缺一不挂检查）。
func internalRelayTestRouter(t *testing.T, token string) http.Handler {
	t.Helper()
	t.Setenv("AEROFOLD_RELAY_REPORT_TOKEN", token)
	mux, err := NewRouter(Config{
		Version:    "internal-relay-ut",
		Pool:       &store.Pool{},
		Sessions:   &session.Service{},
		RelayQuota: &relayquota.Service{},
	})
	if err != nil {
		t.Fatalf("NewRouter: %v", err)
	}
	return mux
}

// internalRelayErrCode 错误信封 error 字段解码（包内 integration 专用 sessDecode
// 带 build tag，非 tag 单测不得引用——本 helper 就地补位）。
func internalRelayErrCode(t *testing.T, raw []byte) string {
	t.Helper()
	var env struct {
		Error string `json:"error"`
	}
	if err := json.Unmarshal(raw, &env); err != nil {
		t.Fatalf("body not json: %v (%s)", err, raw)
	}
	return env.Error
}

// TestInternalRelayUsageRouteGatedOnToken 负空间编排（G2 彩排裁定逐字）：
// 相① 占位恒注册（假 handler 恒注册于同路径，不门控 token）断言 200 可达——若
// 路径拼错或断言机械失效，本相先红；相② 真装配空 token 断言 404——「不注册=
// 不存在」语义由相①反证锚定（404 非测试机械空洞所致）。
func TestInternalRelayUsageRouteGatedOnToken(t *testing.T) {
	ph := http.NewServeMux()
	ph.HandleFunc("POST /api/v1/internal/relay-usage", func(w http.ResponseWriter, _ *http.Request) {
		w.WriteHeader(http.StatusOK)
	})
	if code, _ := internalRelayDo(t, ph, internalRelayTestToken, `{"sid":"s","bytes_total":1}`); code != http.StatusOK {
		t.Fatalf("占位控制相 = %d, want 200（断言机械/路径拼写反证锚）", code)
	}

	// 空 token = 不注册（router.go 装配门控）→ 同路径 404
	mux := internalRelayTestRouter(t, "")
	if code, raw := internalRelayDo(t, mux, "", `{"sid":"s","bytes_total":1}`); code != http.StatusNotFound {
		t.Fatalf("空 token = %d (%s), want 404（路由不注册=端点不存在）", code, raw)
	}
}

// TestInternalRelayUsageWrongTokenRejected 错 token → 401 AUTH_FAILED（恒时比较
// 拒绝路径；实现前路由缺席得 404 = RED 锚）。
func TestInternalRelayUsageWrongTokenRejected(t *testing.T) {
	mux := internalRelayTestRouter(t, internalRelayTestToken)
	code, raw := internalRelayDo(t, mux, "wrong-token", `{"sid":"s","bytes_total":1}`)
	if code != http.StatusUnauthorized {
		t.Fatalf("错 token = %d (%s), want 401", code, raw)
	}
	if got := internalRelayErrCode(t, raw); got != "AUTH_FAILED" {
		t.Fatalf("error = %q, want AUTH_FAILED（契约 §2.2 词表）", got)
	}
}

// TestInternalRelayUsageBodyValidation token 正确：畸形 body 与 bytes_total≤0 →
// 400 VALIDATION_FAILED（校验链先于 DB 相依——与错 token 同理为 RED 锚）。
func TestInternalRelayUsageBodyValidation(t *testing.T) {
	mux := internalRelayTestRouter(t, internalRelayTestToken)
	for _, tc := range []struct{ name, body string }{
		{"畸形 json", `{not-json`},
		{"bytes_total=0", `{"sid":"s","bytes_total":0}`},
		{"bytes_total=-1", `{"sid":"s","bytes_total":-1}`},
	} {
		code, raw := internalRelayDo(t, mux, internalRelayTestToken, tc.body)
		if code != http.StatusBadRequest {
			t.Fatalf("%s = %d (%s), want 400", tc.name, code, raw)
		}
		if got := internalRelayErrCode(t, raw); got != "VALIDATION_FAILED" {
			t.Fatalf("%s error = %q, want VALIDATION_FAILED", tc.name, got)
		}
	}
}
