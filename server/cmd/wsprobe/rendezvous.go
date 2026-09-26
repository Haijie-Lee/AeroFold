// rendezvous 场景编排（U-M2-03 T5 验收仪器；plan §4-T5 ③逐字时序）：自含双
// 设备编排（不再依赖外部脚本），走完 注册 → 双 challenge（REST token①/WS
// 首帧材料②，nonce 单次禁复用）→ WS 先建连（presence 在线 + offer 在册前置）
// → B 建 temp key → A prepare/pair → B accept → A 旁听 pair.accepted 同步 →
// 双收 connect.session_offer → GUEST_TICKET 经 GET relay-offer 兜底通道实测。
//
// 输出面纪律（plan §4-T5 ⑤ + U-M2-08 C-G 六行）：stdout 恰六行 NAME=value
//（SESSION_ID/SID/HOST_TICKET/GUEST_TICKET/TOKEN_A/RATE_HINT——`eval
// "$(wsprobe -scenario rendezvous)"` 直接消费）；全部进度与帧 dump 走 stderr，
// 其中 ticket/sid 截断前 8 字符（G4：凭据不入实录流）。任一步失败 fatal 非零
// 退出，stdout 无半程输出。

package main

import (
	"bytes"
	"context"
	"crypto/ed25519"
	"crypto/rand"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/auth"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
)

// scenarioRendezvous -scenario 取值（唯一支持的场景；逐字 plan §4-T5）。
const scenarioRendezvous = "rendezvous"

// 出站事件名字面（工具侧镜像 httpapi 常量——cmd 不引 httpapi 包，C.12 注册表
// 为双端单一出处；拼写漂移由 scenario 实链失败显型，无静默面）。
const (
	eventPairAccepted = "pair.accepted"
	eventSessionOffer = "connect.session_offer"
)

// offerPayload connect.session_offer 载荷 / GET relay-offer 响应（C.12 八字段
// 工具侧镜像，server/relayoffer.OfferPayload 同形）。
type offerPayload struct {
	SessionID   string   `json:"session_id"`
	SID         string   `json:"sid"`
	Role        string   `json:"role"`
	Ticket      string   `json:"ticket"`
	RelayURLs   []string `json:"relay_urls"`
	STUNServers []string `json:"stun_servers"`
	ExpiresAt   string   `json:"expires_at"`
	RateHint    int      `json:"rate_hint"`
}

// rvDevice 场景内单设备身份：自生成密钥对（自含编排不依赖外部 seed）、REST
// token（challenge①）与 WS 首帧材料（challenge②）严格分离——nonce 单次，
// REST 与 WS 禁复用（main.go:208-209 陷阱的编排侧对齐）。
type rvDevice struct {
	name    string
	priv    ed25519.PrivateKey
	pub     ed25519.PublicKey
	id      string
	token   string // REST JWT（prepare/pair/keys/relay-offer 用）
	nonceWS string // challenge②（WS 首帧专用）
	sigWS   []byte // nonceWS 签名
}

// rvEvent 出站信封帧（解出 type + payload 原文）。
type rvEvent struct {
	Type    string
	Payload json.RawMessage
}

// rvConn 单设备 WS 连接面：读循环 goroutine 收帧入带缓冲通道，退出原因入
// errs（读循环先发 errs 再 close events——waitEvent 依赖此序防热循环）。
type rvConn struct {
	dev    *rvDevice
	conn   *ws.Conn
	events chan rvEvent
	errs   chan error
}

// rvClient 场景共享件：REST 基址 + 拨号选项（自签跳过校验经 -insecure-tls 透传）。
type rvClient struct {
	api  string
	http *http.Client
	dial *ws.DialOptions
}

