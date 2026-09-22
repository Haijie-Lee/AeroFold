package ws

// Hub/Outbound/Clock 单元测试（Task 3，无 tag）。
// 纪律：零 sleep——阻塞操作一律 context deadline + channel 同步（R-CONTRACT-5）；
// fakeClock 手动 Advance 驱动时间语义，不真等任何定时窗口。

import (
	"context"
	"encoding/json"
	"runtime"
	"sync"
	"testing"
	"time"
)

// fakeClock 测试时钟：Advance 同步触发到期定时器（在调用方 goroutine 上按到期时刻
// 升序逐个执行，回调内新注册的定时器同轮继续判定）——与真实时钟的「各自 goroutine
// 异步触发」不同，同步触发换取测试断言的确定性时序。
type fakeClock struct {
	mu     sync.Mutex
	now    time.Time
	timers []*fakeTimer
}

type fakeTimer struct {
	c   *fakeClock
	at  time.Time
	f   func()
	off bool // 已 Stop 或已触发（触发前先摘除，off 仅记录显式 Stop 后的状态）
}

func newFakeClock(start time.Time) *fakeClock { return &fakeClock{now: start} }

func (c *fakeClock) Now() time.Time {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.now
}

func (c *fakeClock) AfterFunc(d time.Duration, f func()) Stopper {
	c.mu.Lock()
	defer c.mu.Unlock()
	t := &fakeTimer{c: c, at: c.now.Add(d), f: f}
	c.timers = append(c.timers, t)
	return t
}

func (t *fakeTimer) Stop() {
	t.c.mu.Lock()
	defer t.c.mu.Unlock()
	t.off = true
	for i, x := range t.c.timers {
		if x == t {
			t.c.timers = append(t.c.timers[:i], t.c.timers[i+1:]...)
			return
		}
	}
}

// Advance 推进时钟并同步触发全部到期定时器（升序）；回调内重挂的定时器参与同一轮判定。
func (c *fakeClock) Advance(d time.Duration) {
	c.mu.Lock()
	c.now = c.now.Add(d)
	for {
		var due *fakeTimer
		for _, t := range c.timers {
			if !t.at.After(c.now) && (due == nil || t.at.Before(due.at)) {
				due = t
			}
		}
		if due == nil {
			break
		}
		// 先摘除再触发：回调内 AfterFunc 重挂不得与被触发的同一实例混淆
		due.off = true
		for i, x := range c.timers {
			if x == due {
				c.timers = append(c.timers[:i], c.timers[i+1:]...)
				break
			}
		}
		c.mu.Unlock()
		due.f()
		c.mu.Lock()
	}
	c.mu.Unlock()
}

// baseTime 定为整秒：与集成测试侧 PG timestamptz 微秒精度对齐，时间相等断言免截断换算。
var baseTime = time.Date(2026, 9, 22, 0, 0, 0, 0, time.UTC)

// newOutboundForTest 为注册表类用例构造不携带连接的 Outbound（不调用 Send，零写入）。
func newOutboundForTest() *Outbound { return NewOutbound(nil, newFakeClock(baseTime)) }

func TestOutboundSendEnvelopeShape(t *testing.T) {
	got := make(chan []byte, 8)
	ts := serveWS(t, func(c *Conn) {
		out := NewOutbound(c, newFakeClock(baseTime))
		if err := out.Send("device.presence", map[string]any{"device_id": "dev_t", "online": true}); err != nil {
			t.Errorf("Send#1: %v", err)
			return
		}
		if err := out.Send("device.presence", map[string]any{"device_id": "dev_t", "online": false}); err != nil {
			t.Errorf("Send#2: %v", err)
			return
		}
		if out.Seq() != 2 {
			t.Errorf("Seq = %d, want 2", out.Seq())
		}
		ctx, cancel := context.WithTimeout(context.Background(), testTimeout)
		defer cancel()
		for {
			if _, _, err := c.ReadMessage(ctx); err != nil {
				return
			}
		}
	})
	c := dialWS(t, ts, nil)

	for i := 1; i <= 2; i++ {
		_, raw, err := c.ReadMessage(ctx5(t))
		if err != nil {
			t.Fatalf("client ReadMessage #%d: %v", i, err)
		}
		got <- raw
		var env Envelope
		if err := json.Unmarshal(<-got, &env); err != nil {
			t.Fatalf("envelope not JSON: %v", err)
		}
		if env.Type != "device.presence" {
			t.Errorf("envelope #%d type = %q", i, env.Type)
		}
		if env.Seq != uint64(i) {
			t.Errorf("envelope #%d seq = %d, want %d（seq 自 1 起）", i, env.Seq, i)
		}
		if !env.TS.Equal(baseTime) {
			t.Errorf("envelope #%d ts = %v, want %v（clock.Now().UTC()）", i, env.TS, baseTime)
		}
	}
}

