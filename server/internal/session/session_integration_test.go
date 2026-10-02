//go:build integration

// 会话状态机 Service 集成测试（plan Task 4 步骤⑤）：需真实 PG（DATABASE_URL 未设
// 时 skip——本地无 PG 属预期，CI integration job 真跑）。全部注入 itNow 构造时间
// 边界，零 sleep（GC5）；并发双迁移恰一成功由 -race + 断言共同钉死。
package session_test

import (
	"context"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"errors"
	"os"
	"sync"
	"testing"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/session"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// itNow 为全部测试的注入时钟原点（边界以它加减构造，零 sleep）。
var itNow = time.Date(2026, 9, 22, 12, 0, 0, 0, time.UTC)

// newService 组装真实 PG 依赖的 Service（Migrate 幂等可重复执行）。
func newService(t *testing.T) (*session.Service, *store.Pool) {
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
	return &session.Service{DB: pool}, pool
}

// itDevice 插入一台测试设备（public_key UNIQUE → 随机 32B；与 keys 集成 fixture 同构）。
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
		`INSERT INTO devices (device_id, public_key, fingerprint, platform, name) VALUES ($1, $2, $3, 'test', 'sess-it')`,
		deviceID, keyRaw, hex.EncodeToString(fp[:])); err != nil {
		t.Fatalf("insert device: %v", err)
	}
	t.Cleanup(func() {
		// sessions 先删（transfer_events 随 ON DELETE CASCADE 级联），再密钥与设备
		_, _ = pool.Exec(ctx, `DELETE FROM sessions WHERE sender_device_id = $1 OR receiver_device_id = $1`, deviceID)
		_, _ = pool.Exec(ctx, `DELETE FROM receive_keys WHERE device_id = $1`, deviceID)
		_, _ = pool.Exec(ctx, `DELETE FROM devices WHERE device_id = $1`, deviceID)
	})
	return deviceID
}

// itKey 插入 fixed 密钥 fixture 供 sessions.key_id 外键（哈希串不被 session 包校验）。
func itKey(t *testing.T, pool *store.Pool, deviceID string) string {
	t.Helper()
	raw := make([]byte, 16)
	if _, err := rand.Read(raw); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	keyID := "key_" + base64.RawURLEncoding.EncodeToString(raw)
	if _, err := pool.Exec(context.Background(),
		`INSERT INTO receive_keys (key_id, device_id, type, key_hash, prefix, ttl_seconds, created_at, expires_at)
		 VALUES ($1, $2, 'fixed', 'sess-it-hash', 'TEST', 0, $3, $4)`,
		keyID, deviceID, itNow, itNow.Add(24*time.Hour)); err != nil {
		t.Fatalf("insert key: %v", err)
	}
	return keyID
}

// itRow 读取会话行的状态与两个时间戳/暂停原因（负向断言以 NULL 判定）。
func itRow(t *testing.T, pool *store.Pool, id string) (state string, acceptedAt, endedAt *time.Time, pauseReason *string) {
	t.Helper()
	if err := pool.QueryRow(context.Background(),
		`SELECT state, accepted_at, ended_at, pause_reason FROM sessions WHERE session_id = $1`, id).
		Scan(&state, &acceptedAt, &endedAt, &pauseReason); err != nil {
		t.Fatalf("query session %s: %v", id, err)
	}
	return state, acceptedAt, endedAt, pauseReason
}

// itEvent 为 transfer_events 行投影（payload 按 A6 形状解 {from,to,reason}）。
type itEvent struct {
	id            int64
	typ, from, to string
	reason        string
}

// itEvents 返回某会话的迁移事件（按 id 升序 = 事件序）。
func itEvents(t *testing.T, pool *store.Pool, sessionID string) []itEvent {
	t.Helper()
	rows, err := pool.Query(context.Background(),
		`SELECT id, type, payload FROM transfer_events WHERE session_id = $1 ORDER BY id`, sessionID)
	if err != nil {
		t.Fatalf("query events: %v", err)
	}
	defer rows.Close()
	var out []itEvent
	for rows.Next() {
		var e itEvent
		var raw []byte
		if err := rows.Scan(&e.id, &e.typ, &raw); err != nil {
			t.Fatalf("scan event: %v", err)
		}
		var payload struct {
			From, To, Reason string
		}
		if err := json.Unmarshal(raw, &payload); err != nil {
			t.Fatalf("unmarshal payload %s: %v", raw, err)
		}
		e.from, e.to, e.reason = payload.From, payload.To, payload.Reason
		out = append(out, e)
	}
	if err := rows.Err(); err != nil {
		t.Fatalf("rows: %v", err)
	}
	return out
}

// mustCreate 建 pending 初态会话（大部分用例的公共起点）。
func mustCreate(t *testing.T, svc *session.Service, sender, receiver, keyID string) session.Record {
	t.Helper()
	rec, err := svc.Create(context.Background(), sender, receiver, keyID, "temp", session.StatePending, 100, itNow)
	if err != nil {
		t.Fatalf("Create: %v", err)
	}
	return rec
}

// mustTo 经合法路径把会话推到 to 状态（逐跳 Can 表驱动，不借 SQL 改状态）。
func mustTo(t *testing.T, svc *session.Service, rec session.Record, to string, step int) session.Record {
	t.Helper()
	next, err := svc.Transition(context.Background(), rec.ID, rec.State, to, "", "", itNow.Add(time.Duration(step)*time.Second))
	if err != nil {
		t.Fatalf("Transition %s->%s: %v", rec.State, to, err)
	}
	return next
}

