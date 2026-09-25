//go:build integration

// diag.Submit → relayquota 统一账并账集成测试（U-M2-06 T1 litmus-C1）：现库
// adopted_by_session 无生产写入方恒 NULL——fixture 先 UPDATE 种子收养会话再 Submit
// （Submit 事务首 SELECT 扩读该列承接；禁越界让 Submit 写该列——写入方属后续单元）。
// 断言面 = 月账含 probe bytes + 0 字节/未收养不 Record（0 字节先占 (session,diag)
// 幂等键会吸收后续真实上报——C10 并账系统性归零陷阱的反向钉死）。
package diag_test

import (
	"context"
	"crypto/rand"
	"encoding/base64"
	"testing"

	"github.com/Haijie-Lee/AeroFold/server/internal/diag"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayquota"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// dqSessionID 随机种子会话 id（sessions.session_id TEXT PK 无格式约束；随机防跨
// 运行残留撞 relay_usage_events 幂等键）。
func dqSessionID(t *testing.T) string {
	t.Helper()
	raw := make([]byte, 12)
	if _, err := rand.Read(raw); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	return "sess_dqit_" + base64.RawURLEncoding.EncodeToString(raw)
}

// TestDiagSubmitFeedsDeviceLedger Submit 提交后并账：adopted_by_session 种子 →
// Submit(probe bytes>0) → device_relay_usage 含该字节、relay_usage_events 落
// (sid,'diag') 恰一行；probe=0 与未收养（NULL）均不 Record。
func TestDiagSubmitFeedsDeviceLedger(t *testing.T) {
	svc, pool := newDiag(t)
	ctx := context.Background()
	// QuotaBytes 直传 1000 非 0 场景免依赖 env；注入与 main.go 同字段（同一实例语义）
	svc.RelayQuota = relayquota.NewService(pool, 1000)
	deviceID, peerID := itDevice(t, pool), itDevice(t, pool)

	// 清理注册序（LIFO）：sessions/events/ledger 清理先于本行注册的 devices 清理、
	// 后于各 itStart 的 link_checks 清理——FK 链 link_checks→sessions→devices
	// 依此序拆除不撞 23503
	sid := dqSessionID(t)
	if _, err := pool.Exec(ctx,
		`INSERT INTO sessions (session_id, sender_device_id, receiver_device_id, key_type, state, total_bytes, created_at, last_activity_at)
		 VALUES ($1, $2, $3, 'temp', 'accepted', 0, $4, $4)`, sid, deviceID, peerID, itNow); err != nil {
		t.Fatalf("seed session: %v", err)
	}
	t.Cleanup(func() {
		if _, err := pool.Exec(ctx, `DELETE FROM relay_usage_events WHERE session_id = $1`, sid); err != nil {
			t.Errorf("cleanup relay_usage_events: %v", err)
		}
		if _, err := pool.Exec(ctx, `DELETE FROM sessions WHERE session_id = $1`, sid); err != nil {
			t.Errorf("cleanup sessions: %v", err)
		}
		if _, err := pool.Exec(ctx, `DELETE FROM device_relay_usage WHERE device_id = $1`, deviceID); err != nil {
			t.Errorf("cleanup device_relay_usage: %v", err)
		}
	})

	// litmus-C1 主链：收养 → Submit(probe=123) → 月账含 123、事件恰一行
	checkA := itStart(t, svc, deviceID, peerID)
	if _, err := pool.Exec(ctx,
		`UPDATE link_checks SET adopted_by_session = $1 WHERE check_id = $2`, sid, checkA); err != nil {
		t.Fatalf("seed adopted_by_session: %v", err)
	}
	if err := svc.Submit(ctx, deviceID, diag.SubmitInput{CheckID: checkA, ProbeBytesViaRelay: i64(123)}, itNow); err != nil {
		t.Fatalf("Submit A: %v", err)
	}
	var used int64
	if err := pool.QueryRow(ctx,
		`SELECT bytes_used FROM device_relay_usage WHERE device_id = $1 AND month = $2`,
		deviceID, itNow.UTC().Format("2006-01")).Scan(&used); err != nil {
		t.Fatalf("ledger read: %v", err)
	}
	if used != 123 {
		t.Fatalf("bytes_used = %d, want 123（probe bytes 并账）", used)
	}
	var events int
	if err := pool.QueryRow(ctx,
		`SELECT count(*) FROM relay_usage_events WHERE session_id = $1 AND reporter = 'diag'`, sid).Scan(&events); err != nil {
		t.Fatalf("events count: %v", err)
	}
	if events != 1 {
		t.Fatalf("event rows = %d, want 1（(session,diag) 幂等键恰一行）", events)
	}

	// probe=0 不占幂等键：第二单收养 sid2、字节 0 → 事件/账双零增量（0 字节先占
	// 键会让后续真实上报被幂等吸收——C10 归零陷阱反向）
	sid2 := dqSessionID(t)
	if _, err := pool.Exec(ctx,
		`INSERT INTO sessions (session_id, sender_device_id, receiver_device_id, key_type, state, total_bytes, created_at, last_activity_at)
		 VALUES ($1, $2, $3, 'temp', 'accepted', 0, $4, $4)`, sid2, deviceID, peerID, itNow); err != nil {
		t.Fatalf("seed session 2: %v", err)
	}
	t.Cleanup(func() {
		if _, err := pool.Exec(ctx, `DELETE FROM relay_usage_events WHERE session_id = $1`, sid2); err != nil {
			t.Errorf("cleanup relay_usage_events 2: %v", err)
		}
		if _, err := pool.Exec(ctx, `DELETE FROM sessions WHERE session_id = $1`, sid2); err != nil {
			t.Errorf("cleanup sessions 2: %v", err)
		}
	})
	checkB := itStart(t, svc, deviceID, peerID)
	if _, err := pool.Exec(ctx,
		`UPDATE link_checks SET adopted_by_session = $1 WHERE check_id = $2`, sid2, checkB); err != nil {
		t.Fatalf("seed adopted_by_session 2: %v", err)
	}
	if err := svc.Submit(ctx, deviceID, diag.SubmitInput{CheckID: checkB, ProbeBytesViaRelay: i64(0)}, itNow); err != nil {
		t.Fatalf("Submit B: %v", err)
	}
	if err := pool.QueryRow(ctx,
		`SELECT count(*) FROM relay_usage_events WHERE session_id = $1 AND reporter = 'diag'`, sid2).Scan(&events); err != nil {
		t.Fatalf("events count 2: %v", err)
	}
	if events != 0 {
		t.Fatalf("sid2 event rows = %d, want 0（probe=0 不占幂等键）", events)
	}

	// 未收养（adopted_by_session 恒 NULL）→ 无会话键，跳过 Record：账面不增
	checkC := itStart(t, svc, deviceID, peerID)
	if err := svc.Submit(ctx, deviceID, diag.SubmitInput{CheckID: checkC, ProbeBytesViaRelay: i64(5)}, itNow); err != nil {
		t.Fatalf("Submit C: %v", err)
	}
	if got := qLedgerUsed(t, pool, deviceID); got != 123 {
		t.Fatalf("bytes_used after C = %d, want 123（未收养跳过并账）", got)
	}
}

// qLedgerUsed 本包专用月账直读（relayquota_test 的 qUsed 同形异包各自独立）。
func qLedgerUsed(t *testing.T, pool *store.Pool, deviceID string) int64 {
	t.Helper()
	var used int64
	if err := pool.QueryRow(context.Background(),
		`SELECT bytes_used FROM device_relay_usage WHERE device_id = $1 AND month = $2`,
		deviceID, itNow.UTC().Format("2006-01")).Scan(&used); err != nil {
		t.Fatalf("ledger read: %v", err)
	}
	return used
}
