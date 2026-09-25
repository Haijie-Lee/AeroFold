// WS hub — GET /api/v1/ws（契约 §4）：首帧 device.auth（Ed25519 挑战-响应）、
// 信封 {type, seq, ts, payload}、seq 每连接自 1 单调递增、广播/定向双通道。
//
// dev 简化（入对账注记，T5）：心跳 15s/45s 不执法；mock 只会发 close 1000/4401
// 两值（Global Constraint 3），4000-4008 保留段知识以 wire/vectors/closecodes.json 为准。
package api

import (
	"context"
	"crypto/ed25519"
	"encoding/base64"
	"encoding/json"
	"net/http"
	"sync"
	"time"

	"github.com/coder/websocket"
)

// wsAuthTimeout — 首帧 device.auth 时限（契约矩阵：5s 内），超时/失败一律 4401。
const wsAuthTimeout = 5 * time.Second

// closeDeviceAuthFailed — WS 鉴权失败 close code（契约 §4.1【新增·G2 补 close code】）。
const closeDeviceAuthFailed = 4401

// mockSendableCloseCodes — mock 全部可发 close 值集恰为 {1000, 4401}
// （vectors_test.go 做集合相等断言，防表外值混入）。
var mockSendableCloseCodes = []int{1000, closeDeviceAuthFailed}

// closeCode — 中继保留段知识条目（字段与 wire/vectors/closecodes.json 对齐）。
type closeCode struct {
	Code int    `json:"code"`
	Name string `json:"name"`
}

// relayReservedCloseCodes — 4000-4008 中继数据面保留段：mock 不外发，仅知识留存；
// 单一权威 = wire/vectors/closecodes.json（T4 向量吃用测试逐字比对）。
var relayReservedCloseCodes = []closeCode{
	{4000, "CREDIT_OVERFLOW"},
	{4001, "SLOW_CONSUMER"},
	{4002, "PEER_GONE"},
	{4003, "SESSION_EXPIRED"},
	{4004, "TICKET_INVALID"},
	{4005, "SLOT_CONFLICT"},
	{4006, "WAIT_PEER_TIMEOUT"},
	{4007, "SERVER_SHUTDOWN"},
	{4008, "KEEPALIVE_TIMEOUT"},
}

// wsClient — 已鉴权连接。seq 自增与写帧同一把锁：多 goroutine fan-out（hub 广播 +
// 场景 goroutine）下帧序即 seq 序，T4-A3「seq 严格递增」断言以此为保证。
type wsClient struct {
	deviceID string
	conn     *websocket.Conn
	mu       sync.Mutex
	seq      int
}

// sendFrame — 组信封并写一帧；写超时 5s 防单条死连接挂住场景 goroutine。
func (c *wsClient) sendFrame(typ string, payload any) error {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.seq++
	frame := map[string]any{"type": typ, "seq": c.seq, "ts": nowRFC3339(), "payload": payload}
	b, err := json.Marshal(frame)
	if err != nil {
		return err
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	return c.conn.Write(ctx, websocket.MessageText, b)
}

// wsHub — 已鉴权连接登记表；广播型事件（device.presence）发全部连接，
// 会话型事件按属主 deviceID 定向（契约矩阵「WS幀补充」行）。
type wsHub struct {
	mu      sync.Mutex
	clients map[*wsClient]struct{}
}

func newWSHub() *wsHub { return &wsHub{clients: map[*wsClient]struct{}{}} }

func (h *wsHub) add(c *wsClient) {
	h.mu.Lock()
	h.clients[c] = struct{}{}
	h.mu.Unlock()
}

func (h *wsHub) remove(c *wsClient) {
	h.mu.Lock()
	delete(h.clients, c)
	h.mu.Unlock()
}

// broadcast — 发全部连接；单连接写失败不中断其余（坏连接由自身读循环退出清理）。
func (h *wsHub) broadcast(typ string, payload any) {
	for _, c := range h.snapshot("") {
		_ = c.sendFrame(typ, payload)
	}
}

// sendToDevice — 会话型事件只发「与会话关联的 sender 连接」。
func (h *wsHub) sendToDevice(deviceID, typ string, payload any) {
	for _, c := range h.snapshot(deviceID) {
		_ = c.sendFrame(typ, payload)
	}
}

// snapshot — 定向筛选快照：deviceID 为空 = 全量。
func (h *wsHub) snapshot(deviceID string) []*wsClient {
	h.mu.Lock()
	defer h.mu.Unlock()
	out := make([]*wsClient, 0, len(h.clients))
	for c := range h.clients {
		if deviceID == "" || c.deviceID == deviceID {
			out = append(out, c)
		}
	}
	return out
}

// deviceAuthFrame — WS 首帧形态：{"type":"device.auth","payload":{"device_id","sig"}}。
type deviceAuthFrame struct {
	Type    string `json:"type"`
	Payload struct {
		DeviceID string `json:"device_id"`
		Sig      string `json:"sig"`
	} `json:"payload"`
}

// handleWS — 免 Bearer（鉴权豁免面，WS 走首帧）；升级 → 5s 首帧验签 →
// 败/超时 Close(4401) → 成功回 device.authed(seq=1) 并进入读循环至对端关闭。
func (s *Server) handleWS(w http.ResponseWriter, r *http.Request) {
	// dev 代理源白名单：浏览器经 vite proxy(5173) 升级时 Origin 与 mock Host(8091) 必不符，
	// Accept 默认 CSRF 防护会拒 403（T6 集成缺陷实证）；生产收紧见 U-M2-08
	conn, err := websocket.Accept(w, r, &websocket.AcceptOptions{OriginPatterns: []string{"localhost:5173", "127.0.0.1:5173"}})
	if err != nil {
		return // Accept 失败时响应已由库写出
	}
	defer conn.CloseNow()

	c := s.wsAuth(conn)
	if c == nil {
		conn.Close(closeDeviceAuthFailed, "device auth failed") // 契约 §4.1
		return
	}
	s.hub.add(c)
	defer s.hub.remove(c)
	if err := c.sendFrame("device.authed", map[string]any{"device_id": c.deviceID}); err != nil {
		return
	}
	// 读循环：消费（并丢弃）客户端帧直到关闭。心跳不执法——dev 简化，入对账注记
	for {
		if _, _, err := conn.Read(r.Context()); err != nil {
			return
		}
	}
}

// wsAuth — 读首帧并 Ed25519 验签：sig = Sign(注册私钥, []byte(server_nonce hex 串))。
// 任何形态失败（超时/非 device.auth/未知设备/验签不过）返回 nil，由调用方统一 4401。
func (s *Server) wsAuth(conn *websocket.Conn) *wsClient {
	ctx, cancel := context.WithTimeout(context.Background(), wsAuthTimeout)
	defer cancel()
	_, data, err := conn.Read(ctx)
	if err != nil {
		return nil
	}
	var f deviceAuthFrame
	if err := json.Unmarshal(data, &f); err != nil || f.Type != "device.auth" {
		return nil
	}
	dev, ok := s.st.DeviceByID(f.Payload.DeviceID)
	if !ok || len(dev.PublicKey) != ed25519.PublicKeySize {
		return nil
	}
	sig, err := base64.StdEncoding.DecodeString(f.Payload.Sig)
	if err != nil {
		sig, _ = base64.RawStdEncoding.DecodeString(f.Payload.Sig) // 容无 padding 形态
	}
	if !ed25519.Verify(dev.PublicKey, []byte(dev.Nonce), sig) {
		return nil
	}
	return &wsClient{deviceID: dev.DeviceID, conn: conn}
}