// TestCreateEntries 验证两条入口边：[*] → pending 与 [*] → accepted（brief ⑤ 第 1 条），
// 以及非入口状态拒绝 + 不落行。
func TestCreateEntries(t *testing.T) {
	svc, pool := newService(t)
	sender, receiver := itDevice(t, pool), itDevice(t, pool)
	keyID := itKey(t, pool, receiver)

	rec, err := svc.Create(context.Background(), sender, receiver, keyID, "temp", session.StatePending, 42, itNow)
	if err != nil {
		t.Fatalf("Create pending: %v", err)
	}
	if rec.State != session.StatePending || rec.ID == "" ||
		!rec.CreatedAt.Equal(itNow) || !rec.LastActivityAt.Equal(itNow) {
		t.Fatalf("pending 记录不符: %+v", rec)
	}
	if state, acc, end, pause := itRow(t, pool, rec.ID); state != session.StatePending || acc != nil || end != nil || pause != nil {
		t.Fatalf("pending 行不符: state=%s acc=%v end=%v pause=%v", state, acc, end, pause)
	}

	rec2, err := svc.Create(context.Background(), sender, receiver, keyID, "fixed", session.StateAccepted, 7, itNow)
	if err != nil {
		t.Fatalf("Create accepted: %v", err)
	}
	if rec2.AcceptedAt == nil || !rec2.AcceptedAt.Equal(itNow) || rec2.EndedAt != nil {
		t.Fatalf("accepted 记录 accepted_at/ended_at 不符: %+v", rec2)
	}

	// connecting 无入口边：Create 拒绝且零新行（负向断言）
	if _, err := svc.Create(context.Background(), sender, receiver, keyID, "temp", session.StateConnecting, 1, itNow); !errors.Is(err, session.ErrTransition) {
		t.Fatalf("Create(connecting) err = %v, want ErrTransition", err)
	}
	var n int
	if err := pool.QueryRow(context.Background(),
		`SELECT count(*) FROM sessions WHERE sender_device_id = $1`, sender).Scan(&n); err != nil {
		t.Fatalf("count: %v", err)
	}
	if n != 2 {
		t.Fatalf("sessions 行数 = %d, want 2（非法初态不得落行）", n)
	}
}

// TestTransitionLegalPathAndEvents 合法全路径 + 成对事件断言（brief ⑤ 第 2/5 条）：
// 每次迁移恰一行 type='session.state' 事件，payload {from,to,reason} 逐位吻合；
// accepted_at 恰在 accepted 步写、ended_at 仅终态写、pause_reason 恢复时清空。
func TestTransitionLegalPathAndEvents(t *testing.T) {
	svc, pool := newService(t)
	sender, receiver := itDevice(t, pool), itDevice(t, pool)
	keyID := itKey(t, pool, receiver)
	rec := mustCreate(t, svc, sender, receiver, keyID)

	steps := []struct{ to, pauseReason, rejectReason string }{
		{session.StateAccepted, "", ""},
		{session.StateConnecting, "", ""},
		{session.StateTransferring, "", ""},
		{session.StatePaused, "peer_offline", ""}, // FR-4.6d 触发形态
		{session.StateTransferring, "", ""},       // 恢复：暂停原因应清空
		{session.StateVerifying, "", ""},
		{session.StateCompleted, "", ""},
	}
	cur := rec
	acceptedSeen := false
	for i, step := range steps {
		at := itNow.Add(time.Duration(i+1) * time.Second)
		next, err := svc.Transition(context.Background(), cur.ID, cur.State, step.to, step.pauseReason, step.rejectReason, at)
		if err != nil {
			t.Fatalf("Transition[%d] %s->%s: %v", i, cur.State, step.to, err)
		}
		if next.State != step.to {
			t.Fatalf("step %d state = %s, want %s", i, next.State, step.to)
		}
		if !next.LastActivityAt.Equal(at) {
			t.Fatalf("step %d last_activity_at = %v, want %v（恒写 now）", i, next.LastActivityAt, at)
		}
		state, acc, end, pause := itRow(t, pool, cur.ID)
		if state != step.to {
			t.Fatalf("step %d 行 state = %s, want %s", i, state, step.to)
		}
		if step.to == session.StateAccepted {
			acceptedSeen = true
			if acc == nil || !acc.Equal(at) {
				t.Fatalf("accepted_at = %v, want %v（仅 accepted 步写）", acc, at)
			}
		} else if !acceptedSeen && acc != nil {
			t.Fatalf("step %d accepted_at 应为 NULL（负向）, got %v", i, acc)
		}
		if i < len(steps)-1 && end != nil {
			t.Fatalf("step %d ended_at 应为 NULL（非终态负向）, got %v", i, end)
		}
		if step.to == session.StatePaused {
			if pause == nil || *pause != "peer_offline" {
				t.Fatalf("paused 步 pause_reason = %v, want peer_offline", pause)
			}
		} else if pause != nil {
			t.Fatalf("step %d pause_reason 应为 NULL, got %v", i, pause)
		}
		cur = next
	}
	if _, _, end, _ := itRow(t, pool, cur.ID); end == nil || !end.Equal(itNow.Add(7*time.Second)) {
		t.Fatalf("终态 ended_at = %v, want %v", end, itNow.Add(7*time.Second))
	}

	// 成对断言：事件行数 = 迁移次数，from/to 序列与路径逐位吻合，reason 仅暂停步非空
	events := itEvents(t, pool, cur.ID)
	if len(events) != len(steps) {
		t.Fatalf("transfer_events 行数 = %d, want %d（成对持久化）", len(events), len(steps))
	}
	from := session.StatePending
	for i, e := range events {
		if e.typ != "session.state" {
			t.Fatalf("event[%d].type = %q, want session.state", i, e.typ)
		}
		if e.from != from || e.to != steps[i].to {
			t.Fatalf("event[%d] = %s->%s, want %s->%s", i, e.from, e.to, from, steps[i].to)
		}
		wantReason := steps[i].pauseReason + steps[i].rejectReason
		if e.reason != wantReason {
			t.Fatalf("event[%d].reason = %q, want %q", i, e.reason, wantReason)
		}
		from = steps[i].to
	}
}

