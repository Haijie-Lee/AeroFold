package session

// 会话状态机持久化（plan §6 session Service 段 + §7 持久化点逐字）：
// sessions 表为唯一权威；写路径 = 条件 UPDATE 乐观并发（WHERE session_id=$1 AND
// state=$from，0 行 → 事务内重查定态），每次状态迁移同事务落 transfer_events
//（type='session.state'，payload={from,to,reason}，A6 约定）。时间全部经参数
// now 注入（GC5：测试零 sleep，生产由调用方传 clock.Now()）。

import (
	"context"
	"errors"
	"fmt"
	"strconv"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// 三哨兵（plan §6 逐字）：HTTP 层以 errors.Is 映射——ErrNotFound →
// SESSION_NOT_FOUND/404；ErrConflict/ErrTransition → SESSION_STATE_CONFLICT/409
// （GC1 零新码，信封由 Task 5/6 handler 层做，本包只出包级错误）。
var (
	ErrNotFound   = errors.New("session: not found")
	ErrConflict   = errors.New("session: state conflict")
	ErrTransition = errors.New("session: illegal transition")
)

// Record 为会话行投影（plan §6 逐字）。
type Record struct {
	ID, SenderDeviceID, ReceiverDeviceID, KeyID, KeyType, State string
	PauseReason, RejectReason                                   *string
	TotalBytes, TransferredBytes                                int64
	CreatedAt, LastActivityAt                                   time.Time
	AcceptedAt, EndedAt                                         *time.Time
}

// recCols 为读投影。key_id 用 COALESCE：列可空（SRS :1898）而 Record.KeyID 为
// string（plan §6 逐字），NULL 直扫会错——空串表示无密钥属调用方契约问题。
const recCols = `session_id, sender_device_id, receiver_device_id, COALESCE(key_id, ''), key_type, state, pause_reason, reject_reason, total_bytes, transferred_bytes, created_at, last_activity_at, accepted_at, ended_at`

// eventStateType 为会话迁移事件的 transfer_events.type（A6 约定逐字）。
const eventStateType = "session.state"

// scanRecord 从单行扫描投影（pgx.Row 与定位中的 pgx.Rows 同构 Scan 面）。extra
// 追加列目的地按 RETURNING 列序尾接（PauseByPeerOffline CTE 的 prev_state）——
// 既有多数调用零改动，投影扫描面不双维护。
func scanRecord(row interface{ Scan(...any) error }, extra ...any) (Record, error) {
	var r Record
	dest := []any{&r.ID, &r.SenderDeviceID, &r.ReceiverDeviceID, &r.KeyID, &r.KeyType, &r.State,
		&r.PauseReason, &r.RejectReason, &r.TotalBytes, &r.TransferredBytes,
		&r.CreatedAt, &r.LastActivityAt, &r.AcceptedAt, &r.EndedAt}
	if err := row.Scan(append(dest, extra...)...); err != nil {
		return Record{}, err
	}
	return r, nil
}

// Service 会话状态机服务（plan §6 逐字）；SQL 全走 store.Pool 既有委托。
type Service struct{ DB *store.Pool }

// Create 落初态行——仅两条入口边 [*] → pending / [*] → accepted（plan §7 图 1-2 行），
// 其余状态无入口 → ErrTransition。accepted 入口同写 accepted_at（§7 持久化点
// 「accepted_at 仅 to=accepted 写」的入口等价，A5 响应字段）；last_activity_at
// 起 点即 now（Sweep 空闲桶的计时锚）。入口边不落 transfer_events（Create 非
// 迁移，「事件行数 = 迁移次数」的成对口径不被入口稀释）。
func (s *Service) Create(ctx context.Context, sender, receiver, keyID, keyType, state string, totalBytes int64, now time.Time) (Record, error) {
	if state != StatePending && state != StateAccepted {
		return Record{}, fmt.Errorf("%w: no entry edge into %q", ErrTransition, state)
	}
	id, err := NewID()
	if err != nil {
		return Record{}, err
	}
	var acceptedAt any
	if state == StateAccepted {
		acceptedAt = now
	}
	rec, err := scanRecord(s.DB.QueryRow(ctx,
		`INSERT INTO sessions (session_id, sender_device_id, receiver_device_id, key_id, key_type, state, total_bytes, created_at, accepted_at, last_activity_at)
		 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $8) RETURNING `+recCols,
		id, sender, receiver, keyID, keyType, state, totalBytes, now, acceptedAt))
	if err != nil {
		return Record{}, err
	}
	return rec, nil
}

// Get 返回当事方（sender 或 receiver）可见的会话；非当事方与查无同归
// ErrNotFound（不泄露存在性，plan §6 注释 + §4 端点表 404 口径）。
func (s *Service) Get(ctx context.Context, sessionID, deviceID string) (Record, error) {
	rec, err := scanRecord(s.DB.QueryRow(ctx,
		`SELECT `+recCols+` FROM sessions WHERE session_id = $1 AND $2 IN (sender_device_id, receiver_device_id)`,
		sessionID, deviceID))
	if errors.Is(err, pgx.ErrNoRows) {
		return Record{}, ErrNotFound
	}
	if err != nil {
		return Record{}, err
	}
	return rec, nil
}

// GetParties 取会话双方设备 ID（SEC-05 Task 3 内部取数面，SEC-S5 srv 侧权威计量
// 解析链消费）。与上方 Get 的鉴权形对照：Get 按当事方过滤且查无同归 ErrNotFound
// （不泄露存在性），本方法无鉴权直查双方——内部面，服务间调用，禁暴露到客户端
// 路由（路由面仍走 Get/Transition 的当事方门）。ErrNoRows 如实上抛（不映射
// ErrNotFound），存在性语义由调用方定夺。
func (s *Service) GetParties(ctx context.Context, sessionID string) (sender, receiver string, err error) {
	err = s.DB.QueryRow(ctx,
		`SELECT sender_device_id, receiver_device_id FROM sessions WHERE session_id = $1`,
		sessionID).Scan(&sender, &receiver)
	return sender, receiver, err
}

// Transition 先内存边校验（Can——非法 → ErrTransition，零 DB 往返），再条件 UPDATE
// 乐观并发（WHERE state=$from；0 行 → 事务内重查定态：行消失 → ErrNotFound，
// 已被并发迁移 → ErrConflict），同事务 INSERT transfer_events 成对落事件。
// ended_at 仅 Terminal(to) 写 now；accepted_at 仅 to=accepted 写 now；
// last_activity_at 恒写 now（plan §6 注释逐字）。pause/reject 原因空串归 NULL：
// 非暂停/非拒绝迁移不留 ” 噪声，paused → transferring 恢复顺带清暂停原因。
func (s *Service) Transition(ctx context.Context, sessionID, from, to, pauseReason, rejectReason string, now time.Time) (Record, error) {
	if !Can(from, to) {
		return Record{}, fmt.Errorf("%w: %s -> %s", ErrTransition, from, to)
	}
	var pause, reject, acceptedAt, endedAt any
	if pauseReason != "" {
		pause = pauseReason
	}
	if rejectReason != "" {
		reject = rejectReason
	}
	if to == StateAccepted {
		acceptedAt = now
	}
	if Terminal(to) {
		endedAt = now
	}

	tx, err := s.DB.Begin(ctx)
	if err != nil {
		return Record{}, err
	}
	defer func() { _ = tx.Rollback(ctx) }()

	rec, err := scanRecord(tx.QueryRow(ctx,
		`UPDATE sessions SET state = $2, pause_reason = $3, reject_reason = $4,
		        accepted_at = COALESCE($5, accepted_at), ended_at = COALESCE($6, ended_at),
		        last_activity_at = $7
		  WHERE session_id = $1 AND state = $8 RETURNING `+recCols,
		sessionID, to, pause, reject, acceptedAt, endedAt, now, from))
	if errors.Is(err, pgx.ErrNoRows) {
		// 条件 UPDATE 0 行：并发败者或行不存在。read committed 下 UPDATE 会等
		// 并发写者提交后才判定，事务内重查必见新版本——据以区分两种错误
		if _, qErr := scanRecord(tx.QueryRow(ctx,
			`SELECT `+recCols+` FROM sessions WHERE session_id = $1`, sessionID)); errors.Is(qErr, pgx.ErrNoRows) {
			return Record{}, ErrNotFound
		} else if qErr != nil {
			return Record{}, qErr
		}
		return Record{}, fmt.Errorf("%w: session %s no longer in state %q", ErrConflict, sessionID, from)
	}
	if err != nil {
		return Record{}, err
	}
	if err := insertStateEvent(ctx, tx, sessionID, from, to, reasonOf(pauseReason, rejectReason), now); err != nil {
		return Record{}, err
	}
	if err := tx.Commit(ctx); err != nil {
		return Record{}, err
	}
	return rec, nil
}

// Complete 落完成上报（UR-05）：活态（accepted/connecting/transferring/verifying）
// → completed + transferred_bytes/ended_at 同写 + 审计事件；幂等（已 completed 零
// 事件返回现记录）；其余态 ErrConflict。D3 逐字。
func (s *Service) Complete(ctx context.Context, sessionID string, transferredBytes int64, now time.Time) (Record, error) {
	tx, err := s.DB.Begin(ctx)
	if err != nil {
		return Record{}, err
	}
	defer func() { _ = tx.Rollback(ctx) }()

	rec, err := scanRecord(tx.QueryRow(ctx,
		`SELECT `+recCols+` FROM sessions WHERE session_id = $1`, sessionID))
	if errors.Is(err, pgx.ErrNoRows) {
		return Record{}, ErrNotFound
	}
	if err != nil {
		return Record{}, err
	}
	switch rec.State {
	case StateCompleted:
		return rec, nil // 幂等：零事件零改写
	case StateAccepted, StateConnecting, StateTransferring, StateVerifying:
		// 允许集，走下方条件 UPDATE
	default:
		return Record{}, fmt.Errorf("%w: session %s in state %q", ErrConflict, sessionID, rec.State)
	}
	newRec, err := scanRecord(tx.QueryRow(ctx,
		`UPDATE sessions SET state = $2, transferred_bytes = $3, ended_at = $4, last_activity_at = $4
		  WHERE session_id = $1 AND state = $5 RETURNING `+recCols,
		sessionID, StateCompleted, transferredBytes, now, rec.State))
	if errors.Is(err, pgx.ErrNoRows) {
		// 并发败者：重查定态（幂等/冲突/消失三分，镜像 Transition :127-148 判例）
		re, qErr := scanRecord(tx.QueryRow(ctx,
			`SELECT `+recCols+` FROM sessions WHERE session_id = $1`, sessionID))
		if errors.Is(qErr, pgx.ErrNoRows) {
			return Record{}, ErrNotFound
		}
		if qErr != nil {
			return Record{}, qErr
		}
		if re.State == StateCompleted {
			return re, nil
		}
		return Record{}, fmt.Errorf("%w: session %s no longer in state %q", ErrConflict, sessionID, rec.State)
	}
	if err != nil {
		return Record{}, err
	}
	if err := insertStateEvent(ctx, tx, sessionID, rec.State, StateCompleted, "completion_report", now); err != nil {
		return Record{}, err
	}
	if err := tx.Commit(ctx); err != nil {
		return Record{}, err
	}
	return newRec, nil // RETURNING 新行：state=completed/transferred_bytes/ended_at 已落（handler 响应面）
}

// reportPathBranch POST path 状态门槛的 Q5 分支决策（纯函数，state_test 表驱动钉死）：
// connecting→transferring（迁移）/ transferring（仅列更新，无迁移无事件）/
// paused→transferring（迁移，FR-4.6e 触发点）；accepted 无 accepted→transferring
// 边（未报候选不得建链完成），pending、终态与其余活态一律 ok=false。
func reportPathBranch(state string) (from, to string, migrate, ok bool) {
	switch state {
	case StateConnecting:
		return StateConnecting, StateTransferring, true, true
	case StateTransferring:
		return StateTransferring, StateTransferring, false, true
	case StatePaused:
		return StatePaused, StateTransferring, true, true
	default:
		return "", "", false, false
	}
}

// ReportPath 落一次链路 path 上报（R-I2 签名与事务语义；§7 时序 2 的服务端一半，
// 双当事方均可上报——Q4 后写覆盖）。事务内：读行 → Q5 分支 → 条件 UPDATE（状态与
// path_type/path_measured_mbps/path_selected_reason 同语句；mbps/reason 为 nil 经
// COALESCE 保留原列值，不覆盖）→ 真迁移才写 transfer_events（成对口径；transferring
// 仅列更新不稀释「事件行数 = 迁移次数」）。返回迁移后行与旧 path_type（NULL 归一
// 空串，供口径② prevPathType 判定）。条件 UPDATE 0 行 → 事务内重查定态：行消失
// ErrNotFound、并发败者 ErrConflict（恰一迁移一冲突，集成测试 -race 钉死）。
func (s *Service) ReportPath(ctx context.Context, sessionID, pathType string, mbps, reason *string, now time.Time) (Record, string, error) {
	tx, err := s.DB.Begin(ctx)
	if err != nil {
		return Record{}, "", err
	}
	defer func() { _ = tx.Rollback(ctx) }()

	rec, err := scanRecord(tx.QueryRow(ctx,
		`SELECT `+recCols+` FROM sessions WHERE session_id = $1`, sessionID))
	if errors.Is(err, pgx.ErrNoRows) {
		return Record{}, "", ErrNotFound
	}
	if err != nil {
		return Record{}, "", err
	}
	from, to, migrate, ok := reportPathBranch(rec.State)
	if !ok {
		return Record{}, "", fmt.Errorf("%w: state %q does not accept path report", ErrConflict, rec.State)
	}
	// 旧 path_type 单列补读：复用 scanRecord 投影免十五列扫描面双维护（两读同事务，
	// 正确性由条件 UPDATE 的 state 谓词兜底，不依赖快照一致性）
	var prev *string
	if err := tx.QueryRow(ctx,
		`SELECT path_type FROM sessions WHERE session_id = $1`, sessionID).Scan(&prev); err != nil {
		return Record{}, "", err
	}
	// pgx v5.11 numeric 编码面只收 float64/int64（pgtype/numeric.go PlanEncode 无
	// string 分支）——mbps 串须 ParseFloat 还原；解析失败属契约破坏（handler 已
	// 保证数值形态），按 500 级错误上抛
	var mbpsVal, reasonVal any
	if mbps != nil {
		f, perr := strconv.ParseFloat(*mbps, 64)
		if perr != nil {
			return Record{}, "", fmt.Errorf("session: parse measured_mbps %q: %w", *mbps, perr)
		}
		mbpsVal = f
	}
	if reason != nil {
		reasonVal = *reason
	}
	// pause_reason 恒写 NULL：恢复迁移顺带清暂停原因（Transition paused→transferring
	// 同口径）；connecting/transferring 本无暂停原因，写 NULL 为无害幂等。
	// path_measured_mbps/path_selected_reason 走 COALESCE：mbps/reason 为 nil 时
	// 保留原列值（plan §4「可空（不覆盖对应列）」——直接赋值会把非空列抹成 NULL，
	// 同文件 Transition 的 COALESCE($5, accepted_at) 现成正解）
	updated, err := scanRecord(tx.QueryRow(ctx,
		`UPDATE sessions SET state = $2, pause_reason = NULL, path_type = $3,
		        path_measured_mbps = COALESCE($4, path_measured_mbps),
		        path_selected_reason = COALESCE($5, path_selected_reason),
		        last_activity_at = $6
		  WHERE session_id = $1 AND state = $7 RETURNING `+recCols,
		sessionID, to, pathType, mbpsVal, reasonVal, now, from))
	if errors.Is(err, pgx.ErrNoRows) {
		// 条件 UPDATE 0 行：并发败者或行不存在。read committed 下 UPDATE 会等
		// 并发写者提交后才判定，事务内重查必见新版本——据以区分两种错误
		if _, qErr := scanRecord(tx.QueryRow(ctx,
			`SELECT `+recCols+` FROM sessions WHERE session_id = $1`, sessionID)); errors.Is(qErr, pgx.ErrNoRows) {
			return Record{}, "", ErrNotFound
		} else if qErr != nil {
			return Record{}, "", qErr
		}
		return Record{}, "", fmt.Errorf("%w: session %s no longer in state %q", ErrConflict, sessionID, from)
	}
	if err != nil {
		return Record{}, "", err
	}
	if migrate {
		// 仅真迁移落事件（reason 空串：path 上报无暂停/拒绝语义，A6 三键恒在）
		if err := insertStateEvent(ctx, tx, sessionID, from, to, "", now); err != nil {
			return Record{}, "", err
		}
	}
	if err := tx.Commit(ctx); err != nil {
		return Record{}, "", err
	}
	prevType := ""
	if prev != nil {
		prevType = *prev
	}
	return updated, prevType, nil
}

// PauseByPeerOffline 把该接收端三活态（accepted/connecting/transferring）会话迁到
// paused。谓词宽化 = 2026-10-01 P0 裁定（撤销 F4「accepted/connecting 无此边故不动」
// ——RB-03 S-A 实测全树无 transferring 写点，原谓词即死代码：中继链 95s+ 滞留
// accepted，FR-6.15 自动续传链结构性失效）；accepted→paused、connecting→paused 为
// state.go 边表 +2 的宽化裁定边。CTE 先取各行迁前状态（RETURNING 只见新行，prev_state
// 必须由 SELECT 侧带回）→ 事件 from 逐态取 prev_state，禁硬编码单态；UPDATE WHERE
// 复述 state IN 是与并发 Transition/Complete 的乐观锁——快照后被并发迁走的行在
// EvalPlanQual 复查被剔出（pause∧Complete 竞态恰一生效，409 既有语义不开特例）。
// pause_reason='peer_offline'（契约 §4.2 transfer.paused reason 枚举逐字）；
// last_activity_at 同写 now（paused 保留期 Sweep 桶的计时锚）；返回被迁移会话供
// HTTP 层推送 transfer.paused。
func (s *Service) PauseByPeerOffline(ctx context.Context, receiverDeviceID string, now time.Time) ([]Record, error) {
	tx, err := s.DB.Begin(ctx)
	if err != nil {
		return nil, err
	}
	defer func() { _ = tx.Rollback(ctx) }()

	// CTE 列名带 prev_ 前缀防 RETURNING 无限定名歧义（session_id/state 两关系同名
	// 会报 ambiguous）；CTE 侧谓词只喂 prev_state，state 谓词的锁职责在 UPDATE 侧
	rows, err := tx.Query(ctx,
		`WITH prev_rows AS (
		    SELECT session_id AS prev_session_id, state AS prev_state FROM sessions
		     WHERE receiver_device_id = $1 AND state IN ($2, $3, $4))
		 UPDATE sessions s SET state = $5, pause_reason = $6, last_activity_at = $7
		  FROM prev_rows
		  WHERE s.session_id = prev_rows.prev_session_id AND s.state IN ($2, $3, $4)
		  RETURNING `+recCols+`, prev_rows.prev_state`,
		receiverDeviceID, StateAccepted, StateConnecting, StateTransferring,
		StatePaused, "peer_offline", now)
	if err != nil {
		return nil, err
	}
	var out []Record
	prevOf := map[string]string{} // session_id → 迁前状态（事件 from 逐态诚实）
	for rows.Next() {
		var prev string
		rec, scanErr := scanRecord(rows, &prev)
		if scanErr != nil {
			rows.Close()
			return nil, scanErr
		}
		out = append(out, rec)
		prevOf[rec.ID] = prev
	}
	if err := rows.Err(); err != nil {
		rows.Close()
		return nil, err
	}
	rows.Close()
	// 事件与迁移同事务成对；from 取各行 prev_state（宽化三态逐态诚实），已收齐再
	// Exec（pgx 不允许行集开着写）
	for _, rec := range out {
		if err := insertStateEvent(ctx, tx, rec.ID, prevOf[rec.ID], StatePaused, "peer_offline", now); err != nil {
			return nil, err
		}
	}
	if err := tx.Commit(ctx); err != nil {
		return nil, err
	}
	return out, nil
}

// SweepResult 为四桶清扫结果：各桶返回被迁移的 session_id 列表（Task 6 sweeper
// 据此推送 pair.timeout——仅 ConfirmExpired 桶有出站事件，另三桶只迁移）。
type SweepResult struct {
	ConfirmExpired []string // pending → expired（确认超时）
	IdleExpired    []string // transferring → expired（空闲超时）
	Abandoned      []string // paused → abandoned（超保留期）
	ConnectTimeout []string // connecting → failed（建链滞留，U-C-01 T2/C-6）
}

// Sweep 四桶批量清扫（plan §6 ①②③ + U-C-01 T2 ④）：全部条件 UPDATE（state 谓词
// 即乐观锁，与并发 Transition 竞争安全），严格大于边界——`列 < now-阈值` 恰等
// 不迁移（brief ⑤ 钉死）；每迁移行同事务落事件；注入 now。四桶状态互斥，单事务
// 内互不干扰；已终态行不再满足谓词，Sweep 天然幂等。
func (s *Service) Sweep(ctx context.Context, now time.Time) (SweepResult, error) {
	tx, err := s.DB.Begin(ctx)
	if err != nil {
		return SweepResult{}, err
	}
	defer func() { _ = tx.Rollback(ctx) }()

	var res SweepResult
	// ① pending 确认超时（plan §7 图 5 行）：now-created_at > ConfirmTimeout
	res.ConfirmExpired, err = sweepBucket(ctx, tx, StatePending, StateExpired,
		`state = $1 AND created_at < $3`, "confirm_timeout", now.Add(-ConfirmTimeout), now)
	if err != nil {
		return SweepResult{}, err
	}
	// ② transferring 空闲超时（图 23 行）：now-last_activity_at > IdleTimeout
	res.IdleExpired, err = sweepBucket(ctx, tx, StateTransferring, StateExpired,
		`state = $1 AND last_activity_at < $3`, "idle_timeout", now.Add(-IdleTimeout), now)
	if err != nil {
		return SweepResult{}, err
	}
	// ③ paused 超保留期（图 18 行）：now-last_activity_at > AbandonedRetention
	res.Abandoned, err = sweepBucket(ctx, tx, StatePaused, StateAbandoned,
		`state = $1 AND last_activity_at < $3`, "abandoned_retention", now.Add(-AbandonedRetention), now)
	if err != nil {
		return SweepResult{}, err
	}
	// ④ connecting 滞留（U-C-01 T2/C-6）：now-last_activity_at > ConnectingSweepTimeout
	// → failed（边已存在 state.go 邻接表）；reason=connect_timeout 走既有 session.state
	// 审计事件（无 fail_reason 列，无 schema 迁移）；无出站 WS 事件（镜像①-③口径）
	res.ConnectTimeout, err = sweepBucket(ctx, tx, StateConnecting, StateFailed,
		`state = $1 AND last_activity_at < $3`, "connect_timeout", now.Add(-ConnectingSweepTimeout), now)
	if err != nil {
		return SweepResult{}, err
	}
	if err := tx.Commit(ctx); err != nil {
		return SweepResult{}, err
	}
	return res, nil
}

// sweepBucket 执行单桶：条件 UPDATE（to 为终态故同写 ended_at/last_activity_at）
// + RETURNING 收集 id + 逐行落事件。占位符：$1=from $2=to $3=截止时刻 $4=now。
// reason 字面值为事件审计用内部串（非契约码/事件名/状态名，不落 GC1 管辖）。
func sweepBucket(ctx context.Context, tx pgx.Tx, from, to, predicate, reason string, cutoff, now time.Time) ([]string, error) {
	rows, err := tx.Query(ctx,
		`UPDATE sessions SET state = $2, ended_at = $4, last_activity_at = $4
		  WHERE `+predicate+` RETURNING session_id`,
		from, to, cutoff, now)
	if err != nil {
		return nil, err
	}
	var ids []string
	for rows.Next() {
		var id string
		if err := rows.Scan(&id); err != nil {
			rows.Close()
			return nil, err
		}
		ids = append(ids, id)
	}
	if err := rows.Err(); err != nil {
		rows.Close()
		return nil, err
	}
	rows.Close()
	for _, id := range ids {
		if err := insertStateEvent(ctx, tx, id, from, to, reason, now); err != nil {
			return nil, err
		}
	}
	return ids, nil
}

// insertStateEvent 写一行会话迁移事件（A6：type='session.state'，
// payload={from,to,reason} 三键恒在——无因迁移 reason 为空串，形状逐字）。
func insertStateEvent(ctx context.Context, tx pgx.Tx, sessionID, from, to, reason string, now time.Time) error {
	payload := map[string]string{"from": from, "to": to, "reason": reason}
	_, err := tx.Exec(ctx,
		`INSERT INTO transfer_events (session_id, type, payload, created_at) VALUES ($1, $2, $3, $4)`,
		sessionID, eventStateType, payload, now)
	return err
}

// reasonOf 取 A6 payload.reason：暂停原因优先（边 16 触发器），其次拒绝原因
// （边 4）；两者皆空为空串。
func reasonOf(pauseReason, rejectReason string) string {
	if pauseReason != "" {
		return pauseReason
	}
	return rejectReason
}
