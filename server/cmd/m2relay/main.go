// m2relay — WS 中继数据面（U-M2-02 生产化：票据配对 /pair + E4 标定三路径）。
//
// 契约（U-M2-02 plan §3.1/§3.3-§3.8，docs/plans/2026-09-24-u-m2-02-relay-prod-plan.md）：
//   - GET /m2relay/healthz → 200 {"status":"ok","version":"e4","uptime_s":<int>}（不产 conn 日志）
//   - WS  /m2relay/pair?ticket=<JWT>[&hint_mbps=<1..1000>]
//     票据配对腿：relayticket.Verify（ErrExpired→关 4003、其他→4004，Hub 内判定）、
//     Hub 会话状态机、CREDIT 8 字节帧（1s 授予泵）、写侧爬坡整形、计量。
//     TICKET_KEY 空 → 升级前 HTTP 503 文本 `ticket key not configured`（§3.7）。
//   - E4  /m2relay/{source,sink,echo}?token=：M2RELAY_E4_PATHS=true 且 token 非空才注册，
//     行为逐字同 U-M2-01（永不整形——标定仪器，G1）；未注册 → ServeMux 404。
//   - metrics 独立 mux 监听 M2RELAY_METRICS_ADDR（默认 127.0.0.1:9094；空=禁，EG-2）。
//   - SIGTERM/INT：向全部在途腿（WAIT_PEER+RELAYED）广播 4007 SERVER_SHUTDOWN
//     → drain ≤5s → 退出（§3.3 干净关口径，不进 TOMBSTONE）。
//   - conn 日志（仅 WS 连接产生）：E4 行沿用 U-M2-01 原格式；/pair 行沿用前缀形态、
//     字节/reason 归计量与 Hub 日志，行尾追加 `sid=%.8s role=%s close=%s`
//     （precision 截断，R1-RA11；票据与 key 不入日志，G4）。
//   - remote 取 X-Forwarded-For 首值（Caddy 追加），回落 TCP peer。
//
// 并发契约（U-M2-01 继承）：每连接独立读泵 + 写泵；ping 由独立保活 goroutine 发
// （coder/websocket 的 Ping(ctx) 同步等 pong，pong 仅在读循环消费——禁止在读泵内联调用）。
package main

import (
	"bytes"
	"context"
	"crypto/subtle"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"os/signal"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"syscall"
	"time"

	"github.com/coder/websocket"
	"github.com/prometheus/client_golang/prometheus"
	"github.com/prometheus/client_golang/prometheus/promhttp"

	"github.com/Haijie-Lee/AeroFold/server/internal/relay"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayticket"
)

const (
	frameSize = 262144 // 256 KiB（E4 帧长，U-M2-01 逐字）
	version   = "e4"   // healthz version 字段原样保留（U-M2-01 契约）
	pingEvery = 15 * time.Second
	pingWait  = 10 * time.Second
	recvDead  = 30 * time.Second // 距最近入站活动（数据帧/pong 成功）≥30s 才可判死（契约口径；a-corp-dl2 实证：饱和下行时本端 ping 排在自己数据写队列后面出不去，ping 超时≠对端死）
)

const (
	pathPair = "/m2relay/pair"
	// creditPumpInterval CREDIT 授予节拍（§3.4 每 1s 一拍）。litmus#6：泵体唯一真源 =
	// Hub.GrantTick，本处只挂 ticker 调用，防双写；节拍正确性由 T3 fake-clock 用例
	// TestHubGrantTickPeerRateSequenceBucketUntouched 断言。
	creditPumpInterval = time.Second
	// drainLimit 优雅停机 drain 上界（plan T5：4007 广播 → drain ≤5s → 退出）
	drainLimit = 5 * time.Second
)

// §3.7 出厂缺省中 relay 包未导出常量的部分（Hub 侧 relay.DefaultConfig 同值）。
const (
	defaultPoolCapKB      = 2048
	defaultStallS         = 15
	defaultWaitPeerS      = 120
	defaultResumeGraceS   = 60
	defaultGuestPairWaitS = 2
)

