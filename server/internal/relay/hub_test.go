package relay

import (
	"bytes"
	"context"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"math/rand"
	"os"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/coder/websocket"
	"github.com/golang-jwt/jwt/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/relayticket"
)

// fake clock 锚点取真实过去的整秒：Shaper.Wait 内部用真实 time.Now() 补水——锚点在
// 未来会让写泵在令牌耗尽后真实阻塞；锚点在过去 1h 则补水已被 BURST 封顶，写泵恒
// 即刻授足（测试零阻塞），而 Rate/fake-domain Take 断言仍走注入时钟全确定。
var testT0 = time.Now().Add(-time.Hour).Truncate(time.Second)

// ---------- fake clock ----------

type fakeClock struct {
	mu     sync.Mutex
	now    time.Time
	timers map[*fakeTimer]struct{}
}

func newFakeClock(start time.Time) *fakeClock {
	return &fakeClock{now: start, timers: make(map[*fakeTimer]struct{})}
}

func (c *fakeClock) Now() time.Time {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.now
}

func (c *fakeClock) NewTimer(d time.Duration) timer {
	c.mu.Lock()
	defer c.mu.Unlock()
	ft := &fakeTimer{clk: c, ch: make(chan time.Time, 1), deadline: c.now.Add(d)}
	c.timers[ft] = struct{}{}
	return ft
}

// timerCount 在注册定时器数（时序锚用）：腿定时器由 attach 期间 spawn 的保活
// goroutine 注册——goroutine 起跑前 Advance 会建出「迟到的定时器」永不到期
// （负载下假红：2026-09-24 全仓 sweep 实证，用例 13/14/15 同型）。推钟前先等
// timerCount 就位，确定性替代 real-sleep。
func (c *fakeClock) timerCount() int {
	c.mu.Lock()
	defer c.mu.Unlock()
	return len(c.timers)
}

// Advance 推进并触发全部到期 timer（一次性；周期节奏由消费方 Reset 重挂）。
func (c *fakeClock) Advance(d time.Duration) {
	c.mu.Lock()
	c.now = c.now.Add(d)
	var due []*fakeTimer
	for ft := range c.timers {
		if !ft.deadline.After(c.now) {
			due = append(due, ft)
		}
	}
	for _, ft := range due {
		delete(c.timers, ft)
	}
	now := c.now
	c.mu.Unlock()
	for _, ft := range due {
		select {
		case ft.ch <- now:
		default:
		}
	}
}

type fakeTimer struct {
	clk      *fakeClock
	ch       chan time.Time
	deadline time.Time
}

func (t *fakeTimer) C() <-chan time.Time { return t.ch }

func (t *fakeTimer) Stop() bool {
	t.clk.mu.Lock()
	defer t.clk.mu.Unlock()
	if _, ok := t.clk.timers[t]; ok {
		delete(t.clk.timers, t)
		return true
	}
	return false
}

func (t *fakeTimer) Reset(d time.Duration) bool {
	t.clk.mu.Lock()
	defer t.clk.mu.Unlock()
	_, active := t.clk.timers[t]
	t.deadline = t.clk.now.Add(d)
	t.clk.timers[t] = struct{}{}
	return active
}

// ---------- fake conn（可编程 WS 腿：注入数据帧/吞读/模拟断开） ----------

type fakeRead struct {
	data []byte
	err  error
}

type fakeCloseRec struct {
	code   websocket.StatusCode
	reason string
}

type fakeConn struct {
	name string

	mu        sync.Mutex
	inbound   []fakeRead
	closed    bool
	writes    [][]byte
	pingErr   error
	pingCnt   int
	readLimit int64

	readSig  chan struct{}
	closeCh  chan fakeCloseRec
	writeSig chan struct{}

	events []fakeEvent // write/close 全事件序（顺序断言用例依赖；mu 保护）
}

// fakeEvent conn 上一次动作的记录：kind="write" 携带字节数 n；kind="close" 携带码与理由。
type fakeEvent struct {
	kind   string
	n      int
	code   websocket.StatusCode
	reason string
}

// eventLog 事件序副本（-race 下禁裸读共享字段）。
func (c *fakeConn) eventLog() []fakeEvent {
	c.mu.Lock()
	defer c.mu.Unlock()
	return append([]fakeEvent(nil), c.events...)
}

func newFakeConn(name string) *fakeConn {
	return &fakeConn{
		name:     name,
		readSig:  make(chan struct{}, 8),
		closeCh:  make(chan fakeCloseRec, 4),
		writeSig: make(chan struct{}, 128),
	}
}

func (c *fakeConn) SetReadLimit(n int64) {
	c.mu.Lock()
	c.readLimit = n
	c.mu.Unlock()
}

// inject 注入一条入站数据消息。每条必须是独立分配的切片：中继读泵会把该切片持有
// 进池（与真库 Read 语义一致——io.ReadAll 每消息新分配）。
func (c *fakeConn) inject(b []byte) {
	c.mu.Lock()
	c.inbound = append(c.inbound, fakeRead{data: b})
	c.mu.Unlock()
	c.wakeRead()
}

// injectErr 注入一条入站错误（closeFromPeer 用于模拟客户端 close 帧）。
func (c *fakeConn) injectErr(err error) {
	c.mu.Lock()
	c.inbound = append(c.inbound, fakeRead{err: err})
	c.mu.Unlock()
	c.wakeRead()
}

// closeFromPeer 模拟客户端发来 close 帧：1000/1001=干净关，其余=协议关。
func (c *fakeConn) closeFromPeer(code websocket.StatusCode) {
	c.injectErr(websocket.CloseError{Code: code, Reason: "from peer"})
}

func (c *fakeConn) wakeRead() {
	select {
	case c.readSig <- struct{}{}:
	default:
	}
}

func (c *fakeConn) setPingErr(err error) {
	c.mu.Lock()
	c.pingErr = err
	c.mu.Unlock()
}

func (c *fakeConn) Read(ctx context.Context) (websocket.MessageType, []byte, error) {
	for {
		c.mu.Lock()
		if len(c.inbound) > 0 {
			ev := c.inbound[0]
			c.inbound = c.inbound[1:]
			c.mu.Unlock()
			if ev.err != nil {
				return 0, nil, ev.err
			}
			return websocket.MessageBinary, ev.data, nil
		}
		if c.closed {
			c.mu.Unlock()
			return 0, nil, errors.New("fake conn closed")
		}
		c.mu.Unlock()
		select {
		case <-c.readSig:
		case <-ctx.Done():
			return 0, nil, ctx.Err()
		}
	}
}

func (c *fakeConn) Write(ctx context.Context, _ websocket.MessageType, p []byte) error {
	if err := ctx.Err(); err != nil {
		return err
	}
	c.mu.Lock()
	defer c.mu.Unlock()
	if c.closed {
		return errors.New("fake conn closed")
	}
	b := make([]byte, len(p)) // 写泵 carry 会复用底层数组，记录必须持独立副本
	copy(b, p)
	c.writes = append(c.writes, b)
	c.events = append(c.events, fakeEvent{kind: "write", n: len(p)})
	select {
	case c.writeSig <- struct{}{}:
	default:
	}
	return nil
}

func (c *fakeConn) Ping(context.Context) error {
	c.mu.Lock()
	c.pingCnt++
	pe := c.pingErr
	c.mu.Unlock()
	return pe
}

func (c *fakeConn) Close(code websocket.StatusCode, reason string) error {
	c.mu.Lock()
	c.closed = true
	// 事件先于 closeCh 投递记账：awaitClose 返回 ⟹ 事件序已可断言
	c.events = append(c.events, fakeEvent{kind: "close", code: code, reason: reason})
	c.mu.Unlock()
	select {
	case c.closeCh <- fakeCloseRec{code, reason}:
	default:
	}
	c.wakeRead()
	return nil
}

func (c *fakeConn) pingCount() int {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.pingCnt
}

// dataWrites 返回全部数据消息记录（滤 8B CREDIT 帧；测试数据恒非 8B）。
func (c *fakeConn) dataWrites() [][]byte {
	c.mu.Lock()
	defer c.mu.Unlock()
	var out [][]byte
	for _, w := range c.writes {
		if len(w) != 8 {
			out = append(out, w)
		}
	}
	return out
}

// creditFrames 返回全部 8B CREDIT 帧解码值（按写入顺序）。
func (c *fakeConn) creditFrames() []int64 {
	c.mu.Lock()
	defer c.mu.Unlock()
	var out []int64
	for _, w := range c.writes {
		if len(w) == 8 {
			v, err := decodeCredit(w)
			if err == nil {
				out = append(out, v)
			}
		}
	}
	return out
}

