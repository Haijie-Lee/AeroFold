package main

// stunprobe 单测（U-M2-03 T5）：端口表解析边界 + 单口探测全链环回——环回侧
// 直接用 stunobs.Serve 当服务端，验证仪器与观测面的协议互认（同一 C.12 口径
// 的两侧消费）。U-M2-04 T4 追加 classify 面：判定矩阵表驱动 + 回环端到端 +
// 负例判读 + exit 码表驱动。

import (
	"bytes"
	"errors"
	"net"
	"regexp"
	"strconv"
	"strings"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/stunobs"
)

// TestParsePorts 端口表解析：裁剪/空项/越界丢弃与合法透传。
func TestParsePorts(t *testing.T) {
	cases := []struct {
		name string
		raw  string
		want int
	}{
		{"出厂双口", "3478,3479", 2},
		{"空白空项裁剪", " 3478 , ,3479 ", 2},
		{"越界丢弃", "0,1,65535,65536", 2},
		{"非数字丢弃", "x,3478", 1},
		{"全无效 → 空", "x,y", 0},
		{"空串 → 空", "", 0},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := len(parsePorts(tc.raw)); got != tc.want {
				t.Fatalf("parsePorts(%q) 长度 = %d, want %d", tc.raw, got, tc.want)
			}
		})
	}
}

// TestProbePortLoopback 全链环回：stunobs.Serve 假服务端 + probeConn 客户端
// （注入自有 conn 才能断言映射端口 = 本地端口——net.Dial 的本地口不可预知），
// 验证仪器与观测面的协议互认（同一 C.12 口径的两侧消费）。
func TestProbePortLoopback(t *testing.T) {
	server, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("server bind: %v", err)
	}
	defer func() { _ = server.Close() }()
	stop := make(chan struct{})
	defer close(stop)
	go stunobs.Serve(server, nil, nil, stop) // limiter nil = 不限流（单测便利面）

	conn, err := net.Dial("udp", server.LocalAddr().String())
	if err != nil {
		t.Fatalf("dial: %v", err)
	}
	defer func() { _ = conn.Close() }()
	ip, port, err := probeConn(conn, 3*time.Second)
	if err != nil {
		t.Fatalf("probeConn: %v", err)
	}
	laddr := conn.LocalAddr().(*net.UDPAddr)
	if port != laddr.Port || !ip.Equal(net.IPv4(127, 0, 0, 1)) {
		t.Fatalf("mapped = %s:%d, want 127.0.0.1:%d", ip, port, laddr.Port)
	}
}

// TestProbePortUnreachable 无监听口 → 超时非零退出路径（err != nil）。
func TestProbePortUnreachable(t *testing.T) {
	// UDP 无连接：写往无监听口在 Windows 上首写可"成功"，靠读超时判失败——
	// 短超时（200ms）保持测试快速且口径与生产一致
	if _, _, err := probePort("127.0.0.1", "1", 200*time.Millisecond); err == nil {
		t.Fatal("无监听口应超时报错")
	}
}

// —— classify（U-M2-04 T4）——

// detailRe §3.2 DETAIL 六键模板正则（六键齐备 + 各值∈闭集——T6 判据同款可判定）。
var detailRe = regexp.MustCompile(
	`^DETAIL=mapping=(stable|port_dependent|unavailable);` +
		`filtering=(non_port_dependent|port_dependent|unavailable);` +
		`allocation=(parity_preserved|random|unavailable);` +
		`parity_note=\d+偶\d+奇;samples=\d+;` +
		`reason=(ok|mapping_unavailable|filtering_unavailable|server_unsupported|invalid_input)$`)

