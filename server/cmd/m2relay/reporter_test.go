// reporter_test.go 承载会话终局上报器单测（SEC-05 plan T5 验证期望）：
//   - 空 token = 特性关（newReporter 返 nil，不产出消费者）
//   - nil 接收者自查（彩排裁定：方法值合法但须自查，Report 零 panic）
//   - POST 面：路径 / Bearer 头 / body JSON 逐字节（`{"sid":...,"bytes_total":N}`）
//   - 非 2xx 恰一次重试；再败 drop+slog warn（G3：sid %.8s 脱敏）
//   - 有界队列打满 → drop 不阻塞（G5：enqueue 非阻塞 select-default）
package main

import (
	"bytes"
	"fmt"
	"io"
	"log/slog"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/relay"
)

// syncBuffer 互斥保护的捕获缓冲：slog 消费者 goroutine 并发写入 + waitFor 轮询闭包
// 读取，两侧共享同一 buffer——无锁 bytes.Buffer 在 -race 下是数据竞态（v2 实证）。
type syncBuffer struct {
	mu  sync.Mutex
	buf bytes.Buffer
}

func (b *syncBuffer) Write(p []byte) (int, error) {
	b.mu.Lock()
	defer b.mu.Unlock()
	return b.buf.Write(p)
}

func (b *syncBuffer) String() string {
	b.mu.Lock()
	defer b.mu.Unlock()
	return b.buf.String()
}

// captureSlog 捕获 slog 默认 logger 输出（drop warn 断言面）。经 slog.SetDefault 换
// handler 而非置换 os.Stderr——log 包 init 时已持有原 *os.File 值，事后置换变量捕不到。
func captureSlog(t *testing.T) *syncBuffer {
	t.Helper()
	var out syncBuffer
	prev := slog.Default()
	slog.SetDefault(slog.New(slog.NewTextHandler(&out, nil)))
	t.Cleanup(func() { slog.SetDefault(prev) })
	return &out
}

// waitFor 轮询断言面（消费者异步到达，禁止盲 sleep 猜时序）。
func waitFor(cond func() bool, within time.Duration) bool {
	deadline := time.Now().Add(within)
	for !cond() && time.Now().Before(deadline) {
		time.Sleep(5 * time.Millisecond)
	}
	return cond()
}

func TestReporterNilToken(t *testing.T) {
	if rep := newReporter("http://127.0.0.1:1/usage", ""); rep != nil {
		t.Fatalf("newReporter with empty token = %+v, want nil (feature off)", rep)
	}
}

func TestReporterNilReceiver(t *testing.T) {
	var r *reporter
	// 不 panic 即过：nil 接收者方法值（var _ func(relay.SessionEndStats) = r.Report）合法，
	// hub 侧 OnSessionEnd != nil 判定链外的一切兜底都靠这行自查
	r.Report(relay.SessionEndStats{SID: "abcd1234", HostIn: 1, GuestIn: 2})
}

func TestReporterPostPayload(t *testing.T) {
	type call struct {
		path string
		auth string
		body string
	}
	calls := make(chan call, 4)
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		b, _ := io.ReadAll(r.Body)
		calls <- call{path: r.URL.Path, auth: r.Header.Get("Authorization"), body: string(b)}
		w.WriteHeader(http.StatusOK)
	}))
	defer srv.Close()

	rep := newReporter(srv.URL+"/api/v1/internal/relay-usage", "tok-123")
	if rep == nil {
		t.Fatal("newReporter with token = nil, want reporter")
	}
	t.Cleanup(rep.Close)
	rep.Report(relay.SessionEndStats{SID: "sid-0001", HostIn: 30, GuestIn: 12})
	select {
	case c := <-calls:
		if c.path != "/api/v1/internal/relay-usage" {
			t.Fatalf("POST path = %q, want /api/v1/internal/relay-usage", c.path)
		}
		if c.auth != "Bearer tok-123" {
			t.Fatalf("Authorization = %q, want Bearer tok-123", c.auth)
		}
		// 逐字节断言：struct 字段序=marshal 序（map 形态会被按键序重排打破契约）
		if c.body != `{"sid":"sid-0001","bytes_total":42}` {
			t.Fatalf("body = %s, want exact {\"sid\":...,\"bytes_total\":N} (30+12=42)", c.body)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("no POST observed within 2s")
	}
}

