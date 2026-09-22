//go:build integration

// 配对端点集成测试（plan Task 5 步骤④集成矩阵逐条 + AC-04 服务端 409 侧）：
// 真 PG + 真 Redis（本地无服务跳过属预期，CI integration job 真跑）。
// fixture 全量装配（§9 挂载表七前置齐备 → /api/v1/pair 挂载、/api/v1/ws 可拨）；
// 限流计数注入 created_at 用 SQL 直写（对齐 U-M1-02 Task 6 ratelimit 集成测试先例）。
// IP 主体策略：pair 请求按用例取固定 TESTNET-3 地址分桶（与 postJSON 的 TESTNET-2
// 自动唯一主体隔离），测试退出清理对应桶防跨运行残留。
package httpapi_test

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
	"runtime"
	"strings"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/allowlist"
	"github.com/Haijie-Lee/AeroFold/server/internal/audit"
	"github.com/Haijie-Lee/AeroFold/server/internal/auth"
	"github.com/Haijie-Lee/AeroFold/server/internal/files"
	"github.com/Haijie-Lee/AeroFold/server/internal/httpapi"
	"github.com/Haijie-Lee/AeroFold/server/internal/keys"
	"github.com/Haijie-Lee/AeroFold/server/internal/presence"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/redisc"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
)

// pairFixture 配对测试栈：NewRouter 全量装配（pair 组 + ws 组同时挂载）。
type pairFixture struct {
	t    *testing.T
	ts   *httptest.Server
	pool *store.Pool
	rdb  *redisc.Client
	hub  *ws.Hub
}

