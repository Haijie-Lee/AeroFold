//go:build integration

// checkup 伪会话中继计量闭合集成测试（PC-02 C9B；真 PG + 真 Redis，复用 sessFixture
// 栈 + checkup_relayoffer_integration_test 的 checkupRelayOfferPost/relayTestKey 单源）。
// 断言面五腿 = ①伪会话入账（events 出 (伪会话 id,'checkup') 行 + 月账归 requester）/
// ②权威幂等槽零占（(真实会话,'relay') 槽零触碰——权威计量无损锚）/③非 checkup 原
// 路径零变 /④会话状态门槛 404（C9 审查 Minor ⑤折入腿）/⑤sid_map 伪行命中。
package httpapi

import (
	"context"
	"encoding/json"
	"net/http"
	"testing"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/relayoffer"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayquota"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayticket"
)

// checkupMeterReportToken 集成测试报告 token（internal relay-usage 路由挂载门——
// env 须先于 fixture 构造设置，TestInternalRelayUsageEndToEnd 判例同款）。
const checkupMeterReportToken = "it-checkup-meter-report-token"

// checkupMeterMonthLayout 月账窗口键格式（'2006-01'；relayquota.monthLayout 包内
// 未导出，测试域字面同源——C9B 首跑核实的配额口径：checkup 字节入 requester 月账
// 同配额池，事件入账制）。
const checkupMeterMonthLayout = "2006-01"

// newCheckupMeterFixture 计量闭合用例装配原点：报告 token 门 + 配额（1000 字节，
// 不种子=放行）+ relayoffer minter 三注入。env 设置先于构造（路由装配期读 env）。
func newCheckupMeterFixture(t *testing.T) *sessFixture {
	t.Setenv("AEROFOLD_RELAY_REPORT_TOKEN", checkupMeterReportToken)
	return newSessFixtureQuotaRelay(t, 1000, newRelayTestService())
}

// checkupMintPseudoSID 铸伪会话票对并取伪 sid（host 票 Verify 环回——sid 为
// minter HMAC 派生值，响应体无独立字段）。
func checkupMintPseudoSID(t *testing.T, fx *sessFixture, token, sessionID string) string {
	t.Helper()
	code, raw := checkupRelayOfferPost(t, fx, token, sessionID)
	if code != http.StatusOK {
		t.Fatalf("checkup relay-offer = %d (%s), want 200", code, raw)
	}
	var pair struct {
		HostTicket string `json:"host_ticket"`
	}
	if err := json.Unmarshal(raw, &pair); err != nil {
		t.Fatalf("payload: %v (%s)", err, raw)
	}
	c, err := relayticket.Verify(relayTestKey, pair.HostTicket)
	if err != nil {
		t.Fatalf("host 票 Verify: %v", err)
	}
	return c.SID
}

// checkupResolvePseudoID sid_map 伪行反查伪会话 id（C9B 后 mint 恒落伪行——查无
// 即实现缺席，Fatal 信息即 RED 摘录位）。
func checkupResolvePseudoID(t *testing.T, fx *sessFixture, pseudoSID string) string {
	t.Helper()
	pseudoID, err := fx.pool.LookupSIDMap(context.Background(), pseudoSID)
	if err != nil {
		t.Fatalf("LookupSIDMap(伪 sid %q) 查无伪行（mint 未落 sid_map——C9B 插行缺席）: %v", pseudoSID, err)
	}
	return pseudoID
}

// checkupMeterCleanup 计量闭合四表清理：checkup_relay_offers（0007 无 FK 不随会话
// 级联）+ sid_map 伪行（按伪 sid 精确删——真实会话 (真实 sid,真实 id) 行不动）+
// events（伪+真两 id 并清，权威锚腿会造 (真实会话,'relay') 行）+ requester 月账。
// context.Background() 同 usageCleanupRelayLedger 判例（Cleanup 期 t.Context 已取消）。
func checkupMeterCleanup(t *testing.T, fx *sessFixture, requesterDeviceID, realSessionID, pseudoID, pseudoSID string) {
	t.Helper()
	ctx := context.Background()
	t.Cleanup(func() {
		if _, err := fx.pool.Exec(ctx, `DELETE FROM checkup_relay_offers WHERE parent_session_id = $1 OR id = $2`, realSessionID, pseudoID); err != nil {
			t.Errorf("cleanup checkup_relay_offers: %v", err)
		}
		if _, err := fx.pool.Exec(ctx, `DELETE FROM relay_sid_map WHERE sid = $1 OR session_id = $2`, pseudoSID, pseudoID); err != nil {
			t.Errorf("cleanup relay_sid_map 伪行: %v", err)
		}
		if _, err := fx.pool.Exec(ctx, `DELETE FROM relay_usage_events WHERE session_id IN ($1, $2)`, pseudoID, realSessionID); err != nil {
			t.Errorf("cleanup relay_usage_events: %v", err)
		}
		if _, err := fx.pool.Exec(ctx, `DELETE FROM device_relay_usage WHERE device_id = $1`, requesterDeviceID); err != nil {
			t.Errorf("cleanup device_relay_usage: %v", err)
		}
	})
}

