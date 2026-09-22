//go:build integration

// WS 端点集成测试（Task 3 ⑤，真 PG + 真 Redis，fakeClock 注入零 sleep）。
// 内部测试包（package httpapi）的原因：OnPeerOffline 钩子按 §9 只能由 Task 6 在
// 装配处注入、不进 Config（本任务 Config 只加四字段）——T3 断言「钩子恰 1 次 +
// 参数正确」须直接构造 wsDeps 注入计数闭包。
// 同步纪律：定时窗口一律 fakeClock.Advance 推进（不真等 10s/45s）；跨 goroutine 的
// 可观察副作用（Redis 写入/钩子计数/帧到达）用 spinUntil 自旋等待（零 sleep）。
package httpapi

import (
	"context"
	"crypto/ed25519"
	"crypto/rand"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"runtime"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/coder/websocket"
	"github.com/go-chi/chi/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/auth"
	"github.com/Haijie-Lee/AeroFold/server/internal/presence"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/redisc"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
)

// at 期望时刻（presence 键值与信封 last_seen_at 的逐字比对基准）：锚点 = fixture 的
// fakeClock 原点，每用例取真实当前时刻整秒截断——与 PG timestamptz 微秒精度对齐
// （相等断言免截断换算），且与 challenge 的真实时钟 nonce 有效期（120s）同日邻近。
// 判例（CI 35692818841 根因②）：曾用进程级冻结原点 wsItBase，wsAuthenticate 的
// SetReadDeadline(fakeNow+AuthTimeout) 在真实时间越过「进程启动+10s」后恒在过去——
// 首帧 ReadMessage 立即 DeadlineExceeded，有效凭据被 EOF 拒杀、presence 键永不写
// 入，晚于该边界的用例（CleanupOnce/Refresh/Whitelist）在 waitPresenceKey 自旋 10s
// 假失败。sessions fixture（「不用包级 wsItBase」注释）同判例。

// fakeClock 测试时钟：Advance 同步按到期时刻升序触发到期定时器（回调内重挂参与
// 同轮判定）；与真实时钟的异步触发不同，同步换取断言的确定性时序。
type fakeClock struct {
	mu     sync.Mutex
	now    time.Time
	timers []*fakeTimer
}

type fakeTimer struct {
	c  *fakeClock
	at time.Time
	f  func()
}

func newFakeClock(start time.Time) *fakeClock { return &fakeClock{now: start} }

func (c *fakeClock) Now() time.Time {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.now
}

func (c *fakeClock) AfterFunc(d time.Duration, f func()) ws.Stopper {
	c.mu.Lock()
	defer c.mu.Unlock()
	t := &fakeTimer{c: c, at: c.now.Add(d), f: f}
	c.timers = append(c.timers, t)
	return t
}

func (t *fakeTimer) Stop() {
	t.c.mu.Lock()
	defer t.c.mu.Unlock()
	for i, x := range t.c.timers {
		if x == t {
			t.c.timers = append(t.c.timers[:i], t.c.timers[i+1:]...)
			return
		}
	}
}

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

// wsFixture WS 集成测试栈：真 PG/Redis + 手工 chi 路由（devices REST + /api/v1/ws）。
type wsFixture struct {
	t    *testing.T
	ts   *httptest.Server
	pool *store.Pool
	rdb  *redisc.Client
	hub  *ws.Hub
	fc   *fakeClock
	base time.Time // fc 原点：每用例真实当前时刻（期望值锚点，见 at 注释）

	hookMu    sync.Mutex
	hookCalls []wsHookCall
}

type wsHookCall struct {
	deviceID string
	lastSeen time.Time
}

func (fx *wsFixture) recordHook(_ context.Context, deviceID string, lastSeen time.Time) {
	fx.hookMu.Lock()
	defer fx.hookMu.Unlock()
	fx.hookCalls = append(fx.hookCalls, wsHookCall{deviceID: deviceID, lastSeen: lastSeen})
}

func (fx *wsFixture) hookCallsFor(deviceID string) []wsHookCall {
	fx.hookMu.Lock()
	defer fx.hookMu.Unlock()
	var out []wsHookCall
	for _, c := range fx.hookCalls {
		if c.deviceID == deviceID {
			out = append(out, c)
		}
	}
	return out
}

