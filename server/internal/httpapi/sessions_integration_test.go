//go:build integration

// 会话端点 / pair 信令 / sweeper / FR-4.6d,e 集成测试（Task 6 步骤⑤，真 PG + 真 Redis，
// fakeClock 注入零 sleep）。内部测试包（package httpapi）：StartSweeper 入参 sessionDeps
// 为包内聚合，且复用 ws_integration_test.go 的 fakeClock/spinUntil/sendFrame/
// collectFrames/envelope/receiveFrame/newWSItKey。fixture 经 NewRouter 全量装配——
// OnPeerOffline 真钩子由 router.go 装配处注入（§9 T6 分期），sweeper 由用例显式启动
// （生产装配位 = main.go）。限流主体：每 fixture 独占一个 TESTNET-3 IP（REST XFF 与
// WS 拨号 XFF 同值——WS 鉴权 Check/Record 的 IP 桶与既有 ws/pair 集成测试互不串扰）。
package httpapi

import (
	"context"
	"crypto/ed25519"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/coder/websocket"

	"github.com/Haijie-Lee/AeroFold/server/internal/allowlist"
	"github.com/Haijie-Lee/AeroFold/server/internal/audit"
	"github.com/Haijie-Lee/AeroFold/server/internal/auth"
	"github.com/Haijie-Lee/AeroFold/server/internal/candidates"
	"github.com/Haijie-Lee/AeroFold/server/internal/diag"
	"github.com/Haijie-Lee/AeroFold/server/internal/files"
	"github.com/Haijie-Lee/AeroFold/server/internal/keys"
	"github.com/Haijie-Lee/AeroFold/server/internal/presence"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/redisc"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayoffer"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayquota"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
	"github.com/Haijie-Lee/AeroFold/server/internal/tus"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
)

// sessIPSeq fixture 序号源：TESTNET-3 末字节逐 fixture 递增（%250+1），限流桶按
// fixture 隔离——单桶 20/60s（IPLimit），多 fixture 共桶会贴线 429。
var sessIPSeq atomic.Int32

// sessFixture 会话集成测试栈：NewRouter 全量装配（devices/pair/sessions/allowlist/
// receive/ws 六组同挂——§9 挂载表前置全数满足 → OnPeerOffline 真钩子就位）。
type sessFixture struct {
	t     *testing.T
	ts    *httptest.Server
	pool  *store.Pool
	rdb   *redisc.Client
	hub   *ws.Hub
	fc    *fakeClock
	base  time.Time // fc 原点：各用例期望值以此为锚（不用包级 wsItBase——fixture 每用例新建）
	ip    string
	cands *candidates.Store   // candidates 双路由消费同一实例（U-M1-04 T3；终态清理用例直调 Drop）
	relay *relayoffer.Service // 注入的 minter（nil = 未注入——票 Verify 用例经它取同 key）
}

func newSessFixture(t *testing.T) *sessFixture { return newSessFixtureRelay(t, nil) }

// newSessFixtureRelay 同上栈但注入 relayoffer.Service（U-M2-03 T2 集成测试专用；
// relay nil = 既有行为：不挂 relay-offer 路由、accept 推送静默跳过）。非 nil 时
// accept 后当事方各多收一帧 connect.session_offer（插入点 = pair.accepted 后）——
// 消费既有帧序的用例一律不得改走本构造器。既有签名不动（U-M2-06 litmus-C2），
// 装配体下沉 newSessFixtureStack 与配额注入变体共用。
func newSessFixtureRelay(t *testing.T, relay *relayoffer.Service) *sessFixture {
	return newSessFixtureStack(t, relay, 0)
}

// newSessFixtureStack 全栈装配原点（U-M2-06 T1 litmus-C2 拆出）：quotaBytes 由
// 配额注入变体（relayusage_integration_test newSessFixtureQuota）直传，既有两
// 构造器传 0——恒装配语义（R2-B5：quota=0 也装配，off=Remaining 内 unlimited，
// 与 main.go 生产装配同源）。quota 工厂默认=主池恒装配（生产同源）；换装入口
// 见 newSessFixtureStackQuota（U-M2-06 T2 fail-open 已关闭池注入面）。
func newSessFixtureStack(t *testing.T, relay *relayoffer.Service, quotaBytes int64) *sessFixture {
	return newSessFixtureStackQuota(t, relay, func(pool *store.Pool) *relayquota.Service {
		return relayquota.NewService(pool, quotaBytes)
	})
}

// newSessFixtureStackQuota 全栈装配工厂原点（U-M2-06 T2 拆出）：quotaFn 决定
// RelayQuota 装配（入参=fixture 主池；fail-open 用例换指向已关闭独立池的
// Service——fresh-F7 注入手形），其余装配体与 T1 版逐字同源。既有构造器链
// （newSessFixture/newSessFixtureRelay/newSessFixtureQuota）经默认工厂进本函数，
// 装配语义零漂移。
func newSessFixtureStackQuota(t *testing.T, relay *relayoffer.Service, quotaFn func(*store.Pool) *relayquota.Service) *sessFixture {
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
	keySvc := &keys.Service{DB: pool, Hasher: &keys.Hasher{Pepper: []byte("aerofold-integration-pepper-0123456789abcdef")}}
	hub := ws.NewHub()
	base := time.Now().UTC().Truncate(time.Second)
	fc := newFakeClock(base)
	candStore := candidates.New()
	// filesSvc 单实例双注入（Files 与 Tus.Files 同源——tus 落库全程经 files 扩展方法）
	filesSvc := &files.Service{DB: pool}
	// quotaSvc 恒装配（U-M2-06 litmus-C2/R2-B5：quotaBytes=0 也装配，与生产同语义
	// ——off 只关判定不关记账），RelayQuota 路由挂载与 usage 用例注入同一实例；
	// 经 quotaFn 工厂产出（T2 fail-open 用例换已关闭独立池 Service）
	quotaSvc := quotaFn(pool)
	fx := &sessFixture{t: t, pool: pool, rdb: rdb, hub: hub, fc: fc, base: base,
		ip: fmt.Sprintf("203.0.113.%d", sessIPSeq.Add(1)%250+1), cands: candStore, relay: relay}
	mux, err := NewRouter(Config{
		Version: "sess-it", Pool: pool, Signer: signer,
		Limiter: &ratelimit.Limiter{DB: pool}, Keys: keySvc,
		Allowlist: &allowlist.Service{DB: pool}, Auditor: &audit.Logger{DB: pool},
		Sessions: &session.Service{DB: pool}, Files: filesSvc,
		Candidates: candStore,
		RelayOffer: relay,
		RelayQuota: quotaSvc,
		Diag:       diag.NewService(pool), Tus: tus.NewService(pool, filesSvc),
		Redis: rdb, Presence: &presence.Service{Redis: rdb, DB: pool}, Hub: hub, Clock: fc,
	})
	if err != nil {
		t.Fatalf("NewRouter: %v", err)
	}
	fx.ts = httptest.NewServer(mux)
	t.Cleanup(fx.ts.Close)
	// 本 fixture 专属 IP 桶清理（pairFixture.cleanupIP 同口径，防跨运行残留漂移）
	t.Cleanup(func() {
		_, _ = pool.Exec(ctx, `DELETE FROM auth_attempts WHERE subject_kind = 'ip' AND subject = $1`, fx.ip)
	})
	return fx
}

