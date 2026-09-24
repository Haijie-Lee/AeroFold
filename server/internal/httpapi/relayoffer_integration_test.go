//go:build integration

// relay-offer 信令面集成测试（U-M2-03 T2 验证期望 ≥7 具名；真 PG + 真 Redis，
// 复用 sessFixture 栈——经 newSessFixtureRelay 注入 relayoffer.Service）。票据
// key 用 wire/vectors/session_offer.json note 声明的公开样例值（G4：真实 key
// 不入 git，测试域哑值）；断言面 = 错误逐码 + 票 Verify 环回 + 角色裁剪反向。
package httpapi

import (
	"context"
	"encoding/json"
	"net/http"
	"strings"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/relayoffer"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayticket"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
)

// relayTestKey 固定测试向量 key（session_offer.json 金样 note 声明的公开样例值，
// 与 relayoffer 包单测同源——非生产值）。
var relayTestKey = []byte("aerofold-sample-ticket-key")

// relayTestOrigin 固定公网 origin：relay_urls/stun_servers 逐字断言的期望来源。
const relayTestOrigin = "https://203-0-113-10.sslip.io"

// newRelayTestService 标准测试 minter（样例 key + sslip origin + STUN 双口 +
// TTL 1h；时钟缺省走 time.Now——Verify 环回按墙钟查 exp，注 fakeClock 须推进）。
func newRelayTestService() *relayoffer.Service {
	return &relayoffer.Service{
		Key:  relayTestKey,
		TTL:  time.Hour,
		URLs: relayoffer.AssembleURLs(relayTestOrigin, []string{"3478", "3479"}),
	}
}

// relayPairAccepted 走 /pair 全链建 pending 会话并 accept（receiver 须先在线——
// /pair 二次在线校验），返回 session_id。sender 未连 WS 时 offer 0 投递仅 warn。
func (fx *sessFixture) relayPairAccepted(sender, receiver sessDevice) string {
	t := fx.t
	plain, _ := fx.sessCreateKey(receiver)
	fx.sessConnect(receiver)
	sid := fx.sessPairPending(sender, plain)
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/accept", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("accept = %d (%s)", code, raw)
	}
	return sid
}