// assertFiveLines classify stdout 形态断言：恰 5 行 NAME=value、顺序固定
// （§3.3）、DETAIL 命中六键模板；want（行前缀→期望值）非空项逐行全等断言，
// wantReason 非空时断言 DETAIL 尾键（reason 是末键，后缀断言无歧义）。
func assertFiveLines(t *testing.T, out string, want map[string]string, wantReason string) {
	t.Helper()
	lines := strings.Split(strings.TrimSuffix(out, "\n"), "\n")
	if len(lines) != 5 {
		t.Fatalf("stdout 行数 = %d, want 5；原文：\n%s", len(lines), out)
	}
	prefixes := [5]string{"NAT_TYPE=", "MAPPING=", "FILTERING=", "ALLOCATION=", "DETAIL="}
	for i, prefix := range prefixes {
		if !strings.HasPrefix(lines[i], prefix) {
			t.Fatalf("第 %d 行 = %q, want 前缀 %q", i+1, lines[i], prefix)
		}
	}
	if !detailRe.MatchString(lines[4]) {
		t.Fatalf("DETAIL 行不符 §3.2 六键模板: %q", lines[4])
	}
	for i, prefix := range prefixes[:4] {
		if v, ok := want[prefix]; ok && lines[i] != prefix+v {
			t.Fatalf("第 %d 行 = %q, want %q", i+1, lines[i], prefix+v)
		}
	}
	if wantReason != "" && !strings.HasSuffix(lines[4], ";reason="+wantReason) {
		t.Fatalf("DETAIL reason 尾键不符: %q, want 尾缀 ;reason=%s", lines[4], wantReason)
	}
}

