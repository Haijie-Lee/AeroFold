//go:build integration

// tus Service 集成测试（plan §9 Task 2 单测枚举的真库半边）：状态门矩阵 52 格
// 全表、偏移对账、累计超 size 413、复创重置（Q13）、三方 404 面。DATABASE_URL
// 未设时 skip——CI integration job 真跑（判例同 session/diag 集成测试）。
// seed 策略 = §9 逐字：13 态造数走直 SQL 写 sessions.state（测试是状态的搬运工
// 不是边巡演）；前置数据链 = devices → receive_keys → sessions → files 直插。
package tus_test

import (
	"bytes"
	"context"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"errors"
	"os"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/files"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
	"github.com/Haijie-Lee/AeroFold/server/internal/tus"
)

// itNow 全部测试的注入时钟原点（created_at/last_activity_at 落此值——零 sleep）。
var itNow = time.Date(2026, 9, 22, 12, 0, 0, 0, time.UTC)

// newTus 组装真实 PG 依赖的 tus.Service（Migrate 幂等可重复执行）。
func newTus(t *testing.T) (*tus.Service, *store.Pool) {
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
	// files.Service 无构造函数（struct 直构判例——session 集成测试同式）
	return tus.NewService(pool, &files.Service{DB: pool}), pool
}

// itDevice 插入一台测试设备（session 集成 fixture 同构；public_key UNIQUE → 随机 32B）。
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
		`INSERT INTO devices (device_id, public_key, fingerprint, platform, name) VALUES ($1, $2, $3, 'test', 'tus-it')`,
		deviceID, keyRaw, hex.EncodeToString(fp[:])); err != nil {
		t.Fatalf("insert device: %v", err)
	}
	// 清理注册（LIFO 晚执行）：files/sessions/receive_keys 的依赖行先于本清理删
	t.Cleanup(func() {
		if _, err := pool.Exec(ctx, `DELETE FROM devices WHERE device_id = $1`, deviceID); err != nil {
			t.Errorf("cleanup device %s: %v", deviceID, err)
		}
	})
	return deviceID
}

// itKey 插入 fixed 密钥 fixture 供 sessions.key_id 外键（session 集成 fixture 同构）。
func itKey(t *testing.T, pool *store.Pool, deviceID string) string {
	t.Helper()
	raw := make([]byte, 16)
	if _, err := rand.Read(raw); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	keyID := "key_" + base64.RawURLEncoding.EncodeToString(raw)
	if _, err := pool.Exec(context.Background(),
		`INSERT INTO receive_keys (key_id, device_id, type, key_hash, prefix, ttl_seconds, created_at, expires_at)
		 VALUES ($1, $2, 'fixed', 'tus-it-hash', 'TEST', 0, $3, $4)`,
		keyID, deviceID, itNow, itNow.Add(24*time.Hour)); err != nil {
		t.Fatalf("insert key: %v", err)
	}
	t.Cleanup(func() {
		if _, err := pool.Exec(context.Background(), `DELETE FROM receive_keys WHERE key_id = $1`, keyID); err != nil {
			t.Errorf("cleanup key %s: %v", keyID, err)
		}
	})
	return keyID
}

// itSession 直插指定 state 的会话行（§9 seed 策略：状态机边不约束直写）。
func itSession(t *testing.T, pool *store.Pool, sender, receiver, keyID, state string) string {
	t.Helper()
	idRaw := make([]byte, 16)
	if _, err := rand.Read(idRaw); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	sessionID := "sess_" + base64.RawURLEncoding.EncodeToString(idRaw)
	if _, err := pool.Exec(context.Background(),
		`INSERT INTO sessions (session_id, sender_device_id, receiver_device_id, key_id, key_type, state, total_bytes, created_at, last_activity_at)
		 VALUES ($1, $2, $3, $4, 'fixed', $5, 1000, $6, $6)`,
		sessionID, sender, receiver, keyID, state, itNow); err != nil {
		t.Fatalf("insert session(state=%s): %v", state, err)
	}
	t.Cleanup(func() {
		if _, err := pool.Exec(context.Background(), `DELETE FROM sessions WHERE session_id = $1`, sessionID); err != nil {
			t.Errorf("cleanup session %s: %v", sessionID, err)
		}
	})
	return sessionID
}