func (c *fakeConn) hasClose() bool {
	select {
	case <-c.closeCh:
		return true
	default:
		return false
	}
}

// gatedWriteConn 写闸 fake 腿：arm 后 Write 挂起直至 ctx 取消——同构模拟对端停读后
// TCP 发送缓冲打满（真库 Write 尊重 ctx 取消：限时到期即返回错误；Background 无超时
// 写=永久挂，正是 P0-2/P1 的楔死形态）。block 恒不关闭：armed 写只能被 ctx 解救。
type gatedWriteConn struct {
	*fakeConn

	mu    sync.Mutex
	armed bool
	block chan struct{}
}

func newGatedWriteConn(name string) *gatedWriteConn {
	return &gatedWriteConn{fakeConn: newFakeConn(name), block: make(chan struct{})}
}

func (c *gatedWriteConn) arm() {
	c.mu.Lock()
	c.armed = true
	c.mu.Unlock()
}

func (c *gatedWriteConn) Write(ctx context.Context, typ websocket.MessageType, p []byte) error {
	c.mu.Lock()
	armed := c.armed
	c.mu.Unlock()
	if armed {
		select {
		case <-c.block:
		case <-ctx.Done():
			return ctx.Err()
		}
	}
	return c.fakeConn.Write(ctx, typ, p)
}

// ---------- fake metrics ----------

type fakeMetrics struct {
	mu         sync.Mutex
	active     int
	created    int
	closes     map[string]int
	bytes      map[string]int64
	shaperWait time.Duration
	overflows  int
}

func newFakeMetrics() *fakeMetrics {
	return &fakeMetrics{closes: map[string]int{}, bytes: map[string]int64{}}
}

func (m *fakeMetrics) SessionActiveDelta(delta int) { m.mu.Lock(); m.active += delta; m.mu.Unlock() }
func (m *fakeMetrics) SessionCreated()              { m.mu.Lock(); m.created++; m.mu.Unlock() }
func (m *fakeMetrics) SessionClosed(reason string)  { m.mu.Lock(); m.closes[reason]++; m.mu.Unlock() }
func (m *fakeMetrics) LegBytes(role, dir string, n int64) {
	m.mu.Lock()
	m.bytes[role+"/"+dir] += n
	m.mu.Unlock()
}
func (m *fakeMetrics) ShaperWait(d time.Duration) { m.mu.Lock(); m.shaperWait += d; m.mu.Unlock() }
func (m *fakeMetrics) CreditOverflow()            { m.mu.Lock(); m.overflows++; m.mu.Unlock() }

// 锁内读取访问器：测试断言一律经此取值（-race 下禁裸读共享字段）。
func (m *fakeMetrics) activeCount() int  { m.mu.Lock(); defer m.mu.Unlock(); return m.active }
func (m *fakeMetrics) createdCount() int { m.mu.Lock(); defer m.mu.Unlock(); return m.created }
func (m *fakeMetrics) closesOf(reason string) int {
	m.mu.Lock()
	defer m.mu.Unlock()
	return m.closes[reason]
}
func (m *fakeMetrics) overflowCount() int { m.mu.Lock(); defer m.mu.Unlock(); return m.overflows }
func (m *fakeMetrics) bytesFor(role, dir string) int64 {
	m.mu.Lock()
	defer m.mu.Unlock()
	return m.bytes[role+"/"+dir]
}

func (m *fakeMetrics) totalBytes() int64 {
	m.mu.Lock()
	defer m.mu.Unlock()
	var sum int64
	for _, v := range m.bytes {
		sum += v
	}
	return sum
}

// ---------- fixture ----------

type hubFixture struct {
	hub *Hub
	clk *fakeClock
	met *fakeMetrics
	key []byte
	cfg Config // mutate 后终值快照：配对窗口等参数断言经此取值，不抄字面量
}

func newHubFixture(mutate func(*Config)) *hubFixture {
	key := []byte("0123456789abcdef0123456789abcdef")
	cfg := DefaultConfig(key)
	clk := newFakeClock(testT0)
	cfg.Clock = clk
	fx := &hubFixture{hub: nil, clk: clk, met: newFakeMetrics(), key: key}
	cfg.Metrics = fx.met
	if mutate != nil {
		mutate(&cfg)
	}
	fx.cfg = cfg
	fx.hub = NewHub(cfg)
	return fx
}

func (fx *hubFixture) ticket(t *testing.T, sid, role string, maxAttach int) string {
	t.Helper()
	claims := relayticket.Claims{
		SID:       sid,
		Role:      role,
		FP:        "test-fp",
		MaxAttach: maxAttach,
		RegisteredClaims: jwt.RegisteredClaims{
			IssuedAt:  jwt.NewNumericDate(time.Now()),
			ExpiresAt: jwt.NewNumericDate(time.Now().Add(time.Hour)),
			ID:        "jti-test",
		},
	}
	tok, err := relayticket.Mint(fx.key, claims)
	if err != nil {
		t.Fatalf("mint ticket: %v", err)
	}
	return tok
}

// attach 一步受理并断言成功。conn 取 legConn 面：写闸类 fake（gatedWriteConn）须让
// Hub 真正持有闸面，传内嵌 fakeConn 会绕过闸（2026-09-24 用例 23 假绿实证）。
func (fx *hubFixture) attach(t *testing.T, sid, role string, maxAttach int, conn legConn) AttachResult {
	t.Helper()
	res := fx.hub.Attach(fx.ticket(t, sid, role, maxAttach), conn)
	if !res.OK {
		t.Fatalf("%s attach rejected: res=%+v", role, res)
	}
	return res
}

// pair 铸同 sid 双票并完成 host→guest 配对（返回时已进入 RELAYED）。
func (fx *hubFixture) pair(t *testing.T, sid string, maxAttach int) (host, guest *fakeConn) {
	t.Helper()
	hc := newFakeConn("host")
	fx.attach(t, sid, relayticket.RoleHost, maxAttach, hc)
	gc := newFakeConn("guest")
	fx.attach(t, sid, relayticket.RoleGuest, maxAttach, gc)
	return hc, gc
}

func (fx *hubFixture) session(sid string) *session {
	fx.hub.mu.Lock()
	defer fx.hub.mu.Unlock()
	return fx.hub.sessions[sid]
}

func (fx *hubFixture) sessionCount() int {
	fx.hub.mu.Lock()
	defer fx.hub.mu.Unlock()
	return len(fx.hub.sessions)
}

// pairWaitCount 指定 sid 的 guest-first 配对窗口停靠 waiter 数。时序锚：Attach 落空后
// 先停靠、后建窗定时器——推 fake clock 前必须等到计数就位，否则 Advance 早于定时器
// 创建、窗口永不超时（确定性替代 real-sleep）。
func (fx *hubFixture) pairWaitCount(sid string) int {
	fx.hub.mu.Lock()
	defer fx.hub.mu.Unlock()
	return len(fx.hub.pairWaits[sid])
}

// schedWait waitFor/awaitClose 的实时上限——只容纳 goroutine 调度延迟：时序断言
// 全走 fake clock（事件要么发生要么不发生，确定性），上限放宽不弱化断言。
// 出处：2026-09-24 阶段 5 V5 实证，全仓 12 包 go test -race 并行下调度延迟可超 2s
// （用例 14 pingCount waitFor 2s 假红，隔离跑恒过），故自 2s 放宽至 10s。
const schedWait = 10 * time.Second

func awaitClose(t *testing.T, c *fakeConn, timeout time.Duration) fakeCloseRec {
	t.Helper()
	select {
	case r := <-c.closeCh:
		return r
	case <-time.After(timeout):
		t.Fatalf("awaitClose timeout conn=%s", c.name)
		return fakeCloseRec{}
	}
}

// waitFor 轮询等异步条件落定（真实等待只为调度，时序断言全走 fake clock）。
func waitFor(t *testing.T, timeout time.Duration, cond func() bool) {
	t.Helper()
	deadline := time.Now().Add(timeout)
	for time.Now().Before(deadline) {
		if cond() {
			return
		}
		time.Sleep(2 * time.Millisecond)
	}
	t.Fatal("waitFor timeout")
}

// testSID 32 位小写 hex 的可区分 sid（relayticket sidRe 形态合规）。
func testSID(n int) string { return fmt.Sprintf("%032x", n) }

// fastShaper 大水量匀速整形：写泵 Wait 恒即刻授足（字节搬运类测试零整形阻塞）。
func fastShaper(now time.Time) *Shaper { return NewShaper(64<<20, 0, 64<<20, 0, now) }

