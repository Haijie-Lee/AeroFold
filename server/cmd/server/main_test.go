package main

// T5 装配层单测（U-M2-03 plan §4-T5）：G9 六项 env 的默认值逐项断言 + 端口
// 解析边界 + minter/STUN 装配降级口径。STUN 装配全链经 127.0.0.1 环回实测
//（Binding 请求 → XOR-MAPPED 回包）；协议面本身由 stunobs 包测覆盖，此处钉装配。

import (
	"bytes"
	"encoding/binary"
	"fmt"
	"log/slog"
	"net"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/stunobs"
	"github.com/prometheus/client_golang/prometheus"
)

// TestEnvOr 既有 helper 的回归锚：未设/空串走 fallback，非空透传。
func TestEnvOr(t *testing.T) {
	t.Setenv("AEROFOLD_TEST_ENVOR", "v1")
	if got := envOr("AEROFOLD_TEST_ENVOR", "fb"); got != "v1" {
		t.Fatalf("envOr set = %q, want v1", got)
	}
	t.Setenv("AEROFOLD_TEST_ENVOR", "")
	if got := envOr("AEROFOLD_TEST_ENVOR", "fb"); got != "fb" {
		t.Fatalf("envOr empty = %q, want fb（空串视同未设）", got)
	}
	if got := envOr("AEROFOLD_TEST_ENVOR_UNSET_XYZ", "fb"); got != "fb" {
		t.Fatalf("envOr unset = %q, want fb", got)
	}
}

// TestEnvIntDefaults G9 默认值逐项断言（plan §3.6）：未设 → 各自 fallback；
// 非整数 → warn + fallback（误配降级不退出）。WS 入站速率 fallback 恒 0：
// 「未配置」语义交组件出厂默认 20 单源兜底（ws.go defaultWSInboundRate）。
func TestEnvIntDefaults(t *testing.T) {
	cases := []struct {
		name     string
		key      string
		fallback int
		raw      string // "" = 不设 env
		want     int
	}{
		{"ws inbound unset → 0", "AEROFOLD_WS_INBOUND_RATE", 0, "", 0},
		{"stun rate unset → 10", "AEROFOLD_STUN_RATE", defaultStunRate, "", defaultStunRate},
		{"stun burst unset → 30", "AEROFOLD_STUN_BURST", defaultStunBurst, "", defaultStunBurst},
		{"ticket ttl unset → 3600", "AEROFOLD_RELAY_TICKET_TTL_S", defaultTicketTTL, "", defaultTicketTTL},
		{"stun rate custom", "AEROFOLD_STUN_RATE", defaultStunRate, "7", 7},
		{"stun burst garbage → fallback", "AEROFOLD_STUN_BURST", defaultStunBurst, "abc", defaultStunBurst},
		{"ttl garbage → fallback", "AEROFOLD_RELAY_TICKET_TTL_S", defaultTicketTTL, "3.5", defaultTicketTTL},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if tc.raw != "" {
				t.Setenv(tc.key, tc.raw)
			}
			if got := envInt(tc.key, tc.fallback); got != tc.want {
				t.Fatalf("envInt(%s) = %d, want %d", tc.key, got, tc.want)
			}
		})
	}
}

// TestParseStunPorts 端口表解析边界：unset/空 → 出厂默认双口；空白裁剪、空项
// 与越界/非数字条目丢弃；canonical 十进制回填。
func TestParseStunPorts(t *testing.T) {
	cases := []struct {
		name string
		raw  string
		want []string
	}{
		{"unset 空串 → 默认 3478,3479", "", []string{"3478", "3479"}},
		{"纯空白 → 默认", "   ", []string{"3478", "3479"}},
		{"出厂值原样", "3478,3479", []string{"3478", "3479"}},
		{"空白与空项裁剪", " 3478 , ,3479 ", []string{"3478", "3479"}},
		{"单口", "3478", []string{"3478"}},
		{"非数字条目丢弃", "abc,3479", []string{"3479"}},
		{"越界条目丢弃（0 与 65536）", "0,3478,65536", []string{"3478"}},
		{"canonical 回填", "03478", []string{"3478"}},
		{"全无效 → 空（调用方降级禁用）", "x,y", nil},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got := parseStunPorts(tc.raw)
			if len(got) != len(tc.want) {
				t.Fatalf("parseStunPorts(%q) = %v, want %v", tc.raw, got, tc.want)
			}
			for i := range got {
				if got[i] != tc.want[i] {
					t.Fatalf("parseStunPorts(%q)[%d] = %q, want %q", tc.raw, i, got[i], tc.want[i])
				}
			}
		})
	}
}