func TestOutboundReplayResendsAfterLastSeq(t *testing.T) {
	ts := serveWS(t, func(c *Conn) {
		out := NewOutbound(c, newFakeClock(baseTime))
		for i := 0; i < 3; i++ {
			if err := out.Send("device.presence", map[string]any{"n": i}); err != nil {
				t.Errorf("Send #%d: %v", i, err)
				return
			}
		}
		// last_seq=1 → 仅补发 seq 2、3（缓冲内 seq > lastSeq 的条目按序）
		if err := out.Replay(1); err != nil {
			t.Errorf("Replay: %v", err)
		}
		ctx, cancel := context.WithTimeout(context.Background(), testTimeout)
		defer cancel()
		for {
			if _, _, err := c.ReadMessage(ctx); err != nil {
				return
			}
		}
	})
	c := dialWS(t, ts, nil)

	wantSeq := []uint64{1, 2, 3, 2, 3}
	for i, w := range wantSeq {
		_, raw, err := c.ReadMessage(ctx5(t))
		if err != nil {
			t.Fatalf("ReadMessage #%d: %v", i, err)
		}
		var env Envelope
		if err := json.Unmarshal(raw, &env); err != nil {
			t.Fatalf("envelope #%d not JSON: %v", i, err)
		}
		if env.Seq != w {
			t.Fatalf("frame #%d seq = %d, want %d", i, env.Seq, w)
		}
	}
}

func TestOutboundRingKeepsLastOutboundBuffer(t *testing.T) {
	ts := serveWS(t, func(c *Conn) {
		out := NewOutbound(c, newFakeClock(baseTime))
		// 发 OutboundBuffer+2 条：环形缓冲只保留最后 OutboundBuffer 条（seq 3..502）
		for i := 0; i < OutboundBuffer+2; i++ {
			if err := out.Send("device.presence", map[string]any{"n": i}); err != nil {
				t.Fatalf("Send #%d: %v", i, err)
			}
		}
		if err := out.Replay(0); err != nil {
			t.Fatalf("Replay(0): %v", err)
		}
		ctx, cancel := context.WithTimeout(context.Background(), testTimeout)
		defer cancel()
		for {
			if _, _, err := c.ReadMessage(ctx); err != nil {
				return
			}
		}
	})
	c := dialWS(t, ts, nil)

	total := OutboundBuffer + 2 + OutboundBuffer
	for i := 0; i < total; i++ {
		_, raw, err := c.ReadMessage(ctx5(t))
		if err != nil {
			t.Fatalf("ReadMessage #%d/%d: %v", i, total, err)
		}
		var env Envelope
		if err := json.Unmarshal(raw, &env); err != nil {
			t.Fatalf("envelope #%d not JSON: %v", i, err)
		}
		// Replay 段首帧：最旧的 seq 1、2 已被挤出环形缓冲，补发自 seq 3 起
		if i == OutboundBuffer+2 && env.Seq != 3 {
			t.Fatalf("first replayed seq = %d, want 3", env.Seq)
		}
		if i == total-1 && env.Seq != uint64(OutboundBuffer+2) {
			t.Fatalf("last replayed seq = %d, want %d", env.Seq, OutboundBuffer+2)
		}
	}
}

func TestHubAddRemoveOnlineStats(t *testing.T) {
	h := NewHub()
	if h.Online("dev_a") {
		t.Fatal("empty hub reports Online")
	}
	a1, a2, a3, b := newOutboundForTest(), newOutboundForTest(), newOutboundForTest(), newOutboundForTest()
	h.Add("dev_a", a1)
	h.Add("dev_a", a2)
	h.Add("dev_b", b)
	if !h.Online("dev_a") || !h.Online("dev_b") {
		t.Fatal("added devices must be Online")
	}
	if c, s := h.Stats(); c != 3 || s != 0 {
		t.Fatalf("Stats = (%d,%d), want (3,0)", c, s)
	}

	h.Remove("dev_a", a1)
	if c, _ := h.Stats(); c != 2 {
		t.Fatalf("after one remove Stats conns = %d, want 2（多连接同设备：余连接保留）", c)
	}
	h.Remove("dev_a", a2)
	if h.Online("dev_a") {
		t.Fatal("dev_a must be offline after last outbound removed")
	}
	// 该设备作为 watcher 的订阅随最后一条连接移除（防泄漏）
	h.Subscribe("dev_a", "dev_t")
	if _, s := h.Stats(); s != 1 {
		t.Fatalf("subs = %d, want 1", s)
	}
	h.Remove("dev_b", b) // dev_b 非 watcher：不影响订阅
	if _, s := h.Stats(); s != 1 {
		t.Fatalf("subs after unrelated remove = %d, want 1", s)
	}
	h.Add("dev_a", a3)
	h.Remove("dev_a", a3) // white-box：最后一次移除必须连带清理 dev_a 作为 watcher 的订阅
	if _, s := h.Stats(); s != 0 {
		t.Fatalf("dev_a subs must clear with its last conn, got %d", s)
	}
}

