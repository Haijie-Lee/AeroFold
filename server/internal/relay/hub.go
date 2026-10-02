// hub.go 承载 m2relay 会话数据面的会话中枢（U-M2-02 plan T3）：
//   - §3.3 生命周期状态机（WAIT_PEER/RELAYED/TOMBSTONE + attach 计数第 5 步在本层）
//   - leg 双腿泵：读泵（credit 扣减→有界池）/ 写泵（池→Shaper→对端，G5 切块规划；
//     teardown 的 close 帧由该腿写泵末位代发——数据→close 同 goroutine 结构保序）
//   - §3.4 CREDIT 记账与 GrantTick 授予泵体（litmus#6：T5 只挂 1s ticker 调用）
//   - §3.5 close code 注册表（含 4008）与 stall 先行于保活判死的时序解（G6/R1）
//   - Metrics 计量钩子经接口注入（装配归 T5，本包不 import prometheus）
//
// 可测性：WS 腿经 legConn 接口注入（fake conn 可编程）；时间源经 clock 接口注入
// （fake clock 断言 stall/wait-peer/grace 时序不 real-sleep）。
package relay

import (
	"context"
	"errors"
	"fmt"
	"sync"
	"sync/atomic"
	"time"

	"github.com/coder/websocket"

	"github.com/Haijie-Lee/AeroFold/server/internal/relayticket"
)

// §3.5 close code 注册表（relay→client；向量 wire/vectors/closecodes.json，hex=u16 大端）。
const (
	CodeCreditOverflow   websocket.StatusCode = 4000
	CodeSlowConsumer     websocket.StatusCode = 4001
	CodePeerGone         websocket.StatusCode = 4002
	CodeSessionExpired   websocket.StatusCode = 4003
	CodeTicketInvalid    websocket.StatusCode = 4004
	CodeSlotConflict     websocket.StatusCode = 4005
	CodeWaitPeerTimeout  websocket.StatusCode = 4006
	CodeServerShutdown   websocket.StatusCode = 4007
	CodeKeepaliveTimeout websocket.StatusCode = 4008
)

// metrics reason 取值域（§3.8：reason∈3.5 名 + normal + clean_peer）。
const (
	ReasonNormal           = "normal"
	ReasonCleanPeer        = "clean_peer"
	ReasonCreditOverflow   = "CREDIT_OVERFLOW"
	ReasonSlowConsumer     = "SLOW_CONSUMER"
	ReasonPeerGone         = "PEER_GONE"
	ReasonSessionExpired   = "SESSION_EXPIRED"
	ReasonTicketInvalid    = "TICKET_INVALID"
	ReasonSlotConflict     = "SLOT_CONFLICT"
	ReasonWaitPeerTimeout  = "WAIT_PEER_TIMEOUT"
	ReasonServerShutdown   = "SERVER_SHUTDOWN"
	ReasonKeepaliveTimeout = "KEEPALIVE_TIMEOUT"
)

// G5 帧区分不变量与 §3.1 消息上限。
const (
	// MinDataMsgLen relay→client 数据消息恒 ≥16B（写泵切块规划：尾块 <16B 滞留合并）；
	// 唯一例外=流结束残余尾块原样 flush（此时对端读循环已退出，无误判窗口）。
	MinDataMsgLen = 16
	// MaxMessageLen /pair 腿单消息上限 4MiB → SetReadLimit（§3.1）。
	MaxMessageLen = int64(4 << 20)
)

// 计量方向值（§3.8 leg_bytes_total{role,dir}）。
const (
	DirIngress = "ingress"
	DirEgress  = "egress"
)

// creditMax u56 编码域上界 2^56-1（§3.4）。
const creditMax = int64(1)<<56 - 1

// directWriteTimeout attach 链锁外补写 CREDIT 帧（首灌/topUp）的单帧实时上界：对端
// 停读时 Write 至多阻塞 2s 即放弃（写失败/超时=静默放弃，见 flushGrants 注释）。
const directWriteTimeout = 2 * time.Second

// grantWriteTimeout 授予泵单帧写上界 = 授予节拍（与 cmd/m2relay creditPumpInterval=1s
// 同值——8B 节拍常量不可跨包 import，此处镜像，改节拍须两处同步）：一条慢腿至多拖住
// 一拍即放弃，8B 帧超时丢弃无害，下拍重授（P1）。
const grantWriteTimeout = time.Second

// encodeCredit 编码 8 字节 CREDIT 帧 [0x01][credit:u56 big-endian]（§3.4；
// 向量 wire/vectors/credit.json：2MiB→0100000000200000）。n 钳到 [0, 2^56-1]。
func encodeCredit(n int64) [8]byte {
	if n < 0 {
		n = 0
	}
	if n > creditMax {
		n = creditMax
	}
	var f [8]byte
	f[0] = 0x01
	u := uint64(n)
	for i := 7; i >= 1; i-- {
		f[i] = byte(u)
		u >>= 8
	}
	return f
}

// decodeCredit 解码 CREDIT 帧：长度 !=8 或 ver !=0x01 拒绝（credit.json reject 向量口径）。
func decodeCredit(b []byte) (int64, error) {
	if len(b) != 8 {
		return 0, fmt.Errorf("relay: credit frame len %d != 8", len(b))
	}
	if b[0] != 0x01 {
		return 0, fmt.Errorf("relay: credit ver %#x != 0x01", b[0])
	}
	var u uint64
	for _, c := range b[1:] {
		u = u<<8 | uint64(c)
	}
	return int64(u), nil
}

// timer/clock 可注入时间源：生产用 realClock（time 包薄封装），测试用 fake clock
// 手动推进——stall/wait-peer/grace 时序断言零 real-sleep。
type timer interface {
	C() <-chan time.Time
	Stop() bool
	Reset(d time.Duration) bool
}

type clock interface {
	Now() time.Time
	NewTimer(d time.Duration) timer
}

type realClock struct{}

func (realClock) Now() time.Time                 { return time.Now() }
func (realClock) NewTimer(d time.Duration) timer { return realTimer{time.NewTimer(d)} }

type realTimer struct{ t *time.Timer }

func (t realTimer) C() <-chan time.Time        { return t.t.C }
func (t realTimer) Stop() bool                 { return t.t.Stop() }
func (t realTimer) Reset(d time.Duration) bool { return t.t.Reset(d) }

// legConn 是 *websocket.Conn 的窄面（方法签名逐字兼容，*websocket.Conn 直接满足，
// T5 零适配装配）；测试经此注入可编程 fake conn（注入数据帧/吞读/模拟断开）。
type legConn interface {
	Read(ctx context.Context) (websocket.MessageType, []byte, error)
	Write(ctx context.Context, typ websocket.MessageType, p []byte) error
	Ping(ctx context.Context) error
	Close(code websocket.StatusCode, reason string) error
	SetReadLimit(n int64)
}

// Metrics 计量钩子（§3.8）。Hub 只面向接口，prometheus 装配归 T5（测试用 fake 注入）。
type Metrics interface {
	// SessionActiveDelta gauge 增减：只计 WAIT_PEER+RELAYED（建会话 +1、离开两态 -1，
	// TOMBSTONE 不计——R2-RB8）。
	SessionActiveDelta(delta int)
	// SessionCreated counter：会话创建（host-first 建 WAIT_PEER 时）。
	SessionCreated()
	// SessionClosed counter{reason}：每会话收尾恰一次；reason∈3.5 名+normal+clean_peer。
	// attach 层拒绁（4003/4004/4005 无会话）不计数；进 TOMBSTONE 时计一次，grace GC 不重复。
	SessionClosed(reason string)
	// LegBytes counter{role,dir}：只计数据字节；CREDIT 帧不计（R1-RA12）。
	LegBytes(role, dir string, n int64)
	// ShaperWait counter seconds：写泵 shaper 等待累计（T8 断言 >0 的口径）。
	ShaperWait(d time.Duration)
	// CreditOverflow counter：4000 CREDIT_OVERFLOW 事件数。
	CreditOverflow()
}

