package relay

import (
	"context"
	"errors"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

// t0 锚点取实时 Now：用例①-⑤只依赖相对偏移（积分随 Δt 平移不变）；用例⑦经 Wait
// 内部真实 time.Now() 补水——锚点若钉死未来固定时刻，挂钟一过该点 refill 即按真实
// 停顿封顶灌满桶，Wait(1MiB) 首轮 Take 即授足返回 nil（2026-09-24T12:00Z 实证：挂钟
// 跨锚点后该用例永久假红）。实时锚点下 50ms 补水≈50B ≪ 1MiB，⑦恢复确定性。
var t0 = time.Now()

// 用例①：t=0 全速 Take(4MiB) 不得放行满桶（R0-F1 + R1-RA18 口径）——初始水位
// =R0 首秒额度 750,000（非满桶），首秒累计逐字上界 1_600_000（≈750,000+812,500≈1.56MB）。
func TestShaperFirstSecondBurstBound(t *testing.T) {
	s := DefaultShaper(t0)
	g1, w := s.Take(4<<20, t0)
	if g1 != 750_000 {
		t.Fatalf("t=0 授予 %d，应为初始水位 750_000（放行满桶 4MiB 即 R0-F1 回归）", g1)
	}
	if w <= 0 {
		t.Fatalf("t=0 部分授予后 wait=%v，应给出正等待估计", w)
	}
	g2, _ := s.Take(4<<20, t0.Add(time.Second))
	if total := g1 + g2; total > 1_600_000 {
		t.Fatalf("首秒累计授予 %d 超逐字上界 1_600_000（R1-RA18：初始 750,000+首秒注入 812,500）", total)
	}
	if total := g1 + g2; total != 1_562_500 {
		t.Fatalf("首秒累计授予 %d，积分精确值应为 1_562_500（=750,000+∫₀¹(750,000+125,000t)dt）", total)
	}
}

// 用例②：累计到 t=1.2s ≤1_740_000（=750,000+∫₀^1.2(750,000+125,000t)dt=750,000+990,000，
// plan T4 逐字钉 R2-RB15；litmus#4：Ramp=1000kbps/s=125,000B/s²，勿读成千字节）。
func TestShaperRampCumulativeAt1200ms(t *testing.T) {
	s := DefaultShaper(t0)
	var total int64
	for _, at := range []time.Duration{0, time.Second, 1200 * time.Millisecond} {
		g, _ := s.Take(4<<20, t0.Add(at))
		total += g
	}
	if total > 1_740_000 {
		t.Fatalf("t=1.2s 累计授予 %d 超逐字上界 1_740_000", total)
	}
	if total != 1_740_000 {
		t.Fatalf("t=1.2s 累计授予 %d，积分精确值应为 1_740_000（整数运算无舍入）", total)
	}
}

// 用例③：速率单调不减（R2-RC10）——出厂 Max 触顶需 94s（(12.5M-750k)/125k），用例窗 ≤5s
// 全程线性，逐秒排空取样，相邻窗口注入量 ∫_{k-1}^k(750,000+125,000t)dt 必须不减。
func TestShaperRateMonotonicNonDecreasing(t *testing.T) {
	s := DefaultShaper(t0)
	s.Take(1<<30, t0) // 排空初始水位，从第 1 秒起纯看注入
	prev := int64(-1)
	for k := int64(1); k <= 5; k++ {
		g, _ := s.Take(1<<30, t0.Add(time.Duration(k)*time.Second))
		if g < prev {
			t.Fatalf("窗口授予回落：k=%d g=%d < prev=%d（速率单调不减被破）", k, g, prev)
		}
		prev = g
	}
	if prev != 1_312_500 { // 第 5 秒窗口 ∫₄⁵=750,000+125,000×4.5，确认确在爬坡而非持平
		t.Fatalf("末窗口授予 %d，爬坡积分精确值应为 1_312_500", prev)
	}
}

// 用例④：Max clamp——Max=1,500,000B/s 时触顶时刻 tc=(1.5M-750k)/125k=6s：
// 前 6 秒线性爬坡，第 7 秒起平台段每秒恒 1,500,000；每秒授予恒 ≤ Max。
func TestShaperMaxClamp(t *testing.T) {
	const maxBps = 1_500_000
	s := NewShaper(750_000, 125_000, 4<<20, maxBps, t0)
	s.Take(1<<30, t0) // 排空初始水位
	tests := []struct {
		sec  int64
		want int64
	}{
		{1, 812_500}, {2, 937_500}, {3, 1_062_500}, {4, 1_187_500},
		{5, 1_312_500}, {6, 1_437_500}, {7, 1_500_000}, {8, 1_500_000},
	}
	for _, tt := range tests {
		g, _ := s.Take(1<<30, t0.Add(time.Duration(tt.sec)*time.Second))
		if g > maxBps {
			t.Errorf("sec=%d 授予 %d 超 Max=%d（clamp 失效）", tt.sec, g, maxBps)
		}
		if g != tt.want {
			t.Errorf("sec=%d 授予 %d，积分精确值应为 %d", tt.sec, g, tt.want)
		}
	}
}

// 用例⑤：停顿 10s 后单次 Take ≤ BURST（§3.6：BURST 只限停顿后一次可补的量）——
// ∫₀¹⁰=13,750,000 远超桶容，须精确封顶 4,194,304（=4096KiB）。
func TestShaperIdleRefillCappedAtBurst(t *testing.T) {
	s := DefaultShaper(t0)
	s.Take(1<<30, t0)
	g, _ := s.Take(1<<30, t0.Add(10*time.Second))
	if g > 4_194_304 {
		t.Fatalf("停顿 10s 单次授予 %d 超 BURST 4_194_304", g)
	}
	if g != 4_194_304 {
		t.Fatalf("停顿 10s 单次授予 %d，应精确封顶 BURST 4_194_304", g)
	}
}

// 用例⑥：并发 Take（多 goroutine）——`-race` 下无数据竞争，且总授予守恒：
// 不超 初始水位(=min(R0,BURST))+∫₀^T（此处 Ramp=0 → 65,536+200,000×T）。
func TestShaperConcurrentTakeRace(t *testing.T) {
	const (
		r0Bps  = 200_000
		burstB = 64 << 10
	)
	s := NewShaper(r0Bps, 0, burstB, 0, t0)
	var (
		wg    sync.WaitGroup
		sum   atomic.Int64
		maxNS atomic.Int64
		start = time.Now()
	)
	for range 16 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for range 64 {
				grant, wait := s.Take(4096, time.Now())
				if grant < 0 || grant > 4096 {
					t.Errorf("单次授予越界：grant=%d n=4096", grant)
					return
				}
				if wait < 0 {
					t.Errorf("wait 为负：%v", wait)
					return
				}
				sum.Add(grant)
				// maxNS ≥ 每次 Take 的 now：各 goroutine 在自身 Take 之后采样，
				// 守恒上界（初始+∫₀^maxNS）因此对全部授予严格成立
				for {
					old := maxNS.Load()
					ns := time.Since(start).Nanoseconds()
					if ns <= old || maxNS.CompareAndSwap(old, ns) {
						break
					}
				}
			}
		}()
	}
	wg.Wait()
	elapsed := float64(maxNS.Load()) / 1e9
	bound := int64(burstB) + int64(float64(r0Bps)*elapsed) // min(R0,BURST)=65,536 + 200,000×T
	if got := sum.Load(); got > bound {
		t.Fatalf("水量守恒破约：总授予 %d > 初始+注入上界 %d（T=%.3fs）", got, bound, elapsed)
	}
}