// TestAcceptPushesSessionOffersToBothParties ①：accept 后 sender（host）与
// receiver（guest）各收恰一帧 connect.session_offer——插入点顺序 = pair.accepted
// 之后（sender 侧帧序逐字）；载荷角色与当事方匹配；裁剪反向断言（host 载荷 JSON
// 不含 guest 票字面、对称）；两载荷同 sid（确定性派生）且恰八字段（C.12）。
func TestAcceptPushesSessionOffersToBothParties(t *testing.T) {
	fx := newSessFixtureRelay(t, newRelayTestService())
	sender := fx.register("ro-push-sender")
	receiver := fx.register("ro-push-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	sConn := fx.sessConnect(sender)
	sFrames, _ := collectFrames(t, sConn)
	rConn := fx.sessConnect(receiver)
	rFrames, _ := collectFrames(t, rConn)

	sid := fx.sessPairPending(sender, plain)
	if env := receiveFrame(t, rFrames); env.Type != "pair.request" {
		t.Fatalf("receiver type = %q, want pair.request", env.Type)
	}
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/accept", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("accept = %d (%s)", code, raw)
	}

	// sender 帧序：先 pair.accepted（插入点锚）后 connect.session_offer
	if env := receiveFrame(t, sFrames); env.Type != "pair.accepted" {
		t.Fatalf("sender#1 type = %q, want pair.accepted（插入点在 pair.accepted 之后）", env.Type)
	}
	envS := receiveFrame(t, sFrames)
	envR := receiveFrame(t, rFrames)
	if envS.Type != "connect.session_offer" || envR.Type != "connect.session_offer" {
		t.Fatalf("offer type = (%q, %q), want 双方各 connect.session_offer", envS.Type, envR.Type)
	}
	var so, ro relayoffer.OfferPayload
	if err := json.Unmarshal(envS.Payload, &so); err != nil {
		t.Fatalf("sender offer payload: %v", err)
	}
	if err := json.Unmarshal(envR.Payload, &ro); err != nil {
		t.Fatalf("receiver offer payload: %v", err)
	}
	// 角色与当事方匹配（RoleMapping：sender→host、receiver→guest）
	if so.Role != relayticket.RoleHost {
		t.Fatalf("sender role = %q, want host", so.Role)
	}
	if ro.Role != relayticket.RoleGuest {
		t.Fatalf("receiver role = %q, want guest", ro.Role)
	}
	// 票 Verify 环回：role/sid/MaxAttach=16 逐项（Verify 不查 max_attach，显式断言）
	ch, err := relayticket.Verify(relayTestKey, so.Ticket)
	if err != nil {
		t.Fatalf("host 票 Verify: %v", err)
	}
	cg, err := relayticket.Verify(relayTestKey, ro.Ticket)
	if err != nil {
		t.Fatalf("guest 票 Verify: %v", err)
	}
	if ch.Role != relayticket.RoleHost || ch.MaxAttach != 16 || ch.SID != so.SID {
		t.Fatalf("host claims = (role %q, max_attach %d, sid %q), want (host, 16, %q)",
			ch.Role, ch.MaxAttach, ch.SID, so.SID)
	}
	if cg.Role != relayticket.RoleGuest || cg.MaxAttach != 16 {
		t.Fatalf("guest claims = (role %q, max_attach %d), want (guest, 16)", cg.Role, cg.MaxAttach)
	}
	// 裁剪反向断言：本方载荷 JSON 不含对方票字面（最小授权）
	if strings.Contains(string(envS.Payload), ro.Ticket) {
		t.Error("host 载荷含 guest 票字面（裁剪失效）")
	}
	if strings.Contains(string(envR.Payload), so.Ticket) {
		t.Error("guest 载荷含 host 票字面（裁剪失效）")
	}
	// 两载荷同 sid 同 session_id；恰八字段（C.12 逐字，票对面字段不得外露）
	if so.SID != ro.SID || so.SessionID != sid || ro.SessionID != sid {
		t.Fatalf("载荷标识 = (host sid %q/session %q, guest sid %q/session %q), want 同 sid 且 session=%s",
			so.SID, so.SessionID, ro.SID, ro.SessionID, sid)
	}
	for name, payload := range map[string]relayoffer.OfferPayload{"host": so, "guest": ro} {
		b, _ := json.Marshal(payload)
		var m map[string]any
		if err := json.Unmarshal(b, &m); err != nil {
			t.Fatalf("%s 载荷非 JSON: %v", name, err)
		}
		if len(m) != 8 {
			t.Errorf("%s 载荷字段数 = %d, want 8（C.12 八字段）", name, len(m))
		}
	}
}