// sessDevice 一台测试设备（REST token + ed25519 私钥 + 指纹——allowlist A7 用例需要）。
type sessDevice struct {
	id, token, fp string
	priv          ed25519.PrivateKey
}

// register 注册 + 换 token + 全链 cleanup（白名单行先行——sender_device_id 无 FK 但
// owner_device_id REFERENCES devices，先删白名单再删设备行防死链）。
func (fx *sessFixture) register(name string) sessDevice {
	t := fx.t
	k := newWSItKey(t)
	pub, err := base64.StdEncoding.DecodeString(k.pubB64)
	if err != nil {
		t.Fatalf("decode pub: %v", err)
	}
	sum := sha256.Sum256(pub)
	code, reg := fx.sessPost("/api/v1/devices/register", map[string]any{
		"public_key": k.pubB64, "platform": "macos", "name": name,
	})
	if code != http.StatusOK {
		t.Fatalf("register = %d (%v)", code, reg)
	}
	id := reg["device_id"].(string)
	code, ch := fx.sessPost("/api/v1/devices/auth/challenge", map[string]any{"device_id": id})
	if code != http.StatusOK {
		t.Fatalf("challenge = %d (%v)", code, ch)
	}
	nonce := ch["nonce"].(string)
	code, tok := fx.sessPost("/api/v1/devices/auth/token", map[string]any{
		"device_id": id, "nonce": nonce, "signature": k.sign(t, nonce),
	})
	if code != http.StatusOK {
		t.Fatalf("token = %d (%v)", code, tok)
	}
	dev := sessDevice{id: id, token: tok["device_token"].(string), priv: k.priv,
		fp: hex.EncodeToString(sum[:])}
	ctx := context.Background()
	t.Cleanup(func() {
		_, _ = fx.pool.Exec(ctx, `DELETE FROM sender_allowlist WHERE owner_device_id = $1 OR sender_device_id = $1`, id)
		// sessions 删除经 FK ON DELETE CASCADE 带走 transfer_events
		_, _ = fx.pool.Exec(ctx, `DELETE FROM sessions WHERE sender_device_id = $1 OR receiver_device_id = $1`, id)
		_, _ = fx.pool.Exec(ctx, `DELETE FROM receive_keys WHERE device_id = $1`, id)
		_, _ = fx.pool.Exec(ctx, `DELETE FROM key_audit_log WHERE actor_device_id = $1`, id)
		_, _ = fx.pool.Exec(ctx, `DELETE FROM device_auth_challenges WHERE device_id = $1`, id)
		_, _ = fx.pool.Exec(ctx, `DELETE FROM auth_attempts WHERE subject = $1`, id)
		_, _ = fx.pool.Exec(ctx, `DELETE FROM lockouts WHERE subject_kind = 'device' AND subject = $1`, id)
		_, _ = fx.pool.Exec(ctx, `DELETE FROM devices WHERE device_id = $1`, id)
		_ = fx.rdb.Del(ctx, presence.Key(id))
	})
	return dev
}

// sessPost 免鉴权 JSON POST（register/challenge/token；XFF = fixture 专属 IP）。
func (fx *sessFixture) sessPost(path string, body any) (int, map[string]any) {
	t := fx.t
	raw, err := json.Marshal(body)
	if err != nil {
		t.Fatalf("marshal: %v", err)
	}
	req, err := http.NewRequest(http.MethodPost, fx.ts.URL+path, strings.NewReader(string(raw)))
	if err != nil {
		t.Fatalf("NewRequest: %v", err)
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("X-Forwarded-For", fx.ip)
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

// sessAuthed 带 Bearer 的任意方法请求，返回原始响应体（形状长度断言与错误码负向
// 断言按 map/子串双口径）；body nil = 无体（GET / accept）。
func (fx *sessFixture) sessAuthed(method, path, token string, body any) (int, []byte) {
	t := fx.t
	var rd io.Reader
	if body != nil {
		raw, err := json.Marshal(body)
		if err != nil {
			t.Fatalf("marshal: %v", err)
		}
		rd = strings.NewReader(string(raw))
	}
	req, err := http.NewRequest(method, fx.ts.URL+path, rd)
	if err != nil {
		t.Fatalf("NewRequest: %v", err)
	}
	req.Header.Set("Authorization", "Bearer "+token)
	req.Header.Set("X-Forwarded-For", fx.ip)
	if body != nil {
		req.Header.Set("Content-Type", "application/json")
	}
	resp, err := fx.ts.Client().Do(req)
	if err != nil {
		t.Fatalf("%s %s: %v", method, path, err)
	}
	defer func() { _ = resp.Body.Close() }()
	raw, err := io.ReadAll(resp.Body)
	if err != nil {
		t.Fatalf("%s %s read body: %v", method, path, err)
	}
	return resp.StatusCode, raw
}

// sessDecode 响应体解码为通用对象。
func sessDecode(t *testing.T, raw []byte) map[string]any {
	t.Helper()
	var m map[string]any
	if err := json.Unmarshal(raw, &m); err != nil {
		t.Fatalf("body not JSON: %v (%s)", err, raw)
	}
	return m
}

// sessCreateKey 以 receiver token 签发 temp 密钥（600s TTL，配对链路标准输入）。
func (fx *sessFixture) sessCreateKey(receiver sessDevice) (plaintext, keyID string) {
	t := fx.t
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/receive/keys", receiver.token,
		map[string]any{"type": "temp", "ttl_seconds": 600})
	if code != http.StatusCreated {
		t.Fatalf("create key = %d (%s)", code, raw)
	}
	m := sessDecode(t, raw)
	return m["plaintext"].(string), m["key_id"].(string)
}

// sessPairPending 走 /pair 全链建 pending 会话（receiver 必须已在线——用例先 sessConnect）。
func (fx *sessFixture) sessPairPending(sender sessDevice, plaintext string) string {
	t := fx.t
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/pair", sender.token, map[string]any{
		"key": plaintext, "device_id": sender.id,
		"files": []map[string]any{{"rel_path": "a.txt", "size": 10, "hash": "h1"}},
	})
	if code != http.StatusOK {
		t.Fatalf("pair = %d (%s)", code, raw)
	}
	m := sessDecode(t, raw)
	if m["state"] != "pending" {
		t.Fatalf("pair state = %v, want pending (%v)", m["state"], m)
	}
	return m["session_id"].(string)
}

