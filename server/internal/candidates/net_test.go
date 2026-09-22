package candidates

// net.go Filter 单测（plan Task 2 ④，TDD 先红后绿）：Q6 单一规则逐项——
// AC-26 全幽灵族负断言（fe80::/10、Teredo 2001::/32、6to4 2002::/16、ULA
// fd00::/8、::1 loopback、ff02::1 组播、::ffff:1.2.3.4 IPv4-mapped）+
// 2000::/3 GUA 正例（含 2001:db8 不被 Teredo /32 误伤）+ lan 私网/公网 IPv4
// 正例 + ipv4_srflx 私网/环回负例 + ISATAP 豁免正例。纯函数，无 IO。

import (
	"reflect"
	"testing"
)

// TestFilterGhostFamily 幽灵族与合法族逐项表驱动（ghost=true 应剔）。
func TestFilterGhostFamily(t *testing.T) {
	tests := []struct {
		name  string
		cand  Candidate
		ghost bool
	}{
		// —— AC-26 幽灵族负断言（IPv6：GUA 前置数学排除 + Teredo/6to4 显式剔）——
		{"link-local fe80::/10", Candidate{Type: TypeLAN, IP: "fe80::1", Port: 1}, true},
		{"teredo 2001::/32", Candidate{Type: TypeIPv6, IP: "2001:0:1234:5678:89ab:cdef:1.2.3.4", Port: 1}, true},
		{"6to4 2002::/16", Candidate{Type: TypeIPv6, IP: "2002:c000:201::1", Port: 1}, true},
		{"ula fd00::/8", Candidate{Type: TypeLAN, IP: "fd00::1", Port: 1}, true},
		{"loopback ::1", Candidate{Type: TypeLAN, IP: "::1", Port: 1}, true},
		{"multicast ff02::1", Candidate{Type: TypeLAN, IP: "ff02::1", Port: 1}, true},
		{"ipv4-mapped ::ffff:1.2.3.4", Candidate{Type: TypeLAN, IP: "::ffff:1.2.3.4", Port: 1}, true},
		{"ipv4-mapped 带 type=ipv6", Candidate{Type: TypeIPv6, IP: "::ffff:8.8.8.8", Port: 1}, true},
		// —— IPv6 正例（2000::/3 GUA）——
		{"gua 2606::/...", Candidate{Type: TypeIPv6, IP: "2606:4700::1111", Port: 443}, false},
		// 2001:db8 在 2000::/3 内且不在 Teredo 2001::/32 内——保留（/32 精确匹配哨兵）
		{"gua 2001:db8 非 teredo", Candidate{Type: TypeIPv6, IP: "2001:db8::1", Port: 3478}, false},
		// ISATAP 豁免：GUA 前缀 + 0000:5efe 接口标识，服务端不滤（Q6，探测归客户端 FR-8.13）
		{"isatap 风格 gua 豁免", Candidate{Type: TypeIPv6, IP: "2001:db8:1::5efe:10.0.0.5", Port: 1}, false},
		// —— IPv4 lan 正例：RFC1918 私网 + 公网均允许 ——
		{"lan rfc1918 私网", Candidate{Type: TypeLAN, IP: "192.168.1.10", Port: 5000}, false},
		{"lan 公网", Candidate{Type: TypeLAN, IP: "1.2.3.4", Port: 5000}, false},
		// —— ipv4_srflx/relay：须公网 IPv4 ——
		{"srflx 公网", Candidate{Type: TypeSrflx, IP: "8.8.8.8", Port: 3478}, false},
		{"relay 公网", Candidate{Type: TypeRelay, IP: "93.184.216.34", Port: 443}, false},
		// —— IPv4 负例 ——
		{"srflx 私网", Candidate{Type: TypeSrflx, IP: "10.0.0.5", Port: 1}, true},
		{"srflx 环回", Candidate{Type: TypeSrflx, IP: "127.0.0.1", Port: 1}, true},
		{"relay 私网 172.16/12", Candidate{Type: TypeRelay, IP: "172.16.0.9", Port: 1}, true},
		{"relay 组播", Candidate{Type: TypeRelay, IP: "224.0.0.1", Port: 1}, true},
		{"lan 环回", Candidate{Type: TypeLAN, IP: "127.0.0.1", Port: 1}, true},
		{"lan 链路本地 169.254", Candidate{Type: TypeLAN, IP: "169.254.3.4", Port: 1}, true},
		{"lan 未指定 0.0.0.0", Candidate{Type: TypeLAN, IP: "0.0.0.0", Port: 1}, true},
		{"type=ipv6 携 ipv4 字面值", Candidate{Type: TypeIPv6, IP: "1.2.3.4", Port: 1}, true},
	}
	// 行数守卫：AC-26 逐项 + 豁免/族不匹配用例不因重构被静默删除
	if len(tests) < 23 {
		t.Fatalf("用例数 = %d, want ≥ 23（AC-26 幽灵族 + 正例 + IPv4 负例）", len(tests))
	}
	for _, tc := range tests {
		kept, ghost := Filter([]Candidate{tc.cand})
		if tc.ghost {
			if ghost != 1 || len(kept) != 0 {
				t.Errorf("%s: ghost = %d kept = %d, want 剔除（ghost=1 kept=0）", tc.name, ghost, len(kept))
			}
			continue
		}
		if ghost != 0 || len(kept) != 1 || kept[0] != tc.cand {
			t.Errorf("%s: ghost = %d kept = %v, want 原样保留", tc.name, ghost, kept)
		}
	}
}

