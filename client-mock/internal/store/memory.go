// Package store — client-mock 全量内存态（U-UI-02）。
//
// dev 工具定位：单进程内存即可，持久化不做；并发纪律（R4）= 全部读写过 mu，
// -race 下场景 goroutine 与 WS hub 同 store 交互不豁免。
package store

import (
	"crypto/ed25519"
	"crypto/rand"
	"encoding/hex"
	"errors"
	"sync"
	"time"
)

// ErrNotFound — MutateSession 目标会话不存在（api 层映射 404 SESSION_NOT_FOUND）。
var ErrNotFound = errors.New("session not found")

// Candidate — ICE 候选（契约 §3.6：type ∈ lan|ipv4_srflx|ipv6|relay，仅地址不含密钥材料）。
type Candidate struct {
	Type     string `json:"type"`
	IP       string `json:"ip"`
	Port     int    `json:"port"`
	Priority int    `json:"priority"`
}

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
// 重放逐字节回放首次 body。At 供 24h TTL 判定（契约 §2.4）。
type IdemEntry struct {
	Status int
	Body   []byte
	At     time.Time
}

// idemTTL — 幂等缓存有效期（契约 §2.4「24 h 内重放返回首次结果」）。
const idemTTL = 24 * time.Hour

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
	SessionID   string
	DeviceID    string // 属主（发送端）——GET /sessions/{id} 归属校验用
	Key         string
	KeyType     string // "temp" | "fixed"
	State       string
	Files       []FileMeta
	IPv6Enabled bool
	CreatedAt   time.Time
	UpdatedAt   time.Time
	ExpiresAt   *time.Time // temp pending 会话的确认截止（now+120s）
	BytesSent   int64      // 进度面（T4 场景驱动递增）
	TotalBytes  int64
	PathType    string // lan|ipv6|udp_punch|tcp_punch|relay（/path 上报或场景驱动）
	Reason      string // pair.rejected/connect.failed 等携带的 reason（场景用）
	Candidates  []Candidate
	ResumeState map[string]any // /resume-state 上报原样留存（云端转发发送端语义的 mock 占位）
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
// token = mocktok-+16hex（矩阵「token」「device_id」行）。返回值拷贝（读不持内指针）。
func (s *Store) RegisterDevice(pub []byte, platform, name string) Device {
	s.mu.Lock()
	defer s.mu.Unlock()
	dev := Device{
		DeviceID:  "dev-" + randHex(6), // 6 字节 = 12 hex
		Platform:  platform,
		Name:      name,
		PublicKey: pub,
		Online:    false,
		LastSeen:  time.Now().UTC().Format(time.RFC3339),
		Nonce:     randHex(16), // 16 字节 = 32 hex
		Token:     "mocktok-" + randHex(8),
	}
	s.devices[dev.DeviceID] = &dev
	s.tokens[dev.Token] = &dev
	return dev
}

// DeviceByToken — Bearer 鉴权查表；未命中 ok=false（调用方回 401 DEVICE_AUTH_FAILED）。
// 返回拷贝：读路径持锁取快照，防与字段写并发（R4，-race 实证）。
func (s *Store) DeviceByToken(token string) (Device, bool) {
	s.mu.Lock()
	defer s.mu.Unlock()
	d, ok := s.tokens[token]
	if !ok {
		return Device{}, false
	}
	return *d, true
}

// DeviceByID — presence/会话归属查表（值拷贝，同上）。
func (s *Store) DeviceByID(id string) (Device, bool) {
	s.mu.Lock()
	defer s.mu.Unlock()
	d, ok := s.devices[id]
	if !ok {
		return Device{}, false
	}
	return *d, true
}

// Receiver — 预置接收端（New 必播种，直接解引用安全）。
func (s *Store) Receiver() Device {
	d, _ := s.DeviceByID("dev-receiver-01")
	return d
}

// SetReceiverOnline — 接收端在线切换：/__mock/receiver/online（T4）与测试直切（T2-A2 备注的
// 「/__mock 不可用前 store 直切」）共用唯一写点，保证 LastSeen 语义一处维护。
func (s *Store) SetReceiverOnline(online bool) {
	s.mu.Lock()
	defer s.mu.Unlock()
	rcv := s.devices["dev-receiver-01"]
	rcv.Online = online
	if online {
		rcv.LastSeen = time.Now().UTC().Format(time.RFC3339)
	}
}