type noopMetrics struct{}

func (noopMetrics) SessionActiveDelta(int)         {}
func (noopMetrics) SessionCreated()                {}
func (noopMetrics) SessionClosed(string)           {}
func (noopMetrics) LegBytes(string, string, int64) {}
func (noopMetrics) ShaperWait(time.Duration)       {}
func (noopMetrics) CreditOverflow()                {}

// SessionEndStats 会话终局统计快照（SEC-05，Config.OnSessionEnd 载荷）：HostIn/GuestIn
// 为该会话全部腿的 ingress 字节累计（session 级：tombstone 重挂换腿累计不丢账）。
type SessionEndStats struct {
	SID     string
	HostIn  int64
	GuestIn int64
}

// Config Hub 装配参数（§3.7 env 解析归 T5；默认值出厂 G9）。
type Config struct {
	TicketKey   []byte // HS256 验票 key（G4：不入日志/git）
	WaitPeer    time.Duration
	ResumeGrace time.Duration
	Stall       time.Duration
	PoolCap     int64 // 单腿池上界（字节）
	Burst       int64 // 首灌上界 min(Burst, PoolCap)（§3.4/R1-RA4）
	PingEvery   time.Duration
	PingWait    time.Duration
	RecvDead    time.Duration
	// GuestPairWait guest-first attach 查表落空的配对窗口上界：窗口内等 host 同 sid 建会
	// 信号（信号驱动，正常路径不付窗口），过窗仍无会话才按未知 sid 关 4003（§3.3
	// steady-state 口径不变）。真并发双腿 join!（conformance attach×2）下 guest 腿先于
	// host 建会到站是常态次序，窗口吸收该竞态；由 NewHub 归一（≤0 取默认）。
	GuestPairWait time.Duration
	NewShaper     func(now time.Time) *Shaper // 每腿每 RELAYED 一个实例（env 参数由 T5 闭包注入）
	Clock         clock
	Metrics       Metrics
	Logf          func(format string, args ...any)
	// OnSessionEnd 会话终局回调（SEC-05）：会话被首删方从表移除后、hub.mu/s.mu 均已
	// 释放的收尾路径上恰一次调用；nil=不回调（NewHub 构造链零改，零值即 nil）。
	// 回调内禁再入 Hub 方法——收尾链被回调内的 Hub 调用阻塞即全链自锁死（P0-2 同型）。
	OnSessionEnd func(SessionEndStats)
}

// DefaultConfig §3.7 出厂默认：WAIT_PEER=120s、GRACE=60s、STALL=15s、POOL_CAP=2MiB、
// BURST=4MiB、保活 15s/10s/入站断流 30s 判死、配对窗口 2s（≫ join! 双腿到站毫秒级
// 抖动，≪ 客户端 10s 握手超时——过窗 4003 不触雷）。
func DefaultConfig(ticketKey []byte) Config {
	return Config{
		TicketKey:     ticketKey,
		WaitPeer:      120 * time.Second,
		ResumeGrace:   60 * time.Second,
		Stall:         15 * time.Second,
		PoolCap:       2048 * 1024,
		Burst:         DefaultBurstKB * 1024,
		PingEvery:     15 * time.Second,
		PingWait:      10 * time.Second,
		RecvDead:      30 * time.Second,
		GuestPairWait: 2 * time.Second,
		NewShaper:     DefaultShaper,
		Clock:         realClock{},
	}
}

// Hub 会话中枢：sid → session 内存表（C3 零存储：重启即清空，全部 attach 得 4003）。
type Hub struct {
	cfg Config

	mu       sync.Mutex
	sessions map[string]*session
	// pairWaits guest-first 落空停靠队列（配对窗口；Attach/newSession 均持 mu 读写）。
	// 只做建会 wakeup 信号，不携带会话指针——唤醒方一律重查表取现状（信号与超时/GC
	// 的竞争统一收敛在 waitSessionLocked 返回前的最终查表）。
	pairWaits map[string][]chan struct{}
}

// maxPairWaitsPerSID SEC-S5 后半（SEC-04）：guest-first 停靠 per-sid 上限——同 sid
// 票重放可无限造停靠 goroutine（GuestPairWait 窗内）；正常面（同票竞速）≤2，4 即封顶。
// 超限即时按未知 sid 处置（与窗口超时同路径零新关码）。
const maxPairWaitsPerSID = 4

// NewHub 构造 Hub；nil Metrics/Clock/NewShaper 落出厂默认；GuestPairWait ≤0 归一默认
// （零值 Config 直连 NewHub 时窗口不消失——停靠永不超时比即时 4003 危险得多）。
func NewHub(cfg Config) *Hub {
	if cfg.Metrics == nil {
		cfg.Metrics = noopMetrics{}
	}
	if cfg.Clock == nil {
		cfg.Clock = realClock{}
	}
	if cfg.NewShaper == nil {
		cfg.NewShaper = DefaultShaper
	}
	if cfg.GuestPairWait <= 0 {
		cfg.GuestPairWait = 2 * time.Second
	}
	return &Hub{cfg: cfg, sessions: make(map[string]*session), pairWaits: make(map[string][]chan struct{})}
}

func (h *Hub) logf(format string, args ...any) {
	if h.cfg.Logf != nil {
		h.cfg.Logf(format, args...)
	}
}

// removeSession 删表并收集会话终局统计（SEC-05）。cur==s 判首删方：仅首次删除方返回
// 非 nil 快照（nil=会话已不在表——重复收尾，或 sid 已被换新会话占用）。G5 约束：返回
// 时 hub.mu 已释放，OnSessionEnd 只得由调用方在此后触发，且回调内禁再入 Hub 方法
// （锁外副作用位置模式，同 Attach 的 flushGrants）。
func (h *Hub) removeSession(s *session) *SessionEndStats {
	h.mu.Lock()
	var st *SessionEndStats
	if cur, ok := h.sessions[s.sid]; ok && cur == s && !s.endFired {
		delete(h.sessions, s.sid)
		s.endFired = true
		st = &SessionEndStats{SID: s.sid, HostIn: s.hostIn.Load(), GuestIn: s.guestIn.Load()}
	}
	h.mu.Unlock()
	return st
}

// AttachResult 受理结果。OK=false 时 Hub 已对 conn 发送对应 close 并完成收尾；
// OK=true 时 Done 在该腿完全落定（泵退出、close 交换完成）后关闭——T5 处理器据
// 此挂起/返回并出 conn 日志。
type AttachResult struct {
	OK   bool
	SID  string
	Role string
	Done <-chan struct{}
}

var closedDone = func() <-chan struct{} {
	c := make(chan struct{})
	close(c)
	return c
}()