// TestRelayOfferGetRoundTrip ②：GET 当事方（receiver/guest 视角）→ 200 八字段
// 载荷 + Verify 环回（role guest、sid 形态、MaxAttach=16、V、fp）+ relay_urls/
// stun_servers 逐字（AEROFOLD_PUBLIC_ORIGIN 组装形态）+ rate_hint=0 + exp 未过期。
func TestRelayOfferGetRoundTrip(t *testing.T) {
	fx := newSessFixtureRelay(t, newRelayTestService())
	sender := fx.register("ro-get-sender")
	receiver := fx.register("ro-get-receiver")
	sid := fx.relayPairAccepted(sender, receiver)

	code, raw := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/relay-offer", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("relay-offer = %d (%s)", code, raw)
	}
	var m map[string]any
	if err := json.Unmarshal(raw, &m); err != nil {
		t.Fatalf("body 非 JSON: %v (%s)", err, raw)
	}
	if len(m) != 8 {
		t.Fatalf("字段数 = %d (%v), want 8（C.12 八字段逐字）", len(m), m)
	}
	var p relayoffer.OfferPayload
	if err := json.Unmarshal(raw, &p); err != nil {
		t.Fatalf("payload: %v", err)
	}
	if p.SessionID != sid || p.Role != relayticket.RoleGuest || p.RateHint != 0 {
		t.Fatalf("载荷核心 = (session %q, role %q, rate_hint %d), want (%s, guest, 0)",
			p.SessionID, p.Role, p.RateHint, sid)
	}
	if len(p.SID) != 32 {
		t.Fatalf("sid 长度 = %d, want 32 小写 hex", len(p.SID))
	}
	c, err := relayticket.Verify(relayTestKey, p.Ticket)
	if err != nil {
		t.Fatalf("票 Verify: %v", err)
	}
	if c.Role != relayticket.RoleGuest || c.SID != p.SID || c.MaxAttach != 16 || c.V != relayticket.Version {
		t.Fatalf("claims = (role %q, sid %q, max_attach %d, v %d), want (guest, %q, 16, %d)",
			c.Role, c.SID, c.MaxAttach, c.V, p.SID, relayticket.Version)
	}
	if len(c.FP) != 32 || c.FP == p.SID {
		t.Fatalf("fp = %q, want 32 hex 且异于 sid（前缀区分）", c.FP)
	}
	// URLs 逐字（litmus C5 变换规则产物）；expires_at RFC3339 且未过期
	wantURLs := []string{"wss://203-0-113-10.sslip.io/m2relay/pair"}
	if len(p.RelayURLs) != 1 || p.RelayURLs[0] != wantURLs[0] {
		t.Fatalf("relay_urls = %v, want %v", p.RelayURLs, wantURLs)
	}
	wantSTUN := []string{"203-0-113-10.sslip.io:3478", "203-0-113-10.sslip.io:3479"}
	if len(p.STUNServers) != 2 || p.STUNServers[0] != wantSTUN[0] || p.STUNServers[1] != wantSTUN[1] {
		t.Fatalf("stun_servers = %v, want %v", p.STUNServers, wantSTUN)
	}
	exp, err := time.Parse(time.RFC3339, m["expires_at"].(string))
	if err != nil {
		t.Fatalf("expires_at 非 RFC3339: %v", err)
	}
	if !exp.After(time.Now()) {
		t.Fatalf("expires_at = %v, want 未过期（TTL 1h）", exp)
	}
}

// TestRelayOfferRemintSameSIDDistinctJTI ③：GET 重铸幂等——两次拉取同 sid
// （确定性派生），票字面与 jti 各自漂移（无状态重铸契约，仅 jti/exp 漂移）。
func TestRelayOfferRemintSameSIDDistinctJTI(t *testing.T) {
	fx := newSessFixtureRelay(t, newRelayTestService())
	sender := fx.register("ro-remint-sender")
	receiver := fx.register("ro-remint-receiver")
	sid := fx.relayPairAccepted(sender, receiver)

	_, raw1 := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/relay-offer", sender.token, nil)
	var p1 relayoffer.OfferPayload
	if err := json.Unmarshal(raw1, &p1); err != nil {
		t.Fatalf("payload#1: %v", err)
	}
	_, raw2 := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/relay-offer", sender.token, nil)
	var p2 relayoffer.OfferPayload
	if err := json.Unmarshal(raw2, &p2); err != nil {
		t.Fatalf("payload#2: %v", err)
	}
	if p1.SID != p2.SID {
		t.Fatalf("重铸 sid 漂移：%q vs %q", p1.SID, p2.SID)
	}
	if p1.Ticket == p2.Ticket {
		t.Fatal("重铸票字面相同：jti 独立性失效")
	}
	c1, err := relayticket.Verify(relayTestKey, p1.Ticket)
	if err != nil {
		t.Fatalf("Verify#1: %v", err)
	}
	c2, err := relayticket.Verify(relayTestKey, p2.Ticket)
	if err != nil {
		t.Fatalf("Verify#2: %v", err)
	}
	if c1.ID == c2.ID {
		t.Fatalf("重铸 jti 同值 %q, want 漂移", c1.ID)
	}
	if c1.SID != c2.SID {
		t.Fatalf("票面 sid 漂移：%q vs %q", c1.SID, c2.SID)
	}
}