func newPairServer(t *testing.T) *pairFixture {
	t.Helper()
	dsn := os.Getenv("DATABASE_URL")
	redisAddr := os.Getenv("REDIS_ADDR")
	if dsn == "" || redisAddr == "" {
		t.Skip("DATABASE_URL/REDIS_ADDR not set")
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
	// 与 newIntegrationServer 同一固定测试 pepper（≥32B，与生产 env 无关）
	keySvc := &keys.Service{DB: pool, Hasher: &keys.Hasher{Pepper: []byte("aerofold-integration-pepper-0123456789abcdef")}}
	fx := &pairFixture{t: t, pool: pool, rdb: rdb, hub: ws.NewHub()}
	mux, err := httpapi.NewRouter(httpapi.Config{
		Version: "pair-it", Pool: pool, Signer: signer,
		Limiter: &ratelimit.Limiter{DB: pool}, Keys: keySvc,
		Allowlist: &allowlist.Service{DB: pool}, Auditor: &audit.Logger{DB: pool},
		Sessions: &session.Service{DB: pool}, Files: &files.Service{DB: pool},
		Redis: rdb, Presence: &presence.Service{Redis: rdb, DB: pool}, Hub: fx.hub,
	})
	if err != nil {
		t.Fatalf("NewRouter: %v", err)
	}
	fx.ts = httptest.NewServer(mux)
	t.Cleanup(fx.ts.Close)
	return fx
}

// pairDevice 一台测试设备（REST token + ed25519 私钥——WS 鉴权首帧签名用）。
type pairDevice struct {
	id    string
	token string
	fp    string
	priv  ed25519.PrivateKey
	name  string
}

// registerDevice 注册 + 换 token + 登记全链 cleanup（sessions 级联 transfer_events、
// 密钥、审计、挑战、限流桶 device/receiver 维、presence 键）。
func (fx *pairFixture) registerDevice(name string) pairDevice {
	t := fx.t
	key := newDeviceKey(t)
	code, reg := postJSON(t, fx.ts, "/api/v1/devices/register", map[string]any{
		"public_key": key.pubB64, "platform": "macos", "name": name,
	})
	expectCode(t, code, http.StatusOK, reg)
	id := reg["device_id"].(string)
	sum := sha256.Sum256(key.pub)

	code, ch := postJSON(t, fx.ts, "/api/v1/devices/auth/challenge", map[string]any{"device_id": id})
	expectCode(t, code, http.StatusOK, ch)
	nonce := ch["nonce"].(string)
	code, tok := postJSON(t, fx.ts, "/api/v1/devices/auth/token", map[string]any{
		"device_id": id, "nonce": nonce, "signature": key.signNonce(t, nonce),
	})
	expectCode(t, code, http.StatusOK, tok)

	dev := pairDevice{id: id, token: tok["device_token"].(string), priv: key.priv, name: name,
		fp: hex.EncodeToString(sum[:])}
	ctx := context.Background()
	t.Cleanup(func() {
		// sessions 删除经 FK ON DELETE CASCADE 带走 transfer_events
		_, _ = fx.pool.Exec(ctx, `DELETE FROM sessions WHERE sender_device_id = $1 OR receiver_device_id = $1`, id)
		_, _ = fx.pool.Exec(ctx, `DELETE FROM receive_keys WHERE device_id = $1`, id)
		_, _ = fx.pool.Exec(ctx, `DELETE FROM key_audit_log WHERE actor_device_id = $1`, id)
		_, _ = fx.pool.Exec(ctx, `DELETE FROM device_auth_challenges WHERE device_id = $1`, id)
		// device/receiver 两维主体都是 device_id（ip 维主体是地址，单独清理）
		_, _ = fx.pool.Exec(ctx, `DELETE FROM auth_attempts WHERE subject = $1`, id)
		_, _ = fx.pool.Exec(ctx, `DELETE FROM lockouts WHERE subject_kind = 'device' AND subject = $1`, id)
		_, _ = fx.pool.Exec(ctx, `DELETE FROM devices WHERE device_id = $1`, id)
		_ = fx.rdb.Del(ctx, presence.Key(id))
	})
	return dev
}

// cleanupIP 按 IP 主体清 auth_attempts（固定 TESTNET-3 主体跨运行残留会让限流断言漂移）。
func (fx *pairFixture) cleanupIP(ip string) {
	fx.t.Cleanup(func() {
		_, _ = fx.pool.Exec(context.Background(),
			`DELETE FROM auth_attempts WHERE subject_kind = 'ip' AND subject = $1`, ip)
	})
}

// pairPost 带 Bearer + 指定 XFF 主体发 JSON POST，返回原始响应体（负向断言按原子串扫描）。
func (fx *pairFixture) pairPost(dev pairDevice, path, ip string, body any) (int, []byte) {
	t := fx.t
	raw, err := json.Marshal(body)
	if err != nil {
		t.Fatalf("marshal: %v", err)
	}
	req, err := http.NewRequest(http.MethodPost, fx.ts.URL+path, strings.NewReader(string(raw)))
	if err != nil {
		t.Fatalf("NewRequest %s: %v", path, err)
	}
	req.Header.Set("Authorization", "Bearer "+dev.token)
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("X-Forwarded-For", ip)
	resp, err := fx.ts.Client().Do(req)
	if err != nil {
		t.Fatalf("POST %s: %v", path, err)
	}
	defer func() { _ = resp.Body.Close() }()
	rawResp, err := io.ReadAll(resp.Body)
	if err != nil {
		t.Fatalf("POST %s read body: %v", path, err)
	}
	return resp.StatusCode, rawResp
}

// allow 以 owner 的 token 登记发送方白名单（201 断言）。
func (fx *pairFixture) allow(owner pairDevice, sender pairDevice) {
	t := fx.t
	code, resp := authedJSON(t, fx.ts, http.MethodPost, "/api/v1/allowlist/", owner.token,
		fmt.Sprintf(`{"sender_device_id":%q,"public_key_fingerprint":%q}`, sender.id, sender.fp))
	expectCode(t, code, http.StatusCreated, resp)
}

// setOnline 直写 presence TTL 键（§7 在线判定 = EXISTS/GET 口径），无需真实 WS 连接。
func (fx *pairFixture) setOnline(deviceID string) {
	t := fx.t
	ctx := context.Background()
	if err := fx.rdb.SetString(ctx, presence.Key(deviceID),
		time.Now().UTC().Format(time.RFC3339Nano), presence.PresenceTTL); err != nil {
		t.Fatalf("setOnline %s: %v", deviceID, err)
	}
}

func (fx *pairFixture) count(sql string, args ...any) int {
	t := fx.t
	var n int
	if err := fx.pool.QueryRow(context.Background(), sql, args...).Scan(&n); err != nil {
		t.Fatalf("count %q: %v", sql, err)
	}
	return n
}

// ---- WS 辅助（接收端在线 + 信令投递断言；拨号路径 = /api/v1/ws） ----

// connectWS 走完 challenge → 拨号 → 首帧签名，自旋等待 presence 键（鉴权成功侧证）。
// 每拨号唯一 XFF（U-M1-02 判例，公式同 wsFixture.dialWSIt / sessConnect——本助手曾漏
// 改此处）：WS 升级请求缺省不带 XFF，clientIP 落 RemoteAddr=127.0.0.1，全进程 WS 鉴权
// 共享同一 IP 维限流桶（IPLimit 20/60s）；多轮回放 60s 窗口跨轮累积触顶后有效鉴权被
// 4401 拒杀，connectWS 的 presence 自旋 10s 假失败（ECS 复现 2026-09-22：连续多轮
// ./... 回放下 127.0.0.1 桶每轮 +4 行/拨号位，窗口跨轮累积破 20）。
func (fx *pairFixture) connectWS(dev pairDevice) *ws.Conn {
	t := fx.t
	code, ch := postJSON(t, fx.ts, "/api/v1/devices/auth/challenge", map[string]any{"device_id": dev.id})
	expectCode(t, code, http.StatusOK, ch)
	nonce := ch["nonce"].(string)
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
	frame, err := json.Marshal(map[string]string{
		"device_id": dev.id, "nonce": nonce,
		"signature": base64.StdEncoding.EncodeToString(
			ed25519.Sign(dev.priv, []byte(auth.CanonicalNoncePrefix+nonce))),
	})
	if err != nil {
		t.Fatalf("marshal frame: %v", err)
	}
	wctx, wcancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer wcancel()
	if err := conn.WriteText(wctx, frame); err != nil {
		t.Fatalf("WriteText auth frame: %v", err)
	}
	fx.spinUntil(func() bool {
		_, ok, _ := fx.rdb.GetString(context.Background(), presence.Key(dev.id))
		return ok
	})
	return conn
}

// collectFrames 后台收集入站 text 帧（Task 3 collector 模式）。
func collectFrames(t *testing.T, conn *ws.Conn) chan string {
	t.Helper()
	frames := make(chan string, 64)
	go func() {
		for {
			ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
			kind, p, err := conn.ReadMessage(ctx)
			cancel()
			if err != nil {
				return
			}
			if kind == ws.MessageText {
				frames <- string(p)
			}
		}
	}()
	return frames
}

type pairEnvelope struct {
	Type    string          `json:"type"`
	Seq     uint64          `json:"seq"`
	TS      time.Time       `json:"ts"`
	Payload json.RawMessage `json:"payload"`
}

// nextFrame 自旋取下一信封帧并解析（零 sleep）。
func (fx *pairFixture) nextFrame(frames chan string) pairEnvelope {
	t := fx.t
	var raw string
	fx.spinUntil(func() bool {
		select {
		case raw = <-frames:
			return true
		default:
			return false
		}
	})
	var env pairEnvelope
	if err := json.Unmarshal([]byte(raw), &env); err != nil {
		t.Fatalf("frame not JSON: %v (%q)", err, raw)
	}
	return env
}

func (fx *pairFixture) spinUntil(cond func() bool) {
	t := fx.t
	deadline := time.Now().Add(10 * time.Second)
	for !cond() {
		if time.Now().After(deadline) {
			t.Fatal("spinUntil: condition not met within 10s")
		}
		runtime.Gosched()
	}
}

// pairFiles 构造 files 数组（rel_path/size/hash 全带，形状 = 请求体逐字）。
func pairFiles(entries ...[3]any) []map[string]any {
	out := make([]map[string]any, 0, len(entries))
	for _, e := range entries {
		out = append(out, map[string]any{"rel_path": e[0], "size": e[1], "hash": e[2]})
	}
	return out
}

// TestPairReceiverOffline409AC04 AC-04 服务端侧（brief ④-1）：接收端无 presence 键
// → /pair → 409 RECEIVER_OFFLINE + details.last_seen_at 存在 + sessions 零新行
// （成对断言）；prepare 对离线接收端不拒绝（FR-4.6b 预检语义）。
func TestPairReceiverOffline409AC04(t *testing.T) {
	fx := newPairServer(t)
	sender := fx.registerDevice("pair-off-sender")
	receiver := fx.registerDevice("pair-off-receiver")
	created := createKey(t, fx.ts, receiver.token, `{"type":"fixed"}`)
	plain := created["plaintext"].(string)
	const ip = "203.0.113.70"
	fx.cleanupIP(ip)

	before := fx.count(`SELECT count(*) FROM sessions WHERE receiver_device_id = $1`, receiver.id)
	code, raw := fx.pairPost(sender, "/api/v1/pair", ip, map[string]any{
		"key": plain, "device_id": sender.id,
		"files": pairFiles([3]any{"a.txt", 10, "h1"}),
	})
	if code != http.StatusConflict {
		t.Fatalf("status = %d, want 409 (body: %s)", code, raw)
	}
	body := mustDecodeJSON(t, raw)
	if body["error"] != "RECEIVER_OFFLINE" {
		t.Fatalf("error = %v, want RECEIVER_OFFLINE (%v)", body["error"], body)
	}
	details, _ := body["details"].(map[string]any)
	if details["last_seen_at"] == nil {
		t.Errorf("details.last_seen_at missing: %v", details)
	}
	// 成对断言：409 的同时不得产生会话行（F2）
	after := fx.count(`SELECT count(*) FROM sessions WHERE receiver_device_id = $1`, receiver.id)
	if after != before {
		t.Fatalf("sessions rows %d -> %d, want unchanged (offline must not create session)", before, after)
	}

	// prepare 对离线接收端 200 + online=false（离线拦截是 /pair 专属）
	pcode, praw := fx.pairPost(sender, "/api/v1/pair/prepare", ip, map[string]any{"key": plain})
	if pcode != http.StatusOK {
		t.Fatalf("prepare offline status = %d, want 200 (%s)", pcode, praw)
	}
	if mustDecodeJSON(t, praw)["online"] != false {
		t.Errorf("prepare online = %v, want false", mustDecodeJSON(t, praw)["online"])
	}
}

// TestPairFixedAllowlistedDirect brief ④-2：白名单内 + 在线 → 200 恰 {"session_id"}
// （负向：不含 "state" 键）+ sessions.state='accepted' + 接收端 WS 收 transfer.incoming。
func TestPairFixedAllowlistedDirect(t *testing.T) {
	fx := newPairServer(t)
	sender := fx.registerDevice("pair-direct-sender")
	receiver := fx.registerDevice("pair-direct-receiver")
	created := createKey(t, fx.ts, receiver.token, `{"type":"fixed"}`)
	plain := created["plaintext"].(string)
	fx.allow(receiver, sender)
	const ip = "203.0.113.71"
	fx.cleanupIP(ip)

	conn := fx.connectWS(receiver)
	frames := collectFrames(t, conn)

	code, raw := fx.pairPost(sender, "/api/v1/pair", ip, map[string]any{
		"key": plain, "device_id": sender.id,
		"files": pairFiles([3]any{"report.pdf", 1234, "h1"}, [3]any{"v.mp4", 8, "h2"}),
	})
	if code != http.StatusOK {
		t.Fatalf("status = %d, want 200 (body: %s)", code, raw)
	}
	// 负向（规则 H）：fixed 直通响应恰 {"session_id"}，任何 "state" 键都违约逐字契约
	if strings.Contains(string(raw), `"state"`) {
		t.Fatalf("direct response carries \"state\": %s", raw)
	}
	resp := mustDecodeJSON(t, raw)
	if len(resp) != 1 {
		t.Fatalf("direct response has %d fields (%v), want exactly 1", len(resp), resp)
	}
	sid, _ := resp["session_id"].(string)
	if len(sid) != len("sess_")+22 || !strings.HasPrefix(sid, "sess_") {
		t.Fatalf("session_id = %q, want sess_+22", sid)
	}

	// DB：accepted + total_bytes = 1234+8
	var state string
	var total int64
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT state, total_bytes FROM sessions WHERE session_id = $1`, sid).Scan(&state, &total); err != nil {
		t.Fatalf("session row: %v", err)
	}
	if state != "accepted" || total != 1242 {
		t.Fatalf("session = (%q,%d), want (accepted,1242)", state, total)
	}

	// WS：transfer.incoming（sender 二元组、files 无 hash——SRS :2133 仅提示免操作）
	env := fx.nextFrame(frames)
	if env.Type != "transfer.incoming" {
		t.Fatalf("type = %q, want transfer.incoming", env.Type)
	}
	var p map[string]any
	if err := json.Unmarshal(env.Payload, &p); err != nil {
		t.Fatalf("payload: %v", err)
	}
	if p["session_id"] != sid || p["total_bytes"].(float64) != 1242 {
		t.Fatalf("payload = %v, want session_id=%s total=1242", p, sid)
	}
	senderMap := p["sender"].(map[string]any)
	if senderMap["device_id"] != sender.id || senderMap["name"] != sender.name {
		t.Fatalf("sender = %v, want (%s,%s)", senderMap, sender.id, sender.name)
	}
	files := p["files"].([]any)
	if len(files) != 2 {
		t.Fatalf("files = %v, want 2", files)
	}
	rawFile, _ := json.Marshal(files[0])
	if strings.Contains(string(rawFile), "hash") {
		t.Errorf("transfer.incoming file must omit hash: %s", rawFile)
	}
}

// TestPairFixedDegradedPendingAfterRemoval brief ④-3：白名单移除后同一设备再配对
// → pending（FR-3.8 降级）+ 接收端收 pair.request（sender 三元组 + ip + files 含 hash）。
func TestPairFixedDegradedPendingAfterRemoval(t *testing.T) {
	fx := newPairServer(t)
	sender := fx.registerDevice("pair-degrade-sender")
	receiver := fx.registerDevice("pair-degrade-receiver")
	created := createKey(t, fx.ts, receiver.token, `{"type":"fixed"}`)
	plain := created["plaintext"].(string)
	fx.allow(receiver, sender)
	const ip = "203.0.113.72"
	fx.cleanupIP(ip)
	reqBody := map[string]any{
		"key": plain, "device_id": sender.id,
		"files": pairFiles([3]any{"a.bin", 5, "h9"}),
	}

	conn := fx.connectWS(receiver)
	frames := collectFrames(t, conn)

	// 第一发：直通（消费掉 transfer.incoming，证明降级前后信号不同）
	code, raw := fx.pairPost(sender, "/api/v1/pair", ip, reqBody)
	if code != http.StatusOK {
		t.Fatalf("first pair status = %d (%s)", code, raw)
	}
	firstSID := mustDecodeJSON(t, raw)["session_id"].(string)
	if env := fx.nextFrame(frames); env.Type != "transfer.incoming" {
		t.Fatalf("first frame = %q, want transfer.incoming", env.Type)
	}

	// 移除白名单（Bearer=receiver）后同一 fixed 密钥再配对 → pending
	code, resp := authedJSON(t, fx.ts, http.MethodDelete, "/api/v1/allowlist/"+sender.id, receiver.token, "")
	expectCode(t, code, http.StatusOK, resp)
	code, raw = fx.pairPost(sender, "/api/v1/pair", ip, reqBody)
	if code != http.StatusOK {
		t.Fatalf("second pair status = %d (%s)", code, raw)
	}
	resp2 := mustDecodeJSON(t, raw)
	want := []string{"session_id", "state", "expires_at", "confirm_timeout_seconds"}
	if len(resp2) != len(want) {
		t.Fatalf("pending response has %d fields (%v), want exactly %d", len(resp2), resp2, len(want))
	}
	if resp2["state"] != "pending" {
		t.Errorf("state = %v, want pending (FR-3.8 degradation)", resp2["state"])
	}
	if v, _ := resp2["confirm_timeout_seconds"].(float64); v != 120 {
		t.Errorf("confirm_timeout_seconds = %v, want 120", resp2["confirm_timeout_seconds"])
	}
	exp, err := time.Parse(time.RFC3339, resp2["expires_at"].(string))
	if err != nil {
		t.Fatalf("expires_at not RFC3339: %v", err)
	}
	if delta := time.Until(exp); delta > 125*time.Second || delta < 115*time.Second {
		t.Errorf("expires_at delta = %v, want ~120s", delta)
	}
	if resp2["session_id"] == firstSID {
		t.Errorf("second pair must create a new session, got same %s", firstSID)
	}
	// DB：同接收端恰一 accepted + 一 pending
	if got := fx.count(`SELECT count(*) FROM sessions WHERE receiver_device_id = $1 AND state = 'accepted'`, receiver.id); got != 1 {
		t.Errorf("accepted sessions = %d, want 1", got)
	}
	if got := fx.count(`SELECT count(*) FROM sessions WHERE receiver_device_id = $1 AND state = 'pending'`, receiver.id); got != 1 {
		t.Errorf("pending sessions = %d, want 1", got)
	}

	// WS：pair.request（sender 三元组含 platform、ip = 请求 XFF、files 含 hash）
	env := fx.nextFrame(frames)
	if env.Type != "pair.request" {
		t.Fatalf("type = %q, want pair.request", env.Type)
	}
	var p map[string]any
	if err := json.Unmarshal(env.Payload, &p); err != nil {
		t.Fatalf("payload: %v", err)
	}
	if p["session_id"] != resp2["session_id"] || p["ip"] != ip || p["total_bytes"].(float64) != 5 {
		t.Fatalf("payload = %v, want session_id=%v ip=%s total=5", p, resp2["session_id"], ip)
	}
	rawSender, _ := json.Marshal(p["sender"])
	for _, k := range []string{"device_id", "name", "platform"} {
		if !strings.Contains(string(rawSender), k) {
			t.Errorf("pair.request sender missing %q: %s", k, rawSender)
		}
	}
	var sm map[string]any
	_ = json.Unmarshal(rawSender, &sm)
	if sm["device_id"] != sender.id || sm["platform"] != "macos" {
		t.Errorf("sender = %v, want device_id=%s platform=macos", sm, sender.id)
	}
	rawFile, _ := json.Marshal(p["files"].([]any)[0])
	if !strings.Contains(string(rawFile), "hash") {
		t.Errorf("pair.request file must carry hash: %s", rawFile)
	}
}

// TestPairTempPendingNotConsumed brief ④-4：temp 密钥 → pending 四字段（含
// confirm_timeout_seconds:120）+ used_at IS NULL（F3 成对断言：消耗只在 accept）。
func TestPairTempPendingNotConsumed(t *testing.T) {
	fx := newPairServer(t)
	sender := fx.registerDevice("pair-temp-sender")
	receiver := fx.registerDevice("pair-temp-receiver")
	created := createKey(t, fx.ts, receiver.token, `{"type":"temp","ttl_seconds":600}`)
	plain := created["plaintext"].(string)
	keyID := created["key_id"].(string)
	fx.setOnline(receiver.id)
	const ip = "203.0.113.73"
	fx.cleanupIP(ip)

	code, raw := fx.pairPost(sender, "/api/v1/pair", ip, map[string]any{
		"key": plain, "device_id": sender.id,
		"files": pairFiles([3]any{"x.txt", 7, "h"}),
	})
	if code != http.StatusOK {
		t.Fatalf("status = %d, want 200 (%s)", code, raw)
	}
	resp := mustDecodeJSON(t, raw)
	if len(resp) != 4 {
		t.Fatalf("pending response has %d fields (%v), want exactly 4", len(resp), resp)
	}
	if resp["state"] != "pending" {
		t.Errorf("state = %v, want pending", resp["state"])
	}
	if v, _ := resp["confirm_timeout_seconds"].(float64); v != 120 {
		t.Errorf("confirm_timeout_seconds = %v, want 120", resp["confirm_timeout_seconds"])
	}
	if got := fx.count(`SELECT count(*) FROM sessions WHERE receiver_device_id = $1 AND state = 'pending' AND key_type = 'temp'`, receiver.id); got != 1 {
		t.Errorf("pending temp sessions = %d, want 1", got)
	}
	// F3 成对断言：/pair 不消耗 temp（used_at 仍 NULL）
	var used *time.Time
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT used_at FROM receive_keys WHERE key_id = $1`, keyID).Scan(&used); err != nil {
		t.Fatalf("key row: %v", err)
	}
	if used != nil {
		t.Fatalf("used_at = %v, want NULL after /pair (consume belongs to accept)", used)
	}
}

