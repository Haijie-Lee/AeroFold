//go:build integration

// 迁移 0004 副作用集成断言（U-M1-05 Task 1 ④）：link_checks 表可落最小行
// （先 seed devices 两行——NOT NULL FK 不撞），fk_sessions_link_check 约束与
// idx_files_upload_id / idx_link_checks_device_started 两索引存在。DATABASE_URL
// 未设时 skip（本地无 PG 属预期，CI integration job 真跑）——migrations_integration_test.go
// 判例同构。
package store_test

import (
	"context"
	"crypto/rand"
	"crypto/sha256"
	"database/sql"
	"encoding/base64"
	"encoding/hex"
	"os"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// TestMigration0004LinkChecks 迁移 0004 的三面副作用断言。
func TestMigration0004LinkChecks(t *testing.T) {
	dsn := os.Getenv("DATABASE_URL")
	if dsn == "" {
		t.Skip("DATABASE_URL not set")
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
	defer func() { _ = db.Close() }()
	if err := store.Migrate(ctx, db); err != nil {
		t.Fatalf("Migrate: %v", err)
	}

	// 先 seed devices 两行（device_id/peer_device_id 均 NOT NULL FK → devices）
	deviceID, peerID := it0004Device(t, db), it0004Device(t, db)

	// 最小 link_checks 行：仅五必填列 + path_results（JSONB NOT NULL 无默认，
	// 发起即 '{}'——diag.Service.Start 同款语句形态）；probe_bytes 三列验 DEFAULT 0
	checkID := it0004CheckID(t)
	if _, err := db.ExecContext(ctx,
		`INSERT INTO link_checks (check_id, device_id, peer_device_id, started_at, profile, path_results)
		 VALUES ($1, $2, $3, $4, 'quick', '{}')`,
		checkID, deviceID, peerID, time.Now()); err != nil {
		t.Fatalf("insert link_checks: %v", err)
	}
	// Cleanup LIFO：本清理先注册（后执行不到），后注册的设备清理先跑——
	// link_checks 行必须先于 devices 删（FK 指向），LIFO 顺序恰满足
	t.Cleanup(func() {
		_, _ = db.ExecContext(context.Background(), `DELETE FROM link_checks WHERE check_id = $1`, checkID)
	})

	var profile, pathResults string
	var probeUp int64
	if err := db.QueryRowContext(ctx,
		`SELECT profile, path_results::text, probe_bytes_up FROM link_checks WHERE check_id = $1`,
		checkID).Scan(&profile, &pathResults, &probeUp); err != nil {
		t.Fatalf("select link_checks: %v", err)
	}
	if profile != "quick" || pathResults != "{}" || probeUp != 0 {
		t.Errorf("minimal row = (%q, %q, %d), want (quick, {}, 0——计量列走 DEFAULT 0)", profile, pathResults, probeUp)
	}

	// 0004 副作用：sessions FK + 两索引存在（brief ④ 逐字）
	for _, tc := range []struct {
		name, query string
	}{
		{"fk_sessions_link_check", `SELECT count(*) FROM information_schema.table_constraints
		  WHERE constraint_name = 'fk_sessions_link_check' AND table_name = 'sessions'
		    AND constraint_type = 'FOREIGN KEY'`},
		{"idx_files_upload_id", `SELECT count(*) FROM pg_indexes
		  WHERE indexname = 'idx_files_upload_id' AND tablename = 'files'`},
		{"idx_link_checks_device_started", `SELECT count(*) FROM pg_indexes
		  WHERE indexname = 'idx_link_checks_device_started' AND tablename = 'link_checks'`},
	} {
		var n int
		if err := db.QueryRowContext(ctx, tc.query).Scan(&n); err != nil {
			t.Fatalf("query %s: %v", tc.name, err)
		}
		if n != 1 {
			t.Errorf("%s exists count = %d, want 1（0004 副作用缺失）", tc.name, n)
		}
	}
}

// it0004Device 插入一台迁移测试设备（public_key UNIQUE → 随机 32B；
// session_integration_test itDevice 判例同构，改挂 database/sql 通路）。
func it0004Device(t *testing.T, db *sql.DB) string {
	t.Helper()
	ctx := context.Background()
	idRaw, keyRaw := make([]byte, 16), make([]byte, 32)
	if _, err := rand.Read(idRaw); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	if _, err := rand.Read(keyRaw); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	deviceID := "dev_" + base64.RawURLEncoding.EncodeToString(idRaw)
	fp := sha256.Sum256(keyRaw)
	if _, err := db.ExecContext(ctx,
		`INSERT INTO devices (device_id, public_key, fingerprint, platform, name) VALUES ($1, $2, $3, 'test', 'mig-it')`,
		deviceID, keyRaw, hex.EncodeToString(fp[:])); err != nil {
		t.Fatalf("insert device: %v", err)
	}
	t.Cleanup(func() {
		_, _ = db.ExecContext(context.Background(), `DELETE FROM devices WHERE device_id = $1`, deviceID)
	})
	return deviceID
}

// it0004CheckID 随机 UUIDv4 形态串（仅集成测试造数用；位形态断言归 diag 单测）。
func it0004CheckID(t *testing.T) string {
	t.Helper()
	raw := make([]byte, 16)
	if _, err := rand.Read(raw); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	raw[6] = (raw[6] & 0x0f) | 0x40
	raw[8] = (raw[8] & 0x3f) | 0x80
	return hex.EncodeToString(raw[0:4]) + "-" + hex.EncodeToString(raw[4:6]) + "-" +
		hex.EncodeToString(raw[6:8]) + "-" + hex.EncodeToString(raw[8:10]) + "-" + hex.EncodeToString(raw[10:16])
}
