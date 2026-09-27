package httpapi

// candidates/path 纯校验函数单测（U-M1-04 Task 3 ①③，TDD 先红后绿）：Q10 shape
// 级校验表驱动（过滤级——幽灵族与 ipv4 私网规则——归 candidates 包 net_test，两级
// 分离各测各面）；path_type/selected_reason 枚举闭集；MaxResumeBitmapRanges 数值
// 哨兵（R-CONTRACT-4 同纪律：断言即文档）。纯内存无 DB（无 tag 单测）。

import (
	"math"
	"testing"
)

// TestValidateCandidateShape Q10 shape 级：type ∈ 四值闭集、ip netip 可解析、
// port 1-65535、priority 非负且 ≤ uint32 上限（int64 承载面内负值/溢出均非法——
// 负 priority 须落 shape 400 而非 decode 失败，R-I3 成对断言的可观测前提）。
// IPv4-mapped 形态可解析故 shape 通过（后续 Filter 按 IPv6 判定剔除——两级分离）。
func TestValidateCandidateShape(t *testing.T) {
	valid := []candidateInput{
		{Type: "lan", IP: "192.168.1.10", Port: 1, Priority: 0},
		{Type: "ipv4_srflx", IP: "8.8.8.8", Port: 65535, Priority: 100},
		{Type: "ipv6", IP: "2606:4700::1111", Port: 5000, Priority: int64(math.MaxUint32)},
		{Type: "relay", IP: "::ffff:8.8.8.8", Port: 443, Priority: 7},
	}
	if !validateCandidateShape(valid) {
		t.Fatalf("全合法批 = false, want true")
	}
	for _, tc := range []struct {
		name  string
		batch []candidateInput
	}{
		{"bad type", []candidateInput{{Type: "banana", IP: "8.8.8.8", Port: 1, Priority: 1}}},
		{"empty type", []candidateInput{{Type: "", IP: "8.8.8.8", Port: 1, Priority: 1}}},
		{"unparseable ip", []candidateInput{{Type: "lan", IP: "192.168.0/24", Port: 1, Priority: 1}}},
		{"empty ip", []candidateInput{{Type: "lan", IP: "", Port: 1, Priority: 1}}},
		{"port zero", []candidateInput{{Type: "lan", IP: "10.0.0.1", Port: 0, Priority: 1}}},
		{"port overflow", []candidateInput{{Type: "lan", IP: "10.0.0.1", Port: 65536, Priority: 1}}},
		{"negative priority", []candidateInput{{Type: "lan", IP: "10.0.0.1", Port: 1, Priority: -1}}},
		{"priority overflow uint32", []candidateInput{{Type: "lan", IP: "10.0.0.1", Port: 1, Priority: int64(math.MaxUint32) + 1}}},
		{"one bad poisons batch", []candidateInput{
			{Type: "lan", IP: "10.0.0.1", Port: 1, Priority: 1},
			{Type: "lan", IP: "10.0.0.2", Port: 70000, Priority: 1},
		}},
	} {
		if validateCandidateShape(tc.batch) {
			t.Errorf("%s: shape = true, want false（任一非法整批拒）", tc.name)
		}
	}
}

// TestPathEnumClosures path_type/selected_reason 枚举闭集（§4 端点表逐字；
// :1901 五值 + A5：SRS :2025 旧词 udp_punch 不收——按已建迁移取 ipv4_punch）。
func TestPathEnumClosures(t *testing.T) {
	for _, pt := range []string{"lan", "ipv4_punch", "tcp_punch", "ipv6", "relay"} {
		if !pathTypes[pt] {
			t.Errorf("pathTypes[%q] = false, want true", pt)
		}
	}
	if len(pathTypes) != 5 {
		t.Fatalf("pathTypes = %d 值, want 5", len(pathTypes))
	}
	if pathTypes["udp_punch"] || pathTypes[""] {
		t.Error("pathTypes 收录了闭集外值（udp_punch/空串）")
	}
	for _, pr := range []string{"fastest", "relay_faster_than_direct", "strict_direct", "health_prior", "only_available"} {
		if !pathReasons[pr] {
			t.Errorf("pathReasons[%q] = false, want true", pr)
		}
	}
	if len(pathReasons) != 5 {
		t.Fatalf("pathReasons = %d 值, want 5", len(pathReasons))
	}
	if pathReasons[""] {
		t.Error("pathReasons 收录空串（可选字段以 nil 表缺失，非空串）")
	}
}

// TestMaxResumeBitmapRangesSentinel 数值哨兵（§5 唯一出处；REVISION A3 防炸上界）。
func TestMaxResumeBitmapRangesSentinel(t *testing.T) {
	if MaxResumeBitmapRanges != 4096 {
		t.Errorf("MaxResumeBitmapRanges = %d, want 4096", MaxResumeBitmapRanges)
	}
}

// TestMaxMeasuredMbpsSentinel 数值哨兵（KI-015 关闭，U-C-01 T4）：恰 100000.0
// （NUMERIC(8,2) 撞列值 ≥10^6 的 1/10 安全边，远超真实链路量级）。
func TestMaxMeasuredMbpsSentinel(t *testing.T) {
	if maxMeasuredMbps != 100000.0 {
		t.Errorf("maxMeasuredMbps = %v, want 100000.0", maxMeasuredMbps)
	}
}