// Attach 受理一条 WS 腿（§3.3 状态机唯一入口；重挂同走此口——干净关/TOMBSTONE
// 语义由状态机区分，不设独立 Reattach 方法）。
// 票据校验（T2 Verify 前四步）在此完成：ErrExpired→4003、ErrInvalid→4004；
// 第 5 步 attach 计数在本层（§3.2）：超 max_attach→4005。
func (h *Hub) Attach(token string, conn legConn) AttachResult {
	claims, err := relayticket.Verify(h.cfg.TicketKey, token)
	if err != nil {
		code, reason := CodeTicketInvalid, ReasonTicketInvalid
		if errors.Is(err, relayticket.ErrExpired) {
			code, reason = CodeSessionExpired, ReasonSessionExpired
		}
		_ = conn.Close(code, reason)
		// 验签失败的 claims 不可信：不落 sid/role（G4）
		h.logf("pair reject close=%s", reason)
		return AttachResult{Done: closedDone}
	}
	if claims.MaxAttach < 1 {
		_ = conn.Close(CodeSlotConflict, ReasonSlotConflict)
		h.logf("pair reject close=%s", ReasonSlotConflict)
		return AttachResult{Done: closedDone}
	}
	conn.SetReadLimit(MaxMessageLen)

	h.mu.Lock()
	s := h.sessions[claims.SID]
	if s == nil {
		if claims.Role != relayticket.RoleHost {
			// guest-first / 进程重启后旧票（§3.3）：host 先到才建会话。落空不即刻拒——
			// 真并发双腿 join! 下 guest 腿先于 host 建会到站会误判「未知 sid」（2026-09-24
			// ECS 生产回归：guest 4003 而会话滞留 WAIT_PEER）。停靠配对窗口等建会信号，
			// 过窗仍无才按未知 sid 处置（用例 2/3 守门）。
			s = h.waitSessionLocked(claims.SID)
			if s == nil {
				h.mu.Unlock()
				_ = conn.Close(CodeSessionExpired, ReasonSessionExpired)
				h.logf("pair reject close=%s", ReasonSessionExpired)
				return AttachResult{Done: closedDone}
			}
		} else {
			s = h.newSession(claims.SID)
		}
	}
	res, expire, pending := h.attachLocked(s, claims, conn)
	h.mu.Unlock()
	if expire {
		h.expireTombstone(s)
	}
	// CREDIT 帧补写点（首灌/topUp）：此刻 hub.mu 与 s.mu 均已释放——P0-2 不变量
	// 「不得持锁写 conn」由调用位置机械保证，不依赖 flushGrants 自律
	h.flushGrants(pending)
	return res
}

// attachLocked 状态机分派（要求持有 hub.mu；锁内做状态迁移，锁外做 conn close 与 GC）。
// expire=true 表示 TOMBSTONE 会话因 max_attach 耗尽需即刻 GC（锁外执行防锁序反转）。
// pending 返回待补写的 CREDIT 帧：锁内只记账，帧本体经 Attach 在两锁释放后限时写出
// （P0-2：不得持 hub.mu/s.mu 写 conn——对端停读会楔死全链）。
func (h *Hub) attachLocked(s *session, claims relayticket.Claims, conn legConn) (AttachResult, bool, []pendingGrant) {
	s.mu.Lock()
	reject := func(code websocket.StatusCode, reason string) AttachResult {
		s.mu.Unlock()
		_ = conn.Close(code, reason)
		h.logf("pair reject sid=%.8s role=%s close=%s", s.sid, claims.Role, reason)
		// P0-1：Done 必须非 nil——handlePair 对 !OK 走 <-res.Done，nil channel 即永挂
		return AttachResult{SID: s.sid, Role: claims.Role, Done: closedDone}
	}
	slot := s.legOf(claims.Role)
	if slot != nil && !slot.dead.Load() {
		// 该 role 的腿仍在途：WAIT_PEER host 重复 / RELAYED 双腿 / TOMBSTONE 已重挂腿（R2-RB12）
		return reject(CodeSlotConflict, ReasonSlotConflict), false, nil
	}
	if !s.consumeAttachLocked(claims.Role, claims.MaxAttach) {
		expire := s.state == stateTombstone
		return reject(CodeSlotConflict, ReasonSlotConflict), expire, nil
	}
	if s.state == stateGone {
		// 与 GC 输掉竞态的极窄窗：按未知会话处置（客户端回信令面重取票，§3.3 重启同口径）
		return reject(CodeSessionExpired, ReasonSessionExpired), false, nil
	}

	lg := h.newLeg(s, claims.Role, conn)
	s.setLeg(claims.Role, lg)
	var pending []pendingGrant
	// 首灌帧只记账不写（P0-2）：锁外补写，顺序仍先于 Attach 返回
	pending = append(pending, pendingGrant{lg: lg, n: lg.creditLeft})
	switch s.state {
	case stateWaitPeer:
		if claims.Role == relayticket.RoleGuest {
			// 双腿齐：双向管道+CREDIT 起灌+shaper 生效（§3.3）
			pending = append(pending, h.enterRelayedLocked(s)...)
		} else {
			// host 先到：挂 wait-peer 定时器（超时→host 4006+GC）
			s.waitPeerTimer = h.cfg.Clock.NewTimer(h.cfg.WaitPeer)
			go h.waitPeerWatch(s, s.waitPeerTimer)
		}
	case stateTombstone:
		// grace 内凭原票重挂；两腿都到齐即重新 RELAYED（新 E2E 握手、重爬坡）
		if s.host != nil && s.guest != nil && !s.host.dead.Load() && !s.guest.dead.Load() {
			pending = append(pending, h.enterRelayedLocked(s)...)
		}
	default: // stateRelayed：双腿恒在途（slot 检查已挡），到此为内部不变量破——防御关
		return reject(CodeSlotConflict, ReasonSlotConflict), false, nil
	}
	h.logf("session sid=%.8s attach role=%s", s.sid, claims.Role)
	s.mu.Unlock()
	return AttachResult{OK: true, SID: s.sid, Role: claims.Role, Done: lg.done}, false, pending
}

// pendingGrant 锁内记账、锁外补写的 CREDIT 帧（attach 链专用：首灌额或 topUp 差额）。
type pendingGrant struct {
	lg *leg
	n  int64
}

// flushGrants attach 链 CREDIT 帧锁外补写点（首灌 + enterRelayed topUp 差额，≤2MiB）。
// 不变量：不得持 hub.mu/s.mu 写 conn（本函数由 Attach 在两锁全部释放后调用）——持锁
// 直写会让对端停读的单腿把 teardown/keepalive/CloseAll 全链楔死=自锁死（P0-2 根因）。
// 每帧限时 directWriteTimeout：写失败/超时=静默放弃——客户端 credit=0 由其看门狗/
// 重挂兜底，服务端记账已在锁内完成，下拍 GrantTick 不受影响；首灌丢失可接受，不得
// 为补发引入新并发面。
func (h *Hub) flushGrants(pending []pendingGrant) {
	for _, pg := range pending {
		if pg.lg.ctx.Err() != nil {
			continue // 腿已收尾
		}
		f := encodeCredit(pg.n)
		wctx, wcancel := context.WithTimeout(context.Background(), directWriteTimeout)
		_ = pg.lg.conn.Write(wctx, websocket.MessageBinary, f[:])
		wcancel()
	}
}

// CloseAll 优雅停机广播（T5 消费）：全部在途腿（WAIT_PEER+RELAYED）收 code/REASON，
// 会话即刻 GC——同 §3.3 干净关口径，不进 TOMBSTONE。CloseAll 对 TOMBSTONE 态会话
// 走 teardown 判别（SEC-04）：cause=nil→非 passive→即刻 GC；半程重挂腿收 close 码
// 而非 4007——基线孤儿腿严格改善（KI-031 顺修）。
func (h *Hub) CloseAll(code websocket.StatusCode, reason string) {
	h.mu.Lock()
	ss := make([]*session, 0, len(h.sessions))
	for _, s := range h.sessions {
		ss = append(ss, s)
	}
	h.mu.Unlock()
	for _, s := range ss {
		h.teardown(s, teardownGone, nil, code, reason)
	}
}