// zeroShaper 零速率：写泵 Wait 永久阻塞——钉死池满背压窗口（stall 用例）。
func zeroShaper(now time.Time) *Shaper { return NewShaper(0, 0, 8<<20, 0, now) }

// ---------- 状态机 ----------

// 用例 1：host-first 建会话 WAIT_PEER → guest attach 进 RELAYED；created/active 计量。
func TestHubStateMachineHostFirstAndPairing(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(1)

	hc := newFakeConn("host")
	res := fx.attach(t, sid, relayticket.RoleHost, 4, hc)
	if res.SID != sid || res.Role != relayticket.RoleHost {
		t.Fatalf("AttachResult 不符： %+v", res)
	}
	s := fx.session(sid)
	if s == nil {
		t.Fatal("host attach 后会话未创建（host-first 语义破）")
	}
	s.mu.Lock()
	st := s.state
	s.mu.Unlock()
	if st != stateWaitPeer {
		t.Fatalf("host attach 后 state=%v，应为 WAIT_PEER", st)
	}
	if got := fx.met.createdCount(); got != 1 {
		t.Fatalf("created=%d，应为 1", got)
	}

	gc := newFakeConn("guest")
	fx.attach(t, sid, relayticket.RoleGuest, 4, gc)
	s.mu.Lock()
	st = s.state
	s.mu.Unlock()
	if st != stateRelayed {
		t.Fatalf("双腿到齐后 state=%v，应为 RELAYED", st)
	}
	if got := fx.met.activeCount(); got != 1 {
		t.Fatalf("active=%d，RELAYED 应计 1", got)
	}
}

// 用例 21（2026-09-24 ECS 生产回归钉）：真并发双腿 attach（客户端 conformance 以
// tokio::join! 同时发起 host/guest 两腿）必须配对成功进 RELAYED。缺陷态：guest 腿查表
// 先于 host 建会即 4003 误拒——是否命中取决于两 Attach 对 hub.mu 的获取次序，单测全部
// 串行 attach 故从未覆盖（假阴性）；生产表现为 guest 4003 而会话滞留 WAIT_PEER 至超时。
// 起跑屏障逼出最大竞争窗；多轮迭代覆盖两序。配对窗口机制见 Attach/waitSessionLocked。
func TestHubConcurrentDualLegJoinPairing(t *testing.T) {
	for round := 0; round < 8; round++ {
		fx := newHubFixture(func(c *Config) { c.NewShaper = fastShaper })
		sid := testSID(100 + round)
		// 票先铸好：屏障后只做 Attach——与生产 join! 同构（两腿同时在途，次序不敏感）
		hostTok := fx.ticket(t, sid, relayticket.RoleHost, 4)
		guestTok := fx.ticket(t, sid, relayticket.RoleGuest, 4)
		hc, gc := newFakeConn("host"), newFakeConn("guest")

		barrier := make(chan struct{})
		type outcome struct {
			res  AttachResult
			code websocket.StatusCode // 拒绝时的 close code
		}
		run := func(tok string, conn *fakeConn, out chan<- outcome) {
			<-barrier
			res := fx.hub.Attach(tok, conn)
			o := outcome{res: res}
			if !res.OK {
				o.code = (<-conn.closeCh).code
			}
			out <- o
		}
		hostCh, guestCh := make(chan outcome, 1), make(chan outcome, 1)
		go run(hostTok, hc, hostCh)
		go run(guestTok, gc, guestCh)
		close(barrier)
		ho, go_ := <-hostCh, <-guestCh

		if !ho.res.OK || !go_.res.OK {
			t.Fatalf("round %d：并发双腿 attach 被拒 host ok=%v code=%d / guest ok=%v code=%d",
				round, ho.res.OK, ho.code, go_.res.OK, go_.code)
		}
		s := fx.session(sid)
		if s == nil {
			t.Fatalf("round %d：配对成功但会话不在表", round)
		}
		s.mu.Lock()
		st := s.state
		s.mu.Unlock()
		if st != stateRelayed {
			t.Fatalf("round %d：双腿 attach 后 state=%v，应为 RELAYED", round, st)
		}
	}
}

// 用例 2：guest 对未知 sid attach → 4003（host 先到才建会话，§3.3）。guest 落空先进
// 配对窗口停靠（用例 21 的机制面），推钟过窗钉住 steady-state 仍关 4003 且不建会话。
func TestHubGuestFirstUnknownSID4003(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(2)
	gc := newFakeConn("guest")
	resCh := make(chan AttachResult, 1)
	go func() { resCh <- fx.hub.Attach(fx.ticket(t, sid, relayticket.RoleGuest, 4), gc) }()
	waitFor(t, schedWait, func() bool { return fx.pairWaitCount(sid) == 1 }) // 停靠就位再推钟
	fx.clk.Advance(fx.cfg.GuestPairWait)                                     // 窗口过仍无 host 建会 → 4003

	res := <-resCh
	if res.OK {
		t.Fatal("guest-first attach 不应成功")
	}
	rec := awaitClose(t, gc, schedWait)
	if rec.code != CodeSessionExpired {
		t.Fatalf("close code=%d，应为 4003 SESSION_EXPIRED", rec.code)
	}
	if n := fx.sessionCount(); n != 0 {
		t.Fatalf("guest-first 不建会话：sessions=%d", n)
	}
}

// 用例 3：重启语义——新 Hub（内存表清空）+ 旧票 → 4003（C3 代价口径）。同用例 2：
// 过配对窗口仍无 host 才落 4003（推 fx2 的钟；两 fixture 时钟独立，原会话不受扰）。
func TestHubRestartSemanticsNewHubOldTicket4003(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(3)
	hc, gc := fx.pair(t, sid, 4)

	// 同 key 新 Hub = 进程重启（内存表清空）
	fx2 := newHubFixture(func(c *Config) { c.TicketKey = fx.key })
	gc2 := newFakeConn("guest2")
	resCh := make(chan AttachResult, 1)
	go func() { resCh <- fx2.hub.Attach(fx.ticket(t, sid, relayticket.RoleGuest, 4), gc2) }()
	waitFor(t, schedWait, func() bool { return fx2.pairWaitCount(sid) == 1 })
	fx2.clk.Advance(fx2.cfg.GuestPairWait)

	res := <-resCh
	if res.OK {
		t.Fatal("重启后旧票 attach 不应成功")
	}
	if rec := awaitClose(t, gc2, schedWait); rec.code != CodeSessionExpired {
		t.Fatalf("close code=%d，应为 4003", rec.code)
	}
	if hc.hasClose() || gc.hasClose() {
		t.Fatal("原会话不应受新 Hub 影响")
	}
}

// 用例 4：同 role 对非 TOMBSTONE 会话重复 attach → 4005（R2-RB12）；
// 且不消耗 attach 计数（slot 检查先于计数）。
func TestHubDuplicateRoleAttach4005(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(4)
	hc := newFakeConn("host")
	fx.attach(t, sid, relayticket.RoleHost, 4, hc)

	// WAIT_PEER 期 host 重复
	hc2 := newFakeConn("host2")
	if res := fx.hub.Attach(fx.ticket(t, sid, relayticket.RoleHost, 4), hc2); res.OK {
		t.Fatal("WAIT_PEER 期 host 重复 attach 不应成功")
	}
	if rec := awaitClose(t, hc2, schedWait); rec.code != CodeSlotConflict {
		t.Fatalf("close code=%d，应为 4005", rec.code)
	}
	// 原会话不受影响
	gc := newFakeConn("guest")
	fx.attach(t, sid, relayticket.RoleGuest, 4, gc)

	// RELAYED 期 guest 重复
	gc2 := newFakeConn("guest2")
	if res := fx.hub.Attach(fx.ticket(t, sid, relayticket.RoleGuest, 4), gc2); res.OK {
		t.Fatal("RELAYED 期 guest 重复 attach 不应成功")
	}
	if rec := awaitClose(t, gc2, schedWait); rec.code != CodeSlotConflict {
		t.Fatalf("close code=%d，应为 4005", rec.code)
	}
}

// 用例 5：WAIT_PEER 超时 → host 关 4006 + 会话 GC（fake clock，不 real-sleep）。
func TestHubWaitPeerTimeout4006GC(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(5)
	hc := newFakeConn("host")
	fx.attach(t, sid, relayticket.RoleHost, 4, hc)

	fx.clk.Advance(fx.hub.cfg.WaitPeer)
	rec := awaitClose(t, hc, schedWait)
	if rec.code != CodeWaitPeerTimeout {
		t.Fatalf("close code=%d，应为 4006 WAIT_PEER_TIMEOUT", rec.code)
	}
	waitFor(t, schedWait, func() bool { return fx.sessionCount() == 0 })
	if a, c := fx.met.activeCount(), fx.met.createdCount(); a != 0 || c != 1 {
		t.Fatalf("active=%d created=%d，应为 0/1", a, c)
	}
	if got := fx.met.closesOf(ReasonWaitPeerTimeout); got != 1 {
		t.Fatalf("close_total{WAIT_PEER_TIMEOUT}=%d，应为 1", got)
	}
}