// hint_mbps 契约域（§3.1：缺省=不 clamp；越界 clamp 到界内）。
const (
	hintMinMbps = 1
	hintMaxMbps = 1000
)

// passthroughRate shaper 禁用（M2RELAY_SHAPER_ENABLED=false）时的恒极速率 2^56 B/s
// （现实链路无感）。上界防 creditLeft 无界溢出：GrantTick 每拍累加 Rate×1s，int64 上限
// 9.2e18 ÷ 7.2e16 ≈ 128 拍纯累计余量，而 RELAYED 腿受入站断流判死（recvDead=30s、ping
// 节拍 15s）约束寿命 ≤45 拍，恒不触顶；有流量的腿 credit 随发送扣减更不会累积。
const passthroughRate = int64(1) << 56

type connStats struct {
	bytesIn  int64
	bytesOut int64
}

// ---------- env 装配（§3.7 全表；缺省值=T3 DefaultConfig，G9） ----------

type config struct {
	addr           string
	token          string
	e4Paths        bool
	ticketKey      []byte
	shaperEnabled  bool
	r0Mbps         int64
	rampKbps       int64
	burstKB        int64
	maxMbps        int64
	poolCapKB      int64
	stallS         int64
	waitPeerS      int64
	resumeGraceS   int64
	guestPairWaitS int64 // 配对窗口秒数（M2RELAY_GUEST_PAIR_WAIT；≤0 回落 2，见 hubConfig）
	metricsAddr    string
}

func defaultConfig() config {
	return config{
		addr:           ":8084",
		shaperEnabled:  true,
		r0Mbps:         relay.DefaultR0Mbps,
		rampKbps:       relay.DefaultRampKbpsPerS,
		burstKB:        relay.DefaultBurstKB,
		maxMbps:        relay.DefaultMaxMbps,
		poolCapKB:      defaultPoolCapKB,
		stallS:         defaultStallS,
		waitPeerS:      defaultWaitPeerS,
		resumeGraceS:   defaultResumeGraceS,
		guestPairWaitS: defaultGuestPairWaitS,
		metricsAddr:    "127.0.0.1:9094",
	}
}

func loadConfig() config {
	c := defaultConfig()
	// M2RELAY_TOKEN/M2RELAY_TICKET_KEY 无缺省非空值：空 token = E4 关而非 exit 2（G1），
	// 空 key = /pair 503（§3.7）；LookupEnv 保留「显式空串」语义于 METRICS_ADDR（空=禁，EG-2）
	if v, ok := os.LookupEnv("M2RELAY_ADDR"); ok && v != "" {
		c.addr = v
	}
	c.token = os.Getenv("M2RELAY_TOKEN")
	c.e4Paths = envBool("M2RELAY_E4_PATHS", false)
	c.ticketKey = []byte(os.Getenv("M2RELAY_TICKET_KEY"))
	c.shaperEnabled = envBool("M2RELAY_SHAPER_ENABLED", true)
	c.r0Mbps = envInt64("M2RELAY_SHAPER_R0_MBPS", c.r0Mbps)
	c.rampKbps = envInt64("M2RELAY_SHAPER_RAMP_KBPS_PER_S", c.rampKbps)
	c.burstKB = envInt64("M2RELAY_SHAPER_BURST_KB", c.burstKB)
	c.maxMbps = envInt64("M2RELAY_SHAPER_MAX_MBPS", c.maxMbps)
	c.poolCapKB = envInt64("M2RELAY_POOL_CAP_KB", c.poolCapKB)
	c.stallS = envInt64("M2RELAY_STALL_S", c.stallS)
	c.waitPeerS = envInt64("M2RELAY_WAIT_PEER_S", c.waitPeerS)
	c.resumeGraceS = envInt64("M2RELAY_RESUME_GRACE_S", c.resumeGraceS)
	c.guestPairWaitS = envInt64("M2RELAY_GUEST_PAIR_WAIT", c.guestPairWaitS)
	if v, ok := os.LookupEnv("M2RELAY_METRICS_ADDR"); ok {
		c.metricsAddr = v
	}
	return c
}

