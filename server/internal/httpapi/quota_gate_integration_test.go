//go:build integration

// quota_gate mint 门槛集成测试（U-M2-06 T2 具名五件；真 PG + 真 Redis，复用
// sessFixture 栈——配额+offer 双注入变体 newSessFixtureQuotaRelay 落本文件，
// litmus-C2：禁改 newSessFixtureRelay 既有签名故走 newSessFixtureStack 直传；
// fail-open 经 newSessFixtureStackQuota 工厂换装已关闭独立池 Service，fresh-F7
// 禁 DROP TABLE——真库共享面）。断言面 = 429 信封 details 含 left + 双方任一超额
// 即拒（会话是共享成本）+ fail-open 放行留痕计数 + 默认关恒通 + 既有状态校验序
// 不被门槛破坏。账面种子直插 device_relay_usage（门槛判定只读月账，直插免造幂等
// 事件行；0005 两表无 FK，清理显式注册）。既有 relayoffer_handler_test.go /
// relayoffer_integration_test.go 字节级不动（R3-F7/B2），本文件为唯一落点。
package httpapi

import (
	"context"
	"encoding/json"
	"net/http"
	"os"
	"testing"
	"time"

	"github.com/prometheus/client_golang/prometheus"

	"github.com/Haijie-Lee/AeroFold/server/internal/relayoffer"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayquota"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// qgQuotaBytes 标准门槛用例配额（1000 字节；超额种子 1500 → left=-500，严格
// 超额语义并钉 Evaluate 的「负 left 如实携带」分支）。
const qgQuotaBytes = 1000

// newSessFixtureQuotaRelay 配额+offer 双注入变体（U-M2-06 T2 litmus-C2 新增）：
// 门槛用例需 RelayOffer 在场（relay-offer 路由挂载前置 + Configured 先行 503）
// 且配额可直传——免依赖 env。
func newSessFixtureQuotaRelay(t *testing.T, quotaBytes int64, relay *relayoffer.Service) *sessFixture {
	return newSessFixtureStack(t, relay, quotaBytes)
}

// quotaGateSeed 月账直插种子（门槛判定只读 device_relay_usage 月账——事件表与
// 判定无关，直插免造幂等事件行；ON CONFLICT 覆盖写防同 device 跨用例残留）。
// 月键取 time.Now().UTC() 与 handler 判定钟同源。0005 两表无 FK 不随设备/会话
// 级联（usageCleanupRelayLedger 同口径），清理显式注册防死数据累积。
func quotaGateSeed(t *testing.T, fx *sessFixture, deviceID string, bytesUsed int64) {
	t.Helper()
	ctx := context.Background()
	month := time.Now().UTC().Format("2006-01")
	if _, err := fx.pool.Exec(ctx,
		`INSERT INTO device_relay_usage (device_id, month, bytes_used) VALUES ($1, $2, $3)
		 ON CONFLICT (device_id, month) DO UPDATE SET bytes_used = EXCLUDED.bytes_used`,
		deviceID, month, bytesUsed); err != nil {
		t.Fatalf("seed device_relay_usage: %v", err)
	}
	t.Cleanup(func() {
		if _, err := fx.pool.Exec(ctx, `DELETE FROM device_relay_usage WHERE device_id = $1`, deviceID); err != nil {
			t.Errorf("cleanup device_relay_usage: %v", err)
		}
	})
}

// quotaRejectionCount 读 aerofold_relay_quota_rejections_total{reason} 当前值
// （默认 registry 直取——obs 懒注册未触达时无该 family，计 0）。计数器包级单例
// 跨用例共享，断言一律用前后增量防用例序耦合。
func quotaRejectionCount(t *testing.T, reason string) float64 {
	t.Helper()
	fams, err := prometheus.DefaultGatherer.Gather()
	if err != nil {
		t.Fatalf("gather metrics: %v", err)
	}
	for _, f := range fams {
		if f.GetName() != "aerofold_relay_quota_rejections_total" {
			continue
		}
		for _, m := range f.GetMetric() {
			for _, lbl := range m.GetLabel() {
				if lbl.GetName() == "reason" && lbl.GetValue() == reason {
					return m.GetCounter().GetValue()
				}
			}
		}
	}
	return 0
}

// TestQuotaGateBlocksOverQuotaParty 一方超额 → 当事方 GET relay-offer 429
// QUOTA_EXCEEDED + details 含 left（R2-B4 具名断言源）+ quota 计数 +1。
// host 侧超额种子 1500（quota=1000 → left=-500）；guest 账面空=满额不约束，
// min 收口仍 -500（EvaluatePair 参数序无关）。
func TestQuotaGateBlocksOverQuotaParty(t *testing.T) {
	fx := newSessFixtureQuotaRelay(t, qgQuotaBytes, newRelayTestService())
	sender := fx.register("qg-block-sender")
	receiver := fx.register("qg-block-receiver")
	sid := fx.relayPairAccepted(sender, receiver)
	quotaGateSeed(t, fx, sender.id, 1500)

	quotaBefore := quotaRejectionCount(t, "quota")
	code, raw := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/relay-offer", sender.token, nil)
	if code != http.StatusTooManyRequests {
		t.Fatalf("relay-offer = %d (%s), want 429（超额门槛拒）", code, raw)
	}
	m := sessDecode(t, raw)
	if m["error"] != "QUOTA_EXCEEDED" {
		t.Fatalf("error = %v, want QUOTA_EXCEEDED", m["error"])
	}
	// details 含 left（超额负值如实携带——「余量已穿底」语义）
	details, _ := m["details"].(map[string]any)
	if details == nil {
		t.Fatalf("details 缺席: %v", m)
	}
	if left, _ := details["left"].(float64); left != -500 {
		t.Fatalf("details.left = %v, want -500（quota=1000 used=1500）", details["left"])
	}
	// 门槛拒计数（调用点字面值 "quota"）恰 +1
	if got := quotaRejectionCount(t, "quota") - quotaBefore; got != 1 {
		t.Fatalf("quota rejection delta = %v, want 1", got)
	}
}

// TestQuotaGateRejectsBothWhenOneOver 仅 host 超额 → guest 侧 GET 同样 429
// （语义钉死：双方任一超额即拒，会话是共享成本——min 收口对双方同值）。
func TestQuotaGateRejectsBothWhenOneOver(t *testing.T) {
	fx := newSessFixtureQuotaRelay(t, qgQuotaBytes, newRelayTestService())
	sender := fx.register("qg-both-sender")
	receiver := fx.register("qg-both-receiver")
	sid := fx.relayPairAccepted(sender, receiver)
	quotaGateSeed(t, fx, sender.id, 1500) // 仅 host 超额；guest 账面恒空

	for _, tc := range []struct{ name, token string }{
		{"host 侧 GET", sender.token},
		{"guest 侧 GET", receiver.token},
	} {
		code, raw := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/relay-offer", tc.token, nil)
		if code != http.StatusTooManyRequests {
			t.Fatalf("%s = %d (%s), want 429（双方任一超额即拒）", tc.name, code, raw)
		}
		if got := sessDecode(t, raw)["error"]; got != "QUOTA_EXCEEDED" {
			t.Fatalf("%s error = %v, want QUOTA_EXCEEDED", tc.name, got)
		}
	}
}

// TestQuotaGateFailOpenOnDbError PG 错误注入 → 200 放行 + degraded 计数 +1
// （fail-open 纪律：限额是成本闸非安全闸，R1 处置；注入手段 = quota 工厂换装
// 指向已关闭独立池的 Service——主池照常供 sessions/auth，连接失效态同 T1
// relayquota 包 TestQuotaEvaluateFailOpen，fresh-F7 禁 DROP TABLE）。
func TestQuotaGateFailOpenOnDbError(t *testing.T) {
	fx := newSessFixtureStackQuota(t, newRelayTestService(), func(_ *store.Pool) *relayquota.Service {
		ctx := context.Background()
		dead, err := store.NewPool(ctx, os.Getenv("DATABASE_URL"))
		if err != nil {
			t.Fatalf("NewPool(dead): %v", err)
		}
		dead.Close() // 连接失效态注入点：此后任何 Acquire 恒错（puddle 实证）
		return relayquota.NewService(dead, qgQuotaBytes)
	})
	sender := fx.register("qg-fail-sender")
	receiver := fx.register("qg-fail-receiver")
	sid := fx.relayPairAccepted(sender, receiver)

	degradedBefore := quotaRejectionCount(t, "degraded")
	code, raw := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/relay-offer", sender.token, nil)
	if code != http.StatusOK {
		t.Fatalf("relay-offer = %d (%s), want 200（PG 错误 fail-open 放行）", code, raw)
	}
	var p relayoffer.OfferPayload
	if err := json.Unmarshal(raw, &p); err != nil {
		t.Fatalf("payload: %v (%s)", err, raw)
	}
	if p.SessionID != sid {
		t.Fatalf("payload session_id = %q, want %q（放行且载荷完整）", p.SessionID, sid)
	}
	// degraded 留痕恰 +1（PG 抖动不可演变为无观测误伤——R1）
	if got := quotaRejectionCount(t, "degraded") - degradedBefore; got != 1 {
		t.Fatalf("degraded delta = %v, want 1（fail-open 放行留痕）", got)
	}
}

// TestQuotaGateDefaultOffNeverBlocks quota=0（off 语义）+ 超额账面在场 → 恒 200
// （off 只关判定不关记账，Remaining 内 unlimited 收口——误伤形状设计性消除）。
func TestQuotaGateDefaultOffNeverBlocks(t *testing.T) {
	fx := newSessFixtureQuotaRelay(t, 0, newRelayTestService())
	sender := fx.register("qg-off-sender")
	receiver := fx.register("qg-off-receiver")
	sid := fx.relayPairAccepted(sender, receiver)
	quotaGateSeed(t, fx, sender.id, 1<<40) // 账面任意大——off 语义判定 unlimited 必放行

	code, raw := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/relay-offer", sender.token, nil)
	if code != http.StatusOK {
		t.Fatalf("relay-offer = %d (%s), want 200（quota=0 恒通）", code, raw)
	}
	var p relayoffer.OfferPayload
	if err := json.Unmarshal(raw, &p); err != nil {
		t.Fatalf("payload: %v (%s)", err, raw)
	}
	if p.SessionID != sid {
		t.Fatalf("payload session_id = %q, want %q（恒通且载荷完整）", p.SessionID, sid)
	}
}

// TestQuotaGateStateChecksUnchanged 双侧超额账面在场时 pending/terminal 仍 409
// 先行（若门槛先于状态校验，pending 亦会 429——本用例钉门槛叠加不破坏既有校验
// 序：StateAllowed 在矩阵①判定之前）。状态到达沿 relayoffer_integration 判例
// （svc.Create + Transition 合法边直调）。
func TestQuotaGateStateChecksUnchanged(t *testing.T) {
	fx := newSessFixtureQuotaRelay(t, qgQuotaBytes, newRelayTestService())
	sender := fx.register("qg-state-sender")
	receiver := fx.register("qg-state-receiver")
	_, keyID := fx.sessCreateKey(receiver)
	for _, dev := range []string{sender.id, receiver.id} {
		quotaGateSeed(t, fx, dev, 1500) // 双侧超额：任何 429 都会盖过 409 使本用例红
	}
	svc := &session.Service{DB: fx.pool}
	ctx := context.Background()

	// pending：Create 直达（无 accept，无 WS）
	rec, err := svc.Create(ctx, sender.id, receiver.id, keyID, "temp", session.StatePending, 10, fx.fc.Now())
	if err != nil {
		t.Fatalf("Create: %v", err)
	}
	code, raw := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+rec.ID+"/relay-offer", sender.token, nil)
	if code != http.StatusConflict {
		t.Fatalf("pending GET = %d (%s), want 409（状态校验先于门槛）", code, raw)
	}
	if got := sessDecode(t, raw)["error"]; got != "SESSION_STATE_CONFLICT" {
		t.Fatalf("pending error = %v, want SESSION_STATE_CONFLICT", got)
	}

	// terminal（rejected）：pending 一步合法边迁移
	if _, err := svc.Transition(ctx, rec.ID, session.StatePending, session.StateRejected, "", "", fx.fc.Now()); err != nil {
		t.Fatalf("Transition(rejected): %v", err)
	}
	code, raw = fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+rec.ID+"/relay-offer", sender.token, nil)
	if code != http.StatusConflict {
		t.Fatalf("rejected GET = %d (%s), want 409（终态校验先于门槛）", code, raw)
	}
	if got := sessDecode(t, raw)["error"]; got != "SESSION_STATE_CONFLICT" {
		t.Fatalf("rejected error = %v, want SESSION_STATE_CONFLICT", got)
	}
}
