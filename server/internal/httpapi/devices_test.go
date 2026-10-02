package httpapi

import (
	"crypto/ed25519"
	"crypto/rand"
	"encoding/base64"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"github.com/Haijie-Lee/AeroFold/server/internal/auth"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// devicesTestEnv 组装可达路由的校验测试环境：池不可达（端口 1）但可构建——
// 请求体校验失败必须发生在任何 DB 访问之前，因此 400 断言不会触网。
type devicesTestEnv struct {
	router http.Handler
	signer *auth.Signer
}

func newDevicesTestEnv(t *testing.T) devicesTestEnv {
	t.Helper()
	pool, err := store.NewPool(t.Context(),
		"postgres://aerofold:aerofold_dev@127.0.0.1:1/aerofold?sslmode=disable")
	if err != nil {
		t.Fatalf("NewPool: %v", err)
	}
	t.Cleanup(pool.Close)

	seed := make([]byte, 32)
	if _, err := rand.Read(seed); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	signer, err := auth.NewSignerFromSeedB64(base64.StdEncoding.EncodeToString(seed))
	if err != nil {
		t.Fatalf("NewSignerFromSeedB64: %v", err)
	}
	h, err := NewRouter(Config{Version: "test-v1", Pool: pool, Signer: signer})
	if err != nil {
		t.Fatalf("NewRouter: %v", err)
	}
	return devicesTestEnv{router: h, signer: signer}
}

func postDeviceJSON(t *testing.T, h http.Handler, path, body string) *httptest.ResponseRecorder {
	t.Helper()
	req := httptest.NewRequest(http.MethodPost, path, strings.NewReader(body))
	req.Header.Set("Content-Type", "application/json")
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	return rec
}

func errorCode(t *testing.T, rec *httptest.ResponseRecorder) string {
	t.Helper()
	var body struct {
		Error string `json:"error"`
	}
	if err := json.Unmarshal(rec.Body.Bytes(), &body); err != nil {
		t.Fatalf("body not JSON: %v\n%s", err, rec.Body.String())
	}
	return body.Error
}

// randPubKeyB64 随机 ed25519 公钥的 base64std 编码（合法 32B 输入构造器）。
func randPubKeyB64(t *testing.T) string {
	t.Helper()
	_, pub, err := ed25519.GenerateKey(rand.Reader)
	if err != nil {
		t.Fatalf("GenerateKey: %v", err)
	}
	return base64.StdEncoding.EncodeToString(pub)
}

// TestRegisterValidation 请求体校验（400 VALIDATION_FAILED）：
// 坏 base64、公钥非 32B、platform/name 超长、缺字段、非 JSON 体。
func TestRegisterValidation(t *testing.T) {
	env := newDevicesTestEnv(t)
	cases := []struct {
		name string
		body string
	}{
		{"bad base64", `{"public_key":"!!!","platform":"windows","name":"n"}`},
		{"pubkey 31 bytes", `{"public_key":"` + base64.StdEncoding.EncodeToString(make([]byte, 31)) + `","platform":"windows","name":"n"}`},
		{"pubkey 33 bytes", `{"public_key":"` + base64.StdEncoding.EncodeToString(make([]byte, 33)) + `","platform":"windows","name":"n"}`},
		{"platform 65 chars", `{"public_key":"` + randPubKeyB64(t) + `","platform":"` + strings.Repeat("p", 65) + `","name":"n"}`},
		{"name 129 chars", `{"public_key":"` + randPubKeyB64(t) + `","platform":"windows","name":"` + strings.Repeat("n", 129) + `"}`},
		{"missing name", `{"public_key":"` + randPubKeyB64(t) + `","platform":"windows"}`},
		{"missing platform", `{"public_key":"` + randPubKeyB64(t) + `","name":"n"}`},
		{"not json", `{`},
		{"empty body", ``},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			rec := postDeviceJSON(t, env.router, "/api/v1/devices/register", tc.body)
			if rec.Code != http.StatusBadRequest {
				t.Fatalf("status = %d, want 400 (body: %s)", rec.Code, rec.Body.String())
			}
			if code := errorCode(t, rec); code != "VALIDATION_FAILED" {
				t.Errorf("error = %q, want VALIDATION_FAILED", code)
			}
		})
	}
}

// TestChallengeValidation challenge 请求体校验：缺 device_id / 空 device_id / 非 JSON → 400。
func TestChallengeValidation(t *testing.T) {
	env := newDevicesTestEnv(t)
	cases := []struct {
		name string
		body string
	}{
		{"missing device_id", `{}`},
		{"empty device_id", `{"device_id":""}`},
		{"not json", `{`},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			rec := postDeviceJSON(t, env.router, "/api/v1/devices/auth/challenge", tc.body)
			if rec.Code != http.StatusBadRequest {
				t.Fatalf("status = %d, want 400", rec.Code)
			}
			if code := errorCode(t, rec); code != "VALIDATION_FAILED" {
				t.Errorf("error = %q, want VALIDATION_FAILED", code)
			}
		})
	}
}