func envBool(key string, def bool) bool {
	v, ok := os.LookupEnv(key)
	if !ok || v == "" {
		return def
	}
	b, err := strconv.ParseBool(v)
	if err != nil {
		fmt.Fprintf(os.Stderr, "[m2relay] env %s=%q not a bool, using default %v\n", key, v, def)
		return def
	}
	return b
}

func envInt64(key string, def int64) int64 {
	v, ok := os.LookupEnv(key)
	if !ok || v == "" {
		return def
	}
	n, err := strconv.ParseInt(v, 10, 64)
	if err != nil {
		fmt.Fprintf(os.Stderr, "[m2relay] env %s=%q not an integer, using default %d\n", key, v, def)
		return def
	}
	return n
}

// hubConfig 由 env config 装配 relay.Config（缺省=T3 DefaultConfig）。
func (c config) hubConfig(m relay.Metrics) relay.Config {
	hc := relay.DefaultConfig(c.ticketKey)
	hc.WaitPeer = clampSec(c.waitPeerS)
	hc.ResumeGrace = clampSec(c.resumeGraceS)
	hc.Stall = clampSec(c.stallS)
	// 配对窗口不走 clampSec：≤0 回落 2s 而非下限 1s——与 NewHub 归一逻辑同口径
	// （1s 窗口会放大 join! 双腿毫秒级到站抖动下的 guest-first 误拒；≤0 时保留
	// DefaultConfig 的 2s 即回落语义，无需显式赋值）
	if c.guestPairWaitS > 0 {
		hc.GuestPairWait = time.Duration(c.guestPairWaitS) * time.Second
	}
	if c.poolCapKB < 1 {
		// 0/负池容：首条消息后所有 push 永久背压 → 会话必然 stall 4001（配置事故放大器）
		c.poolCapKB = defaultPoolCapKB
	}
	hc.PoolCap = c.poolCapKB * 1024
	if c.burstKB < 1 {
		// 0 桶容：写泵 Wait 永不满足 → 必然 4001；回落出厂而非原样透传
		c.burstKB = relay.DefaultBurstKB
	}
	hc.Burst = c.burstKB * 1024
	hc.NewShaper = c.newShaper
	hc.Metrics = m
	return hc
}

// newShaper 每腿每 RELAYED 一个实例（§3.6）；禁用时恒极速率（见 passthroughRate 注释）。
func (c config) newShaper(now time.Time) *relay.Shaper {
	if !c.shaperEnabled {
		return relay.NewShaper(passthroughRate, 0, passthroughRate, 0, now)
	}
	// §3.6 字节域换算与 relay 出厂常量同口径：Mbps→B/s = ×1e6÷8；Ramp 的 KBPS=千比特
	//（litmus#4）→ B/s² = ×1000÷8；Max=0 表示不限
	var maxBps int64
	if c.maxMbps > 0 {
		maxBps = c.maxMbps * 1_000_000 / 8
	}
	return relay.NewShaper(c.r0Mbps*1_000_000/8, c.rampKbps*1000/8, c.burstKB*1024, maxBps, now)
}

func clampSec(s int64) time.Duration {
	if s < 1 {
		s = 1 // 0 值会让 wait-peer/stall 定时器立即触发（配置事故放大器）
	}
	return time.Duration(s) * time.Second
}

// ---------- /pair 查询参数 ----------

// pairOpts /pair 查询参数解析产物。hintMbps 按契约 clamp 后存而不用（litmus#2）：
// 本单元不消费；clamp 值将来经 SessionOffer.rate_hint 交 U-M2-03 下发、策略学习归
// U-M2-06（§0 挂起④）。留位是把解析/clamp 口径钉在本单元，防 U-M2-03 双写。
type pairOpts struct {
	hintMbps int
}

