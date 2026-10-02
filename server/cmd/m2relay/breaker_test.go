// breaker_test.go 承载 m2relay 带宽成本熔断具名测试（U-M2-06 plan T4，六具名全名锚定）：
//   - breaker_on_by_default：env 缺 → 250MB/s 出厂默认开；显式 BYTES_PER_S=0 逃生口（off）
//   - breaker_opens_over_threshold：真实数据腿推流越阈 → 503+Retry-After+计数+gauge=1
//   - breaker_hysteresis_no_flap：超阈开 → 同窗速率 < open×0.5 持续窗长 → 恢复；开窗期内瞬时低速率不恢复
//   - breaker_min_open_time：降流即刻仍 open 直至 minOpen
//   - breaker_env_invalid_falls_back：坏值 → warn+default（出厂默认）
//   - breaker_shaper_untouched：熔断开期间既有腿 CREDIT 授予序列不变（shaper 回归锚）
//
// 时间轴纪律（litmus-C3）：M2RELAY_BREAKER_WINDOW_S/MIN_OPEN_S 经 env 调小（1/1、1/2）压缩，
// 禁长真 sleep；桶时间源=time.Now（矩阵无注入钟面契约）。判定点在缺票检查之前 → 空票探测
// 即判别器：open=503、close 放行=400（missing ticket）。
package main

import (
	"context"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"os"
	"strconv"
	"strings"
	"testing"
	"time"

	"github.com/coder/websocket"
	"github.com/prometheus/client_golang/prometheus/testutil"

	"github.com/Haijie-Lee/AeroFold/server/internal/relay"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayticket"
)

// breakerEnvConfig 经 env 三件装配 breaker 配置（litmus-C3：时间轴压缩走 env 而非注入钟面；
// TICKET_KEY 同经 env——判定点在其检查之后，装配必须给非空 key）。
func breakerEnvConfig(t *testing.T, bytesPerS, windowS, minOpenS int64) config {
	t.Helper()
	t.Setenv("M2RELAY_TICKET_KEY", "test-ticket-key")
	t.Setenv("M2RELAY_BREAKER_BYTES_PER_S", strconv.FormatInt(bytesPerS, 10))
	t.Setenv("M2RELAY_BREAKER_WINDOW_S", strconv.FormatInt(windowS, 10))
	t.Setenv("M2RELAY_BREAKER_MIN_OPEN_S", strconv.FormatInt(minOpenS, 10))
	return loadConfig()
}

// breakerAttempt 空票打 /pair：open → 503 breaker；close 放行 → 400 missing ticket。
func breakerAttempt(a *app) *httptest.ResponseRecorder {
	rec := httptest.NewRecorder()
	a.handler().ServeHTTP(rec, httptest.NewRequest(http.MethodGet, pathPair+"?ticket=", nil))
	return rec
}

// captureStderr 捕获 fn 期间写往 os.Stderr 的输出（envInt64/newBreaker 告警断言面）。
func captureStderr(t *testing.T, fn func()) string {
	t.Helper()
	r, w, err := os.Pipe()
	if err != nil {
		t.Fatalf("pipe: %v", err)
	}
	old := os.Stderr
	os.Stderr = w
	defer func() { os.Stderr = old }()
	fn()
	if err := w.Close(); err != nil {
		t.Fatalf("close stderr pipe: %v", err)
	}
	out, err := io.ReadAll(r)
	if err != nil {
		t.Fatalf("read stderr pipe: %v", err)
	}
	return string(out)
}

// newBreakerPairFixture 同 main_test.go newPairFixture 先例形态（真实 WS 面 + 自持
// *http.Server + host→guest 顺序挂满双腿），但 config 由调用方注入（breaker 测试经
// env 压缩时间轴后 loadConfig 装配）。
func newBreakerPairFixture(t *testing.T, c config) *pairFixture {
	t.Helper()
	a := newApp(c)
	ln, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen: %v", err)
	}
	f := &pairFixture{a: a, ln: ln, pairDone: make(chan struct{}, 16)}
	root := a.handler()
	srv := &http.Server{Handler: http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == pathPair {
			defer func() { f.pairDone <- struct{}{} }()
		}
		root.ServeHTTP(w, r)
	})}
	a.srv = srv
	f.srv = srv
	go func() { _ = srv.Serve(ln) }()
	t.Cleanup(func() { _ = srv.Close() })

	sid := "0123456789abcdef0123456789abcdef"
	hostTok := mustMint(t, a.cfg.ticketKey, sid, relayticket.RoleHost)
	guestTok := mustMint(t, a.cfg.ticketKey, sid, relayticket.RoleGuest)
	addr := ln.Addr().String()
	dial := func(tok string) *websocket.Conn {
		t.Helper()
		ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		ws, _, err := websocket.Dial(ctx, "ws://"+addr+pathPair+"?ticket="+tok, nil)
		if err != nil {
			t.Fatalf("dial: %v", err)
		}
		return ws
	}
	readCredit := func(ws *websocket.Conn, name string) {
		t.Helper()
		ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		_, data, err := ws.Read(ctx)
		if err != nil {
			t.Fatalf("%s first frame: %v", name, err)
		}
		if len(data) != 8 {
			t.Fatalf("%s first frame len = %d, want 8 (CREDIT)", name, len(data))
		}
	}
	f.hws = dial(hostTok)
	readCredit(f.hws, "host")
	f.gws = dial(guestTok)
	readCredit(f.gws, "guest")
	return f
}

