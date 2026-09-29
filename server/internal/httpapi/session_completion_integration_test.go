//go:build integration

// 会话完成上报端点集成测试（UR-05，契约 §3.6 completion 行）：需真实 PG（本地无 PG，
// CI integration job 真跑；DATABASE_URL 未设时 skip）。数据准备 = seedHistSession
// 直插 sessions 测试行（history integration 同形态）。覆盖：accepted 活态直迁
// completed + transferred_bytes/ended_at 落账（响应与 DB 直查双面）、重报幂等
// （ended_at 不动 + completed 事件恰 1 行）、pending/paused 409、非当事方 404、
// body 负/缺 400、sender 上报同权（D1 双 party）。
package httpapi_test

import (
	"context"
	"net/http"
	"testing"
	"time"
)

// TestCompletionReportLifecycle UR-05 五场景合一（共享三设备，各自种子行互不串扰；
// 断言面分组注释 ①-⑤）。
func TestCompletionReportLifecycle(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	keyA, keyB, keyC := newDeviceKey(t), newDeviceKey(t), newDeviceKey(t)
	devA, tokA := registerAndGetToken(t, ts, keyA, "comp-a")
	t.Cleanup(func() { cleanupDevice(t, pool, devA) })
	devB, tokB := registerAndGetToken(t, ts, keyB, "comp-b")
	t.Cleanup(func() { cleanupDevice(t, pool, devB) })
	devC, tokC := registerAndGetToken(t, ts, keyC, "comp-c")
	t.Cleanup(func() { cleanupDevice(t, pool, devC) })

	acc := nowAdd(-time.Hour)
	path := func(id string) string { return "/api/v1/sessions/" + id + "/completion" }

	// ① happy：accepted（A→B）→ receiver B 上报 454 → 200，响应 10 字段
	//（newSessionResponse 面）state=completed/transferred_bytes=454/ended_at 非空，
	// DB 直查一致
	sOK := histSessionID("comp-ok")
	seedHistSession(t, pool, sOK, devA, devB, "accepted", nil, nowAdd(-2*time.Hour), &acc, nil)
	code, body := authedJSON(t, ts, http.MethodPost, path(sOK), tokB, `{"transferred_bytes": 454}`)
	expectCode(t, code, http.StatusOK, body)
	if len(body) != 10 {
		t.Fatalf("response has %d fields, want exactly 10 (newSessionResponse): %v", len(body), body)
	}
	if body["state"] != "completed" {
		t.Errorf("state = %v, want completed", body["state"])
	}
	if got, ok := body["transferred_bytes"].(float64); !ok || got != 454 {
		t.Errorf("transferred_bytes = %v, want 454", body["transferred_bytes"])
	}
	if body["ended_at"] == nil {
		t.Errorf("ended_at = nil, want non-null after completion report")
	}
	var dbState string
	var dbBytes int64
	var dbEnded *time.Time
	if err := pool.QueryRow(context.Background(),
		`SELECT state, transferred_bytes, ended_at FROM sessions WHERE session_id = $1`, sOK,
	).Scan(&dbState, &dbBytes, &dbEnded); err != nil {
		t.Fatalf("db readback: %v", err)
	}
	if dbState != "completed" || dbBytes != 454 || dbEnded == nil {
		t.Errorf("db row = (%s, %d, ended=%v), want (completed, 454, non-nil)", dbState, dbBytes, dbEnded)
	}

	// ② 幂等（D1）：同会话换 bytes 重报 → 200 现记录（454 不动），ended_at 不变，
	// completed 事件恰 1 行（零事件零改写）
	code, body = authedJSON(t, ts, http.MethodPost, path(sOK), tokB, `{"transferred_bytes": 999}`)
	expectCode(t, code, http.StatusOK, body)
	if got, ok := body["transferred_bytes"].(float64); !ok || got != 454 {
		t.Errorf("idempotent re-report transferred_bytes = %v, want 454 (unchanged)", body["transferred_bytes"])
	}
	if body["ended_at"] == nil {
		t.Errorf("idempotent re-report ended_at = nil, want unchanged non-null")
	}
	var evCount int
	if err := pool.QueryRow(context.Background(),
		`SELECT count(*) FROM transfer_events WHERE session_id = $1 AND type = 'session.state' AND payload->>'to' = 'completed'`,
		sOK,
	).Scan(&evCount); err != nil {
		t.Fatalf("event count: %v", err)
	}
	if evCount != 1 {
		t.Errorf("completed events = %d, want exactly 1 (idempotent re-report writes zero events)", evCount)
	}

	// ③ sender 上报同权（D1）：第二 accepted 会话由 sender A 上报 → 200 直迁
	sSender := histSessionID("comp-sender")
	seedHistSession(t, pool, sSender, devA, devB, "accepted", nil, nowAdd(-90*time.Minute), &acc, nil)
	code, body = authedJSON(t, ts, http.MethodPost, path(sSender), tokA, `{"transferred_bytes": 7}`)
	expectCode(t, code, http.StatusOK, body)
	if body["state"] != "completed" {
		t.Errorf("sender report state = %v, want completed", body["state"])
	}

	// ④ pending / paused → 409 SESSION_STATE_CONFLICT
	sPend := histSessionID("comp-pend")
	seedHistSession(t, pool, sPend, devA, devB, "pending", nil, nowAdd(-time.Minute), nil, nil)
	code, body = authedJSON(t, ts, http.MethodPost, path(sPend), tokB, `{"transferred_bytes": 1}`)
	expectCode(t, code, http.StatusConflict, body)
	if body["error"] != "SESSION_STATE_CONFLICT" {
		t.Errorf("pending error = %v, want SESSION_STATE_CONFLICT", body["error"])
	}
	sPause := histSessionID("comp-pause")
	seedHistSession(t, pool, sPause, devA, devB, "paused", nil, nowAdd(-time.Minute), &acc, nil)
	code, body = authedJSON(t, ts, http.MethodPost, path(sPause), tokB, `{"transferred_bytes": 1}`)
	expectCode(t, code, http.StatusConflict, body)
	if body["error"] != "SESSION_STATE_CONFLICT" {
		t.Errorf("paused error = %v, want SESSION_STATE_CONFLICT", body["error"])
	}

	// ⑤ 非当事方（第三设备 C）→ 404（不泄露存在性，partyOr404 单一口径）；负数 /
	// 缺字段 → 400 VALIDATION_FAILED（当事方 B 才走到 body 校验）
	sVal := histSessionID("comp-val")
	seedHistSession(t, pool, sVal, devA, devB, "accepted", nil, nowAdd(-30*time.Minute), &acc, nil)
	code, body = authedJSON(t, ts, http.MethodPost, path(sVal), tokC, `{"transferred_bytes": 1}`)
	expectCode(t, code, http.StatusNotFound, body)
	if body["error"] != "SESSION_NOT_FOUND" {
		t.Errorf("non-party error = %v, want SESSION_NOT_FOUND", body["error"])
	}
	code, body = authedJSON(t, ts, http.MethodPost, path(sVal), tokB, `{"transferred_bytes": -1}`)
	expectCode(t, code, http.StatusBadRequest, body)
	if body["error"] != "VALIDATION_FAILED" {
		t.Errorf("negative bytes error = %v, want VALIDATION_FAILED", body["error"])
	}
	code, body = authedJSON(t, ts, http.MethodPost, path(sVal), tokB, `{}`)
	expectCode(t, code, http.StatusBadRequest, body)
	if body["error"] != "VALIDATION_FAILED" {
		t.Errorf("missing bytes error = %v, want VALIDATION_FAILED", body["error"])
	}
}