// TestRelayOfferNonParty404 ④：非当事方与未知会话 id 同归 404 SESSION_NOT_FOUND
// （不泄露存在性口径，partyOr404 复用）。
func TestRelayOfferNonParty404(t *testing.T) {
	fx := newSessFixtureRelay(t, newRelayTestService())
	sender := fx.register("ro-404-sender")
	receiver := fx.register("ro-404-receiver")
	stranger := fx.register("ro-404-stranger")
	sid := fx.relayPairAccepted(sender, receiver)

	for _, tc := range []struct {
		name string
		path string
		tok  string
	}{{"非当事方", "/api/v1/sessions/" + sid + "/relay-offer", stranger.token},
		{"未知会话", "/api/v1/sessions/sess_missing0000000000/relay-offer", sender.token}} {
		code, raw := fx.sessAuthed(http.MethodGet, tc.path, tc.tok, nil)
		if code != http.StatusNotFound {
			t.Fatalf("%s = %d (%s), want 404", tc.name, code, raw)
		}
		if got := sessDecode(t, raw)["error"]; got != "SESSION_NOT_FOUND" {
			t.Fatalf("%s error = %v, want SESSION_NOT_FOUND", tc.name, got)
		}
	}
}

// TestRelayOfferStateGateTableDriven ⑤⑥⑦合一（表驱动）：13 态闭集全走——
// accepted 及其后 7 非终态 GET → 200（connecting 为主场景：报候选后已迁移）；
// pending 与五终态 → 409 SESSION_STATE_CONFLICT。会话经 svc.Create + Transition
// 边表直调进各态（accepted 起点链沿 session.Can 合法边）。
func TestRelayOfferStateGateTableDriven(t *testing.T) {
	fx := newSessFixtureRelay(t, newRelayTestService())
	sender := fx.register("ro-gate-sender")
	receiver := fx.register("ro-gate-receiver")
	_, keyID := fx.sessCreateKey(receiver)

	// 各态到达链（Create(pending) 起点；每步均须 session.Can 合法边）
	chain := map[string][]string{
		session.StatePending:         {},
		session.StateAccepted:        {session.StateAccepted},
		session.StateConnecting:      {session.StateAccepted, session.StateConnecting},
		session.StateTransferring:    {session.StateAccepted, session.StateConnecting, session.StateTransferring},
		session.StateRelayVerifying:  {session.StateAccepted, session.StateConnecting, session.StateTransferring, session.StateRelayVerifying},
		session.StateAwaitingConsent: {session.StateAccepted, session.StateConnecting, session.StateTransferring, session.StateRelayVerifying, session.StateAwaitingConsent},
		session.StatePaused:          {session.StateAccepted, session.StateConnecting, session.StateTransferring, session.StatePaused},
		session.StateVerifying:       {session.StateAccepted, session.StateConnecting, session.StateTransferring, session.StateVerifying},
		session.StateCompleted:       {session.StateAccepted, session.StateConnecting, session.StateTransferring, session.StateVerifying, session.StateCompleted},
		session.StateRejected:        {session.StateRejected},
		session.StateExpired:         {session.StateExpired},
		session.StateFailed:          {session.StateAccepted, session.StateConnecting, session.StateFailed},
		session.StateAbandoned:       {session.StateAccepted, session.StateConnecting, session.StateTransferring, session.StatePaused, session.StateAbandoned},
	}
	svc := &session.Service{DB: fx.pool}
	ctx := context.Background()

	for _, tt := range []struct {
		state string
		want  bool // true = 可发（200）；false = 409
	}{
		{session.StateAccepted, true},
		{session.StateConnecting, true}, // 兜底主场景：报候选后已迁移（R2 修钉住）
		{session.StateTransferring, true},
		{session.StateRelayVerifying, true},
		{session.StateAwaitingConsent, true},
		{session.StatePaused, true},
		{session.StateVerifying, true},
		{session.StatePending, false},
		{session.StateRejected, false},
		{session.StateExpired, false},
		{session.StateCompleted, false},
		{session.StateFailed, false},
		{session.StateAbandoned, false},
	} {
		t.Run(tt.state, func(t *testing.T) {
			rec, err := svc.Create(ctx, sender.id, receiver.id, keyID, "temp", session.StatePending, 10, fx.fc.Now())
			if err != nil {
				t.Fatalf("Create: %v", err)
			}
			from := session.StatePending
			for _, to := range chain[tt.state] {
				if _, err := svc.Transition(ctx, rec.ID, from, to, "", "", fx.fc.Now()); err != nil {
					t.Fatalf("Transition(%s→%s): %v", from, to, err)
				}
				from = to
			}
			code, raw := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+rec.ID+"/relay-offer", sender.token, nil)
			if tt.want {
				if code != http.StatusOK {
					t.Fatalf("GET = %d (%s), want 200", code, raw)
				}
				var p relayoffer.OfferPayload
				if err := json.Unmarshal(raw, &p); err != nil {
					t.Fatalf("payload: %v", err)
				}
				if p.SessionID != rec.ID || p.Role != relayticket.RoleHost {
					t.Fatalf("载荷 = (session %q, role %q), want (%s, host)", p.SessionID, p.Role, rec.ID)
				}
				return
			}
			if code != http.StatusConflict {
				t.Fatalf("GET = %d (%s), want 409", code, raw)
			}
			if got := sessDecode(t, raw)["error"]; got != "SESSION_STATE_CONFLICT" {
				t.Fatalf("error = %v, want SESSION_STATE_CONFLICT", got)
			}
		})
	}
}