// checkupLedgerBytes 读设备当月账面（ErrNoRows = 无账行即 0——Remaining 同口径）。
func checkupLedgerBytes(t *testing.T, fx *sessFixture, deviceID string) int64 {
	t.Helper()
	var used int64
	err := fx.pool.QueryRow(context.Background(),
		`SELECT bytes_used FROM device_relay_usage WHERE device_id = $1 AND month = $2`,
		deviceID, time.Now().UTC().Format(checkupMeterMonthLayout)).Scan(&used)
	if err != nil {
		if err == pgx.ErrNoRows {
			return 0
		}
		t.Fatalf("read ledger: %v", err)
	}
	return used
}

// TestCheckupPseudoSessionUsageAccounted 腿①伪会话入账：mint → internal relay-usage
// POST（伪 sid）→ 200 recorded:true；events 出 (伪会话 id,'checkup',bytes) 行；月账
// 归 requester（铸币请求方 sender）；重放 recorded:false 且账不增（(伪会话,'checkup')
// 幂等槽独立于真实 (真实会话,'relay') 槽——kind 维度单列可分，FR-9.11）。
func TestCheckupPseudoSessionUsageAccounted(t *testing.T) {
	fx := newCheckupMeterFixture(t)
	sender := fx.register("cm-acc-sender")
	receiver := fx.register("cm-acc-receiver")
	sid := fx.relayPairAccepted(sender, receiver)

	pseudoSID := checkupMintPseudoSID(t, fx, sender.token, sid)
	pseudoID := checkupResolvePseudoID(t, fx, pseudoSID)
	checkupMeterCleanup(t, fx, sender.id, sid, pseudoID, pseudoSID)

	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/internal/relay-usage", checkupMeterReportToken,
		map[string]any{"sid": pseudoSID, "bytes_total": 700})
	if code != http.StatusOK {
		t.Fatalf("internal relay-usage(伪 sid) = %d (%s), want 200（伪会话第一跳不再 404）", code, raw)
	}
	var rep struct {
		Recorded bool `json:"recorded"`
	}
	if err := json.Unmarshal(raw, &rep); err != nil {
		t.Fatalf("post body: %v (%s)", err, raw)
	}
	if !rep.Recorded {
		t.Fatalf("recorded = false, want true（checkup 首笔入账）")
	}
	// events 出 (伪会话 id,'checkup') 行（kind 单列=看板可分）
	var eventBytes int64
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT bytes FROM relay_usage_events WHERE session_id = $1 AND reporter = 'checkup'`,
		pseudoID).Scan(&eventBytes); err != nil {
		t.Fatalf("events(伪会话 id,'checkup') 查无行: %v", err)
	}
	if eventBytes != 700 {
		t.Fatalf("event bytes = %d, want 700", eventBytes)
	}
	// 月账归 requester（sender），非当事双方外的第三账面
	if used := checkupLedgerBytes(t, fx, sender.id); used != 700 {
		t.Fatalf("requester 月账 = %d, want 700（checkup 字节入 requester 配额池）", used)
	}
	// 同伪 sid 重放：幂等吸收 recorded:false 账不增
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/internal/relay-usage", checkupMeterReportToken,
		map[string]any{"sid": pseudoSID, "bytes_total": 700})
	if code != http.StatusOK {
		t.Fatalf("replay = %d (%s), want 200", code, raw)
	}
	if err := json.Unmarshal(raw, &rep); err != nil {
		t.Fatalf("replay body: %v (%s)", err, raw)
	}
	if rep.Recorded {
		t.Fatalf("replay recorded = true, want false（(伪会话,'checkup') 幂等槽吸收重放）")
	}
	if used := checkupLedgerBytes(t, fx, sender.id); used != 700 {
		t.Fatalf("replay 后月账 = %d, want 700（重放不增账）", used)
	}
}

// TestCheckupPseudoSessionAuthoritativeSlotUntouched 腿②权威幂等槽零占（权威计量
// 无损锚）：checkup 入账后 (真实会话,'relay') 槽零触碰——sid_map 伪行永不指真实
// session_id（禁令结构锚）+ 事件表无 (真实会话,'relay') 行 + 真实会话随后权威上报
// 恰成功（槽位未被占），两账面同池并算。
func TestCheckupPseudoSessionAuthoritativeSlotUntouched(t *testing.T) {
	fx := newCheckupMeterFixture(t)
	sender := fx.register("cm-slot-sender")
	receiver := fx.register("cm-slot-receiver")
	sid := fx.relayPairAccepted(sender, receiver)

	pseudoSID := checkupMintPseudoSID(t, fx, sender.token, sid)
	pseudoID := checkupResolvePseudoID(t, fx, pseudoSID)
	checkupMeterCleanup(t, fx, sender.id, sid, pseudoID, pseudoSID)

	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/internal/relay-usage", checkupMeterReportToken,
		map[string]any{"sid": pseudoSID, "bytes_total": 700})
	if code != http.StatusOK {
		t.Fatalf("internal relay-usage(伪 sid) = %d (%s), want 200", code, raw)
	}
	// 禁令结构锚：伪行 session_id 列 = 伪会话 id，恒异于真实会话 id
	mapped := checkupResolvePseudoID(t, fx, pseudoSID)
	if mapped == sid {
		t.Fatalf("sid_map 伪行指真实 session_id %q——占 (真实会话,'relay') 幂等槽毁权威计量（禁令）", sid)
	}
	if mapped != pseudoID {
		t.Fatalf("sid_map 伪行 session_id = %q, want 伪会话 id %q", mapped, pseudoID)
	}
	// 事件表无 (真实会话,'relay') 行——权威槽零占
	var slotBytes int64
	err := fx.pool.QueryRow(context.Background(),
		`SELECT bytes FROM relay_usage_events WHERE session_id = $1 AND reporter = 'relay'`, sid).Scan(&slotBytes)
	if err == nil {
		t.Fatalf("(真实会话,'relay') 幂等槽被占 bytes=%d——权威计量遭污染", slotBytes)
	}
	if err != pgx.ErrNoRows {
		t.Fatalf("read authoritative slot: %v", err)
	}
	// 权威计量无损锚：真实会话随后权威上报恰成功（槽位空），入独立槽
	q := relayquota.NewService(fx.pool, 1000)
	recorded, err := q.RecordAuthoritative(context.Background(), sender.id, sid, 500, time.Now().UTC())
	if err != nil || !recorded {
		t.Fatalf("RecordAuthoritative = (%v, %v), want (true, nil)——权威槽被占即此处 false", recorded, err)
	}
	// 同池并算：checkup 700 + 权威 (500 − host 自报 0) = 1200
	if used := checkupLedgerBytes(t, fx, sender.id); used != 1200 {
		t.Fatalf("月账 = %d, want 1200（checkup 700 + 权威 500 同配额池）", used)
	}
}

// TestCheckupMintRealSessionUsagePathUnchanged 腿③非 checkup 原路径零变：真实会话
// sid（GET relay-offer 确定性派生）走 internal relay-usage 仍 200 recorded:true、
// 事件 (真实会话,'relay')、月账归 GetParties sender——C9B 解析链对未命中新表的 sid
// 零改写；未知 sid 恒 404。
func TestCheckupMintRealSessionUsagePathUnchanged(t *testing.T) {
	fx := newCheckupMeterFixture(t)
	sender := fx.register("cm-real-sender")
	receiver := fx.register("cm-real-receiver")
	sid := fx.relayPairAccepted(sender, receiver)
	checkupMeterCleanup(t, fx, sender.id, sid, "", "")

	// GET relay-offer 兜底点落真实 sid_map 行（既有 SEC-S5 面——原路径第一跳素材）
	code, raw := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/relay-offer", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("GET relay-offer = %d (%s)", code, raw)
	}
	var p relayoffer.OfferPayload
	if err := json.Unmarshal(raw, &p); err != nil {
		t.Fatalf("GET payload: %v (%s)", err, raw)
	}

	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/internal/relay-usage", checkupMeterReportToken,
		map[string]any{"sid": p.SID, "bytes_total": 500})
	if code != http.StatusOK {
		t.Fatalf("internal relay-usage(真实 sid) = %d (%s), want 200（原路径零变）", code, raw)
	}
	var rep struct {
		Recorded bool `json:"recorded"`
	}
	if err := json.Unmarshal(raw, &rep); err != nil {
		t.Fatalf("post body: %v (%s)", err, raw)
	}
	if !rep.Recorded {
		t.Fatalf("recorded = false, want true（原路径 RecordAuthoritative）")
	}
	// 事件 (真实会话,'relay') + 月账归 sender（GetParties 原路）
	var eventBytes int64
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT bytes FROM relay_usage_events WHERE session_id = $1 AND reporter = 'relay'`, sid).Scan(&eventBytes); err != nil {
		t.Fatalf("events(真实会话,'relay') 查无行（原路径被改写）: %v", err)
	}
	if eventBytes != 500 {
		t.Fatalf("event bytes = %d, want 500", eventBytes)
	}
	if used := checkupLedgerBytes(t, fx, sender.id); used != 500 {
		t.Fatalf("sender 月账 = %d, want 500（GetParties 归账零变）", used)
	}
	// 未知 sid 恒 404（解析链第一跳零变）
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/internal/relay-usage", checkupMeterReportToken,
		map[string]any{"sid": "it-unknown-relay-sid", "bytes_total": 1})
	if code != http.StatusNotFound {
		t.Fatalf("未知 sid = %d (%s), want 404", code, raw)
	}
}

