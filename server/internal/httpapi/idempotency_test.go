package httpapi

// 幂等执法单测（U-C-01 T3 步骤 3，用例①-⑦）：内存 fake store 全本地可跑（无 Docker）。
// 真 Redis 链路（SET NX EX 原子门 + TTL）归集成用例 idempotency_integration_test.go
//（CI integration job 真跑，本地 skip——GC10）。

import (
	"bytes"
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/go-chi/chi/v5"
)

// fakeIdemStore 内存实现（SetNX 保真「存在即 false」原子语义）；calls 计数供
// 「handler 只执行一次 / 占位已 DEL」类断言。
type fakeIdemStore struct {
	mu    sync.Mutex
	vals  map[string]string
	calls map[string]int
}

func newFakeIdemStore() *fakeIdemStore {
	return &fakeIdemStore{vals: map[string]string{}, calls: map[string]int{}}
}

func (f *fakeIdemStore) Get(_ context.Context, key string) (string, bool, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.calls["Get"]++
	v, ok := f.vals[key]
	return v, ok, nil
}

func (f *fakeIdemStore) SetNX(_ context.Context, key, val string, _ time.Duration) (bool, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.calls["SetNX"]++
	if _, exists := f.vals[key]; exists {
		return false, nil
	}
	f.vals[key] = val
	return true, nil
}

func (f *fakeIdemStore) SetEx(_ context.Context, key, val string, _ time.Duration) error {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.calls["SetEx"]++
	f.vals[key] = val
	return nil
}

func (f *fakeIdemStore) Del(_ context.Context, key string) error {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.calls["Del"]++
	delete(f.vals, key)
	return nil
}

func (f *fakeIdemStore) count(name string) int {
	f.mu.Lock()
	defer f.mu.Unlock()
	return f.calls[name]
}

// postIdem 直调中间件包裹后的 handler（httptest.NewRecorder 面即可断言头/体/码）。
func postIdem(t *testing.T, h http.Handler, path, key, body string) *httptest.ResponseRecorder {
	t.Helper()
	req := httptest.NewRequest(http.MethodPost, path, strings.NewReader(body))
	if key != "" {
		req.Header.Set("Idempotency-Key", key)
	}
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	return rec
}

// idemEnvelope 错误信封投影（details.fields 字符串数组形断言面）。
type idemEnvelope struct {
	Error   string `json:"error"`
	Message string `json:"message"`
	Details struct {
		Fields []string `json:"fields"`
	} `json:"details"`
}

// assertIdemEnvelope 校验错误信封 error/message 两键（message 逐字防分支混打），
// 返回完整信封供调用方断言 details（Body 单次读尽——rec.Body 复读得 EOF）。
func assertIdemEnvelope(t *testing.T, rec *httptest.ResponseRecorder, wantCode, wantMessage string) idemEnvelope {
	t.Helper()
	var env idemEnvelope
	if err := json.NewDecoder(rec.Body).Decode(&env); err != nil {
		t.Fatalf("decode envelope: %v (body: %s)", err, rec.Body.String())
	}
	if env.Error != wantCode {
		t.Fatalf("error = %q, want %q", env.Error, wantCode)
	}
	if wantMessage != "" && env.Message != wantMessage {
		t.Fatalf("message = %q, want %q", env.Message, wantMessage)
	}
	return env
}

// TestIdempotencyMissingHeader 用例①：缺头 → 400 VALIDATION_FAILED 且
// details.fields[0]="Idempotency-Key"（字符串数组形逐字）；未触 store（拦截在读门之前）。
func TestIdempotencyMissingHeader(t *testing.T) {
	store := newFakeIdemStore()
	h := IdempotencyMiddleware(store)(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		t.Error("handler must not run")
	}))
	rec := postIdem(t, h, "/pair", "", `{}`)
	if rec.Code != http.StatusBadRequest {
		t.Fatalf("status = %d, want 400", rec.Code)
	}
	env := assertIdemEnvelope(t, rec, "VALIDATION_FAILED", "")
	if len(env.Details.Fields) != 1 || env.Details.Fields[0] != "Idempotency-Key" {
		t.Fatalf("details.fields = %v, want [Idempotency-Key]（字符串数组形）", env.Details.Fields)
	}
	if store.count("SetNX") != 0 {
		t.Fatalf("SetNX calls = %d, want 0（缺头在读门之前拦截）", store.count("SetNX"))
	}
}