// 用例⑦：Wait(ctx) 取消即返且取消后返回有界（≤2s 硬门槛）；取消后水位守恒
// （部分预授已归还而非白扣——giveBack 路径回归）。
func TestShaperWaitCancelReturns(t *testing.T) {
	const r0Bps = 1_000
	s := NewShaper(r0Bps, 0, 4<<20, 0, t0)
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	done := make(chan error, 1)
	go func() { done <- s.Wait(ctx, 1<<20) }() // 1MiB ≫ 1KB/s，取消前必不满足
	time.Sleep(50 * time.Millisecond)
	cancel()
	select {
	case err := <-done:
		if !errors.Is(err, context.Canceled) {
			t.Fatalf("取消后 Wait 返回 %v，应为 context.Canceled", err)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("取消后 Wait 未有界返回（>2s）")
	}
	// 守恒：等待期间零消费，取消时可取水位应 ≥ 初始（部分预授归还，积分照常）
	if g, _ := s.Take(1<<30, time.Now()); g < r0Bps {
		t.Fatalf("取消后可取 %d < 初始水位 %d：部分预授未归还", g, r0Bps)
	}
}

// 用例⑧（出厂默认守卫）：§3.6 默认值字节域换算唯一出处（G9/litmus#4）——
// 6Mbps=750,000B/s、1000kbps/s=125,000B/s²（千比特勿读千字节）、4096KB=4,194,304B、
// Max=100Mbps=12,500,000B/s（SEC-S5 成本上界；断言域=字节，DefaultShaper 已换算 Mbps→Bps）。
func TestShaperDefaultConfigUnitContract(t *testing.T) {
	s := DefaultShaper(t0)
	switch {
	case s.R0 != 750_000:
		t.Fatalf("R0=%d，应为 750_000（6Mbps÷8）", s.R0)
	case s.Ramp != 125_000:
		t.Fatalf("Ramp=%d，应为 125_000（1000kbps/s÷8，litmus#4）", s.Ramp)
	case s.Burst != 4_194_304:
		t.Fatalf("Burst=%d，应为 4_194_304（4096KiB，§3.4 4MiB 同口径）", s.Burst)
	case s.Max != 12_500_000:
		t.Fatalf("Max=%d，应为 12_500_000（100Mbps÷8，SEC-S5 成本上界）", s.Max)
	}
}