// 用例 6：干净关（1000）→ 对端也 1000（reason=clean_peer）+ 即刻 GC 不进 TOMBSTONE（R2-RB8）。
func TestHubCleanClosePeer1000ImmediateGC(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(6)
	hc, gc := fx.pair(t, sid, 4)

	hc.closeFromPeer(websocket.StatusNormalClosure)
	rec := awaitClose(t, gc, schedWait)
	if rec.code != websocket.StatusNormalClosure || rec.reason != ReasonCleanPeer {
		t.Fatalf("对端 close=%+v，应为 1000/clean_peer", rec)
	}
	waitFor(t, schedWait, func() bool { return fx.sessionCount() == 0 })
	if got := fx.met.activeCount(); got != 0 {
		t.Fatalf("active=%d，干净关即刻 GC 后应为 0", got)
	}
	if got := fx.met.closesOf(ReasonCleanPeer); got != 1 {
		t.Fatalf("close_total{clean_peer}=%d，应为 1", got)
	}
}

// 用例 7：非正常断 → 对端 4002 + 会话 TOMBSTONE；grace 内双腿各凭原票 re-attach
// ——单腿重挂仅半程（仍 TOMBSTONE），双腿到齐才重新 RELAYED（新 E2E 握手）。
func TestHubAbnormalDeathTombstone4002AndReattach(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(7)
	hc, gc := fx.pair(t, sid, 4)

	hc.injectErr(errors.New("boom: network reset"))
	if rec := awaitClose(t, gc, schedWait); rec.code != CodePeerGone {
		t.Fatalf("对端 close code=%d，应为 4002 PEER_GONE", rec.code)
	}
	waitFor(t, schedWait, func() bool { return fx.met.activeCount() == 0 })
	if fx.sessionCount() != 1 {
		t.Fatal("非正常断应进 TOMBSTONE（会话仍在表）")
	}
	if fx.met.closesOf(ReasonPeerGone) != 1 {
		t.Fatalf("close_total{PEER_GONE}=%d，应为 1", fx.met.closesOf(ReasonPeerGone))
	}

	// grace 内原票重挂（host 半程）：会话仍 TOMBSTONE，等对腿
	hc2 := newFakeConn("host2")
	fx.attach(t, sid, relayticket.RoleHost, 4, hc2)
	s := fx.session(sid)
	s.mu.Lock()
	st := s.state
	s.mu.Unlock()
	if st != stateTombstone {
		t.Fatalf("单腿重挂后 state=%v，应仍 TOMBSTONE（双腿到齐才 RELAYED）", st)
	}

	// 对腿重挂到齐 → 重新 RELAYED
	gc2 := newFakeConn("guest2")
	fx.attach(t, sid, relayticket.RoleGuest, 4, gc2)
	s.mu.Lock()
	st = s.state
	s.mu.Unlock()
	if st != stateRelayed {
		t.Fatalf("双腿重挂后 state=%v，应为 RELAYED", st)
	}
	// 新管道可用：host→guest 数据照常搬运
	hc2.inject(bytes.Repeat([]byte{7}, 64))
	waitFor(t, schedWait, func() bool {
		for _, w := range gc2.dataWrites() {
			if len(w) == 64 {
				return true
			}
		}
		return false
	})
}

// 用例 7b（SEC-04/S6）：半程重挂腿再断——旧码 teardown 对 TOMBSTONE 早退（不置
// dead/不清 slot）：会话滞留满 grace、同 role 重挂恒 4005。修复语义：TOMBSTONE
// 至多一条活腿，断即全员亡 → 即刻 GC；后续重挂按未知 sid 收 4003（客户端重取票）。
func TestHubTombstoneReattachedLegBreakImmediateGC(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(71)
	hc, _ := fx.pair(t, sid, 8)

	hc.injectErr(errors.New("boom"))
	waitFor(t, schedWait, func() bool { return fx.met.activeCount() == 0 })
	if fx.sessionCount() != 1 {
		t.Fatal("应先进 TOMBSTONE")
	}

	// host 半程重挂（仍 TOMBSTONE 等对腿）
	hc2 := newFakeConn("host2")
	fx.attach(t, sid, relayticket.RoleHost, 8, hc2)

	// 重挂腿再断（grace 未到——fake clock 不推进）→ 修复后期望即刻 GC
	hc2.injectErr(errors.New("boom2"))
	waitFor(t, schedWait, func() bool { return fx.sessionCount() == 0 })

	// 同票三挂（裁定 R1：guest 角色——host-first 对未知 sid 无条件 newSession（:316-318
	// §3.3 设计），4003 未知会话路径仅 guest 可达）：guest 停靠 GuestPairWait 窗，
	// fake clock 须 Advance 放行
	gc3 := newFakeConn("guest3")
	done := make(chan bool, 1)
	go func() {
		res := fx.hub.Attach(fx.ticket(t, sid, relayticket.RoleGuest, 8), gc3)
		done <- res.OK
	}()
	// 停靠就位再推钟（用例 2/3 同型）：Advance 早于建窗 → 迟到定时器永不到期 → 停靠永挂
	waitFor(t, schedWait, func() bool { return fx.pairWaitCount(sid) == 1 })
	fx.clk.Advance(fx.hub.cfg.GuestPairWait)
	if ok := <-done; ok {
		t.Fatal("已 GC 会话 guest 重挂不应成功")
	}
	if rec := awaitClose(t, gc3, schedWait); rec.code != CodeSessionExpired {
		t.Fatalf("close code=%d，应为 4003 SESSION_EXPIRED（非 4005 僵尸 slot）", rec.code)
	}
}

// 用例 7c（SEC-04/S5 后半）：pairWaits per-sid 上限 4——同 sid 第 5 个 guest
// 停靠请求即时按未知 sid 处置（不付 GuestPairWait 整窗停靠）；fake clock 不推进
// 区分「即时」与「窗口超时」。
func TestHubPairWaitsPerSID_cap(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(72) // 无 host：guest-first 停靠
	for i := 0; i < 4; i++ {
		go func() {
			c := newFakeConn("guest-park")
			fx.hub.Attach(fx.ticket(t, sid, relayticket.RoleGuest, 4), c)
		}()
	}
	// 等四个停靠落位（无会话可查——以 waiter 数为准，用例 2/3 同型锚：先建窗后挂牌
	// 保证见数即定时器必已注册）。fake clock 不推进时窗口永不超时，故第 5 个的即时
	// 返回必为上限路径而非窗口超时
	waitFor(t, schedWait, func() bool { return fx.pairWaitCount(sid) == 4 })
	c5 := newFakeConn("guest5")
	done := make(chan bool, 1) // 用例 7b 同型：Attach 结果布尔直传（brief 示意 attachRec 实名化）
	go func() {
		res := fx.hub.Attach(fx.ticket(t, sid, relayticket.RoleGuest, 4), c5)
		done <- res.OK
	}()
	select {
	case ok := <-done:
		if ok {
			t.Fatal("超限停靠不应成功挂腿")
		}
	case <-time.After(2 * time.Second):
		t.Fatal("第 5 个停靠即时返回超时——上限路径未生效（现码停靠整窗）")
	}
	if rec := awaitClose(t, c5, schedWait); rec.code != CodeSessionExpired {
		t.Fatalf("close code=%d，应为 4003（超限与超时同路径）", rec.code)
	}
	// 清场：推进 GuestPairWait 释放前四个停靠 goroutine
	fx.clk.Advance(fx.hub.cfg.GuestPairWait)
}

