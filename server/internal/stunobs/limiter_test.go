package stunobs

// limiter 单测（U-M2-03 T4；plan §4 T4「限流桶容量 30 速率 10/s，fake clock：
// 同 IP 连发 31 → 第 31 drop」逐字口径 + per-IP 隔离 + 误配 fail-closed +
// 并发 -race）。时钟经构造参数注入（§3.5 now func——fake clock 注入点），
// 断言全部确定性、不依赖真实时间流逝。

import (
	"net"
	"sync"
	"testing"
	"time"
)

// stubClock 手动 Now/Advance 的假时钟（限流器只消费 now func）。
type stubClock struct {
	mu  sync.Mutex
	now time.Time
}

func newStubClock() *stubClock {
	return &stubClock{now: time.Date(2026, 9, 25, 12, 0, 0, 0, time.UTC)}
}

func (c *stubClock) Now() time.Time {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.now
}

func (c *stubClock) Advance(d time.Duration) {
	c.mu.Lock()
	c.now = c.now.Add(d)
	c.mu.Unlock()
}

// TestRateLimiterBurstThenRefill 容量 30 速率 10/s（§3.5 参数的 T4 用例逐字）：
// 满桶 30 枚、第 31 枚 drop；整秒回流恰 10 枚（第 11 枚拒）；半秒回流 5 枚
// （不足额不预支）；长停顿回流封顶 burst（不得超容量）。
func TestRateLimiterBurstThenRefill(t *testing.T) {
	c := newStubClock()
	l := NewRateLimiter(10, 30, c.Now)
	ip := net.IPv4(192, 168, 1, 10)
	for i := 0; i < 30; i++ {
		if !l.Allow(ip) {
			t.Fatalf("第 %d 枚 Allow=false，满桶 burst=30 应可消", i+1)
		}
	}
	if l.Allow(ip) {
		t.Fatal("第 31 枚 Allow=true，桶空应拒（同 IP 连发 31 → 第 31 drop）")
	}
	c.Advance(time.Second) // 回流 10 枚
	for i := 0; i < 10; i++ {
		if !l.Allow(ip) {
			t.Fatalf("整秒回流后第 %d 枚 Allow=false", i+1)
		}
	}
	if l.Allow(ip) {
		t.Fatal("整秒回流恰 10 枚后应拒")
	}
	c.Advance(500 * time.Millisecond) // 半秒回流 5 枚
	for i := 0; i < 5; i++ {
		if !l.Allow(ip) {
			t.Fatalf("半秒回流后第 %d 枚 Allow=false", i+1)
		}
	}
	if l.Allow(ip) {
		t.Fatal("半秒回流 5 枚后应拒（不足一枚不预支）")
	}
	c.Advance(10 * time.Second) // 长停顿：回流封顶 burst
	for i := 0; i < 30; i++ {
		if !l.Allow(ip) {
			t.Fatalf("封顶回流后第 %d 枚 Allow=false", i+1)
		}
	}
	if l.Allow(ip) {
		t.Fatal("封顶回流 30 枚后应拒（不得超 burst）")
	}
}

// TestRateLimiterPerIPIsolation 一 IP 耗尽不影响他 IP（per-源 IP 桶语义）。
func TestRateLimiterPerIPIsolation(t *testing.T) {
	c := newStubClock()
	l := NewRateLimiter(10, 30, c.Now)
	a, b := net.IPv4(10, 0, 0, 1), net.IPv4(10, 0, 0, 2)
	for i := 0; i < 30; i++ {
		l.Allow(a)
	}
	if l.Allow(a) {
		t.Fatal("IP A 桶空应拒")
	}
	for i := 0; i < 30; i++ {
		if !l.Allow(b) {
			t.Fatalf("IP B 第 %d 枚 Allow=false，应独立满桶", i+1)
		}
	}
	if l.Allow(b) {
		t.Fatal("IP B 桶空应拒")
	}
}

// TestRateLimiterFailClosedOnBadConfig rate/burst 负值钳 0：零容量零回流 =
// 恒拒（观测面误配宁可丢观测，不可开放放大器口子）。
func TestRateLimiterFailClosedOnBadConfig(t *testing.T) {
	c := newStubClock()
	l := NewRateLimiter(-5, -3, c.Now)
	ip := net.IPv4(10, 0, 0, 3)
	c.Advance(time.Hour)
	if l.Allow(ip) {
		t.Fatal("rate/burst 负值钳 0 后应恒拒")
	}
}

// TestRateLimiterNilNowRealClock now nil → time.Now（§3.5 同判例）：满桶语义
// 在真实时钟下成立；紧邻调用间回流不足一枚（rate=10/s，微秒级调用差）。
func TestRateLimiterNilNowRealClock(t *testing.T) {
	l := NewRateLimiter(10, 5, nil)
	ip := net.IPv4(10, 0, 0, 4)
	for i := 0; i < 5; i++ {
		if !l.Allow(ip) {
			t.Fatalf("nil now 兜底真实时钟：第 %d 枚应可消", i+1)
		}
	}
	if l.Allow(ip) {
		t.Fatal("第 6 枚应拒（紧邻调用间回流不足一枚）")
	}
}

// TestRateLimiterConcurrentNoRace 并发取水面（-race 守护；无 panic、无负水位
// 崩溃——竞态由 race detector 机械钉住）。
func TestRateLimiterConcurrentNoRace(t *testing.T) {
	c := newStubClock()
	l := NewRateLimiter(1000, 100, c.Now)
	var wg sync.WaitGroup
	for g := 0; g < 8; g++ {
		wg.Add(1)
		go func(g int) {
			defer wg.Done()
			ip := net.IPv4(10, 0, byte(g), 1)
			for i := 0; i < 200; i++ {
				l.Allow(ip)
			}
		}(g)
	}
	wg.Wait()
}
