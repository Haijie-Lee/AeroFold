// per-源 IP 令牌桶（U-M2-03 plan §3.5）：STUN 观测面的限流堤（§6 R6「UDP 面
// 滥用」处置之一）。手写不引 x/time（G2；httpapi inboundBucket / relay.Shaper
// 同判）。速率与时钟均经构造参数注入——fake clock 推进可确定性测回流（T3
// inboundBucket 判例 F6 同源）。

package stunobs

import (
	"net"
	"sync"
	"time"
)

// RateLimiter per-源 IP 令牌桶：容量 burst 满桶起、速率 rate/s 线性回流，超限
// 静默丢（计数在 Serve 分流面）。rate/burst 负值钳 0——零容量零回流 = 恒拒
// （fail-closed：观测面误配宁可丢观测，不可开放放大器口子）。桶按源 IP 惰性
// 建（§3.5 无淘汰条款，plan 范围内不做 LRU——源 IP 池规模可观测项，见上报）。
type RateLimiter struct {
	rate  int
	burst int
	now   func() time.Time

	mu      sync.Mutex
	buckets map[string]*ipBucket
}

// ipBucket 单 IP 水位：tokens 浮点承载线性回流；last 为上次回流锚点。
type ipBucket struct {
	tokens float64
	last   time.Time
}

// NewRateLimiter 构造 per-源 IP 令牌桶；now 供测试注 fake clock（nil →
// time.Now——relayoffer.Service.Now 同判例，§3.5「now nil→time.Now」逐字）。
func NewRateLimiter(rate, burst int, now func() time.Time) *RateLimiter {
	if now == nil {
		now = time.Now
	}
	if rate < 0 {
		rate = 0
	}
	if burst < 0 {
		burst = 0
	}
	return &RateLimiter{rate: rate, burst: burst, now: now, buckets: make(map[string]*ipBucket)}
}

// Allow 消一枚令牌；桶键 = ip.String()。条目首见即满桶（与 httpapi
// inboundBucket「构造即满桶」同口径——新源首包恒过，防「上线即被拒」）。
func (l *RateLimiter) Allow(ip net.IP) bool {
	key := ip.String()
	l.mu.Lock()
	defer l.mu.Unlock()
	now := l.now()
	b, ok := l.buckets[key]
	if !ok {
		b = &ipBucket{tokens: float64(l.burst), last: now}
		l.buckets[key] = b
	}
	if el := now.Sub(b.last); el > 0 {
		b.tokens += el.Seconds() * float64(l.rate)
		if max := float64(l.burst); b.tokens > max {
			b.tokens = max // 封顶容量（长停顿不累积超发）
		}
		b.last = now
	}
	if b.tokens < 1 {
		return false
	}
	b.tokens--
	return true
}