// runRendezvous 编排入口。总超时由 -timeout 承载（默认 30s：全链数秒级，
// 超时即失败证据）。
func runRendezvous(api string, dialOpts *ws.DialOptions, total time.Duration) {
	ctx, cancel := context.WithTimeout(context.Background(), total)
	defer cancel()
	c := &rvClient{api: api, http: &http.Client{Timeout: 10 * time.Second}, dial: dialOpts}

	// ① 注册（内收原外部脚本逻辑）；② 每设备两次独立 challenge
	devA := c.newDevice("wsprobe-a")
	devB := c.newDevice("wsprobe-b")
	c.register(devA)
	c.register(devB)
	c.authToken(devA)   // challenge① → token①（A=sender 侧全部 REST 用）
	c.authToken(devB)   // challenge① → token②（B=receiver 侧全部 REST 用）
	c.wsChallenge(devA) // challenge② → WS 首帧材料
	c.wsChallenge(devB)

	// ②b WS 先建连——必须在 prepare 之前：presence 在线仅由 WS 鉴权路径设置，
	// /pair 有 receiver 在线二次校验，accept 时点 offer 推送只达当前连接集
	//（Hub 无离线缓冲——晚建连则 offer 永收不到，plan §4-T5 ③逐字）
	connA := c.dialWS(ctx, devA)
	defer closeConn(connA)
	connB := c.dialWS(ctx, devB)
	defer closeConn(connB)
	// 在线同步点：WS 鉴权 → presence.Connect 是异步链，先确认双双在线再进
	// REST 序列，消除「pair 先于 B 上线到达」的跨设备竞态
	c.waitPresenceOnline(ctx, devA)
	c.waitPresenceOnline(ctx, devB)

	// ③ REST 序列（行为者钉死：prepare 与 /pair 是 sender 端点、accept 是
	// receiver 端点）
	key := c.createTempKey(devB)   // B（token②）建 temp key，明文仅回显一次
	c.pairPrepare(devA, key)       // A（token①）prepare
	sessionID := c.pair(devA, key) // A（token①）pair → $SESSION_ID
	c.accept(devB, sessionID)      // B（token②）accept——B 的同步点 = 自身 200
	// A 的同步点 = 旁听 pair.accepted（accept 只推 sender，B 收不到——G1）
	c.waitEvent(ctx, connA, eventPairAccepted)

	// ④ accept 时点双方各收 connect.session_offer（WS 前置建连保证在册）
	hostPayload, err := decodeOffer(c.waitEvent(ctx, connA, eventSessionOffer))
	if err != nil {
		fatal("decode session_offer (A): %v", err)
	}
	guestPushed, err := decodeOffer(c.waitEvent(ctx, connB, eventSessionOffer))
	if err != nil {
		fatal("decode session_offer (B): %v", err)
	}
	if hostPayload.Role != "host" {
		fatal("A 应得 host 票, got %q", hostPayload.Role)
	}
	if guestPushed.Role != "guest" {
		fatal("B 应得 guest 票, got %q", guestPushed.Role)
	}
	if hostPayload.SID != guestPushed.SID {
		fatal("双方 sid 不一致: %.8s vs %.8s", hostPayload.SID, guestPushed.SID)
	}

	// ⑤ GUEST_TICKET 经 GET relay-offer 以 token② 拉取（兜底通道实测——
	// 推送只达 accept 时点在册连接，兜底拉取是离线方的正规通道）
	guestPayload := c.fetchRelayOffer(devB, sessionID)
	if guestPayload.SID != guestPushed.SID {
		// 确定性派生（同 sessionID 同 sid）违约即 minter 状态化——实链红灯
		fatal("GET 重铸 sid 与推送不一致: %.8s vs %.8s", guestPayload.SID, guestPushed.SID)
	}

	// 六行 NAME=value（前五行顺序逐字 plan §4-T5 ⑤；SESSION_ID=会话 UUID、
	// SID=票面 HMAC sid——两者语义不同，前者供 relay-offer URL）。第六行
	// RATE_HINT（U-M2-08 C-G 仅追加，前五行次序/格式不动——既有 judge 解析
	// 兼容）：值取自 GET relay-offer 响应解析（与 GET 面同源 hint.go 计算
	// 结果；默认部署 hint 关=0），非绑定建议，消费方自决
	fmt.Printf("SESSION_ID=%s\n", sessionID)
	fmt.Printf("SID=%s\n", guestPayload.SID)
	fmt.Printf("HOST_TICKET=%s\n", hostPayload.Ticket)
	fmt.Printf("GUEST_TICKET=%s\n", guestPayload.Ticket)
	fmt.Printf("TOKEN_A=%s\n", devA.token)
	fmt.Printf("RATE_HINT=%d\n", guestPayload.RateHint)
	prog("rendezvous done")
}

// prog rendezvous 进度出口：stderr——stdout 专属六行 NAME=value（eval 消费面
// 零污染）；时间戳口径与 out 一致（RFC3339Nano UTC）。
func prog(format string, args ...any) {
	fmt.Fprintf(os.Stderr, "[%s] %s\n", time.Now().UTC().Format(time.RFC3339Nano), fmt.Sprintf(format, args...))
}

