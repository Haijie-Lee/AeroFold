// Package ws 是 coder/websocket 之上的薄适配层：Conn 语义 + 读限 + close code 映射。
// 协议帧级正确性（握手 / 掩码 / 分片 / 控制帧 / 关闭握手）由库承担；本包只做语义适配。
// 依赖恰两项之二（R-CONTRACT-3）：github.com/coder/websocket v1.8.15。
package ws

import (
	"context"
	"errors"
	"sync"
	"time"

	"github.com/coder/websocket"
)

// MessageKind 为库消息类型的薄封装（text/binary）。
// ping/pong 由库内部处理，不经 ReadMessage 上浮（§6）。
type MessageKind int

const (
	MessageText MessageKind = iota
	MessageBinary
)

const (
	AuthTimeout           = 10 * time.Second // Task 3：首帧鉴权窗口
	OutboundBuffer        = 500              // Task 3：出站环形缓冲容量
	MaxMessageBytes       = 1 << 20          // 读限接线点（SetReadLimit）
	CloseAuthFailed       = 4401             // 应用层 close code：首帧鉴权失败
	CloseHeartbeatTimeout = 1001             // 应用层 close code：心跳超时（Task 3）
	// 应用层 close code：鉴权成功后的基础设施失败路径（plan §5 C2 裁定入账）。
	// RFC 6455 7.4.1 标准码，非契约业务码（与 1001 的登记同精神：契约仅登记 4401/1001，此路径不在其列）
	CloseInternalError = 1011
	// 升级后路径（关闭握手/DB 清理/钩子）的内部 I/O 操作有界上限（plan §5 C2 裁定入账）：
	// 5s 与库 Close 内部超时同口径；redisc.New 的 PING 探活 5s 为先例
	OpTimeout = 5 * time.Second
)

// Conn 是库 *websocket.Conn 的薄封装。
// 错误语义：各方法原样透传库错误（不二次包装），close code 经
// websocket.CloseStatus / errors.As(websocket.CloseError) 可从错误链提取。
type Conn struct {
	conn *websocket.Conn

	mu           sync.Mutex
	readDeadline time.Time // SetReadDeadline 与 ReadMessage 可跨 goroutine 调用（Task 3 兜底定时器），需互斥
}

func newConn(c *websocket.Conn) *Conn {
	return &Conn{conn: c}
}

// ReadMessage 仅上浮 text/binary 数据消息；ping/pong/close 由库内部处理。
// 协议违例 / 对端关闭 → 库错误（协议违例带 close code，可经 CloseStatus 提取）。
// 返回的 payload 为库全新分配的缓冲（库 Read = Reader + io.ReadAll），调用方可持有。
func (c *Conn) ReadMessage(ctx context.Context) (kind MessageKind, payload []byte, err error) {
	// 库无 deadline API（超时一律经 context）；SetReadDeadline 以读时合成
	// context deadline 的方式接线（零值 = 清除，与标准库 deadline 语义一致）
	if d := c.loadReadDeadline(); !d.IsZero() {
		var cancel context.CancelFunc
		ctx, cancel = context.WithDeadline(ctx, d)
		defer cancel()
	}
	mt, p, err := c.conn.Read(ctx)
	if err != nil {
		return 0, nil, err
	}
	switch mt {
	case websocket.MessageText:
		return MessageText, p, nil
	case websocket.MessageBinary:
		return MessageBinary, p, nil
	default:
		// 不可达：库 Read 只产出数据消息（text/binary），控制帧由库内部处理
		return 0, nil, errors.New("ws: unexpected library message type")
	}
}

// WriteText 以 text 消息写出。
func (c *Conn) WriteText(ctx context.Context, p []byte) error {
	return c.conn.Write(ctx, websocket.MessageText, p)
}

// WritePing 发 ping 并阻塞等待对端 pong。
// 库实证（v1.8.15 conn.go Ping doc）：对端必须在 Read 循环内才会自动应答 pong；
// 本端连接的 pong 接收同样依赖本端存在并发 Read。
func (c *Conn) WritePing(ctx context.Context) error {
	return c.conn.Ping(ctx)
}

// WriteClose 发送 close 帧并执行完整关闭握手（库 Close：发帧 + 等对端 close 回应）。
// 库幂等（重复 Close 为 no-op）；reason ≤125 字节（库约定，避免动态 reason）。
// ctx 仅为 §6 签名保留——库 API 无 ctx 参数，内部固定 5s 超时。
func (c *Conn) WriteClose(ctx context.Context, code int, reason string) error {
	return c.conn.Close(websocket.StatusCode(code), reason)
}

// Close 以正常关闭（1000，空 reason）执行关闭握手。
func (c *Conn) Close(ctx context.Context) error {
	return c.conn.Close(websocket.StatusNormalClosure, "")
}

// SetReadLimit 设置单条消息读限（接线 MaxMessageBytes）。
// 库实证（v1.8.15 read.go/errors.go）：超限时库**自身**发 close 1009
// （StatusMessageTooBig）关闭连接，读端返回包装 ErrMessageTooBig 的错误；
// 应用层无需再显式 WriteClose。
func (c *Conn) SetReadLimit(n int64) {
	c.conn.SetReadLimit(n)
}

// SetReadDeadline 设置读兜底 deadline（零值 = 清除）；到期未读到消息时
// ReadMessage 返回包装 context.DeadlineExceeded 的错误。主路径用
// clock.AfterFunc（Task 3），本方法仅作兜底。恒返回 nil（不可能失败）。
// 关键差异（U-M1-04 终审评估 #19）：仅对之后发起的 ReadMessage 入口生效——
// deadline 在读入口合成 ctx，不打断在途阻塞读；与标准库 net.Conn 的
// SetReadDeadline（可打断在途读）不同，勿按后者语义跨 goroutine 接线空闲超时。
func (c *Conn) SetReadDeadline(t time.Time) error {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.readDeadline = t
	return nil
}

func (c *Conn) loadReadDeadline() time.Time {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.readDeadline
}