// itFile 直插指定 state/size 的 files 行（transferred_bytes/upload_id 靠列默认与 NULL）。
func itFile(t *testing.T, pool *store.Pool, sessionID string, size int64, state string) string {
	t.Helper()
	idRaw := make([]byte, 16)
	if _, err := rand.Read(idRaw); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	fileID := "file_" + base64.RawURLEncoding.EncodeToString(idRaw)
	if _, err := pool.Exec(context.Background(),
		`INSERT INTO files (file_id, session_id, rel_path, size, state) VALUES ($1, $2, 'tus-it.bin', $3, $4)`,
		fileID, sessionID, size, state); err != nil {
		t.Fatalf("insert file(state=%s): %v", state, err)
	}
	t.Cleanup(func() {
		if _, err := pool.Exec(context.Background(), `DELETE FROM files WHERE file_id = $1`, fileID); err != nil {
			t.Errorf("cleanup file %s: %v", fileID, err)
		}
	})
	return fileID
}

// itBind 直插绑定（矩阵/负例 seed 用——Create 要求 session transferring，其余态
// 的 Patch/Head/Delete 格无法经真实 Create 造出已绑定前置，直写 upload_id 同理）。
func itBind(t *testing.T, pool *store.Pool, fileID string) string {
	t.Helper()
	uploadID, err := tus.NewID()
	if err != nil {
		t.Fatalf("NewID: %v", err)
	}
	if _, err := pool.Exec(context.Background(),
		`UPDATE files SET upload_id = $2 WHERE file_id = $1`, fileID, uploadID); err != nil {
		t.Fatalf("bind upload: %v", err)
	}
	return uploadID
}

// itFileRow 读回文件行的 (upload_id, state, transferred_bytes)（副作用断言面）。
func itFileRow(t *testing.T, pool *store.Pool, fileID string) (*string, string, int64) {
	t.Helper()
	var uploadID *string
	var state string
	var transferred int64
	if err := pool.QueryRow(context.Background(),
		`SELECT upload_id, state, transferred_bytes FROM files WHERE file_id = $1`, fileID).
		Scan(&uploadID, &state, &transferred); err != nil {
		t.Fatalf("query file %s: %v", fileID, err)
	}
	return uploadID, state, transferred
}

// matrixStates §9 52 格全表的期望（与单测 TestStateGateMatrix 同表——真库面复钉：
// 纯函数格与 SQL 面格须同真，两处漂移任一即红）。true = 放行（nil err），false =
// ErrConflict（409 SESSION_STATE_CONFLICT 面）。
var matrixStates = []struct {
	name                     string
	create, patch, head, del bool
}{
	{session.StatePending, false, false, false, false},
	{session.StateAccepted, false, false, false, false},
	{session.StateRejected, false, false, false, false},
	{session.StateExpired, false, false, false, false},
	{session.StateConnecting, false, false, false, false},
	{session.StateTransferring, true, true, true, true},
	{session.StateRelayVerifying, false, false, false, false},
	{session.StateAwaitingConsent, false, false, false, false},
	{session.StatePaused, false, true, true, true},
	{session.StateVerifying, false, false, false, false},
	{session.StateCompleted, false, false, false, false},
	{session.StateFailed, false, false, false, false},
	{session.StateAbandoned, false, false, false, false},
}