// truncate8 凭据类字段（ticket/token/sid）诊断截断口径：前 8 字符+…（G4）。
func truncate8(s string) string {
	if len(s) <= 8 {
		return s
	}
	return s[:8] + "…"
}

// describeFrame 帧 dump 的脱敏面：session_offer 帧 ticket/sid 截断（其余七
// 字段原样）；其它事件类型不含凭据，原文透传。
func describeFrame(typ string, payload json.RawMessage) string {
	if typ != eventSessionOffer {
		return string(payload)
	}
	var p offerPayload
	if json.Unmarshal(payload, &p) != nil {
		return "<opaque>"
	}
	p.Ticket = truncate8(p.Ticket)
	p.SID = truncate8(p.SID)
	b, err := json.Marshal(p)
	if err != nil {
		return "<opaque>"
	}
	return string(b)
}

// decodeOffer 解 connect.session_offer 载荷并校验凭据三键非空（错误返回而非
// fatal——单测可达；调用方编排语境统一 fatal）。
func decodeOffer(raw json.RawMessage) (offerPayload, error) {
	var p offerPayload
	if err := json.Unmarshal(raw, &p); err != nil {
		return p, err
	}
	if p.SID == "" || p.Role == "" || p.Ticket == "" {
		return p, fmt.Errorf("incomplete offer (sid/role/ticket 必填)")
	}
	return p, nil
}

// wsURLFromAPI 由 REST 基址推导 WS 地址（litmus C2 钉死）：http→ws、https→
// wss，拼固定路径 /api/v1/ws；非 http(s) 视为裸 host 走 ws://。
func wsURLFromAPI(api string) string {
	scheme, host := "ws", api
	if u, err := url.Parse(api); err == nil && (u.Scheme == "http" || u.Scheme == "https") {
		host = u.Host
		if u.Scheme == "https" {
			scheme = "wss"
		}
	}
	return scheme + "://" + host + "/api/v1/ws"
}

// newDevice 生成场景内设备密钥对（crypto/rand 失败即 fatal——凭据熵不可降级）。
func (c *rvClient) newDevice(name string) *rvDevice {
	pub, priv, err := ed25519.GenerateKey(rand.Reader)
	if err != nil {
		fatal("generate device key: %v", err)
	}
	return &rvDevice{name: name, priv: priv, pub: pub}
}

// rest 单发 REST 调用：body 非 nil → JSON 序列化 + Content-Type；out 非 nil →
// 解码响应；非 2xx → fatal（含错误信封原文，工具无重试——实录链失败即证据）。
func (c *rvClient) rest(method, path, token string, body, out any) {
	var rd io.Reader
	if body != nil {
		buf, err := json.Marshal(body)
		if err != nil {
			fatal("marshal %s body: %v", path, err)
		}
		rd = bytes.NewReader(buf)
	}
	req, err := http.NewRequest(method, c.api+path, rd)
	if err != nil {
		fatal("build %s request: %v", path, err)
	}
	if body != nil {
		req.Header.Set("Content-Type", "application/json")
	}
	if token != "" {
		req.Header.Set("Authorization", "Bearer "+token)
	}
	resp, err := c.http.Do(req)
	if err != nil {
		fatal("rest %s %s: %v", method, path, err)
	}
	defer func() { _ = resp.Body.Close() }()
	raw, err := io.ReadAll(resp.Body)
	if err != nil {
		fatal("rest %s %s: read response: %v", method, path, err)
	}
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		fatal("rest %s %s: status=%d body=%s", method, path, resp.StatusCode, bytes.TrimSpace(raw))
	}
	if out != nil && json.Unmarshal(raw, out) != nil {
		fatal("rest %s %s: decode response: %s", method, path, bytes.TrimSpace(raw))
	}
}

// register ① POST /api/v1/devices/register（幂等 upsert by public_key——场景
// 重跑复用同 device_id，对端无残留）。
func (c *rvClient) register(d *rvDevice) {
	var out struct {
		DeviceID string `json:"device_id"`
	}
	c.rest(http.MethodPost, "/api/v1/devices/register", "", map[string]any{
		"public_key": base64.StdEncoding.EncodeToString(d.pub),
		"platform":   "wsprobe",
		"name":       d.name,
	}, &out)
	if out.DeviceID == "" {
		fatal("register %s: empty device_id", d.name)
	}
	d.id = out.DeviceID
	prog("registered %s device_id=%s", d.name, d.id)
}

