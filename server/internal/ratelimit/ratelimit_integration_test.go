//go:build integration

// 限流窗口边界集成测试：需真实 PG（本地无 PG，CI integration job 真跑；
// DATABASE_URL 未设时 skip）。Check/Record 均收 now 参数——窗口边界全部经
// 显式 created_at 注入构造，零 sleep（Review Focus 5 / GC5）。
package ratelimit_test

import (
	"context"
	"os"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// newTestLimiter 组装真实池 + Limiter（Migrate 幂等）。
func newTestLimiter(t *testing.T) (*ratelimit.Limiter, *store.Pool) {
	t.Helper()
	dsn := os.Getenv("DATABASE_URL")
	if dsn == "" {
		t.Skip("DATABASE_URL not set") // CI 必设；本地无 PG 跳过属预期
	}
	ctx := context.Background()
	pool, err := store.NewPool(ctx, dsn)
	if err != nil {
		t.Fatalf("NewPool: %v", err)
	}
	t.Cleanup(pool.Close)

	db, err := pool.SQLDB()
	if err != nil {
		t.Fatalf("SQLDB: %v", err)
	}
	defer func() { _ = db.Close() }()
	if err := store.Migrate(ctx, db); err != nil {
		t.Fatalf("Migrate: %v", err)
	}
	return &ratelimit.Limiter{DB: pool}, pool
}

// cleanupSubject 清一个限流主体（两表均无外键，按 subject 精确删，幂等）。
func cleanupSubject(t *testing.T, pool *store.Pool, kind, subject string) {
	t.Helper()
	ctx := context.Background()
	if _, err := pool.Exec(ctx, `DELETE FROM auth_attempts WHERE subject_kind = $1 AND subject = $2`, kind, subject); err != nil {
		t.Logf("cleanup auth_attempts: %v", err)
	}
	if _, err := pool.Exec(ctx, `DELETE FROM lockouts WHERE subject_kind = $1 AND subject = $2`, kind, subject); err != nil {
		t.Logf("cleanup lockouts: %v", err)
	}
}

// rollbackLockout 直连 SQLDB 回拨 lockouts.until（等价「锁已滑出」的零 sleep 构造）。
func rollbackLockout(t *testing.T, pool *store.Pool, kind, subject string, until time.Time) {
	t.Helper()
	db, err := pool.SQLDB()
	if err != nil {
		t.Fatalf("SQLDB: %v", err)
	}
	defer func() { _ = db.Close() }()
	tag, err := db.Exec(`UPDATE lockouts SET until = $1 WHERE subject_kind = $2 AND subject = $3`, until, kind, subject)
	if err != nil {
		t.Fatalf("rollback lockout: %v", err)
	}
	if n, err := tag.RowsAffected(); err != nil || n != 1 {
		t.Fatalf("rollback lockout affected %d rows (err=%v), want 1", n, err)
	}
}

// TestDeviceLockWithin59sWindow 边界①：5 次失败全部注入在窗口第 59 秒处——
// 第 5 次落锁，窗口末端的 Check 仍拒绝，retryAfter = until-now ≈ 841s。
func TestDeviceLockWithin59sWindow(t *testing.T) {
	limiter, pool := newTestLimiter(t)
	ctx := context.Background()
	subject := "dev_it_lock_59s"
	kind, subjectOf := ratelimit.KindDevice, subject
	t.Cleanup(func() { cleanupSubject(t, pool, kind, subjectOf) })

	// Truncate 到微秒：PG timestamptz 精度 µs，注入值与回读值才能精确比对
	base := time.Now().UTC().Truncate(time.Microsecond)
	old := base.Add(-59 * time.Second) // 59s < 60s 窗口：整批计入当前窗
	for i := 0; i < 5; i++ {
		if err := limiter.Record(ctx, kind, subject, false, old); err != nil {
			t.Fatalf("Record #%d: %v", i+1, err)
		}
	}

	allowed, retryAfter, err := limiter.Check(ctx, kind, subject, base)
	if err != nil {
		t.Fatalf("Check: %v", err)
	}
	if allowed {
		t.Fatal("5 failures within 59s window must lock the device (Review Focus 5)")
	}
	// until = old + Lock(900s) → retryAfter = 900 - 59 = 841s
	if ra := int(retryAfter / time.Second); ra != 841 {
		t.Errorf("retryAfter = %v (%ds), want 841s", retryAfter, ra)
	}
}

// TestNewFailureAfter61sNotInOldWindow 边界②：61s 前的 5 次失败锁定后，把 until
// 回拨模拟锁滑出；此时的新失败不计旧窗（窗口计数 = 1 < 5）——锁不被刷新（until
// 原样），且 Check 放行（窗口滑出解锁）。
func TestNewFailureAfter61sNotInOldWindow(t *testing.T) {
	limiter, pool := newTestLimiter(t)
	ctx := context.Background()
	subject := "dev_it_lock_61s"
	kind := ratelimit.KindDevice
	t.Cleanup(func() { cleanupSubject(t, pool, kind, subject) })

	base := time.Now().UTC().Truncate(time.Microsecond)
	old := base.Add(-61 * time.Second) // 61s > 60s 窗口：旧批在 base 时刻已滑出
	for i := 0; i < 5; i++ {
		if err := limiter.Record(ctx, kind, subject, false, old); err != nil {
			t.Fatalf("Record #%d: %v", i+1, err)
		}
	}
	expired := base.Add(-time.Second)
	rollbackLockout(t, pool, kind, subject, expired)

	// 新失败注入 base 时刻：窗口内仅此 1 次 → 不触发落锁，旧锁行不被刷新
	if err := limiter.Record(ctx, kind, subject, false, base); err != nil {
		t.Fatalf("Record(new): %v", err)
	}
	var until time.Time
	if err := pool.QueryRow(ctx,
		`SELECT until FROM lockouts WHERE subject_kind = $1 AND subject = $2`, kind, subject).Scan(&until); err != nil {
		t.Fatalf("lockouts row missing: %v", err)
	}
	if !until.UTC().Equal(expired) {
		t.Errorf("lockouts.until = %v, want unchanged %v（61s 后新失败不得续锁）", until.UTC(), expired)
	}
	allowed, _, err := limiter.Check(ctx, kind, subject, base)
	if err != nil {
		t.Fatalf("Check: %v", err)
	}
	if !allowed {
		t.Error("expired lock + 1 in-window failure must allow（窗口滑出解锁）")
	}
}

// TestDeviceDimCountsOnlyFailures device 维计数规则：ok=true 行留痕但不计数——
// 5 成功 + 4 失败 + 1 成功 = 4 次有效失败不落锁；补第 5 次失败才锁。
func TestDeviceDimCountsOnlyFailures(t *testing.T) {
	limiter, pool := newTestLimiter(t)
	ctx := context.Background()
	subject := "dev_it_failonly"
	kind := ratelimit.KindDevice
	t.Cleanup(func() { cleanupSubject(t, pool, kind, subject) })

	now := time.Now().UTC().Truncate(time.Microsecond)
	for i := 0; i < 5; i++ {
		if err := limiter.Record(ctx, kind, subject, true, now); err != nil {
			t.Fatalf("Record(ok) #%d: %v", i+1, err)
		}
	}
	for i := 0; i < ratelimit.DeviceFailLimit-1; i++ {
		if err := limiter.Record(ctx, kind, subject, false, now); err != nil {
			t.Fatalf("Record(fail) #%d: %v", i+1, err)
		}
		allowed, _, err := limiter.Check(ctx, kind, subject, now)
		if err != nil {
			t.Fatalf("Check #%d: %v", i+1, err)
		}
		if !allowed {
			t.Fatalf("locked after only %d counted failures", i+1)
		}
	}
	// 成功行夹在中间也不推进计数（device 维仅 ok=false 计数）
	if err := limiter.Record(ctx, kind, subject, true, now); err != nil {
		t.Fatalf("Record(ok): %v", err)
	}
	if allowed, _, _ := limiter.Check(ctx, kind, subject, now); !allowed {
		t.Fatal("ok=true rows must not count toward device lock")
	}
	if err := limiter.Record(ctx, kind, subject, false, now); err != nil {
		t.Fatalf("Record(fail #5): %v", err)
	}
	if allowed, _, err := limiter.Check(ctx, kind, subject, now); err != nil || allowed {
		t.Fatalf("5th failure must lock (allowed=%v err=%v)", allowed, err)
	}
}

// TestIPWindowCountsAllAttempts IP 维计数规则：成功与失败全计数——IPLimit/2 成功 +
// IPLimit/2 失败（同刻注入）达 IPLimit 上限，窗口滑 1s 后的 Check 拒绝且
// retryAfter = BackoffSteps[min(IPLimit,4)] = 60s（退避阶梯唯一外露点，R-RATELIMIT-SURFACE）。
func TestIPWindowCountsAllAttempts(t *testing.T) {
	limiter, pool := newTestLimiter(t)
	ctx := context.Background()
	subject := "203.0.113.50"
	kind := ratelimit.KindIP
	t.Cleanup(func() { cleanupSubject(t, pool, kind, subject) })

	base := time.Now().UTC().Truncate(time.Microsecond)
	for i := 0; i < ratelimit.IPLimit/2; i++ {
		if err := limiter.Record(ctx, kind, subject, true, base); err != nil {
			t.Fatalf("Record(ok) #%d: %v", i+1, err)
		}
		if err := limiter.Record(ctx, kind, subject, false, base); err != nil {
			t.Fatalf("Record(fail) #%d: %v", i+1, err)
		}
	}

	allowed, retryAfter, err := limiter.Check(ctx, kind, subject, base.Add(time.Second))
	if err != nil {
		t.Fatalf("Check: %v", err)
	}
	if allowed {
		t.Fatal("IPLimit attempts (mixed ok) within window must deny next check")
	}
	if retryAfter != 60*time.Second {
		t.Errorf("retryAfter = %v, want BackoffSteps[4] = 60s", retryAfter)
	}
}