// TestIdempotencyInvalidHeader 用例②：>128 字符 / 非可打印 ASCII（控制符与空格）→ 400。
func TestIdempotencyInvalidHeader(t *testing.T) {
	store := newFakeIdemStore()
	h := IdempotencyMiddleware(store)(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		t.Error("handler must not run")
	}))
	for name, key := range map[string]string{
		"too long":       strings.Repeat("a", 129),
		"control char":   "bad\x01key",
		"space in value": "bad key",
	} {
		rec := postIdem(t, h, "/pair", key, `{}`)
		if rec.Code != http.StatusBadRequest {
			t.Fatalf("%s: status = %d, want 400", name, rec.Code)
		}
		assertIdemEnvelope(t, rec, "VALIDATION_FAILED", "")
	}
}

// TestIdempotencyReplaySameBody 用例③：首请求真实执行 + 同 key 同体重放
// （status/body 一致 + Idempotency-Replayed: true），handler 恰执行一次。
func TestIdempotencyReplaySameBody(t *testing.T) {
	store := newFakeIdemStore()
	calls := 0
	h := IdempotencyMiddleware(store)(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		calls++
		// 201 + 定制体：重放面必须逐字节还原，200 默认值会掩盖捕获失真
		w.WriteHeader(http.StatusCreated)
		_, _ = w.Write([]byte(`{"created":true}`))
	}))
	first := postIdem(t, h, "/pair", "replay-key", `{"a":1}`)
	if first.Code != http.StatusCreated {
		t.Fatalf("first status = %d, want 201", first.Code)
	}
	if first.Header().Get("Idempotency-Replayed") != "" {
		t.Fatal("first response must not carry Idempotency-Replayed")
	}
	replay := postIdem(t, h, "/pair", "replay-key", `{"a":1}`)
	if replay.Code != http.StatusCreated {
		t.Fatalf("replay status = %d, want 201（原 status 还原）", replay.Code)
	}
	if replay.Body.String() != first.Body.String() {
		t.Fatalf("replay body = %q, want %q（逐字节一致）", replay.Body.String(), first.Body.String())
	}
	if replay.Header().Get("Idempotency-Replayed") != "true" {
		t.Fatalf("Idempotency-Replayed = %q, want true", replay.Header().Get("Idempotency-Replayed"))
	}
	if calls != 1 {
		t.Fatalf("handler calls = %d, want 1（重放不落 handler）", calls)
	}
}

// TestIdempotencyConflictDifferentBody 用例④：同 key 异体 → 409 IDEMPOTENCY_CONFLICT。
func TestIdempotencyConflictDifferentBody(t *testing.T) {
	store := newFakeIdemStore()
	h := IdempotencyMiddleware(store)(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.WriteHeader(http.StatusOK)
		_, _ = w.Write([]byte(`{"ok":true}`))
	}))
	if rec := postIdem(t, h, "/pair", "conflict-key", `{"a":1}`); rec.Code != http.StatusOK {
		t.Fatalf("first status = %d, want 200", rec.Code)
	}
	rec := postIdem(t, h, "/pair", "conflict-key", `{"a":2}`)
	if rec.Code != http.StatusConflict {
		t.Fatalf("status = %d, want 409", rec.Code)
	}
	assertIdemEnvelope(t, rec, "IDEMPOTENCY_CONFLICT", "")
}

// TestIdempotencyInFlightConflict 用例⑤：占位 IN_FLIGHT（并发首请求在途）→
// 409 且 message 逐字 "request in flight"。
func TestIdempotencyInFlightConflict(t *testing.T) {
	store := newFakeIdemStore()
	// 预置在途占位：模拟并发首请求已过 SetNX 门、快照未落（C-7 ⑤ 的单测等价面；
	// 真并发原子性由 SetNX 命令语义 + Redis 集成用例承担）
	store.vals[idemKeyPrefix+"POST:/pair:inflight"] = idemInFlight
	h := IdempotencyMiddleware(store)(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		t.Error("handler must not run while in flight")
	}))
	rec := postIdem(t, h, "/pair", "inflight", `{}`)
	if rec.Code != http.StatusConflict {
		t.Fatalf("status = %d, want 409", rec.Code)
	}
	assertIdemEnvelope(t, rec, "IDEMPOTENCY_CONFLICT", "request in flight")
}

// TestIdempotencyServerErrorAllowsRetry 用例⑥：首响应 5xx → 占位 DEL，重试可过
// （handler 第二次真实执行）。
func TestIdempotencyServerErrorAllowsRetry(t *testing.T) {
	store := newFakeIdemStore()
	calls := 0
	h := IdempotencyMiddleware(store)(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		calls++
		if calls == 1 {
			w.WriteHeader(http.StatusInternalServerError)
			_, _ = w.Write([]byte(`{"error":"INTERNAL_ERROR"}`))
			return
		}
		w.WriteHeader(http.StatusOK)
		_, _ = w.Write([]byte(`{"ok":true}`))
	}))
	first := postIdem(t, h, "/pair", "retry-key", `{}`)
	if first.Code != http.StatusInternalServerError {
		t.Fatalf("first status = %d, want 500", first.Code)
	}
	if store.count("Del") != 1 {
		t.Fatalf("Del calls = %d, want 1（5xx 清占位）", store.count("Del"))
	}
	retry := postIdem(t, h, "/pair", "retry-key", `{}`)
	if retry.Code != http.StatusOK {
		t.Fatalf("retry status = %d, want 200（占位已清，重试放行）", retry.Code)
	}
	if calls != 2 {
		t.Fatalf("handler calls = %d, want 2", calls)
	}
}

