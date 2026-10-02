//go:build integration

// relayquota PG 账本集成测试（U-M2-06 T1 具名三件；真库验证——DATABASE_URL 未设
// skip，skip≠证据，CI integration job 真跑；判例同 diag_integration_test）。
// 幂等双保险（事件表 PK + RowsAffected 门）、月窗重置与 fail-open（关闭池注入，
// fresh-F7：禁 DROP TABLE——真库共享面）在此钉死。0005 两表无 FK：标识随机生成
// 免设备/会话行在库，清理显式注册防跨运行死数据。
package relayquota_test

import (
	"context"
	"crypto/rand"
	"encoding/base64"
	"math"
	"os"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/relayquota"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// qNow 注入钟原点（月键 2026-09；跨月用例另造 10 月时刻——零 sleep，GC5 同源）。
var qNow = time.Date(2026, 9, 25, 12, 0, 0, 0, time.UTC)

// newQuota 真库 Service（quotaBytes 由用例直传——非 0 场景直接传值免依赖 env）。
func newQuota(t *testing.T, quotaBytes int64) (*relayquota.Service, *store.Pool) {
	t.Helper()
	dsn := os.Getenv("DATABASE_URL")
	if dsn == "" {
		t.Skip("DATABASE_URL not set")
	}
	pool, err := store.NewPool(context.Background(), dsn)
	if err != nil {
		t.Fatalf("NewPool: %v", err)
	}
	t.Cleanup(pool.Close)
	db, err := pool.SQLDB()
	if err != nil {
		t.Fatalf("SQLDB: %v", err)
	}
	defer func() { _ = db.Close() }()
	if err := store.Migrate(context.Background(), db); err != nil {
		t.Fatalf("Migrate: %v", err)
	}
	return relayquota.NewService(pool, quotaBytes), pool
}

// qID 随机标识（账表 device_id/session_id 均 TEXT 无 FK 无需前置行；随机防跨
// 运行残留污染账面断言）。
func qID(t *testing.T, prefix string) string {
	t.Helper()
	raw := make([]byte, 12)
	if _, err := rand.Read(raw); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	return prefix + base64.RawURLEncoding.EncodeToString(raw)
}

// qCleanup 账两表行清理（0005 两表无 FK 不随任何级联，显式注册防死数据累积；
// 失败经 t.Errorf 上浮——静默丢错无人知晓，itDevice 判例同口径）。
func qCleanup(t *testing.T, pool *store.Pool, deviceID string, sessionIDs ...string) {
	t.Helper()
	ctx := context.Background()
	t.Cleanup(func() {
		if _, err := pool.Exec(ctx, `DELETE FROM device_relay_usage WHERE device_id = $1`, deviceID); err != nil {
			t.Errorf("cleanup device_relay_usage: %v", err)
		}
		for _, sid := range sessionIDs {
			if _, err := pool.Exec(ctx, `DELETE FROM relay_usage_events WHERE session_id = $1`, sid); err != nil {
				t.Errorf("cleanup relay_usage_events: %v", err)
			}
		}
	})
}

// qUsed 直读月账（Remaining 断言的对账源——两口径互证，防单一取数路径自洽假绿）。
func qUsed(t *testing.T, pool *store.Pool, deviceID string, now time.Time) int64 {
	t.Helper()
	var used int64
	if err := pool.QueryRow(context.Background(),
		`SELECT bytes_used FROM device_relay_usage WHERE device_id = $1 AND month = $2`,
		deviceID, now.UTC().Format("2006-01")).Scan(&used); err != nil {
		t.Fatalf("ledger read: %v", err)
	}
	return used
}

// TestQuotaRecordIdempotentReplay 同键重放 recorded=false 且账不增（R2 幂等缺口
// 多算=误伤方向的反面钉死）：同 (session, reporter) 二次 Record 幂等吸收、账面
// 恰一次；异 reporter 同会话独立键正常入账（PK 复合键不串）。
func TestQuotaRecordIdempotentReplay(t *testing.T) {
	svc, pool := newQuota(t, 1000)
	ctx := context.Background()
	dev := qID(t, "dev_qit_")
	sid := qID(t, "sess_qit_")
	qCleanup(t, pool, dev, sid)

	recorded, err := svc.Record(ctx, dev, sid, "host", 500, qNow)
	if err != nil || !recorded {
		t.Fatalf("first Record = (%v, %v), want (true, nil)", recorded, err)
	}
	recorded, err = svc.Record(ctx, dev, sid, "host", 500, qNow)
	if err != nil {
		t.Fatalf("replay Record err: %v", err)
	}
	if recorded {
		t.Fatal("replay Record recorded = true, want false（幂等吸收）")
	}
	if got := qUsed(t, pool, dev, qNow); got != 500 {
		t.Fatalf("bytes_used = %d, want 500（重放账不增）", got)
	}
	// 异 reporter 同会话：独立幂等键，正常入账
	recorded, err = svc.Record(ctx, dev, sid, "guest", 100, qNow)
	if err != nil || !recorded {
		t.Fatalf("guest Record = (%v, %v), want (true, nil)", recorded, err)
	}
	if got := qUsed(t, pool, dev, qNow); got != 600 {
		t.Fatalf("bytes_used = %d, want 600（异 reporter 独立键）", got)
	}
	var events int
	if err := pool.QueryRow(ctx,
		`SELECT count(*) FROM relay_usage_events WHERE session_id = $1`, sid).Scan(&events); err != nil {
		t.Fatalf("events count: %v", err)
	}
	if events != 2 {
		t.Fatalf("event rows = %d, want 2（同会话 host/guest 各恰一行）", events)
	}
}

// TestQuotaMonthWindowReset 注钟跨月：新月账重置、旧月留存（窗口键=UTC 日历月）。
// 跨月两笔须异会话——幂等键 (session_id, reporter) 跨月不翻新，同键会被吸收
// （真实世界不同月即不同会话，测试形状与之对齐）。
func TestQuotaMonthWindowReset(t *testing.T) {
	svc, pool := newQuota(t, 1000)
	ctx := context.Background()
	dev := qID(t, "dev_qit_")
	sidSep, sidOct := qID(t, "sess_qit_"), qID(t, "sess_qit_")
	qCleanup(t, pool, dev, sidSep, sidOct)

	oct := time.Date(2026, 10, 1, 0, 30, 0, 0, time.UTC)
	if recorded, err := svc.Record(ctx, dev, sidSep, "host", 700, qNow); err != nil || !recorded {
		t.Fatalf("sep Record = (%v, %v), want (true, nil)", recorded, err)
	}
	if recorded, err := svc.Record(ctx, dev, sidOct, "host", 300, oct); err != nil || !recorded {
		t.Fatalf("oct Record = (%v, %v), want (true, nil)", recorded, err)
	}
	if got := qUsed(t, pool, dev, qNow); got != 700 {
		t.Fatalf("sep bytes_used = %d, want 700（旧月留存）", got)
	}
	if got := qUsed(t, pool, dev, oct); got != 300 {
		t.Fatalf("oct bytes_used = %d, want 300（新月重置，不累 9 月账）", got)
	}
	// Remaining 按注入钟的月键取账（used 账面直出、left=quota-used）
	u, l, unlim, err := svc.Remaining(ctx, dev, qNow)
	if err != nil || unlim || u != 700 || l != 300 {
		t.Fatalf("Remaining(sep) = (%d, %d, %v, %v), want (700, 300, false, nil)", u, l, unlim, err)
	}
	u, l, unlim, err = svc.Remaining(ctx, dev, oct)
	if err != nil || unlim || u != 300 || l != 700 {
		t.Fatalf("Remaining(oct) = (%d, %d, %v, %v), want (300, 700, false, nil)", u, l, unlim, err)
	}
}

// TestQuotaEvaluateFailOpen PG 错误 → 放行 + Degraded + Left 钉 MaxInt64（R2-B1：
// 禁零值——零值会让上层 left<=0 判定先触发变 fail-closed）。注入手段=Service 指向
// 已关闭 pool（连接失效态，fresh-F7：禁 DROP TABLE——真库共享面）。
func TestQuotaEvaluateFailOpen(t *testing.T) {
	dsn := os.Getenv("DATABASE_URL")
	if dsn == "" {
		t.Skip("DATABASE_URL not set")
	}
	ctx := context.Background()
	pool, err := store.NewPool(ctx, dsn)
	if err != nil {
		t.Fatalf("NewPool: %v", err)
	}
	db, err := pool.SQLDB()
	if err != nil {
		t.Fatalf("SQLDB: %v", err)
	}
	if err := store.Migrate(ctx, db); err != nil {
		t.Fatalf("Migrate: %v", err)
	}
	_ = db.Close()
	pool.Close() // 连接失效态注入点：此后任何 Acquire 恒 ErrClosedPool（puddle 实证）

	svc := relayquota.NewService(pool, 1000)
	v, evalErr := svc.EvaluatePair(ctx, "dev_qit_closed_a", "dev_qit_closed_b", qNow)
	if evalErr == nil {
		t.Fatal("EvaluatePair err = nil, want non-nil（已关闭池必错）")
	}
	if !v.Allowed {
		t.Errorf("verdict.Allowed = false, want true（fail-open 放行）")
	}
	if !v.Degraded {
		t.Errorf("verdict.Degraded = false, want true（PG 错误放行标记）")
	}
	if v.Left != math.MaxInt64 {
		t.Errorf("verdict.Left = %d, want MaxInt64（禁零值，R2-B1）", v.Left)
	}
}

// TestQuotaRecordAuthoritativeReplacesSelfReport replace 语义两段钉死（SEC-05 T3
// 步骤 5）：先 host 自报 500 入账 → 权威 490 修正（差额 -10 允许负值，账修回
// 490——防双计核心）；权威重放 600 被 RowsAffected 门吸收，账仍 490。
func TestQuotaRecordAuthoritativeReplacesSelfReport(t *testing.T) {
	svc, pool := newQuota(t, 1000)
	ctx := context.Background()
	dev := qID(t, "dev_qit_")
	sid := qID(t, "sess_qit_")
	qCleanup(t, pool, dev, sid)

	if recorded, err := svc.Record(ctx, dev, sid, "host", 500, qNow); err != nil || !recorded {
		t.Fatalf("host Record = (%v, %v), want (true, nil)", recorded, err)
	}
	recorded, err := svc.RecordAuthoritative(ctx, dev, sid, 490, qNow)
	if err != nil || !recorded {
		t.Fatalf("authoritative Record = (%v, %v), want (true, nil)", recorded, err)
	}
	if u, l, unlim, rErr := svc.Remaining(ctx, dev, qNow); rErr != nil || unlim || u != 490 || l != 510 {
		t.Fatalf("Remaining = (%d, %d, %v, %v), want (490, 510, false, nil)（replace 修回权威值）", u, l, unlim, rErr)
	}
	if got := qUsed(t, pool, dev, qNow); got != 490 {
		t.Fatalf("bytes_used = %d, want 490（账面直读互证）", got)
	}
	// 权威重放：同 (session, 'relay') 幂等键二次插入 0 行 → (false, nil)，账不动
	recorded, err = svc.RecordAuthoritative(ctx, dev, sid, 600, qNow)
	if err != nil {
		t.Fatalf("authoritative replay err: %v", err)
	}
	if recorded {
		t.Fatal("authoritative replay recorded = true, want false（幂等吸收）")
	}
	if u, l, unlim, rErr := svc.Remaining(ctx, dev, qNow); rErr != nil || unlim || u != 490 || l != 510 {
		t.Fatalf("Remaining after replay = (%d, %d, %v, %v), want (490, 510, false, nil)（重放账不增）", u, l, unlim, rErr)
	}
}

// TestQuotaRecordAuthoritativeFresh 无自报直达权威（SEC-05 T3 步骤 5）：host 未
// 自报 → hostBytes=0，权威全额入账（不依赖 host 事件先行存在）。
func TestQuotaRecordAuthoritativeFresh(t *testing.T) {
	svc, pool := newQuota(t, 1000)
	ctx := context.Background()
	dev := qID(t, "dev_qit_")
	sid := qID(t, "sess_qit_")
	qCleanup(t, pool, dev, sid)

	if recorded, err := svc.RecordAuthoritative(ctx, dev, sid, 490, qNow); err != nil || !recorded {
		t.Fatalf("fresh authoritative Record = (%v, %v), want (true, nil)", recorded, err)
	}
	if u, l, unlim, rErr := svc.Remaining(ctx, dev, qNow); rErr != nil || unlim || u != 490 || l != 510 {
		t.Fatalf("Remaining = (%d, %d, %v, %v), want (490, 510, false, nil)（无自报全额入账）", u, l, unlim, rErr)
	}
	if got := qUsed(t, pool, dev, qNow); got != 490 {
		t.Fatalf("bytes_used = %d, want 490（账面直读互证）", got)
	}
}