// 用例 7d（KI-031 顺修，SEC-05 T6）：CloseAll×TOMBSTONE 半程重挂——终审 Q2 证实
// plan 旧断言「CloseAll 调用点 TOMBSTONE 不可达」失实：停机广播对 TOMBSTONE 会话走
// teardown 判别（cause=nil→非 passive）即刻 GC，重挂腿收广播码而非孤儿悬挂。
// 回归锚：SEC-04 后行为已在（plan TDD 例外条款——预期直接绿）。
func TestHubCloseAllTombstoneHalfReattach(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(73)
	hc, _ := fx.pair(t, sid, 8)

	hc.injectErr(errors.New("boom"))
	waitFor(t, schedWait, func() bool { return fx.met.activeCount() == 0 })
	if fx.sessionCount() != 1 {
		t.Fatal("应先进 TOMBSTONE")
	}

	// 半程重挂（7b 同型：断腿同角色重挂，dead slot 可重挂；原对腿存活态不依赖——
	// 广播关停覆盖在途腿全集，断言只锚重挂腿）
	hc2 := newFakeConn("host2")
	fx.attach(t, sid, relayticket.RoleHost, 8, hc2)

	// 优雅停机广播（4007 同 m2relay gracefulShutdown 口径）：TOMBSTONE 会话经
	// 判别即刻 GC；重挂腿收 4002 PEER_GONE 而非广播码 4007——KI-031 记载的关码
	// 语义偏差（expireTombstone 终结在途腿走 4002，广播码仅达非 TOMBSTONE 态），
	// 收敛正确：腿被即刻关闭收尾=非孤儿（基线=done 永不关）
	fx.hub.CloseAll(websocket.StatusCode(4007), "server shutdown")
	waitFor(t, schedWait, func() bool { return fx.sessionCount() == 0 })
	if rec := awaitClose(t, hc2, schedWait); rec.code != CodePeerGone {
		t.Fatalf("close code=%d，应为 4002 PEER_GONE（KI-031：重挂腿即刻收尾非孤儿）", rec.code)
	}
}

// 用例 8：grace 超时 → TOMBSTONE 会话 GC（fake clock）。
func TestHubGraceTimeoutGC(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(8)
	hc, _ := fx.pair(t, sid, 4)

	hc.injectErr(errors.New("boom"))
	waitFor(t, schedWait, func() bool { return fx.met.activeCount() == 0 })
	if fx.sessionCount() != 1 {
		t.Fatal("应先进 TOMBSTONE")
	}

	fx.clk.Advance(fx.hub.cfg.ResumeGrace)
	waitFor(t, schedWait, func() bool { return fx.sessionCount() == 0 })
}

// 用例 9：max_attach 耗尽 → 4005 且会话即刻 GC（§3.3「max_attach 耗尽 → GC」）。
func TestHubAttachExhausted4005ImmediateGC(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(9)
	hc, gc := fx.pair(t, sid, 1) // max_attach=1：双腿初挂即用尽

	hc.injectErr(errors.New("boom"))
	waitFor(t, schedWait, func() bool { return fx.met.activeCount() == 0 })

	hc2 := newFakeConn("host2")
	if res := fx.hub.Attach(fx.ticket(t, sid, relayticket.RoleHost, 1), hc2); res.OK {
		t.Fatal("max_attach 耗尽后 re-attach 不应成功")
	}
	if rec := awaitClose(t, hc2, schedWait); rec.code != CodeSlotConflict {
		t.Fatalf("close code=%d，应为 4005 SLOT_CONFLICT", rec.code)
	}
	waitFor(t, schedWait, func() bool { return fx.sessionCount() == 0 })
	_ = gc
}

// ---------- CREDIT ----------

// 用例 10：首灌 min(BURST,POOL_CAP)=2MiB，向量 0100000000200000 双腿各一帧（R2-RB3）。
func TestHubCreditInitialInfusionVector2MiB(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(10)
	hc, gc := fx.pair(t, sid, 4)

	for name, c := range map[string]*fakeConn{"host": hc, "guest": gc} {
		frames := c.creditFrames()
		if len(frames) != 1 {
			t.Fatalf("%s 首灌帧数=%d，应为 1", name, len(frames))
		}
		if frames[0] != 2<<20 {
			t.Fatalf("%s 首灌=%d，应为 2MiB=2097152（向量 0100000000200000）", name, frames[0])
		}
		if got := min(fx.hub.cfg.Burst, fx.hub.cfg.PoolCap); frames[0] != got {
			t.Fatalf("首灌 %d != min(BURST,POOL_CAP)=%d", frames[0], got)
		}
	}
}

// 用例 11：credit 恰好用尽（2MiB 全额放行）后超发 1 字节 → 4000 + 对端 4002 + 计数。
func TestHubCreditExhaustedThenOverflow4000(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(11)
	hc, gc := fx.pair(t, sid, 4)

	const chunk = 64 << 10
	for i := 0; i < 32; i++ { // 32×64KiB = 2MiB = 首灌全额
		hc.inject(bytes.Repeat([]byte{byte(i)}, chunk))
	}
	waitFor(t, schedWait, func() bool {
		var total int
		for _, w := range gc.dataWrites() {
			total += len(w)
		}
		return total == 2<<20
	})

	hc.inject([]byte{0xFF}) // 1 字节超发
	if rec := awaitClose(t, hc, schedWait); rec.code != CodeCreditOverflow {
		t.Fatalf("close code=%d，应为 4000 CREDIT_OVERFLOW", rec.code)
	}
	if rec := awaitClose(t, gc, schedWait); rec.code != CodePeerGone {
		t.Fatalf("对端 close code=%d，应为 4002", rec.code)
	}
	waitFor(t, schedWait, func() bool { return fx.met.activeCount() == 0 })
	if got := fx.met.overflowCount(); got != 1 {
		t.Fatalf("credit_overflow=%d，应为 1", got)
	}
	if got := fx.met.closesOf(ReasonCreditOverflow); got != 1 {
		t.Fatalf("close_total{CREDIT_OVERFLOW}=%d，应为 1", got)
	}
}

// 用例 12（R2-RB16）：GrantTick 节拍——fake clock 连续 4 tick 授予值==对端腿
// Rate(t)×1s 序列、下限 0；shaper 桶水位不减（Rate 不耗 token，R1-RA5）；
// CREDIT 帧不计入 LegBytes（R1-RA12）。
func TestHubGrantTickPeerRateSequenceBucketUntouched(t *testing.T) {
	fx := newHubFixture(nil) // DefaultShaper：R0=750,000、Ramp=125,000
	sid := testSID(12)
	hc, gc := fx.pair(t, sid, 4)

	want := []int64{750_000, 875_000, 1_000_000, 1_125_000} // Rate(t0+k·1s)×1s
	for k, w := range want {
		if k > 0 {
			fx.clk.Advance(time.Second)
		}
		fx.hub.GrantTick()
		hf, gf := hc.creditFrames(), gc.creditFrames()
		if len(hf) != k+2 || len(gf) != k+2 { // 首灌帧 + k+1 个授予帧
			t.Fatalf("tick=%d 授予帧数 host=%d guest=%d，应均為 %d", k, len(hf), len(gf), k+2)
		}
		// host 的授予额来自对端（guest）腿 shaper，反之亦然——默认参数下序列相同
		if hf[k+1] != w || gf[k+1] != w {
			t.Fatalf("tick=%d 授予 host=%d guest=%d，应均為 Rate(t)×1s=%d", k, hf[k+1], gf[k+1], w)
		}
		if hf[k+1] < 0 {
			t.Fatalf("tick=%d 授予 %d 为负（下限 0 破约）", k, hf[k+1])
		}
	}

	// 桶水位不减：四次 Rate 采样后 Take 全量 == 初始 + ∫₀³(750,000+125,000t)dt
	s := fx.session(sid)
	s.mu.Lock()
	sh := s.guest.shaper
	s.mu.Unlock()
	got, _ := sh.Take(1<<30, testT0.Add(3*time.Second))
	if want := int64(750_000 + 2_812_500); got != want {
		t.Fatalf("桶可取 %d，应为 %d（750,000 初始 + ∫₀³ 2,812,500）——Rate 若耗 token 此值必小", got, want)
	}
	if fx.met.totalBytes() != 0 {
		t.Fatalf("CREDIT 帧被计入 LegBytes（R1-RA12 破约）：total=%d", fx.met.totalBytes())
	}
}

