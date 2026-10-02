// Package relay 承载 m2relay 会话数据面（U-M2-02）：本文件只含写侧爬坡令牌桶
// shaper（plan T4，先于会话中枢 T3 实施——T3 编译依赖 Shaper 类型）。
// shaper 只绑 /pair 会话腿，每腿一个实例；E4 路径永不整形（§3.6）。
package relay

import (
	"context"
	"math"
	"math/bits"
	"sync"
	"time"
)

// §3.6 出厂默认（G9 默认值出厂；env 解析与装配在 T5，字节域换算唯一出处在此）。
// litmus#4：KBPS=千比特——1000 kbps/s=125,000 B/s²，勿读成千字节。
const (
	DefaultR0Mbps       = 6    // M2RELAY_SHAPER_R0_MBPS：6Mbps=750,000 B/s
	DefaultRampKbpsPerS = 1000 // M2RELAY_SHAPER_RAMP_KBPS_PER_S：1000 千比特/秒²=125,000 B/s²
	DefaultBurstKB      = 4096 // M2RELAY_SHAPER_BURST_KB：4096KiB=4,194,304 B（§3.4 4MiB 同口径）
	DefaultMaxMbps      = 100  // M2RELAY_SHAPER_MAX_MBPS：100=出厂封顶（12.5MB/s，SEC-S5 成本上界）；0=显式不限
)

// maxWait 单次建议等待上界：速率单调不减、并发取水方随时出现，睡满长估计无益；
// 1s 节拍重取同时保证 Wait 对 ctx 取消的响应有界（用例⑦口径）。
const maxWait = time.Second

// Shaper 写侧爬坡令牌桶。字段全为字节域：R0 字节/秒、Ramp 字节/秒²、Burst 字节、
// Max 字节/秒（0=不限）。速率(t)=min(Max, R0+Ramp×t)。
// 手写实现（G2 禁新增依赖，不引 x/time）。零值不可用——水位与 t=0 锚点只能经
// NewShaper 建立（防「初始满桶」「锚点漂移」两类回归；t=0=腿进入 RELAYED 时刻，
// litmus#1：E2E 握手期间桶照常积攒，故构造即起算而非首次 Take 起算）。
type Shaper struct {
	R0    int64
	Ramp  int64
	Burst int64
	Max   int64

	mu     sync.Mutex
	start  time.Time // t=0 锚点
	last   time.Time // 上次注入时点（增量积分下界）
	tokens int64     // 当前水位（字节），初始=R0 首秒额度（非满桶，§3.6）
}

// NewShaper 构造 shaper：初始水位=min(R0,Burst)（R0 首秒额度、物理上不超桶容，
// 非满桶），t=0 锚于 now。负参数一律钳 0（env 校验归 T5，此处兜底并保证积分
// 运算全程非负——mulDiv 只接受非负入参）。
func NewShaper(r0, ramp, burst, maxBytes int64, now time.Time) *Shaper {
	r0 = max(r0, 0)
	ramp = max(ramp, 0)
	burst = max(burst, 0)
	return &Shaper{
		R0:    r0,
		Ramp:  ramp,
		Burst: burst,
		Max:   max(maxBytes, 0),

		start:  now,
		last:   now,
		tokens: min(r0, burst),
	}
}

// DefaultShaper 以 §3.6 出厂默认构造（换算出处见常量注释）。
func DefaultShaper(now time.Time) *Shaper {
	return NewShaper(
		DefaultR0Mbps*1_000_000/8,  // 750,000 B/s
		DefaultRampKbpsPerS*1000/8, // 125,000 B/s²
		DefaultBurstKB*1024,        // 4,194,304 B
		DefaultMaxMbps*1_000_000/8, // 12,500,000 B/s（100Mbps 封顶；0=显式不限）
		now,
	)
}