// TestCheckupRelayOfferStateGate404 腿④会话状态门槛（C9 审查 Minor ⑤折入）：
// candidates 门四态判例同 idiom——pending 与终态（rejected）会话 mint 均 404
// SESSION_NOT_FOUND（与查无/非当事方同形，不泄露状态面）；accepted 起四态放行由
// 腿①③的 200 链反证。
func TestCheckupRelayOfferStateGate404(t *testing.T) {
	fx := newCheckupMeterFixture(t)
	sender := fx.register("cm-gate-sender")
	receiver := fx.register("cm-gate-receiver")

	// pending 腿：pairPending 未 accept
	plain, _ := fx.sessCreateKey(receiver)
	fx.sessConnect(receiver)
	pendingID := fx.sessPairPending(sender, plain)
	for _, tc := range []struct {
		name   string
		sessID string
	}{{"pending 会话", pendingID}} {
		code, raw := checkupRelayOfferPost(t, fx, sender.token, tc.sessID)
		if code != http.StatusNotFound {
			t.Fatalf("%s mint = %d (%s), want 404（状态门槛缺席）", tc.name, code, raw)
		}
		if m := sessDecode(t, raw); m["error"] != "SESSION_NOT_FOUND" {
			t.Fatalf("%s error = %v, want SESSION_NOT_FOUND（404 同形）", tc.name, m["error"])
		}
	}

	// 终态腿：pending → receiver reject → rejected（五终态之一）
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+pendingID+"/reject", receiver.token,
		map[string]any{"reason": "checkup gate test"})
	if code != http.StatusOK {
		t.Fatalf("reject = %d (%s)", code, raw)
	}
	code, raw = checkupRelayOfferPost(t, fx, sender.token, pendingID)
	if code != http.StatusNotFound {
		t.Fatalf("终态会话 mint = %d (%s), want 404", code, raw)
	}
	if m := sessDecode(t, raw); m["error"] != "SESSION_NOT_FOUND" {
		t.Fatalf("终态 error = %v, want SESSION_NOT_FOUND（404 同形）", m["error"])
	}
}