// pushBytes 经 host→guest 数据腿推 total 字节并等 guest 排干（shaper 禁用时零整形）。
// ingress(host)+egress(guest) 双计 2×total 进滑窗（R1-RA12：CREDIT 帧不计）。
func pushBytes(t *testing.T, f *pairFixture, total int) {
	t.Helper()
	drained := make(chan int, 1)
	go func() {
		got := 0
		for got < total {
			ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
			_, data, err := f.gws.Read(ctx)
			cancel()
			if err != nil {
				drained <- -1
				return
			}
			got += len(data)
		}
		drained <- got
	}()
	chunk := make([]byte, 32768)
	sent := 0
	for sent < total {
		ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		err := f.hws.Write(ctx, websocket.MessageBinary, chunk)
		cancel()
		if err != nil {
			t.Fatalf("push write: %v", err)
		}
		sent += len(chunk)
	}
	select {
	case got := <-drained:
		if got != total {
			t.Fatalf("guest drained %d bytes, want %d", got, total)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("guest drain timeout")
	}
}

// readTickerCredit 断言授予泵节拍帧到站（fixture readCredit 只覆盖 attach 首帧，
// 1s ticker 的后续 CREDIT 由本 helper 读； GrantsTick 每拍对 RELAYED 双腿各发一枚 8B 帧）。
func readTickerCredit(t *testing.T, ws *websocket.Conn, name string) {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), 4*time.Second)
	defer cancel()
	_, data, err := ws.Read(ctx)
	if err != nil {
		t.Fatalf("%s grant tick frame: %v", name, err)
	}
	if len(data) != 8 {
		t.Fatalf("%s grant frame len = %d, want 8 (CREDIT)", name, len(data))
	}
}

// breaker_on_by_default：env 缺 → bytesPerS=250000000（2Gbps 出厂默认开，>单 IP 合法上界
// 200MB/s 不误触，SEC-S5）→ breaker 装配非 nil；显式 BYTES_PER_S=0 逃生口保留 → nil（off）。
func TestBreakerOnByDefault(t *testing.T) {
	c := loadConfig() // 无 env：出厂默认开
	if c.breakerBytesPerS != 250_000_000 {
		t.Fatalf("default bytesPerS = %d, want 250000000 (2Gbps factory default)", c.breakerBytesPerS)
	}
	if b := newBreaker(c, func(bool) {}); b == nil {
		t.Fatal("breaker must be assembled by default (on), got nil")
	}
	// 逃生口：显式 0=off（envInt64 原样透传 0 → newBreaker nil）
	t.Setenv("M2RELAY_BREAKER_BYTES_PER_S", "0")
	c = loadConfig()
	if c.breakerBytesPerS != 0 {
		t.Fatalf("explicit 0 must stay 0 (off), got %d", c.breakerBytesPerS)
	}
	if b := newBreaker(c, func(bool) {}); b != nil {
		t.Fatalf("explicit BYTES_PER_S=0 must keep breaker nil (escape hatch), got %+v", b)
	}
}

