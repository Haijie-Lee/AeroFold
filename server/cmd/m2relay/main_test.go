// main_test.go 承载 m2relay 装配层单测（U-M2-02 plan T5 验证期望）：
//   - 空 TICKET_KEY → /pair 503 文本（httptest，R1-B5/RA20②）
//   - hint_mbps clamp 边界（0/1/1000/1001 等，§3.1）
//   - E4 路由门控（关→三路径 404；开→无 token 401；healthz 恒在）
//   - metrics 四标签组合预初始化（prometheus/testutil，R2-RB7）
//   - SIGTERM 4007 广播 + drain（注入短 drain ≤2s，勿 real 5s sleep）
//   - CREDIT 泵装配冒烟（1s ticker → GrantTick → 客户端收到第二枚 8B CREDIT 帧）
package main

import (
	"context"
	"net"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/coder/websocket"
	"github.com/golang-jwt/jwt/v5"
	"github.com/prometheus/client_golang/prometheus/testutil"

	"github.com/Haijie-Lee/AeroFold/server/internal/relay"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayticket"
)

func testConfig(ticketKey string) config {
	c := defaultConfig()
	c.ticketKey = []byte(ticketKey)
	c.metricsAddr = "" // 测试不起真实 metrics 监听（handler 单测走 metricsHandler()）
	return c
}

func mustMint(t *testing.T, key []byte, sid, role string) string {
	t.Helper()
	now := time.Now()
	tok, err := relayticket.Mint(key, relayticket.Claims{
		V: relayticket.Version, SID: sid, Role: role, FP: "test-fp", MaxAttach: 4,
		RegisteredClaims: jwt.RegisteredClaims{
			IssuedAt:  jwt.NewNumericDate(now),
			ExpiresAt: jwt.NewNumericDate(now.Add(time.Hour)),
		},
	})
	if err != nil {
		t.Fatalf("mint %s ticket: %v", role, err)
	}
	return tok
}

func TestPairEmptyKey503(t *testing.T) {
	a := newApp(testConfig(""))
	rec := httptest.NewRecorder()
	a.handler().ServeHTTP(rec, httptest.NewRequest(http.MethodGet, pathPair+"?ticket=x", nil))
	if rec.Code != http.StatusServiceUnavailable {
		t.Fatalf("/pair with empty key: got %d want 503", rec.Code)
	}
	if !strings.Contains(rec.Body.String(), "ticket key not configured") {
		t.Fatalf("503 body = %q, want text `ticket key not configured`", rec.Body.String())
	}
}

func TestParseHintMbpsClamp(t *testing.T) {
	cases := []struct {
		raw    string
		want   int
		wantOK bool
	}{
		{"", 0, false}, // 缺省=不 clamp（§3.1）
		{"abc", 0, false},
		{"1.5", 0, false},
		{"99999999999999999999", 0, false}, // Atoi 越界=不可解析，不静默钳 1000
		{"0", hintMinMbps, true},
		{"-5", hintMinMbps, true},
		{"1", 1, true},
		{"500", 500, true},
		{"1000", hintMaxMbps, true},
		{"1001", hintMaxMbps, true},
	}
	for _, c := range cases {
		got, ok := parseHintMbps(c.raw)
		if got != c.want || ok != c.wantOK {
			t.Fatalf("parseHintMbps(%q) = (%d,%v), want (%d,%v)", c.raw, got, ok, c.want, c.wantOK)
		}
	}
}