// TestTransitionIllegalEdge 非法边拒绝且零副作用（brief ⑤ 第 3 条）。
func TestTransitionIllegalEdge(t *testing.T) {
	svc, pool := newService(t)
	sender, receiver := itDevice(t, pool), itDevice(t, pool)
	keyID := itKey(t, pool, receiver)
	rec := mustCreate(t, svc, sender, receiver, keyID)

	cases := []struct{ from, to string }{
		{session.StatePending, session.StateFailed},  // 非法边（brief ④ 同款）
		{session.StatePending, "no_such_state"},      // 未登记状态
		{"no_such_state", session.StateAccepted},     // 未登记来源
		{session.StatePending, session.StatePending}, // 自环不在边表
	}
	for _, c := range cases {
		if _, err := svc.Transition(context.Background(), rec.ID, c.from, c.to, "", "", itNow); !errors.Is(err, session.ErrTransition) {
			t.Fatalf("Transition(%s->%s) err = %v, want ErrTransition", c.from, c.to, err)
		}
	}
	if state, _, _, _ := itRow(t, pool, rec.ID); state != session.StatePending {
		t.Fatalf("非法迁移后 state = %s, want pending（零副作用）", state)
	}
	if events := itEvents(t, pool, rec.ID); len(events) != 0 {
		t.Fatalf("非法迁移不应落事件, got %d 行", len(events))
	}

	// 终态行的边恒不存在：rejected → accepted 必拒且状态保持
	rejected := mustTo(t, svc, rec, session.StateRejected, 1)
	if _, err := svc.Transition(context.Background(), rejected.ID, session.StateRejected, session.StateAccepted, "", "", itNow); !errors.Is(err, session.ErrTransition) {
		t.Fatalf("rejected→accepted err = %v, want ErrTransition", err)
	}
	if state, _, end, _ := itRow(t, pool, rejected.ID); state != session.StateRejected || end == nil {
		t.Fatalf("终态保持不符: state=%s end=%v", state, end)
	}
}

// TestTransitionNotFound 查无会话：条件 UPDATE 0 行 → 事务内重查定态 ErrNotFound。
func TestTransitionNotFound(t *testing.T) {
	svc, pool := newService(t)
	itDevice(t, pool) // 仅保证 schema/fixture 通路
	if _, err := svc.Transition(context.Background(), "sess_does_not_exist", session.StatePending, session.StateAccepted, "", "", itNow); !errors.Is(err, session.ErrNotFound) {
		t.Fatalf("err = %v, want ErrNotFound", err)
	}
	if _, err := svc.Get(context.Background(), "sess_does_not_exist", "dev_anyone"); !errors.Is(err, session.ErrNotFound) {
		t.Fatalf("Get err = %v, want ErrNotFound", err)
	}
}

// TestGetPartyScope 当事方可读、非当事方与查无同归 ErrNotFound（不泄露存在性）。
func TestGetPartyScope(t *testing.T) {
	svc, pool := newService(t)
	sender, receiver := itDevice(t, pool), itDevice(t, pool)
	outsider := itDevice(t, pool)
	keyID := itKey(t, pool, receiver)
	rec := mustCreate(t, svc, sender, receiver, keyID)

	for _, party := range []string{sender, receiver} {
		got, err := svc.Get(context.Background(), rec.ID, party)
		if err != nil || got.ID != rec.ID {
			t.Fatalf("Get(%s) = (%+v, %v)", party, got, err)
		}
	}
	if _, err := svc.Get(context.Background(), rec.ID, outsider); !errors.Is(err, session.ErrNotFound) {
		t.Fatalf("非当事方 err = %v, want ErrNotFound", err)
	}
}

// TestGetParties 内部取数面（SEC-05 T3）：双方设备 ID 如实返回、无鉴权不过滤
// （对照 TestGetPartyScope 的当事方过滤差异）；查无 ErrNoRows 如实上抛（不映射
// ErrNotFound——内部面调用方自定语义；服务间调用，禁暴露到客户端路由）。
func TestGetParties(t *testing.T) {
	svc, pool := newService(t)
	sender, receiver := itDevice(t, pool), itDevice(t, pool)
	keyID := itKey(t, pool, receiver)
	rec := mustCreate(t, svc, sender, receiver, keyID)

	gotSender, gotReceiver, err := svc.GetParties(context.Background(), rec.ID)
	if err != nil {
		t.Fatalf("GetParties: %v", err)
	}
	if gotSender != sender || gotReceiver != receiver {
		t.Fatalf("GetParties = (%q, %q), want (%q, %q)", gotSender, gotReceiver, sender, receiver)
	}
	if _, _, err := svc.GetParties(context.Background(), rec.ID+"_missing"); !errors.Is(err, pgx.ErrNoRows) {
		t.Fatalf("查无 err = %v, want ErrNoRows 如实上抛（不映射 ErrNotFound）", err)
	}
}

// TestTransitionConcurrentExactlyOneWins 并发双迁移恰一成功（brief ⑤ 第 4 条，
// -race 下跑）：条件 UPDATE 的 state 谓词 = 乐观锁，败者 ErrConflict。
func TestTransitionConcurrentExactlyOneWins(t *testing.T) {
	svc, pool := newService(t)
	sender, receiver := itDevice(t, pool), itDevice(t, pool)
	keyID := itKey(t, pool, receiver)

	for round := 0; round < 5; round++ {
		rec := mustCreate(t, svc, sender, receiver, keyID)
		errs := make([]error, 2)
		var wg sync.WaitGroup
		for i := 0; i < 2; i++ {
			wg.Add(1)
			go func(i int) {
				defer wg.Done()
				_, errs[i] = svc.Transition(context.Background(), rec.ID, session.StatePending, session.StateAccepted, "", "", itNow)
			}(i)
		}
		wg.Wait()
		okCount, conflictCount := 0, 0
		for _, err := range errs {
			switch {
			case err == nil:
				okCount++
			case errors.Is(err, session.ErrConflict):
				conflictCount++
			default:
				t.Fatalf("round %d 意外错误: %v", round, err)
			}
		}
		if okCount != 1 || conflictCount != 1 {
			t.Fatalf("round %d: ok=%d conflict=%d, want 恰一成功一 ErrConflict", round, okCount, conflictCount)
		}
		if state, acc, _, _ := itRow(t, pool, rec.ID); state != session.StateAccepted || acc == nil {
			t.Fatalf("round %d 终态不符: state=%s acc=%v", round, state, acc)
		}
		if events := itEvents(t, pool, rec.ID); len(events) != 1 {
			t.Fatalf("round %d 事件 = %d 行, want 1（胜者独写）", round, len(events))
		}
	}
}