// breaker_opens_over_threshold：真实数据腿推流越阈 → 503+Retry-After 头在+计数+gauge=1。
func TestBreakerOpensOverThreshold(t *testing.T) {
	t.Setenv("M2RELAY_SHAPER_ENABLED", "false") // 推流零整形：合成速率推流不等 CREDIT
	c := breakerEnvConfig(t, 1000, 3, 1)        // 阈 1000B/s、窗 3s（容忍推流跨秒界）、minOpen 1s
	f := newBreakerPairFixture(t, c)
	a := f.a

	// 预初始化 0（R2-RB7 同款：带标签 counter 首观测前无序列，抓取断言会扑空）
	if n := testutil.ToFloat64(a.m.pairRejected.WithLabelValues("breaker_open")); n != 0 {
		t.Fatalf("pre-init relay_pair_rejected_total{breaker_open} must be 0, got %v", n)
	}
	if g := testutil.ToFloat64(a.m.breakerOpen); g != 0 {
		t.Fatalf("pre-init relay_breaker_open must be 0, got %v", g)
	}

	pushBytes(t, f, 65536) // 窗内 Σ≥2×64KiB（egress 最坏滞后也有 ingress 64KiB）→ 速率 ≫ 1000B/s

	rec := breakerAttempt(a)
	if rec.Code != http.StatusServiceUnavailable {
		t.Fatalf("over-threshold pair: got %d, want 503", rec.Code)
	}
	if !strings.Contains(rec.Body.String(), "relay bandwidth breaker open") {
		t.Fatalf("503 body = %q, want text `relay bandwidth breaker open`", rec.Body.String())
	}
	ra, err := strconv.Atoi(rec.Header().Get("Retry-After"))
	if err != nil || ra < 1 {
		t.Fatalf("Retry-After header = %q, want positive integer", rec.Header().Get("Retry-After"))
	}
	if g := testutil.ToFloat64(a.m.breakerOpen); g != 1 {
		t.Fatalf("relay_breaker_open = %v, want 1", g)
	}
	if n := testutil.ToFloat64(a.m.pairRejected.WithLabelValues("breaker_open")); n != 1 {
		t.Fatalf("relay_pair_rejected_total{breaker_open} = %v, want 1", n)
	}
}

// breaker_hysteresis_no_flap：超阈开 → 同窗速率 < open×0.5 持续窗长 → 恢复；
// 开窗期内即使瞬时低速率不恢复（突发仍在桶内托高滑窗均值——恢复口径=矩阵唯一口径）。
func TestBreakerHysteresisNoFlap(t *testing.T) {
	c := breakerEnvConfig(t, 1000, 1, 1) // 窗 1s、minOpen 1s（litmus-C3 时间轴压缩）
	a := newApp(c)

	a.m.LegBytes("host", relay.DirIngress, 3000) // 窗 1s → 速率 3000 > 1000 → open
	if rec := breakerAttempt(a); rec.Code != http.StatusServiceUnavailable {
		t.Fatalf("over-threshold: got %d, want 503", rec.Code)
	}
	if g := testutil.ToFloat64(a.m.breakerOpen); g != 1 {
		t.Fatalf("relay_breaker_open = %v, want 1", g)
	}
	a.m.LegBytes("guest", relay.DirEgress, 10) // 瞬时低速率：同桶聚合 3010 → 窗均值仍高
	if rec := breakerAttempt(a); rec.Code != http.StatusServiceUnavailable {
		t.Fatalf("instantaneous low rate within window must not recover: got %d", rec.Code)
	}

	time.Sleep(1200 * time.Millisecond) // 突发老化出窗（跨 ≥1 个秒界）+ minOpen=1s 满
	rec := breakerAttempt(a)            // 同窗速率 0 < 500 → close 且本请求放行 → 400
	if rec.Code != http.StatusBadRequest {
		t.Fatalf("sustained low rate must recover: got %d, want 400 (flow-through)", rec.Code)
	}
	if g := testutil.ToFloat64(a.m.breakerOpen); g != 0 {
		t.Fatalf("relay_breaker_open after recovery = %v, want 0", g)
	}
	if rec := breakerAttempt(a); rec.Code != http.StatusBadRequest {
		t.Fatalf("no-flap: immediately after close must stay admitted, got %d", rec.Code)
	}
	if n := testutil.ToFloat64(a.m.pairRejected.WithLabelValues("breaker_open")); n != 2 {
		t.Fatalf("relay_pair_rejected_total{breaker_open} = %v, want 2", n)
	}
}