// parseHintMbps 解析 hint_mbps：缺省/不可解析 → (0,false)=不设；数值越界 clamp 到
// [1,1000]（§3.1）。
func parseHintMbps(raw string) (int, bool) {
	if raw == "" {
		return 0, false
	}
	n, err := strconv.Atoi(raw)
	if err != nil {
		return 0, false
	}
	if n < hintMinMbps {
		n = hintMinMbps
	}
	if n > hintMaxMbps {
		n = hintMaxMbps
	}
	return n, true
}

// ---------- Prometheus 计量（§3.8） ----------

// promMetrics relay.Metrics 的 prometheus 实现（Hub 只面向接口，装配归本文件）。
type promMetrics struct {
	sessionsActive  prometheus.Gauge
	sessionsCreated prometheus.Counter
	sessionClose    *prometheus.CounterVec
	legBytes        *prometheus.CounterVec
	shaperWait      prometheus.Counter
	creditOverflow  prometheus.Counter
}

func newPromMetrics(reg *prometheus.Registry) *promMetrics {
	m := &promMetrics{
		sessionsActive: prometheus.NewGauge(prometheus.GaugeOpts{
			Name: "relay_sessions_active",
			Help: "Current sessions in WAIT_PEER+RELAYED states (TOMBSTONE excluded, R2-RB8).",
		}),
		sessionsCreated: prometheus.NewCounter(prometheus.CounterOpts{
			Name: "relay_sessions_created_total",
			Help: "Total sessions created (host-first WAIT_PEER).",
		}),
		sessionClose: prometheus.NewCounterVec(prometheus.CounterOpts{
			Name: "relay_session_close_total",
			Help: "Session closes by reason (close-code names + normal + clean_peer).",
		}, []string{"reason"}),
		legBytes: prometheus.NewCounterVec(prometheus.CounterOpts{
			Name: "relay_leg_bytes_total",
			Help: "Data-plane bytes per leg; CREDIT frames not counted (R1-RA12).",
		}, []string{"role", "dir"}),
		shaperWait: prometheus.NewCounter(prometheus.CounterOpts{
			Name: "relay_shaper_wait_seconds_total",
			Help: "Cumulative seconds the write pumps spent waiting on the shaper.",
		}),
		creditOverflow: prometheus.NewCounter(prometheus.CounterOpts{
			Name: "relay_credit_overflow_total",
			Help: "Client sends beyond cumulative credit (close 4000) count.",
		}),
	}
	reg.MustRegister(m.sessionsActive, m.sessionsCreated, m.sessionClose, m.legBytes, m.shaperWait, m.creditOverflow)
	// 四标签组合启动预初始化为 0（R2-RB7：带标签 counter 首观测前无序列，抓取断言会扑空）
	for _, role := range []string{relayticket.RoleHost, relayticket.RoleGuest} {
		for _, dir := range []string{relay.DirIngress, relay.DirEgress} {
			m.legBytes.WithLabelValues(role, dir)
		}
	}
	return m
}

func (m *promMetrics) SessionActiveDelta(delta int) { m.sessionsActive.Add(float64(delta)) }
func (m *promMetrics) SessionCreated()              { m.sessionsCreated.Inc() }
func (m *promMetrics) SessionClosed(reason string)  { m.sessionClose.WithLabelValues(reason).Inc() }
func (m *promMetrics) LegBytes(role, dir string, n int64) {
	m.legBytes.WithLabelValues(role, dir).Add(float64(n))
}
func (m *promMetrics) ShaperWait(d time.Duration) { m.shaperWait.Add(d.Seconds()) }
func (m *promMetrics) CreditOverflow()            { m.creditOverflow.Inc() }

// ---------- app 装配 ----------

type app struct {
	cfg config
	reg *prometheus.Registry
	m   *promMetrics
	hub *relay.Hub

	srv        *http.Server
	metricsSrv *http.Server

	stopping    atomic.Bool
	pumpStarted atomic.Bool
	pumpStop    chan struct{}
	pumpDone    chan struct{}
}