// sessConnect 走 challenge → 拨号（XFF 同 fixture 桶）→ 首帧签名 → presence 键侧证。
func (fx *sessFixture) sessConnect(d sessDevice) *ws.Conn {
	t := fx.t
	code, ch := fx.sessPost("/api/v1/devices/auth/challenge", map[string]any{"device_id": d.id})
	if code != http.StatusOK {
		t.Fatalf("challenge = %d (%v)", code, ch)
	}
	nonce := ch["nonce"].(string)
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	conn, err := ws.Dial(ctx, fx.ts.URL+"/api/v1/ws", &ws.DialOptions{
		HTTPHeader: http.Header{"X-Forwarded-For": []string{fx.ip}},
	})
	if err != nil {
		t.Fatalf("Dial: %v", err)
	}
	t.Cleanup(func() { _ = conn.Close(context.Background()) })
	sendFrame(t, conn, wsAuthFrame{DeviceID: d.id, Nonce: nonce,
		Signature: base64.StdEncoding.EncodeToString(ed25519.Sign(d.priv, []byte(auth.CanonicalNoncePrefix+nonce)))})
	fx.spinPresenceKey(d.id)
	return conn
}

func (fx *sessFixture) spinPresenceKey(deviceID string) {
	t := fx.t
	spinUntil(t, func() bool {
		_, ok, _ := fx.rdb.GetString(context.Background(), presence.Key(deviceID))
		return ok
	})
}

// sessWaitPresenceAt 自旋等 presence 键值 = 指定时刻（读循环已处理该时刻入站帧的
// 确定性侧证——ws_fixture 的 waitPresenceValue 同法，锚为本 fixture 的 base）。
func (fx *sessFixture) sessWaitPresenceAt(deviceID string, at time.Time) {
	t := fx.t
	want := at.Format(time.RFC3339Nano)
	spinUntil(t, func() bool {
		v, ok, _ := fx.rdb.GetString(context.Background(), presence.Key(deviceID))
		return ok && v == want
	})
}

// sessState 读会话 (state, pause_reason) 投影。
func (fx *sessFixture) sessState(t *testing.T, sid string) (string, *string) {
	t.Helper()
	var state string
	var pause *string
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT state, pause_reason FROM sessions WHERE session_id = $1`, sid).Scan(&state, &pause); err != nil {
		t.Fatalf("session row %s: %v", sid, err)
	}
	return state, pause
}

// TestSessionAcceptFullChain brief ⑤-①：temp pending → accept → 200 {} + state=
// accepted + used_at 非空（F3 消耗时点）+ 发送端收 pair.accepted 且 candidates 恒为
// 空数组（逐字 "candidates":[]——A8④ 键名）+ A5 形状 GET 双视角可见。
func TestSessionAcceptFullChain(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("sess-accept-sender")
	receiver := fx.register("sess-accept-receiver")
	plain, keyID := fx.sessCreateKey(receiver)

	rConn := fx.sessConnect(receiver)
	rFrames, _ := collectFrames(t, rConn)
	sConn := fx.sessConnect(sender)
	sFrames, _ := collectFrames(t, sConn)

	sid := fx.sessPairPending(sender, plain)
	if env := receiveFrame(t, rFrames); env.Type != "pair.request" {
		t.Fatalf("type = %q, want pair.request", env.Type)
	}

	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/accept", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("accept = %d (%s)", code, raw)
	}
	if m := sessDecode(t, raw); len(m) != 0 {
		t.Fatalf("accept body = %v, want {}", m)
	}
	// DB 成对断言：accepted + used_at 落笔（消耗发生在 accept 而非 /pair）
	var state string
	var used *time.Time
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT s.state, k.used_at FROM sessions s JOIN receive_keys k ON k.key_id = s.key_id
		  WHERE s.session_id = $1 AND k.key_id = $2`, sid, keyID).Scan(&state, &used); err != nil {
		t.Fatalf("session row: %v", err)
	}
	if state != "accepted" || used == nil {
		t.Fatalf("session = (%q, used_at=%v), want (accepted, non-nil)", state, used)
	}
	// 发送端收 pair.accepted：candidates 键恒存在且为空数组
	env := receiveFrame(t, sFrames)
	if env.Type != "pair.accepted" {
		t.Fatalf("type = %q, want pair.accepted", env.Type)
	}
	if !strings.Contains(string(env.Payload), `"candidates":[]`) {
		t.Fatalf("pair.accepted payload = %s, want \"candidates\":[]", env.Payload)
	}
	var acc struct {
		SessionID  string   `json:"session_id"`
		Candidates []string `json:"candidates"`
	}
	if err := json.Unmarshal(env.Payload, &acc); err != nil {
		t.Fatalf("payload: %v", err)
	}
	if acc.SessionID != sid {
		t.Fatalf("payload session_id = %q, want %q", acc.SessionID, sid)
	}

	// A5 形状：sender 视角 GET 恰 10 字段 + accepted_at UTC Z
	code, raw = fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid, sender.token, nil)
	if code != http.StatusOK {
		t.Fatalf("get(sender) = %d (%s)", code, raw)
	}
	m := sessDecode(t, raw)
	if len(m) != 10 {
		t.Fatalf("A5 fields = %d (%v), want exactly 10", len(m), m)
	}
	if m["state"] != "accepted" || m["key_type"] != "temp" || m["session_id"] != sid {
		t.Fatalf("A5 core = %v, want state=accepted key_type=temp session_id=%s", m, sid)
	}
	if v, _ := m["total_bytes"].(float64); v != 10 {
		t.Errorf("total_bytes = %v, want 10", m["total_bytes"])
	}
	accAt, _ := m["accepted_at"].(string)
	if !strings.HasSuffix(accAt, "Z") {
		t.Errorf("accepted_at = %q, want UTC Z suffix", accAt)
	}
	// receiver 视角同可见（当事方双方）
	code, raw = fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid, receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("get(receiver) = %d (%s)", code, raw)
	}
}