// 用例 22（P0-2 回归钉）：guest 到站触发 enterRelayed+topUp，其 CREDIT 帧写出点遇
// 永久阻塞写（对端停读）时——旧实现 newLeg 首灌 8B 在 hub.mu+s.mu 双锁临界区内
// Background 直写，Attach 永挂且 teardown/keepalive/CloseAll 全被两锁挡死=自锁死；
// 新实现锁内只记账、写出在两锁释放后限时 2s。断言：Attach ≤3s 内返回 OK（即锁未被
// 写阻塞持有），且该腿后续 stall/teardown 路径照常落定（1000 + 会话 GC）。
func TestHubAttachReturnsWhenGrantWriteBlocks(t *testing.T) {
	fx := newHubFixture(func(c *Config) { c.NewShaper = fastShaper })
	sid := testSID(22)
	hc := newFakeConn("host")
	fx.attach(t, sid, relayticket.RoleHost, 4, hc)

	gc := newGatedWriteConn("guest")
	gc.arm() // 先上闸再 attach：首灌帧写出即遇永久阻塞
	resCh := make(chan AttachResult, 1)
	go func() { resCh <- fx.hub.Attach(fx.ticket(t, sid, relayticket.RoleGuest, 4), gc) }()
	var res AttachResult
	select {
	case res = <-resCh:
	case <-time.After(3 * time.Second):
		t.Fatal("Attach blocked >3s on CREDIT write（P0-2：不得持 hub.mu/s.mu 写 conn）")
	}
	if !res.OK {
		t.Fatalf("guest attach 被拒：sid=%s role=%s", res.SID, res.Role)
	}

	// 后续收尾不被卡：host 干净关 → guest 1000 + 会话即刻 GC（写闸仍挂着也须落定）
	hc.closeFromPeer(websocket.StatusNormalClosure)
	if rec := awaitClose(t, gc.fakeConn, schedWait); rec.code != websocket.StatusNormalClosure {
		t.Fatalf("对端 close code=%d，应为 1000", rec.code)
	}
	waitFor(t, schedWait, func() bool { return fx.sessionCount() == 0 })
}

// 用例 23（P1 回归钉）：一条慢腿（写挂起）不得拖停授予泵内其余腿。旧实现每帧
// Background 直写：慢腿 job 使 GrantTick 永挂（与出队次序无关——Background 无上界），
// 正常腿 B 的授予被连带扣住直至 stall 自愈（最坏 ~45-50s）。新实现每帧限时一拍。
// 断言：GrantTick 在 ≤2×interval(1s) 内返回且 B 的授予帧到站。
func TestHubGrantTickSlowLegDoesNotStallPump(t *testing.T) {
	fx := newHubFixture(func(c *Config) { c.NewShaper = fastShaper })
	sidA, sidB := testSID(23), testSID(24)

	// 慢腿会话 A：双腿配对完成后再上写闸（首灌帧正常落定，不拖慢 setup）
	hac := newFakeConn("hostA")
	fx.attach(t, sidA, relayticket.RoleHost, 4, hac)
	gac := newGatedWriteConn("guestA")
	fx.attach(t, sidA, relayticket.RoleGuest, 4, gac) // 传闸面本体：leg.conn 必须是 gated conn
	gac.arm()

	// 正常会话 B
	hbc, gbc := fx.pair(t, sidB, 4)

	done := make(chan struct{})
	go func() {
		fx.hub.GrantTick()
		close(done)
	}()
	select {
	case <-done:
	case <-time.After(2 * time.Second): // 2×creditPumpInterval：慢腿至多占一拍
		t.Fatal("GrantTick blocked >2×interval behind slow leg（P1：授予泵被慢腿拖死）")
	}
	if n := len(gbc.creditFrames()); n < 2 {
		t.Fatalf("正常腿 B guest 授予帧数=%d，应 ≥2（首灌+授予）", n)
	}
	if n := len(hbc.creditFrames()); n < 2 {
		t.Fatalf("正常腿 B host 授予帧数=%d，应 ≥2（首灌+授予）", n)
	}
}

// ---------- stall 先行 / 保活判死 ----------

// 用例 13（R1 核心）：池滞留背压 → stall(15s) 双腿 4001，恒先于保活判死 30s——
// 同一 fake clock 推进下断言关闭码为 4001 且窗口内绝不出现 4008。
// 构造：零速率 shaper 使写泵 pop 走 1 块后永久卡死（对端腿 Rate 亦为 0——授予泵
// 0 值照发但不补量）；注入恰好首灌 2MiB（无超发），池 31 块滞留零排空 → 15s 触发。
func TestHubStallFiresBeforeKeepalive4001(t *testing.T) {
	fx := newHubFixture(func(c *Config) { c.NewShaper = zeroShaper }) // 写泵永久卡死
	sid := testSID(13)
	hc, gc := fx.pair(t, sid, 4)

	const chunk = 64 << 10
	for i := 0; i < 32; i++ { // 首灌 2MiB 恰好用尽，无超发
		hc.inject(bytes.Repeat([]byte{1}, chunk))
	}
	waitFor(t, schedWait, func() bool {
		return fx.met.bytesFor("host", DirIngress) == 32*chunk
	})
	waitFor(t, schedWait, func() bool { return fx.clk.timerCount() == 2 }) // 双腿保活定时器就位再推钟

	// 背压窗口推进 15s：stall（池滞留零排空 ≥15s）先于保活判死（30s 窗）触发
	fx.clk.Advance(15 * time.Second)
	rec := awaitClose(t, hc, schedWait)
	if rec.code != CodeSlowConsumer {
		t.Fatalf("违例腿 close code=%d，应为 4001 SLOW_CONSUMER（若为 4000/4008 即时序破）", rec.code)
	}
	if rec := awaitClose(t, gc, schedWait); rec.code != CodeSlowConsumer {
		t.Fatalf("对端 close code=%d，应为 4001（双腿同关，§3.5）", rec.code)
	}
	if hc.hasClose() {
		t.Fatal("host 出现第二枚 close（不应有 4008 误杀）")
	}
	waitFor(t, schedWait, func() bool { return fx.met.activeCount() == 0 })
	if fx.met.closesOf(ReasonSlowConsumer) != 1 {
		t.Fatalf("close_total{SLOW_CONSUMER}=%d，应为 1", fx.met.closesOf(ReasonSlowConsumer))
	}
}

// 用例 14：入站断流 ≥30s（ping 失败 + lastIn 冻结）→ 4008 KEEPALIVE_TIMEOUT（R2-RB14；
// learnings 2026-09-23 判据：ping 失败本身不判死，15s tick 时 15s<30s 不杀）。
func TestHubKeepaliveInboundSilence4008(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(14)
	hc, gc := fx.pair(t, sid, 4)
	hc.setPingErr(errors.New("no pong"))
	waitFor(t, schedWait, func() bool { return fx.clk.timerCount() == 2 }) // 双腿保活定时器就位再推钟

	fx.clk.Advance(15 * time.Second) // tick1：断流仅 15s < 30s——不判死
	waitFor(t, schedWait, func() bool { return hc.pingCount() >= 1 })
	if hc.hasClose() {
		t.Fatal("断流 15s 即杀=误杀（< recvDead 30s）")
	}

	fx.clk.Advance(15 * time.Second) // tick2：断流 30s ≥ 30s → 判死
	rec := awaitClose(t, hc, schedWait)
	if rec.code != CodeKeepaliveTimeout {
		t.Fatalf("close code=%d，应为 4008 KEEPALIVE_TIMEOUT", rec.code)
	}
	if rec := awaitClose(t, gc, schedWait); rec.code != CodePeerGone {
		t.Fatalf("对端 close code=%d，应为 4002", rec.code)
	}
	if got := fx.met.closesOf(ReasonKeepaliveTimeout); got != 1 {
		t.Fatalf("close_total{KEEPALIVE_TIMEOUT}=%d，应为 1", got)
	}
}

// 用例 15：ping 失败但入站数据活跃（lastIn 新鲜）→ 连续 4 tick 不判死（不误杀，
// a-corp-dl2 同族：饱和链路 ping 排队超时≠对端死）。
func TestHubKeepaliveSpareWhenInboundFresh(t *testing.T) {
	fx := newHubFixture(nil)
	sid := testSID(15)
	hc, gc := fx.pair(t, sid, 4)
	hc.setPingErr(errors.New("no pong"))
	waitFor(t, schedWait, func() bool { return fx.clk.timerCount() == 2 }) // 双腿保活定时器就位再推钟

	for k := 1; k <= 4; k++ {
		fx.clk.Advance(15 * time.Second)
		n := k
		waitFor(t, schedWait, func() bool { return hc.pingCount() >= n })
		hc.inject(bytes.Repeat([]byte{9}, 32)) // 入站活动刷新 lastIn
		waitFor(t, schedWait, func() bool {
			total := 0
			for _, w := range gc.dataWrites() {
				total += len(w)
			}
			return total >= 32*k
		})
	}
	if hc.hasClose() || gc.hasClose() {
		t.Fatal("入站活跃时保活判死=误杀")
	}
}

// ---------- 字节搬运 / G5 ----------