// TestTusStateGateMatrix §9 52 格真库全表：每格独立 seed（操作有副作用——绑定/
// 推进/解绑互扰，一格一链零复用）。
func TestTusStateGateMatrix(t *testing.T) {
	svc, pool := newTus(t)
	ctx := context.Background()
	cells := 0
	for _, st := range matrixStates {
		for _, op := range []string{"create", "patch", "head", "delete"} {
			cells++
			t.Run(st.name+"/"+op, func(t *testing.T) {
				sender, receiver := itDevice(t, pool), itDevice(t, pool)
				keyID := itKey(t, pool, sender)
				sessID := itSession(t, pool, sender, receiver, keyID, st.name)
				fileID := itFile(t, pool, sessID, 1000, "pending")
				var uploadID string
				if op != "create" {
					uploadID = itBind(t, pool, fileID)
				}
				allowed := map[string]bool{"create": st.create, "patch": st.patch, "head": st.head, "delete": st.del}[op]
				switch op {
				case "create":
					id, err := svc.Create(ctx, sender, sessID, fileID, 1000, itNow)
					if !allowed {
						if !errors.Is(err, tus.ErrConflict) {
							t.Fatalf("Create(state=%s) err = %v, want ErrConflict", st.name, err)
						}
						return
					}
					if err != nil || len(id) != 26 {
						t.Fatalf("Create(state=%s) = (%q, %v), want upl_ 形态 id 与 nil err", st.name, id, err)
					}
					if got, _, _ := itFileRow(t, pool, fileID); got == nil || *got != id {
						t.Fatalf("Create 后 upload_id = %v, want %s（绑定落库）", got, id)
					}
				case "patch":
					_, err := svc.Patch(ctx, sender, uploadID, 0, bytes.NewReader(nil), itNow)
					if !allowed {
						if !errors.Is(err, tus.ErrConflict) {
							t.Fatalf("Patch(state=%s) err = %v, want ErrConflict", st.name, err)
						}
						return
					}
					if err != nil {
						t.Fatalf("Patch(state=%s) err = %v, want nil", st.name, err)
					}
				case "head":
					offset, length, err := svc.Head(ctx, sender, uploadID)
					if !allowed {
						if !errors.Is(err, tus.ErrConflict) {
							t.Fatalf("Head(state=%s) err = %v, want ErrConflict", st.name, err)
						}
						return
					}
					if err != nil || offset != 0 || length != 1000 {
						t.Fatalf("Head(state=%s) = (%d, %d, %v), want (0, 1000, nil)", st.name, offset, length, err)
					}
				case "delete":
					err := svc.Delete(ctx, sender, uploadID, itNow)
					if !allowed {
						if !errors.Is(err, tus.ErrConflict) {
							t.Fatalf("Delete(state=%s) err = %v, want ErrConflict", st.name, err)
						}
						return
					}
					if err != nil {
						t.Fatalf("Delete(state=%s) err = %v, want nil", st.name, err)
					}
					if got, _, _ := itFileRow(t, pool, fileID); got != nil {
						t.Fatalf("Delete 后 upload_id = %v, want nil（清绑）", got)
					}
				}
			})
		}
	}
	if cells != 52 {
		t.Fatalf("矩阵格数 = %d, want 52（13 态 × 四操作全表）", cells)
	}
}

// TestTusPatchOffsetReconcile 偏移对账（§7 Patch：reqOffset != 当前偏移 →
// ErrOffsetMismatch；相等才推进）。基准 500 非零——0 值无法区分「碰巧相等」。
func TestTusPatchOffsetReconcile(t *testing.T) {
	svc, pool := newTus(t)
	ctx := context.Background()
	sender, receiver := itDevice(t, pool), itDevice(t, pool)
	keyID := itKey(t, pool, sender)
	sessID := itSession(t, pool, sender, receiver, keyID, session.StateTransferring)
	fileID := itFile(t, pool, sessID, 1000, "pending")
	uploadID := itBind(t, pool, fileID)
	if _, err := pool.Exec(ctx, `UPDATE files SET transferred_bytes = 500 WHERE file_id = $1`, fileID); err != nil {
		t.Fatalf("seed transferred_bytes: %v", err)
	}

	for _, tc := range []struct {
		off     int64
		wantErr error
	}{
		{499, tus.ErrOffsetMismatch},
		{501, tus.ErrOffsetMismatch},
	} {
		if _, err := svc.Patch(ctx, sender, uploadID, tc.off, bytes.NewReader([]byte("ab")), itNow); !errors.Is(err, tc.wantErr) {
			t.Fatalf("Patch(offset=%d) err = %v, want ErrOffsetMismatch", tc.off, tc.wantErr)
		}
	}
	if _, _, transferred := itFileRow(t, pool, fileID); transferred != 500 {
		t.Fatalf("对账拒后 transferred_bytes = %d, want 500（负例不落表）", transferred)
	}

	n, err := svc.Patch(ctx, sender, uploadID, 500, bytes.NewReader([]byte("ab")), itNow)
	if err != nil || n != 502 {
		t.Fatalf("Patch(offset=500) = (%d, %v), want (502, nil)", n, err)
	}
	gotUpload, gotState, transferred := itFileRow(t, pool, fileID)
	if transferred != 502 || gotUpload == nil || *gotUpload != uploadID {
		t.Fatalf("对账后行 = (upload %v, %s, %d), want (%s, *, 502)", gotUpload, gotState, transferred, uploadID)
	}
	if gotState != "transferring" {
		t.Fatalf("推进后 file.state = %q, want transferring（Q13 触发点 pending→transferring）", gotState)
	}
}