func newWSFixture(t *testing.T) *wsFixture {
	t.Helper()
	dsn := os.Getenv("DATABASE_URL")
	redisAddr := os.Getenv("REDIS_ADDR")
	if dsn == "" || redisAddr == "" {
		t.Skip("DATABASE_URL/REDIS_ADDR not set") // CI integration job 必设；本地无服务跳过属预期
	}
	ctx := context.Background()
	pool, err := store.NewPool(ctx, dsn)
	if err != nil {
		t.Fatalf("NewPool: %v", err)
	}
	t.Cleanup(pool.Close)
	db, err := pool.SQLDB()
	if err != nil {
		t.Fatalf("SQLDB: %v", err)
	}
	if err := store.Migrate(ctx, db); err != nil {
		t.Fatalf("Migrate: %v", err)
	}
	_ = db.Close()

	rdb, err := redisc.New(ctx, redisAddr, "")
	if err != nil {
		t.Fatalf("redisc.New: %v", err)
	}
	t.Cleanup(func() { _ = rdb.Close() })

	seed := make([]byte, 32)
	if _, err := rand.Read(seed); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	signer, err := auth.NewSignerFromSeedB64(base64.StdEncoding.EncodeToString(seed))
	if err != nil {
		t.Fatalf("NewSignerFromSeedB64: %v", err)
	}
	limiter := &ratelimit.Limiter{DB: pool}
	hub := ws.NewHub()
	base := time.Now().UTC().Truncate(time.Second) // 每用例原点：见 wsFixture.base 注释
	fc := newFakeClock(base)
	fx := &wsFixture{t: t, pool: pool, rdb: rdb, hub: hub, fc: fc, base: base}
	deps := wsDeps{
		Pool: pool, Signer: signer,
		Nonces:   &auth.NonceStore{DB: pool},
		Presence: &presence.Service{Redis: rdb, DB: pool},
		Hub:      hub, Limiter: limiter, Clock: fc,
		OnPeerOffline: fx.recordHook,
	}
	r := chi.NewRouter()
	r.Route("/api/v1/devices", func(dr chi.Router) {
		mountDevicesRoutes(dr, pool, deps.Nonces, signer, limiter)
	})
	r.Get("/api/v1/ws", wsHandler(deps))
	ts := httptest.NewServer(r)
	t.Cleanup(ts.Close)
	fx.ts = ts
	return fx
}

// wsItKey 一台设备的 ed25519 密钥（私钥仅存测试内——F8）。
type wsItKey struct {
	pubB64 string
	priv   ed25519.PrivateKey
}

func newWSItKey(t *testing.T) wsItKey {
	t.Helper()
	pub, priv, err := ed25519.GenerateKey(rand.Reader)
	if err != nil {
		t.Fatalf("GenerateKey: %v", err)
	}
	return wsItKey{pubB64: base64.StdEncoding.EncodeToString(pub), priv: priv}
}

func (k wsItKey) sign(t *testing.T, nonce string) string {
	t.Helper()
	return base64.StdEncoding.EncodeToString(ed25519.Sign(k.priv, []byte(auth.CanonicalNoncePrefix+nonce)))
}