// TestFilterMixedBatch 混合批：剔除逐条不拒整批（Trickle 语义），kept 按上报序
// 原样保留，ghost 计数准确。
func TestFilterMixedBatch(t *testing.T) {
	batch := []Candidate{
		{Type: TypeLAN, IP: "fe80::1", Port: 1},                    // 幽灵：link-local
		{Type: TypeLAN, IP: "192.168.1.10", Port: 5000},            // 保留
		{Type: TypeIPv6, IP: "2001:0:1:2:3:4:5.6.7.8", Port: 1},    // 幽灵：teredo
		{Type: TypeIPv6, IP: "2606:4700::1111", Port: 443},         // 保留
		{Type: TypeSrflx, IP: "10.0.0.5", Port: 1},                 // 幽灵：私网 srflx
		{Type: TypeIPv6, IP: "2002:c000:201::1", Port: 1},          // 幽灵：6to4
		{Type: TypeLAN, IP: "fd00::7", Port: 1},                    // 幽灵：ULA
		{Type: TypeIPv6, IP: "2001:db8:1::5efe:10.0.0.5", Port: 1}, // 保留（ISATAP 豁免）
	}
	wantKept := []Candidate{
		{Type: TypeLAN, IP: "192.168.1.10", Port: 5000},
		{Type: TypeIPv6, IP: "2606:4700::1111", Port: 443},
		{Type: TypeIPv6, IP: "2001:db8:1::5efe:10.0.0.5", Port: 1},
	}
	kept, ghost := Filter(batch)
	if ghost != 5 {
		t.Errorf("ghost = %d, want 5", ghost)
	}
	if !reflect.DeepEqual(kept, wantKept) {
		t.Errorf("kept = %v, want %v（按上报序原样保留）", kept, wantKept)
	}
}

// TestFilterEmptyBatch 空批恒等：kept 空且非 nil、ghost=0（kept==0 不转发空批的
// handler 判定依赖 len 语义）。
func TestFilterEmptyBatch(t *testing.T) {
	kept, ghost := Filter(nil)
	if ghost != 0 || len(kept) != 0 || kept == nil {
		t.Errorf("Filter(nil) = %v, %d, want 空非 nil 切片与 0", kept, ghost)
	}
}