// TestPauseByPeerOffline 三活态宽化（FR-4.6d + 2026-10-01 P0 裁定）：该接收端
// accepted/connecting/transferring 会话全部迁 paused（accepted 断言由 F4 的「误迁」
// 反转为「被迁」——原谓词 state='transferring' 是死代码：全树无 transferring 写点，
// FR-6.15 自动续传链结构性失效），pause_reason='peer_offline'、last_activity_at=now、
// 事件 from 逐态诚实（prev_state 钉子：三会话末笔事件 from 各回各的迁前状态，禁
// 硬编码 transferring）；已 paused 与他人会话不动；幂等（二次调用零迁移零事件）。
func TestPauseByPeerOffline(t *testing.T) {
	svc, pool := newService(t)
	sender, receiver := itDevice(t, pool), itDevice(t, pool)
	otherReceiver := itDevice(t, pool)
	keyID := itKey(t, pool, receiver)
	otherKey := itKey(t, pool, otherReceiver)

	transferring := mustCreate(t, svc, sender, receiver, keyID)
	transferring = mustTo(t, svc, mustTo(t, svc, mustTo(t, svc, transferring, session.StateAccepted, 1), session.StateConnecting, 2), session.StateTransferring, 3)
	accepted := mustTo(t, svc, mustCreate(t, svc, sender, receiver, keyID), session.StateAccepted, 1)
	connecting := mustTo(t, svc, mustTo(t, svc, mustCreate(t, svc, sender, receiver, keyID), session.StateAccepted, 1), session.StateConnecting, 2)
	// 已 paused 的会话保持原原因不动（先走一次完整 暂停→恢复→再暂停 回路）
	paused := mustTo(t, svc, mustTo(t, svc, mustTo(t, svc, mustCreate(t, svc, sender, receiver, keyID), session.StateAccepted, 1), session.StateConnecting, 2), session.StateTransferring, 3)
	paused = mustTo(t, svc, paused, session.StatePaused, 4)
	resumed, err := svc.Transition(context.Background(), paused.ID, paused.State, session.StateTransferring, "", "", itNow.Add(5*time.Second))
	if err != nil {
		t.Fatalf("resume: %v", err)
	}
	paused = mustTo(t, svc, resumed, session.StatePaused, 6)
	// 另一接收端的 transferring 会话不受影响
	other := mustCreate(t, svc, sender, otherReceiver, otherKey)
	other = mustTo(t, svc, mustTo(t, svc, mustTo(t, svc, other, session.StateAccepted, 1), session.StateConnecting, 2), session.StateTransferring, 3)

	// 事件基线：迁移会话各 +1（成对），paused/other 零新增
	base := map[string]int{}
	for _, id := range []string{transferring.ID, accepted.ID, connecting.ID, paused.ID, other.ID} {
		base[id] = len(itEvents(t, pool, id))
	}

	at := itNow.Add(10 * time.Second)
	got, err := svc.PauseByPeerOffline(context.Background(), receiver, at)
	if err != nil {
		t.Fatalf("PauseByPeerOffline: %v", err)
	}
	// 返回面：恰三行（三活态各一）；返回序不契约 → 按 id 归位断言
	wantPrev := map[string]string{
		transferring.ID: session.StateTransferring,
		accepted.ID:     session.StateAccepted,
		connecting.ID:   session.StateConnecting,
	}
	if len(got) != len(wantPrev) {
		t.Fatalf("返回 %d 行 (%+v), want %d（三活态各一）", len(got), got, len(wantPrev))
	}
	for _, rec := range got {
		want, ok := wantPrev[rec.ID]
		if !ok {
			t.Fatalf("意外会话被迁移: %s", rec.ID)
		}
		if rec.State != session.StatePaused || rec.PauseReason == nil || *rec.PauseReason != "peer_offline" {
			t.Fatalf("%s 迁移结果不符: %+v", rec.ID, rec)
		}
		if !rec.LastActivityAt.Equal(at) {
			t.Fatalf("%s last_activity_at = %v, want %v（paused 保留期 Sweep 桶计时锚）", rec.ID, rec.LastActivityAt, at)
		}
		// prev_state 钉子：末笔事件 from = 各自迁前状态（accepted 会话的 from 不得是 transferring）
		evs := itEvents(t, pool, rec.ID)
		if len(evs) != base[rec.ID]+1 {
			t.Fatalf("%s 事件 %d → %d, want 恰 +1（成对）", rec.ID, base[rec.ID], len(evs))
		}
		last := evs[len(evs)-1]
		if last.from != want || last.to != session.StatePaused || last.reason != "peer_offline" {
			t.Fatalf("%s 末笔事件 = %s->%s (%s), want %s->paused (peer_offline)", rec.ID, last.from, last.to, last.reason, want)
		}
		if state, _, _, pause := itRow(t, pool, rec.ID); state != session.StatePaused || pause == nil || *pause != "peer_offline" {
			t.Fatalf("%s 行不符: state=%s pause=%v", rec.ID, state, pause)
		}
	}
	if state, _, _, _ := itRow(t, pool, paused.ID); state != session.StatePaused {
		t.Fatalf("已 paused 会话被扰动: %s", state)
	}
	if state, _, _, _ := itRow(t, pool, other.ID); state != session.StateTransferring {
		t.Fatalf("他人会话被误迁: %s", state)
	}
	if got := len(itEvents(t, pool, paused.ID)) + len(itEvents(t, pool, other.ID)); got != base[paused.ID]+base[other.ID] {
		t.Fatalf("paused/other 事件有新增: %d → %d", base[paused.ID]+base[other.ID], got)
	}
	// 幂等：无可迁活态 → 空结果零副作用
	got2, err := svc.PauseByPeerOffline(context.Background(), receiver, itNow.Add(11*time.Second))
	if err != nil || len(got2) != 0 {
		t.Fatalf("二次调用 = (%+v, %v), want 空 nil", got2, err)
	}
	if after := len(itEvents(t, pool, paused.ID)); after != base[paused.ID] {
		t.Fatalf("二次调用后 paused 事件 %d → %d, 不应有新增", base[paused.ID], after)
	}
}

