//go:build integration

// quota_e2e_report_then_gate 端到端全链集成测试（U-M2-06 T5 litmus-C4 根钉）：
// 上报路径（POST relay-usage）→ 门槛路径（GET relay-offer 429）→ 查询路径（GET
// relay-usage used/left 反映）真库一次贯通。账面增量全经 REST 上报产生——禁
// quotaGateSeed 直插账面（T2 门槛单环覆盖≠全链，C4 防「复用 T1/T2 已覆盖=零操作
// 过闸」读法）。
package httpapi

import (
	"encoding/json"
	"net/http"
	"testing"

	"github.com/Haijie-Lee/AeroFold/server/internal/relayoffer"
)

// TestQuotaE2EReportThenGate 全链：同设备两会话各 POST 上报 600（quota=1000），
// 月账键=device_id×month——配额语义设备级非会话级，跨会话累计是真实超额形态；
// 两会话幂等键 (session_id,reporter) 互不吸收，各记一笔。第二笔后账面 1200 越额，
// relay-offer 转 429、relay-usage used/left 如实反映。断言锚：越额前 offer 200
// （门槛只对超额反应，非恒拒）→ 越额后 429 details.left=-200 → GET used=1200/
// left=-200 → receiver 账面隔离（used=0）。
func TestQuotaE2EReportThenGate(t *testing.T) {
	fx := newSessFixtureQuotaRelay(t, 1000, newRelayTestService())
	sender := fx.register("e2e-quota-sender")
	receiver1 := fx.register("e2e-quota-r1")
	receiver2 := fx.register("e2e-quota-r2")
	sid1 := fx.relayPairAccepted(sender, receiver1)
	usageCleanupRelayLedger(t, fx, sender.id, sid1)
	sid2 := fx.relayPairAccepted(sender, receiver2)
	usageCleanupRelayLedger(t, fx, sender.id, sid2)

	// 第一笔 600 → left=400 未越额
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid1+"/relay-usage", sender.token,
		map[string]any{"reporter": "host", "bytes": 600})
	if code != http.StatusOK {
		t.Fatalf("report#1 = %d (%s), want 200", code, raw)
	}
	var rep1 struct {
		Recorded bool  `json:"recorded"`
		Left     int64 `json:"left"`
	}
	if err := json.Unmarshal(raw, &rep1); err != nil {
		t.Fatalf("report#1 body: %v (%s)", err, raw)
	}
	if !rep1.Recorded || rep1.Left != 400 {
		t.Fatalf("report#1 = %+v, want recorded=true left=400（quota=1000 used=600）", rep1)
	}
	// 越额前 offer 200（门槛不误伤未超额会话——半链假阳性的反证锚）
	code, raw = fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid1+"/relay-offer", sender.token, nil)
	if code != http.StatusOK {
		t.Fatalf("relay-offer before over-quota = %d (%s), want 200", code, raw)
	}
	var p1 relayoffer.OfferPayload
	if err := json.Unmarshal(raw, &p1); err != nil {
		t.Fatalf("offer#1 payload: %v (%s)", err, raw)
	}
	if p1.SessionID != sid1 {
		t.Fatalf("offer#1 session_id = %q, want %q", p1.SessionID, sid1)
	}

	// 第二笔（sid2，同设备不同会话）600 → 账面 1200 越额 left=-200
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid2+"/relay-usage", sender.token,
		map[string]any{"reporter": "host", "bytes": 600})
	if code != http.StatusOK {
		t.Fatalf("report#2 = %d (%s), want 200", code, raw)
	}
	var rep2 struct {
		Recorded bool  `json:"recorded"`
		Left     int64 `json:"left"`
	}
	if err := json.Unmarshal(raw, &rep2); err != nil {
		t.Fatalf("report#2 body: %v (%s)", err, raw)
	}
	if !rep2.Recorded || rep2.Left != -200 {
		t.Fatalf("report#2 = %+v, want recorded=true left=-200（跨会话累计 1200>1000）", rep2)
	}

	// 门槛：越额后 GET relay-offer 429 QUOTA_EXCEEDED details.left=-200
	code, raw = fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid2+"/relay-offer", sender.token, nil)
	if code != http.StatusTooManyRequests {
		t.Fatalf("relay-offer after over-quota = %d (%s), want 429", code, raw)
	}
	m := sessDecode(t, raw)
	if m["error"] != "QUOTA_EXCEEDED" {
		t.Fatalf("error = %v, want QUOTA_EXCEEDED", m["error"])
	}
	details, _ := m["details"].(map[string]any)
	if left, _ := details["left"].(float64); details == nil || left != -200 {
		t.Fatalf("details.left = %v, want -200（quota=1000 used=1200）", details)
	}

	// 查询：sender 侧 used/left 反映累计账面（字段直出四键）
	code, raw = fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid2+"/relay-usage", sender.token, nil)
	if code != http.StatusOK {
		t.Fatalf("usage get (sender) = %d (%s), want 200", code, raw)
	}
	var q1 struct {
		QuotaBytes int64 `json:"quota_bytes"`
		Used       int64 `json:"used"`
		Left       int64 `json:"left"`
		Unlimited  bool  `json:"unlimited"`
	}
	if err := json.Unmarshal(raw, &q1); err != nil {
		t.Fatalf("usage get body: %v (%s)", err, raw)
	}
	if q1.QuotaBytes != 1000 || q1.Used != 1200 || q1.Left != -200 || q1.Unlimited {
		t.Fatalf("usage get = %+v, want quota_bytes=1000 used=1200 left=-200 unlimited=false", q1)
	}
	// receiver 账面设备隔离：host 上报不溢出 guest 账（used=0 → left=1000）
	code, raw = fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid2+"/relay-usage", receiver2.token, nil)
	if code != http.StatusOK {
		t.Fatalf("usage get (receiver) = %d (%s), want 200", code, raw)
	}
	var q2 struct {
		Used int64 `json:"used"`
		Left int64 `json:"left"`
	}
	if err := json.Unmarshal(raw, &q2); err != nil {
		t.Fatalf("usage get (receiver) body: %v (%s)", err, raw)
	}
	if q2.Used != 0 || q2.Left != 1000 {
		t.Fatalf("receiver usage = %+v, want used=0 left=1000（设备账隔离）", q2)
	}
}