// 用例 16：双腿并发 1MiB 随机模式搬运不变形 + relay→client 全部数据消息 ≥16B +
// leg_bytes 四组合计量（E2E 管道字节计入口径的管道侧基础）。
func TestHubBidirectional1MiBIntegrityAndMetrics(t *testing.T) {
	fx := newHubFixture(func(c *Config) { c.NewShaper = fastShaper })
	sid := testSID(16)
	hc, gc := fx.pair(t, sid, 4)

	const mib = 1 << 20
	patA := make([]byte, mib)
	patB := make([]byte, mib)
	rand.New(rand.NewSource(1)).Read(patA)
	rand.New(rand.NewSource(2)).Read(patB)
	const chunk = 64 << 10

	// host 发 patA（guest 应原样收到）、guest 发 patB（host 应原样收到）
	for i := 0; i < mib/chunk; i++ {
		hc.inject(append([]byte(nil), patA[i*chunk:(i+1)*chunk]...))
		gc.inject(append([]byte(nil), patB[i*chunk:(i+1)*chunk]...))
	}
	recvAt := func(c *fakeConn) []byte {
		var buf bytes.Buffer
		for _, w := range c.dataWrites() {
			buf.Write(w)
		}
		return buf.Bytes()
	}
	waitFor(t, 5*time.Second, func() bool { return len(recvAt(gc)) == mib && len(recvAt(hc)) == mib })
	if got := recvAt(gc); !bytes.Equal(got, patA) {
		t.Fatal("host→guest 1MiB 模式变形")
	}
	if got := recvAt(hc); !bytes.Equal(got, patB) {
		t.Fatal("guest→host 1MiB 模式变形")
	}
	for _, w := range gc.dataWrites() {
		if len(w) < MinDataMsgLen {
			t.Fatalf("relay→client 消息 %dB < 16B（G5 破约）", len(w))
		}
	}
	for _, w := range hc.dataWrites() {
		if len(w) < MinDataMsgLen {
			t.Fatalf("relay→client 消息 %dB < 16B（G5 破约）", len(w))
		}
	}
	// 计量四组合：{host,guest}×{ingress,egress} 各 1MiB
	for _, role := range []string{"host", "guest"} {
		for _, dir := range []string{DirIngress, DirEgress} {
			if got := fx.met.bytesFor(role, dir); got != mib {
				t.Fatalf("leg_bytes{%s,%s}=%d，应为 %d", role, dir, got, mib)
			}
		}
	}
}

// 用例 17（G5 边界 a）：首块 <16B 滞留——10B 不单独发，与后续 100B 合并为一条 110B 消息。
func TestHubG5TailMergeUnder16B(t *testing.T) {
	fx := newHubFixture(func(c *Config) { c.NewShaper = fastShaper })
	sid := testSID(17)
	hc, gc := fx.pair(t, sid, 4)

	hc.inject(bytes.Repeat([]byte{1}, 10)) // <16B：滞留
	hc.inject(bytes.Repeat([]byte{2}, 100))
	waitFor(t, schedWait, func() bool { return len(gc.dataWrites()) == 1 })
	writes := gc.dataWrites()
	if len(writes[0]) != 110 {
		t.Fatalf("合并消息 %dB，应为 110B（10+100 单条）", len(writes[0]))
	}
}

// 用例 18（G5 边界 b / 唯一例外）：流结束残余尾块原样 flush——10B 滞留块在客户端
// 干净关后以 10B 原样送达对端，随后对端收 1000。
func TestHubG5ResidualFlushAtStreamEnd(t *testing.T) {
	fx := newHubFixture(func(c *Config) { c.NewShaper = fastShaper })
	sid := testSID(18)
	hc, gc := fx.pair(t, sid, 4)

	hc.inject(bytes.Repeat([]byte{5}, 10)) // <16B 滞留
	waitFor(t, schedWait, func() bool { return fx.met.bytesFor("host", DirIngress) == 10 })
	hc.closeFromPeer(websocket.StatusNormalClosure)

	if rec := awaitClose(t, gc, schedWait); rec.code != websocket.StatusNormalClosure {
		t.Fatalf("对端 close code=%d，应为 1000", rec.code)
	}
	// close 已交换（finalizeLegs 等写泵落定后才发）⟹ 残余 flush 必已落定
	writes := gc.dataWrites()
	if len(writes) != 1 || len(writes[0]) != 10 {
		t.Fatalf("残余尾块应原样 flush 为单条 10B，实得 %v", writes)
	}
}

// 用例 20（teardown×G5 保序，2026-09-24 阶段 5 V5 缺陷修复回归钉）：干净关时对端
// 必须先收 10B 残余 Write、后收 Close(1000)——事件序错即红。旧实现 finalizeLegs
// 直发 close 与写泵残余 flush 并发竞争同一 conn，Close 先落则 Write 失败、尾块丢失
// （违反 G5 流结束 flush 例外的成立前提：对端先收全数据再收 close）。
func TestHubG5TailFlushOrderedBeforeCloseFrame(t *testing.T) {
	fx := newHubFixture(func(c *Config) { c.NewShaper = fastShaper })
	sid := testSID(20)
	hc, gc := fx.pair(t, sid, 4)

	hc.inject(bytes.Repeat([]byte{5}, 10)) // <16B：滞留写泵 carry
	waitFor(t, schedWait, func() bool { return fx.met.bytesFor("host", DirIngress) == 10 })
	hc.closeFromPeer(websocket.StatusNormalClosure)

	if rec := awaitClose(t, gc, schedWait); rec.code != websocket.StatusNormalClosure {
		t.Fatalf("对端 close code=%d，应为 1000", rec.code)
	}
	evs := gc.eventLog()
	if len(evs) < 2 {
		t.Fatalf("对端事件 %v 不足 2 条（应至少 write+close 各一）", evs)
	}
	last, prev := evs[len(evs)-1], evs[len(evs)-2]
	if last.kind != "close" || last.code != websocket.StatusNormalClosure {
		t.Fatalf("末位事件应 close(1000)，实得 %+v（全序 %v）", last, evs)
	}
	if prev.kind != "write" || prev.n != 10 {
		t.Fatalf("close 前一事件应 10B 残余 write，实得 %+v（全序 %v）", prev, evs)
	}
}

// ---------- 会话终局回调（SEC-05：每会话 ingress 字节计量 + OnSessionEnd 恰一次） ----------

// 用例 24（SEC-05/T2）：每会话 ingress 计量经 OnSessionEnd 上报。段 1 钉载荷正确性
// （SID 对、HostIn=3×L 精确写出、GuestIn=0——guest 不写）；重挂累计段钉 session 级
// 计数：host 断入 TOMBSTONE→同角色重挂（dead slot 可重挂语义，attachLocked slot 检查
// 只挡活腿）→再写 2 条→再断→重挂腿再断即刻 GC（SEC-S6）→HostIn=5×L——per-leg 计数
// 会把账劈成 3L/2L 两段，session 级累计不丢账。
func TestHubSessionEndStats(t *testing.T) {
	endCh := make(chan SessionEndStats, 4) // 缓冲=本测试会话数：多发的回调不被阻塞即暴露
	fx := newHubFixture(func(c *Config) {
		c.NewShaper = fastShaper
		c.OnSessionEnd = func(st SessionEndStats) { endCh <- st }
	})
	const L = 64 // 每条注入消息字节长：ingress 计数=单条 len 精确累计（断言值随之精确写出）

	// 段 1：host+guest 双腿挂载，host 写 3 条；断腿入 TOMBSTONE → grace GC 终局
	sid1 := testSID(101)
	hc1, _ := fx.pair(t, sid1, 4)
	for i := 0; i < 3; i++ {
		hc1.inject(bytes.Repeat([]byte{1}, L))
	}
	waitFor(t, schedWait, func() bool { return fx.met.bytesFor("host", DirIngress) == 3*L })
	hc1.injectErr(errors.New("boom"))
	waitFor(t, schedWait, func() bool { return fx.met.activeCount() == 0 }) // TOMBSTONE 已入
	fx.clk.Advance(fx.hub.cfg.ResumeGrace)                                  // grace 超时 → 会话 GC → 终局
	select {
	case st := <-endCh:
		if st.SID != sid1 || st.HostIn != 3*L || st.GuestIn != 0 {
			t.Fatalf("段 1 终局统计不符： %+v（应 {SID 对, %d, 0}——guest 不写）", st, 3*L)
		}
	case <-time.After(schedWait):
		t.Fatal("段 1：OnSessionEnd 未收到回调")
	}

	// 重挂累计段：host 写 3 条→断（TOMBSTONE）→同角色重挂→再写 2 条→再断→即刻 GC
	sid2 := testSID(102)
	hc2, _ := fx.pair(t, sid2, 4)
	for i := 0; i < 3; i++ {
		hc2.inject(bytes.Repeat([]byte{2}, L))
	}
	waitFor(t, schedWait, func() bool { return fx.met.bytesFor("host", DirIngress) == 6*L })
	hc2.injectErr(errors.New("boom"))
	waitFor(t, schedWait, func() bool { return fx.met.activeCount() == 0 })
	hc2b := newFakeConn("host2")
	fx.attach(t, sid2, relayticket.RoleHost, 4, hc2b) // dead slot 同角色重挂
	for i := 0; i < 2; i++ {
		hc2b.inject(bytes.Repeat([]byte{3}, L))
	}
	// 重挂腿的 ingress 仍入同一会话账（8L=段 1 的 3L+本段 3L+重挂 2L），再断收尾
	waitFor(t, schedWait, func() bool { return fx.met.bytesFor("host", DirIngress) == 8*L })
	hc2b.injectErr(errors.New("boom2"))
	waitFor(t, schedWait, func() bool { return fx.sessionCount() == 0 }) // SEC-S6：重挂腿再断即刻 GC
	select {
	case st := <-endCh:
		if st.SID != sid2 || st.HostIn != 5*L || st.GuestIn != 0 {
			t.Fatalf("重挂累计段终局统计不符： %+v（应 {SID 对, %d, 0}——session 级累计）", st, 5*L)
		}
	case <-time.After(schedWait):
		t.Fatal("重挂累计段：OnSessionEnd 未收到回调")
	}
	select { // 恰两会话各一次：第三枚回调即多余（非阻塞清点）
	case st := <-endCh:
		t.Fatalf("存在多余回调： %+v（应恰 2 次）", st)
	default:
	}
}

