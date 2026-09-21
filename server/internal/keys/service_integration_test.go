//go:build integration

// 密钥生命周期 Service 级集成测试：需真实 PG（DATABASE_URL 未设时 skip——本地无
// PG 属预期，CI integration job 真跑）。全部用注入 now 构造时间边界，零 sleep（GC5）。
package keys_test

import (
	"context"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"errors"
	"os"
	"sync"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/keys"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// itPepper 与 httpapi 集成 fixture 同值（互不影响，仅为可读的固定测试秘密 ≥32B）。
const itPepper = "aerofold-integration-pepper-0123456789abcdef"

// itNow 为全部测试的注入时钟原点（plan Review Focus 3/4 边界以它加减构造）。
var itNow = time.Date(2026, 9, 22, 12, 0, 0, 0, time.UTC)

// newService 组装真实 PG 依赖的 Service（Migrate 幂等可重复执行）。
func newService(t *testing.T) (*keys.Service, *store.Pool) {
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
	return &keys.Service{DB: pool, Hasher: &keys.Hasher{Pepper: []byte(itPepper)}}, pool
}

// itDevice 插入一台测试设备（public_key UNIQUE → 随机 32B），cleanup 清密钥/审计链。
func itDevice(t *testing.T, pool *store.Pool) string {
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
	if _, err := pool.Exec(ctx,
		`INSERT INTO devices (device_id, public_key, fingerprint, platform, name) VALUES ($1, $2, $3, 'test', 'svc-it')`,
		deviceID, keyRaw, hex.EncodeToString(fp[:])); err != nil {
		t.Fatalf("insert device: %v", err)
	}
	t.Cleanup(func() {
		_, _ = pool.Exec(ctx, `DELETE FROM receive_keys WHERE device_id = $1`, deviceID)
		_, _ = pool.Exec(ctx, `DELETE FROM key_audit_log WHERE actor_device_id = $1`, deviceID)
		_, _ = pool.Exec(ctx, `DELETE FROM devices WHERE device_id = $1`, deviceID)
	})
	return deviceID
}

// auditCount 统计某 key 的审计行数（brief：每操作后 count 成对断言）。
func auditCount(t *testing.T, pool *store.Pool, keyID string) int {
	t.Helper()
	var n int
	if err := pool.QueryRow(context.Background(),
		`SELECT count(*) FROM key_audit_log WHERE key_id = $1`, keyID).Scan(&n); err != nil {
		t.Fatalf("audit count: %v", err)
	}
	return n
}

// auditActions 返回某 key 的审计 action 序列（按 seq）。
func auditActions(t *testing.T, pool *store.Pool, keyID string) []string {
	t.Helper()
	rows, err := pool.Query(context.Background(),
		`SELECT action FROM key_audit_log WHERE key_id = $1 ORDER BY seq`, keyID)
	if err != nil {
		t.Fatalf("audit actions: %v", err)
	}
	defer rows.Close()
	var out []string
	for rows.Next() {
		var a string
		if err := rows.Scan(&a); err != nil {
			t.Fatalf("scan action: %v", err)
		}
		out = append(out, a)
	}
	if err := rows.Err(); err != nil {
		t.Fatalf("rows: %v", err)
	}
	return out
}

// mustCreate 便捷签发；meta 用零值（Service 不校验 meta 内容）。
func mustCreate(t *testing.T, svc *keys.Service, deviceID, typ string, ttl int, now time.Time) (string, string) {
	t.Helper()
	plaintext, id, err := svc.Create(context.Background(), deviceID, typ, ttl, now, keys.ActorMeta{})
	if err != nil {
		t.Fatalf("Create(%s): %v", typ, err)
	}
	return plaintext, id
}

// TestCreateShapes 固定 26 字符（16B=128 位熵零填充）/临时 8 字符（40 位恰满）、
// key_id 形态 key_+22、plaintext 即 canonical 裸串（可直接 VerifyPlaintext）。
func TestCreateShapes(t *testing.T) {
	svc, pool := newService(t)
	deviceID := itDevice(t, pool)

	fixed, fixedID := mustCreate(t, svc, deviceID, "fixed", 0, itNow)
	if len(fixed) != keys.FixedKeyChars {
		t.Errorf("fixed plaintext len = %d, want %d", len(fixed), keys.FixedKeyChars)
	}
	if len(fixedID) != len("key_")+22 || fixedID[:4] != "key_" {
		t.Errorf("fixed key_id = %q, want key_+22", fixedID)
	}
	// 形态自证：落库 expires_at 即 NeverExpires
	var expiresAt time.Time
	if err := pool.QueryRow(context.Background(),
		`SELECT expires_at FROM receive_keys WHERE key_id = $1`, fixedID).Scan(&expiresAt); err != nil {
		t.Fatalf("read fixed expires_at: %v", err)
	}
	if !expiresAt.Equal(keys.NeverExpires) {
		t.Errorf("fixed expires_at = %v, want NeverExpires %v", expiresAt, keys.NeverExpires)
	}

	temp, tempID := mustCreate(t, svc, deviceID, "temp", 600, itNow)
	if len(temp) != keys.TempKeyChars {
		t.Errorf("temp plaintext len = %d, want %d", len(temp), keys.TempKeyChars)
	}
	var tempTTL int
	if err := pool.QueryRow(context.Background(),
		`SELECT ttl_seconds, expires_at FROM receive_keys WHERE key_id = $1`, tempID).Scan(&tempTTL, &expiresAt); err != nil {
		t.Fatalf("read temp row: %v", err)
	}
	if tempTTL != 600 || !expiresAt.Equal(itNow.Add(600*time.Second)) {
		t.Errorf("temp ttl/expires = (%d, %v), want (600, %v)", tempTTL, expiresAt, itNow.Add(600*time.Second))
	}

	// 未知 type 服务层拒绝（HTTP 层已前置校验，此处防御路径兜底）
	if _, _, err := svc.Create(context.Background(), deviceID, "bogus", 0, itNow, keys.ActorMeta{}); err == nil {
		t.Error("Create(bogus) should fail")
	}
}

// TestVerifyPlaintextBoundaries brief 步骤③三例（注入 now，零 sleep）：
// expires_at == now 未过期 / expires_at < now 过期 / 宽限内 state="grace" 且 err=nil。
func TestVerifyPlaintextBoundaries(t *testing.T) {
	svc, pool := newService(t)
	deviceID := itDevice(t, pool)

	// expires_at == now：temp ttl=600 于 t0 签发 → 在 t0+600 恰好未过期（严格 <）
	temp, tempID := mustCreate(t, svc, deviceID, "temp", 600, itNow)
	state, keyID, err := svc.VerifyPlaintext(context.Background(), deviceID, temp, itNow.Add(600*time.Second))
	if err != nil || state != keys.StateActive || keyID != tempID {
		t.Errorf("at expires_at==now: state=%q keyID=%q err=%v, want (active, %q, nil)", state, keyID, err, tempID)
	}
	// expires_at < now：+601s → 过期
	state, _, err = svc.VerifyPlaintext(context.Background(), deviceID, temp, itNow.Add(601*time.Second))
	if !errors.Is(err, keys.ErrExpired) || state != keys.StateExpired {
		t.Errorf("past expiry: state=%q err=%v, want (expired, ErrExpired)", state, err)
	}

	// 宽限内：rotate fixed（非立即）→ 旧明文在 [t0, t0+120s] 内 state=grace、err=nil
	//（fixed expires_at=NeverExpires 恒不 expired，宽限态可达）
	oldPlain, oldID := mustCreate(t, svc, deviceID, "fixed", 0, itNow)
	if _, _, err := svc.Rotate(context.Background(), deviceID, oldID, false, itNow, keys.ActorMeta{}); err != nil {
		t.Fatalf("Rotate: %v", err)
	}
	state, keyID, err = svc.VerifyPlaintext(context.Background(), deviceID, oldPlain, itNow.Add(keys.GracePeriod))
	if err != nil || state != keys.StateGrace || keyID != oldID {
		t.Errorf("in grace at boundary: state=%q keyID=%q err=%v, want (grace, %q, nil)", state, keyID, err, oldID)
	}

	// R-STATE-GRACE：宽限滑出 1s → 派生 revoked（不回落 active），Verify/Consume 双拒
	slidAt := itNow.Add(keys.GracePeriod).Add(time.Second)
	state, _, err = svc.VerifyPlaintext(context.Background(), deviceID, oldPlain, slidAt)
	if !errors.Is(err, keys.ErrRevoked) || state != keys.StateRevoked {
		t.Errorf("past grace: state=%q err=%v, want (revoked, ErrRevoked)", state, err)
	}
	if _, _, err := svc.Consume(context.Background(), deviceID, oldPlain, slidAt, keys.ActorMeta{}); !errors.Is(err, keys.ErrRevoked) {
		t.Errorf("consume past grace err = %v, want ErrRevoked", err)
	}

	// 宽限内旧明文可消费（轮换交接语义：接收端用旧钥收尾；注入时钟早于滑出点）
	state, keyID, err = svc.Consume(context.Background(), deviceID, oldPlain, itNow.Add(60*time.Second), keys.ActorMeta{})
	if err != nil || state != keys.StateGrace || keyID != oldID {
		t.Errorf("consume in grace: state=%q keyID=%q err=%v, want (grace, %q, nil)", state, keyID, err, oldID)
	}

	// 明文形态坏 → ErrNotFound（不泄露原因差异）
	if _, _, err := svc.VerifyPlaintext(context.Background(), deviceID, "U-BOGUS", itNow); !errors.Is(err, keys.ErrNotFound) {
		t.Errorf("bogus plaintext err = %v, want ErrNotFound", err)
	}
}

// TestConsumeDoubleSpend 并发双花（Review Focus 4）：两 goroutine 同时 Consume
// 同一 temp，条件 UPDATE 恰一成功——恰一 err=nil 一 err=ErrUsed（-race 下运行）。
func TestConsumeDoubleSpend(t *testing.T) {
	svc, _ := newService(t)
	deviceID := itDevice(t, svc.DB)
	plaintext, keyID := mustCreate(t, svc, deviceID, "temp", 600, itNow)

	const racers = 2
	type result struct {
		state, id string
		err       error
	}
	results := make(chan result, racers)
	var start sync.WaitGroup
	start.Add(1)
	for i := 0; i < racers; i++ {
		go func() {
			start.Wait() // 同一 now 同时开跑，逼出真并发竞争
			state, id, err := svc.Consume(context.Background(), deviceID, plaintext, itNow, keys.ActorMeta{})
			results <- result{state, id, err}
		}()
	}
	start.Done()
	wins, losses := 0, 0
	for i := 0; i < racers; i++ {
		r := <-results
		switch {
		case r.err == nil:
			wins++
			if r.state != keys.StateActive || r.id != keyID {
				t.Errorf("winner: state=%q id=%q, want (active, %q)", r.state, r.id, keyID)
			}
		case errors.Is(r.err, keys.ErrUsed):
			losses++
			if r.state != keys.StateUsed || r.id != keyID {
				t.Errorf("loser: state=%q id=%q, want (used, %q)", r.state, r.id, keyID)
			}
		default:
			t.Fatalf("unexpected error: %v", r.err)
		}
	}
	if wins != 1 || losses != 1 {
		t.Fatalf("double spend outcome = (%d wins, %d losses), want exactly (1, 1)", wins, losses)
	}
}

// TestAuditRowPerOperation brief 步骤③：audit 行数 = 操作数（每操作后 count 成对断言）；
// Consume 成败皆记（裁定），result=派生态；VerifyPlaintext 只读不记。
func TestAuditRowPerOperation(t *testing.T) {
	svc, pool := newService(t)
	deviceID := itDevice(t, pool)

	plaintext, keyID := mustCreate(t, svc, deviceID, "temp", 600, itNow)
	if got := auditCount(t, pool, keyID); got != 1 {
		t.Fatalf("after create audit rows = %d, want 1", got)
	}

	// 只读校验不产生审计行
	if _, _, err := svc.VerifyPlaintext(context.Background(), deviceID, plaintext, itNow); err != nil {
		t.Fatalf("VerifyPlaintext: %v", err)
	}
	if got := auditCount(t, pool, keyID); got != 1 {
		t.Fatalf("after verify audit rows = %d, want still 1", got)
	}

	// 消耗成功 +1
	if _, _, err := svc.Consume(context.Background(), deviceID, plaintext, itNow, keys.ActorMeta{}); err != nil {
		t.Fatalf("Consume: %v", err)
	}
	if got := auditCount(t, pool, keyID); got != 2 {
		t.Fatalf("after consume audit rows = %d, want 2", got)
	}

	// 重复消耗失败 +1（result=used，成败皆记）
	_, _, err := svc.Consume(context.Background(), deviceID, plaintext, itNow, keys.ActorMeta{})
	if !errors.Is(err, keys.ErrUsed) {
		t.Fatalf("re-consume err = %v, want ErrUsed", err)
	}
	if got := auditCount(t, pool, keyID); got != 3 {
		t.Fatalf("after failed consume audit rows = %d, want 3", got)
	}
	if acts := auditActions(t, pool, keyID); len(acts) != 3 || acts[0] != "create" || acts[1] != "consume" || acts[2] != "consume" {
		t.Errorf("actions = %v, want [create consume consume]", acts)
	}
}

// TestRotateAndRevokeAudit 旧 key 不存在 → ErrNotFound；rotate（grace）与
// rotate_immediate 的 action 字面值；审计主体挂被轮换的旧 key_id；revoke 计数。
func TestRotateAndRevokeAudit(t *testing.T) {
	svc, pool := newService(t)
	deviceID := itDevice(t, pool)

	if _, _, err := svc.Rotate(context.Background(), deviceID, "key_missing000000000000", false, itNow, keys.ActorMeta{}); !errors.Is(err, keys.ErrNotFound) {
		t.Fatalf("rotate missing err = %v, want ErrNotFound", err)
	}
	if err := svc.Revoke(context.Background(), deviceID, "key_missing000000000000", itNow, keys.ActorMeta{}); !errors.Is(err, keys.ErrNotFound) {
		t.Fatalf("revoke missing err = %v, want ErrNotFound", err)
	}

	// 宽限轮换：审计挂旧 key（action=rotate），新 key 无审计行
	oldPlain, oldID := mustCreate(t, svc, deviceID, "fixed", 0, itNow)
	newPlain, newID, err := svc.Rotate(context.Background(), deviceID, oldID, false, itNow, keys.ActorMeta{})
	if err != nil {
		t.Fatalf("Rotate: %v", err)
	}
	if newPlain == oldPlain || newID == oldID {
		t.Error("rotate must mint fresh plaintext and key_id")
	}
	if got := auditCount(t, pool, oldID); got != 2 { // create + rotate
		t.Errorf("old key audit rows = %d, want 2", got)
	}
	if got := auditCount(t, pool, newID); got != 0 {
		t.Errorf("new key audit rows = %d, want 0", got)
	}
	if acts := auditActions(t, pool, oldID); len(acts) != 2 || acts[1] != "rotate" {
		t.Errorf("old key actions = %v, want [create rotate]", acts)
	}

	// 立即轮换：action=rotate_immediate，旧行 revoked
	plain2, id2 := mustCreate(t, svc, deviceID, "fixed", 0, itNow)
	if _, _, err := svc.Rotate(context.Background(), deviceID, id2, true, itNow, keys.ActorMeta{}); err != nil {
		t.Fatalf("Rotate immediate: %v", err)
	}
	if acts := auditActions(t, pool, id2); len(acts) != 2 || acts[1] != "rotate_immediate" {
		t.Errorf("immediate actions = %v, want [create rotate_immediate]", acts)
	}
	if state, _, err := svc.VerifyPlaintext(context.Background(), deviceID, plain2, itNow); !errors.Is(err, keys.ErrRevoked) || state != keys.StateRevoked {
		t.Errorf("immediate old state=%q err=%v, want (revoked, ErrRevoked)", state, err)
	}

	// 撤销：+1 行；再撤销 → ErrRevoked（不加行）
	_, id3 := mustCreate(t, svc, deviceID, "fixed", 0, itNow)
	if err := svc.Revoke(context.Background(), deviceID, id3, itNow, keys.ActorMeta{}); err != nil {
		t.Fatalf("Revoke: %v", err)
	}
	if got := auditCount(t, pool, id3); got != 2 {
		t.Errorf("revoked key audit rows = %d, want 2", got)
	}
	if err := svc.Revoke(context.Background(), deviceID, id3, itNow, keys.ActorMeta{}); !errors.Is(err, keys.ErrRevoked) {
		t.Errorf("re-revoke err = %v, want ErrRevoked", err)
	}
	if got := auditCount(t, pool, id3); got != 2 {
		t.Errorf("re-revoke added audit rows, want still 2")
	}
}

// TestSlotLimitOccupancy 槽位口径（brief 逐字 + R-STATE-GRACE/R-ROTATE-SLOT-EXEMPT
// 裁定）：active + 窗口内 grace 占位；used/revoked/宽限滑出 不占位；第 6 把占位
// fixed → ErrSlotLimit；Rotate 不做槽位校验（替换语义）。
// 本测试为共享状态序列：每步内联台账标注「占位键 → 计数 → 期望断言」，改动任何
// 一步必须端到端重推后续计数（闸门：count(revoked_at IS NULL AND used_at IS NULL
// AND (grace_expires_at IS NULL OR grace_expires_at >= $now)) >= 5 → 拒）。
func TestSlotLimitOccupancy(t *testing.T) {
	svc, _ := newService(t)
	deviceID := itDevice(t, svc.DB)

	// 台账[1]：签发 F0..F4 @itNow → 占位 F0-F4 = 5（明文自持，哈希单向不可回读）
	ids := make([]string, 0, keys.FixedKeyMaxSlots)
	plains := make([]string, 0, keys.FixedKeyMaxSlots)
	for i := 0; i < keys.FixedKeyMaxSlots; i++ {
		plain, id := mustCreate(t, svc, deviceID, "fixed", 0, itNow)
		ids, plains = append(ids, id), append(plains, plain)
	}
	// 台账[2]：Create @itNow，占位仍 F0-F4 = 5 → 拒
	if _, _, err := svc.Create(context.Background(), deviceID, "fixed", 0, itNow, keys.ActorMeta{}); !errors.Is(err, keys.ErrSlotLimit) {
		t.Fatalf("6th fixed err = %v, want ErrSlotLimit", err)
	}

	// 台账[3]：Consume P0 @itNow → F0 used 不占位，占位 F1-F4 = 4
	if _, _, err := svc.Consume(context.Background(), deviceID, plains[0], itNow, keys.ActorMeta{}); err != nil {
		t.Fatalf("Consume: %v", err)
	}
	// 台账[4]：Create A @itNow，占位 4 < 5 → 成功 → 占位 F1-F4+A = 5
	_, aID, err := svc.Create(context.Background(), deviceID, "fixed", 0, itNow, keys.ActorMeta{})
	if err != nil {
		t.Fatalf("create after consume should succeed: %v", err)
	}
	// 台账[5]：Create @itNow，占位仍 5 → 拒
	if _, _, err := svc.Create(context.Background(), deviceID, "fixed", 0, itNow, keys.ActorMeta{}); !errors.Is(err, keys.ErrSlotLimit) {
		t.Fatalf("should be at limit again, err = %v", err)
	}

	// 台账[6]：宽限轮换 F1（R-ROTATE-SLOT-EXEMPT：Rotate 不校验槽位）@itNow →
	// 占位 F1(窗口内 grace)+F2-F4+A+B = 6
	_, bID, err := svc.Rotate(context.Background(), deviceID, ids[1], false, itNow, keys.ActorMeta{})
	if err != nil {
		t.Fatalf("Rotate grace: %v", err)
	}
	// 台账[7]：Revoke A @itNow → A 退出占位，占位 F1(grace)+F2-F4+B = 5
	if err := svc.Revoke(context.Background(), deviceID, aID, itNow, keys.ActorMeta{}); err != nil {
		t.Fatalf("Revoke A: %v", err)
	}
	// 台账[8]：Create @itNow，含窗口内 grace 恰 5 → 拒（grace 占位实证）
	if _, _, err := svc.Create(context.Background(), deviceID, "fixed", 0, itNow, keys.ActorMeta{}); !errors.Is(err, keys.ErrSlotLimit) {
		t.Errorf("in-window grace must occupy a slot (5 occupied incl grace), err = %v", err)
	}

	// 台账[9]：VerifyPlaintext @slidAt（滑出 1s）→ F1 派生 revoked → (revoked, ErrRevoked)
	slidAt := itNow.Add(keys.GracePeriod).Add(time.Second)
	if state, _, err := svc.VerifyPlaintext(context.Background(), deviceID, plains[1], slidAt); !errors.Is(err, keys.ErrRevoked) || state != keys.StateRevoked {
		t.Errorf("slid grace verify: state=%q err=%v, want (revoked, ErrRevoked)", state, err)
	}
	// 台账[10]：Create @slidAt，F1 滑出 + A revoked 退出 → 占位 F2-F4+B = 4 →
	// 成功（滑出腾位实证）
	if _, _, err := svc.Create(context.Background(), deviceID, "fixed", 0, slidAt, keys.ActorMeta{}); err != nil {
		t.Errorf("slid grace must free a slot (4 occupied), err = %v", err)
	}

	// 台账[11]：Revoke B @slidAt → 占位 F2-F4+C = 4（@slidAt：F1 滑出、F0 used、
	// A/B revoked 均排除；C 为台账[10] 新行）
	if err := svc.Revoke(context.Background(), deviceID, bID, slidAt, keys.ActorMeta{}); err != nil {
		t.Fatalf("Revoke B: %v", err)
	}
	// 台账[12]：Create @slidAt，占位 4 < 5 → 成功（revoked 腾位实证，直接路径）
	if _, _, err := svc.Create(context.Background(), deviceID, "fixed", 0, slidAt, keys.ActorMeta{}); err != nil {
		t.Errorf("revoked must free a slot (4 occupied), err = %v", err)
	}
}

// TestListKeysetPagination 游标分页：新→旧、limit+1 探测、cursor 串联不重不漏；
// created_at 相同的行以 key_id 决胜（keyset 稳定）。
func TestListKeysetPagination(t *testing.T) {
	svc, _ := newService(t)
	deviceID := itDevice(t, svc.DB)

	// 三把 temp 用错开的三秒签发 → created_at 严格可排序
	ids := make([]string, 0, 3)
	for i := 0; i < 3; i++ {
		_, id := mustCreate(t, svc, deviceID, "temp", 600, itNow.Add(time.Duration(i)*time.Second))
		ids = append(ids, id)
	}
	page1, cursor, err := svc.List(context.Background(), deviceID, "", 2)
	if err != nil {
		t.Fatalf("List: %v", err)
	}
	if len(page1) != 2 || cursor == "" {
		t.Fatalf("page1 = %d rows cursor %q, want 2 rows + cursor", len(page1), cursor)
	}
	if page1[0].ID != ids[2] || page1[1].ID != ids[1] {
		t.Errorf("page1 order = [%s %s], want newest first [%s %s]", page1[0].ID, page1[1].ID, ids[2], ids[1])
	}
	page2, cursor2, err := svc.List(context.Background(), deviceID, cursor, 2)
	if err != nil {
		t.Fatalf("List page2: %v", err)
	}
	if len(page2) != 1 || page2[0].ID != ids[0] || cursor2 != "" {
		t.Errorf("page2 = %d rows (id %s) cursor %q, want 1 row %s empty cursor", len(page2), page2[0].ID, cursor2, ids[0])
	}

	// 损坏游标（无逗号 / 带逗号坏时间戳）：统一 ErrMalformedCursor（HTTP 层映射 400）
	for _, cur := range []string{"garbage", "not-a-time,whatever"} {
		if _, _, err := svc.List(context.Background(), deviceID, cur, 2); !errors.Is(err, keys.ErrMalformedCursor) {
			t.Errorf("cursor %q err = %v, want ErrMalformedCursor", cur, err)
		}
	}
}