// TestPauseResumeChainAcceptedPaused FR-6.15 自动续传链主线（P0 裁定）：accepted 被
// peer_offline 迁 paused（事件 from=accepted——宽化前 resume 门对 accepted 409 死路）
// → paused→transferring 恢复（pause_reason 顺带清空）。事件序列逐位钉死全链诚实。
func TestPauseResumeChainAcceptedPaused(t *testing.T) {
	svc, pool := newService(t)
	sender, receiver := itDevice(t, pool), itDevice(t, pool)
	keyID := itKey(t, pool, receiver)
	rec := mustCreate(t, svc, sender, receiver, keyID)
	rec = mustTo(t, svc, rec, session.StateAccepted, 1)

	got, err := svc.PauseByPeerOffline(context.Background(), receiver, itNow.Add(10*time.Second))
	if err != nil || len(got) != 1 || got[0].ID != rec.ID {
		t.Fatalf("PauseByPeerOffline = (%+v, %v), want 恰 accepted 会话", got, err)
	}
	resumed, err := svc.Transition(context.Background(), rec.ID, session.StatePaused, session.StateTransferring, "", "", itNow.Add(11*time.Second))
	if err != nil {
		t.Fatalf("resume: %v", err)
	}
	if resumed.PauseReason != nil {
		t.Fatalf("恢复后 pause_reason = %v, want NULL（恢复清因）", resumed.PauseReason)
	}
	want := []struct{ typ, from, to, reason string }{
		{"session.state", session.StatePending, session.StateAccepted, ""},
		{"session.state", session.StateAccepted, session.StatePaused, "peer_offline"},
		{"session.state", session.StatePaused, session.StateTransferring, ""},
	}
	evs := itEvents(t, pool, rec.ID)
	if len(evs) != len(want) {
		t.Fatalf("事件 = %d 行, want %d", len(evs), len(want))
	}
	for i, w := range want {
		if evs[i].typ != w.typ || evs[i].from != w.from || evs[i].to != w.to || evs[i].reason != w.reason {
			t.Fatalf("event[%d] = %s %s->%s (%s), want %s %s->%s (%s)",
				i, evs[i].typ, evs[i].from, evs[i].to, evs[i].reason, w.typ, w.from, w.to, w.reason)
		}
	}
}

// TestPauseCompleteRaceExactlyOneWins pause∧Complete 并发恰一生效（语义边界表裁定：
// 「409 既有语义不开特例」，-race 下跑）：并发 PauseByPeerOffline 与 Complete，胜者
// 独迁——pause 胜 → complete 重查定态得 paused → 既有 ErrConflict（镜像 Transition
// :127-148 判例）；complete 胜 → 行已 completed 不再满足 pause 谓词（UPDATE 侧
// state IN 复查把快照后死行剔出 EvalPlanQual），pause 空结果零事件。10 轮钉死无双成功。
func TestPauseCompleteRaceExactlyOneWins(t *testing.T) {
	svc, pool := newService(t)
	sender, receiver := itDevice(t, pool), itDevice(t, pool)
	keyID := itKey(t, pool, receiver)

	for round := 0; round < 10; round++ {
		rec := mustCreate(t, svc, sender, receiver, keyID)
		rec = mustTo(t, svc, rec, session.StateAccepted, 1)
		rec = mustTo(t, svc, rec, session.StateConnecting, 2)
		rec = mustTo(t, svc, rec, session.StateTransferring, 3)

		var pauseRecs []session.Record
		errs := make([]error, 2)
		var wg sync.WaitGroup
		wg.Add(2)
		go func() {
			defer wg.Done()
			pauseRecs, errs[0] = svc.PauseByPeerOffline(context.Background(), receiver, itNow)
		}()
		go func() {
			defer wg.Done()
			_, errs[1] = svc.Complete(context.Background(), rec.ID, 42, itNow)
		}()
		wg.Wait()

		switch {
		case len(pauseRecs) == 1 && errors.Is(errs[1], session.ErrConflict):
			// pause 胜：恰该会话被迁
			if pauseRecs[0].ID != rec.ID || errs[0] != nil {
				t.Fatalf("round %d: pause 胜出行不符: recs=%+v err=%v", round, pauseRecs, errs[0])
			}
		case len(pauseRecs) == 0 && errs[1] == nil && errs[0] == nil:
			// complete 胜：pause 谓词剔出行，返回面为空
		default:
			t.Fatalf("round %d: 非法调度 pause=%d 行 (err=%v), complete err=%v（恰一生效被破坏）",
				round, len(pauseRecs), errs[0], errs[1])
		}
		// 成对口径：恰一胜者落恰一事件（3 步建态 + 1）
		if evs := itEvents(t, pool, rec.ID); len(evs) != 4 {
			t.Fatalf("round %d: 事件 = %d 行, want 4（恰一胜者成对落一事件）", round, len(evs))
		}
	}
}