// breaker_min_open_time：降流即刻（速率条件已满足）仍 open 直至 minOpen 满。
func TestBreakerMinOpenTime(t *testing.T) {
	c := breakerEnvConfig(t, 1000, 1, 2) // 窗 1s（突发 1s 后排空）、minOpen 2s
	a := newApp(c)

	a.m.LegBytes("host", relay.DirIngress, 3000) // open（速率 3000 > 1000）
	if rec := breakerAttempt(a); rec.Code != http.StatusServiceUnavailable {
		t.Fatalf("over-threshold: got %d, want 503", rec.Code)
	}

	time.Sleep(1200 * time.Millisecond) // 速率已排空（0 < 500）但 minOpen=2s 未满
	rec := breakerAttempt(a)
	if rec.Code != http.StatusServiceUnavailable {
		t.Fatalf("rate recovered but minOpen not elapsed must stay open: got %d", rec.Code)
	}
	if ra, err := strconv.Atoi(rec.Header().Get("Retry-After")); err != nil || ra < 1 {
		t.Fatalf("Retry-After = %q, want positive integer", rec.Header().Get("Retry-After"))
	}

	time.Sleep(1100 * time.Millisecond) // 累计 ≈2.3s ≥ minOpen → close
	if rec := breakerAttempt(a); rec.Code != http.StatusBadRequest {
		t.Fatalf("minOpen elapsed + low rate must close: got %d, want 400 (flow-through)", rec.Code)
	}
	if g := testutil.ToFloat64(a.m.breakerOpen); g != 0 {
		t.Fatalf("relay_breaker_open after minOpen recovery = %v, want 0", g)
	}
}

// breaker_env_invalid_falls_back：坏值 → warn+default（出厂默认开）；语义坏值窗长钳 1。
func TestBreakerEnvInvalidFallsBack(t *testing.T) {
	t.Setenv("M2RELAY_TICKET_KEY", "test-ticket-key") // 判定点在 key 检查之后：key 空会先 503 掩盖判别
	t.Setenv("M2RELAY_BREAKER_BYTES_PER_S", "abc")
	t.Setenv("M2RELAY_BREAKER_WINDOW_S", "oops")
	t.Setenv("M2RELAY_BREAKER_MIN_OPEN_S", "nope")
	var c config
	warn := captureStderr(t, func() { c = loadConfig() })
	for _, key := range []string{"M2RELAY_BREAKER_BYTES_PER_S", "M2RELAY_BREAKER_WINDOW_S", "M2RELAY_BREAKER_MIN_OPEN_S"} {
		if !strings.Contains(warn, key) {
			t.Fatalf("missing warn for %s, stderr:\n%s", key, warn)
		}
	}
	if c.breakerBytesPerS != defaultBreakerBytesPerS {
		t.Fatalf("bad bytes-per-s must fall back to factory default %d, got %d", defaultBreakerBytesPerS, c.breakerBytesPerS)
	}
	if c.breakerWindowS != defaultBreakerWindowS || c.breakerMinOpenS != defaultBreakerMinOpenS {
		t.Fatalf("bad window/min-open must fall back to defaults (%d/%d), got %d/%d",
			defaultBreakerWindowS, defaultBreakerMinOpenS, c.breakerWindowS, c.breakerMinOpenS)
	}
	a := newApp(c)
	if a.brk == nil {
		t.Fatalf("invalid env must fall back to factory default (breaker on), got nil breaker")
	}
	a.m.LegBytes("host", relay.DirIngress, 1<<30) // 1GiB/10s 窗 ≈107MB/s < 250MB/s：默认开不误触
	if rec := breakerAttempt(a); rec.Code == http.StatusServiceUnavailable {
		t.Fatalf("fallback default must admit under-threshold load, got %d", rec.Code)
	}

	// 语义坏值：窗 <1 会除零/窗口退化，装配钳 1s（配置事故放大器同款归一）
	t.Setenv("M2RELAY_BREAKER_BYTES_PER_S", "1000")
	t.Setenv("M2RELAY_BREAKER_WINDOW_S", "0")
	c = loadConfig()
	b := newBreaker(c, func(bool) {})
	if b == nil || len(b.win) != 1 {
		t.Fatalf("window<1 must clamp to a single 1s bucket, got breaker=%v win=%v", b, b.win)
	}
}

// breaker_shaper_untouched：熔断开期间既有腿 CREDIT 授予序列不变（shaper 回归锚）——
// 授予泵照常 1s 节拍发 8B CREDIT，新腿拒绝不波及在途腿。
func TestBreakerShaperUntouched(t *testing.T) {
	c := breakerEnvConfig(t, 1000, 10, 30) // shaper 保持出厂启用（默认 true）
	f := newBreakerPairFixture(t, c)
	a := f.a
	a.startCreditPump()
	readTickerCredit(t, f.gws, "guest pre-open") // 授予泵开断前就在喂

	a.m.LegBytes("host", relay.DirIngress, 20000) // 合成突发开断（默认窗 10s：20000/10=2000 > 1000；数据面代码未动）
	if rec := breakerAttempt(a); rec.Code != http.StatusServiceUnavailable {
		t.Fatalf("breaker must reject new pair while open: got %d", rec.Code)
	}

	readTickerCredit(t, f.hws, "host post-open") // 既有双腿授予序列不变：8B CREDIT 继续到站
	readTickerCredit(t, f.gws, "guest post-open")
}
