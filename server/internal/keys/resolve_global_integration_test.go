//go:build integration

// 全局作用域键解析集成测试（plan Task 5 步骤① + R-PAIR-KEYSCOPE）：需真实 PG
// （DATABASE_URL 未设时 skip）。核心面：同 prefix 跨设备候选扫描、全局解析命中
// 正确设备、Canonicalize 展示形态归一、终态哨兵映射与归属填充。
// 复用 service_integration_test.go 的 newService/itDevice/mustCreate。
package keys_test

import (
	"context"
	"crypto/rand"
	"errors"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/keys"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// samePrefixKey 用自造明文直插一行 fixed 密钥（Create 明文随机、无法保证同 prefix
// 碰撞）：明文 = 固定前 4 字符 + EncodeCrockford(16B) 尾 22 字符——26 字符 canonical
// 的填充位规范由末字符保证，替换前 4 字符不影响解码。返回 (plaintext, key_id)。
func samePrefixKey(t *testing.T, svc *keys.Service, pool *store.Pool, deviceID, prefix4 string) (string, string) {
	t.Helper()
	ctx := context.Background()
	raw := make([]byte, 16)
	if _, err := rand.Read(raw); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	body, err := keys.EncodeCrockford(raw, keys.FixedKeyChars)
	if err != nil {
		t.Fatalf("EncodeCrockford: %v", err)
	}
	plaintext := prefix4 + body[4:]
	if _, err := keys.Canonicalize(plaintext); err != nil {
		t.Fatalf("crafted plaintext not canonical: %v", err)
	}
	hash, err := svc.Hasher.Hash(plaintext)
	if err != nil {
		t.Fatalf("Hash: %v", err)
	}
	var id string
	if err := pool.QueryRow(ctx,
		`INSERT INTO receive_keys (key_id, device_id, type, key_hash, prefix, ttl_seconds, created_at, expires_at)
		 VALUES ($1, $2, 'fixed', $3, $4, 0, $5, $6) RETURNING key_id`,
		"key_it_"+plaintext[4:18], deviceID, hash, plaintext[:keys.FixedKeyPrefixChars], itNow, keys.NeverExpires,
	).Scan(&id); err != nil {
		t.Fatalf("insert crafted key: %v", err)
	}
	return plaintext, id
}

// TestResolveGlobalCrossDevice 同 prefix 跨设备：候选扫描返回两行；解析命中正确
// 设备；展示形态（连字符/小写）经 Canonicalize 归一后等价。
func TestResolveGlobalCrossDevice(t *testing.T) {
	svc, pool := newService(t)
	ctx := context.Background()
	devA := itDevice(t, pool)
	devB := itDevice(t, pool)

	plainA, idA := samePrefixKey(t, svc, pool, devA, "AAAA")
	plainB, idB := samePrefixKey(t, svc, pool, devB, "AAAA")

	t.Run("prefix candidates return both rows", func(t *testing.T) {
		cands, err := svc.PrefixCandidates(ctx, plainA)
		if err != nil {
			t.Fatalf("PrefixCandidates: %v", err)
		}
		if len(cands) != 2 {
			t.Fatalf("candidates = %d (%v), want 2", len(cands), cands)
		}
		got := map[string]string{}
		for _, c := range cands {
			if c.Type != "fixed" {
				t.Errorf("candidate %s type = %q, want fixed", c.KeyID, c.Type)
			}
			got[c.KeyID] = c.DeviceID
		}
		if got[idA] != devA || got[idB] != devB {
			t.Fatalf("candidate ownership = %v, want %s→%s, %s→%s", got, idA, devA, idB, devB)
		}
	})

	t.Run("resolve hits owning device", func(t *testing.T) {
		state, keyID, deviceID, err := svc.ResolveByPlaintext(ctx, plainA, itNow)
		if err != nil || state != keys.StateActive {
			t.Fatalf("ResolveByPlaintext(A) = (%q,%q,%v), want active/nil", state, keyID, err)
		}
		if keyID != idA || deviceID != devA {
			t.Fatalf("(keyID,deviceID) = (%q,%q), want (%q,%q)", keyID, deviceID, idA, devA)
		}
		if _, _, deviceID, _ := svc.ResolveByPlaintext(ctx, plainB, itNow); deviceID != devB {
			t.Fatalf("ResolveByPlaintext(B) device = %q, want %q", deviceID, devB)
		}
	})

	t.Run("presentation variants are equivalent", func(t *testing.T) {
		grouped := plainA[:4] + "-" + plainA[4:13] + "-" + plainA[13:] + "-"
		state, keyID, deviceID, err := svc.ResolveByPlaintext(ctx, grouped, itNow)
		if err != nil || keyID != idA || deviceID != devA || state != keys.StateActive {
			t.Fatalf("hyphen/lower variant = (%q,%q,%q,%v), want active/(%q,%q)/nil",
				state, keyID, deviceID, err, idA, devA)
		}
	})

	t.Run("unknown canonical plaintext is ErrNotFound", func(t *testing.T) {
		_, _, _, err := svc.ResolveByPlaintext(ctx, "BBBB"+plainA[4:], itNow)
		if !errors.Is(err, keys.ErrNotFound) {
			t.Fatalf("unknown plaintext err = %v, want ErrNotFound", err)
		}
		cands, err := svc.PrefixCandidates(ctx, "BBBB"+plainA[4:])
		if err != nil || len(cands) != 0 {
			t.Fatalf("unknown prefix candidates = (%v,%v), want empty/nil", cands, err)
		}
	})
}

// TestResolveGlobalTerminalStates 同一行按 State() 优先级依次构造 expired → used →
// revoked：哨兵逐级切换且 deviceID 恒填充（HTTP 层 receiver 维失败计数依赖归属）。
func TestResolveGlobalTerminalStates(t *testing.T) {
	svc, pool := newService(t)
	ctx := context.Background()
	dev := itDevice(t, pool)
	plain, _ := samePrefixKey(t, svc, pool, dev, "BBBB")

	exec := func(sql string, args ...any) {
		t.Helper()
		if _, err := pool.Exec(ctx, sql, args...); err != nil {
			t.Fatalf("exec %q: %v", sql, err)
		}
	}
	// 行由 samePrefixKey 以 created_at=itNow 插入；expires_at 原 NeverExpires
	exec(`UPDATE receive_keys SET expires_at = $1 WHERE device_id = $2`, itNow.Add(-time.Second), dev)
	if _, _, _, err := svc.ResolveByPlaintext(ctx, plain, itNow); !errors.Is(err, keys.ErrExpired) {
		t.Fatalf("expired err = %v, want ErrExpired", err)
	}
	exec(`UPDATE receive_keys SET used_at = $1 WHERE device_id = $2`, itNow, dev) // used 优先于 expired
	if _, _, _, err := svc.ResolveByPlaintext(ctx, plain, itNow); !errors.Is(err, keys.ErrUsed) {
		t.Fatalf("used err = %v, want ErrUsed", err)
	}
	exec(`UPDATE receive_keys SET revoked_at = $1 WHERE device_id = $2`, itNow, dev) // revoked 最高优先
	state, _, deviceID, err := svc.ResolveByPlaintext(ctx, plain, itNow)
	if !errors.Is(err, keys.ErrRevoked) || deviceID != dev || state != keys.StateRevoked {
		t.Fatalf("revoked = (%q,%q,%v), want revoked/%s/ErrRevoked", state, deviceID, err, dev)
	}
}