// TestPairErrorMatrix brief ④-5：坏键/过期/已消耗/receiving_paused → 403|409 逐字码；
// files 10 个 → 400 VALIDATION_FAILED + details.fields 含 files。各子用例独立设备
// （receiver 桶互不共享）与独立 IP 主体。
func TestPairErrorMatrix(t *testing.T) {
	type mk struct {
		name string
		ip   string
		run  func(t *testing.T, fx *pairFixture, sender, receiver pairDevice, keyID, plain string)
	}
	cases := []mk{
		{"bad key", "203.0.113.80", func(t *testing.T, fx *pairFixture, sender, _ pairDevice, _, _ string) {
			code, raw := fx.pairPost(sender, "/api/v1/pair", "203.0.113.80", map[string]any{
				"key": "INVALID", "device_id": sender.id,
				"files": pairFiles([3]any{"a", 1, "h"}),
			})
			if code != http.StatusForbidden {
				t.Fatalf("status = %d, want 403 (%s)", code, raw)
			}
			if got := mustDecodeJSON(t, raw)["error"]; got != "KEY_INVALID" {
				t.Fatalf("error = %v, want KEY_INVALID", got)
			}
		}},
		{"expired key", "203.0.113.81", func(t *testing.T, fx *pairFixture, sender, _ pairDevice, keyID, plain string) {
			if _, err := fx.pool.Exec(context.Background(),
				`UPDATE receive_keys SET expires_at = now() - interval '1 second' WHERE key_id = $1`, keyID); err != nil {
				t.Fatalf("expire key: %v", err)
			}
			code, raw := fx.pairPost(sender, "/api/v1/pair", "203.0.113.81", pairReq(sender, plain))
			if code != http.StatusForbidden {
				t.Fatalf("status = %d, want 403 (%s)", code, raw)
			}
			if got := mustDecodeJSON(t, raw)["error"]; got != "KEY_EXPIRED" {
				t.Fatalf("error = %v, want KEY_EXPIRED", got)
			}
		}},
		{"used key", "203.0.113.82", func(t *testing.T, fx *pairFixture, sender, _ pairDevice, keyID, plain string) {
			if _, err := fx.pool.Exec(context.Background(),
				`UPDATE receive_keys SET used_at = now() WHERE key_id = $1`, keyID); err != nil {
				t.Fatalf("consume key: %v", err)
			}
			code, raw := fx.pairPost(sender, "/api/v1/pair", "203.0.113.82", pairReq(sender, plain))
			if code != http.StatusConflict {
				t.Fatalf("status = %d, want 409 (%s)", code, raw)
			}
			if got := mustDecodeJSON(t, raw)["error"]; got != "KEY_ALREADY_USED" {
				t.Fatalf("error = %v, want KEY_ALREADY_USED", got)
			}
		}},
		{"revoked key", "203.0.113.83", func(t *testing.T, fx *pairFixture, sender, receiver pairDevice, keyID, plain string) {
			code, resp := authedJSON(t, fx.ts, http.MethodDelete, "/api/v1/receive/keys/"+keyID, receiver.token, "")
			expectCode(t, code, http.StatusOK, resp)
			code, raw := fx.pairPost(sender, "/api/v1/pair", "203.0.113.83", pairReq(sender, plain))
			if code != http.StatusForbidden {
				t.Fatalf("status = %d, want 403 (%s)", code, raw)
			}
			if got := mustDecodeJSON(t, raw)["error"]; got != "KEY_INVALID" {
				t.Fatalf("error = %v, want KEY_INVALID", got)
			}
		}},
		{"receiving paused", "203.0.113.84", func(t *testing.T, fx *pairFixture, sender, receiver pairDevice, _, plain string) {
			// FR-3.9 / A8②：接收端暂停接收 → 403 KEY_INVALID（key 本身有效）
			if _, err := fx.pool.Exec(context.Background(),
				`UPDATE devices SET receiving_paused = true WHERE device_id = $1`, receiver.id); err != nil {
				t.Fatalf("pause receiving: %v", err)
			}
			t.Cleanup(func() {
				_, _ = fx.pool.Exec(context.Background(),
					`UPDATE devices SET receiving_paused = false WHERE device_id = $1`, receiver.id)
			})
			code, raw := fx.pairPost(sender, "/api/v1/pair", "203.0.113.84", pairReq(sender, plain))
			if code != http.StatusForbidden {
				t.Fatalf("status = %d, want 403 (%s)", code, raw)
			}
			if got := mustDecodeJSON(t, raw)["error"]; got != "KEY_INVALID" {
				t.Fatalf("error = %v, want KEY_INVALID", got)
			}
		}},
		{"ten files rejected", "203.0.113.85", func(t *testing.T, fx *pairFixture, sender, receiver pairDevice, _, plain string) {
			fx.setOnline(receiver.id)
			files := make([]map[string]any, 0, 10)
			for i := 0; i < 10; i++ {
				files = append(files, map[string]any{"rel_path": fmt.Sprintf("f%d", i), "size": 1, "hash": "h"})
			}
			code, raw := fx.pairPost(sender, "/api/v1/pair", "203.0.113.85", map[string]any{
				"key": plain, "device_id": sender.id, "files": files,
			})
			if code != http.StatusBadRequest {
				t.Fatalf("status = %d, want 400 (%s)", code, raw)
			}
			body := mustDecodeJSON(t, raw)
			if body["error"] != "VALIDATION_FAILED" {
				t.Fatalf("error = %v, want VALIDATION_FAILED", body["error"])
			}
			details, _ := body["details"].(map[string]any)
			fields, _ := details["fields"].([]any)
			found := false
			for _, f := range fields {
				if f == "files" {
					found = true
				}
			}
			if !found {
				t.Fatalf("details.fields = %v, want contain files", details["fields"])
			}
		}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			fx := newPairServer(t)
			fx.cleanupIP(tc.ip)
			sender := fx.registerDevice("mx-" + tc.name + "-s")
			receiver := fx.registerDevice("mx-" + tc.name + "-r")
			typ := "fixed"
			if tc.name == "expired key" || tc.name == "used key" {
				typ = "temp"
			}
			created := createKey(t, fx.ts, receiver.token, fmt.Sprintf(`{"type":%q}`, typ))
			tc.run(t, fx, sender, receiver, created["key_id"].(string), created["plaintext"].(string))
		})
	}
}