func TestE4RouteGating(t *testing.T) {
	// 门=「E4_PATHS=true 且 token 非空」：任一不满足 → 三路径 404（未注册本身，§3.1）
	off := []config{
		func() config { c := defaultConfig(); c.token = "devtok"; return c }(),
		func() config { c := defaultConfig(); c.e4Paths = true; return c }(),
	}
	for i, c := range off {
		a := newApp(c)
		for _, p := range []string{"/m2relay/source", "/m2relay/sink", "/m2relay/echo"} {
			rec := httptest.NewRecorder()
			a.handler().ServeHTTP(rec, httptest.NewRequest(http.MethodGet, p+"?token=devtok", nil))
			if rec.Code != http.StatusNotFound {
				t.Fatalf("case %d %s: got %d want 404", i, p, rec.Code)
			}
		}
	}

	// 门开：无 token query → 升级前 401（U-M2-01 契约逐字，恒时比较）
	on := defaultConfig()
	on.e4Paths = true
	on.token = "devtok"
	a := newApp(on)
	rec := httptest.NewRecorder()
	a.handler().ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/m2relay/source", nil))
	if rec.Code != http.StatusUnauthorized {
		t.Fatalf("e4 on, no token: got %d want 401", rec.Code)
	}

	// healthz 不随门控（原样保留，不产 conn 日志）
	rec = httptest.NewRecorder()
	a.handler().ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/m2relay/healthz", nil))
	if rec.Code != http.StatusOK || !strings.Contains(rec.Body.String(), `"status":"ok"`) {
		t.Fatalf("healthz: got %d %q", rec.Code, rec.Body.String())
	}
}

func TestMetricsPreInitFourCombos(t *testing.T) {
	a := newApp(testConfig("test-key"))
	rec := httptest.NewRecorder()
	a.metricsHandler().ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/metrics", nil))
	if rec.Code != http.StatusOK {
		t.Fatalf("/metrics: got %d", rec.Code)
	}
	body := rec.Body.String()
	for _, role := range []string{"host", "guest"} {
		for _, dir := range []string{"ingress", "egress"} {
			want := `relay_leg_bytes_total{dir="` + dir + `",role="` + role + `"} 0`
			if !strings.Contains(body, want) {
				t.Fatalf("metrics missing pre-init series %q\n%s", want, body)
			}
		}
	}
	if n := testutil.CollectAndCount(a.m.legBytes, "relay_leg_bytes_total"); n != 4 {
		t.Fatalf("relay_leg_bytes_total series = %d, want 4", n)
	}
}

// pairFixture 起真实 WS 面（自持 *http.Server——httptest.Server.Config 是值字段，
// 拷贝后 Shutdown 语义失真，必须持有同一个实例才能测 drain）+ 铸一对票 + 按 host→guest
// 顺序挂满双腿。readCredit 同步点必做：guest 先于 host 的 Attach 到站不再即时拒
// 4003——落配对窗口停靠等 host 建会信号，过窗仍无会话才按未知 sid 关 4003（cdc0dcf
// 后语义）；首帧 CREDIT（8B）在 Attach 返回前的锁外补写点写出——收到它即证明该腿
// Attach 已落定。pairDone 记录每条 /pair 腿的 handlePair 返回（P0-1 回归锚：reject
// 路径 Done 缺失时 handler 永挂，客户端侧无任何痕迹可观测）。
type pairFixture struct {
	a        *app
	srv      *http.Server
	ln       net.Listener
	hws      *websocket.Conn
	gws      *websocket.Conn
	pairDone chan struct{}
}