func TestReporterRetryOnceThenSuccess(t *testing.T) {
	var hits atomic.Int64
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		if hits.Add(1) == 1 {
			w.WriteHeader(http.StatusInternalServerError)
			return
		}
		w.WriteHeader(http.StatusOK)
	}))
	defer srv.Close()

	rep := newReporter(srv.URL, "tok")
	rep.retryBackoff = time.Millisecond // 见 reporter.go 字段注：send→recv 先序保证注入无竞态
	t.Cleanup(rep.Close)
	rep.Report(relay.SessionEndStats{SID: "retry-sid", HostIn: 1})
	if !waitFor(func() bool { return hits.Load() == 2 }, 2*time.Second) {
		t.Fatalf("hits = %d, want 2 (exactly one retry after non-2xx)", hits.Load())
	}
}

func TestReporterRetryExhaustedDrops(t *testing.T) {
	buf := captureSlog(t)
	var hits atomic.Int64
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		hits.Add(1)
		w.WriteHeader(http.StatusInternalServerError)
	}))
	defer srv.Close()

	rep := newReporter(srv.URL, "tok")
	rep.retryBackoff = time.Millisecond
	t.Cleanup(rep.Close)
	rep.Report(relay.SessionEndStats{SID: "drop-sid-abcdef", HostIn: 1})
	if !waitFor(func() bool { return hits.Load() == 2 }, 2*time.Second) {
		t.Fatalf("hits = %d, want 2 (one retry, no more)", hits.Load())
	}
	// drop warn 落盘窗：hits==2 后 warn 同拍写出，5ms 轮询粒度足够
	if !waitFor(func() bool {
		return strings.Contains(buf.String(), "relay usage report dropped sid=drop-sid")
	}, time.Second) {
		t.Fatalf("slog output missing drop warn with %.8s sid:\n%s", "drop-sid", buf.String())
	}
}

func TestReporterQueueDrop(t *testing.T) {
	buf := captureSlog(t)
	block := make(chan struct{})
	var inflight atomic.Int64
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		inflight.Add(1)
		select {
		case <-block:
		case <-time.After(3 * time.Second): // 兜底放行：测试失败路径上 httptest.Close 不永挂
		}
		w.WriteHeader(http.StatusOK)
	}))
	defer srv.Close()

	rep := newReporter(srv.URL, "tok")
	t.Cleanup(rep.Close)
	// #1 被消费钉死在在途 POST（队列只进不出）；#2..#257 占满 256 缓冲；#258 起必 drop
	rep.Report(relay.SessionEndStats{SID: "inflight-sid"})
	if !waitFor(func() bool { return inflight.Load() == 1 }, 2*time.Second) {
		t.Fatal("consumer never picked up first report (in-flight block not established)")
	}
	for i := 0; i < reportQueueCap; i++ {
		rep.Report(relay.SessionEndStats{SID: fmt.Sprintf("fill-%04d", i)})
	}
	rep.Report(relay.SessionEndStats{SID: "overflow-sid-xyz"}) // 队满：必须立刻返回（select-default）并 drop
	if !waitFor(func() bool {
		return strings.Contains(buf.String(), "relay usage report dropped sid=overflow")
	}, time.Second) {
		t.Fatalf("queue overflow must drop+warn (non-blocking enqueue):\n%s", buf.String())
	}
	close(block) // 放行在途 POST，Close 才能在上限内排空返回
	rep.Close()
}
