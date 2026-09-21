//go:build integration

// 集成冒烟需真实 PG：本地无 Docker/PG，由 CI server-ci 的 integration job 执行
// （DATABASE_URL 由 job 注入，指向 compose 起的 postgres）。
package store_test

import (
	"context"
	"os"
	"testing"

	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// TestMigrateCreatesDevicesTable 最小集成冒烟：迁移执行后 devices 表必须存在。
// devices 是全部业务表外键的根，它在则 DDL 整体生效。
func TestMigrateCreatesDevicesTable(t *testing.T) {
	dsn := os.Getenv("DATABASE_URL")
	if dsn == "" {
		t.Skip("DATABASE_URL not set") // CI 必设；本地无 PG 时跳过属预期
	}
	ctx := context.Background()

	pool, err := store.NewPool(ctx, dsn)
	if err != nil {
		t.Fatalf("NewPool: %v", err)
	}
	defer pool.Close()

	db, err := pool.SQLDB()
	if err != nil {
		t.Fatalf("SQLDB: %v", err)
	}
	// 测试内 Close 失败无处置意义；显式 _ = 满足 errcheck（与 store_test.go 同类修复）
	defer func() { _ = db.Close() }()

	if err := store.Migrate(ctx, db); err != nil {
		t.Fatalf("Migrate: %v", err)
	}

	var n int
	if err := db.QueryRowContext(ctx,
		`SELECT count(*) FROM information_schema.tables WHERE table_name = 'devices'`).Scan(&n); err != nil {
		t.Fatalf("count query: %v", err)
	}
	if n != 1 {
		t.Fatalf("devices table count = %d, want 1", n)
	}
}