// GrantTick CREDIT 授予泵体（litmus#6：T5 每 1s 挂 ticker 调用，泵体唯一真源在此）。
// 每腿授予 = 对端腿 shaper Rate(t)×1s（下限 0；不耗桶 token——桶 token 只归写泵消费，
// R1-RA5）；8 字节帧 §3.4。0 值授予照发（Rust 侧空闲看门狗依赖「每 1s 一帧」节拍，
// R2-RB13：8B 帧不重置其看门狗）。
func (h *Hub) GrantTick() {
	now := h.cfg.Clock.Now()
	type grantJob struct{ lg, peer *leg }
	var jobs []grantJob
	// 锁内只做快照：conn.Write 可能因客户端停读而阻塞，不得持 hub.mu/s.mu 写
	h.mu.Lock()
	for _, s := range h.sessions {
		s.mu.Lock()
		if s.state == stateRelayed && s.host != nil && s.guest != nil &&
			s.host.shaper != nil && s.guest.shaper != nil {
			jobs = append(jobs, grantJob{s.host, s.guest}, grantJob{s.guest, s.host})
		}
		s.mu.Unlock()
	}
	h.mu.Unlock()
	for _, j := range jobs {
		if j.lg.ctx.Err() != nil {
			continue // 会话已收尾
		}
		grant := j.peer.shaper.Rate(now) // B/s×1s；Rate 恒 ≥0
		j.lg.addCredit(grant)
		f := encodeCredit(grant)
		// CREDIT 帧不计入 LegBytes（R1-RA12）；不得持 hub.mu/s.mu 写 conn（本函数
		// 只在锁外快照后调用）。限时=一拍（grantWriteTimeout）：慢腿 job 至多拖住一拍
		// 即放弃，8B 帧超时丢弃无害，下拍重授——P1：串行 Background 写曾让单条慢腿
		// 拖停全泵直至 stall 自愈（最坏 ~45-50s），泵内其余腿的授予被连带扣住
		wctx, wcancel := context.WithTimeout(context.Background(), grantWriteTimeout)
		_ = j.lg.conn.Write(wctx, websocket.MessageBinary, f[:])
		wcancel()
	}
}

// ---------- session / 状态机 ----------

type sessState int

const (
	stateWaitPeer sessState = iota
	stateRelayed
	stateTombstone
	stateGone
)

type session struct {
	hub    *Hub
	sid    string
	ctx    context.Context
	cancel context.CancelFunc

	mu            sync.Mutex
	state         sessState
	host          *leg
	guest         *leg
	hostAttaches  int
	guestAttaches int
	waitPeerTimer timer
	graceTimer    timer

	// SEC-05 每会话 ingress 字节计量：session 级而非 per-leg——tombstone 重挂换新腿
	// 会丢每腿账（彩排裁定）。读泵各 goroutine 并发 Add，removeSession 快照读，atomic 免锁。
	hostIn  atomic.Int64
	guestIn atomic.Int64
	// endFired 恰一次兜底位：map 首删（cur==s）已保证唯一删除方，此位为第二道保险；
	// 只在 removeSession 的 hub.mu 临界区内读写（hub.mu 即其守卫锁）。
	endFired bool
}

func (h *Hub) newSession(sid string) *session {
	ctx, cancel := context.WithCancel(context.Background())
	s := &session{hub: h, sid: sid, ctx: ctx, cancel: cancel}
	h.sessions[sid] = s
	// 唤醒停靠中的 guest-first attach（配对窗口；要求持 h.mu，故 waiter 必在窗口内）。
	// ch 缓冲 1 恒非阻塞：waiter 已被信号/超时唤醒并自摘后不在队列，投递不发生。
	if ws, ok := h.pairWaits[sid]; ok {
		delete(h.pairWaits, sid)
		for _, ch := range ws {
			ch <- struct{}{}
		}
	}
	h.cfg.Metrics.SessionCreated()
	h.cfg.Metrics.SessionActiveDelta(1)
	return s
}

// waitSessionLocked guest-first 落空停靠：等 host 同 sid 建会信号（信号驱动，正常路径
// μs 级醒来配对），窗口过仍无会话返回 nil（调用方按未知 sid 关 4003）；per-sid 停靠数
// 达 maxPairWaitsPerSID 即不再挂牌、即时返回 nil（同 sid 票重放停靠面封顶，SEC-04）。
// 调用与返回均持 h.mu；停靠期间必须放锁——host 建会要拿同一把锁，持锁等信号即自锁死。
// 定时器走注入 clock：测试推 fake clock 即确定性过窗，生产 realClock 实时上界。先建窗
// 后挂牌：观察方（用例 2/3 的 pairWaitCount 锚）见到 waiter 即定时器必已注册，Advance
// 不会早于建窗。信号与超时/GC 的竞争统一收敛于返回前最终查表（会话在则用，不在则
// 4003；stateGone 等表内遗留态由 attachLocked 既有分支处置）。
func (h *Hub) waitSessionLocked(sid string) *session {
	h.mu.Unlock()
	wt := h.cfg.Clock.NewTimer(h.cfg.GuestPairWait)
	ch := make(chan struct{}, 1)
	h.mu.Lock()
	if len(h.pairWaits[sid]) >= maxPairWaitsPerSID {
		// SEC-S5 后半（SEC-04）：同 sid 票重放造出的第 5+ 个停靠即时按未知 sid 处置
		//（返回 nil → 调用方 Attach 走既有 4003 路径，与窗口超时同路径零新关码）。
		// 形态 (a)：wt.Stop() 后持锁落 return h.sessions[sid]（超限时 sessions 通常
		// 无此 sid；transient 窗——第 5 guest 读 nil 后 host 建会——可返回非 nil，
		// 调用方 Attach 分流语义等价，返回真值即正确）——「返回时持 mu」契约零改、
		// 不新增解锁点；显式解锁再返回会让调用方随后的 h.mu.Unlock() 双解 panic。
		wt.Stop()
		return h.sessions[sid]
	}
	h.pairWaits[sid] = append(h.pairWaits[sid], ch)
	// 挂牌与查表同临界区：建会信号恰落在上个放锁~挂牌间隙时这里直接看到会话，免付整窗
	s := h.sessions[sid]
	h.mu.Unlock()
	if s == nil {
		select {
		case <-ch:
		case <-wt.C():
		}
	}
	wt.Stop()
	h.mu.Lock()
	if ls, ok := h.pairWaits[sid]; ok { // 自摘：含早退路径遗留 waiter（晚到信号落空无害）
		for i, c := range ls {
			if c == ch {
				h.pairWaits[sid] = append(ls[:i], ls[i+1:]...)
				break
			}
		}
		if len(h.pairWaits[sid]) == 0 {
			delete(h.pairWaits, sid)
		}
	}
	return h.sessions[sid]
}

func (s *session) legOf(role string) *leg {
	if role == relayticket.RoleHost {
		return s.host
	}
	return s.guest
}

func (s *session) setLeg(role string, lg *leg) {
	if role == relayticket.RoleHost {
		s.host = lg
		return
	}
	s.guest = lg
}

// consumeAttachLocked 第 5 步 attach 计数（per-role：< 票 max_attach 才放行，§3.2）。
func (s *session) consumeAttachLocked(role string, maxAttach int) bool {
	if role == relayticket.RoleHost {
		if s.hostAttaches >= maxAttach {
			return false
		}
		s.hostAttaches++
		return true
	}
	if s.guestAttaches >= maxAttach {
		return false
	}
	s.guestAttaches++
	return true
}

func (s *session) stopTimersLocked() {
	if s.waitPeerTimer != nil {
		s.waitPeerTimer.Stop()
		s.waitPeerTimer = nil
	}
	if s.graceTimer != nil {
		s.graceTimer.Stop()
		s.graceTimer = nil
	}
}

type teardownKind int