// pairReq 最小合法 /pair 请求体。
func pairReq(sender pairDevice, plain string) map[string]any {
	return map[string]any{
		"key": plain, "device_id": sender.id,
		"files": pairFiles([3]any{"a", 1, "h"}),
	}
}

// TestPairPrepareShapeAndNoCredentialLeak brief ④-7：prepare 响应逐字 6 字段
// （temp → need_confirm；fixed 白名单内 → allowed）+ 不消耗密钥 + 不下发凭证
// （负向：响应体不含 plaintext/device_token/session_id）。
func TestPairPrepareShapeAndNoCredentialLeak(t *testing.T) {
	fx := newPairServer(t)
	sender := fx.registerDevice("pair-prep-sender")
	receiver := fx.registerDevice("pair-prep-receiver")
	temp := createKey(t, fx.ts, receiver.token, `{"type":"temp","ttl_seconds":600}`)
	fixed := createKey(t, fx.ts, receiver.token, `{"type":"fixed"}`)
	fx.setOnline(receiver.id)
	fx.allow(receiver, sender)
	const ip = "203.0.113.74"
	fx.cleanupIP(ip)

	// temp：6 字段逐字形状 + need_confirm=true/allowed=false
	code, raw := fx.pairPost(sender, "/api/v1/pair/prepare", ip, map[string]any{"key": temp["plaintext"].(string)})
	if code != http.StatusOK {
		t.Fatalf("status = %d, want 200 (%s)", code, raw)
	}
	for _, banned := range []string{"plaintext", "device_token", "session_id"} {
		if strings.Contains(string(raw), banned) {
			t.Errorf("prepare body leaks %q: %s", banned, raw)
		}
	}
	resp := mustDecodeJSON(t, raw)
	want := []string{"receiver", "online", "last_seen_at", "key_type", "need_confirm", "allowed"}
	if len(resp) != len(want) {
		t.Fatalf("prepare has %d fields (%v), want exactly %d", len(resp), resp, len(want))
	}
	recv, _ := resp["receiver"].(map[string]any)
	if recv["device_id"] != receiver.id || recv["name"] != receiver.name || recv["platform"] != "macos" {
		t.Errorf("receiver = %v, want (%s,%s,macos)", recv, receiver.id, receiver.name)
	}
	if resp["online"] != true {
		t.Errorf("online = %v, want true", resp["online"])
	}
	if ls, _ := resp["last_seen_at"].(string); ls == "" || !strings.HasSuffix(ls, "Z") {
		t.Errorf("last_seen_at = %v, want non-null UTC Z", resp["last_seen_at"])
	}
	if resp["key_type"] != "temp" || resp["need_confirm"] != true || resp["allowed"] != false {
		t.Errorf("temp prepare = (key_type=%v need_confirm=%v allowed=%v), want (temp,true,false)",
			resp["key_type"], resp["need_confirm"], resp["allowed"])
	}
	// 不消耗密钥
	var used *time.Time
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT used_at FROM receive_keys WHERE key_id = $1`, temp["key_id"].(string)).Scan(&used); err != nil {
		t.Fatalf("key row: %v", err)
	}
	if used != nil {
		t.Fatalf("used_at = %v, want NULL after prepare", used)
	}

	// 展示形态（连字符 + 小写）与裸大写等价
	variant := strings.ToLower(temp["plaintext"].(string)[:4]) + "-" + temp["plaintext"].(string)[4:]
	code, raw = fx.pairPost(sender, "/api/v1/pair/prepare", ip, map[string]any{"key": variant})
	if code != http.StatusOK {
		t.Fatalf("variant prepare status = %d (%s)", code, raw)
	}

	// fixed + 白名单内：allowed=true / need_confirm=false / key_type=fixed
	code, raw = fx.pairPost(sender, "/api/v1/pair/prepare", ip, map[string]any{"key": fixed["plaintext"].(string)})
	if code != http.StatusOK {
		t.Fatalf("fixed prepare status = %d (%s)", code, raw)
	}
	fresp := mustDecodeJSON(t, raw)
	if fresp["key_type"] != "fixed" || fresp["need_confirm"] != false || fresp["allowed"] != true {
		t.Errorf("fixed allowlisted prepare = (key_type=%v need_confirm=%v allowed=%v), want (fixed,false,true)",
			fresp["key_type"], fresp["need_confirm"], fresp["allowed"])
	}
}

// TestPairReceiverLimitSharedBucket brief ④-6：prepare 与 pair 合并计数（共享
// receiver 桶）+ 429 前置拒绝本身是 IP 维失败出口（brief「失败路径计数」逐字口径）。
func TestPairReceiverLimitSharedBucket(t *testing.T) {
	fx := newPairServer(t)
	sender := fx.registerDevice("pair-rl-sender")
	receiver := fx.registerDevice("pair-rl-receiver")
	created := createKey(t, fx.ts, receiver.token, `{"type":"fixed"}`)
	plain := created["plaintext"].(string)
	fx.setOnline(receiver.id)
	const ip = "203.0.113.75"
	fx.cleanupIP(ip)

	// 注入 9 行 receiver 尝试（SQL 直写 created_at，60s 窗口内）
	fx.injectReceiverAttempts(receiver.id, 9)

	// prepare 成功：Record(receiver, ok=true) → 桶内第 10 行
	code, raw := fx.pairPost(sender, "/api/v1/pair/prepare", ip, map[string]any{"key": plain})
	if code != http.StatusOK {
		t.Fatalf("prepare status = %d, want 200 (%s)", code, raw)
	}
	// 同桶第 11 次尝试（pair）：receiver 维 Check 拒绝 → 429 + retry_after_seconds
	code, raw = fx.pairPost(sender, "/api/v1/pair", ip, pairReq(sender, plain))
	if code != http.StatusTooManyRequests {
		t.Fatalf("pair status = %d, want 429 (%s)", code, raw)
	}
	body := mustDecodeJSON(t, raw)
	if body["error"] != "RATE_LIMITED" {
		t.Fatalf("error = %v, want RATE_LIMITED", body["error"])
	}
	details, _ := body["details"].(map[string]any)
	if secs, _ := details["retry_after_seconds"].(float64); secs <= 0 {
		t.Fatalf("retry_after_seconds = %v, want > 0", details["retry_after_seconds"])
	}
	// 429 前置拒绝本身是失败出口 → IP 维 Record(ok=false)（brief 逐字；tokenHandler
	// 的 429 Check 拒绝不 Record，此处为 /pair 端点自身语义，plan Q3 复议同判）
	if got := fx.count(`SELECT count(*) FROM auth_attempts WHERE subject_kind = 'ip' AND subject = $1 AND ok = false`, ip); got < 1 {
		t.Fatalf("ip failure rows = %d, want >= 1 (429 exit must count)", got)
	}
	// 负向：Check 拒绝不落 receiver 维（归属未定 + 被拒桶可能是其自身）：
	// 桶内恰 10 行 = 9 注入 + prepare 成功 1
	if got := fx.count(`SELECT count(*) FROM auth_attempts WHERE subject_kind = 'receiver' AND subject = $1`, receiver.id); got != 10 {
		t.Fatalf("receiver rows = %d, want exactly 10", got)
	}
}

// TestPairReceiverLimitFailureCountsInWindow brief ④-6：同一 60s 窗口内归属已定的
// 失败尝试（403 KEY_EXPIRED）同样落 receiver 桶，与成功同窗累计。
func TestPairReceiverLimitFailureCountsInWindow(t *testing.T) {
	fx := newPairServer(t)
	sender := fx.registerDevice("pair-rlf-sender")
	receiver := fx.registerDevice("pair-rlf-receiver")
	expired := createKey(t, fx.ts, receiver.token, `{"type":"fixed"}`)
	valid := createKey(t, fx.ts, receiver.token, `{"type":"fixed"}`)
	fx.setOnline(receiver.id)
	const ip = "203.0.113.76"
	fx.cleanupIP(ip)

	if _, err := fx.pool.Exec(context.Background(),
		`UPDATE receive_keys SET expires_at = now() - interval '1 second' WHERE key_id = $1`,
		expired["key_id"].(string)); err != nil {
		t.Fatalf("expire key: %v", err)
	}
	fx.injectReceiverAttempts(receiver.id, 9)

	// 第 10 次：过期密钥 403 KEY_EXPIRED（归属已确定 → receiver 失败计数）
	code, raw := fx.pairPost(sender, "/api/v1/pair", ip, pairReq(sender, expired["plaintext"].(string)))
	if code != http.StatusForbidden || mustDecodeJSON(t, raw)["error"] != "KEY_EXPIRED" {
		t.Fatalf("expired pair = %d %v, want 403 KEY_EXPIRED (%s)", code, mustDecodeJSON(t, raw)["error"], raw)
	}
	// 第 11 次：有效密钥也 429（失败与成功同窗）
	code, raw = fx.pairPost(sender, "/api/v1/pair", ip, pairReq(sender, valid["plaintext"].(string)))
	if code != http.StatusTooManyRequests || mustDecodeJSON(t, raw)["error"] != "RATE_LIMITED" {
		t.Fatalf("valid pair after failures = %d %v, want 429 RATE_LIMITED (%s)",
			code, mustDecodeJSON(t, raw)["error"], raw)
	}
	if got := fx.count(`SELECT count(*) FROM auth_attempts WHERE subject_kind = 'receiver' AND subject = $1 AND ok = false`, receiver.id); got != 1 {
		t.Fatalf("receiver failure rows = %d, want exactly 1 (the 403 exit)", got)
	}
}

// injectReceiverAttempts SQL 直写 n 行 receiver 尝试（created_at 注入为 1s 前，
// 恒在 60s 窗口内；对齐 U-M1-02 ratelimit 集成测试的注入先例）。
func (fx *pairFixture) injectReceiverAttempts(deviceID string, n int) {
	t := fx.t
	for i := 0; i < n; i++ {
		if _, err := fx.pool.Exec(context.Background(),
			`INSERT INTO auth_attempts (subject_kind, subject, ok, created_at) VALUES ('receiver', $1, true, $2)`,
			deviceID, time.Now().UTC().Add(-time.Second)); err != nil {
			t.Fatalf("inject attempt #%d: %v", i+1, err)
		}
	}
}