// TestClassifyVerdict 判定矩阵全枚举表驱动（§2 Review Focus 2 / R2-1/R2-7）：
// 27 组合（3 mapping×3 filtering×3 allocation，filterSource 取 canonical 配对
// ——litmus B5，非 (stable,unavailable) 行不消费第 4 参）+ (stable,unavailable)
// 双来源 3 例 + 非法/错位 ≥1 例；natType+reason 双返回值逐例断言。期望值按
// §3.1 矩阵逐字硬编码（预期值若在测试侧重推矩阵即失去钉死意义）。
func TestClassifyVerdict(t *testing.T) {
	const (
		mSt  = "stable"
		mPd  = "port_dependent"
		mUn  = "unavailable"
		fNpd = "non_port_dependent"
		fPd  = "port_dependent"
		fUn  = "unavailable"
		aPar = "parity_preserved"
		aRan = "random"
		aUn  = "unavailable"
		sAlt = "alt_ok"
		sTim = "timeout"
		sSrv = "server_unsupported"
		sBot = "both_failed"
	)
	cases := []struct {
		name                           string
		mapping, filtering, allocation string
		filterSource                   string
		wantType, wantReason           string
	}{
		// mapping=port_dependent（9 行）：filtering/allocation 任意 → nat4/ok
		{"pd|npd|parity", mPd, fNpd, aPar, sAlt, "nat4", "ok"},
		{"pd|npd|random", mPd, fNpd, aRan, sAlt, "nat4", "ok"},
		{"pd|npd|unavailable", mPd, fNpd, aUn, sAlt, "nat4", "ok"},
		{"pd|pd|parity", mPd, fPd, aPar, sTim, "nat4", "ok"},
		{"pd|pd|random", mPd, fPd, aRan, sTim, "nat4", "ok"},
		{"pd|pd|unavailable", mPd, fPd, aUn, sTim, "nat4", "ok"},
		{"pd|un|parity", mPd, fUn, aPar, sBot, "nat4", "ok"},
		{"pd|un|random", mPd, fUn, aRan, sBot, "nat4", "ok"},
		{"pd|un|unavailable", mPd, fUn, aUn, sBot, "nat4", "ok"},
		// stable|non_port_dependent（3 行）→ nat2/ok（nat1|nat2 单 IP 不可分）
		{"st|npd|parity", mSt, fNpd, aPar, sAlt, "nat2", "ok"},
		{"st|npd|random", mSt, fNpd, aRan, sAlt, "nat2", "ok"},
		{"st|npd|unavailable", mSt, fNpd, aUn, sAlt, "nat2", "ok"},
		// stable|port_dependent（3 行）→ nat3/ok
		{"st|pd|parity", mSt, fPd, aPar, sTim, "nat3", "ok"},
		{"st|pd|random", mSt, fPd, aRan, sTim, "nat3", "ok"},
		{"st|pd|unavailable", mSt, fPd, aUn, sTim, "nat3", "ok"},
		// (stable,unavailable) 双来源（R2-1）：both_failed→filtering_unavailable
		{"st|un|parity|both_failed", mSt, fUn, aPar, sBot, "unknown", "filtering_unavailable"},
		{"st|un|random|both_failed", mSt, fUn, aRan, sBot, "unknown", "filtering_unavailable"},
		{"st|un|unavailable|both_failed", mSt, fUn, aUn, sBot, "unknown", "filtering_unavailable"},
		// (stable,unavailable) 双来源：server_unsupported→server_unsupported
		{"st|un|parity|server_unsupported", mSt, fUn, aPar, sSrv, "unknown", "server_unsupported"},
		{"st|un|random|server_unsupported", mSt, fUn, aRan, sSrv, "unknown", "server_unsupported"},
		{"st|un|unavailable|server_unsupported", mSt, fUn, aUn, sSrv, "unknown", "server_unsupported"},
		// mapping=unavailable（9 行）：filtering 任意 → unknown/mapping_unavailable
		{"un|npd|parity", mUn, fNpd, aPar, sBot, "unknown", "mapping_unavailable"},
		{"un|npd|random", mUn, fNpd, aRan, sBot, "unknown", "mapping_unavailable"},
		{"un|npd|unavailable", mUn, fNpd, aUn, sBot, "unknown", "mapping_unavailable"},
		{"un|pd|parity", mUn, fPd, aPar, sBot, "unknown", "mapping_unavailable"},
		{"un|pd|random", mUn, fPd, aRan, sBot, "unknown", "mapping_unavailable"},
		{"un|pd|unavailable", mUn, fPd, aUn, sBot, "unknown", "mapping_unavailable"},
		{"un|un|parity", mUn, fUn, aPar, sBot, "unknown", "mapping_unavailable"},
		{"un|un|random", mUn, fUn, aRan, sBot, "unknown", "mapping_unavailable"},
		{"un|un|unavailable", mUn, fUn, aUn, sBot, "unknown", "mapping_unavailable"},
		// 非法/错位输入（R2-7）：一律 unknown+invalid_input
		{"非法 mapping 值", "eim", fNpd, aPar, sAlt, "unknown", "invalid_input"},
		{"非法 filtering 值", mSt, "eif", aPar, sAlt, "unknown", "invalid_input"},
		{"非法 allocation 值", mSt, fNpd, "fixed_port", sAlt, "unknown", "invalid_input"},
		{"(stable,unavailable) 行 filterSource 语义错位", mSt, fUn, aPar, sTim, "unknown", "invalid_input"},
		{"非 (stable,unavailable) 行 filterSource 不被消费", mPd, fPd, aPar, "bogus_source", "nat4", "ok"},
	}
	// plan 下限锚：≥31 例（27 组合 + 双来源 3 + 非法 ≥1），防后续精简
	if len(cases) < 31 {
		t.Fatalf("表驱动用例数 = %d, want ≥31", len(cases))
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			gotType, gotReason := classifyVerdict(tc.mapping, tc.filtering, tc.allocation, tc.filterSource)
			if gotType != tc.wantType || gotReason != tc.wantReason {
				t.Fatalf("classifyVerdict(%q,%q,%q,%q) = (%q,%q), want (%q,%q)",
					tc.mapping, tc.filtering, tc.allocation, tc.filterSource,
					gotType, gotReason, tc.wantType, tc.wantReason)
			}
		})
	}
}