// TestSweepBuckets 三桶清扫与严格大于边界（brief ⑤ 第 6 条）：恰等于阈值不迁移。
func TestSweepBuckets(t *testing.T) {
	svc, pool := newService(t)
	sender, receiver := itDevice(t, pool), itDevice(t, pool)
	keyID := itKey(t, pool, receiver)
	ctx := context.Background()

	backdateCreated := func(id string, at time.Time) {
		if _, err := pool.Exec(ctx, `UPDATE sessions SET created_at = $2 WHERE session_id = $1`, id, at); err != nil {
			t.Fatalf("backdate created_at: %v", err)
		}
	}
	backdateActivity := func(id string, at time.Time) {
		if _, err := pool.Exec(ctx, `UPDATE sessions SET last_activity_at = $2 WHERE session_id = $1`, id, at); err != nil {
			t.Fatalf("backdate last_activity_at: %v", err)
		}
	}

	pOld := mustCreate(t, svc, sender, receiver, keyID) // ① pending 超确认超时 → expired
	backdateCreated(pOld.ID, itNow.Add(-session.ConfirmTimeout-time.Second))
	pEdge := mustCreate(t, svc, sender, receiver, keyID) // 恰等于阈值 → 不迁（严格大于）
	backdateCreated(pEdge.ID, itNow.Add(-session.ConfirmTimeout))

	mkTransferring := func() session.Record {
		rec := mustCreate(t, svc, sender, receiver, keyID)
		return mustTo(t, svc, mustTo(t, svc, mustTo(t, svc, rec, session.StateAccepted, 1), session.StateConnecting, 2), session.StateTransferring, 3)
	}
	tIdle := mkTransferring() // ② transferring 空闲超时 → expired
	backdateActivity(tIdle.ID, itNow.Add(-session.IdleTimeout-time.Second))
	tEdge := mkTransferring() // 恰等于阈值 → 不迁
	backdateActivity(tEdge.ID, itNow.Add(-session.IdleTimeout))

	mkPaused := func() session.Record {
		rec := mkTransferring()
		return mustTo(t, svc, rec, session.StatePaused, 4)
	}
	aOld := mkPaused() // ③ paused 超保留期 → abandoned
	backdateActivity(aOld.ID, itNow.Add(-session.AbandonedRetention-time.Second))
	aEdge := mkPaused() // 恰等于阈值 → 不迁
	backdateActivity(aEdge.ID, itNow.Add(-session.AbandonedRetention))

	mkConnecting := func() session.Record {
		rec := mustCreate(t, svc, sender, receiver, keyID)
		return mustTo(t, svc, mustTo(t, svc, rec, session.StateAccepted, 1), session.StateConnecting, 2)
	}
	cOld := mkConnecting() // ④ connecting 滞留（U-C-01 T2）→ failed
	backdateActivity(cOld.ID, itNow.Add(-session.ConnectingSweepTimeout-time.Second))
	cEdge := mkConnecting() // 恰等于阈值 → 不迁
	backdateActivity(cEdge.ID, itNow.Add(-session.ConnectingSweepTimeout))

	// 各会话迁移事件基线（Sweep 后只应有四桶各 +1）
	base := map[string]int{}
	for _, id := range []string{pOld.ID, pEdge.ID, tIdle.ID, tEdge.ID, aOld.ID, aEdge.ID, cOld.ID, cEdge.ID} {
		base[id] = len(itEvents(t, pool, id))
	}

	res, err := svc.Sweep(ctx, itNow)
	if err != nil {
		t.Fatalf("Sweep: %v", err)
	}
	if len(res.ConfirmExpired) != 1 || res.ConfirmExpired[0] != pOld.ID {
		t.Fatalf("ConfirmExpired = %v, want [%s]", res.ConfirmExpired, pOld.ID)
	}
	if len(res.IdleExpired) != 1 || res.IdleExpired[0] != tIdle.ID {
		t.Fatalf("IdleExpired = %v, want [%s]", res.IdleExpired, tIdle.ID)
	}
	if len(res.Abandoned) != 1 || res.Abandoned[0] != aOld.ID {
		t.Fatalf("Abandoned = %v, want [%s]", res.Abandoned, aOld.ID)
	}
	if len(res.ConnectTimeout) != 1 || res.ConnectTimeout[0] != cOld.ID {
		t.Fatalf("ConnectTimeout = %v, want [%s]", res.ConnectTimeout, cOld.ID)
	}

	assertState := func(id, want string, wantEnd bool) {
		t.Helper()
		state, _, end, _ := itRow(t, pool, id)
		if state != want {
			t.Fatalf("%s state = %s, want %s", id, state, want)
		}
		if wantEnd && end == nil {
			t.Fatalf("%s ended_at 应为终态时间戳", id)
		}
		if !wantEnd && end != nil {
			t.Fatalf("%s ended_at 应为 NULL（未迁移负向）, got %v", id, end)
		}
	}
	assertState(pOld.ID, session.StateExpired, true)
	assertState(pEdge.ID, session.StatePending, false)
	assertState(tIdle.ID, session.StateExpired, true)
	assertState(tEdge.ID, session.StateTransferring, false)
	assertState(aOld.ID, session.StateAbandoned, true)
	assertState(aEdge.ID, session.StatePaused, false)
	assertState(cOld.ID, session.StateFailed, true)
	assertState(cEdge.ID, session.StateConnecting, false)

	for id, wantDelta := range map[string]int{pOld.ID: 1, tIdle.ID: 1, aOld.ID: 1, cOld.ID: 1, pEdge.ID: 0, tEdge.ID: 0, aEdge.ID: 0, cEdge.ID: 0} {
		if got := len(itEvents(t, pool, id)) - base[id]; got != wantDelta {
			t.Fatalf("%s Sweep 新增事件 = %d, want %d", id, got, wantDelta)
		}
	}
	if evs := itEvents(t, pool, pOld.ID); evs[len(evs)-1].from != session.StatePending || evs[len(evs)-1].to != session.StateExpired {
		t.Fatalf("pOld 末笔事件不符: %+v", evs[len(evs)-1])
	}
	// ④ 审计事件逐字（C-6）：payload {from:"connecting",to:"failed",reason:"connect_timeout"}
	if evs := itEvents(t, pool, cOld.ID); evs[len(evs)-1].from != session.StateConnecting ||
		evs[len(evs)-1].to != session.StateFailed || evs[len(evs)-1].reason != "connect_timeout" {
		t.Fatalf("cOld 末笔事件不符: %+v", evs[len(evs)-1])
	}

	// 幂等：同 now 重扫零迁移（已终态行不再满足谓词）
	res2, err := svc.Sweep(ctx, itNow)
	if err != nil {
		t.Fatalf("二次 Sweep: %v", err)
	}
	if len(res2.ConfirmExpired)+len(res2.IdleExpired)+len(res2.Abandoned)+len(res2.ConnectTimeout) != 0 {
		t.Fatalf("二次 Sweep 应全空: %+v", res2)
	}
}

