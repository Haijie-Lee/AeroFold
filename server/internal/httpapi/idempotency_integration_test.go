//go:build integration

// 幂等执法集成测试（U-C-01 T3 步骤 4）：真 Redis 走首请求+重放全链一条——
// SetNX 原子门、SETEX 快照、Idempotency-Replayed 头的命令语义面（fake store 无从
// 证明）。REDIS_ADDR 未设时 skip（本地无 Docker 属预期，CI integration job 真跑，
// compose 已起 redis——GC10：skip 合法但不作证据）。
package httpapi_test

import (
	"context"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"strings"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/httpapi"
	"github.com/Haijie-Lee/AeroFold/server/internal/redisc"
)

func TestIdempotencyRedisReplayChain(t *testing.T) {
	redisAddr := os.Getenv("REDIS_ADDR")
	if redisAddr == "" {
		t.Skip("REDIS_ADDR not set")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	rdb, err := redisc.New(ctx, redisAddr, "")
	if err != nil {
		t.Fatalf("redisc.New: %v", err)
	}
	defer func() { _ = rdb.Close() }()

	store := httpapi.NewIdemStore(rdb)
	calls := 0
	h := httpapi.IdempotencyMiddleware(store)(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		calls++
		w.WriteHeader(http.StatusOK)
		_, _ = w.Write([]byte(`{"ok":"first"}`))
	}))
	ts := httptest.NewServer(h)
	defer ts.Close()

	// 唯一键防跨运行残留（CI Redis 持久态）；收尾清理同 ratelimit cleanup 口径
	key := "idem-it-" + time.Now().Format("150405.000000000")
	t.Cleanup(func() {
		cleanCtx, cleanCancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cleanCancel()
		_ = rdb.Del(cleanCtx, "idem:v1:POST:/pair:"+key)
	})

	// 首请求：真实执行、无重放头
	first := postForIdem(t, ts, "/pair", key, `{"a":1}`)
	if first.status != http.StatusOK {
		t.Fatalf("first status = %d, want 200 (body: %s)", first.status, first.body)
	}
	if first.header != "" {
		t.Fatal("first response must not carry Idempotency-Replayed")
	}

	// 重放：同 key 同体 → 200 + 同体 + Idempotency-Replayed: true，handler 不再执行
	replay := postForIdem(t, ts, "/pair", key, `{"a":1}`)
	if replay.status != http.StatusOK {
		t.Fatalf("replay status = %d, want 200", replay.status)
	}
	if replay.header != "true" {
		t.Fatalf("Idempotency-Replayed = %q, want true", replay.header)
	}
	if replay.body != first.body {
		t.Fatalf("replay body = %q, want %q", replay.body, first.body)
	}
	if calls != 1 {
		t.Fatalf("handler calls = %d, want 1", calls)
	}
}

// idemResponse 集成面响应投影（body 已读尽，避免泄漏 resp.Body 生命周期）。
type idemResponse struct {
	status int
	header string // Idempotency-Replayed 头值
	body   string
}

// postForIdem 发 POST 并读尽响应（本文件专用，避免与既有集成 helper 撞名）。
func postForIdem(t *testing.T, ts *httptest.Server, path, key, body string) idemResponse {
	t.Helper()
	req, err := http.NewRequest(http.MethodPost, ts.URL+path, strings.NewReader(body))
	if err != nil {
		t.Fatalf("new request: %v", err)
	}
	req.Header.Set("Idempotency-Key", key)
	resp, err := ts.Client().Do(req)
	if err != nil {
		t.Fatalf("POST %s: %v", path, err)
	}
	defer func() { _ = resp.Body.Close() }()
	raw, err := io.ReadAll(resp.Body)
	if err != nil {
		t.Fatalf("read body: %v", err)
	}
	return idemResponse{status: resp.StatusCode, header: resp.Header.Get("Idempotency-Replayed"), body: string(raw)}
}