// startFakePair 进程内假服务端对（T4 脚手架）：wire 在两个既有 goroutine 内
// 各装配一个口的读循环（idx 区分主/备；cross 用法经 other 互指）。返回双口
// 端口表（主口在前——classify 第 1 口=主口）与收尾函数（stop 关闭→等双循环
// 退出→关 socket——ServeAlt/Serve 不代关 conn，T4 契约延续）。
func startFakePair(t *testing.T, wire func(self, other net.PacketConn, idx int, stop <-chan struct{})) ([]string, func()) {
	t.Helper()
	a, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen udp a: %v", err)
	}
	b, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen udp b: %v", err)
	}
	stop := make(chan struct{})
	done := make(chan struct{}, 2)
	go func() { defer func() { done <- struct{}{} }(); wire(a, b, 0, stop) }()
	go func() { defer func() { done <- struct{}{} }(); wire(b, a, 1, stop) }()
	ports := []string{
		strconv.Itoa(a.LocalAddr().(*net.UDPAddr).Port),
		strconv.Itoa(b.LocalAddr().(*net.UDPAddr).Port),
	}
	return ports, func() {
		close(stop)
		for i := 0; i < 2; i++ {
			select {
			case <-done:
			case <-time.After(3 * time.Second):
				t.Error("假服务端 stop 后 3s 未退出")
			}
		}
		_ = a.Close()
		_ = b.Close()
	}
}

// runClassifyOver runClassify 全流程便捷入口：对回环假服务端端口表执行 classify
// 并返回 stdout 全文（exit 码非 0 即 Fatal——已完成分类恒 0）。
func runClassifyOver(t *testing.T, ports []string, timeout time.Duration) string {
	t.Helper()
	var out bytes.Buffer
	if code := runClassify("127.0.0.1", ports, timeout, &out); code != 0 {
		t.Fatalf("runClassify exit = %d, want 0", code)
	}
	return out.String()
}

// TestClassifyLoopback 回环端到端管线锚（R2：回环无 NAT——本例钉「探针序列×
// 观测面×渲染」管线互通，非 NAT 语义锚）：双口 ServeAlt 交叉互指（T2 形态）
// 下 classify 全序列 → nat2/ok、恰 5 行、exit 0。
func TestClassifyLoopback(t *testing.T) {
	ports, cleanup := startFakePair(t, func(self, other net.PacketConn, _ int, stop <-chan struct{}) {
		stunobs.ServeAlt(self, other, stunobs.ProcessRequestDiscovery, nil, stop)
	})
	defer cleanup()
	out := runClassifyOver(t, ports, time.Second)
	assertFiveLines(t, out, map[string]string{
		"NAT_TYPE=":   "nat2",
		"MAPPING=":    "stable", // 10 样本同为客户端临时口（回环无 NAT）
		"FILTERING=":  "non_port_dependent",
		"ALLOCATION=": "parity_preserved", // 10 样本同值 → 同奇偶
	}, "ok")
}

