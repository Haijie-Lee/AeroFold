//go:build integration

// relay-usage 上报/余量两端点集成测试（U-M2-06 T1 具名五件；真 PG + 真 Redis，
// 复用 sessFixture 栈——经 newSessFixtureQuota 注入 RelayQuota，litmus-C2：禁改
// newSessFixtureRelay 既有签名故走 newSessFixtureStack 变体）。断言面 = 校验链
// 逐环错误码 + quota=0 unlimited 形状（字段直出防反推，R1-F8/R3-F3）。
package httpapi

import (
	"context"
	"encoding/json"
	"math"
	"net/http"
	"testing"
)

// newSessFixtureQuota 配额注入变体（U-M2-06 T1 litmus-C2）：quotaBytes 由用例直传
// （如 1000）免依赖 env；relay 面缺省不注入——本文件用例不涉 offer 载荷。
func newSessFixtureQuota(t *testing.T, quotaBytes int64) *sessFixture {
	return newSessFixtureStack(t, nil, quotaBytes)
}

// usageCleanupRelayLedger 账两表清理（0005 两表无 FK 不随设备/会话级联；fixture
// register 的既有清理链不覆盖此二表，成功上报的用例显式注册防死数据累积）。清理
// 用 context.Background()——t.Context() 在 Cleanup 前已取消，Exec 必败。
func usageCleanupRelayLedger(t *testing.T, fx *sessFixture, deviceID, sessionID string) {
	t.Helper()
	ctx := context.Background()
	t.Cleanup(func() {
		if _, err := fx.pool.Exec(ctx, `DELETE FROM device_relay_usage WHERE device_id = $1`, deviceID); err != nil {
			t.Errorf("cleanup device_relay_usage: %v", err)
		}
		if _, err := fx.pool.Exec(ctx, `DELETE FROM relay_usage_events WHERE session_id = $1`, sessionID); err != nil {
			t.Errorf("cleanup relay_usage_events: %v", err)
		}
	})
}

// TestUsageEndpointPartyOnly 非当事方 GET/POST 双方法 → 404（partyOr404 不泄露
// 存在性口径，校验链第一环）。
func TestUsageEndpointPartyOnly(t *testing.T) {
	fx := newSessFixtureQuota(t, 1000)
	sender := fx.register("ru-party-sender")
	receiver := fx.register("ru-party-receiver")
	stranger := fx.register("ru-party-stranger")
	plain, _ := fx.sessCreateKey(receiver)
	fx.sessConnect(receiver)
	sid := fx.sessPairPending(sender, plain)

	for _, tc := range []struct {
		name   string
		method string
		body   any
	}{{"stranger get", http.MethodGet, nil},
		{"stranger post", http.MethodPost, map[string]any{"reporter": "host", "bytes": 1}}} {
		code, raw := fx.sessAuthed(tc.method, "/api/v1/sessions/"+sid+"/relay-usage", stranger.token, tc.body)
		if code != http.StatusNotFound {
			t.Fatalf("%s = %d (%s), want 404", tc.name, code, raw)
		}
		if got := sessDecode(t, raw)["error"]; got != "SESSION_NOT_FOUND" {
			t.Fatalf("%s error = %v, want SESSION_NOT_FOUND", tc.name, got)
		}
	}
}

// TestUsageEndpointRejectsBadReporter reporter 闭集外 → 400 VALIDATION_FAILED：
// 第三值 guest2 与服务端内部 label 'diag'（diag 由 Submit 服务端并账，不经 REST）。
func TestUsageEndpointRejectsBadReporter(t *testing.T) {
	fx := newSessFixtureQuota(t, 1000)
	sender := fx.register("ru-badrep-sender")
	receiver := fx.register("ru-badrep-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	fx.sessConnect(receiver)
	sid := fx.sessPairPending(sender, plain)

	for _, reporter := range []string{"guest2", "diag", ""} {
		code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/relay-usage", sender.token,
			map[string]any{"reporter": reporter, "bytes": 1})
		if code != http.StatusBadRequest {
			t.Fatalf("reporter=%q → %d (%s), want 400", reporter, code, raw)
		}
		if got := sessDecode(t, raw)["error"]; got != "VALIDATION_FAILED" {
			t.Fatalf("reporter=%q error = %v, want VALIDATION_FAILED", reporter, got)
		}
	}
}