func TestHubNotifyPresenceDeliversToSubscribersOnly(t *testing.T) {
	frames := make(chan []byte, 8)
	ts := serveWS(t, func(c *Conn) {
		ctx, cancel := context.WithTimeout(context.Background(), testTimeout)
		defer cancel()
		for {
			_, p, err := c.ReadMessage(ctx)
			if err != nil {
				return
			}
			frames <- p
		}
	})
	sub := dialWS(t, ts, nil)

	h := NewHub()
	h.Add("watcher", NewOutbound(sub, newFakeClock(baseTime)))
	h.Subscribe("watcher", "target")
	h.Subscribe("watcher", "other-target")
	h.Subscribe("bystander", "target") // 未连接的 watcher：投递计数不含

	if n := h.NotifyPresence("target", false, baseTime); n != 1 {
		t.Fatalf("NotifyPresence delivered = %d, want 1", n)
	}
	if n := h.NotifyPresence("unknown-target", true, baseTime); n != 0 {
		t.Fatalf("NotifyPresence to unknown target = %d, want 0", n)
	}

	// 服务端写返回 ≠ 测试侧已读到：自旋等待帧经真实 socket 落入 channel（零 sleep）
	var raw []byte
	spinUntil(t, func() bool {
		select {
		case raw = <-frames:
			return true
		default:
			return false
		}
	})
	var env Envelope
	if err := json.Unmarshal(raw, &env); err != nil {
		t.Fatalf("envelope not JSON: %v", err)
	}
	if env.Type != "device.presence" {
		t.Fatalf("type = %q, want device.presence", env.Type)
	}
	var p struct {
		DeviceID   string    `json:"device_id"`
		Online     bool      `json:"online"`
		LastSeenAt time.Time `json:"last_seen_at"`
	}
	if err := json.Unmarshal(env.Payload, &p); err != nil {
		t.Fatalf("payload not JSON: %v", err)
	}
	if p.DeviceID != "target" || p.Online || !p.LastSeenAt.Equal(baseTime) {
		t.Fatalf("payload = %+v, want {target false %v}", p, baseTime)
	}
	if n := h.Send("watcher", "device.presence", map[string]any{"k": 1}); n != 1 {
		t.Fatalf("Hub.Send = %d, want 1", n)
	}
	spinUntil(t, func() bool {
		select {
		case <-frames:
			return true
		default:
			return false
		}
	})
}

// spinUntil 以 Gosched 自旋等待条件成立（零 sleep）：等待对象是「测试侧异步读/
// 服务端异步写的可观察副作用到达」，非定时器到期（后者由 fakeClock 推进）；
// 10s 墙钟上限兜底防死等。
func spinUntil(t *testing.T, cond func() bool) {
	t.Helper()
	deadline := time.Now().Add(10 * time.Second)
	for !cond() {
		if time.Now().After(deadline) {
			t.Fatal("spinUntil: condition not met within 10s")
		}
		runtime.Gosched()
	}
}

func TestRealClockAfterFuncFiresAndStops(t *testing.T) {
	clk := NewRealClock()
	fired := make(chan struct{}, 1)
	stop := clk.AfterFunc(5*time.Millisecond, func() { fired <- struct{}{} })
	<-fired     // 5ms 事件等待（非 sleep），deadline 由测试超时兜底
	stop.Stop() // 已触发的 Stop 为 no-op，不得 panic

	never := make(chan struct{}, 1)
	s := clk.AfterFunc(time.Hour, func() { never <- struct{}{} })
	s.Stop()
	select {
	case <-never:
		t.Fatal("stopped timer fired")
	default:
	}
}
