//go:build integration

// presence 服务集成测试（Task 3）：真 PG + 真 Redis 生命周期往返
// （CI integration job 注入 DATABASE_URL/REDIS_ADDR 真跑；本地未设则 skip）。
package presence

import (
	"context"
	"crypto/rand"
	"encoding/base64"
	"os"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/redisc"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

func newPresenceFixture(t *testing.T) (*Service, *store.Pool, *redisc.Client) {
	t.Helper()
	dsn := os.Getenv("DATABASE_URL")
	redisAddr := os.Getenv("REDIS_ADDR")
	if dsn == "" || redisAddr == "" {
		t.Skip("DATABASE_URL/REDIS_ADDR not set") // CI integration job 必设
	}
	ctx := context.Background()
	pool, err := store.NewPool(ctx, dsn)
	if err != nil {
		t.Fatalf("NewPool: %v", err)
	}
	t.Cleanup(pool.Close)
	rdb, err := redisc.New(ctx, redisAddr, "")
	if err != nil {
		t.Fatalf("redisc.New: %v", err)
	}
	t.Cleanup(func() { _ = rdb.Close() })
	return &Service{Redis: rdb, DB: pool}, pool, rdb
}

// insertDevice 直插设备行（presence 包无注册端点；列 = 0001_init 逐字）。
func insertDevice(t *testing.T, pool *store.Pool, deviceID string) {
	t.Helper()
	raw := make([]byte, 32)
	if _, err := rand.Read(raw); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	_, err := pool.Exec(context.Background(),
		`INSERT INTO devices (device_id, public_key, fingerprint, platform, name)
		 VALUES ($1, $2, $3, 'windows', 'presence-it')`,
		deviceID, raw, base64.StdEncoding.EncodeToString(raw))
	if err != nil {
		t.Fatalf("insert device: %v", err)
	}
	t.Cleanup(func() {
		_, _ = pool.Exec(context.Background(), `DELETE FROM devices WHERE device_id = $1`, deviceID)
	})
}

// TestPresenceServiceLifecycle 生命周期：Connect → Status(online) → Touch 刷新 →
// TTL ∈ (0,45] → Disconnect → Status(offline, PG 回落值) + last_seen_at 落库；
// 另钉未知设备 (false, nil, nil) 不泄露存在性。
func TestPresenceServiceLifecycle(t *testing.T) {
	svc, pool, rdb := newPresenceFixture(t)
	ctx := context.Background()
	dev := "dev_presence_it_" + base64.RawURLEncoding.EncodeToString([]byte("lifecycle"))[:8]
	insertDevice(t, pool, dev)
	t.Cleanup(func() { _ = rdb.Del(ctx, Key(dev)) })

	t0 := time.Now().UTC().Truncate(time.Second)
	if err := svc.Connect(ctx, dev, t0); err != nil {
		t.Fatalf("Connect: %v", err)
	}
	online, seen, err := svc.Status(ctx, dev)
	if err != nil || !online {
		t.Fatalf("Status after Connect = (%v, %v, %v), want online", online, seen, err)
	}
	if !seen.Equal(t0) {
		t.Fatalf("Status lastSeen = %v, want %v", seen, t0)
	}

	// Touch 仅刷 Redis（值刷新、TTL 重置为 PresenceTTL 量级），零 PG 写不可直证，
	// 以值变化 + TTL 窗口为侧证
	t1 := t0.Add(2 * time.Second)
	if err := svc.Touch(ctx, dev, t1); err != nil {
		t.Fatalf("Touch: %v", err)
	}
	raw, ok, err := rdb.GetString(ctx, Key(dev))
	if err != nil || !ok {
		t.Fatalf("GetString after Touch: ok=%v err=%v", ok, err)
	}
	if raw != t1.Format(time.RFC3339Nano) {
		t.Fatalf("stored value = %q, want %q（UTC RFC3339Nano 逐字）", raw, t1.Format(time.RFC3339Nano))
	}
	ttl, err := rdb.TTL(ctx, Key(dev))
	if err != nil || ttl <= 0 || ttl > PresenceTTL {
		t.Fatalf("TTL = %v (err=%v), want (0, %v]", ttl, err, PresenceTTL)
	}
	online, seen, err = svc.Status(ctx, dev)
	if err != nil || !online || !seen.Equal(t1) {
		t.Fatalf("Status after Touch = (%v, %v, %v), want online@%v", online, seen, err, t1)
	}

	// Disconnect：键删 + last_seen_at=最后入站落 PG
	t2 := t1.Add(3 * time.Second)
	if err := svc.Disconnect(ctx, dev, t2); err != nil {
		t.Fatalf("Disconnect: %v", err)
	}
	if _, ok, _ := rdb.GetString(ctx, Key(dev)); ok {
		t.Fatal("presence key must be deleted after Disconnect")
	}
	online, seen, err = svc.Status(ctx, dev)
	if err != nil || online {
		t.Fatalf("Status after Disconnect = (%v, %v, %v), want offline", online, seen, err)
	}
	if seen == nil || !seen.Equal(t2) {
		t.Fatalf("offline lastSeen = %v, want %v（PG last_seen_at 回落）", seen, t2)
	}
	var dbSeen *time.Time
	if err := pool.QueryRow(ctx,
		`SELECT last_seen_at FROM devices WHERE device_id = $1`, dev).Scan(&dbSeen); err != nil {
		t.Fatalf("query last_seen_at: %v", err)
	}
	if dbSeen == nil || !dbSeen.Equal(t2) {
		t.Fatalf("devices.last_seen_at = %v, want %v", dbSeen, t2)
	}
}

// TestStatusUnknownDevice 未知 device_id → (false, nil, nil)——不泄露存在性
// （R-PAIR-STATUS-404 同口径）。
func TestStatusUnknownDevice(t *testing.T) {
	svc, _, _ := newPresenceFixture(t)
	online, seen, err := svc.Status(context.Background(), "dev_never_registered_0001")
	if err != nil {
		t.Fatalf("Status err = %v, want nil", err)
	}
	if online || seen != nil {
		t.Fatalf("Status = (%v, %v), want (false, nil)", online, seen)
	}
}