// TestRejectWritesEndedAt rejected 为终态：ended_at 写、accepted_at 保持 NULL、
// reject_reason 落列且事件 reason 同步（brief ⑤ 第 7 条的负向面）。
func TestRejectWritesEndedAt(t *testing.T) {
	svc, pool := newService(t)
	sender, receiver := itDevice(t, pool), itDevice(t, pool)
	keyID := itKey(t, pool, receiver)
	rec := mustCreate(t, svc, sender, receiver, keyID)

	got, err := svc.Transition(context.Background(), rec.ID, session.StatePending, session.StateRejected, "", "busy", itNow)
	if err != nil {
		t.Fatalf("reject: %v", err)
	}
	if got.EndedAt == nil || !got.EndedAt.Equal(itNow) || got.AcceptedAt != nil {
		t.Fatalf("rejected 记录不符: end=%v acc=%v", got.EndedAt, got.AcceptedAt)
	}
	state, acc, end, _ := itRow(t, pool, rec.ID)
	if state != session.StateRejected || acc != nil || end == nil {
		t.Fatalf("rejected 行不符: state=%s acc=%v end=%v", state, acc, end)
	}
	if got.RejectReason == nil || *got.RejectReason != "busy" {
		t.Fatalf("reject_reason = %v, want busy", got.RejectReason)
	}
	evs := itEvents(t, pool, rec.ID)
	if len(evs) != 1 || evs[0].reason != "busy" {
		t.Fatalf("事件 = %+v, want reason=busy", evs)
	}
}

// ---- ReportPath（U-M1-04 Task 3 ②，R-I2 事务语义） ----

// itPathRow 读会话行 path_* 投影（mbps 以 ::text 归一 NUMERIC(8,2) 文本形态断言）。
func itPathRow(t *testing.T, pool *store.Pool, id string) (state, pathType string, mbps, reason *string, pause *string) {
	t.Helper()
	if err := pool.QueryRow(context.Background(),
		`SELECT state, COALESCE(path_type, ''), path_measured_mbps::text, path_selected_reason, pause_reason
		   FROM sessions WHERE session_id = $1`, id).
		Scan(&state, &pathType, &mbps, &reason, &pause); err != nil {
		t.Fatalf("path row %s: %v", id, err)
	}
	return
}

// TestReportPathBranchesTransactional Q5 分支的事务语义（Task 3 ② 集成面）：
// connecting→transferring 迁移+事件+三列落库；transferring 再报仅列更新（prevPathType
// 回读旧值、事件零新增）；nil mbps/reason 不覆盖列（NULL 不覆盖非空列语义）；
// paused→transferring 迁移（FR-4.6e 触发点）顺带清 pause_reason；accepted/pending/
// 终态 ErrConflict、查无 ErrNotFound。
func TestReportPathBranchesTransactional(t *testing.T) {
	svc, pool := newService(t)
	sender, receiver := itDevice(t, pool), itDevice(t, pool)
	keyID := itKey(t, pool, receiver)
	ctx := context.Background()

	rec := mustCreate(t, svc, sender, receiver, keyID)
	rec = mustTo(t, svc, rec, session.StateAccepted, 1)
	rec = mustTo(t, svc, rec, session.StateConnecting, 2)

	// ① connecting → transferring：迁移 + 事件 + 三列同语句落库 + prevPathType 为空串
	mbps, reason := "42.5", "fastest"
	upd, prev, err := svc.ReportPath(ctx, rec.ID, "ipv6", &mbps, &reason, itNow.Add(10*time.Second))
	if err != nil || upd.State != session.StateTransferring || prev != "" {
		t.Fatalf("① ReportPath = (%+v, %q, %v), want (transferring, \"\", nil)", upd, prev, err)
	}
	state, pathType, gotMbps, gotReason, _ := itPathRow(t, pool, rec.ID)
	if state != session.StateTransferring || pathType != "ipv6" || gotMbps == nil || *gotMbps != "42.50" || gotReason == nil || *gotReason != "fastest" {
		t.Fatalf("① 行不符: state=%s path=%s mbps=%v reason=%v", state, pathType, gotMbps, gotReason)
	}
	if evs := itEvents(t, pool, rec.ID); len(evs) != 3 || evs[2].from != session.StateConnecting || evs[2].to != session.StateTransferring {
		t.Fatalf("① 事件 = %+v, want 3 行且末笔 connecting->transferring", evs)
	}

	// ② transferring 再报：仅列更新（后写覆盖）、无迁移无新事件、prevPathType=ipv6
	mbps2, reason2 := "99.25", "relay_faster_than_direct"
	upd2, prev2, err := svc.ReportPath(ctx, rec.ID, "lan", &mbps2, &reason2, itNow.Add(11*time.Second))
	if err != nil || upd2.State != session.StateTransferring || prev2 != "ipv6" {
		t.Fatalf("② ReportPath = (%+v, %q, %v), want (transferring, ipv6, nil)", upd2, prev2, err)
	}
	if _, pathType, gotMbps, gotReason, _ := itPathRow(t, pool, rec.ID); pathType != "lan" || gotMbps == nil || *gotMbps != "99.25" || gotReason == nil || *gotReason != "relay_faster_than_direct" {
		t.Fatalf("② 列更新不符: path=%s mbps=%v reason=%v", pathType, gotMbps, gotReason)
	}
	if evs := itEvents(t, pool, rec.ID); len(evs) != 3 {
		t.Fatalf("② 事件 = %d 行, want 3（仅列更新不落事件）", len(evs))
	}

	// ③ nil mbps/reason：path_type 覆盖为 relay、mbps/reason 保留原值（NULL 不覆盖）
	upd3, prev3, err := svc.ReportPath(ctx, rec.ID, "relay", nil, nil, itNow.Add(12*time.Second))
	if err != nil || upd3.State != session.StateTransferring || prev3 != "lan" {
		t.Fatalf("③ ReportPath = (%+v, %q, %v), want (transferring, lan, nil)", upd3, prev3, err)
	}
	if _, pathType, gotMbps, gotReason, _ := itPathRow(t, pool, rec.ID); pathType != "relay" || gotMbps == nil || *gotMbps != "99.25" || gotReason == nil || *gotReason != "relay_faster_than_direct" {
		t.Fatalf("③ nil 不覆盖不符: path=%s mbps=%v reason=%v", pathType, gotMbps, gotReason)
	}

	// ④ paused → transferring：迁移 + 事件 + pause_reason 顺带清空（Transition 同口径）
	paused := mustTo(t, svc, upd3, session.StatePaused, 13)
	if _, err := pool.Exec(ctx, `UPDATE sessions SET pause_reason = 'peer_offline' WHERE session_id = $1`, paused.ID); err != nil { // 模拟 FR-4.6d 落因
		t.Fatalf("set pause_reason: %v", err)
	}
	upd4, prev4, err := svc.ReportPath(ctx, rec.ID, "tcp_punch", nil, nil, itNow.Add(14*time.Second))
	if err != nil || upd4.State != session.StateTransferring || prev4 != "relay" {
		t.Fatalf("④ ReportPath = (%+v, %q, %v), want (transferring, relay, nil)", upd4, prev4, err)
	}
	if state, _, _, _, pause := itPathRow(t, pool, rec.ID); state != session.StateTransferring || pause != nil {
		t.Fatalf("④ 恢复不符: state=%s pause=%v, want transferring + NULL pause", state, pause)
	}
	if evs := itEvents(t, pool, rec.ID); len(evs) != 5 || evs[4].from != session.StatePaused || evs[4].to != session.StateTransferring {
		t.Fatalf("④ 事件 = %+v, want 5 行且末笔 paused->transferring", evs)
	}

	// ⑤ 冲突与查无：accepted/pending/终态 ErrConflict；未知 id ErrNotFound
	acc := mustCreate(t, svc, sender, receiver, keyID)
	acc = mustTo(t, svc, acc, session.StateAccepted, 1)
	pend := mustCreate(t, svc, sender, receiver, keyID)
	rejected := mustTo(t, svc, mustCreate(t, svc, sender, receiver, keyID), session.StateRejected, 1)
	for _, tc := range []struct {
		name string
		id   string
		want error
	}{
		{"accepted", acc.ID, session.ErrConflict},
		{"pending", pend.ID, session.ErrConflict},
		{"terminal", rejected.ID, session.ErrConflict},
		{"missing", "sess_does_not_exist", session.ErrNotFound},
	} {
		if _, _, err := svc.ReportPath(ctx, tc.id, "lan", nil, nil, itNow); !errors.Is(err, tc.want) {
			t.Fatalf("⑤ %s err = %v, want %v", tc.name, err, tc.want)
		}
	}
}