func newPairFixture(t *testing.T, key string) *pairFixture {
	t.Helper()
	a := newApp(testConfig(key))
	ln, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen: %v", err)
	}
	f := &pairFixture{a: a, ln: ln, pairDone: make(chan struct{}, 16)}
	root := a.handler()
	srv := &http.Server{Handler: http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == pathPair {
			defer func() { f.pairDone <- struct{}{} }() // 缓冲 16 恒非阻塞（单 fixture 腿数上界内）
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
			t.Fatalf("dial %s: %v", roleOf(tok, hostTok), err)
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

func roleOf(tok, hostTok string) string {
	if tok == hostTok {
		return "host"
	}
	return "guest"
}

func TestShutdownBroadcasts4007Drains(t *testing.T) {
	f := newPairFixture(t, "test-ticket-key")

	done := make(chan struct{})
	go func() {
		defer close(done)
		f.a.gracefulShutdown(1500 * time.Millisecond) // 注入短 drain：验证不 real-sleep 5s
	}()

	// 双腿收 4007 SERVER_SHUTDOWN（SIGTERM 广播语义，§3.3 停机=即刻 GC 不进 TOMBSTONE）
	for name, ws := range map[string]*websocket.Conn{"host": f.hws, "guest": f.gws} {
		ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
		for {
			_, _, err := ws.Read(ctx)
			if err == nil {
				continue
			}
			if cs := websocket.CloseStatus(err); cs != relay.CodeServerShutdown {
				t.Fatalf("%s close status = %v, want 4007 SERVER_SHUTDOWN (err=%v)", name, cs, err)
			}
			cancel()
			break
		}
	}

	select {
	case <-done:
	case <-time.After(2 * time.Second):
		t.Fatal("gracefulShutdown exceeded 2s")
	}
}

func TestCreditPumpTickerGrants(t *testing.T) {
	f := newPairFixture(t, "test-ticket-key")
	f.a.startCreditPump()

	// 第二枚 8B CREDIT 帧来自 1s 授予 ticker（装配级冒烟：泵体正确性=T3
	// TestHubGrantTickPeerRateSequenceBucketUntouched，T5 只验证 ticker 真的在喂它）
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	_, data, err := f.gws.Read(ctx)
	if err != nil {
		t.Fatalf("grant tick frame within 3s: %v", err)
	}
	if len(data) != 8 {
		t.Fatalf("grant frame len = %d, want 8", len(data))
	}
}

// TestPairDuplicateRoleAttach4005HandlerReturns（P0-1 回归钉）：同 sid 同 role 重复
// attach 是生产常态（闪断重连旧腿未判死）。旧实现 attachLocked 的 reject 闭包返回无
// Done 的 AttachResult，handlePair 对 !res.OK 走 <-res.Done——nil channel 永挂，每条
// 重复腿泄漏一个 handler（并拖死 srv.Shutdown 的 drain）。close 4005 在 Hub 侧 conn.Close
// 即已发出，客户端收到它证明不了 handler 存活——故断言分两段：①4005 close 到站；
// ②handlePair 在 ≤2s 内返回（超时 goroutine+channel 断言，防挂死回归）。
func TestPairDuplicateRoleAttach4005HandlerReturns(t *testing.T) {
	f := newPairFixture(t, "test-ticket-key")

	sid := "0123456789abcdef0123456789abcdef"
	hostTok := mustMint(t, f.a.cfg.ticketKey, sid, relayticket.RoleHost)
	addr := f.ln.Addr().String()
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	ws, _, err := websocket.Dial(ctx, "ws://"+addr+pathPair+"?ticket="+hostTok, nil)
	if err != nil {
		t.Fatalf("duplicate-role dial: %v", err)
	}
	defer func() { _ = ws.CloseNow() }()

	for {
		_, _, err = ws.Read(ctx)
		if err != nil {
			break
		}
	}
	if cs := websocket.CloseStatus(err); cs != relay.CodeSlotConflict {
		t.Fatalf("duplicate attach close status = %d, want 4005 SLOT_CONFLICT (err=%v)", cs, err)
	}

	select {
	case <-f.pairDone:
	case <-time.After(2 * time.Second):
		t.Fatal("handlePair did not return within 2s after 4005 reject (P0-1: reject Done missing)")
	}
}

func TestLoadConfigEnv(t *testing.T) {
	// 显式空串 = 禁 metrics（EG-2：实例 B 与 A 同机不抢 9094）
	t.Setenv("M2RELAY_METRICS_ADDR", "")
	t.Setenv("M2RELAY_ADDR", ":9999")
	t.Setenv("M2RELAY_E4_PATHS", "true")
	t.Setenv("M2RELAY_SHAPER_R0_MBPS", "12")
	t.Setenv("M2RELAY_SHAPER_MAX_MBPS", "7")  // env 覆盖链不因默认变化断（SEC-05 出厂值批）
	t.Setenv("M2RELAY_STALL_S", "notanumber") // 解析失败回落缺省并告警
	t.Setenv("M2RELAY_GUEST_PAIR_WAIT", "7")  // 配对窗口 env 覆盖（G9）
	c := loadConfig()
	if c.metricsAddr != "" {
		t.Fatalf("empty M2RELAY_METRICS_ADDR must stay empty (disable), got %q", c.metricsAddr)
	}
	if c.addr != ":9999" || !c.e4Paths || c.r0Mbps != 12 {
		t.Fatalf("env overrides not applied: %+v", c)
	}
	if c.stallS != defaultStallS {
		t.Fatalf("bad int env must fall back to default %d, got %d", defaultStallS, c.stallS)
	}
	if c.guestPairWaitS != 7 {
		t.Fatalf("env override M2RELAY_GUEST_PAIR_WAIT not applied: %+v", c)
	}
	if c.maxMbps != 7 {
		t.Fatalf("env override M2RELAY_SHAPER_MAX_MBPS not applied: %+v", c)
	}
	// 坏值两路回落：非整数 → envInt64 缺省；≤0 整数 → hubConfig 归一 2s（NewHub 同口径）
	t.Setenv("M2RELAY_GUEST_PAIR_WAIT", "notanumber")
	if c = loadConfig(); c.guestPairWaitS != defaultGuestPairWaitS {
		t.Fatalf("bad int env must fall back to default %d, got %d", defaultGuestPairWaitS, c.guestPairWaitS)
	}
	t.Setenv("M2RELAY_GUEST_PAIR_WAIT", "0")
	if c = loadConfig(); c.guestPairWaitS != 0 {
		t.Fatalf("<=0 int env must pass through raw for hub-level normalization, got %d", c.guestPairWaitS)
	}
	if hc := c.hubConfig(nil); hc.GuestPairWait != 2*time.Second {
		t.Fatalf("guestPairWaitS<=0 must normalize to 2s in hubConfig (NewHub parity), got %v", hc.GuestPairWait)
	}
	// SEC-05 四件覆盖链（plan T5）：显式值生效
	t.Setenv("M2RELAY_PER_IP_CONNS", "8")
	t.Setenv("M2RELAY_TRUST_PROXY", "false")
	t.Setenv("M2RELAY_REPORT_URL", "http://127.0.0.1:1/usage")
	t.Setenv("M2RELAY_REPORT_TOKEN", "rtp")
	if c = loadConfig(); c.perIPConns != 8 || c.trustProxy || c.reportURL != "http://127.0.0.1:1/usage" || c.reportToken != "rtp" {
		t.Fatalf("SEC-05 env overrides not applied: %+v", c)
	}
	// SEC-05 四件出厂默认（32=闸开 / true=信任代理 / 出厂上报 URL / 空 token=上报关）
	t.Setenv("M2RELAY_PER_IP_CONNS", "")
	t.Setenv("M2RELAY_TRUST_PROXY", "")
	t.Setenv("M2RELAY_REPORT_URL", "")
	t.Setenv("M2RELAY_REPORT_TOKEN", "")
	if c = loadConfig(); c.perIPConns != defaultPerIPConns || !c.trustProxy || c.reportURL != defaultReportURL || c.reportToken != "" {
		t.Fatalf("SEC-05 env defaults not applied: %+v", c)
	}
}

func TestPairPerIPGate429(t *testing.T) {
	// 闸面单测=handlePair 前置段直测，不经票据升级链
	a := &app{cfg: testConfig("test-ticket-key"), ipGate: newIPGate(2)}
	g := a.ipGate
	req := func() *http.Request {
		r := httptest.NewRequest(http.MethodGet, pathPair+"?ticket=x", nil)
		// XFF 钉死闸键（trustProxy 出厂 true），三请求同键
		r.Header.Set("X-Forwarded-For", "9.9.9.9")
		return r
	}
	// 两次 acquire 语义有状态（各耗一格）但实参同文——SA4000 要求拆语句
	if !g.acquire("9.9.9.9") {
		t.Fatal("first placeholder acquire must pass under limit 2")
	}
	if !g.acquire("9.9.9.9") {
		t.Fatal("second placeholder acquire must pass under limit 2")
	}
	rec := httptest.NewRecorder()
	a.handlePair(rec, req())
	if rec.Code != http.StatusTooManyRequests {
		t.Fatalf("over-limit /pair: got %d want 429", rec.Code)
	}
	if got := rec.Header().Get("Retry-After"); got != "1" {
		t.Fatalf("Retry-After = %q, want 1", got)
	}
	if !strings.Contains(rec.Body.String(), "too many connections") {
		t.Fatalf("429 body = %q, want text `too many connections`", rec.Body.String())
	}
}

// TestEmptyTokenNoSessionEndCallbackE2E 空 token 端到端取证（G2）：REPORT_TOKEN="" →
// newReporter nil → OnSessionEnd 保持 nil（接线形态 if rep != nil）→ 会话终局零回调。
// 两段式：先阳性对照（token 在位，同流程回调恰一次到达 fake srv，校准流程确实走到
// 回调点），再空 token 复跑同流程断言计数不增——负样本只有被阳性校准后才是证据。
func TestEmptyTokenNoSessionEndCallbackE2E(t *testing.T) {
	var hits atomic.Int64
	fake := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		hits.Add(1)
		w.WriteHeader(http.StatusOK)
	}))
	defer fake.Close()

	// runFlow 起真实 WS 面挂一条 host 腿（WAIT_PEER 会话）后正常关闭：会话被首删方
	// 移除即触发 OnSessionEnd（hub.go 收尾路径，单腿即达）。readCredit 先例同步
	// Attach 落定（newPairFixture 同款）。返回 app 与腿落定信号。sid 形态钉 32 小写 hex
	// （relayticket sidRe），两段式用不同 sid 防会话表串扰。
	runFlow := func(cfg config, sid string) (*app, chan struct{}) {
		a := newApp(cfg)
		ln, err := net.Listen("tcp", "127.0.0.1:0")
		if err != nil {
			t.Fatalf("listen: %v", err)
		}
		pairDone := make(chan struct{}, 1)
		root := a.handler()
		srv := &http.Server{Handler: http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			if r.URL.Path == pathPair {
				defer func() { pairDone <- struct{}{} }()
			}
			root.ServeHTTP(w, r)
		})}
		go func() { _ = srv.Serve(ln) }()
		t.Cleanup(func() { _ = srv.Close() })
		hostTok := mustMint(t, a.cfg.ticketKey, sid, relayticket.RoleHost)
		ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		ws, _, err := websocket.Dial(ctx, "ws://"+ln.Addr().String()+pathPair+"?ticket="+hostTok, nil)
		if err != nil {
			t.Fatalf("dial host leg: %v", err)
		}
		_, data, err := ws.Read(ctx)
		if err != nil || len(data) != 8 {
			t.Fatalf("first frame not 8B CREDIT (err=%v len=%d)", err, len(data))
		}
		_ = ws.Close(websocket.StatusNormalClosure, "e2e")
		return a, pairDone
	}
	waitLeg := func(pairDone chan struct{}, name string) {
		select {
		case <-pairDone:
		case <-time.After(2 * time.Second):
			t.Fatalf("%s leg did not return within 2s", name)
		}
	}

	// 阳性对照：token 在位 → 回调链通到 fake srv
	posCfg := testConfig("test-ticket-key")
	posCfg.reportURL = fake.URL + "/api/v1/internal/relay-usage"
	posCfg.reportToken = "tok"
	a, posDone := runFlow(posCfg, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
	if a.rep == nil {
		t.Fatal("positive control: reporter must be wired when token present")
	}
	waitLeg(posDone, "positive control")
	if !waitFor(func() bool { return hits.Load() == 1 }, 2*time.Second) {
		t.Fatalf("positive control: fake srv hits = %d, want 1 (flow must reach OnSessionEnd)", hits.Load())
	}

	// 空 token 复跑（出厂默认=关，URL 指向同一 fake srv）：零回调取证
	negCfg := testConfig("test-ticket-key")
	negCfg.reportURL = fake.URL + "/api/v1/internal/relay-usage"
	negCfg.reportToken = "" // 显式空=关，钉住被测前提
	a, negDone := runFlow(negCfg, "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
	if a.rep != nil {
		t.Fatal("empty token must leave reporter nil")
	}
	waitLeg(negDone, "empty-token")
	time.Sleep(300 * time.Millisecond) // 收尾回调落定窗（阳性对照实测 <2s；此处只等不喂）
	if got := hits.Load(); got != 1 {
		t.Fatalf("empty token must not report: fake srv hits = %d, want 1 (positive control only)", got)
	}
}