// TestTusPatchExceedsSize 累计上界三格（§7 Patch：单次超/恰等/累计超——413 面
// ErrTooLarge，不落表）。body 用小数值构造，真库面免 64 MiB 巨体（LimitReader
// 两格归单测 TestReadPatchBody）。
func TestTusPatchExceedsSize(t *testing.T) {
	svc, pool := newTus(t)
	ctx := context.Background()
	sender, receiver := itDevice(t, pool), itDevice(t, pool)
	keyID := itKey(t, pool, sender)
	sessID := itSession(t, pool, sender, receiver, keyID, session.StateTransferring)
	fileID := itFile(t, pool, sessID, 100, "pending")
	uploadID := itBind(t, pool, fileID)

	// 单次超：0+101 > 100 → ErrTooLarge 且不落表
	if _, err := svc.Patch(ctx, sender, uploadID, 0, bytes.NewReader(make([]byte, 101)), itNow); !errors.Is(err, tus.ErrTooLarge) {
		t.Fatalf("Patch(101B) err = %v, want ErrTooLarge", err)
	}
	if _, _, transferred := itFileRow(t, pool, fileID); transferred != 0 {
		t.Fatalf("413 后 transferred_bytes = %d, want 0（不落表）", transferred)
	}

	// 恰等：0+100 == 100 → 合法（谓词严格大于）
	if n, err := svc.Patch(ctx, sender, uploadID, 0, bytes.NewReader(make([]byte, 100)), itNow); err != nil || n != 100 {
		t.Fatalf("Patch(100B) = (%d, %v), want (100, nil)", n, err)
	}

	// 累计超：100+1 > 100 → ErrTooLarge 且保持 100
	if _, err := svc.Patch(ctx, sender, uploadID, 100, bytes.NewReader(make([]byte, 1)), itNow); !errors.Is(err, tus.ErrTooLarge) {
		t.Fatalf("Patch(累计 +1) err = %v, want ErrTooLarge", err)
	}
	if _, _, transferred := itFileRow(t, pool, fileID); transferred != 100 {
		t.Fatalf("累计 413 后 transferred_bytes = %d, want 100（不落表）", transferred)
	}
}

// TestTusRecreateResetsOffset 复创重置全链（Q13）：Create→Patch(300)→DELETE
// （upload_id 置 NULL，file.state 不动、transferred_bytes 不清）→复创（同 UPDATE
// 置 transferred_bytes=0）→复 Patch 从 0 对账。
func TestTusRecreateResetsOffset(t *testing.T) {
	svc, pool := newTus(t)
	ctx := context.Background()
	sender, receiver := itDevice(t, pool), itDevice(t, pool)
	keyID := itKey(t, pool, sender)
	sessID := itSession(t, pool, sender, receiver, keyID, session.StateTransferring)
	fileID := itFile(t, pool, sessID, 1000, "pending")

	id1, err := svc.Create(ctx, sender, sessID, fileID, 1000, itNow)
	if err != nil {
		t.Fatalf("Create#1: %v", err)
	}
	if n, err := svc.Patch(ctx, sender, id1, 0, bytes.NewReader(make([]byte, 300)), itNow); err != nil || n != 300 {
		t.Fatalf("Patch#1 = (%d, %v), want (300, nil)", n, err)
	}
	gotUpload, gotState, transferred := itFileRow(t, pool, fileID)
	if gotUpload == nil || *gotUpload != id1 || gotState != "transferring" || transferred != 300 {
		t.Fatalf("Patch#1 后行 = (%v, %s, %d), want (%s, transferring, 300)", gotUpload, gotState, transferred, id1)
	}

	if err := svc.Delete(ctx, sender, id1, itNow); err != nil {
		t.Fatalf("Delete: %v", err)
	}
	gotUpload, gotState, transferred = itFileRow(t, pool, fileID)
	if gotUpload != nil || gotState != "transferring" || transferred != 300 {
		t.Fatalf("Delete 后行 = (%v, %s, %d), want (nil, transferring, 300)——Q13 不清偏移不动状态", gotUpload, gotState, transferred)
	}

	// 复创：upload 已清 → 门放行；SetUploadIDAndReset 同 UPDATE 置 0
	id2, err := svc.Create(ctx, sender, sessID, fileID, 1000, itNow)
	if err != nil {
		t.Fatalf("Create#2（复创）: %v", err)
	}
	if id2 == id1 {
		t.Fatalf("复创 id = %s 与旧 id 相同——NewID 随机源失效", id2)
	}
	gotUpload, gotState, transferred = itFileRow(t, pool, fileID)
	if gotUpload == nil || *gotUpload != id2 || gotState != "transferring" || transferred != 0 {
		t.Fatalf("复创后行 = (upload %v, state %s, transferred %d), want (%s, transferring, 0)——复创重置且 Create 不动 state（Q13）", gotUpload, gotState, transferred, id2)
	}
	if n, err := svc.Patch(ctx, sender, id2, 0, bytes.NewReader(make([]byte, 5)), itNow); err != nil || n != 5 {
		t.Fatalf("复 Patch = (%d, %v), want (5, nil)——复创后从 0 对账", n, err)
	}
	// 复 Patch 后 post-state 行态钉：CASE ELSE 幂等保持 transferring + 复创从 0 对账落库
	if gotUpload, gotState, transferred = itFileRow(t, pool, fileID); gotState != "transferring" || transferred != 5 {
		t.Fatalf("复 Patch 后行 = (state %s, transferred %d), want (transferring, 5)", gotState, transferred)
	}
}