// TestClassifyNegative 负例判读（R2-4）：假服务端偏置下的诚实降级与 nat4。
// 脚手架前提（litmus D4）：mapping 门槛须可达——每口 ≥3 有效样本，否则门槛
// 短路成 mapping=unavailable 会掩蔽 filtering 断言。
func TestClassifyNegative(t *testing.T) {
	t.Run("同口回落_server_unsupported", func(t *testing.T) {
		// 双口各跑 Serve 薄包装（alt=nil）：CHANGE-PORT 得同口回落响应（T2
		// fallback 闸的探针侧判读）→ filtering=unavailable + NAT_TYPE=unknown
		ports, cleanup := startFakePair(t, func(self, _ net.PacketConn, _ int, stop <-chan struct{}) {
			stunobs.Serve(self, nil, nil, stop)
		})
		defer cleanup()
		out := runClassifyOver(t, ports, time.Second)
		assertFiveLines(t, out, map[string]string{
			"NAT_TYPE=":  "unknown",
			"MAPPING=":   "stable", // 每口 5/5 有效样本（D4 前提成立）
			"FILTERING=": "unavailable",
		}, "server_unsupported")
	})

	t.Run("双口异映射端口_nat4", func(t *testing.T) {
		// 伪映射端口 = 客户端源端口+口序偏移（主口 +1000 / 备口 +2000 互异）
		// → 跨口样本必异；每口 5/5 有效样本满足门槛（D4）→ port_dependent+nat4
		fakeMapped := func(offset int) stunobs.HandlerV2 {
			return func(packet []byte, ip net.IP, port int) ([]byte, bool, bool) {
				var txn [12]byte
				copy(txn[:], packet[8:20]) // 请求 8-20B = 事务 ID（构造侧同布局）
				return stunobs.MappedAddress(ip, port+offset, txn), false, true
			}
		}
		ports, cleanup := startFakePair(t, func(self, _ net.PacketConn, idx int, stop <-chan struct{}) {
			stunobs.ServeAlt(self, nil, fakeMapped([]int{1000, 2000}[idx]), nil, stop)
		})
		defer cleanup()
		out := runClassifyOver(t, ports, time.Second)
		assertFiveLines(t, out, map[string]string{
			"NAT_TYPE=": "nat4",
			"MAPPING=":  "port_dependent", // 双口映射端口互异（矩阵行 1：filtering 任意）
		}, "ok")
	})

	t.Run("CHANGE_PORT全超时且可达_nat3", func(t *testing.T) {
		// 只应普通 Binding（20B 报头），静默丢 CHANGE-PORT——探针仅有的两种
		// 请求形态按长度判别即足（测试脚手架，非协议判定）。3 次全超时 +
		// 现发普通 Binding 可达（R2-9）→ port_dependent/timeout → nat3
		plainOnly := func(packet []byte, ip net.IP, port int) ([]byte, bool, bool) {
			if len(packet) != len(stunobs.BuildBindingRequest([12]byte{})) {
				return nil, false, false
			}
			var txn [12]byte
			copy(txn[:], packet[8:20])
			return stunobs.MappedAddress(ip, port, txn), false, true
		}
		ports, cleanup := startFakePair(t, func(self, _ net.PacketConn, _ int, stop <-chan struct{}) {
			stunobs.ServeAlt(self, nil, plainOnly, nil, stop)
		})
		defer cleanup()
		// 短读超时：3 次全超时+可达性探测须真等 4 个超时周期，压总时长
		out := runClassifyOver(t, ports, 200*time.Millisecond)
		assertFiveLines(t, out, map[string]string{
			"NAT_TYPE=":  "nat3",
			"MAPPING=":   "stable",
			"FILTERING=": "port_dependent",
		}, "ok")
	})
}

// TestDecideExit exit 码表驱动（B-R3-2 / litmus B7+D5）：classify+ports≠2→2、
// listenErr≠nil→1、正常分类→0；外加序列未完成与非 classify 场景防御行。
func TestDecideExit(t *testing.T) {
	cases := []struct {
		name      string
		scenario  string
		portsN    int
		listenErr error
		verdictOK bool
		want      int
	}{
		{"classify 端口数 3 → 用法错", scenarioClassify, 3, nil, false, 2},
		{"classify 端口数 1 → 用法错", scenarioClassify, 1, nil, false, 2},
		{"listen 失败 → 本机资源", scenarioClassify, 2, errors.New("bind: boom"), false, 1},
		{"序列未完成 → 本机资源", scenarioClassify, 2, nil, false, 1},
		{"正常分类（含 unknown）→ 0", scenarioClassify, 2, nil, true, 0},
		{"非 classify 场景（防御）→ 2", "", 2, nil, true, 2},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := decideExit(tc.scenario, tc.portsN, tc.listenErr, tc.verdictOK); got != tc.want {
				t.Fatalf("decideExit(%q,%d,%v,%v) = %d, want %d",
					tc.scenario, tc.portsN, tc.listenErr, tc.verdictOK, got, tc.want)
			}
		})
	}
}