// TestRelayOfferKeyNotConfigured503 ⑧：key 未配（Configured=false，路由照挂）→
// GET 503 纯文本 `ticket key not configured`（同 m2relay 字面）；accept 主面不受
// 损（200）且推送跳过——sender 收 pair.accepted 后无 session_offer 帧。
func TestRelayOfferKeyNotConfigured503(t *testing.T) {
	fx := newSessFixtureRelay(t, &relayoffer.Service{TTL: time.Hour}) // 空 key → 未配置
	sender := fx.register("ro-503-sender")
	receiver := fx.register("ro-503-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	sConn := fx.sessConnect(sender)
	sFrames, _ := collectFrames(t, sConn)
	fx.sessConnect(receiver)
	sid := fx.sessPairPending(sender, plain)

	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/accept", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("accept = %d (%s), want 200（key 未配主面不受损）", code, raw)
	}
	if env := receiveFrame(t, sFrames); env.Type != "pair.accepted" {
		t.Fatalf("sender type = %q, want pair.accepted", env.Type)
	}
	// 负向：推送跳过——短暂窗口内 sender 无后续帧
	select {
	case f := <-sFrames:
		t.Fatalf("key 未配时 sender 收到意外帧: %s", f)
	case <-time.After(300 * time.Millisecond):
	}

	code, raw = fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/relay-offer", sender.token, nil)
	if code != http.StatusServiceUnavailable {
		t.Fatalf("relay-offer = %d (%s), want 503", code, raw)
	}
	if !strings.Contains(string(raw), "ticket key not configured") {
		t.Fatalf("503 body = %q, want 文本 `ticket key not configured`", raw)
	}
	// 纯文本出口（http.Error 同 m2relay 口径），非 JSON 信封
	if strings.HasPrefix(strings.TrimSpace(string(raw)), "{") {
		t.Fatalf("503 body = %q, want 纯文本而非 JSON 信封", raw)
	}
}