// TestTusCreateConflictFaces Create 的 409 四源 + 400 面逐格（§4.1/§7 逐字）：
// size 不一致/已绑定/file.state 终态（verifying、completed 格）/size 恰等放行格、
// session_id 错配 → ErrValidation。
func TestTusCreateConflictFaces(t *testing.T) {
	svc, pool := newTus(t)
	ctx := context.Background()
	sender, receiver := itDevice(t, pool), itDevice(t, pool)
	keyID := itKey(t, pool, sender)
	sessID := itSession(t, pool, sender, receiver, keyID, session.StateTransferring)

	// session_id 错配（file 属 sessA，报 sessB）→ 400 面 ErrValidation
	fileA := itFile(t, pool, sessID, 1000, "pending")
	if _, err := svc.Create(ctx, sender, "sess_other", fileA, 1000, itNow); !errors.Is(err, tus.ErrValidation) {
		t.Fatalf("Create(session 错配) err = %v, want ErrValidation", err)
	}
	// size 不一致 → 409
	if _, err := svc.Create(ctx, sender, sessID, fileA, 999, itNow); !errors.Is(err, tus.ErrConflict) {
		t.Fatalf("Create(size 999≠1000) err = %v, want ErrConflict", err)
	}
	// file.state 门：verifying/completed 禁复创（防终态文件计量被清零——plan §7）
	fileVerifying := itFile(t, pool, sessID, 1000, "verifying")
	if _, err := svc.Create(ctx, sender, sessID, fileVerifying, 1000, itNow); !errors.Is(err, tus.ErrConflict) {
		t.Fatalf("Create(file.state=verifying) err = %v, want ErrConflict", err)
	}
	fileCompleted := itFile(t, pool, sessID, 1000, "completed")
	if _, err := svc.Create(ctx, sender, sessID, fileCompleted, 1000, itNow); !errors.Is(err, tus.ErrConflict) {
		t.Fatalf("Create(file.state=completed) err = %v, want ErrConflict", err)
	}
	// 幂等 409：已绑定文件再 Create（size 恰等格先放行造出绑定）
	if _, err := svc.Create(ctx, sender, sessID, fileA, 1000, itNow); err != nil {
		t.Fatalf("Create(恰等放行格): %v", err)
	}
	if _, err := svc.Create(ctx, sender, sessID, fileA, 1000, itNow); !errors.Is(err, tus.ErrConflict) {
		t.Fatalf("Create(已绑定) err = %v, want ErrConflict", err)
	}
}

