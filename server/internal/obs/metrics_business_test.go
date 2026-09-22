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