const (
	teardownTombstone teardownKind = iota // 非正常断：对端 4002 + 进 TOMBSTONE 等重挂
	teardownClean                         // 干净关（客户端 1000/1001）：对端 1000 + 即刻 GC（R2-RB8）
	teardownGone                          // 即刻 GC 无 TOMBSTONE：wait-peer 超时 / 保活死于 WAIT_PEER / 停机广播
)

type legClose struct {
	lg     *leg
	code   websocket.StatusCode
	reason string
}

// teardown 会话收尾唯一入口（幂等：state 迁移锁内判一次）。cause=nil 表示双腿同因
// （stall 双腿 4001 / 停机双腿 4007）；cause!=nil 时 code=0 表示该腿 conn 已死不发送。
func (h *Hub) teardown(s *session, kind teardownKind, cause *leg, code websocket.StatusCode, reason string) {
	s.mu.Lock()
	if s.state == stateTombstone {
		// SEC-S6（SEC-04）：半程重挂腿再断——旧早退分支不置 dead/不清 slot：同 role
		// 重挂恒 4005、僵尸腿骗 attach 双腿判据假入 RELAYED。判别（裁定 R1，实跑
		// 证伪无差别路由后立）：cause.dead=true = 原 teardown 已置死的旧腿陪葬收尾
		//（read 泵收 4002 后再入——grace 窗必须保住，用例 7 回归钉）；否则（新腿
		// 真断 dead=false / cause=nil 防御路径 :1025）= 活腿全员亡——路由
		// expireTombstone 即刻 GC。锁外触发（与 Attach:323 同序防锁序反转）；
		// metrics 已在进 TOMBSTONE 时计过。
		passive := cause != nil && cause.dead.Load()
		s.mu.Unlock()
		if !passive {
			h.expireTombstone(s)
		}
		return
	}
	if s.state != stateWaitPeer && s.state != stateRelayed {
		s.mu.Unlock()
		return
	}
	host, guest := s.host, s.guest
	legs := make([]*leg, 0, 2)
	for _, lg := range []*leg{host, guest} {
		if lg == nil {
			continue
		}
		legs = append(legs, lg)
		lg.dead.Store(true)
		// 刻意不在此处 cancel leg ctx：coder/websocket 对 Read/Write ctx 取消的处置是
		// Abrupt close（conn.go setupReadTimeout/setupWriteTimeout 的 AfterFunc c.close()，
		// TCP FIN 无 close 帧）——cancel 先行会让 close code 永远到不了客户端（U-M2-02
		// T5 真 conn 实测：客户端只见 EOF）。leg ctx 停泵统一下沉到 finalizeLegs：close
		// 帧落地之后再 cancel。关池与写泵 ctx 的 cancel 在下方收编段（close 意图投递
		// 之后，顺序不可换）。
	}
	var grace timer
	if kind == teardownTombstone && s.state == stateRelayed {
		// 仅 RELAYED 进 TOMBSTONE（WAIT_PEER 无对端可恢复，直接 GC——同 wait-peer 口径）。
		// s.ctx 刻意不 cancel：graceWatch 挂其上等宽限期，重挂半程的新腿也派生自它
		s.state = stateTombstone
		grace = h.cfg.Clock.NewTimer(h.cfg.ResumeGrace)
		s.graceTimer = grace
	} else {
		s.state = stateGone
		// s.cancel 下沉到 finalizeLegs（同上：先 close 帧、后停 ctx）
	}
	if s.waitPeerTimer != nil {
		s.waitPeerTimer.Stop()
		s.waitPeerTimer = nil
	}
	peerOf := func(lg *leg) *leg {
		if lg == host {
			return guest
		}
		return host
	}
	var closings []legClose
	switch {
	case cause == nil: // 双腿同因
		for _, lg := range []*leg{host, guest} {
			if lg != nil {
				closings = append(closings, legClose{lg, code, reason})
			}
		}
	case kind == teardownClean: // 对端 1000/clean_peer（§3.3 R2-RB8）
		if p := peerOf(cause); p != nil {
			closings = append(closings, legClose{p, websocket.StatusNormalClosure, ReasonCleanPeer})
		}
	case kind == teardownGone: // 单腿在途（WAIT_PEER）判死
		closings = append(closings, legClose{cause, code, reason})
	default: // tombstone：cause 得 code（0=不发），对端 4002 PEER_GONE
		if code != 0 {
			closings = append(closings, legClose{cause, code, reason})
		}
		if p := peerOf(cause); p != nil {
			closings = append(closings, legClose{p, CodePeerGone, ReasonPeerGone})
		}
	}
	// 收编（两段式，段间顺序不可换）：①对全部有泵腿投递 close 意图——写泵排空池
	// 存货+carry 残余后由泵末位代发 close 帧，数据→close 同 goroutine 结构保序（G5
	// 尾块例外成立前提；2026-09-24 阶段 5 V5：旧直发与写泵残余 flush 并发竞争同一
	// conn，Close 先落则尾块丢失）。无泵腿（WAIT_PEER 等）留 finalizeLegs 直发。
	// ②再统一关池+停泵 ctx。两段不可交错：泵与池交叉（guest 泵阻塞在 host 池上），
	// 边投边关会让先关的池提前唤醒对腿泵，抢在其意图投递前退出——意图孤儿、close
	// 永不到达（2026-09-24 用例 11 实证）。投递全部先于关池，泵退出循环时意图必已
	// 就位。pumpCancel 只解阻塞泵的 Wait/pop，不触碰 conn（与 leg ctx 不同）。
	intents := make(map[*leg]legClose, len(closings))
	for _, lc := range closings {
		if lc.code != 0 { // code=0 = 该腿 conn 已死，无帧可发
			intents[lc.lg] = lc
		}
	}
	direct := make([]legClose, 0, len(closings))
	for _, lg := range legs {
		if lc, ok := intents[lg]; ok {
			if lg.shaper != nil {
				lg.depositClose(lc)
			} else {
				direct = append(direct, lc)
			}
		}
	}
	for _, lg := range legs {
		lg.pool.close()
		if lg.pumpCancel != nil {
			lg.pumpCancel()
		}
	}
	gone := s.state == stateGone
	s.mu.Unlock()

	// gauge 只计 WAIT_PEER+RELAYED：离开两态即 -1（TOMBSTONE 不计，R2-RB8）
	h.cfg.Metrics.SessionActiveDelta(-1)
	h.cfg.Metrics.SessionClosed(reason)
	h.logf("session sid=%.8s closed reason=%s", s.sid, reason)
	if gone {
		// OnSessionEnd 锁外触发：此刻 s.mu（上方收编段末已释）与 hub.mu（removeSession
		// 内自持自放）均已释放——G5；st=nil（非首删方）不回调
		if st := h.removeSession(s); st != nil && h.cfg.OnSessionEnd != nil {
			h.cfg.OnSessionEnd(*st)
		}
	}
	if grace != nil {
		go h.graceWatch(s, grace)
	}
	// s.cancel 的决定在此刻做出（状态已定）：TOMBSTONE 会话必须保住 s.ctx——graceWatch
	// 挂其上等宽限期、grace 内重挂的新腿也派生自它；其余（即刻 GC）才随 finalizeLegs 终结
	go h.finalizeLegs(s, kind != teardownTombstone, legs, direct)
}

