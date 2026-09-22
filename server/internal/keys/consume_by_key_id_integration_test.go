//go:build integration

// ConsumeByKeyID Service 级集成测试（plan §6 :366-369 规格；Task 6 accept 路径前置
// ——编排者裁定 A：方法入 keys 包由 Task 6 交付，测试随行）。需真实 PG（DATABASE_URL
// 未设时 skip 属预期，CI integration job 真跑）。复用 service_integration_test.go 的
// newService/itDevice/mustCreate/auditCount/auditActions；注入 now，零 sleep（GC5）。
package keys_test

import (
	"context"
	"errors"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/keys"
)

// TestConsumeByKeyIDDirect 直测（双花主路径由 Task 6 accept 集成用例覆盖）：
// 查无 → ErrNotFound（零审计副作用——无 key 行可挂，Consume「查无候选行只读拒绝」
// 同判）；成功 → used_at 落笔 + 审计 [create consume]；重复消耗 → ErrUsed 且失败
// 终态也记审计（result=used，成败皆记口径）；revoked → ErrRevoked（result=revoked）。
func TestConsumeByKeyIDDirect(t *testing.T) {
	svc, pool := newService(t)
	deviceID := itDevice(t, pool)

	// 查无此行：ErrNotFound
	if err := svc.ConsumeByKeyID(context.Background(), "key_missing000000000000", itNow, keys.ActorMeta{}); !errors.Is(err, keys.ErrNotFound) {
		t.Fatalf("missing key err = %v, want ErrNotFound", err)
	}

	// 明文即弃（按 key_id 消耗无明文参与——GC7 的测试侧侧证）
	_, keyID := mustCreate(t, svc, deviceID, "temp", 600, itNow)
	if err := svc.ConsumeByKeyID(context.Background(), keyID, itNow, keys.ActorMeta{}); err != nil {
		t.Fatalf("consume: %v", err)
	}
	var used *time.Time
	if err := pool.QueryRow(context.Background(),
		`SELECT used_at FROM receive_keys WHERE key_id = $1`, keyID).Scan(&used); err != nil {
		t.Fatalf("read used_at: %v", err)
	}
	if used == nil {
		t.Fatal("used_at = NULL, want set after ConsumeByKeyID")
	}
	if got := auditCount(t, pool, keyID); got != 2 {
		t.Fatalf("audit rows = %d, want 2 (create+consume)", got)
	}
	if acts := auditActions(t, pool, keyID); len(acts) != 2 || acts[1] != "consume" {
		t.Errorf("actions = %v, want [create consume]", acts)
	}

	// 重复消耗：ErrUsed；0 行路径的重定态结果照记审计（plan §6「result=终态」）
	if err := svc.ConsumeByKeyID(context.Background(), keyID, itNow, keys.ActorMeta{}); !errors.Is(err, keys.ErrUsed) {
		t.Fatalf("re-consume err = %v, want ErrUsed", err)
	}
	if got := auditCount(t, pool, keyID); got != 3 {
		t.Fatalf("after failed consume audit rows = %d, want 3", got)
	}

	// revoked：ErrRevoked（撤销后行仍在——审计可挂，result=revoked）
	_, rid := mustCreate(t, svc, deviceID, "fixed", 0, itNow)
	if err := svc.Revoke(context.Background(), deviceID, rid, itNow, keys.ActorMeta{}); err != nil {
		t.Fatalf("Revoke: %v", err)
	}
	if err := svc.ConsumeByKeyID(context.Background(), rid, itNow, keys.ActorMeta{}); !errors.Is(err, keys.ErrRevoked) {
		t.Fatalf("revoked consume err = %v, want ErrRevoked", err)
	}
	if acts := auditActions(t, pool, rid); len(acts) != 3 || acts[2] != "consume" {
		t.Errorf("revoked actions = %v, want [create revoke consume]", acts)
	}
}