// TestSessionAcceptDoubleSpendKeepsPending brief ⑤-②：同一 temp 密钥两个 pending
// 会话 → 先 accept 成功、后 accept 409 KEY_ALREADY_USED（ConsumeByKeyID 条件 UPDATE
// 0 行路径）且后者 state 仍为 pending（F4 成对断言）+ used_at 恰一次落笔（无双花）。
func TestSessionAcceptDoubleSpendKeepsPending(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("sess-dspend-sender")
	receiver := fx.register("sess-dspend-receiver")
	plain, keyID := fx.sessCreateKey(receiver)
	fx.sessConnect(receiver)

	sid1 := fx.sessPairPending(sender, plain)
	sid2 := fx.sessPairPending(sender, plain)

	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid1+"/accept", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("first accept = %d (%s)", code, raw)
	}
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid2+"/accept", receiver.token, nil)
	if code != http.StatusConflict {
		t.Fatalf("second accept = %d (%s), want 409", code, raw)
	}
	if got := sessDecode(t, raw)["error"]; got != "KEY_ALREADY_USED" {
		t.Fatalf("error = %v, want KEY_ALREADY_USED", got)
	}
	// F4 成对断言：败者会话保持 pending（消耗失败不得已迁移状态）
	state1, _ := fx.sessState(t, sid1)
	state2, _ := fx.sessState(t, sid2)
	if state1 != "accepted" || state2 != "pending" {
		t.Fatalf("states = (%q, %q), want (accepted, pending)", state1, state2)
	}
	// 双花负向：used_at 恰一次落笔
	var usedRows int
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT count(*) FROM receive_keys WHERE key_id = $1 AND used_at IS NOT NULL`, keyID).Scan(&usedRows); err != nil {
		t.Fatalf("used count: %v", err)
	}
	if usedRows != 1 {
		t.Fatalf("used rows = %d, want exactly 1", usedRows)
	}
}

// TestSessionRejectFullChain brief ⑤-③：reason 落 reject_reason + 发送端收
// pair.rejected{session_id,reason}；空 reason / 257 字符 → 400 VALIDATION_FAILED
// 且会话保持 pending（400 不产生状态副作用）。
func TestSessionRejectFullChain(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("sess-reject-sender")
	receiver := fx.register("sess-reject-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	rConn := fx.sessConnect(receiver)
	rFrames, _ := collectFrames(t, rConn)
	sConn := fx.sessConnect(sender)
	sFrames, _ := collectFrames(t, sConn)
	sid := fx.sessPairPending(sender, plain)
	if env := receiveFrame(t, rFrames); env.Type != "pair.request" {
		t.Fatalf("type = %q, want pair.request", env.Type)
	}

	// 校验负向：空 reason 与超长（257 字符）→ 400 VALIDATION_FAILED
	for name, reason := range map[string]string{"empty": "", "257 chars": strings.Repeat("x", 257)} {
		code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/reject", receiver.token,
			map[string]any{"reason": reason})
		if code != http.StatusBadRequest {
			t.Fatalf("reject(%s) = %d (%s), want 400", name, code, raw)
		}
		if got := sessDecode(t, raw)["error"]; got != "VALIDATION_FAILED" {
			t.Fatalf("reject(%s) error = %v, want VALIDATION_FAILED", name, got)
		}
	}
	if state, _ := fx.sessState(t, sid); state != "pending" {
		t.Fatalf("state after 400s = %q, want pending", state)
	}

	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/reject", receiver.token,
		map[string]any{"reason": "busy now"})
	if code != http.StatusOK {
		t.Fatalf("reject = %d (%s)", code, raw)
	}
	if m := sessDecode(t, raw); len(m) != 0 {
		t.Fatalf("reject body = %v, want {}", m)
	}
	// DB：state=rejected + reject_reason 落库
	var state string
	var rejectReason *string
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT state, reject_reason FROM sessions WHERE session_id = $1`, sid).Scan(&state, &rejectReason); err != nil {
		t.Fatalf("session row: %v", err)
	}
	if state != "rejected" || rejectReason == nil || *rejectReason != "busy now" {
		t.Fatalf("session = (%q, %v), want (rejected, busy now)", state, rejectReason)
	}
	// 发送端收 pair.rejected 逐字载荷
	env := receiveFrame(t, sFrames)
	if env.Type != "pair.rejected" {
		t.Fatalf("type = %q, want pair.rejected", env.Type)
	}
	var rj struct {
		SessionID string `json:"session_id"`
		Reason    string `json:"reason"`
	}
	if err := json.Unmarshal(env.Payload, &rj); err != nil {
		t.Fatalf("payload: %v", err)
	}
	if rj.SessionID != sid || rj.Reason != "busy now" {
		t.Fatalf("pair.rejected payload = %+v, want session_id=%s reason=%q", rj, sid, "busy now")
	}
}