// finalizeLegs 腿收尾唯一出口。顺序不可换：有泵腿的 close 帧已由写泵末位代发
// （teardown 收编段——直发会与写泵残余 flush 并发竞争同一 conn），此处先有界等写泵
// 退出（awaitWritePumps：病态未退才兜底强关），再对无泵腿直发 close 帧（此刻 conn
// 尚活着、尚无任何 leg cancel——§3.5 close code 注册表因此才可达客户端），最后
// cancel 兜底停掉池外残余（保活定时器、挂起的 Ping 等）；Close 本身会解除该腿
// Read/Ping 阻塞，不依赖 cancel。cancelSession=true 时终结会话 ctx（即刻 GC 类收尾）；
// TOMBSTONE 收尾传 false——graceWatch 与重挂新腿都挂在 s.ctx 上。最后等全部腿（含
// 未获 close 帧的死腿——对端先断者）泵落定才关 done：/pair handler 挂在 done 上，
// 漏关任意一腿都会让它永挂（也拖死 srv.Shutdown 的 drain）。
func (h *Hub) finalizeLegs(s *session, cancelSession bool, legs []*leg, direct []legClose) {
	h.awaitWritePumps(legs)
	for _, lc := range direct {
		if lc.code != 0 { // code=0 = 该腿 conn 已死，无帧可发（语义同原实现）
			_ = lc.lg.conn.Close(lc.code, lc.reason)
		}
	}
	if cancelSession {
		s.cancel()
	}
	for _, lg := range legs {
		lg.cancel()
	}
	for _, lg := range legs {
		lg.wg.Wait()
	}
	for _, lg := range legs {
		close(lg.done)
	}
}

// pumpDrainWindow finalizeLegs 等写泵末位代发 close 的实时窗口上界。正常路径泵在池关
// 后 μs 级退出（awaitWritePumps 即刻返回，不付窗口）；超时=泵病态（如 conn 写挂死）。
// 独立常量：生产侧自有界限，不复用测试侧 schedWait。
const pumpDrainWindow = 5 * time.Second

// awaitWritePumps 有界等待各腿写泵退出。超时兜底=旧实现「finalizeLegs 直发 close」
// 语义：意图仍在（泵未取走）则按意图码直发；随后强关 conn 解除泵可能挂死的写（泵的
// 写败路径自会无害退场）。takeClose 恰一次语义保证泵与兜底不双发同一意图帧；真库
// conn.Close 二次调用仅报错不发帧，fake 仅病态路径可达此处。
func (h *Hub) awaitWritePumps(legs []*leg) {
	for _, lg := range legs {
		if lg.shaper == nil {
			continue // 无泵腿：无 pumpDone 可等（close 由直发路径处理）
		}
		select {
		case <-lg.pumpDone:
		case <-time.After(pumpDrainWindow):
			if ci := lg.takeClose(); ci != nil {
				_ = lg.conn.Close(ci.code, ci.reason)
			} else {
				_ = lg.conn.Close(CodePeerGone, ReasonPeerGone)
			}
		}
	}
}

// graceWatch TOMBSTONE 宽限期守卫：超时 → 会话 GC（§3.3）。
func (h *Hub) graceWatch(s *session, gr timer) {
	defer gr.Stop()
	select {
	case <-s.ctx.Done():
		return
	case <-gr.C():
	}
	h.expireTombstone(s)
}

// expireTombstone 终结 TOMBSTONE 会话（grace 超时 / max_attach 耗尽，§3.3）。
// close_total/active 已在进 TOMBSTONE 时计过：不重复计数；grace 内半程重挂的在途
// 腿按「对端永不回归」关 4002。返回 false=会话已不处于 TOMBSTONE（重挂/已 GC）。
func (h *Hub) expireTombstone(s *session) bool {
	s.mu.Lock()
	if s.state != stateTombstone {
		s.mu.Unlock()
		return false
	}
	s.state = stateGone
	var legs []*leg
	var closings []legClose
	for _, lg := range []*leg{s.host, s.guest} {
		if lg == nil || lg.dead.Load() {
			continue
		}
		lg.dead.Store(true)
		legs = append(legs, lg)
		lc := legClose{lg, CodePeerGone, ReasonPeerGone}
		if lg.shaper != nil {
			// 防御对齐 teardown 收编段：TOMBSTONE 在途腿理论无写泵（双腿到齐即离开
			// TOMBSTONE）；若配置演进出了泵，同走投递路径保住「尾块先于 close」不变量
			lg.depositClose(lc)
		} else {
			closings = append(closings, lc)
		}
		lg.pool.close()
		if lg.pumpCancel != nil {
			lg.pumpCancel()
		}
	}
	s.stopTimersLocked()
	s.mu.Unlock()
	// OnSessionEnd 锁外触发：s.mu 已于上方释放、hub.mu 随 removeSession 自持自放——G5
	if st := h.removeSession(s); st != nil && h.cfg.OnSessionEnd != nil {
		h.cfg.OnSessionEnd(*st)
	}
	go h.finalizeLegs(s, true, legs, closings)
	return true
}

// waitPeerWatch WAIT_PEER 超时（§3.3）：host 关 4006，会话 GC（无对端不进 TOMBSTONE）。
func (h *Hub) waitPeerWatch(s *session, wt timer) {
	defer wt.Stop()
	select {
	case <-s.ctx.Done():
		return
	case <-wt.C():
	}
	h.teardown(s, teardownGone, nil, CodeWaitPeerTimeout, ReasonWaitPeerTimeout)
}

// ---------- leg ----------

// leg 一条 WS 腿。池语义：本腿入站、待写给对端的数据（上界 PoolCap，满→push 阻塞
// =对违例者背压）；creditLeft 是本腿可发送累计余额（中继侧镜像客户端「累计授予-
// 累计发送」模型，§3.4）。
type leg struct {
	hub    *Hub
	sess   *session
	role   string
	conn   legConn
	ctx    context.Context
	cancel context.CancelFunc

	pool   *pool   // 本腿入站待转发队列
	shaper *Shaper // 整形「写入本腿」的流量；enterRelayed 时创建（litmus#1：t=0=RELAYED 时刻）

	creditMu   sync.Mutex
	creditLeft int64

	lastIn atomic.Int64 // 入站活动（数据帧/pong 成功）UnixNano——保活判死唯一判据
	dead   atomic.Bool
	wg     sync.WaitGroup
	done   chan struct{}

	// 写泵句柄（startWritePump 置值；调用点 enterRelayedLocked 与 teardown 均持
	// s.mu，读写无竞争）。pumpCtx 只归写泵：teardown cancel 它以解阻塞 Wait/pop，
	// 绝不触碰 conn（与 leg ctx 的 Abrupt-close 语义隔离，保 close code 可达）。
	pumpCtx    context.Context
	pumpCancel context.CancelFunc
	pumpDone   chan struct{}

	closeMu     sync.Mutex
	closeIntent *legClose // teardown 投递 → 写泵末位取走代发（takeClose 恰一次）
}

// depositClose 投递 close 意图（teardown 收编段专用；teardown 幂等保证单次投递）。
func (lg *leg) depositClose(lc legClose) {
	lg.closeMu.Lock()
	lg.closeIntent = &lc
	lg.closeMu.Unlock()
}

// takeClose 取走 close 意图：写泵末位与 finalizeLegs 兜底二选一，恰一次。
func (lg *leg) takeClose() *legClose {
	lg.closeMu.Lock()
	ci := lg.closeIntent
	lg.closeIntent = nil
	lg.closeMu.Unlock()
	return ci
}

func (lg *leg) touchIn() { lg.lastIn.Store(lg.hub.cfg.Clock.Now().UnixNano()) }

func (lg *leg) spendCredit(n int64) bool {
	lg.creditMu.Lock()
	defer lg.creditMu.Unlock()
	if n > lg.creditLeft {
		return false
	}
	lg.creditLeft -= n
	return true
}

func (lg *leg) addCredit(n int64) {
	if n <= 0 {
		return
	}
	lg.creditMu.Lock()
	lg.creditLeft += n
	lg.creditMu.Unlock()
}

