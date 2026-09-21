//go:build integration

// auth 包集成测试：NonceStore 的 DB 行为（签发/一次性消耗/过期/TTL）与
// Middleware 的完整成功/吊销路径——均需真实 PG（CI 注入 DATABASE_URL 真跑）。
package auth_test

import (
	"context"
	"crypto/ed25519"
	"crypto/rand"
	"encoding/base64"
	"errors"
	"net/http"
	"net/http/httptest"
	"os"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/auth"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

func intEnv(t *testing.T) (*store.Pool, *auth.NonceStore) {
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
	return pool, &auth.NonceStore{DB: pool}
}

// seedDevice 直插一台设备（挑战表外键依赖），返回 device_id；测试结束清理。
func seedDevice(t *testing.T, pool *store.Pool) string {
	t.Helper()
	raw := make([]byte, 16)
	if _, err := rand.Read(raw); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	deviceID := "dev_" + base64.RawURLEncoding.EncodeToString(raw)
	_, pub, err := ed25519.GenerateKey(rand.Reader)
	if err != nil {
		t.Fatalf("GenerateKey: %v", err)
	}
	_, err = pool.Exec(context.Background(),
		`INSERT INTO devices (device_id, public_key, fingerprint, platform, name)
		 VALUES ($1, $2, $3, 'it', 'auth-it')`,
		deviceID, pub, "fp-it-"+deviceID)
	if err != nil {
		t.Fatalf("seed device: %v", err)
	}
	t.Cleanup(func() {
		_, _ = pool.Exec(context.Background(), `DELETE FROM device_auth_challenges WHERE device_id = $1`, deviceID)
		_, _ = pool.Exec(context.Background(), `DELETE FROM devices WHERE device_id = $1`, deviceID)
	})
	return deviceID
}

// TestNonceIssueConsumeOnce 往返不变量：Issue → Consume 还原 device_id；
// 第二次 Consume 必须 ErrNonce（一次性）。
func TestNonceIssueConsumeOnce(t *testing.T) {
	pool, nonces := intEnv(t)
	deviceID := seedDevice(t, pool)
	now := time.Now().UTC()

	nonce, expiresAt, err := nonces.Issue(deviceID, now)
	if err != nil {
		t.Fatalf("Issue: %v", err)
	}
	if !expiresAt.Equal(now.Add(auth.NonceTTL)) {
		t.Errorf("expiresAt = %v, want now+%v", expiresAt, auth.NonceTTL)
	}

	got, err := nonces.Consume(nonce, now)
	if err != nil || got != deviceID {
		t.Fatalf("Consume = (%q,%v), want (%q,nil)", got, err, deviceID)
	}
	if _, err := nonces.Consume(nonce, now); !errors.Is(err, auth.ErrNonce) {
		t.Fatalf("second Consume err = %v, want ErrNonce", err)
	}
}

// TestNonceExpiredNotConsumable TTL 边界：签发时刻回拨 NonceTTL 以上，
// expires_at > now 不再成立 → ErrNonce（120s TTL 语义）。
func TestNonceExpiredNotConsumable(t *testing.T) {
	pool, nonces := intEnv(t)
	deviceID := seedDevice(t, pool)
	now := time.Now().UTC()

	nonce, _, err := nonces.Issue(deviceID, now.Add(-2*auth.NonceTTL))
	if err != nil {
		t.Fatalf("Issue: %v", err)
	}
	if _, err := nonces.Consume(nonce, now); !errors.Is(err, auth.ErrNonce) {
		t.Fatalf("expired Consume err = %v, want ErrNonce", err)
	}
}

// TestConsumeConcurrentExactlyOnce 并发原子性（F3/F4）：10 goroutine 同抢一个 nonce，
// 恰 1 个成功、其余 ErrNonce——条件 UPDATE 行级互斥的直接证据。
func TestConsumeConcurrentExactlyOnce(t *testing.T) {
	_, nonces := intEnv(t)
	deviceID := seedDevice(t, nonces.DB)
	now := time.Now().UTC()

	nonce, _, err := nonces.Issue(deviceID, now)
	if err != nil {
		t.Fatalf("Issue: %v", err)
	}

	const racers = 10
	var successes atomic.Int32
	var wg sync.WaitGroup
	start := make(chan struct{})
	for range racers {
		wg.Add(1)
		go func() {
			defer wg.Done()
			<-start // 同一时刻齐射，最大化争用窗口
			if _, err := nonces.Consume(nonce, now); err == nil {
				successes.Add(1)
			}
		}()
	}
	close(start)
	wg.Wait()

	if successes.Load() != 1 {
		t.Fatalf("concurrent successes = %d, want exactly 1", successes.Load())
	}
}

// TestMiddlewareSuccessAndRevoked 中间件全链（F6 每请求吊销校验）：
// 有效 token → 200 且下游从 context 取回 device_id；设备被吊销 → 同一 token 立即 401。
func TestMiddlewareSuccessAndRevoked(t *testing.T) {
	pool, _ := intEnv(t)
	deviceID := seedDevice(t, pool)

	seed := make([]byte, 32)
	if _, err := rand.Read(seed); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	signer, err := auth.NewSignerFromSeedB64(base64.StdEncoding.EncodeToString(seed))
	if err != nil {
		t.Fatalf("NewSignerFromSeedB64: %v", err)
	}

	// next 探针：从 context 还原中间件注入的主体
	var gotID string
	var gotOK bool
	next := http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		gotID, gotOK = auth.DeviceIDFrom(r.Context())
		w.WriteHeader(http.StatusOK)
	})
	h := auth.Middleware(signer, pool)

	tok, _, err := signer.Issue(deviceID, time.Now().UTC())
	if err != nil {
		t.Fatalf("Issue: %v", err)
	}
	req := httptest.NewRequest(http.MethodGet, "/api/v1/devices/me", nil)
	req.Header.Set("Authorization", "Bearer "+tok)
	rec := httptest.NewRecorder()
	h(next).ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("valid token status = %d, want 200", rec.Code)
	}
	if !gotOK || gotID != deviceID {
		t.Fatalf("ctx device = (%q,%v), want (%q,true)", gotID, gotOK, deviceID)
	}

	// 吊销后同一 token 必须立即失效（JWT 未过期也拦——F6 语义核心）
	if _, err := pool.Exec(context.Background(),
		`UPDATE devices SET revoked_at = now() WHERE device_id = $1`, deviceID); err != nil {
		t.Fatalf("revoke: %v", err)
	}
	req = httptest.NewRequest(http.MethodGet, "/api/v1/devices/me", nil)
	req.Header.Set("Authorization", "Bearer "+tok)
	rec = httptest.NewRecorder()
	h(next).ServeHTTP(rec, req)
	if rec.Code != http.StatusUnauthorized {
		t.Fatalf("revoked device status = %d, want 401", rec.Code)
	}
}
