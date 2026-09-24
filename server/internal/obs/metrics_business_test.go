package obs

// metrics_business.go 单测（plan Task 2 ④，TDD 先红后绿）：三计数器 sync.Once
// 幂等注册（双调用不 panic——plan §10 风险表「重复注册」缓解的机器钉子）、
// testutil.ToFloat64 计数正确、名称哨兵（§5 常量逐字，断言即文档——NFR-5.2
// 面板 PromQL 与告警按名抓取）。

import (
	"strings"
	"testing"

	"github.com/prometheus/client_golang/prometheus/testutil"
)

// TestBusinessCounters 幂等注册 + 计数语义 + 名称哨兵。
func TestBusinessCounters(t *testing.T) {
	// 双调用：若 MustRegister 未被 sync.Once 守护，第二次调用即 panic
	CountIPv6CandidateSession()
	CountIPv6CandidateSession()
	CountIPv6Established()
	CountIPv6Established()
	CountGhostFiltered(1)
	CountGhostFiltered(3)

	if got := testutil.ToFloat64(ipv6CandidateSessions); got != 2 {
		t.Errorf("ipv6CandidateSessions = %v, want 2（口径①按会话自增）", got)
	}
	if got := testutil.ToFloat64(ipv6Established); got != 2 {
		t.Errorf("ipv6Established = %v, want 2（口径②按上报自增）", got)
	}
	if got := testutil.ToFloat64(ghostFiltered); got != 4 {
		t.Errorf("ghostFiltered = %v, want 4（按剔除条数累加）", got)
	}

	// 名称哨兵：§5 三个 counter 名逐字（面板/告警依赖，改名即炸出）
	for _, tc := range []struct {
		name string
		desc string
	}{
		{"aerofold_sessions_ipv6_candidates_total", ipv6CandidateSessions.Desc().String()},
		{"aerofold_sessions_ipv6_established_total", ipv6Established.Desc().String()},
		{"aerofold_candidates_ghost_filtered_total", ghostFiltered.Desc().String()},
	} {
		if !strings.Contains(tc.desc, `fqName: "`+tc.name+`"`) {
			t.Errorf("counter desc = %s, want fqName %q（§5 名称逐字）", tc.desc, tc.name)
		}
	}
}

// TestDiagCounters U-M1-05 Task 1 两计数器：sync.Once 幂等（与上三 counter 共用
// metricsOnce，同进程双注册即 panic——同判例）、按桶计数、nil 三态（CountProbeBytes
// 仅非 nil 才 Add，nil 不产生样本）、名称哨兵（§6 obs 段逐字）。
func TestDiagCounters(t *testing.T) {
	CountChecks("quick")
	CountChecks("quick")
	CountChecks("deep")

	if got := testutil.ToFloat64(diagChecks.WithLabelValues("quick")); got != 2 {
		t.Errorf("diagChecks{quick} = %v, want 2", got)
	}
	if got := testutil.ToFloat64(diagChecks.WithLabelValues("deep")); got != 1 {
		t.Errorf("diagChecks{deep} = %v, want 1", got)
	}

	up, down, relay := int64(100), int64(250), int64(7)
	CountProbeBytes(&up, &down, &relay)
	CountProbeBytes(nil, &down, nil) // nil 向不得动计数（本次上报未携带该向）
	if got := testutil.ToFloat64(diagProbeBytes.WithLabelValues("up")); got != 100 {
		t.Errorf(`diagProbeBytes{up} = %v, want 100`, got)
	}
	if got := testutil.ToFloat64(diagProbeBytes.WithLabelValues("down")); got != 500 {
		t.Errorf(`diagProbeBytes{down} = %v, want 500（两次各 250 累加；第二次 up/relay 传 nil 不动计数）`, got)
	}
	if got := testutil.ToFloat64(diagProbeBytes.WithLabelValues("via_relay")); got != 7 {
		t.Errorf(`diagProbeBytes{via_relay} = %v, want 7`, got)
	}

	// 名称哨兵：两 counter 名逐字（CounterVec 无导出 Desc——经子计数器 Desc 取
	// fqName，WithLabelValues 的桶在本测试上文均已触达存在）
	for _, tc := range []struct {
		name string
		desc string
	}{
		{"aerofold_diag_checks_total", diagChecks.WithLabelValues("quick").Desc().String()},
		{"aerofold_diag_probe_bytes_total", diagProbeBytes.WithLabelValues("up").Desc().String()},
	} {
		if !strings.Contains(tc.desc, `fqName: "`+tc.name+`"`) {
			t.Errorf("counter desc = %s, want fqName %q（§6 名称逐字）", tc.desc, tc.name)
		}
	}
}