// TestSessionPartyScoped404 brief ⑤-④：非当事方 GET → 404；sender（当事方但非
// receiver）调 accept → 404——查无与非当事方同码同信封，不泄露存在性。
func TestSessionPartyScoped404(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("sess-404-sender")
	receiver := fx.register("sess-404-receiver")
	stranger := fx.register("sess-404-stranger")
	plain, _ := fx.sessCreateKey(receiver)
	fx.sessConnect(receiver)
	sid := fx.sessPairPending(sender, plain)

	for _, tc := range []struct {
		name   string
		method string
		path   string
		token  string
	}{{"stranger get", http.MethodGet, "/api/v1/sessions/" + sid, stranger.token},
		{"stranger accept", http.MethodPost, "/api/v1/sessions/" + sid + "/accept", stranger.token},
		{"sender accept (not receiver)", http.MethodPost, "/api/v1/sessions/" + sid + "/accept", sender.token},
		{"missing id get", http.MethodGet, "/api/v1/sessions/sess_missing0000000000", sender.token}} {
		code, raw := fx.sessAuthed(tc.method, tc.path, tc.token, nil)
		if code != http.StatusNotFound {
			t.Fatalf("%s = %d (%s), want 404", tc.name, code, raw)
		}
		if got := sessDecode(t, raw)["error"]; got != "SESSION_NOT_FOUND" {
			t.Fatalf("%s error = %v, want SESSION_NOT_FOUND", tc.name, got)
		}
	}
	// 404 语义不泄露：真会话未被这些调用扰动，当事方仍可见 pending
	if state, _ := fx.sessState(t, sid); state != "pending" {
		t.Fatalf("state = %q, want untouched pending", state)
	}
}

// TestSweeperExpiresPendingPushesTimeout brief ⑤-⑤：pending 过 ConfirmTimeout →
// expired + 双方各收一帧 pair.timeout（零 sleep）。会话直建（created_at 锚定 fc.base
// ——HTTP 建会话用真实时钟，锚进 fakeClock 需脆弱的 setup 时长假设；Sweep 严格大于
// 边界已由 Task 4 TestSweepBuckets 钉死，本用例聚焦 tick 网格与双端推送）。
// 步进推进：任一步 ≤40s 保两端 45s 心跳窗口存活；每步入站帧刷新判定点并以 presence
// 值为「读循环已处理」侧证。推进总量 136s = ConfirmTimeout + SweepInterval + 1——
// tick 网格为 base+15k，恰等 cutoff（base+120 tick 的 cutoff=base）不迁移，过期
// 发生在 tick@135（cutoff=base+15 > created_at）。
func TestSweeperExpiresPendingPushesTimeout(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("sess-sweep-sender")
	receiver := fx.register("sess-sweep-receiver")
	// key_id 列 REFERENCES receive_keys（可空但非空串，Create 不做归一）——直建会话必须挂真密钥行
	_, keyID := fx.sessCreateKey(receiver)
	svc := &session.Service{DB: fx.pool}
	rec, err := svc.Create(context.Background(), sender.id, receiver.id, keyID, "temp", session.StatePending, 10, fx.base)
	if err != nil {
		t.Fatalf("Create: %v", err)
	}
	StartSweeper(context.Background(), sessionDeps{Pool: fx.pool, Sessions: svc, Hub: fx.hub}, fx.fc)

	sConn := fx.sessConnect(sender)
	sFrames, _ := collectFrames(t, sConn)
	rConn := fx.sessConnect(receiver)
	rFrames, _ := collectFrames(t, rConn)

	for _, step := range []struct {
		advance time.Duration
		at      time.Time
	}{{40 * time.Second, fx.base.Add(40 * time.Second)},
		{40 * time.Second, fx.base.Add(80 * time.Second)},
		{40 * time.Second, fx.base.Add(120 * time.Second)}} {
		fx.fc.Advance(step.advance)
		sendFrame(t, sConn, map[string]any{"type": "device.online"})
		sendFrame(t, rConn, map[string]any{"type": "device.online"})
		fx.sessWaitPresenceAt(sender.id, step.at)
		fx.sessWaitPresenceAt(receiver.id, step.at)
	}
	fx.fc.Advance(16 * time.Second)

	// DB：pending → expired（严格大于边界的恰等负向归 Task 4）
	state, _ := fx.sessState(t, rec.ID)
	if state != "expired" {
		t.Fatalf("state = %q, want expired", state)
	}
	// 双方各收恰一帧 pair.timeout{"session_id"}（载荷恰 1 键）
	for _, tc := range []struct {
		name   string
		frames chan string
	}{{"sender", sFrames}, {"receiver", rFrames}} {
		env := receiveFrame(t, tc.frames)
		if env.Type != "pair.timeout" {
			t.Fatalf("%s type = %q, want pair.timeout", tc.name, env.Type)
		}
		var p map[string]any
		if err := json.Unmarshal(env.Payload, &p); err != nil {
			t.Fatalf("%s payload: %v", tc.name, err)
		}
		if len(p) != 1 || p["session_id"] != rec.ID {
			t.Fatalf("%s payload = %v, want exactly {session_id:%q}", tc.name, p, rec.ID)
		}
	}
}

