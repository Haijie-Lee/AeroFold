package ws

// Clock/Envelope/Outbound（Task 3）：时间抽象 + 出站信封与补发环形缓冲。
// Clock 是 R-CONTRACT-5 的兑现入口：所有定时判定经注入时钟，集成测试以
// fakeClock 手动 Advance 达成零 sleep（fakeClock 为各测试包私有实现，不进生产代码）。

import (
	"context"
	"encoding/json"
	"sync"
	"time"
)

// Clock 抽象时间源：生产 = time（NewRealClock）；测试 = fakeClock（手动 Advance，零 sleep）。
// AfterFunc 返回的 Stopper 必须支持 Stop（45 s 判定的「每入站帧 Stop+重建」依赖它）。
type Clock interface {
	Now() time.Time
	AfterFunc(d time.Duration, f func()) Stopper
}

type Stopper interface{ Stop() }

type realClock struct{}

// NewRealClock 生产时钟：time.AfterFunc 的薄封装（回调在独立 goroutine 触发）。
func NewRealClock() Clock { return realClock{} }

func (realClock) Now() time.Time { return time.Now() }

func (realClock) AfterFunc(d time.Duration, f func()) Stopper {
	return stopFunc{time.AfterFunc(d, f)}
}

type stopFunc struct{ t *time.Timer }

func (s stopFunc) Stop() { s.t.Stop() }

// Envelope 出站信封（契约 §4.1 逐字字段 {type,seq,ts,payload}）。
type Envelope struct {
	Type    string          `json:"type"`
	Seq     uint64          `json:"seq"`
	TS      time.Time       `json:"ts"`
	Payload json.RawMessage `json:"payload"`
}

// writeTimeout 出站单帧写上限（非契约数值）：Hub 投递路径同步写连接，对端停读时
// 以此兜底防止判定/清理路径被无限阻塞；与库 WriteClose 内部固定 5s 同口径。
const writeTimeout = 5 * time.Second

// Outbound 单连接出站面：seq 自 1 递增、环形缓冲（容量 OutboundBuffer）+ 同步投递。
// mu 同时保护 seq/环形缓冲与库连接的串行写（库约束：同一连接只允许一个并发写）。
type Outbound struct {
	conn  *Conn
	clock Clock

	mu    sync.Mutex
	seq   uint64
	count uint64 // 已写入环形缓冲的总条数（封顶 OutboundBuffer）
	ring  [OutboundBuffer]Envelope
	head  int // 下一写入槽位；写满后即最旧条目位置
}

func NewOutbound(c *Conn, clock Clock) *Outbound {
	return &Outbound{conn: c, clock: clock}
}

// Send 构造信封（seq++ 自 1 起、ts = clock.Now().UTC()）→ 写入环形缓冲 → 投递。
// 投递失败仍保留缓冲（连接将由读循环错误路径清理），错误原样返回给计数方。
func (o *Outbound) Send(eventType string, payload any) error {
	raw, err := json.Marshal(payload)
	if err != nil {
		return err
	}
	o.mu.Lock()
	defer o.mu.Unlock()
	o.seq++
	env := Envelope{Type: eventType, Seq: o.seq, TS: o.clock.Now().UTC(), Payload: raw}
	o.ring[o.head] = env
	o.head = (o.head + 1) % OutboundBuffer
	if o.count < OutboundBuffer {
		o.count++
	}
	return o.writeLocked(env)
}

// Replay 补发缓冲内 seq > lastSeq 的条目（≤ OutboundBuffer 条，按 seq 升序）。
func (o *Outbound) Replay(lastSeq uint64) error {
	o.mu.Lock()
	defer o.mu.Unlock()
	oldest := 0
	if o.count == OutboundBuffer {
		oldest = o.head // 写满后 head 即最旧条目
	}
	for i := uint64(0); i < o.count; i++ {
		env := o.ring[(oldest+int(i))%OutboundBuffer]
		if env.Seq > lastSeq {
			if err := o.writeLocked(env); err != nil {
				return err
			}
		}
	}
	return nil
}

func (o *Outbound) Seq() uint64 {
	o.mu.Lock()
	defer o.mu.Unlock()
	return o.seq
}

// writeLocked 序列化写出（调用方持 o.mu）；写 ctx 为有界背景上下文——
// Send 无 ctx 形参（§6 签名），写超时在此收口。
func (o *Outbound) writeLocked(env Envelope) error {
	b, err := json.Marshal(env)
	if err != nil {
		return err
	}
	ctx, cancel := context.WithTimeout(context.Background(), writeTimeout)
	defer cancel()
	return o.conn.WriteText(ctx, b)
}
