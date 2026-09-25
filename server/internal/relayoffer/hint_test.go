package relayoffer

import (
	"math"
	"testing"
)

// testHintWindowS 固定 30 天月窗秒数（2592000，矩阵 R1-B12 钉死值）。测试侧
// 独立字面而非引用生产常量——期望值推导与实现解耦，实现若漂移窗长测试即红。
const testHintWindowS = 2592000

// 余量锚值（字节）：按派生公式 Mbps = pairLeft/2592000*8/1e6 整除下取整逆推——
// 1 Mbps ↔ 2592000s*125000*8 = 1e6 b/s（月余量 324 GB）；
// 100 Mbps ↔ 2592000s*12500000*8 = 1e8 b/s（月余量 32.4 TB）。
var (
	testHintLeft1Mbps   = int64(testHintWindowS) * 125000
	testHintLeft100Mbps = int64(testHintWindowS) * 12500000
)

// TestRateHintDefaultOffAlwaysZero ①默认关恒 0：MaxMbps<=0（零值 HintConfig=
// env 未配形态、显式 0、负值）→ 恒 0——与金样 rate_hint:0 自洽的默认面（关态
// 下任意余量含 MaxInt64 都不产生建议）。
func TestRateHintDefaultOffAlwaysZero(t *testing.T) {
	tests := []struct {
		name     string
		pairLeft int64
		cfg      HintConfig
	}{
		{"零值 HintConfig（env 未配形态）+MaxInt64 余量", math.MaxInt64, HintConfig{}},
		{"显式 MaxMbps=0+MaxInt64 余量", math.MaxInt64, HintConfig{MaxMbps: 0}},
		{"负 MaxMbps+MaxInt64 余量", math.MaxInt64, HintConfig{MaxMbps: -7}},
		{"关+1Mbps 恰足余量", testHintLeft1Mbps, HintConfig{}},
	}
	for _, tt := range tests {
		if got := RateHint(tt.pairLeft, false, tt.cfg); got != 0 {
			t.Errorf("%s: RateHint(%d, false, %+v) = %d, want 0（默认关恒 0）",
				tt.name, tt.pairLeft, tt.cfg, got)
		}
	}
}

// TestRateHintUnlimitedAlwaysZero ②unlimited 恒 0：任一 unlimited（配额关/
// nil 账面的放行形态）→ 不派生建议——off 语义与「RateHint 保持 0」同源，
// MaxInt64 余量不参与派生。
func TestRateHintUnlimitedAlwaysZero(t *testing.T) {
	tests := []struct {
		name     string
		pairLeft int64
		maxMbps  int
	}{
		{"MaxInt64 余量+MaxMbps 1000", math.MaxInt64, 1000},
		{"1Mbps 恰足余量+MaxMbps 1000", testHintLeft1Mbps, 1000},
	}
	for _, tt := range tests {
		if got := RateHint(tt.pairLeft, true, HintConfig{MaxMbps: tt.maxMbps}); got != 0 {
			t.Errorf("%s: RateHint(%d, true, MaxMbps=%d) = %d, want 0（unlimited 恒 0）",
				tt.name, tt.pairLeft, tt.maxMbps, got)
		}
	}
}

// TestRateHintDerivedFloor ③余量派生下取整：整除链 pairLeft/2592000*8/1e6
// 每步向下取整——恰值锚、-1 字节边界（100Mbps→99）、1Mbps 门限（恰足给值/
// 差 1 字节归 0）、亚 1Mbps 域归 0。
func TestRateHintDerivedFloor(t *testing.T) {
	tests := []struct {
		name     string
		pairLeft int64
		want     int
	}{
		{"恰 100Mbps 月余量 → 100", testHintLeft100Mbps, 100},
		{"100Mbps 余量差 1 字节 → 下取整 99", testHintLeft100Mbps - 1, 99},
		{"1Mbps 门限恰足 → 1", testHintLeft1Mbps, 1},
		{"1Mbps 门限差 1 字节 → 0（够 1Mbps 才给值）", testHintLeft1Mbps - 1, 0},
		{"亚 1Mbps 域（0.5Mbps 月余量）→ 0", int64(testHintWindowS) * 62500, 0},
	}
	for _, tt := range tests {
		if got := RateHint(tt.pairLeft, false, HintConfig{MaxMbps: 1000}); got != tt.want {
			t.Errorf("%s: RateHint(%d, false, MaxMbps=1000) = %d, want %d",
				tt.name, tt.pairLeft, got, tt.want)
		}
	}
}

// TestRateHintClampBounds ④clamp 边界 1 与 1000：MaxMbps 先封顶、绝对上界
// 1000 后封顶；下界 1 是「够 1Mbps」分支的隐式保证——0 不被 clamp 强抬成 1
// （0=无建议语义优先于 clamp 下界，负向断言对称钉死）。
func TestRateHintClampBounds(t *testing.T) {
	tests := []struct {
		name     string
		pairLeft int64
		maxMbps  int
		want     int
	}{
		{"MaxMbps=1 封底：derived 100 → 1", testHintLeft100Mbps, 1, 1},
		{"下界不强抬：derived 0 + MaxMbps 1000 → 0 非 1", int64(testHintWindowS) * 62500, 1000, 0},
		{"MaxMbps=3 封顶：derived 100 → 3", testHintLeft100Mbps, 3, 3},
		{"绝对上界 1000：derived 10000 + MaxMbps 5000 → 1000", int64(testHintWindowS) * 1250000000, 5000, 1000},
	}
	for _, tt := range tests {
		if got := RateHint(tt.pairLeft, false, HintConfig{MaxMbps: tt.maxMbps}); got != tt.want {
			t.Errorf("%s: RateHint(%d, false, MaxMbps=%d) = %d, want %d",
				tt.name, tt.pairLeft, tt.maxMbps, got, tt.want)
		}
	}
}

// TestRateHintFixedWindowConservative ⑤固定 2592000 窗长保守向（R1-B12）：
// 同余量下短月（28 天=2419200s）真实派生更高——固定窗长高估除数→低估 Mbps。
// 28 天参照值独立算术推导（不经生产函数）：
//
//	testHintLeft100Mbps → (32.4e12/2419200 取整 13392857)*8/1e6 = 107；
//	2419200*125000（恰 1Mbps@28 天）→ 固定窗只派生 0 < 28 天窗 1。
func TestRateHintFixedWindowConservative(t *testing.T) {
	tests := []struct {
		name           string
		pairLeft       int64
		wantFixed      int
		wantShortMonth int
	}{
		{"100Mbps@30 天余量：固定窗 100 < 28 天窗 107", testHintLeft100Mbps, 100, 107},
		{"1Mbps@28 天余量：固定窗压到 0 < 28 天窗 1", int64(2419200) * 125000, 0, 1},
	}
	for _, tt := range tests {
		got := RateHint(tt.pairLeft, false, HintConfig{MaxMbps: 1000})
		if got != tt.wantFixed {
			t.Errorf("%s: RateHint = %d, want 固定窗 %d", tt.name, got, tt.wantFixed)
		}
		if got >= tt.wantShortMonth {
			t.Errorf("%s: 固定窗派生 %d 未低于 28 天窗参照 %d（保守向失守）",
				tt.name, got, tt.wantShortMonth)
		}
	}
}