// postIt 发 JSON POST（进程内唯一 XFF 主体，与其它集成测试的限流桶隔离）。
func (fx *wsFixture) postIt(t *testing.T, path string, body any) (int, map[string]any) {
	t.Helper()
	raw, err := json.Marshal(body)
	if err != nil {
		t.Fatalf("marshal: %v", err)
	}
	req, err := http.NewRequest(http.MethodPost, fx.ts.URL+path, strings.NewReader(string(raw)))
	if err != nil {
		t.Fatalf("NewRequest: %v", err)
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("X-Forwarded-For", fmt.Sprintf("198.51.100.%d", time.Now().UnixNano()%250+1))
	resp, err := fx.ts.Client().Do(req)
	if err != nil {
		t.Fatalf("POST %s: %v", path, err)
	}
	defer func() { _ = resp.Body.Close() }()
	var out map[string]any
	if err := json.NewDecoder(resp.Body).Decode(&out); err != nil {
		t.Fatalf("POST %s body not JSON: %v", path, err)
	}
	return resp.StatusCode, out
}

// registerDevice 注册一台设备并登记清理（含 Redis presence 键）。
func (fx *wsFixture) registerDevice(t *testing.T, k wsItKey, name string) string {
	t.Helper()
	code, reg := fx.postIt(t, "/api/v1/devices/register", map[string]any{
		"public_key": k.pubB64, "platform": "windows", "name": name,
	})
	if code != http.StatusOK {
		t.Fatalf("register status = %d body %v", code, reg)
	}
	deviceID := reg["device_id"].(string)
	ctx := context.Background()
	t.Cleanup(func() {
		_, _ = fx.pool.Exec(ctx, `DELETE FROM device_auth_challenges WHERE device_id = $1`, deviceID)
		_, _ = fx.pool.Exec(ctx, `DELETE FROM auth_attempts WHERE subject_kind = 'device' AND subject = $1`, deviceID)
		_, _ = fx.pool.Exec(ctx, `DELETE FROM lockouts WHERE subject_kind = 'device' AND subject = $1`, deviceID)
		_, _ = fx.pool.Exec(ctx, `DELETE FROM devices WHERE device_id = $1`, deviceID)
		_ = fx.rdb.Del(ctx, presence.Key(deviceID))
	})
	return deviceID
}

// dialWSIt 拨号 WS（5s 真实上限仅防悬挂，非等待窗口）。路径必须显式拼接：
// handler 挂在 /api/v1/ws，裸 base URL 会命中 404（coder/websocket Dial 不补路径，
// 实测：裸 URL → expected 101 but got 404）。
// 每拨号唯一 XFF（U-M1-02 判例：每测试唯一限流主体；公式同 postIt）：WS 升级请求
// 缺省不带 XFF，clientIP 落 RemoteAddr=127.0.0.1——全进程 WS 鉴权共享同一 IP 维限流
// 桶，连续两轮 -count=1 跑同一持久 DB 时 60s 窗口跨轮累积触 IPLimit(20)，有效鉴权
// 被 4401 拒杀（waitPresenceKey 自旋假失败；sessions_integration_test 的 WS 拨号
// 同判例带 XFF）。
func (fx *wsFixture) dialWSIt(t *testing.T) *ws.Conn {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	conn, err := ws.Dial(ctx, fx.ts.URL+"/api/v1/ws", &ws.DialOptions{
		HTTPHeader: http.Header{"X-Forwarded-For": []string{
			fmt.Sprintf("198.51.100.%d", time.Now().UnixNano()%250+1),
		}},
	})
	if err != nil {
		t.Fatalf("Dial: %v", err)
	}
	t.Cleanup(func() { _ = conn.Close(context.Background()) })
	return conn
}

// spinUntil 自旋等待条件成立（零 sleep）：等待对象是跨 goroutine 的可观察副作用
// 到达（Redis 写入/钩子计数/帧通道），非定时器到期（后者由 fakeClock 推进）；
// Gosched 让出调度即可（混入微等待反而引入真实时序依赖）。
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

// at 期望时刻（fixture.base 锚点）；atStr 为其 RFC3339Nano 串。
func (fx *wsFixture) at(off time.Duration) time.Time { return fx.base.Add(off) }

func (fx *wsFixture) atStr(off time.Duration) string { return fx.at(off).Format(time.RFC3339Nano) }

// presenceValue 读 presence 键原始值（不存在返回 ""）。
func (fx *wsFixture) presenceValue(t *testing.T, deviceID string) string {
	t.Helper()
	val, ok, err := fx.rdb.GetString(context.Background(), presence.Key(deviceID))
	if err != nil || !ok {
		return ""
	}
	return val
}

// waitPresenceKey 自旋等待鉴权成功侧证（Connect 写键）。
func (fx *wsFixture) waitPresenceKey(t *testing.T, deviceID string) {
	t.Helper()
	spinUntil(t, func() bool { return fx.presenceValue(t, deviceID) != "" })
}

// waitPresenceValue 自旋等待键值等于期望（读循环已处理指定入站帧的确定性侧证）。
func (fx *wsFixture) waitPresenceValue(t *testing.T, deviceID, want string) {
	t.Helper()
	spinUntil(t, func() bool { return fx.presenceValue(t, deviceID) == want })
}

// sendFrame 写一帧 JSON（wsAuthFrame/事件通用）。
func sendFrame(t *testing.T, conn *ws.Conn, v any) {
	t.Helper()
	raw, err := json.Marshal(v)
	if err != nil {
		t.Fatalf("marshal frame: %v", err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if err := conn.WriteText(ctx, raw); err != nil {
		t.Fatalf("WriteText: %v", err)
	}
}

// authConnect 走完 challenge → 拨号 → 首帧签名 → 鉴权成功双侧证（presence 键存在
// **且** hub 注册完成）。双同步点缺一不可（判例 CI 35721927117 / ECS 复现
// 2026-09-22）：presence 键在 wsServe 的 Connect 内先落（Redis SET 先于其 PG UPDATE
// 与 Hub.Add）——只等键时，高负载下服务端可能仍停在 Connect 的 PG 写上、Hub.Add
// 未执行，后续依赖「订阅推送可达该连接」的断言在无注册出站上落空（WL 用例 online
// 帧 delivered=0 → receivePresence 自旋 10s 假失败）。
// 纪律：键存在先于读循环武装定时器，故随后以 1s 推进 + device.online + 键值比对
// 作为「读循环已武装且处理入站」的最终同步点（见各用例）。
func (fx *wsFixture) authConnect(t *testing.T, k wsItKey, deviceID string) *ws.Conn {
	t.Helper()
	code, ch := fx.postIt(t, "/api/v1/devices/auth/challenge", map[string]any{"device_id": deviceID})
	if code != http.StatusOK {
		t.Fatalf("challenge status = %d body %v", code, ch)
	}
	nonce := ch["nonce"].(string)
	conn := fx.dialWSIt(t)
	sendFrame(t, conn, wsAuthFrame{DeviceID: deviceID, Nonce: nonce, Signature: k.sign(t, nonce)})
	fx.waitPresenceKey(t, deviceID)
	spinUntil(t, func() bool { return fx.hub.Online(deviceID) }) // Hub.Add 完成侧证
	return conn
}

// collectFrames 后台收集入站 text 帧（payload JSON 串）；连接关闭后 errChan 收到读错误。
func collectFrames(t *testing.T, conn *ws.Conn) (frames chan string, errChan chan error) {
	t.Helper()
	frames = make(chan string, 64)
	errChan = make(chan error, 1)
	go func() {
		for {
			ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
			kind, p, err := conn.ReadMessage(ctx)
			cancel()
			if err != nil {
				errChan <- err
				return
			}
			if kind == ws.MessageText {
				frames <- string(p)
			}
		}
	}()
	return frames, errChan
}

// envelope 解析信封帧（type/seq/ts/payload）。
type envelope struct {
	Type    string          `json:"type"`
	Seq     uint64          `json:"seq"`
	TS      time.Time       `json:"ts"`
	Payload json.RawMessage `json:"payload"`
}

// presencePayloadKeys device.presence 载荷（SRS :2111 逐字键名）。
type presencePayloadKeys struct {
	DeviceID   string    `json:"device_id"`
	Online     bool      `json:"online"`
	LastSeenAt time.Time `json:"last_seen_at"`
}

func receiveFrame(t *testing.T, frames chan string) envelope {
	t.Helper()
	var raw string
	spinUntil(t, func() bool {
		select {
		case raw = <-frames:
			return true
		default:
			return false
		}
	})
	var env envelope
	if err := json.Unmarshal([]byte(raw), &env); err != nil {
		t.Fatalf("frame not JSON: %v (%q)", err, raw)
	}
	return env
}

func receivePresence(t *testing.T, frames chan string, wantDevice string, wantOnline bool, wantSeen time.Time) envelope {
	t.Helper()
	env := receiveFrame(t, frames)
	if env.Type != ws.EventDevicePresence {
		t.Fatalf("type = %q, want %q", env.Type, ws.EventDevicePresence)
	}
	var p presencePayloadKeys
	if err := json.Unmarshal(env.Payload, &p); err != nil {
		t.Fatalf("payload not JSON: %v", err)
	}
	if p.DeviceID != wantDevice || p.Online != wantOnline || !p.LastSeenAt.Equal(wantSeen) {
		t.Fatalf("payload = %+v, want {%s %v %v}", p, wantDevice, wantOnline, wantSeen)
	}
	return env
}

// TestWSAuthSuccessPresenceKey 步骤⑤-①：鉴权成功 → 连接保持 + presence 键存在且
// TTL ∈ (0, 45]。连接保持的判定 = 推进过 AuthTimeout 窗口后读循环仍处理入站帧
// （键值推进到窗口后时刻）——若鉴权窗口未解除，此推进必致 close 4401、键值不再刷新。
func TestWSAuthSuccessPresenceKey(t *testing.T) {
	fx := newWSFixture(t)
	k := newWSItKey(t)
	dev := fx.registerDevice(t, k, "ws-auth-ok")

	conn := fx.authConnect(t, k, dev)
	ttl, err := fx.rdb.TTL(context.Background(), presence.Key(dev))
	if err != nil {
		t.Fatalf("TTL: %v", err)
	}
	if ttl <= 0 || ttl > presence.PresenceTTL {
		t.Fatalf("presence TTL = %v, want (0, %v]", ttl, presence.PresenceTTL)
	}
	if got := fx.presenceValue(t, dev); got != fx.atStr(0) {
		t.Fatalf("presence value = %q, want %q（Connect 写鉴权时刻）", got, fx.atStr(0))
	}

	// 推进过鉴权窗口：连接未关（读循环随后仍能处理帧）即窗口定时器已停
	fx.fc.Advance(ws.AuthTimeout)
	sendFrame(t, conn, map[string]any{"type": "device.online"})
	fx.waitPresenceValue(t, dev, fx.atStr(ws.AuthTimeout))
}

// TestWSAuthFailureMatrix 步骤⑤-②：错签 / 重放 nonce / 伪造 device_id / 窗口超时
// → 全部 close 4401，且负向断言未收到任何信封帧。
func TestWSAuthFailureMatrix(t *testing.T) {
	t.Run("wrong signature", func(t *testing.T) {
		fx := newWSFixture(t)
		k := newWSItKey(t)
		dev := fx.registerDevice(t, k, "ws-badsig")
		code, ch := fx.postIt(t, "/api/v1/devices/auth/challenge", map[string]any{"device_id": dev})
		if code != http.StatusOK {
			t.Fatalf("challenge status = %d", code)
		}
		nonce := ch["nonce"].(string)
		conn := fx.dialWSIt(t)
		// 签名串换成前缀+另一内容：内容与挑战不符即验签失败
		bogus := base64.StdEncoding.EncodeToString(ed25519.Sign(k.priv, []byte(auth.CanonicalNoncePrefix+"not-issued")))
		sendFrame(t, conn, wsAuthFrame{DeviceID: dev, Nonce: nonce, Signature: bogus})
		assertClose4401NoEnvelope(t, conn)
	})

	t.Run("replayed nonce", func(t *testing.T) {
		fx := newWSFixture(t)
		k := newWSItKey(t)
		dev := fx.registerDevice(t, k, "ws-replay")
		code, ch := fx.postIt(t, "/api/v1/devices/auth/challenge", map[string]any{"device_id": dev})
		if code != http.StatusOK {
			t.Fatalf("challenge status = %d", code)
		}
		nonce := ch["nonce"].(string)
		// 先经 REST token 通路消耗同一 nonce，再拿它连 WS → Consume 必败
		code, tok := fx.postIt(t, "/api/v1/devices/auth/token", map[string]any{
			"device_id": dev, "nonce": nonce, "signature": k.sign(t, nonce),
		})
		if code != http.StatusOK {
			t.Fatalf("token status = %d body %v", code, tok)
		}
		conn := fx.dialWSIt(t)
		sendFrame(t, conn, wsAuthFrame{DeviceID: dev, Nonce: nonce, Signature: k.sign(t, nonce)})
		assertClose4401NoEnvelope(t, conn)
	})

	t.Run("forged device id", func(t *testing.T) {
		fx := newWSFixture(t)
		attacker := newWSItKey(t)
		victim := newWSItKey(t)
		attackerID := fx.registerDevice(t, attacker, "ws-forger")
		victimID := fx.registerDevice(t, victim, "ws-victim")
		code, ch := fx.postIt(t, "/api/v1/devices/auth/challenge", map[string]any{"device_id": victimID})
		if code != http.StatusOK {
			t.Fatalf("challenge status = %d", code)
		}
		nonce := ch["nonce"].(string)
		conn := fx.dialWSIt(t)
		// A 的密钥签 B 的 nonce、自报 A：归属核对（nonceOwner==B ≠ A）必须拒绝
		sendFrame(t, conn, wsAuthFrame{DeviceID: attackerID, Nonce: nonce, Signature: attacker.sign(t, nonce)})
		assertClose4401NoEnvelope(t, conn)
	})

	t.Run("auth window timeout", func(t *testing.T) {
		fx := newWSFixture(t)
		k := newWSItKey(t)
		_ = fx.registerDevice(t, k, "ws-silent")
		conn := fx.dialWSIt(t)
		// 先入读再 WritePing（CI 35692818841 根因①）：库 v1.8.15 的 Ping 阻塞等对端
		// pong，而 pong 只在本端并发 Read 内被解析（conn_test.go 同实证）——读循环未
		// 启动则 WritePing 死等至 5s ctx 超时假失败；读循环同时承担 close4401 的自动
		// 应答握手，Advance 不被库内关闭等待拖住
		readErr := make(chan error, 1)
		go func() {
			_, _, err := conn.ReadMessage(context.Background())
			readErr <- err
		}()
		// WritePing 返回（pong 到手）⇒ 服务端必已进入首帧 ReadMessage（窗口定时器已
		// 武装），消除「Advance 早于定时器注册」竞态，零 sleep
		ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		if err := conn.WritePing(ctx); err != nil {
			t.Fatalf("WritePing sync: %v", err)
		}
		fx.fc.Advance(ws.AuthTimeout)
		err := <-readErr
		if err == nil {
			t.Fatal("ReadMessage after auth window: want close, got nil")
		}
		if got := websocket.CloseStatus(err); got != ws.CloseAuthFailed {
			t.Fatalf("close status = %d, want %d", got, ws.CloseAuthFailed)
		}
	})
}

// assertClose4401NoEnvelope 负向断言：首条到达即 close 4401（无任何信封帧先行）。
func assertClose4401NoEnvelope(t *testing.T, conn *ws.Conn) {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	_, _, err := conn.ReadMessage(ctx)
	if err == nil {
		t.Fatal("ReadMessage: want close 4401, got a frame")
	}
	if got := websocket.CloseStatus(err); got != ws.CloseAuthFailed {
		t.Fatalf("close status = %d, want %d", got, ws.CloseAuthFailed)
	}
}

// TestWSHeartbeatTimeout45s 步骤⑤-③（核心）：最后入站 + PresenceTTL → close 1001 +
// Redis 键删 + last_seen_at=最后入站 + 订阅者收 online:false + 钩子恰 1 次参数正确。
// 时序编排（零 sleep、无竞态）：
//
//	T0 鉴权（W、T）→ Advance(1s)=T1 T 发帧（T 定时器重挂 T1+45）
//	→ Advance(1s)=T2 W 发帧（W 定时器重挂 T2+45）
//	→ Advance(PresenceTTL-1s)=T2+44 ≥ T1+45 触发 T；W（T2+45=T1+46）恰不触发，
//	  保证订阅者连接存活收到 online:false。
func TestWSHeartbeatTimeout45s(t *testing.T) {
	fx := newWSFixture(t)
	wKey := newWSItKey(t)
	tKey := newWSItKey(t)
	watcher := fx.registerDevice(t, wKey, "ws-watcher")
	target := fx.registerDevice(t, tKey, "ws-target")

	wConn := fx.authConnect(t, wKey, watcher)
	wFrames, _ := collectFrames(t, wConn)
	fx.hub.Subscribe(watcher, target)

	tConn := fx.authConnect(t, tKey, target)
	_, tErr := collectFrames(t, tConn)

	// T 上线推送（T0 时刻，信封 last_seen_at=T0）
	receivePresence(t, wFrames, target, true, fx.at(0))

	// T 的入站帧推进 lastInbound 到 T1（键值同步 = 读循环已处理并重挂定时器）
	fx.fc.Advance(time.Second)
	sendFrame(t, tConn, map[string]any{"type": "device.online"})
	fx.waitPresenceValue(t, target, fx.atStr(time.Second))

	// W 的入站帧把 W 自身的判定点推到 T2+45，使其在 T 触发时仍存活可收推送
	fx.fc.Advance(time.Second)
	sendFrame(t, wConn, map[string]any{"type": "device.online"})
	fx.waitPresenceValue(t, watcher, fx.atStr(2*time.Second))

	// 45 s 判定：T1+45 到点（W 的 T2+45 差 1 s 不触发）
	fx.fc.Advance(presence.PresenceTTL - time.Second)

	// close 1001（spinUntil 而非 select/default：服务端 WriteClose 返回 ≠ collector
	// goroutine 已把错误送入 tErr——客户端「发出 close 回显」与「channel send」之间
	// 无 happens-before，负载/-race 慢调度下 default 分支可达假失败，审查轮 1 修复）
	var closeErr error
	spinUntil(t, func() bool {
		select {
		case closeErr = <-tErr:
			return true
		default:
			return false
		}
	})
	if got := websocket.CloseStatus(closeErr); got != ws.CloseHeartbeatTimeout {
		t.Fatalf("target close status = %d, want %d", got, ws.CloseHeartbeatTimeout)
	}
	// Redis 键被删
	if got := fx.presenceValue(t, target); got != "" {
		t.Fatalf("presence key must be deleted, got %q", got)
	}
	// devices.last_seen_at = 最后入站时刻（T1）
	var seen time.Time
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT last_seen_at FROM devices WHERE device_id = $1`, target).Scan(&seen); err != nil {
		t.Fatalf("query last_seen_at: %v", err)
	}
	if !seen.Equal(fx.at(time.Second)) {
		t.Fatalf("last_seen_at = %v, want %v", seen, fx.at(time.Second))
	}
	// 订阅者收到 device.presence{online:false}，last_seen_at = 最后入站
	receivePresence(t, wFrames, target, false, fx.at(time.Second))
	// OnPeerOffline 钩子：恰 1 次且参数 = (target, T1)
	spinUntil(t, func() bool { return len(fx.hookCallsFor(target)) == 1 })
	calls := fx.hookCallsFor(target)
	if !calls[0].lastSeen.Equal(fx.at(time.Second)) {
		t.Fatalf("hook lastSeen = %v, want %v", calls[0].lastSeen, fx.at(time.Second))
	}
	if n := len(fx.hookCallsFor(watcher)); n != 0 {
		t.Fatalf("watcher hook calls = %d, want 0（其判定点未到）", n)
	}
}

// TestWSClientCloseCleanupOnce 步骤⑤-④：客户端主动 close → 同一清理函数执行
// （sync.Once 幂等）→ 钩子恰 1 次；随后推进满 PresenceTTL 不再二次触发。
func TestWSClientCloseCleanupOnce(t *testing.T) {
	fx := newWSFixture(t)
	k := newWSItKey(t)
	dev := fx.registerDevice(t, k, "ws-bye")

	conn := fx.authConnect(t, k, dev)
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if err := conn.WriteClose(ctx, 1000, "bye"); err != nil {
		t.Fatalf("client close: %v", err)
	}

	// 清理路径执行（钩子恰 1 次，参数 = 最后入站 = 鉴权时刻 T0）
	spinUntil(t, func() bool { return len(fx.hookCallsFor(dev)) == 1 })
	if got := fx.presenceValue(t, dev); got != "" {
		t.Fatalf("presence key must be deleted on close, got %q", got)
	}
	var seen time.Time
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT last_seen_at FROM devices WHERE device_id = $1`, dev).Scan(&seen); err != nil {
		t.Fatalf("query last_seen_at: %v", err)
	}
	if !seen.Equal(fx.at(0)) {
		t.Fatalf("last_seen_at = %v, want %v", seen, fx.at(0))
	}

	// 双触发不重复：离线定时器已被清理 Stop，推进满窗口钩子计数不变
	fx.fc.Advance(presence.PresenceTTL)
	if n := len(fx.hookCallsFor(dev)); n != 1 {
		t.Fatalf("hook calls after full window = %d, want 1（Once 幂等）", n)
	}
}

// TestWSHeartbeatRefreshKeepsOnline 步骤⑤-⑤：入站帧刷新判定点——T0+15 发帧后，
// 再推进 PresenceTTL-1s 不误杀（仍在线、读循环仍处理帧、钩子 0 次）。
func TestWSHeartbeatRefreshKeepsOnline(t *testing.T) {
	fx := newWSFixture(t)
	k := newWSItKey(t)
	dev := fx.registerDevice(t, k, "ws-refresh")

	conn := fx.authConnect(t, k, dev)
	_, errChan := collectFrames(t, conn)

	// 心跳窗口推进：服务端 ping（读循环旁路）被客户端读循环自动 pong，不产生数据帧
	fx.fc.Advance(presence.HeartbeatInterval)
	select {
	case err := <-errChan:
		t.Fatalf("connection closed by heartbeat window: %v", err)
	default:
	}

	// T0+15 入站帧刷新判定点至 T0+60
	sendFrame(t, conn, map[string]any{"type": "device.online"})
	fx.waitPresenceValue(t, dev, fx.atStr(presence.HeartbeatInterval))

	// 再推进 PresenceTTL-1s：距最后入站 44s < 45s，不判定离线
	fx.fc.Advance(presence.PresenceTTL - time.Second)
	sendFrame(t, conn, map[string]any{"type": "device.online"})
	fx.waitPresenceValue(t, dev, fx.atStr(presence.HeartbeatInterval+presence.PresenceTTL-time.Second))

	if got := fx.presenceValue(t, dev); got == "" {
		t.Fatal("presence key must still exist (not killed)")
	}
	if n := len(fx.hookCallsFor(dev)); n != 0 {
		t.Fatalf("hook calls = %d, want 0（未误杀）", n)
	}
}

// TestWSOutboundEventWhitelistNegative 步骤⑤-⑥：收集全部收到帧的 type →
// 断言 ⊆ 出站 7 事件集合（规则 H：响应面不得出现任何自造事件名）。
func TestWSOutboundEventWhitelistNegative(t *testing.T) {
	whitelist := map[string]bool{
		"device.presence": true, "pair.request": true, "pair.accepted": true,
		"pair.rejected": true, "pair.timeout": true, "transfer.incoming": true,
		"transfer.paused": true,
	}
	fx := newWSFixture(t)
	wKey := newWSItKey(t)
	tKey := newWSItKey(t)
	watcher := fx.registerDevice(t, wKey, "ws-wl-watcher")
	target := fx.registerDevice(t, tKey, "ws-wl-target")

	wConn := fx.authConnect(t, wKey, watcher)
	wFrames, _ := collectFrames(t, wConn)
	fx.hub.Subscribe(watcher, target)

	tConn := fx.authConnect(t, tKey, target)
	// 自造事件名入站：必须被忽略且不关连接（T 随后仍能收发、判定照常）
	sendFrame(t, tConn, map[string]any{"type": "pair.gossip", "x": 1})
	sendFrame(t, tConn, map[string]any{"type": "device.online"})
	fx.waitPresenceValue(t, target, fx.atStr(0))

	// 客户端关闭 → 离线推送抵达订阅者
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if err := tConn.WriteClose(ctx, 1000, "bye"); err != nil {
		t.Fatalf("target close: %v", err)
	}
	receivePresence(t, wFrames, target, true, fx.at(0))
	receivePresence(t, wFrames, target, false, fx.at(0))

	// 负向清点：非阻塞耗尽剩余帧（此刻应恰为空），逐帧对照白名单
	for {
		select {
		case raw := <-wFrames:
			var env envelope
			if err := json.Unmarshal([]byte(raw), &env); err != nil {
				t.Fatalf("frame not JSON: %v", err)
			}
			if !whitelist[env.Type] {
				t.Fatalf("event type %q violates outbound whitelist (rule H)", env.Type)
			}
		default:
			return
		}
	}
}