func newApp(cfg config) *app {
	reg := prometheus.NewRegistry()
	m := newPromMetrics(reg)
	hc := cfg.hubConfig(m)
	// Hub 侧会话日志统一出口：sid 已在 Hub 内 precision 截断（G4），此处只加前缀
	hc.Logf = func(format string, args ...any) {
		fmt.Printf("[m2relay] hub "+format+"\n", args...)
	}
	return &app{
		cfg: cfg, reg: reg, m: m, hub: relay.NewHub(hc),
		pumpStop: make(chan struct{}), pumpDone: make(chan struct{}),
	}
}

// handler 主口 mux（路由注册表化）：healthz 恒在；E4 三路径按 §3.1 门控注册；
// /pair 恒注册（key 空时自身回 503 而非 404）。
func (a *app) handler() http.Handler {
	up := time.Now()
	mux := http.NewServeMux()
	mux.HandleFunc("/m2relay/healthz", func(w http.ResponseWriter, r *http.Request) {
		_, _ = fmt.Fprintf(w, `{"status":"ok","version":"%s","uptime_s":%d}`, version, int(time.Since(up).Seconds()))
	})

	// E4 门控（§3.1）：E4_PATHS=true 且 token 非空才注册——「否则 404」即未注册本身
	if a.cfg.e4Paths && a.cfg.token != "" {
		token := a.cfg.token
		auth := func(w http.ResponseWriter, r *http.Request) bool {
			got := r.URL.Query().Get("token")
			if subtle.ConstantTimeCompare([]byte(got), []byte(token)) != 1 {
				http.Error(w, "unauthorized", http.StatusUnauthorized)
				return false
			}
			return true
		}
		mux.HandleFunc("/m2relay/source", func(w http.ResponseWriter, r *http.Request) {
			if !auth(w, r) {
				return
			}
			serveConn(w, r, modeSource)
		})
		mux.HandleFunc("/m2relay/sink", func(w http.ResponseWriter, r *http.Request) {
			if !auth(w, r) {
				return
			}
			serveConn(w, r, modeSink)
		})
		mux.HandleFunc("/m2relay/echo", func(w http.ResponseWriter, r *http.Request) {
			if !auth(w, r) {
				return
			}
			serveConn(w, r, modeEcho)
		})
	}

	mux.HandleFunc(pathPair, a.handlePair)
	return mux
}

// handlePair /pair 一条腿的完整生命周期：503/400 前置拒绝 → WS 升级 → Hub.Attach
// （验票/状态机/close code 全在 Hub）→ 等 Done（泵退出+close 交换完成）→ conn 日志。
func (a *app) handlePair(w http.ResponseWriter, r *http.Request) {
	if len(a.cfg.ticketKey) == 0 {
		// §3.7：未配票据 key 的部署必须显式拒绝，静默 404/升级失败不可运维
		http.Error(w, "ticket key not configured", http.StatusServiceUnavailable)
		return
	}
	ticket := r.URL.Query().Get("ticket")
	if ticket == "" {
		http.Error(w, "missing ticket", http.StatusBadRequest)
		return
	}
	opts := pairOpts{}
	if h, ok := parseHintMbps(r.URL.Query().Get("hint_mbps")); ok {
		opts.hintMbps = h
	}
	_ = opts // 存而不用（litmus#2，见 pairOpts 注释）

	start := time.Now()
	ws, err := websocket.Accept(w, r, nil)
	if err != nil {
		fmt.Fprintf(os.Stderr, "[m2relay] accept %s: %v\n", pathPair, err)
		return
	}
	// 票据校验与 close（4003/4004/4005）全在 Hub；conn 自此归 Hub 管（含 SetReadLimit 4MiB）
	res := a.hub.Attach(ticket, ws)
	if !res.OK {
		<-res.Done // Hub 已关腿并记 pair reject 日志（验签失败的票不落 sid/role，G4）
		return
	}
	remote := remoteOf(r)
	fmt.Printf("[m2relay] conn path=%s remote=%s opened sid=%.8s role=%s\n", pathPair, remote, res.SID, res.Role)
	<-res.Done
	// 本层可见收尾只有「正常落定/对端断」与「停机」两态；细分原因以 Hub 日志 +
	// relay_session_close_total{reason} 为准
	closeName := "clean_peer"
	if a.stopping.Load() {
		closeName = relay.ReasonServerShutdown
	}
	fmt.Printf("[m2relay] conn path=%s remote=%s closed dur_s=%.2f sid=%.8s role=%s close=%s\n",
		pathPair, remote, time.Since(start).Seconds(), res.SID, res.Role, closeName)
}