// TestBuildRelayOffer minter 装配降级口径：key 空 → Configured=false 且 URLs
// 零值空数组（origin 未配）；key/TTL/origin 齐备 → Configured=true、默认 TTL
// 3600s、URLs 按 litmus C5 变换规则由 origin 预组装。
func TestBuildRelayOffer(t *testing.T) {
	logger := slog.New(slog.NewJSONHandler(&bytes.Buffer{}, nil))

	// key 未配 + origin 未配：503 降级面（路由照挂走 503，配置不成立≠装配失败）
	svc := buildRelayOffer(logger, []string{"3478", "3479"})
	if svc.Configured() {
		t.Fatal("空 key 应 Configured=false")
	}
	if len(svc.URLs.RelayBase) != 0 || len(svc.URLs.STUNServers) != 0 {
		t.Fatalf("未配 origin URLs 应零值空数组, got %+v", svc.URLs)
	}

	// 全配：TTL 默认 3600、URLs 由 origin 预组装
	t.Setenv("M2RELAY_TICKET_KEY", "test-key-32-bytes-aaaaaaaaaaaaaa")
	t.Setenv("AEROFOLD_PUBLIC_ORIGIN", "https://example.com")
	svc = buildRelayOffer(logger, []string{"3478", "3479"})
	if !svc.Configured() {
		t.Fatal("非空 key 应 Configured=true")
	}
	if svc.TTL != 3600*time.Second {
		t.Fatalf("TTL 默认 = %v, want 3600s", svc.TTL)
	}
	if svc.URLs.RelayBase != "wss://example.com/m2relay/pair" || len(svc.URLs.STUNServers) != 2 {
		t.Fatalf("URLs = %+v, want wss://example.com/m2relay/pair + 双 STUN 口", svc.URLs)
	}
}

// TestBuildRelayOfferTTLFallback TTL ≤0 误配（票即发即过期，attach 必 4003）
// 回退出厂默认 3600。
func TestBuildRelayOfferTTLFallback(t *testing.T) {
	logger := slog.New(slog.NewJSONHandler(&bytes.Buffer{}, nil))
	t.Setenv("AEROFOLD_RELAY_TICKET_TTL_S", "-5")
	svc := buildRelayOffer(logger, nil)
	if svc.TTL != 3600*time.Second {
		t.Fatalf("TTL=-5 应回退 3600s, got %v", svc.TTL)
	}
}

// freeUDPPort 找一个当前空闲的 UDP 端口（先绑 :0 再放——存在窗口期竞态，仅
// 测试用途可接受；占用竞态失败面由 startSTUN 的 skip 分支语义兜住）。
func freeUDPPort(t *testing.T) int {
	t.Helper()
	conn, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("probe free port: %v", err)
	}
	defer func() { _ = conn.Close() }()
	return conn.LocalAddr().(*net.UDPAddr).Port
}