// TestTusPartyFaces 三方 404 面逐格（§9：sender/receiver/无关三方 × 四操作）：
// Create/Patch sender 专属（receiver/third → ErrNotFound 不泄露存在性）；
// Head/Delete 双当事方（receiver 放行、third → ErrNotFound）；无主 upload 与
// 无主 file 同归 ErrNotFound。
func TestTusPartyFaces(t *testing.T) {
	svc, pool := newTus(t)
	ctx := context.Background()
	sender, receiver, third := itDevice(t, pool), itDevice(t, pool), itDevice(t, pool)
	keyID := itKey(t, pool, sender)
	sessID := itSession(t, pool, sender, receiver, keyID, session.StateTransferring)
	fileID := itFile(t, pool, sessID, 1000, "pending")
	uploadID := itBind(t, pool, fileID)

	// Create：receiver/third → 404 面（receiver 过 ByIDForParty 被 sender 比对拒，
	// third 过不了 ByIDForParty——两路同归 ErrNotFound）
	if _, err := svc.Create(ctx, receiver, sessID, fileID, 1000, itNow); !errors.Is(err, tus.ErrNotFound) {
		t.Fatalf("Create(by receiver) err = %v, want ErrNotFound", err)
	}
	if _, err := svc.Create(ctx, third, sessID, fileID, 1000, itNow); !errors.Is(err, tus.ErrNotFound) {
		t.Fatalf("Create(by third) err = %v, want ErrNotFound", err)
	}
	// 无主 file → 404 面
	if _, err := svc.Create(ctx, sender, sessID, "file_nosuch000000000000000000", 1000, itNow); !errors.Is(err, tus.ErrNotFound) {
		t.Fatalf("Create(无主 file) err = %v, want ErrNotFound", err)
	}

	// Patch：receiver/third → 404 面（sender 专属）
	if _, err := svc.Patch(ctx, receiver, uploadID, 0, bytes.NewReader(nil), itNow); !errors.Is(err, tus.ErrNotFound) {
		t.Fatalf("Patch(by receiver) err = %v, want ErrNotFound", err)
	}
	if _, err := svc.Patch(ctx, third, uploadID, 0, bytes.NewReader(nil), itNow); !errors.Is(err, tus.ErrNotFound) {
		t.Fatalf("Patch(by third) err = %v, want ErrNotFound", err)
	}

	// Head：双当事方——receiver 放行；third → 404 面
	if offset, length, err := svc.Head(ctx, receiver, uploadID); err != nil || offset != 0 || length != 1000 {
		t.Fatalf("Head(by receiver) = (%d, %d, %v), want (0, 1000, nil)", offset, length, err)
	}
	if _, _, err := svc.Head(ctx, third, uploadID); !errors.Is(err, tus.ErrNotFound) {
		t.Fatalf("Head(by third) err = %v, want ErrNotFound", err)
	}

	// 无主 upload 四操作 → 404 面
	if _, err := svc.Patch(ctx, sender, "upl_nosuch000000000000000000", 0, bytes.NewReader(nil), itNow); !errors.Is(err, tus.ErrNotFound) {
		t.Fatalf("Patch(无主 upload) err = %v, want ErrNotFound", err)
	}
	if _, _, err := svc.Head(ctx, sender, "upl_nosuch000000000000000000"); !errors.Is(err, tus.ErrNotFound) {
		t.Fatalf("Head(无主 upload) err = %v, want ErrNotFound", err)
	}
	if err := svc.Delete(ctx, sender, "upl_nosuch000000000000000000", itNow); !errors.Is(err, tus.ErrNotFound) {
		t.Fatalf("Delete(无主 upload) err = %v, want ErrNotFound", err)
	}

	// Delete：receiver 放行（清绑）→ 迟到 PATCH/复操作同归 404 面（upload_id 已 NULL）
	if err := svc.Delete(ctx, receiver, uploadID, itNow); err != nil {
		t.Fatalf("Delete(by receiver): %v", err)
	}
	if _, err := svc.Patch(ctx, sender, uploadID, 0, bytes.NewReader(nil), itNow); !errors.Is(err, tus.ErrNotFound) {
		t.Fatalf("Patch(已 DELETE upload) err = %v, want ErrNotFound", err)
	}
	if _, _, err := svc.Head(ctx, sender, uploadID); !errors.Is(err, tus.ErrNotFound) {
		t.Fatalf("Head(已 DELETE upload) err = %v, want ErrNotFound", err)
	}
	if err := svc.Delete(ctx, sender, uploadID, itNow); !errors.Is(err, tus.ErrNotFound) {
		t.Fatalf("Delete(已 DELETE upload) err = %v, want ErrNotFound", err)
	}
}