// TestIdempotencyPathScope 用例⑦：非三端点路径直通——无 Idempotency-Key 的请求
// 不经执法（路由层仅三处 withIdempotency 包裹点，本测试以同机制钉住直通语义：
// 未包裹路由零拦截 + withIdempotency(nil,·) 结构性透传）。
func TestIdempotencyPathScope(t *testing.T) {
	store := newFakeIdemStore()
	ok := http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.WriteHeader(http.StatusOK)
		_, _ = w.Write([]byte(`{}`))
	})
	r := chi.NewRouter()
	r.Post("/plain", ok) // 模拟非三端点：注册处不经 withIdempotency
	r.Post("/wrapped", withIdempotency(store, ok))
	if rec := postIdem(t, r, "/plain", "", `{}`); rec.Code != http.StatusOK {
		t.Fatalf("unwrapped path status = %d, want 200（无头直通）", rec.Code)
	}
	if rec := postIdem(t, r, "/wrapped", "", `{}`); rec.Code != http.StatusBadRequest {
		t.Fatalf("wrapped path without key = %d, want 400（对照组）", rec.Code)
	}
	// nil 容忍：store 缺席时包裹退化为原 handler（单测环境不装配 Redis 的装配面）
	if rec := postIdem(t, http.HandlerFunc(withIdempotency(nil, ok)), "/pair", "", `{}`); rec.Code != http.StatusOK {
		t.Fatalf("nil store status = %d, want 200（透传）", rec.Code)
	}
}

// TestIdempotencyPathInKey 用例③-④的键域补充：{path} 取 r.URL.Path 实际路径
// （C-7 机制①）——同 key 异路径互不串门（重放域 = 同资源路径）。
func TestIdempotencyPathInKey(t *testing.T) {
	store := newFakeIdemStore()
	calls := 0
	h := IdempotencyMiddleware(store)(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		calls++
		_, _ = w.Write([]byte(`{"ok":true}`))
	}))
	if rec := postIdem(t, h, "/sessions/sess_A/candidates", "path-key", `{}`); rec.Code != http.StatusOK {
		t.Fatalf("first status = %d", rec.Code)
	}
	rec := postIdem(t, h, "/sessions/sess_B/candidates", "path-key", `{}`)
	if rec.Code != http.StatusOK || calls != 2 {
		t.Fatalf("second = %d, calls = %d, want 200/2（异路径同 key 不串门）", rec.Code, calls)
	}
	if store.count("SetNX") != 2 {
		t.Fatalf("SetNX calls = %d, want 2", store.count("SetNX"))
	}
}

// TestIdempotencyBodyTooLarge body 超 1MiB → 413 PAYLOAD_TOO_LARGE（码表既有行）。
func TestIdempotencyBodyTooLarge(t *testing.T) {
	store := newFakeIdemStore()
	h := IdempotencyMiddleware(store)(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		t.Error("handler must not run")
	}))
	rec := postIdem(t, h, "/pair", "big-key", `{"pad":"`+strings.Repeat("a", idemBodyMaxBytes)+`"}`)
	if rec.Code != http.StatusRequestEntityTooLarge {
		t.Fatalf("status = %d, want 413", rec.Code)
	}
	assertIdemEnvelope(t, rec, "PAYLOAD_TOO_LARGE", "")
}

// TestIdempotencyRecorderCapture 捕获器负向：WriteHeader 非 200 首拍即定（5xx 判定
// 以捕获 status 为准——C-7 机制②），Write 全量入缓冲。
func TestIdempotencyRecorderCapture(t *testing.T) {
	base := httptest.NewRecorder()
	rec := &idemResponseRecorder{ResponseWriter: base, status: http.StatusOK}
	rec.WriteHeader(http.StatusTeapot)
	_, _ = rec.Write([]byte("hello")) // errcheck：内存缓冲 Write 不失败，显式弃 error（CI 36233281738 lint 尾巴）
	if rec.status != http.StatusTeapot {
		t.Fatalf("captured status = %d, want 418", rec.status)
	}
	if !bytes.Equal(rec.body.Bytes(), []byte("hello")) {
		t.Fatalf("captured body = %q, want hello", rec.body.String())
	}
}