// TestPeerOfflinePausesAndReconnectKeepsPaused brief ⑤-⑥/⑦：FR-4.6d——会话置
// transferring（直调 Transition 证明边表可用）→ 接收端心跳超时 → paused +
// pause_reason='peer_offline' + 发送端收 transfer.paused 逐字载荷；FR-4.6e——接收端
// 重连 → 发送端收 device.presence{online:true}，会话保持 paused（负向：状态未被
// 自动改写——服务端不做续传决策，M1 无客户端）。
func TestPeerOfflinePausesAndReconnectKeepsPaused(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("sess-offline-sender")
	receiver := fx.register("sess-offline-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	rConn := fx.sessConnect(receiver)
	rFrames, rErr := collectFrames(t, rConn)
	sConn := fx.sessConnect(sender)
	sFrames, _ := collectFrames(t, sConn)
	sid := fx.sessPairPending(sender, plain)
	if env := receiveFrame(t, rFrames); env.Type != "pair.request" {
		t.Fatalf("type = %q, want pair.request", env.Type)
	}
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/accept", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("accept = %d (%s)", code, raw)
	}
	if env := receiveFrame(t, sFrames); env.Type != "pair.accepted" {
		t.Fatalf("type = %q, want pair.accepted", env.Type)
	}
	// 边表直调：accepted→connecting→transferring（本单元可用边）
	svc := &session.Service{DB: fx.pool}
	if _, err := svc.Transition(context.Background(), sid, session.StateAccepted, session.StateConnecting, "", "", fx.fc.Now()); err != nil {
		t.Fatalf("accepted->connecting: %v", err)
	}
	if _, err := svc.Transition(context.Background(), sid, session.StateConnecting, session.StateTransferring, "", "", fx.fc.Now()); err != nil {
		t.Fatalf("connecting->transferring: %v", err)
	}

	// 接收端心跳超时（零 sleep）：先把发送端判定点重挂至 base+1（入站帧刷新），
	// 再推进 PresenceTTL-1s——到点时刻恰只接收端（其判定点仍为 base+45），发送端
	// 连接存活可收推送（消除「两端同刻到点、按定时器插入序裁决」的平局依赖）
	fx.fc.Advance(time.Second)
	sendFrame(t, sConn, map[string]any{"type": "device.online"})
	fx.sessWaitPresenceAt(sender.id, fx.base.Add(time.Second))
	fx.fc.Advance(presence.PresenceTTL - time.Second)
	var closeErr error
	spinUntil(t, func() bool {
		select {
		case closeErr = <-rErr:
			return true
		default:
			return false
		}
	})
	if got := websocket.CloseStatus(closeErr); got != ws.CloseHeartbeatTimeout {
		t.Fatalf("receiver close status = %d, want %d", got, ws.CloseHeartbeatTimeout)
	}
	// 清理序 NotifyPresence 先于钩子：发送端先收 device.presence{online:false}
	//（last_seen_at = 最后入站 = 鉴权时刻 base）
	receivePresence(t, sFrames, receiver.id, false, fx.base)
	// transfer.paused 逐字：{"session_id","reason":"peer_offline"}
	env := receiveFrame(t, sFrames)
	if env.Type != "transfer.paused" {
		t.Fatalf("type = %q, want transfer.paused", env.Type)
	}
	if !strings.Contains(string(env.Payload), `"reason":"peer_offline"`) {
		t.Fatalf("transfer.paused payload = %s, want reason peer_offline", env.Payload)
	}
	var tp struct {
		SessionID string `json:"session_id"`
		Reason    string `json:"reason"`
	}
	if err := json.Unmarshal(env.Payload, &tp); err != nil {
		t.Fatalf("payload: %v", err)
	}
	if tp.SessionID != sid || tp.Reason != "peer_offline" {
		t.Fatalf("payload = %+v, want session_id=%s reason=peer_offline", tp, sid)
	}
	// DB：paused + pause_reason='peer_offline'
	state, pause := fx.sessState(t, sid)
	if state != "paused" || pause == nil || *pause != "peer_offline" {
		t.Fatalf("session = (%q, %v), want (paused, peer_offline)", state, pause)
	}

	// FR-4.6e：接收端重连（新 challenge + 首帧）→ 发送端收 online:true
	rConn2 := fx.sessConnect(receiver)
	_, _ = collectFrames(t, rConn2)
	receivePresence(t, sFrames, receiver.id, true, fx.base.Add(presence.PresenceTTL))
	// 负向：会话保持 paused 未被自动改写（REST 视角与 DB 双确认）
	code, raw = fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid, sender.token, nil)
	if code != http.StatusOK {
		t.Fatalf("get after reconnect = %d (%s)", code, raw)
	}
	m := sessDecode(t, raw)
	if m["state"] != "paused" || m["pause_reason"] != "peer_offline" {
		t.Fatalf("A5 after reconnect = (%v, %v), want (paused, peer_offline)", m["state"], m["pause_reason"])
	}
	if state, pause := fx.sessState(t, sid); state != "paused" || pause == nil || *pause != "peer_offline" {
		t.Fatalf("DB after reconnect = (%q, %v), want untouched paused", state, pause)
	}
}

