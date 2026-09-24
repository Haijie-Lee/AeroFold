// Package store — client-mock 全量内存态（U-UI-02）。
//
// dev 工具定位：单进程内存即可，持久化不做；并发纪律（R4）= 全部读写过 mu，
// -race 下场景 goroutine 与 WS hub 同 store 交互不豁免。
package store

import (
	"crypto/ed25519"
	"crypto/rand"
	"encoding/hex"
	"sync"
	"time"
)

// Device — 注册设备或预置接收端。PublicKey 为注册时提交公钥的解码字节
// （base64 std/raw 双尝试；dev 简化：解码失败也收，存 nil，WS 验签时自然 4401）。
type Device struct {
	DeviceID  string
	Platform  string
	Name      string
	PublicKey ed25519.PublicKey
	Online    bool
	LastSeen  string // RFC3339Z；空串 = 未知（presence 序列化为 null）
	Nonce     string // server_nonce（32 hex，WS 首帧验签材料）
	Token     string // 不透明 Bearer token（mocktok-+16hex，永不过期——挂起①）
}

// IdemEntry — 幂等缓存项：只存 2xx 首次响应（4xx/5xx 重试语义不入缓存），
// 重放逐字节回放首次 body。
type IdemEntry struct {
	Status int
	Body   []byte
}

// Store — devices/sessions/idempotency 三表 + 单锁。sessionOrder 按创建时间
// 累积（/__mock/scenario 省略 session_id 时取「最新创建的会话」= 尾部）。
type Store struct {
	mu           sync.Mutex
	devices      map[string]*Device
	tokens       map[string]*Device
	sessions     map[string]*Session
	sessionOrder []string
	idem         map[string]IdemEntry // key = Idempotency-Key + "|" + device_id
	idemMu       sync.Mutex           // 幂等缓存独立锁：T2 后高复用路径，避免与会话表争锁放大竞态面
}

// Session — 会话态（T2 pair 创建，T3 端点推进；状态集全集见
// docs/designs/web-ui/state-data-contract.md §1）。字段按需在 T2/T3 扩。
type Session struct {
	SessionID  string
	DeviceID   string // 属主（发送端）——GET /sessions/{id} 归属校验用
	Key        string
	KeyType    string // "temp" | "fixed"
	State      string
	Files      []FileMeta
	IPv6Enabled bool
	CreatedAt  time.Time
	UpdatedAt  time.Time
}

// FileMeta — /sessions/{id}/files 声明的文件元数据。
type FileMeta struct {
	RelPath string `json:"rel_path"`
	Size    int64  `json:"size"`
	Hash    string `json:"hash"`
}

// New — 建 store 并预置固定接收端（契约矩阵：dev-receiver-01/windows/MockReceiver，
// 初始 offline，last_seen_at 固定 2026-09-25T00:00:00Z）。
func New() *Store {
	s := &Store{
		devices:  map[string]*Device{},
		tokens:   map[string]*Device{},
		sessions: map[string]*Session{},
		idem:     map[string]IdemEntry{},
	}
	receiverLastSeen := "2026-09-25T00:00:00Z"
	receiver := &Device{
		DeviceID: "dev-receiver-01",
		Platform: "windows",
		Name:     "MockReceiver",
		Online:   false,
		LastSeen: receiverLastSeen,
	}
	s.devices[receiver.DeviceID] = receiver
	return s
}

// RegisterDevice — 动态注册：device_id = dev-+12hex，server_nonce = 32hex，
// token = mocktok-+16hex（矩阵「token」「device_id」行）。
func (s *Store) RegisterDevice(pub []byte, platform, name string) *Device {
	s.mu.Lock()
	defer s.mu.Unlock()
	dev := &Device{
		DeviceID:  "dev-" + randHex(6),  // 6 字节 = 12 hex
		Platform:  platform,
		Name:      name,
		PublicKey: pub,
		Online:    false,
		LastSeen:  time.Now().UTC().Format(time.RFC3339),
		Nonce:     randHex(16), // 16 字节 = 32 hex
		Token:     "mocktok-" + randHex(8),
	}
	s.devices[dev.DeviceID] = dev
	s.tokens[dev.Token] = dev
	return dev
}

// DeviceByToken — Bearer 鉴权查表；未命中返回 nil（调用方回 401 DEVICE_AUTH_FAILED）。
func (s *Store) DeviceByToken(token string) *Device {
	s.mu.Lock()
	defer s.mu.Unlock()
	return s.tokens[token]
}

// DeviceByID — presence/会话归属查表。
func (s *Store) DeviceByID(id string) *Device {
	s.mu.Lock()
	defer s.mu.Unlock()
	return s.devices[id]
}

// randHex — crypto/rand 出 n 字节并 hex 编码（测试断言依赖 hex 小写与定长）。
func randHex(n int) string {
	b := make([]byte, n)
	if _, err := rand.Read(b); err != nil {
		panic(err) // crypto/rand 失败属进程级不可恢复，直接崩优于静默出空 token
	}
	return hex.EncodeToString(b)
}