// newLeg 创建腿：首灌 min(Burst,PoolCap)（§3.4/R1-RA4 恒 ≤ 池容；向量 2MiB）记账
// + 读泵 + 保活。首灌在腿创建即记账而非等 RELAYED：WAIT_PEER 期间到站数据与 TOMBSTONE
// 半程重挂同样需要发送窗口；双腿到齐时 enterRelayed 经 topUpCredit 差额补齐。首灌
// CREDIT 帧本体不得在此写出——本函数由 attachLocked 持 hub.mu+s.mu 调用（P0-2 不变量：
// 不得持锁写 conn），由 Attach 在两锁释放后经 flushGrants 限时补写。shaper 与写泵
// 延迟到 enterRelayed（t=0=RELAYED 时刻）。
func (h *Hub) newLeg(s *session, role string, conn legConn) *leg {
	ctx, cancel := context.WithCancel(s.ctx)
	lg := &leg{
		hub:    h,
		sess:   s,
		role:   role,
		conn:   conn,
		ctx:    ctx,
		cancel: cancel,
		pool:   newPool(h.cfg.PoolCap, h.cfg.Clock),
		done:   make(chan struct{}),
	}
	lg.lastIn.Store(h.cfg.Clock.Now().UnixNano())
	lg.creditLeft = min(h.cfg.Burst, h.cfg.PoolCap)
	lg.wg.Add(2)
	go h.legReadPump(lg)
	go h.legKeepalive(lg)
	return lg
}

// topUpCreditLocked 首灌差额补齐（重新 RELAYED 时）：creditLeft 低于首灌额的差额按
// 「本次新增授予」记账——客户端累计模型与中继镜像保持一致（§3.4 credit=新增非累计）。
// 只记账不写帧，返回差额（>0 由调用方收进 pendingGrant 锁外补写，P0-2）。
func (h *Hub) topUpCreditLocked(lg *leg) int64 {
	initial := min(h.cfg.Burst, h.cfg.PoolCap)
	lg.creditMu.Lock()
	d := initial - lg.creditLeft
	if d < 0 {
		d = 0
	}
	lg.creditLeft += d
	lg.creditMu.Unlock()
	return d
}

// enterRelayedLocked 双腿到齐（首配或重挂重配）：shaper 双腿同生（litmus#1：t=0=
// 进入 RELAYED 时刻，每次 RELAYED 重建即重爬坡）、首灌补齐记账、双向写泵就位。
// 要求持有 hub.mu + s.mu。返回待锁外补写的 topUp 授予帧（P0-2：不得持锁写 conn）。
func (h *Hub) enterRelayedLocked(s *session) []pendingGrant {
	now := h.cfg.Clock.Now()
	s.host.shaper = h.cfg.NewShaper(now)
	s.guest.shaper = h.cfg.NewShaper(now)
	var pending []pendingGrant
	if d := h.topUpCreditLocked(s.host); d > 0 {
		pending = append(pending, pendingGrant{lg: s.host, n: d})
	}
	if d := h.topUpCreditLocked(s.guest); d > 0 {
		pending = append(pending, pendingGrant{lg: s.guest, n: d})
	}
	// host 入站 → 写给 guest（guest.shaper 整形）；反向同理
	h.startWritePump(s.guest, s.host)
	h.startWritePump(s.host, s.guest)
	s.state = stateRelayed
	if s.waitPeerTimer != nil {
		s.waitPeerTimer.Stop()
		s.waitPeerTimer = nil
	}
	if s.graceTimer != nil {
		s.graceTimer.Stop()
		s.graceTimer = nil
	}
	return pending
}

// legReadPump 读泵：touchIn→credit 扣减→池（§3.4 记账 + G3 零解析——消息边界与
// 内容无语义，text/binary 同为管道字节）。touchIn 先于 push：池满背压窗口内 lastIn
// 保持新鲜，判死交给 stall(15s) 而非保活(30s)——R1 不误杀的关键时序。
func (h *Hub) legReadPump(lg *leg) {
	defer lg.wg.Done()
	for {
		_, data, err := lg.conn.Read(lg.ctx)
		if err != nil {
			switch {
			case lg.ctx.Err() != nil:
				return // 本端已收尾（harmless 哨兵语义），reason 已定
			case websocket.CloseStatus(err) == websocket.StatusNormalClosure ||
				websocket.CloseStatus(err) == websocket.StatusGoingAway:
				// 干净关（仅允许 1000/1001，§3.5）：对端 1000 + 即刻 GC 不进 TOMBSTONE
				lg.touchIn()
				h.teardown(lg.sess, teardownClean, lg, 0, ReasonCleanPeer)
				return
			default:
				// 网络断/异常：conn 不可写（code=0 不发 close），对端 4002 + TOMBSTONE
				h.teardown(lg.sess, teardownTombstone, lg, 0, ReasonPeerGone)
				return
			}
		}
		lg.touchIn()
		n := int64(len(data))
		if !lg.spendCredit(n) {
			// 累计发送超累计授予 → 4000 CREDIT_OVERFLOW（§3.4）
			h.cfg.Metrics.CreditOverflow()
			h.teardown(lg.sess, teardownTombstone, lg, CodeCreditOverflow, ReasonCreditOverflow)
			return
		}
		if !lg.pool.push(lg.ctx, data) {
			return // 池已关：会话收尾中
		}
		h.cfg.Metrics.LegBytes(lg.role, DirIngress, n)
		// SEC-S5 权威计量口径=每腿 ingress 求和（U-M2-08 密文域实证）；n 与上行 LegBytes
		// 同一次 Len 口径（密文字节）。session 级计数：tombstone 重挂累计不丢账；nil 腿/
		// 单腿会话另一侧恒零值，无特判。
		if lg.role == relayticket.RoleHost {
			lg.sess.hostIn.Add(n)
		} else {
			lg.sess.guestIn.Add(n)
		}
	}
}

// legKeepalive 保活（逐字继承 m2relay main.go 判死模式 + learnings 2026-09-23）：
// 每 15s 一枚 ping（10s 超时）；ping 失败≠判死（饱和链路上本端 ping 排在自己数据写
// 队列后面出不去）——仅入站断流 ≥recvDead(30s) 才判 4008 KEEPALIVE_TIMEOUT。
// stall 检查恒先于 ping/判死（G6/R1：15s 池滞留窗 < 30s 判死窗）。
func (h *Hub) legKeepalive(lg *leg) {
	defer lg.wg.Done()
	t := h.cfg.Clock.NewTimer(h.cfg.PingEvery)
	defer t.Stop()
	for {
		select {
		case <-lg.ctx.Done():
			return
		case <-t.C():
			// 先重注册再处理：Advance 步进驱动的测试不丢拍
			t.Reset(h.cfg.PingEvery)
			// stall 先行：任一池滞留零排空 ≥Stall → 双腿 4001（先于 30s 保活判死窗）
			if h.stalled(lg.sess) {
				h.teardown(lg.sess, teardownTombstone, nil, CodeSlowConsumer, ReasonSlowConsumer)
				return
			}
			pctx, pcancel := context.WithTimeout(lg.ctx, h.cfg.PingWait)
			err := lg.conn.Ping(pctx)
			pcancel()
			if err != nil {
				if lg.ctx.Err() != nil {
					return
				}
				if h.cfg.Clock.Now().Sub(time.Unix(0, lg.lastIn.Load())) >= h.cfg.RecvDead {
					h.teardown(lg.sess, teardownTombstone, lg, CodeKeepaliveTimeout, ReasonKeepaliveTimeout)
					return
				}
				continue // 拥塞排队：下个 tick 重试（a-corp-dl2 实证修正）
			}
			lg.touchIn() // pong 成功 = 入站活动
		}
	}
}