// TestPeerOfflinePausesAcceptedAndConnectingVariants 离线钩子端到端宽化变体
// （2026-10-01 P0：accepted/connecting 两腿新增——TestPeerOfflinePausesAndReconnectKeepsPaused
// 仅盖 transferring 腿）：接收端心跳超时 → 真钩子 PauseByPeerOffline → paused +
// 发送端收 transfer.paused 逐字载荷 + FR-4.6e 重连后保持 paused；accepted 变体追加
// resume-state 200（P0 主线钉子：宽化前 accepted 会话被 pause 不可达、resume 门对
// accepted 409 死路；宽化后「accepted 被 pause」可走 resume-state 迁回 transferring）。
func TestPeerOfflinePausesAcceptedAndConnectingVariants(t *testing.T) {
	for _, tc := range []struct {
		name  string
		start string // 离线判定时刻的会话起始态（accepted 直达；connecting 经一次直调迁移）
	}{{"accepted", session.StateAccepted}, {"connecting", session.StateConnecting}} {
		t.Run(tc.name, func(t *testing.T) {
			fx := newSessFixture(t)
			sender := fx.register("sess-offline-" + tc.name + "-sender")
			receiver := fx.register("sess-offline-" + tc.name + "-receiver")
			plain, _ := fx.sessCreateKey(receiver)
			rConn := fx.sessConnect(receiver)
			rFrames, rErr := collectFrames(t, rConn)
			sConn := fx.sessConnect(sender)
			sFrames, _ := collectFrames(t, sConn)
			sid := sessAcceptPair(t, fx, sender, receiver, plain)
			if env := receiveFrame(t, rFrames); env.Type != "pair.request" {
				t.Fatalf("type = %q, want pair.request", env.Type)
			}
			if env := receiveFrame(t, sFrames); env.Type != "pair.accepted" {
				t.Fatalf("type = %q, want pair.accepted", env.Type)
			}
			if tc.start == session.StateConnecting {
				sessTransition(t, fx, sid, session.StateAccepted, session.StateConnecting)
			}

			// 接收端心跳超时（零 sleep，TestPeerOfflinePausesAndReconnectKeepsPaused 同法）：
			// 先把发送端判定点重挂至 base+1（入站帧刷新），再推进 PresenceTTL-1s——
			// 到点时刻恰只接收端，发送端连接存活可收推送（消除两端同刻到点的平局依赖）
			fx.fc.Advance(time.Second)
			sendFrame(t, sConn, map[string]any{"type": "device.online"})
			fx.sessWaitPresenceAt(sender.id, fx.base.Add(time.Second))
			fx.fc.Advance(presence.PresenceTTL - time.Second)
			var closeErr error
			spinUntil(t, func() bool {
				select {
				case closeErr = <-rErr:
					return true
				default:
					return false
				}
			})
			if got := websocket.CloseStatus(closeErr); got != ws.CloseHeartbeatTimeout {
				t.Fatalf("receiver close status = %d, want %d", got, ws.CloseHeartbeatTimeout)
			}
			// 清理序 NotifyPresence 先于钩子：先收 device.presence{online:false}
			receivePresence(t, sFrames, receiver.id, false, fx.base)
			// transfer.paused 逐字：{"session_id","reason":"peer_offline"}
			env := receiveFrame(t, sFrames)
			if env.Type != "transfer.paused" {
				t.Fatalf("type = %q, want transfer.paused", env.Type)
			}
			var tp struct {
				SessionID string `json:"session_id"`
				Reason    string `json:"reason"`
			}
			if err := json.Unmarshal(env.Payload, &tp); err != nil {
				t.Fatalf("payload: %v", err)
			}
			if tp.SessionID != sid || tp.Reason != "peer_offline" {
				t.Fatalf("transfer.paused payload = %+v, want session_id=%s reason=peer_offline", tp, sid)
			}
			// DB：paused + pause_reason='peer_offline'
			if state, pause := fx.sessState(t, sid); state != "paused" || pause == nil || *pause != "peer_offline" {
				t.Fatalf("session = (%q, %v), want (paused, peer_offline)", state, pause)
			}

			// FR-4.6e：接收端重连 → 发送端收 online:true，会话保持 paused（不被自动改写）
			rConn2 := fx.sessConnect(receiver)
			_, _ = collectFrames(t, rConn2)
			receivePresence(t, sFrames, receiver.id, true, fx.base.Add(presence.PresenceTTL))
			if state, pause := fx.sessState(t, sid); state != "paused" || pause == nil || *pause != "peer_offline" {
				t.Fatalf("DB after reconnect = (%q, %v), want untouched paused", state, pause)
			}

			// resume-state（receiver 专属）：宽化收益端到端——「accepted/connecting 被
			// pause」的会话 200 迁回 transferring + pause_reason 清空。PC-01 收紧适配：
			// file_id 须真实属本会话——直插 fixture 行（清理随 sessions CASCADE）
			if _, err := fx.pool.Exec(context.Background(),
				`INSERT INTO files (file_id, session_id, rel_path, size, hash, state)
				 VALUES ('file_pc01peeroffline0000001', $1, 'resume.bin', 10, NULL, 'pending')`, sid); err != nil {
				t.Fatalf("seed file row: %v", err)
			}
			code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/resume-state", receiver.token,
				map[string]any{"file_id": "file_pc01peeroffline0000001", "contiguous_offset": 0,
					"bitmap_ranges": [][2]uint64{{0, 1}}, "verified_ok": true})
			if code != http.StatusOK {
				t.Fatalf("resume-state(%s paused from %s) = %d (%s), want 200", tc.name, tc.start, code, raw)
			}
			if m := sessDecode(t, raw); len(m) != 0 {
				t.Fatalf("resume-state body = %v, want {}", m)
			}
			if state, pause := fx.sessState(t, sid); state != "transferring" || pause != nil {
				t.Fatalf("after resume-state = (%q, %v), want (transferring, pause cleared)", state, pause)
			}
		})
	}
}

// TestAllowlistLastDeliveredAtFollowsSessions 挂起⑧（A7）：GET /allowlist 条目恒含
// last_delivered_at 键；无会话 → null；该发送端建会话后 → 非 null。
func TestAllowlistLastDeliveredAtFollowsSessions(t *testing.T) {
	fx := newSessFixture(t)
	owner := fx.register("sess-a7-owner")
	sender := fx.register("sess-a7-sender")
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/allowlist", owner.token,
		map[string]any{"sender_device_id": sender.id, "public_key_fingerprint": sender.fp})
	if code != http.StatusCreated {
		t.Fatalf("allowlist add = %d (%s)", code, raw)
	}

	entry := func() map[string]any {
		t.Helper()
		code, raw := fx.sessAuthed(http.MethodGet, "/api/v1/allowlist", owner.token, nil)
		if code != http.StatusOK {
			t.Fatalf("allowlist get = %d (%s)", code, raw)
		}
		entries, _ := sessDecode(t, raw)["entries"].([]any)
		if len(entries) != 1 {
			t.Fatalf("entries = %v, want exactly 1", entries)
		}
		return entries[0].(map[string]any)
	}

	// 无会话：键在、值为 null（键缺席才是违约——形状恒含该键）
	e := entry()
	if _, ok := e["last_delivered_at"]; !ok {
		t.Fatalf("last_delivered_at key missing: %v", e)
	}
	if e["last_delivered_at"] != nil {
		t.Fatalf("last_delivered_at = %v, want null before any session", e["last_delivered_at"])
	}

	// 建会话（sender→owner，temp pending 即计）：值非 null 且为 UTC Z
	plain, _ := fx.sessCreateKey(owner)
	if err := fx.rdb.SetString(context.Background(), presence.Key(owner.id),
		fx.fc.Now().UTC().Format(time.RFC3339Nano), presence.PresenceTTL); err != nil {
		t.Fatalf("setOnline: %v", err)
	}
	if sid := fx.sessPairPending(sender, plain); sid == "" {
		t.Fatal("pair session_id empty")
	}
	e = entry()
	ls, _ := e["last_delivered_at"].(string)
	if ls == "" || !strings.HasSuffix(ls, "Z") {
		t.Fatalf("last_delivered_at = %v, want non-null UTC Z suffix", e["last_delivered_at"])
	}
}

// TestDevicePresenceOnlineShape 追加派工（端点表 :124）：在线设备 → 200 恰 3 字段
// online:true + last_seen_at UTC Z；调用方 = 另一台已注册设备（Bearer 主体与目标解耦）。
func TestDevicePresenceOnlineShape(t *testing.T) {
	fx := newSessFixture(t)
	caller := fx.register("sess-pres-caller")
	target := fx.register("sess-pres-target")
	fx.sessConnect(target) // presence 键写入（Connect @ fc.base）

	code, raw := fx.sessAuthed(http.MethodGet, "/api/v1/devices/"+target.id+"/presence", caller.token, nil)
	if code != http.StatusOK {
		t.Fatalf("presence = %d (%s)", code, raw)
	}
	m := sessDecode(t, raw)
	if len(m) != 3 {
		t.Fatalf("fields = %d (%v), want exactly 3", len(m), m)
	}
	if m["device_id"] != target.id || m["online"] != true {
		t.Fatalf("core = %v, want device_id=%s online=true", m, target.id)
	}
	ls, _ := m["last_seen_at"].(string)
	if !strings.HasSuffix(ls, "Z") {
		t.Fatalf("last_seen_at = %v, want non-null UTC Z", m["last_seen_at"])
	}
}

