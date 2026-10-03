//go:build integration

// checkup/relay-offer 体检伪会话票对面集成测试（PC-02 C9；真 PG + 真 Redis，复用
// sessFixture 栈与 relayoffer 集成判例——newRelayTestService/relayPairAccepted/
// quotaGateSeed/quotaRejectionCount 单源复用）。断言面 = 非 party 不泄露（404 同
// GET relay-offer partyOr404 判例——plan 文「403」与仓库判例冲突，brief「以仓库为
// 准+记 concern」落 404）+ 每设备限流 429 + 伪会话票对往返可解析（双票 Verify/
// sid 恒异于真实会话/exp≤120s/jti 独立/伪会话 id 逐次刷新）+ 旧 GET relay-offer
// 零回归锚 + 配额门槛接线（双方任一超额即拒）。
package httpapi

import (
	"encoding/json"
	"net/http"
	"reflect"
	"strings"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayoffer"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayticket"
)

// checkupRelayOfferPost 带 Bearer 的 POST /api/v1/checkup/relay-offer 捷径（body
// = {session_id}；响应断言按原始字节双口径——字段数与结构体解码并查）。
func checkupRelayOfferPost(t *testing.T, fx *sessFixture, token, sessionID string) (int, []byte) {
	t.Helper()
	return fx.sessAuthed(http.MethodPost, "/api/v1/checkup/relay-offer", token,
		map[string]any{"session_id": sessionID})
}

// TestCheckupRelayOfferNonPartyDenied ①非 party 拒绝面：非当事方与未知会话同归
// 404 SESSION_NOT_FOUND（partyOr404 复用——不泄露存在性，GET relay-offer 判例）；
// 空 session_id → 400 VALIDATION_FAILED details.fields=["session_id"]。
func TestCheckupRelayOfferNonPartyDenied(t *testing.T) {
	fx := newSessFixtureRelay(t, newRelayTestService())
	sender := fx.register("co-denied-sender")
	receiver := fx.register("co-denied-receiver")
	stranger := fx.register("co-denied-stranger")
	sid := fx.relayPairAccepted(sender, receiver)

	for _, tc := range []struct {
		name string
		tok  string
		sid  string
		want int
		code string
	}{{"非当事方", stranger.token, sid, http.StatusNotFound, "SESSION_NOT_FOUND"},
		{"未知会话", sender.token, "sess_missing0000000000", http.StatusNotFound, "SESSION_NOT_FOUND"},
		{"空 session_id", sender.token, "", http.StatusBadRequest, "VALIDATION_FAILED"}} {
		code, raw := checkupRelayOfferPost(t, fx, tc.tok, tc.sid)
		if code != tc.want {
			t.Fatalf("%s = %d (%s), want %d", tc.name, code, raw, tc.want)
		}
		m := sessDecode(t, raw)
		if m["error"] != tc.code {
			t.Fatalf("%s error = %v, want %s", tc.name, m["error"], tc.code)
		}
		if tc.code == "VALIDATION_FAILED" {
			details, _ := m["details"].(map[string]any)
			fields, _ := details["fields"].([]any)
			if len(fields) != 1 || fields[0] != "session_id" {
				t.Fatalf("details.fields = %v, want [session_id]", details["fields"])
			}
		}
	}
}

// TestCheckupRelayOfferPerDeviceRateLimit429 ②每设备限流：sender 维桶 10/60s
// （ReceiverLimit 窗口计数）——前 10 次 200，第 11 次 429 RATE_LIMITED 携带
// retry_after_seconds；限流按设备桶隔离（receiver 桶未耗尽同会话仍可取）。
// 请求方选 sender：pair/accept 链只给 receiver 记 KindReceiver 成功留痕（pair.go
// recordSuccess），sender 桶起点为 0 不受建链污染。
func TestCheckupRelayOfferPerDeviceRateLimit429(t *testing.T) {
	fx := newSessFixtureRelay(t, newRelayTestService())
	sender := fx.register("co-429-sender")
	receiver := fx.register("co-429-receiver")
	sid := fx.relayPairAccepted(sender, receiver)

	for i := 0; i < ratelimit.ReceiverLimit; i++ {
		code, raw := checkupRelayOfferPost(t, fx, sender.token, sid)
		if code != http.StatusOK {
			t.Fatalf("#%d = %d (%s), want 200", i+1, code, raw)
		}
	}
	code, raw := checkupRelayOfferPost(t, fx, sender.token, sid)
	if code != http.StatusTooManyRequests {
		t.Fatalf("#%d = %d (%s), want 429（每设备限流）", ratelimit.ReceiverLimit+1, code, raw)
	}
	m := sessDecode(t, raw)
	if m["error"] != "RATE_LIMITED" {
		t.Fatalf("error = %v, want RATE_LIMITED", m["error"])
	}
	details, _ := m["details"].(map[string]any)
	if _, ok := details["retry_after_seconds"]; !ok {
		t.Fatalf("details 缺 retry_after_seconds: %v", m)
	}
	// 设备桶隔离：receiver 侧（/pair 建链仅记 1 次）未贴线仍放行
	if code := func() int {
		c, _ := checkupRelayOfferPost(t, fx, receiver.token, sid)
		return c
	}(); code != http.StatusOK {
		t.Fatalf("receiver 同窗请求 = %d, want 200（限流按设备桶隔离非会话封禁）", code)
	}
}