// TestStartSTUN 装配面：有效口全开、单口占用失败 warn+跳过不阻他口（plan
// §4-T5「单口打开失败 warn+跳过该口，主面不退」逐字）、停机通道关闭后 conn
// 可安全 Close（Serve 不代关——调用方持关闭权）。
func TestStartSTUN(t *testing.T) {
	logger := slog.New(slog.NewJSONHandler(&bytes.Buffer{}, nil))
	good := freeUDPPort(t)
	// 占用口制造 listen 失败：必须以通配形态持有——Windows 上 loopback 专属
	// 绑定不与通配绑定冲突，通配-通配才恒冲突（本机实测 2026-09-25）
	squatter, err := net.ListenPacket("udp", ":0")
	if err != nil {
		t.Fatalf("squatter bind: %v", err)
	}
	defer func() { _ = squatter.Close() }()
	taken := squatter.LocalAddr().(*net.UDPAddr).Port

	t.Setenv("AEROFOLD_STUN_RATE", "100")
	t.Setenv("AEROFOLD_STUN_BURST", "100")
	ports := parseStunPorts(fmt.Sprintf("%d,%d", taken, good))
	if len(ports) != 2 {
		t.Fatalf("解析后应剩 2 个有效口, got %v", ports)
	}

	stop := make(chan struct{})
	conns := startSTUN(logger, ports, stop)
	if len(conns) != 1 {
		t.Fatalf("恰 1 口应打开（占用口 warn+跳过）, got %d", len(conns))
	}
	if got := conns[0].LocalAddr().(*net.UDPAddr).Port; got != good {
		t.Fatalf("打开口 = %d, want %d", got, good)
	}
	close(stop)
	for _, c := range conns {
		if err := c.Close(); err != nil {
			t.Fatalf("conn close: %v", err)
		}
	}
}

// TestStartSTUNServesBinding 装配全链环回：经 startSTUN 打开的口发 Binding
// 请求，收 XOR-MAPPED-ADDRESS 回包且映射地址 = 客户端本地地址——Serve+共享
// 令牌桶+ProcessRequest 装配序的端到端自证（零事务 ID 的回带一致性同被断言）。
func TestStartSTUNServesBinding(t *testing.T) {
	logger := slog.New(slog.NewJSONHandler(&bytes.Buffer{}, nil))
	port := freeUDPPort(t)

	stop := make(chan struct{})
	defer func() { close(stop) }()
	conns := startSTUN(logger, []string{fmt.Sprintf("%d", port)}, stop)
	if len(conns) != 1 {
		t.Fatalf("STUN 口未打开: %d", len(conns))
	}
	defer func() { _ = conns[0].Close() }()

	client, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("client bind: %v", err)
	}
	defer func() { _ = client.Close() }()

	var txn [12]byte // 全零事务 ID 合法：回带一致性即被 ParseXORMappedAddress 断言
	// 目标地址回填 127.0.0.1：装配面按 plan 逐字绑 ":"+port（通配，LocalAddr 呈
	// [::]:p 形态），UDP 客户端写通配地址非法，须以具体回环地址为对端
	target := &net.UDPAddr{IP: net.IPv4(127, 0, 0, 1), Port: conns[0].LocalAddr().(*net.UDPAddr).Port}
	if _, err := client.WriteTo(stunobs.BuildBindingRequest(txn), target); err != nil {
		t.Fatalf("write binding: %v", err)
	}
	if err := client.SetReadDeadline(time.Now().Add(3 * time.Second)); err != nil {
		t.Fatalf("deadline: %v", err)
	}
	buf := make([]byte, 1500)
	n, _, err := client.ReadFrom(buf)
	if err != nil {
		t.Fatalf("read response: %v", err)
	}
	ip, mappedPort, ok := stunobs.ParseXORMappedAddress(buf[:n], txn)
	if !ok {
		t.Fatalf("响应解析失败: % x", buf[:n])
	}
	laddr := client.LocalAddr().(*net.UDPAddr)
	if mappedPort != laddr.Port || !ip.Equal(laddr.IP) {
		t.Fatalf("mapped = %s:%d, want %s:%d", ip, mappedPort, laddr.IP, laddr.Port)
	}
	// 回包报文自证：0x0101 成功响应
	if binary.BigEndian.Uint16(buf[0:2]) != 0x0101 {
		t.Fatalf("响应类型 = %x, want 0101", buf[0:2])
	}
}