// TestDevicePresenceUnknownIDNotLeaking R-PAIR-STATUS-404：未知 device_id → 200 +
// online:false + last_seen_at:null + device_id 原样回显（不泄露存在性——不查
// devices 存在性，presence.Status 的 (false, nil, nil) 回退形态天然满足）。
func TestDevicePresenceUnknownIDNotLeaking(t *testing.T) {
	fx := newSessFixture(t)
	caller := fx.register("sess-pres-unknown-caller")
	const ghost = "dev_ghost000000000000000001"
	code, raw := fx.sessAuthed(http.MethodGet, "/api/v1/devices/"+ghost+"/presence", caller.token, nil)
	if code != http.StatusOK {
		t.Fatalf("presence(unknown) = %d (%s), want 200", code, raw)
	}
	m := sessDecode(t, raw)
	if len(m) != 3 || m["device_id"] != ghost || m["online"] != false || m["last_seen_at"] != nil {
		t.Fatalf("payload = %v, want {device_id:%s online:false last_seen_at:null}", m, ghost)
	}
}

// TestResumeStateFileIDNotInSession PC-01 T1：resume-state file_id 查表收紧四子用例
// （M1 纯转发→归属校验）。表驱动：①他人会话 file_id（s2 落 f2，B 对 s1 报）→ 404
// SESSION_NOT_FOUND message="session or file not found"；②不存在 file_id → 与①响
// 应体同构（code+message 逐字同，404 不泄露存在性；request_id 每请求一值不比）；
// ③空串 → 400 VALIDATION_FAILED details.fields=["file_id"]；④自有 file_id（B 对
// s2 报 f2）→ 200 {}（防误拒回归锚）。期望谓词（learnings 教训 1）：①②同为「查无
// 可见行」合流 404；④ ByIDForParty(B,f2) 命中且 SessionID==s2 → 放行。双会话先迁
// transferring——M1 现码纯转发下负例 200 见红（状态门槛不遮蔽 bug 本体）。
func TestResumeStateFileIDNotInSession(t *testing.T) {
	fx := newSessFixture(t)
	senderA := fx.register("resfile-s1-sender")
	receiver := fx.register("resfile-receiver")
	senderC := fx.register("resfile-s2-sender")
	plainA, _ := fx.sessCreateKey(receiver)
	plainC, _ := fx.sessCreateKey(receiver)
	fx.sessConnect(receiver) // /pair 在线门槛：B 一条连接喂两腿 pair
	s1 := sessAcceptPair(t, fx, senderA, receiver, plainA)
	s2 := sessAcceptPair(t, fx, senderC, receiver, plainC)
	// 双会话迁至 transferring（resume-state 状态门槛内；sessTransition 直调判例）
	sessTransition(t, fx, s1, session.StateAccepted, session.StateConnecting)
	sessTransition(t, fx, s1, session.StateConnecting, session.StateTransferring)
	sessTransition(t, fx, s2, session.StateAccepted, session.StateConnecting)
	sessTransition(t, fx, s2, session.StateConnecting, session.StateTransferring)

	// s2 下 POST files 落 f2（200 恒 {}，file_id 服务端生成——DB 回读取真 id）
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+s2+"/files", receiver.token,
		map[string]any{"files": []map[string]any{{"rel_path": "f2.bin", "size": 10, "hash": "h2"}}})
	if code != http.StatusOK {
		t.Fatalf("post files s2 = %d (%s)", code, raw)
	}
	var f2 string
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT file_id FROM files WHERE session_id = $1 AND rel_path = 'f2.bin'`, s2).Scan(&f2); err != nil {
		t.Fatalf("f2 row: %v", err)
	}

	var cross404 map[string]any // ① 响应体基准：②与之同构（code+message 逐字同）
	for _, tc := range []struct {
		name       string
		sid        string
		fileID     string
		wantStatus int
		wantCode   string
	}{
		{"other session file_id", s1, f2, http.StatusNotFound, "SESSION_NOT_FOUND"},
		{"unknown file_id", s1, "00000000-0000-0000-0000-000000000000", http.StatusNotFound, "SESSION_NOT_FOUND"},
		{"empty file_id", s1, "", http.StatusBadRequest, "VALIDATION_FAILED"},
		{"own file in own session", s2, f2, http.StatusOK, ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+tc.sid+"/resume-state", receiver.token,
				map[string]any{"file_id": tc.fileID, "contiguous_offset": 0,
					"bitmap_ranges": [][2]uint64{{0, 1}}, "verified_ok": true})
			if code != tc.wantStatus {
				t.Fatalf("resume-state(%s) = %d (%s), want %d", tc.name, code, raw, tc.wantStatus)
			}
			m := sessDecode(t, raw)
			switch tc.wantStatus {
			case http.StatusNotFound:
				if m["error"] != tc.wantCode {
					t.Fatalf("error = %v, want %s", m["error"], tc.wantCode)
				}
				if m["message"] != "session or file not found" {
					t.Fatalf("message = %v, want session or file not found", m["message"])
				}
				// ② 与①响应体同构（code+message 逐字同——request_id 每请求一值不比）
				if cross404 == nil {
					cross404 = m
				} else if m["error"] != cross404["error"] || m["message"] != cross404["message"] {
					t.Fatalf("body not isomorphic: (%v,%v) vs (%v,%v)",
						m["error"], m["message"], cross404["error"], cross404["message"])
				}
			case http.StatusBadRequest:
				if m["error"] != tc.wantCode {
					t.Fatalf("error = %v, want %s", m["error"], tc.wantCode)
				}
				fields, _ := m["details"].(map[string]any)["fields"].([]any)
				if len(fields) != 1 || fields[0] != "file_id" {
					t.Fatalf("details.fields = %v, want [file_id]", m["details"])
				}
			default:
				if len(m) != 0 {
					t.Fatalf("body = %v, want {}", m)
				}
			}
		})
	}
}