// TestCheckupRelayOfferPseudoPairRoundTrip ③正常往返：200 恰三字段
// {relay_urls,host_ticket,guest_ticket}；双票 Verify 环回（role host/guest、同
// sid、jti 独立、max_attach=16、v）；伪 sid 恒异于真实会话 sid（禁从真实会话
// UUID 铸双票的不变量）；exp-iat ∈ (0,120s]；relay_urls 与 GET relay-offer 同源
// 同值；逐次请求伪 sid 刷新（新伪会话 id，非确定性重铸）。
func TestCheckupRelayOfferPseudoPairRoundTrip(t *testing.T) {
	fx := newSessFixtureRelay(t, newRelayTestService())
	sender := fx.register("co-rt-sender")
	receiver := fx.register("co-rt-receiver")
	sid := fx.relayPairAccepted(sender, receiver)

	// 真实会话 sid 基准（GET 面确定性派生单票）
	code, rawGet := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/relay-offer", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("GET relay-offer = %d (%s)", code, rawGet)
	}
	var realGet relayoffer.OfferPayload
	if err := json.Unmarshal(rawGet, &realGet); err != nil {
		t.Fatalf("GET payload: %v", err)
	}

	code, raw := checkupRelayOfferPost(t, fx, sender.token, sid)
	if code != http.StatusOK {
		t.Fatalf("checkup relay-offer = %d (%s), want 200", code, raw)
	}
	m := sessDecode(t, raw)
	if len(m) != 3 {
		t.Fatalf("字段数 = %d (%v), want 3（{relay_urls,host_ticket,guest_ticket} 逐字）", len(m), m)
	}
	var resp struct {
		RelayURLs   []string `json:"relay_urls"`
		HostTicket  string   `json:"host_ticket"`
		GuestTicket string   `json:"guest_ticket"`
	}
	if err := json.Unmarshal(raw, &resp); err != nil {
		t.Fatalf("payload: %v (%s)", err, raw)
	}
	// relay_urls 同 GET 面源（同一 Service.URLs）
	if !reflect.DeepEqual(resp.RelayURLs, realGet.RelayURLs) {
		t.Fatalf("relay_urls = %v, want 与 GET 面同值 %v", resp.RelayURLs, realGet.RelayURLs)
	}
	// 双票 Verify 环回（票对双露合法——伪会话）
	ch, err := relayticket.Verify(relayTestKey, resp.HostTicket)
	if err != nil {
		t.Fatalf("host 票 Verify: %v", err)
	}
	cg, err := relayticket.Verify(relayTestKey, resp.GuestTicket)
	if err != nil {
		t.Fatalf("guest 票 Verify: %v", err)
	}
	if ch.Role != relayticket.RoleHost || cg.Role != relayticket.RoleGuest {
		t.Fatalf("roles = (%q, %q), want (host, guest)", ch.Role, cg.Role)
	}
	if ch.SID != cg.SID {
		t.Fatalf("双票 sid 漂移：%q vs %q（票对共享同 sid）", ch.SID, cg.SID)
	}
	if ch.SID == realGet.SID {
		t.Fatal("伪会话 sid 与真实会话 sid 同值——禁从真实会话 UUID 直铸双票的不变量失效")
	}
	if ch.MaxAttach != 16 || ch.V != relayticket.Version {
		t.Fatalf("host claims = (max_attach %d, v %d), want (16, %d)", ch.MaxAttach, ch.V, relayticket.Version)
	}
	if ch.ID == cg.ID {
		t.Fatalf("双票 jti 同值 %q, want 独立", ch.ID)
	}
	win := ch.ExpiresAt.Time.Sub(ch.IssuedAt.Time)
	if win <= 0 || win > 120*time.Second {
		t.Fatalf("exp 窗 = %v, want (0,120s]（体检短窗上界）", win)
	}
	// 逐次新伪会话：新请求派生新 sid（非 GET 面的确定性重铸形态）
	_, raw2 := checkupRelayOfferPost(t, fx, sender.token, sid)
	var resp2 struct {
		HostTicket string `json:"host_ticket"`
	}
	if err := json.Unmarshal(raw2, &resp2); err != nil {
		t.Fatalf("payload#2: %v (%s)", err, raw2)
	}
	c2, err := relayticket.Verify(relayTestKey, resp2.HostTicket)
	if err != nil {
		t.Fatalf("Verify#2: %v", err)
	}
	if c2.SID == ch.SID {
		t.Fatalf("两次请求伪 sid 同值 %q, want 逐次刷新（新伪会话 id）", ch.SID)
	}
}