// TestCheckupRelayOfferSIDMapPseudoRow 腿⑤sid_map 伪行命中：mint 落双行——
// relay_sid_map (伪 sid → 伪会话 id)（m2relay 上报第一跳素材）+ checkup_relay_offers
// (id=伪会话 id, parent=真实会话, requester=铸币方, expires_at=票窗上界未过)。
func TestCheckupRelayOfferSIDMapPseudoRow(t *testing.T) {
	fx := newCheckupMeterFixture(t)
	sender := fx.register("cm-sidmap-sender")
	receiver := fx.register("cm-sidmap-receiver")
	sid := fx.relayPairAccepted(sender, receiver)

	pseudoSID := checkupMintPseudoSID(t, fx, sender.token, sid)
	pseudoID := checkupResolvePseudoID(t, fx, pseudoSID)
	checkupMeterCleanup(t, fx, sender.id, sid, pseudoID, pseudoSID)

	if pseudoID == sid {
		t.Fatalf("sid_map 伪行指真实 session_id %q——禁令", sid)
	}
	var requesterID, parentID string
	var expiresAt time.Time
	err := fx.pool.QueryRow(context.Background(),
		`SELECT requester_device_id, parent_session_id, expires_at FROM checkup_relay_offers WHERE id = $1`,
		pseudoID).Scan(&requesterID, &parentID, &expiresAt)
	if err != nil {
		t.Fatalf("checkup_relay_offers(伪会话 id) 查无行: %v", err)
	}
	if requesterID != sender.id {
		t.Fatalf("requester_device_id = %q, want 铸币方 %q（月账归属面）", requesterID, sender.id)
	}
	if parentID != sid {
		t.Fatalf("parent_session_id = %q, want 骑行真实会话 %q", parentID, sid)
	}
	if !expiresAt.After(time.Now()) {
		t.Fatalf("expires_at = %v 已过——票窗上界（120s）未正确落行", expiresAt)
	}
}