// authToken ② challenge① → 签名 → POST token 得 REST JWT。
func (c *rvClient) authToken(d *rvDevice) {
	nonce := fetchChallengeLogged(c.api, d.id, prog)
	sig := ed25519.Sign(d.priv, []byte(auth.CanonicalNoncePrefix+nonce))
	var out struct {
		DeviceToken string `json:"device_token"`
	}
	c.rest(http.MethodPost, "/api/v1/devices/auth/token", "", map[string]any{
		"device_id": d.id,
		"nonce":     nonce,
		"signature": base64.StdEncoding.EncodeToString(sig),
	}, &out)
	if out.DeviceToken == "" {
		fatal("token %s: empty device_token", d.name)
	}
	d.token = out.DeviceToken
	prog("rest token ok device=%s token=%s", d.name, truncate8(out.DeviceToken))
}

// wsChallenge ② challenge② → 签名备置（首帧材料；与 challenge① 独立——
// nonce 单次，REST 与 WS 禁复用）。
func (c *rvClient) wsChallenge(d *rvDevice) {
	d.nonceWS = fetchChallengeLogged(c.api, d.id, prog)
	d.sigWS = ed25519.Sign(d.priv, []byte(auth.CanonicalNoncePrefix+d.nonceWS))
}

// dialWS ②b 建 WS 连接并发首帧鉴权材料；读循环随后启动（帧留痕经 stderr）。
func (c *rvClient) dialWS(ctx context.Context, d *rvDevice) *rvConn {
	wsURL := wsURLFromAPI(c.api)
	conn, err := ws.Dial(ctx, wsURL, c.dial)
	if err != nil {
		fatal("dial ws %s (%s): %v", d.name, wsURL, err)
	}
	first, err := json.Marshal(struct {
		DeviceID  string `json:"device_id"`
		Nonce     string `json:"nonce"`
		Signature string `json:"signature"`
		LastSeq   uint64 `json:"last_seq"`
	}{d.id, d.nonceWS, base64.StdEncoding.EncodeToString(d.sigWS), 0})
	if err != nil {
		fatal("marshal first frame: %v", err)
	}
	wctx, cancel := context.WithTimeout(ctx, wsWriteTimeout)
	defer cancel()
	if err := conn.WriteText(wctx, first); err != nil {
		fatal("write first frame %s: %v", d.name, err)
	}
	rc := &rvConn{dev: d, conn: conn, events: make(chan rvEvent, 32), errs: make(chan error, 1)}
	go rc.readLoop(ctx)
	prog("ws connected device=%s url=%s", d.name, wsURL)
	return rc
}

// readLoop 收帧入通道；信封解不出 type 的帧忽略（理论不达——非信封帧只可能
// 是对端杂音）。退出序契约：先 errs 后 close events（waitEvent 依赖）。
func (c *rvConn) readLoop(ctx context.Context) {
	for {
		_, payload, err := c.conn.ReadMessage(ctx)
		if err != nil {
			c.errs <- err
			close(c.events)
			return
		}
		var m struct {
			Type    string          `json:"type"`
			Payload json.RawMessage `json:"payload"`
		}
		if json.Unmarshal(payload, &m) != nil || m.Type == "" {
			continue
		}
		prog("frame device=%s type=%s payload=%s", c.dev.name, m.Type, describeFrame(m.Type, m.Payload))
		c.events <- rvEvent{m.Type, m.Payload}
	}
}

// waitEvent 等待指定 type 的出站帧（其它类型旁路丢弃——已在 stderr 留痕）；
// WS 断开 / 总超时 → fatal（编排无重试）。
func (c *rvClient) waitEvent(ctx context.Context, rc *rvConn, typ string) json.RawMessage {
	for {
		select {
		case ev, ok := <-rc.events:
			if !ok {
				// 读循环已退出：errs 必有终态（readLoop 先发后关的序契约）
				fatal("device %s: ws closed while waiting %s: %v", rc.dev.name, typ, <-rc.errs)
			}
			if ev.Type == typ {
				return ev.Payload
			}
		case err := <-rc.errs:
			fatal("device %s: ws closed while waiting %s: %v", rc.dev.name, typ, err)
		case <-ctx.Done():
			fatal("device %s: timeout waiting %s", rc.dev.name, typ)
		}
	}
}