// TestStartSTUNAllPortsFail 全口失败 → 空列表 + 仅 warn（观测面禁用，主面不退）。
// 失败注入用通配-通配同占（Windows 上 loopback 专属绑定不与通配冲突，本机实测
// 2026-09-25——通配 squatter 与装配面 ":p" 同形态才恒冲突）。
func TestStartSTUNAllPortsFail(t *testing.T) {
	logger := slog.New(slog.NewJSONHandler(&bytes.Buffer{}, nil))
	squatter, err := net.ListenPacket("udp", ":0")
	if err != nil {
		t.Fatalf("squatter bind: %v", err)
	}
	defer func() { _ = squatter.Close() }()
	taken := fmt.Sprintf("%d", squatter.LocalAddr().(*net.UDPAddr).Port)

	stop := make(chan struct{})
	defer close(stop)
	if conns := startSTUN(logger, []string{taken, taken}, stop); len(conns) != 0 {
		t.Fatalf("全口失败应返回空列表, got %d conn", len(conns))
	}
}

// stunCounter 读 aerofold_stun_requests_total{result} 当前值；懒注册未触达无
// 样本 → 0。obs 计数器为 obs 包非导出单例，cmd/server 侧经
// prometheus.DefaultGatherer 差值口径读值——stunobs/handler_test.go 同判例
// 同实现（跨包测试文件不可引用，按同思路落本包）。
func stunCounter(t *testing.T, result string) float64 {
	t.Helper()
	fams, err := prometheus.DefaultGatherer.Gather()
	if err != nil {
		t.Fatalf("gather: %v", err)
	}
	for _, f := range fams {
		if f.GetName() != "aerofold_stun_requests_total" {
			continue
		}
		for _, m := range f.GetMetric() {
			for _, l := range m.GetLabel() {
				if l.GetName() == "result" && l.GetValue() == result {
					return m.GetCounter().GetValue()
				}
			}
		}
	}
	return 0
}

// counterDelta 轮询 result 桶相对 snap 的增量至 want（wait 上界后返回实际值）：
// ServeAlt 的计数在 WriteTo 之后执行，客户端收到包与计数落地间存在调度窗——
// 「收到响应即断言计数」会偶发读到旧值（T2 实证），轮询至既定增量出现消除
// 该 flake。
func counterDelta(t *testing.T, result string, snap, want float64, wait time.Duration) float64 {
	t.Helper()
	deadline := time.Now().Add(wait)
	for {
		if got := stunCounter(t, result) - snap; got == want {
			return got
		} else if time.Now().After(deadline) {
			return got
		}
		time.Sleep(10 * time.Millisecond)
	}
}

// readOne 收一个回包（3s 上界——readIdlePoll=500ms 的充裕倍数），返回报文与
// 响应源地址。
func readOne(t *testing.T, conn net.PacketConn) ([]byte, net.Addr) {
	t.Helper()
	if err := conn.SetReadDeadline(time.Now().Add(3 * time.Second)); err != nil {
		t.Fatalf("deadline: %v", err)
	}
	buf := make([]byte, 1500)
	n, from, err := conn.ReadFrom(buf)
	if err != nil {
		t.Fatalf("read response: %v", err)
	}
	return buf[:n], from
}

// loopbackTarget 装配面按 plan 逐字绑 ":"+port（通配），UDP 客户端写通配地址
// 非法，须以具体回环地址为对端（既有用例同口径）。
func loopbackTarget(port int) *net.UDPAddr {
	return &net.UDPAddr{IP: net.IPv4(127, 0, 0, 1), Port: port}
}