// stalled RELAYED 会话任一腿池「有存货且零进展 ≥Stall」→ 慢消费者判定（§3.5 4001）。
func (h *Hub) stalled(s *session) bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.state != stateRelayed {
		return false
	}
	now := h.cfg.Clock.Now()
	for _, lg := range []*leg{s.host, s.guest} {
		if lg != nil && lg.pool.stalled(now, h.cfg.Stall) {
			return true
		}
	}
	return false
}

// startWritePump 写泵：src 池 → dest.shaper 整形 → dest conn。relay→client 切块
// 规划（G5）：carry 累计，恒以 ≥16B 消息发出；尾块 <16B 滞留与后续字节合并；流结束
// （池关/会话终）残余尾块原样 flush——G5 唯一例外。收尾序（2026-09-24 阶段 5 V5
// 裁定）：①不再整形，排空池存货+carry 残余原样 flush（pop 先排空存货再报关闭）；
// ②末位代发 teardown 投递的 close 帧——数据→close 同 goroutine 结构保序，尾块永不
// 因并行 Close 而丢失；close 写失败静默（conn 已死 harmless，语义同旧直发的 _ = 忽略）。
func (h *Hub) startWritePump(dest, src *leg) {
	dest.wg.Add(1)
	// 泵私有 ctx：父链挂 leg ctx（finalizeLegs 级联兜底）；teardown 只 cancel 它
	// 解阻塞 Wait/pop——cancel 泵 ctx 不触碰 conn，close code 可达性不受影响
	pctx, pcancel := context.WithCancel(dest.ctx)
	dest.pumpCtx, dest.pumpCancel, dest.pumpDone = pctx, pcancel, make(chan struct{})
	go func() {
		defer dest.wg.Done()
		defer close(dest.pumpDone)
		defer pcancel()
		var carry []byte
		for {
			chunk, ok := src.pool.pop(pctx)
			if !ok {
				break
			}
			carry = append(carry, chunk...)
			if len(carry) < MinDataMsgLen {
				continue // 尾块滞留：与后续字节合并（G5）
			}
			if !h.shapeAndWrite(dest, carry) {
				break // 收尾：Wait 被泵 ctx 打断，或写败（teardown 已在 shapeAndWrite 内触发）
			}
			carry = carry[:0]
		}
		// G5 唯一例外：流结束残余原样 flush（会话终态，绕过整形降低拆链延迟）。
		// pop 先排空存货再报关闭 ⟹ 此循环把池内滞留（含 stall 积压）一并带走
		for {
			chunk, ok := src.pool.pop(pctx)
			if !ok {
				break
			}
			carry = append(carry, chunk...)
		}
		if len(carry) > 0 {
			_ = dest.conn.Write(context.Background(), websocket.MessageBinary, carry)
		}
		// 末位代发 close 帧：teardown 不再直发（防与上方 flush 竞争同一 conn）
		if ci := dest.takeClose(); ci != nil {
			_ = dest.conn.Close(ci.code, ci.reason)
		}
	}()
}

// shapeAndWrite 整形后整块写给 dest 腿。整形用 Wait（全有或全无）：部分授予会把
// ≥16B 块切碎成 <16B 消息破 G5，故整块等足再发。返回 false=会话收尾，写泵转收尾序。
// Wait 用泵 ctx（teardown 可解阻塞）；数据写用 leg ctx——泵 ctx 在 teardown 即取消，
// 若用它写 conn，coder/websocket 会 Abrupt close（TCP FIN 无 close 帧）令 close code
// 不可达（teardown 注释同源）；leg ctx 由 finalizeLegs 在泵退出后才取消。
func (h *Hub) shapeAndWrite(dest *leg, msg []byte) bool {
	start := h.cfg.Clock.Now()
	err := dest.shaper.Wait(dest.pumpCtx, int64(len(msg)))
	h.cfg.Metrics.ShaperWait(h.cfg.Clock.Now().Sub(start))
	if err != nil {
		return false
	}
	if err := dest.conn.Write(dest.ctx, websocket.MessageBinary, msg); err != nil {
		if dest.ctx.Err() != nil {
			return false
		}
		// 写失败=本腿出口断：对端（src 侧）得 4002 + TOMBSTONE
		h.teardown(dest.sess, teardownTombstone, dest, 0, ReasonPeerGone)
		return false
	}
	h.cfg.Metrics.LegBytes(dest.role, DirEgress, int64(len(msg)))
	return true
}

// ---------- 有界池 ----------

// pool 有界字节池：本腿入站待转发数据。满（bytes>0 且越界）→ push 阻塞=对违例者
// 背压（诚实客户端由 CREDIT 先行限流，池满即 R1 时序断言窗口）。空池放行单条超容
// 消息（≤4MiB SetReadLimit 上界）：否则 4MiB 消息对 2MiB 池永不入列即死锁——实际
// 占用上界 = PoolCap + 4MiB。
// lastProgress 记最近一次成功 push/pop：读写双侧皆停（写泵卡死+读满背压）即滞留，
// stalled 判定据此；涓流仍有 pop 不算「零排空」。
type pool struct {
	clk clock

	mu       sync.Mutex
	chunks   [][]byte
	bytes    int64
	cap      int64
	closed   bool
	pushWait chan struct{}
	popWait  chan struct{}

	lastProgress time.Time
}

func newPool(cap int64, clk clock) *pool {
	return &pool{
		clk:          clk,
		cap:          cap,
		pushWait:     make(chan struct{}, 1),
		popWait:      make(chan struct{}, 1),
		lastProgress: clk.Now(),
	}
}

func signal(ch chan struct{}) {
	select {
	case ch <- struct{}{}:
	default:
	}
}

// push 入列；池满阻塞（背压）。返回 false=池已关或本腿 ctx 取消（会话收尾中）。
func (p *pool) push(ctx context.Context, b []byte) bool {
	p.mu.Lock()
	for {
		if p.closed {
			p.mu.Unlock()
			return false
		}
		if p.bytes == 0 || p.bytes+int64(len(b)) <= p.cap {
			break
		}
		p.mu.Unlock()
		select {
		case <-p.pushWait:
		case <-ctx.Done():
			return false
		}
		p.mu.Lock()
	}
	p.chunks = append(p.chunks, b)
	p.bytes += int64(len(b))
	p.lastProgress = p.clk.Now()
	signal(p.popWait)
	p.mu.Unlock()
	return true
}

// pop 取一块。先排空既有存货再报告关闭：干净关的尾块必须仍可被写泵取走并 flush。
func (p *pool) pop(ctx context.Context) ([]byte, bool) {
	p.mu.Lock()
	for {
		if len(p.chunks) > 0 {
			b := p.chunks[0]
			p.chunks[0] = nil
			p.chunks = p.chunks[1:]
			p.bytes -= int64(len(b))
			p.lastProgress = p.clk.Now()
			signal(p.pushWait)
			p.mu.Unlock()
			return b, true
		}
		if p.closed {
			p.mu.Unlock()
			return nil, false
		}
		p.mu.Unlock()
		select {
		case <-p.popWait:
		case <-ctx.Done():
			return nil, false
		}
		p.mu.Lock()
	}
}

func (p *pool) close() {
	p.mu.Lock()
	p.closed = true
	p.mu.Unlock()
	signal(p.popWait)
	signal(p.pushWait)
}

// stalled 有存货且零进展 ≥stall（§3.5 4001 判定）。
func (p *pool) stalled(now time.Time, stall time.Duration) bool {
	p.mu.Lock()
	defer p.mu.Unlock()
	return len(p.chunks) > 0 && now.Sub(p.lastProgress) >= stall
}