// metricsHandler 独立 metrics mux（§3.8 不经 Caddy）。自定义 registry 只含本服务指标，
// 不混 go/process collector——抓取断言按序列名精确匹配。
func (a *app) metricsHandler() http.Handler {
	mmux := http.NewServeMux()
	mmux.Handle("/metrics", promhttp.HandlerFor(a.reg, promhttp.HandlerOpts{}))
	return mmux
}

// startCreditPump CREDIT 授予泵（litmus#6：泵体=Hub.GrantTick，此处只挂 1s ticker）。
func (a *app) startCreditPump() {
	if !a.pumpStarted.CompareAndSwap(false, true) {
		return
	}
	go func() {
		defer close(a.pumpDone)
		t := time.NewTicker(creditPumpInterval)
		defer t.Stop()
		for {
			select {
			case <-a.pumpStop:
				return
			case <-t.C:
				a.hub.GrantTick()
			}
		}
	}()
}

// gracefulShutdown 优雅停机（plan T5）：置停机位 → CloseAll 向全部在途腿（WAIT_PEER+
// RELAYED）广播 4007 SERVER_SHUTDOWN（会话即刻 GC，不进 TOMBSTONE，§3.3 干净关口径）
// → HTTP drain ≤drain → 收 metrics 与 CREDIT 泵。drain 由调用方注入，测试 ≤2s 完成。
func (a *app) gracefulShutdown(drain time.Duration) {
	if !a.stopping.CompareAndSwap(false, true) {
		return
	}
	a.hub.CloseAll(relay.CodeServerShutdown, relay.ReasonServerShutdown)
	ctx, cancel := context.WithTimeout(context.Background(), drain)
	defer cancel()
	if a.srv != nil {
		_ = a.srv.Shutdown(ctx)
	}
	if a.metricsSrv != nil {
		_ = a.metricsSrv.Close()
	}
	if a.pumpStarted.Load() {
		close(a.pumpStop)
		<-a.pumpDone
	}
}

func main() {
	cfg := loadConfig()
	a := newApp(cfg)

	// metrics 独立 mux 监听（空 METRICS_ADDR=禁——EG-2：多实例同机不抢 9094）
	if cfg.metricsAddr != "" {
		a.metricsSrv = &http.Server{Addr: cfg.metricsAddr, Handler: a.metricsHandler()}
		go func() {
			fmt.Printf("[m2relay] metrics listening %s\n", cfg.metricsAddr)
			if err := a.metricsSrv.ListenAndServe(); err != nil && !errors.Is(err, http.ErrServerClosed) {
				fmt.Fprintf(os.Stderr, "[m2relay] metrics listen: %v\n", err)
				os.Exit(1)
			}
		}()
	}

	a.srv = &http.Server{Addr: cfg.addr, Handler: a.handler()}
	a.startCreditPump()

	sigCh := make(chan os.Signal, 1)
	signal.Notify(sigCh, os.Interrupt, syscall.SIGTERM) // stdlib（G2 零新增依赖）

	listenErr := make(chan error, 1)
	go func() { listenErr <- a.srv.ListenAndServe() }()

	fmt.Printf("[m2relay] listening %s version=%s\n", cfg.addr, version)
	e4 := "off"
	if cfg.e4Paths && cfg.token != "" {
		e4 = "on"
	}
	metrics := "off"
	if cfg.metricsAddr != "" {
		metrics = cfg.metricsAddr
	}
	fmt.Printf("[m2relay] pair=on e4=%s metrics=%s\n", e4, metrics)

	select {
	case err := <-listenErr:
		if err != nil && !errors.Is(err, http.ErrServerClosed) {
			fmt.Fprintf(os.Stderr, "[m2relay] listen: %v\n", err)
			os.Exit(1)
		}
	case sig := <-sigCh:
		fmt.Fprintf(os.Stderr, "[m2relay] signal %v: broadcast 4007, drain<=%s\n", sig, drainLimit)
		a.gracefulShutdown(drainLimit)
	}
}