// TestCheckupRelayOfferGetUnchangedAnchor ④旧 GET relay-offer 零回归锚：体检取
// 票后 GET 面行为零变——仍 C.12 八字段单票角色裁剪，响应不含体检伪会话票字面
// （票对面不外露不变量在 GET 侧保持）。
func TestCheckupRelayOfferGetUnchangedAnchor(t *testing.T) {
	fx := newSessFixtureRelay(t, newRelayTestService())
	sender := fx.register("co-anchor-sender")
	receiver := fx.register("co-anchor-receiver")
	sid := fx.relayPairAccepted(sender, receiver)

	code, rawPair := checkupRelayOfferPost(t, fx, sender.token, sid)
	if code != http.StatusOK {
		t.Fatalf("checkup relay-offer = %d (%s), want 200", code, rawPair)
	}
	code, rawGet := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/relay-offer", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("GET relay-offer = %d (%s), want 200（回归锚）", code, rawGet)
	}
	m := sessDecode(t, rawGet)
	if len(m) != 8 {
		t.Fatalf("GET 字段数 = %d, want 8（C.12 八字段零变）", len(m))
	}
	var p relayoffer.OfferPayload
	if err := json.Unmarshal(rawGet, &p); err != nil {
		t.Fatalf("GET payload: %v", err)
	}
	if p.SessionID != sid || p.Role != relayticket.RoleGuest {
		t.Fatalf("GET 载荷核心 = (session %q, role %q), want (%s, guest)", p.SessionID, p.Role, sid)
	}
	var pair struct {
		HostTicket  string `json:"host_ticket"`
		GuestTicket string `json:"guest_ticket"`
	}
	if err := json.Unmarshal(rawPair, &pair); err != nil {
		t.Fatalf("pair payload: %v", err)
	}
	if strings.Contains(string(rawGet), pair.HostTicket) || strings.Contains(string(rawGet), pair.GuestTicket) {
		t.Fatal("GET 响应含体检伪会话票字面——票对面不外露不变量在 GET 侧破坏")
	}
}

// TestCheckupRelayOfferQuotaGate429 ⑤配额门槛接线：guest 侧超额账面在场 →
// POST 429 QUOTA_EXCEEDED details.left（双方任一超额即拒，GET 面同语义）+
// quota 计数恰 +1。
func TestCheckupRelayOfferQuotaGate429(t *testing.T) {
	fx := newSessFixtureQuotaRelay(t, qgQuotaBytes, newRelayTestService())
	sender := fx.register("co-quota-sender")
	receiver := fx.register("co-quota-receiver")
	sid := fx.relayPairAccepted(sender, receiver)
	quotaGateSeed(t, fx, receiver.id, 1500) // quota=1000 → left=-500

	before := quotaRejectionCount(t, "quota")
	code, raw := checkupRelayOfferPost(t, fx, sender.token, sid)
	if code != http.StatusTooManyRequests {
		t.Fatalf("checkup relay-offer = %d (%s), want 429（超额门槛拒）", code, raw)
	}
	m := sessDecode(t, raw)
	if m["error"] != "QUOTA_EXCEEDED" {
		t.Fatalf("error = %v, want QUOTA_EXCEEDED", m["error"])
	}
	details, _ := m["details"].(map[string]any)
	if left, _ := details["left"].(float64); left != -500 {
		t.Fatalf("details.left = %v, want -500（quota=1000 used=1500）", details["left"])
	}
	if got := quotaRejectionCount(t, "quota") - before; got != 1 {
		t.Fatalf("quota rejection delta = %v, want 1", got)
	}
}