// Take 立即提取至多 n 字节，返回（实授字节数, 建议等待时长）。授足时 wait=0；
// 未足时 wait 为剩余量的等待估计——按当前速率线性外推，速率单调不减故该估计
// 只会偏晚不会偏早，醒来重取即可。并发安全（T3 写泵与 CREDIT 授予泵并发调用）。
func (s *Shaper) Take(n int64, now time.Time) (granted int64, wait time.Duration) {
	if n <= 0 {
		return 0, 0
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	s.refillLocked(now)
	granted = min(n, s.tokens)
	if granted > 0 {
		s.tokens -= granted
	}
	if granted >= n {
		return granted, 0
	}
	return granted, s.estimateWaitLocked(n-granted, now)
}

// Rate 时刻 now 的瞬时速率（字节/秒）。CREDIT 授予泵按对端腿 rate(t)×1s 授予，
// 刻意不耗桶 token（§3.4/R1-RA5——桶 token 只归写泵消费）；T3/T5 消费此方法，
// 速率公式不在此处之外复刻（防双真源漂移）。
func (s *Shaper) Rate(now time.Time) int64 {
	s.mu.Lock()
	defer s.mu.Unlock()
	return s.rateAtLocked(now.Sub(s.start))
}

// Wait 阻塞直至桶可一次授足 n 字节（授足即消费，返回 nil 后调用方恰可写 n 字节）；
// ctx 取消即返 ctx.Err()。n 应 ≤ Burst：水位封顶 Burst，n>Burst 永不满足。
// 并发等待者间不保证公平（部分预授即时归还、水量守恒；主消费方 T3 写泵走 Take 路径）。
func (s *Shaper) Wait(ctx context.Context, n int64) error {
	for n > 0 {
		granted, wait := s.Take(n, time.Now())
		if granted >= n {
			return nil
		}
		// 归还部分预授：否则其被白扣，反复「授予部分→扣减→丢弃」使 Wait 永不满足
		// （n=4MiB、速率 1MB/s 时每轮白扣整轮注入量，进度归零）
		if granted > 0 {
			s.giveBack(granted)
		}
		if wait <= 0 {
			wait = time.Millisecond
		}
		timer := time.NewTimer(wait)
		select {
		case <-ctx.Done():
			timer.Stop()
			return ctx.Err()
		case <-timer.C:
		}
	}
	return nil
}

// giveBack 归还部分预授（Wait 专用），封顶 Burst（溢出或回绕同判）。
func (s *Shaper) giveBack(n int64) {
	if n <= 0 {
		return
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	sum := s.tokens + n
	if sum > s.Burst || sum < s.tokens {
		sum = s.Burst
	}
	s.tokens = sum
}

// refillLocked 把 [s.last, now] 内按速率(t) 产生的令牌注入桶，封顶 Burst。
// 先推进 last 再判余量：满桶时段的积分结果直接丢弃，避免长停顿产生天文数字。
func (s *Shaper) refillLocked(now time.Time) {
	if !now.After(s.last) {
		return
	}
	t0, t1 := s.last.Sub(s.start), now.Sub(s.start)
	s.last = now
	room := s.Burst - s.tokens
	if room <= 0 {
		return
	}
	added := s.injected(t0, t1)
	if added > room {
		added = room // 桶容量封顶（§3.6：BURST 只限停顿后一次可补的量）
	}
	s.tokens += added
}

// estimateWaitLocked 剩余 need 字节的等待估计：当前速率线性外推，上界 1s
// （速率只增、并发取水随时出现，长睡无益且拖慢取消响应），下界 1ms（防空转）。
func (s *Shaper) estimateWaitLocked(need int64, now time.Time) time.Duration {
	wait := maxWait
	if r := s.rateAtLocked(now.Sub(s.start)); r > 0 {
		wait = time.Duration(mulDiv(need, int64(time.Second), r))
		if wait < time.Millisecond {
			wait = time.Millisecond
		}
	}
	return min(wait, maxWait)
}

// rateAtLocked 时刻 t（相对 start）的瞬时速率 min(Max, R0+Ramp×t)，字节/秒。
func (s *Shaper) rateAtLocked(t time.Duration) int64 {
	r := s.R0 + mulDiv(s.Ramp, int64(t), int64(time.Second))
	if s.Max > 0 && r > s.Max {
		r = s.Max
	}
	return r
}

// injected 速率(t)=min(Max, R0+Ramp×t) 在 [t0,t1]（ns，相对 start）上的精确积分。
// 线性段用闭式（线性函数梯形积分无截断误差），Max 触顶后为平台段——测试钉的
// 990,000/1_562,500 等逐字值依赖此精确性，禁改近似离散注入。
func (s *Shaper) injected(t0, t1 time.Duration) int64 {
	rateCap := int64(math.MaxInt64) // Max=0 表示不限
	if s.Max > 0 {
		rateCap = s.Max
	}
	// 触顶时刻 tc：R0+Ramp×tc=rateCap。cap≤R0 自 t=0 即平台；Ramp=0 永不触顶；
	// Max=0 时分子巨大被 mulDiv 饱和为 MaxInt64，等效不限。
	tc := int64(math.MaxInt64)
	switch {
	case rateCap <= s.R0:
		tc = 0
	case s.Ramp > 0:
		tc = mulDiv(rateCap-s.R0, int64(time.Second), s.Ramp)
	}
	switch {
	case int64(t1) <= tc:
		return s.linearIntegral(int64(t0), int64(t1))
	case int64(t0) >= tc:
		return mulDiv(rateCap, int64(t1)-int64(t0), int64(time.Second))
	default: // 跨 tc：线性段 + 平台段
		return s.linearIntegral(int64(t0), tc) +
			mulDiv(rateCap, int64(t1)-tc, int64(time.Second))
	}
}

// linearIntegral ∫_t0^t1 (R0+Ramp×t) dt（ns 域）= R0×Δ + Ramp×(t1²-t0²)/2。
// 后者恒等变形为 (slope(t0)+slope(t1))/2×Δ（线性函数梯形即精确），避免 t²
// 直接相乘在 ns² 量级溢出 int64。
func (s *Shaper) linearIntegral(t0, t1 int64) int64 {
	dt := t1 - t0
	if dt <= 0 {
		return 0
	}
	base := mulDiv(s.R0, dt, int64(time.Second))
	slope0 := mulDiv(s.Ramp, t0, int64(time.Second))
	slope1 := mulDiv(s.Ramp, t1, int64(time.Second))
	return base + mulDiv(slope0+slope1, dt, 2*int64(time.Second))
}

// mulDiv 计算 a×b/c（a,b≥0、c>0；全部调用点天然非负）。中间积走 128 位
// （bits.Mul64）防溢出；商超界时饱和为 MaxInt64——bits.Div64 在 hi≥c 时 panic，
// 饱和既防 panic 也契合桶封顶语义（超大量注入终被 room 截断）。
func mulDiv(a, b, c int64) int64 {
	if a <= 0 || b <= 0 || c <= 0 {
		return 0
	}
	hi, lo := bits.Mul64(uint64(a), uint64(b))
	if hi >= uint64(c) {
		return math.MaxInt64
	}
	q, _ := bits.Div64(hi, lo, uint64(c))
	if q > uint64(math.MaxInt64) {
		return math.MaxInt64
	}
	return int64(q)
}