// ---------- E4 标定三路径（U-M2-01 遗产；G1 行为零改动，逐字保留） ----------

type connMode int

const (
	modeSource connMode = iota
	modeSink
	modeEcho
)

func (m connMode) path() string {
	switch m {
	case modeSource:
		return "/m2relay/source"
	case modeSink:
		return "/m2relay/sink"
	default:
		return "/m2relay/echo"
	}
}

func remoteOf(r *http.Request) string {
	if xff := r.Header.Get("X-Forwarded-For"); xff != "" {
		if i := strings.IndexByte(xff, ','); i >= 0 {
			return strings.TrimSpace(xff[:i])
		}
		return strings.TrimSpace(xff)
	}
	return r.RemoteAddr
}

// serveConn 承载一条 WS 连接的完整生命周期（保活/读泵/写泵/日志）。
func serveConn(w http.ResponseWriter, r *http.Request, mode connMode) {
	start := time.Now()
	ctx, cancel := context.WithCancel(r.Context())
	defer cancel()

	ws, err := websocket.Accept(w, r, nil)
	if err != nil {
		fmt.Fprintf(os.Stderr, "[m2relay] accept %s: %v\n", mode.path(), err)
		return
	}
	// 库默认读上限 32768 B 会把 262144 B 帧打死在半途（T3 自环例 1 实证：read limited at 32769 bytes）
	ws.SetReadLimit(frameSize)
	remote := remoteOf(r)
	st := &connStats{}
	fmt.Printf("[m2relay] conn path=%s remote=%s opened\n", mode.path(), remote)

	var lastInNano atomic.Int64 // 契约死判据：最近一次入站活动（数据帧/pong 成功）
	touchIn := func() { lastInNano.Store(time.Now().UnixNano()) }
	touchIn()

	var (
		mu     sync.Mutex // 保护 reason
		reason = "peer_close"
	)
	var peerClosed atomic.Bool // 对端正常关闭：此后本端任何失败不得改写 reason（J1 判据保真）
	// 对端关闭语义（错误不得毒化 reason）：读泵已置位 peerClosed、本端 ctx 已取消，或
	// 错误链含 net.ErrClosed——close 交换回程中库先终止在飞写/ping、读泵尚未置位的竞态窗
	// （T3 dl 自环实证，哨兵=库内部关连接），均属对端关闭而非故障
	harmless := func(err error) bool {
		return peerClosed.Load() || ctx.Err() != nil || errors.Is(err, net.ErrClosed)
	}
	fail := func(fmtStr string, a ...any) {
		mu.Lock()
		reason = "error:" + fmt.Sprintf(fmtStr, a...)
		mu.Unlock()
		cancel()
	}

	// 保活 goroutine：每 15s 一枚 ping（10s 超时）——独立于读泵/写泵（plan §3.1 并发契约）。
	// ping 失败≠判死：饱和下行时本端 ping 排在自己数据帧写队列后面，超时只说明出口拥塞；
	// 仅入站活动（数据帧/pong）断流 ≥recvDead 才判 keepalive_timeout（a-corp-dl2 实证修正）
	go func() {
		t := time.NewTicker(pingEvery)
		defer t.Stop()
		for {
			select {
			case <-ctx.Done():
				return
			case <-t.C:
				pctx, pcancel := context.WithTimeout(ctx, pingWait)
				err := ws.Ping(pctx)
				pcancel()
				if err != nil {
					if peerClosed.Load() || ctx.Err() != nil {
						return // 对端已正常关连，不覆盖 reason
					}
					// source 模式不判 keepalive 死：客户端设计上不发数据，饱和自推下本端
					// ping 排在自己数据写队列后面根本出不去（a-corp-dl2 两连杀实证）——
					// 写成功即存活证明，异常对端由写超时（error:sourcewrite）抓住
					if mode != modeSource && time.Since(time.Unix(0, lastInNano.Load())) >= recvDead {
						mu.Lock()
						reason = "keepalive_timeout"
						mu.Unlock()
						cancel()
						return
					}
					continue // 拥塞排队：下个 tick 重试
				}
				touchIn()
			}
		}
	}()

	frame := make([]byte, frameSize)
	var wg sync.WaitGroup

	// 读泵：控制帧由库在 Read 中处理（自动回 pong）；数据帧按模式处置
	wg.Add(1)
	go func() {
		defer wg.Done()
		for {
			typ, rd, err := ws.Reader(ctx)
			if err != nil {
				if ctx.Err() != nil {
					return // 本端主动关闭（窗口逻辑/保活），reason 已定
				}
				if websocket.CloseStatus(err) == websocket.StatusNormalClosure ||
					websocket.CloseStatus(err) == websocket.StatusGoingAway {
					peerClosed.Store(true)
					cancel()
					return // reason 保持 peer_close
				}
				fail("read:%v", err)
				return
			}
			// coder/websocket 的 Reader 流式给出帧体（无前置帧长）：echo 用 buffer 聚齐后回发
			var buf bytes.Buffer
			n, err := io.Copy(&buf, rd)
			if err != nil {
				fail("readbody:%v", err)
				return
			}
			if typ == websocket.MessageBinary {
				mu.Lock()
				st.bytesIn += n
				mu.Unlock()
				touchIn()
				if mode == modeEcho {
					// 回发在读泵内执行：coder/websocket 内部写锁串行化，与保活 ping 并发安全
					select {
					case <-ctx.Done():
						return
					default:
					}
					wctx, wcancel := context.WithTimeout(ctx, 10*time.Second)
					werr := writeFrame(ws, wctx, buf.Bytes())
					wcancel()
					if werr != nil {
						if harmless(werr) {
							return
						}
						fail("echowrite:%v", werr)
						return
					}
					mu.Lock()
					st.bytesOut += n
					mu.Unlock()
				}
			}
		}
	}()

	// 写泵：source 满速推帧；sink 无数据出口（仅保活帧）
	if mode == modeSource {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for {
				select {
				case <-ctx.Done():
					return
				default:
				}
				wctx, wcancel := context.WithTimeout(ctx, 30*time.Second)
				err := writeFrame(ws, wctx, frame)
				wcancel()
				if err != nil {
					if harmless(err) {
						return
					}
					fail("sourcewrite:%v", err)
					return
				}
				mu.Lock()
				st.bytesOut += frameSize
				mu.Unlock()
			}
		}()
	}

	wg.Wait()
	mu.Lock()
	rs := reason
	mu.Unlock()
	fmt.Printf("[m2relay] conn path=%s remote=%s closed bytes_in=%d bytes_out=%d dur_s=%.2f reason=\"%s\"\n",
		mode.path(), remote, st.bytesIn, st.bytesOut, time.Since(start).Seconds(), rs)
	_ = ws.Close(websocket.StatusInternalError, "server closing")
}

func writeFrame(ws *websocket.Conn, ctx context.Context, b []byte) error {
	w, err := ws.Writer(ctx, websocket.MessageBinary)
	if err != nil {
		return err
	}
	if _, err := w.Write(b); err != nil {
		return err
	}
	return w.Close()
}