// 用例 25（SEC-05/T2）：CloseAll 与 expireTombstone 竞态（TOMBSTONE 会话上两 goroutine
// 起跑屏障并发触发）——OnSessionEnd 恰被调 1 次（首删方唯一 + endFired 兜底）。
func TestHubSessionEndExactlyOnce(t *testing.T) {
	var calls atomic.Int64
	fx := newHubFixture(func(c *Config) {
		c.NewShaper = fastShaper
		c.OnSessionEnd = func(SessionEndStats) { calls.Add(1) }
	})
	sid := testSID(103)
	hc, _ := fx.pair(t, sid, 4)
	hc.injectErr(errors.New("boom"))
	waitFor(t, schedWait, func() bool { return fx.met.activeCount() == 0 }) // TOMBSTONE（CloseAll 经 teardown 路由 expireTombstone，非旁路）
	s := fx.session(sid)
	if s == nil {
		t.Fatal("会话应仍在表（TOMBSTONE 未 GC）")
	}

	barrier := make(chan struct{})
	done := make(chan struct{}, 2)
	go func() { <-barrier; fx.hub.CloseAll(CodeServerShutdown, ReasonServerShutdown); done <- struct{}{} }()
	go func() { <-barrier; fx.hub.expireTombstone(s); done <- struct{}{} }()
	close(barrier)
	<-done
	<-done

	if n := calls.Load(); n != 1 {
		t.Fatalf("OnSessionEnd 被调 %d 次，应恰 1 次", n)
	}
	waitFor(t, schedWait, func() bool { return fx.sessionCount() == 0 })
}

// 用例 26（SEC-05/T2 回归保底）：OnSessionEnd=nil（零值）全流程无 panic——覆盖
// removeSession 两个调用面：干净关即刻 GC（teardown 面）与 TOMBSTONE grace GC
// （expireTombstone 面）。
func TestHubSessionEndNilConfig(t *testing.T) {
	fx := newHubFixture(nil) // OnSessionEnd 零值 nil=不回调
	sid := testSID(104)
	hc, _ := fx.pair(t, sid, 4)
	hc.inject(bytes.Repeat([]byte{1}, 64))
	waitFor(t, schedWait, func() bool { return fx.met.bytesFor("host", DirIngress) == 64 })
	hc.closeFromPeer(websocket.StatusNormalClosure) // 干净关即刻 GC
	waitFor(t, schedWait, func() bool { return fx.sessionCount() == 0 })

	sid2 := testSID(105)
	hc2, _ := fx.pair(t, sid2, 4)
	hc2.injectErr(errors.New("boom")) // TOMBSTONE
	waitFor(t, schedWait, func() bool { return fx.met.activeCount() == 0 })
	fx.clk.Advance(fx.hub.cfg.ResumeGrace) // grace GC
	waitFor(t, schedWait, func() bool { return fx.sessionCount() == 0 })
}

// ---------- 向量双吃（V1：Go 侧消费 T1 wire/vectors） ----------

// 用例 19：credit.json 逐向量 accept/reject + closecodes.json 全表与常量对齐。
func TestCreditCodecAgainstT1Vectors(t *testing.T) {
	raw, err := os.ReadFile("../../../wire/vectors/credit.json")
	if err != nil {
		t.Fatalf("读向量： %v", err)
	}
	var creditVecs []struct {
		Name   string `json:"name"`
		Hex    string `json:"hex"`
		Expect string `json:"expect"`
	}
	if err := json.Unmarshal(raw, &creditVecs); err != nil {
		t.Fatalf("解析 credit.json： %v", err)
	}
	if len(creditVecs) < 6 {
		t.Fatalf("credit 向量数 %d < 6", len(creditVecs))
	}
	knownValues := map[string]int64{
		"credit-v1-zero":      0,
		"credit-burst-4096kb": 4_194_304,
		"credit-initial-2mib": 2_097_152,
		"credit-u56-max":      1<<56 - 1,
	}
	for _, v := range creditVecs {
		b, err := hex.DecodeString(v.Hex)
		if err != nil {
			t.Fatalf("向量 %s hex 非法： %v", v.Name, err)
		}
		got, derr := decodeCredit(b)
		switch v.Expect {
		case "accept":
			if derr != nil {
				t.Fatalf("向量 %s 应 accept，decode err=%v", v.Name, derr)
			}
			if want, ok := knownValues[v.Name]; ok && got != want {
				t.Fatalf("向量 %s 解码 %d，应为 %d", v.Name, got, want)
			}
			if enc := encodeCredit(got); !bytes.Equal(enc[:], b) {
				t.Fatalf("向量 %s 编解码 round-trip 破约", v.Name)
			}
		case "reject":
			if derr == nil {
				t.Fatalf("向量 %s 应 reject，decode 得 %d", v.Name, got)
			}
		default:
			t.Fatalf("向量 %s expect=%q 非法", v.Name, v.Expect)
		}
	}

	raw, err = os.ReadFile("../../../wire/vectors/closecodes.json")
	if err != nil {
		t.Fatalf("读向量： %v", err)
	}
	var codeVecs []struct {
		Code int    `json:"code"`
		Name string `json:"name"`
		Hex  string `json:"hex"`
	}
	if err := json.Unmarshal(raw, &codeVecs); err != nil {
		t.Fatalf("解析 closecodes.json： %v", err)
	}
	registry := map[int]struct {
		name string
		code websocket.StatusCode
	}{
		4000: {ReasonCreditOverflow, CodeCreditOverflow},
		4001: {ReasonSlowConsumer, CodeSlowConsumer},
		4002: {ReasonPeerGone, CodePeerGone},
		4003: {ReasonSessionExpired, CodeSessionExpired},
		4004: {ReasonTicketInvalid, CodeTicketInvalid},
		4005: {ReasonSlotConflict, CodeSlotConflict},
		4006: {ReasonWaitPeerTimeout, CodeWaitPeerTimeout},
		4007: {ReasonServerShutdown, CodeServerShutdown},
		4008: {ReasonKeepaliveTimeout, CodeKeepaliveTimeout},
	}
	if len(codeVecs) != len(registry) {
		t.Fatalf("closecodes 向量数 %d != 注册表 %d（3.5 全表含 4008）", len(codeVecs), len(registry))
	}
	for _, v := range codeVecs {
		reg, ok := registry[v.Code]
		if !ok {
			t.Fatalf("向量含未注册 code=%d", v.Code)
		}
		if reg.code != websocket.StatusCode(v.Code) {
			t.Fatalf("常量 code=%d 与向量 %d 不一致", reg.code, v.Code)
		}
		if reg.name != v.Name {
			t.Fatalf("code=%d 名 %q != 向量 %q", v.Code, reg.name, v.Name)
		}
		hb, err := hex.DecodeString(v.Hex)
		if err != nil || len(hb) != 2 {
			t.Fatalf("code=%d hex=%q 非法（u16 大端 2 字节）", v.Code, v.Hex)
		}
		if int(hb[0])<<8|int(hb[1]) != v.Code {
			t.Fatalf("code=%d hex=%s 与大端编码不符", v.Code, v.Hex)
		}
	}
}