// closeConn 编排收尾的有界优雅关闭（库幂等；失败静默——收尾不掩盖主结果）。
func closeConn(rc *rvConn) {
	ctx, cancel := context.WithTimeout(context.Background(), wsWriteTimeout)
	defer cancel()
	_ = rc.conn.Close(ctx)
}

// waitPresenceOnline 轮询 GET /devices/{id}/presence 直到 online（异步链同步
// 点：WS 首帧鉴权 → presence.Connect 完成前，/pair 的 receiver 在线校验会
// 409——先确认在线再进 REST 序列）。
func (c *rvClient) waitPresenceOnline(ctx context.Context, d *rvDevice) {
	deadline := time.Now().Add(10 * time.Second)
	for {
		var out struct {
			Online bool `json:"online"`
		}
		c.rest(http.MethodGet, "/api/v1/devices/"+d.id+"/presence", d.token, nil, &out)
		if out.Online {
			prog("presence online device=%s", d.name)
			return
		}
		if time.Now().After(deadline) {
			fatal("device %s: presence never online (WS auth chain incomplete)", d.name)
		}
		select {
		case <-ctx.Done():
			fatal("device %s: context done waiting presence", d.name)
		case <-time.After(100 * time.Millisecond):
		}
	}
}

// createTempKey ③ B（receiver，token②）POST receive/keys 建 temp key；明文
// 仅回显一次，进程内变量交 A——任何日志不得携带（G4）。
func (c *rvClient) createTempKey(d *rvDevice) string {
	var out struct {
		Plaintext string `json:"plaintext"`
	}
	c.rest(http.MethodPost, "/api/v1/receive/keys", d.token, map[string]any{"type": "temp"}, &out)
	if out.Plaintext == "" {
		fatal("receive/keys %s: empty plaintext", d.name)
	}
	prog("temp key created device=%s", d.name)
	return out.Plaintext
}

// pairPrepare ③ A（token①）POST pair/prepare（预检——不消耗密钥不建会话）。
func (c *rvClient) pairPrepare(d *rvDevice, key string) {
	var out struct {
		Online bool `json:"online"`
	}
	c.rest(http.MethodPost, "/api/v1/pair/prepare", d.token, map[string]any{"key": key}, &out)
	prog("prepare ok online=%v", out.Online)
}

// pair ③ A（token①）POST pair：temp key → pending 会话，响应含 session_id。
func (c *rvClient) pair(d *rvDevice, key string) string {
	var out struct {
		SessionID string `json:"session_id"`
		State     string `json:"state"`
	}
	c.rest(http.MethodPost, "/api/v1/pair", d.token, map[string]any{
		"key":       key,
		"device_id": d.id,
		"files": []map[string]any{{
			"rel_path": "rendezvous-probe.bin",
			"size":     16,
			"hash":     "",
		}},
	}, &out)
	if out.SessionID == "" {
		fatal("pair: empty session_id")
	}
	prog("pair ok session_id=%s state=%s", out.SessionID, out.State)
	return out.SessionID
}

// accept ③ B（receiver 专属，token②）POST accept——同步点 = 自身 200 响应
// （B 收不到 pair.accepted，G1 禁改投递面）。
func (c *rvClient) accept(d *rvDevice, sessionID string) {
	c.rest(http.MethodPost, "/api/v1/sessions/"+sessionID+"/accept", d.token, nil, nil)
	prog("accept ok device=%s (sync point = own 200)", d.name)
}

// fetchRelayOffer ⑤ GET relay-offer 兜底通道（token② 拉取 GUEST_TICKET——
// 幂等重铸同 sid 新 jti/exp）。
func (c *rvClient) fetchRelayOffer(d *rvDevice, sessionID string) offerPayload {
	var p offerPayload
	c.rest(http.MethodGet, "/api/v1/sessions/"+sessionID+"/relay-offer", d.token, nil, &p)
	if p.Ticket == "" || p.SID == "" {
		fatal("relay-offer %s: incomplete payload", d.name)
	}
	prog("relay-offer ok device=%s role=%s sid=%s", d.name, p.Role, truncate8(p.SID))
	return p
}