// TestReportPathConcurrentExactlyOneMigrates 并发双 ReportPath 恰一次迁移
// （Task 3 ②，-race 下跑）：迁移次数由条件 UPDATE 的 state 谓词钉死——事件恰
// 3 行（accepted/connecting/connecting→transferring），并发后写者不落事件。
// 败者结局随**读行时序**两态（F-B，CI 35721927117 分诊）：初始读行早于胜者提交
// → 条件 UPDATE 0 行 → ErrConflict（ok=1, conflict=1）；晚于胜者提交 → 读到
// transferring → 走「仅列更新」分支合法成功（ok=2, conflict=0）。断言接受双调度。
func TestReportPathConcurrentExactlyOneMigrates(t *testing.T) {
	svc, pool := newService(t)
	sender, receiver := itDevice(t, pool), itDevice(t, pool)
	keyID := itKey(t, pool, receiver)

	for round := 0; round < 5; round++ {
		rec := mustCreate(t, svc, sender, receiver, keyID)
		rec = mustTo(t, svc, rec, session.StateAccepted, 1)
		rec = mustTo(t, svc, rec, session.StateConnecting, 2)
		errs := make([]error, 2)
		var wg sync.WaitGroup
		for i := 0; i < 2; i++ {
			wg.Add(1)
			go func(i int) {
				defer wg.Done()
				mbps := "10.5"
				_, _, errs[i] = svc.ReportPath(context.Background(), rec.ID, "ipv6", &mbps, nil, itNow)
			}(i)
		}
		wg.Wait()
		okCount, conflictCount := 0, 0
		for _, err := range errs {
			switch {
			case err == nil:
				okCount++
			case errors.Is(err, session.ErrConflict):
				conflictCount++
			default:
				t.Fatalf("round %d 意外错误: %v", round, err)
			}
		}
		// 双调度判据（F-B）：冲突 (1,1) 与「仅列更新接棒」(2,0) 均合法，其余组合拒绝；
		// 不变量 = 事件恰 3 行 + state=transferring + path_type 恒 ipv6（迁移胜者与
		// 接棒后写者同值，列断言两调度通用）
		if !(okCount == 1 && conflictCount == 1) && !(okCount == 2 && conflictCount == 0) {
			t.Fatalf("round %d: ok=%d conflict=%d, want (1,1) 或 (2,0) 两种合法调度之一", round, okCount, conflictCount)
		}
		state, pathType, _, _, _ := itPathRow(t, pool, rec.ID)
		if state != session.StateTransferring || pathType != "ipv6" {
			t.Fatalf("round %d 行不符: state=%s path=%s", round, state, pathType)
		}
		// 事件 = 3 次迁移（accepted/connecting/胜者的 connecting→transferring）：
		// 冲突败者零写，「仅列更新」接棒者同样零事件（migrate=false）
		if evs := itEvents(t, pool, rec.ID); len(evs) != 3 {
			t.Fatalf("round %d 事件 = %d 行, want 3（恰一次迁移）", round, len(evs))
		}
	}
}