// TestUsageEndpointReporterMustMatchRole 角色绑定（R1-B4 防代报多算）：guest 身份
// 报 host → 400；对称：sender 报 guest → 400。当事方身份在场仅角色不符。
func TestUsageEndpointReporterMustMatchRole(t *testing.T) {
	fx := newSessFixtureQuota(t, 1000)
	sender := fx.register("ru-role-sender")
	receiver := fx.register("ru-role-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	fx.sessConnect(receiver)
	sid := fx.sessPairPending(sender, plain)

	for _, tc := range []struct{ name, token, reporter string }{
		{"guest reports host", receiver.token, "host"},
		{"sender reports guest", sender.token, "guest"},
	} {
		code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/relay-usage", tc.token,
			map[string]any{"reporter": tc.reporter, "bytes": 1})
		if code != http.StatusBadRequest {
			t.Fatalf("%s = %d (%s), want 400", tc.name, code, raw)
		}
		if got := sessDecode(t, raw)["error"]; got != "VALIDATION_FAILED" {
			t.Fatalf("%s error = %v, want VALIDATION_FAILED", tc.name, got)
		}
	}
}

// TestUsageEndpointBytesMustBePositive bytes 0/-1 → 400（>0 校验链末环——负值
// 会冲抵账面，0 会白占幂等键）。
func TestUsageEndpointBytesMustBePositive(t *testing.T) {
	fx := newSessFixtureQuota(t, 1000)
	sender := fx.register("ru-bytes-sender")
	receiver := fx.register("ru-bytes-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	fx.sessConnect(receiver)
	sid := fx.sessPairPending(sender, plain)

	for _, n := range []int64{0, -1} {
		code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/relay-usage", sender.token,
			map[string]any{"reporter": "host", "bytes": n})
		if code != http.StatusBadRequest {
			t.Fatalf("bytes=%d → %d (%s), want 400", n, code, raw)
		}
		if got := sessDecode(t, raw)["error"]; got != "VALIDATION_FAILED" {
			t.Fatalf("bytes=%d error = %v, want VALIDATION_FAILED", n, got)
		}
	}
}

// TestQuotaRemainingUnlimitedWhenZero quota=0 → unlimited（off 语义）；GET 200
// 恰四字段、quota_bytes=0/used 账面直出/left=MaxInt64（字段形状防反推取数，
// R3-F3：unlimited 时 left=MaxInt64 反推必溢出）。记账不受 off 影响——先上报
// 一笔再查，used 直出该值。
func TestQuotaRemainingUnlimitedWhenZero(t *testing.T) {
	fx := newSessFixtureQuota(t, 0)
	sender := fx.register("ru-unlim-sender")
	receiver := fx.register("ru-unlim-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	fx.sessConnect(receiver)
	sid := fx.sessPairPending(sender, plain)
	usageCleanupRelayLedger(t, fx, sender.id, sid)

	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/relay-usage", sender.token,
		map[string]any{"reporter": "host", "bytes": 123})
	if code != http.StatusOK {
		t.Fatalf("post = %d (%s)", code, raw)
	}
	var rep struct {
		Recorded bool  `json:"recorded"`
		Left     int64 `json:"left"`
	}
	if err := json.Unmarshal(raw, &rep); err != nil {
		t.Fatalf("post body: %v (%s)", err, raw)
	}
	if !rep.Recorded || rep.Left != math.MaxInt64 {
		t.Fatalf("post = %+v, want recorded=true left=MaxInt64（quota=0 unlimited）", rep)
	}

	code, raw = fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/relay-usage", sender.token, nil)
	if code != http.StatusOK {
		t.Fatalf("get = %d (%s)", code, raw)
	}
	if m := sessDecode(t, raw); len(m) != 4 {
		t.Fatalf("get fields = %d (%v), want exactly 4（契约形状）", len(m), m)
	}
	var q struct {
		QuotaBytes int64 `json:"quota_bytes"`
		Used       int64 `json:"used"`
		Left       int64 `json:"left"`
		Unlimited  bool  `json:"unlimited"`
	}
	if err := json.Unmarshal(raw, &q); err != nil {
		t.Fatalf("get body: %v (%s)", err, raw)
	}
	if q.QuotaBytes != 0 || q.Used != 123 || q.Left != math.MaxInt64 || !q.Unlimited {
		t.Fatalf("get = %+v, want quota_bytes=0 used=123 left=MaxInt64 unlimited=true（字段直出）", q)
	}
}