// CreateSession — 建会话并按创建序入账（sessionOrder 尾部 = 最新会话，
// /__mock/scenario 省略 session_id 时取它）。state 由调用方给（fixed→accepted、temp→pending）。
// 返回值拷贝（读不持内指针，R4）。
func (s *Store) CreateSession(devID, key, keyType, state string, files []FileMeta, ipv6Enabled bool, expiresAt *time.Time) Session {
	s.mu.Lock()
	defer s.mu.Unlock()
	now := time.Now()
	sess := &Session{
		SessionID:   "sess-" + randHex(4), // 矩阵：sess-+8 位小写 hex（4 字节）
		DeviceID:    devID,
		Key:         key,
		KeyType:     keyType,
		State:       state,
		Files:       files,
		IPv6Enabled: ipv6Enabled,
		CreatedAt:   now,
		UpdatedAt:   now,
		ExpiresAt:   expiresAt,
	}
	s.sessions[sess.SessionID] = sess
	s.sessionOrder = append(s.sessionOrder, sess.SessionID)
	return *sess
}

// SessionByID — 会话查询（值拷贝；归属校验由调用方做，404 语义含「不属于本设备」）。
func (s *Store) SessionByID(id string) (Session, bool) {
	s.mu.Lock()
	defer s.mu.Unlock()
	sess, ok := s.sessions[id]
	if !ok {
		return Session{}, false
	}
	return *sess, true
}

// LatestSessionID — 最新创建的会话；无会话返回空串。
func (s *Store) LatestSessionID() string {
	s.mu.Lock()
	defer s.mu.Unlock()
	if n := len(s.sessionOrder); n > 0 {
		return s.sessionOrder[n-1]
	}
	return ""
}

// MutateSession — 会话唯一写点：fn 在持锁下原地改（T3 端点推进与 T4 场景 goroutine
// 共用，防双路径直改字段产生竞态）。ErrNotFound = 会话不存在；fn 返回非 nil 时
// UpdatedAt 不动（调用方用哨兵 error 表达 404/409 语义）。
func (s *Store) MutateSession(id string, fn func(*Session) error) error {
	s.mu.Lock()
	defer s.mu.Unlock()
	sess, ok := s.sessions[id]
	if !ok {
		return ErrNotFound
	}
	err := fn(sess)
	if err == nil {
		sess.UpdatedAt = time.Now()
	}
	return err
}

// GetIdem — 幂等命中查询；超 24h 视为未命中并惰性删除。
func (s *Store) GetIdem(key, devID string) (IdemEntry, bool) {
	s.idemMu.Lock()
	defer s.idemMu.Unlock()
	e, ok := s.idem[key+"|"+devID]
	if !ok {
		return IdemEntry{}, false
	}
	if time.Since(e.At) > idemTTL {
		delete(s.idem, key+"|"+devID)
		return IdemEntry{}, false
	}
	return e, true
}

// PutIdem — 只由 2xx 路径调用（4xx/5xx 不入缓存，保「失败可重试」语义）。
func (s *Store) PutIdem(key, devID string, status int, body []byte) {
	s.idemMu.Lock()
	defer s.idemMu.Unlock()
	s.idem[key+"|"+devID] = IdemEntry{Status: status, Body: body, At: time.Now()}
}

// Devices — 全量设备快照（/__mock/state dump 用；浅拷贝只读）。
func (s *Store) Devices() []Device {
	s.mu.Lock()
	defer s.mu.Unlock()
	out := make([]Device, 0, len(s.devices))
	for _, d := range s.devices {
		out = append(out, *d)
	}
	return out
}

// Sessions — 全量会话快照（/__mock/state dump 用；浅拷贝只读）。
func (s *Store) Sessions() []Session {
	s.mu.Lock()
	defer s.mu.Unlock()
	out := make([]Session, 0, len(s.sessions))
	for _, sess := range s.sessions {
		out = append(out, *sess)
	}
	return out
}

// randHex — crypto/rand 出 n 字节并 hex 编码（测试断言依赖 hex 小写与定长）。
func randHex(n int) string {
	b := make([]byte, n)
	if _, err := rand.Read(b); err != nil {
		panic(err) // crypto/rand 失败属进程级不可恢复，直接崩优于静默出空 token
	}
	return hex.EncodeToString(b)
}