// TestStartSTUNDegradedBinding 退化装配零回归锚（U-M2-04 T3 ①）：单口配置走
// Serve 薄包装（内部 ServeAlt alt=nil，h==nil 兜底 ProcessRequestDiscovery），
// 普通 Binding 仍得 XOR-MAPPED 回包且计数归 respond（respond_alt 不动——单口
// 语义下结构上不存在备口回包路径）。与既有 TestStartSTUNServesBinding 的差异
// 在计数断言：钉死退化路径迁移到 discovery 委托后普通桶归属不变。
func TestStartSTUNDegradedBinding(t *testing.T) {
	logger := slog.New(slog.NewJSONHandler(&bytes.Buffer{}, nil))
	port := freeUDPPort(t)

	stop := make(chan struct{})
	defer func() { close(stop) }()
	conns := startSTUN(logger, []string{fmt.Sprintf("%d", port)}, stop)
	if len(conns) != 1 {
		t.Fatalf("STUN 口未打开: %d", len(conns))
	}
	defer func() { _ = conns[0].Close() }()

	client, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("client bind: %v", err)
	}
	defer func() { _ = client.Close() }()

	snapRespond, snapRespondAlt := stunCounter(t, "respond"), stunCounter(t, "respond_alt")
	var txn [12]byte
	if _, err := client.WriteTo(stunobs.BuildBindingRequest(txn), loopbackTarget(conns[0].LocalAddr().(*net.UDPAddr).Port)); err != nil {
		t.Fatalf("write binding: %v", err)
	}
	resp, _ := readOne(t, client)
	if binary.BigEndian.Uint16(resp[0:2]) != 0x0101 {
		t.Fatalf("响应类型 = %x, want 0101", resp[0:2])
	}
	ip, mappedPort, ok := stunobs.ParseXORMappedAddress(resp, txn)
	laddr := client.LocalAddr().(*net.UDPAddr)
	if !ok || mappedPort != laddr.Port || !ip.Equal(laddr.IP) {
		t.Fatalf("mapped = %s:%d ok=%v, want %s:%d", ip, mappedPort, ok, laddr.IP, laddr.Port)
	}
	// 计数在 WriteTo 之后：respond 轮询等落地；respond_alt 结构上恒 0 无调度窗
	if got := counterDelta(t, "respond", snapRespond, 1, 5*time.Second); got != 1 {
		t.Fatalf("respond 增量 = %v, want 1（退化路径普通桶归属漂移）", got)
	}
	if got := stunCounter(t, "respond_alt") - snapRespondAlt; got != 0 {
		t.Fatalf("respond_alt 增量 = %v, want 0", got)
	}
}

// TestStartSTUNDegradedChangePort 单口退化 fallback 闸端到端（U-M2-04 T3 ②，
// R1-B1）：CHANGE-PORT 请求得同口响应——响应源端口 = 主口本身（禁 drop：探针
// 据此判 server_unsupported 而非超时误判 nat3），计数归 respond 非 respond_alt。
func TestStartSTUNDegradedChangePort(t *testing.T) {
	logger := slog.New(slog.NewJSONHandler(&bytes.Buffer{}, nil))
	port := freeUDPPort(t)

	stop := make(chan struct{})
	defer func() { close(stop) }()
	conns := startSTUN(logger, []string{fmt.Sprintf("%d", port)}, stop)
	if len(conns) != 1 {
		t.Fatalf("STUN 口未打开: %d", len(conns))
	}
	defer func() { _ = conns[0].Close() }()
	mainPort := conns[0].LocalAddr().(*net.UDPAddr).Port

	client, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("client bind: %v", err)
	}
	defer func() { _ = client.Close() }()

	snapRespond, snapRespondAlt := stunCounter(t, "respond"), stunCounter(t, "respond_alt")
	var txn [12]byte
	if _, err := client.WriteTo(stunobs.BuildChangePortRequest(txn), loopbackTarget(mainPort)); err != nil {
		t.Fatalf("write change-port: %v", err)
	}
	resp, from := readOne(t, client)
	if got := from.(*net.UDPAddr).Port; got != mainPort {
		t.Fatalf("响应源端口 = %d, want 主口 %d（同口回落失效）", got, mainPort)
	}
	if binary.BigEndian.Uint16(resp[0:2]) != 0x0101 {
		t.Fatalf("响应类型 = %x, want 0101", resp[0:2])
	}
	if got := counterDelta(t, "respond", snapRespond, 1, 5*time.Second); got != 1 {
		t.Fatalf("respond 增量 = %v, want 1（fallback 闸计数归属漂移）", got)
	}
	if got := stunCounter(t, "respond_alt") - snapRespondAlt; got != 0 {
		t.Fatalf("respond_alt 增量 = %v, want 0", got)
	}
}