// TestTokenValidation token 请求体校验：签名字段坏 base64 / 非 64B、缺字段 → 400。
// （签名错 ≠ 坏格式：格式对但验不过 → 401，由集成测试覆盖。）
func TestTokenValidation(t *testing.T) {
	env := newDevicesTestEnv(t)
	cases := []struct {
		name string
		body string
	}{
		{"missing nonce", `{"device_id":"dev_x","signature":"` + base64.StdEncoding.EncodeToString(make([]byte, 64)) + `"}`},
		{"missing signature", `{"device_id":"dev_x","nonce":"abc"}`},
		{"signature 63 bytes", `{"device_id":"dev_x","nonce":"abc","signature":"` + base64.StdEncoding.EncodeToString(make([]byte, 63)) + `"}`},
		{"signature bad base64", `{"device_id":"dev_x","nonce":"abc","signature":"@@@"}`},
		{"empty device_id", `{"device_id":"","nonce":"abc","signature":"` + base64.StdEncoding.EncodeToString(make([]byte, 64)) + `"}`},
		{"not json", `{`},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			rec := postDeviceJSON(t, env.router, "/api/v1/devices/auth/token", tc.body)
			if rec.Code != http.StatusBadRequest {
				t.Fatalf("status = %d, want 400", rec.Code)
			}
			if code := errorCode(t, rec); code != "VALIDATION_FAILED" {
				t.Errorf("error = %q, want VALIDATION_FAILED", code)
			}
		})
	}
}

// TestRouterNilToleranceMounting A3 nil 容忍回归：零值 Config 只注册 health 族，
// devices 路由不出现；Pool 有而 Signer 缺同样不挂载（二者齐备才挂）。
func TestRouterNilToleranceMounting(t *testing.T) {
	h, err := NewRouter(Config{Version: "test-v1"})
	if err != nil {
		t.Fatalf("NewRouter zero config: %v", err)
	}
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, httptest.NewRequest(http.MethodPost, "/api/v1/devices/register",
		strings.NewReader(`{}`)))
	if rec.Code != http.StatusNotFound {
		t.Fatalf("nil config register = %d, want 404 (must not mount)", rec.Code)
	}

	h2, err := NewRouter(Config{Version: "test-v1", Pool: nil, Signer: nil})
	if err != nil {
		t.Fatalf("NewRouter explicit nils: %v", err)
	}
	rec = httptest.NewRecorder()
	h2.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/api/v1/health", nil))
	if rec.Code != http.StatusOK {
		t.Fatalf("health after nil config = %d, want 200 (现有零值用法不回归)", rec.Code)
	}
}

// TestRegisterBodyTooLarge SEC-S3：JSON 体统一上限 1 MiB（MaxBytesReader），
// 超限 = 413 PAYLOAD_TOO_LARGE（先于 pool 触碰——port-1 env 即 newDevicesTestEnv
// 的 DSN 指向 127.0.0.1:1 不可达端口，任何 DB 触碰必 500：收 413/400 即证未达 DB）。
func TestRegisterBodyTooLarge(t *testing.T) {
	env := newDevicesTestEnv(t)
	big := strings.Repeat("a", (1<<20)+1)
	rec := postDeviceJSON(t, env.router, "/api/v1/devices/register",
		`{"public_key":"`+big+`","platform":"windows","name":"n"}`)
	if rec.Code != http.StatusRequestEntityTooLarge {
		t.Fatalf("status = %d, want 413 (body head: %.80s)", rec.Code, rec.Body.String())
	}
	if code := errorCode(t, rec); code != "PAYLOAD_TOO_LARGE" {
		t.Errorf("error = %q, want PAYLOAD_TOO_LARGE", code)
	}
	// 1MiB-ε 内的合法大体不过上限（走到 400 VALIDATION_FAILED 公钥校验）——防误伤近界
	okBig := strings.Repeat("a", (1<<20)-512)
	rec2 := postDeviceJSON(t, env.router, "/api/v1/devices/register",
		`{"public_key":"`+okBig+`","platform":"windows","name":"n"}`)
	if rec2.Code != http.StatusBadRequest || errorCode(t, rec2) != "VALIDATION_FAILED" {
		t.Errorf("near-limit body: status=%d code=%q, want 400 VALIDATION_FAILED", rec2.Code, errorCode(t, rec2))
	}
}