// TestRelayOfferCounter U-M2-03 中继票发放计数器：与既有 counter 共用
// metricsOnce（同进程双注册即 panic——幂等判例同上）、按 result 分桶计数、
// 名称哨兵（plan §3.8 简写 relay_offers_total 的落地名逐字）。
func TestRelayOfferCounter(t *testing.T) {
	CountRelayOffer("minted")
	CountRelayOffer("minted")
	CountRelayOffer("not_configured")

	if got := testutil.ToFloat64(relayOffers.WithLabelValues("minted")); got != 2 {
		t.Errorf(`relayOffers{minted} = %v, want 2（每个成功产出的角色裁剪载荷计一）`, got)
	}
	if got := testutil.ToFloat64(relayOffers.WithLabelValues("not_configured")); got != 1 {
		t.Errorf(`relayOffers{not_configured} = %v, want 1`, got)
	}
	if !strings.Contains(relayOffers.WithLabelValues("minted").Desc().String(), `fqName: "aerofold_relay_offers_total"`) {
		t.Errorf("counter desc = %s, want fqName aerofold_relay_offers_total（plan §3.8 名称逐字）",
			relayOffers.WithLabelValues("minted").Desc().String())
	}
}

// TestWSInboundCounter U-M2-03 T3 WS 入站分发计数器：与既有 counter 共用
// metricsOnce（同进程双注册即 panic——幂等判例同上）、type×result 双桶计数、
// 名称哨兵（plan §3.8 简写 ws_inbound_total 的落地名逐字）。
func TestWSInboundCounter(t *testing.T) {
	CountWSInbound("connect.candidates", "ok")
	CountWSInbound("connect.candidates", "slow")
	CountWSInbound("device.online", "ok")
	CountWSInbound("unknown", "bad")

	if got := testutil.ToFloat64(wsInbound.WithLabelValues("connect.candidates", "ok")); got != 1 {
		t.Errorf(`wsInbound{connect.candidates,ok} = %v, want 1`, got)
	}
	if got := testutil.ToFloat64(wsInbound.WithLabelValues("connect.candidates", "slow")); got != 1 {
		t.Errorf(`wsInbound{connect.candidates,slow} = %v, want 1（令牌桶超限）`, got)
	}
	if got := testutil.ToFloat64(wsInbound.WithLabelValues("device.online", "ok")); got != 1 {
		t.Errorf(`wsInbound{device.online,ok} = %v, want 1`, got)
	}
	if got := testutil.ToFloat64(wsInbound.WithLabelValues("unknown", "bad")); got != 1 {
		t.Errorf(`wsInbound{unknown,bad} = %v, want 1（未注册 type 一律字面 unknown——防基数爆炸）`, got)
	}
	if !strings.Contains(wsInbound.WithLabelValues("unknown", "bad").Desc().String(), `fqName: "aerofold_ws_inbound_total"`) {
		t.Errorf("counter desc = %s, want fqName aerofold_ws_inbound_total（plan §3.8 名称逐字）",
			wsInbound.WithLabelValues("unknown", "bad").Desc().String())
	}
}

// TestSTUNRequestCounter U-M2-03 T4 STUN 观测面请求计数器：与既有 counter
// 共用 metricsOnce（同进程双注册即 panic——幂等判例同上）、result 桶计数、
// 名称哨兵（plan §3.8 简写 stun_requests_total 的落地名逐字）；U-M2-04 T2 扩
// respond_alt 桶（名称哨兵同族扩展——枚举三处同步 [常量/help/本哨兵] 的 obs
// 侧钉子，§2 Review Focus 4）。
func TestSTUNRequestCounter(t *testing.T) {
	CountSTUNRequest("respond")
	CountSTUNRequest("respond")
	CountSTUNRequest("drop")
	CountSTUNRequest("malformed")
	CountSTUNRequest("respond_alt")

	if got := testutil.ToFloat64(stunRequests.WithLabelValues("respond")); got != 2 {
		t.Errorf(`stunRequests{respond} = %v, want 2`, got)
	}
	if got := testutil.ToFloat64(stunRequests.WithLabelValues("drop")); got != 1 {
		t.Errorf(`stunRequests{drop} = %v, want 1（非 Binding 与限流超限同桶）`, got)
	}
	if got := testutil.ToFloat64(stunRequests.WithLabelValues("malformed")); got != 1 {
		t.Errorf(`stunRequests{malformed} = %v, want 1`, got)
	}
	if got := testutil.ToFloat64(stunRequests.WithLabelValues("respond_alt")); got != 1 {
		t.Errorf(`stunRequests{respond_alt} = %v, want 1（U-M2-04 备口回包桶）`, got)
	}
	if !strings.Contains(stunRequests.WithLabelValues("respond").Desc().String(), `fqName: "aerofold_stun_requests_total"`) {
		t.Errorf("counter desc = %s, want fqName aerofold_stun_requests_total（plan §3.8 名称逐字）",
			stunRequests.WithLabelValues("respond").Desc().String())
	}
	// 枚举哨兵：help 文本须列明 respond_alt（Desc().String() 含 help 全文——
	// 面板 PromQL 按 result 枚举抓取，help 漏列即枚举漂移）
	if !strings.Contains(stunRequests.WithLabelValues("respond_alt").Desc().String(), "respond_alt") {
		t.Errorf("counter help 未列 respond_alt 枚举（help 文本同步）：%s",
			stunRequests.WithLabelValues("respond_alt").Desc().String())
	}
}