// TestStartSTUNAltPair 双口交叉互指真装配集成锚（U-M2-04 T3 ③）：恰 2 口时
// startSTUN 起双向 ServeAlt——发往主口的 CHANGE-PORT 请求经兄弟口 socket 回
// 源（响应源端口 = 备口），计数归 respond_alt（respond 不动）。这是 T2 单元
// 互指之外的装配面实锚：装配序（先集齐后启动）与 h=ProcessRequestDiscovery
// 直传全在环回链上自证。
func TestStartSTUNAltPair(t *testing.T) {
	logger := slog.New(slog.NewJSONHandler(&bytes.Buffer{}, nil))
	p1 := freeUDPPort(t)
	p2 := freeUDPPort(t)
	for p2 == p1 { // freeUDPPort 释放后重取，极小概率撞同口——双口须互异
		p2 = freeUDPPort(t)
	}

	stop := make(chan struct{})
	defer func() { close(stop) }()
	conns := startSTUN(logger, []string{fmt.Sprintf("%d", p1), fmt.Sprintf("%d", p2)}, stop)
	if len(conns) != 2 {
		t.Fatalf("双口应全开, got %d", len(conns))
	}
	defer func() {
		_ = conns[0].Close()
		_ = conns[1].Close()
	}()
	mainPort := conns[0].LocalAddr().(*net.UDPAddr).Port
	altPort := conns[1].LocalAddr().(*net.UDPAddr).Port

	client, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("client bind: %v", err)
	}
	defer func() { _ = client.Close() }()

	snapRespond, snapRespondAlt := stunCounter(t, "respond"), stunCounter(t, "respond_alt")
	var txn [12]byte
	if _, err := client.WriteTo(stunobs.BuildChangePortRequest(txn), loopbackTarget(mainPort)); err != nil {
		t.Fatalf("write change-port: %v", err)
	}
	resp, from := readOne(t, client)
	if got := from.(*net.UDPAddr).Port; got != altPort {
		t.Fatalf("响应源端口 = %d, want 兄弟口 %d（交叉互指未装配）", got, altPort)
	}
	if binary.BigEndian.Uint16(resp[0:2]) != 0x0101 {
		t.Fatalf("响应类型 = %x, want 0101", resp[0:2])
	}
	if got := counterDelta(t, "respond_alt", snapRespondAlt, 1, 5*time.Second); got != 1 {
		t.Fatalf("respond_alt 增量 = %v, want 1（真装配应走备口桶）", got)
	}
	if got := stunCounter(t, "respond") - snapRespond; got != 0 {
		t.Fatalf("respond 增量 = %v, want 0", got)
	}
}

// TestSecretGuard SEC-03：compose dev 内置默认机密（随仓公开）命中即拒启——
// 显式 AEROFOLD_ALLOW_INSECURE_DEFAULTS=1 才放行（CI 冒烟/本地 dev）；
// 非默认值静默通过（生产零噪）。
func TestSecretGuard(t *testing.T) {
	cases := []struct {
		name         string
		priv, pepper string
		allow        string
		wantErr      bool
	}{
		{"both default no allow", devDefaultAuthPrivkey, devDefaultKeyPepper, "", true},
		{"priv default only", devDefaultAuthPrivkey, "real-pepper-32-bytes-xxxxxxxxx", "", true},
		{"pepper default only", "realprivkeynotdefaultvalue", devDefaultKeyPepper, "", true},
		{"both default with allow", devDefaultAuthPrivkey, devDefaultKeyPepper, "1", false},
		{"real secrets", "realprivkeynotdefaultvalue", "real-pepper-32-bytes-xxxxxxxxx", "", false},
		{"empty priv still guarded by empty-check upstream", "", "real-pepper-32-bytes-xxxxxxxxx", "", false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			t.Setenv("AEROFOLD_ALLOW_INSECURE_DEFAULTS", tc.allow)
			err := secretGuard(tc.priv, tc.pepper)
			if tc.wantErr && err == nil {
				t.Fatalf("want error, got nil")
			}
			if !tc.wantErr && err != nil {
				t.Fatalf("want nil, got %v", err)
			}
		})
	}
}
