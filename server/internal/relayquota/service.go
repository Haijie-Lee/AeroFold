// Package relayquota 实现单设备中继流量配额账本（U-M2-06 T1；plan 契约矩阵
// 「新包 server/internal/relayquota/」节逐字）：relay_usage_events 幂等事件表
// （PK (session_id, reporter)——同会话同报告方恰一次）+ device_relay_usage 月账
// （PK (device_id, month)——UTC 日历月窗口键）。持久化=PG 否 Redis（ratelimit
// 先例+低频账不值第二存储，§0 分歧裁定）。off 语义 = QuotaBytes<=0 → unlimited
// （判定放行，记账无条件执行不受 off 影响——R2-B5：恒装配 env=0 也装配，
// quota_gate_default_off_never_blocks 两种装配读法分叉在此收口）。
// fail-open 纪律：PG 不可用 → 判定放行（Evaluate 收口）+上层计数；记账/查询
// 路径如实返回错误（fail-open 只保护判定路径，plan 矩阵钉死）。
package relayquota

import (
	"context"
	"errors"
	"math"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// monthLayout 月键格式（plan 矩阵逐字）：UTC 日历月 'YYYY-MM'——与 RateHint 的
// 固定 2592000 秒近似窗解耦（R1-B12，固定值对短月高估窗长=保守向）。
const monthLayout = "2006-01"

// Service 配额账本服务（注入面照 diag.Service 判例：只持 DB，SQL 直跑
// store.Pool）。QuotaBytes=quotaBytes 唯一存储落点（R2-A1 钉死）——装配侧禁另存
// 副本，GET quota_bytes 直读本字段。
type Service struct {
	DB         *store.Pool
	QuotaBytes int64
}

// NewService 装配入口（cmd/server/main.go T1 唯一装配点消费；恒装配，env=0 也
// 装配——nil 检查仅防御分支）。
func NewService(db *store.Pool, quotaBytes int64) *Service {
	return &Service{DB: db, QuotaBytes: quotaBytes}
}

// Record 落一次用量上报（幂等双保险，plan 矩阵逐字）：BEGIN → 事件表 INSERT ON
// CONFLICT (session_id, reporter) DO NOTHING → 仅插入行数=1 才 upsert 月账
// （重放在此被 RowsAffected 门吸收，账不增——R2 幂等缺口多算=误伤方向的反面）→
// COMMIT。返回 recorded=false = 重复上报（幂等吸收；POST 语义是「通知」非「创建
// 资源」→ 上层 200 非 409，plan 钉死此裁定）。now 注入事件 reported_at 与月键
// （GC5：测试零 sleep）；月账 updated_at 用 DB now()（矩阵 SQL 逐字）。
func (s *Service) Record(ctx context.Context, deviceID, sessionID, reporter string, bytes int64, now time.Time) (bool, error) {
	tx, err := s.DB.Begin(ctx)
	if err != nil {
		return false, err
	}
	defer func() { _ = tx.Rollback(ctx) }()
	tag, err := tx.Exec(ctx,
		`INSERT INTO relay_usage_events (session_id, reporter, bytes, reported_at) VALUES ($1, $2, $3, $4)
		 ON CONFLICT (session_id, reporter) DO NOTHING`,
		sessionID, reporter, bytes, now)
	if err != nil {
		return false, err
	}
	// RowsAffected 门 = 幂等第二保险（事件表 PK 为第一保险）：0 行即重放，
	// 月账 upsert 必须跳过——否则重放仍会 +bytes（多算方向，误伤放大）
	if tag.RowsAffected() == 0 {
		return false, nil
	}
	if _, err := tx.Exec(ctx,
		// 勘误（CI 36131328971 实证）：plan 矩阵模板「bytes_used = bytes_used + EXCLUDED.bytes」
		// 双错——EXCLUDED 列名应为 bytes_used（42703）；裸 bytes_used 在 DO UPDATE 语境歧义（42702）。
		// 修法=表别名限定+正确 EXCLUDED 列名。
		`INSERT INTO device_relay_usage AS dru (device_id, month, bytes_used) VALUES ($1, $2, $3)
		 ON CONFLICT (device_id, month) DO UPDATE SET bytes_used = dru.bytes_used + EXCLUDED.bytes_used, updated_at = now()`,
		deviceID, now.UTC().Format(monthLayout), bytes); err != nil {
		return false, err
	}
	if err := tx.Commit(ctx); err != nil {
		return false, err
	}
	return true, nil
}

// RecordAuthoritative 三段 SQL 常量（SEC-05 Task 3 彩排裁定：提取为包级常量，
// 为 TestRecordAuthoritativeSQLShape 纸面锚提供稳定断言对象）。ledger 段照抄
// Record :69-70 勘误形态——CI 36131328971 实证：DO UPDATE 一律表别名限定
// （AS dru）+ 正确 EXCLUDED 列名 bytes_used（裸列名 42702/错列名 42703 禁复发）。
const (
	recordAuthEventSQL = `INSERT INTO relay_usage_events (session_id, reporter, bytes, reported_at) VALUES ($1, $2, $3, $4)
	 ON CONFLICT (session_id, reporter) DO NOTHING`
	recordAuthHostSQL   = `SELECT bytes FROM relay_usage_events WHERE session_id = $1 AND reporter = 'host'`
	recordAuthLedgerSQL = `INSERT INTO device_relay_usage AS dru (device_id, month, bytes_used) VALUES ($1, $2, $3)
	 ON CONFLICT (device_id, month) DO UPDATE SET bytes_used = dru.bytes_used + EXCLUDED.bytes_used, updated_at = now()`
)

// RecordAuthoritative 落权威计量事件（reporter='relay'）并 replace 修正月账
// （SEC-05 Task 3，防双计核心）：先自报后权威——差额 bytes-hostBytes 可为负，
// 负增量 upsert 把账修回真值；先权威后自报——host 自报在 T4 校验面被拦截不入账。
func (s *Service) RecordAuthoritative(ctx context.Context, deviceID, sessionID string, bytes int64, now time.Time) (recorded bool, err error) {
	tx, err := s.DB.Begin(ctx)
	if err != nil {
		return false, err
	}
	defer func() { _ = tx.Rollback(ctx) }()
	tag, err := tx.Exec(ctx, recordAuthEventSQL, sessionID, "relay", bytes, now)
	if err != nil {
		return false, err
	}
	// RowsAffected 门 = 幂等第二保险（镜像 Record）：重放连差额重查一并跳过，
	// 账面不动（brief 事务体逐字：0 行 COMMIT 后 (false, nil)）
	if tag.RowsAffected() == 0 {
		if err := tx.Commit(ctx); err != nil {
			return false, err
		}
		return false, nil
	}
	// 差额基数 = host 自报事件（无则 0）：权威 < 自报时差额为负属合法修正——
	// upsert 的 dru.bytes_used + EXCLUDED.bytes_used 直收负增量
	var hostBytes int64
	if err := tx.QueryRow(ctx, recordAuthHostSQL, sessionID).Scan(&hostBytes); err != nil {
		if !errors.Is(err, pgx.ErrNoRows) {
			return false, err
		}
		hostBytes = 0
	}
	if _, err := tx.Exec(ctx, recordAuthLedgerSQL, deviceID, now.UTC().Format(monthLayout), bytes-hostBytes); err != nil {
		return false, err
	}
	if err := tx.Commit(ctx); err != nil {
		return false, err
	}
	return true, nil
}

// AuthoritativeBytes 读权威事件字节（SEC-05 Task 3 契约）：无权威行 →
// (0, false, nil)；其余 PG 错误如实上抛（查询路径不吞错，Remaining 同口径）。
func (s *Service) AuthoritativeBytes(ctx context.Context, sessionID string) (bytes int64, exists bool, err error) {
	err = s.DB.QueryRow(ctx,
		`SELECT bytes FROM relay_usage_events WHERE session_id = $1 AND reporter = 'relay'`,
		sessionID).Scan(&bytes)
	if errors.Is(err, pgx.ErrNoRows) {
		return 0, false, nil
	}
	if err != nil {
		return 0, false, err
	}
	return bytes, true, nil
}

// Remaining 月账余量（plan 矩阵逐字）：used=月账 bytes_used 原值直出（GET used 源
// ——禁 quota-left 反推：unlimited 时 left=MaxInt64 反推必溢出，R1-F8）；
// QuotaBytes<=0 → left=math.MaxInt64 + unlimited=true（off 语义；记账不受 off 影响，
// 判定放行）。PG 错误如实上抛——fail-open 语义在谓词层收口（Evaluate），本层不吞错
// （R1-F13：查询路径不做 fail-open 假 200）。
func (s *Service) Remaining(ctx context.Context, deviceID string, now time.Time) (used, left int64, unlimited bool, err error) {
	if err := s.DB.QueryRow(ctx,
		`SELECT bytes_used FROM device_relay_usage WHERE device_id = $1 AND month = $2`,
		deviceID, now.UTC().Format(monthLayout)).Scan(&used); err != nil {
		if errors.Is(err, pgx.ErrNoRows) {
			used = 0 // 当月无账行 = 未用（账行随首笔 Record 才建，非异常）
		} else {
			return 0, 0, false, err
		}
	}
	if s.QuotaBytes <= 0 {
		return used, math.MaxInt64, true, nil
	}
	return used, s.QuotaBytes - used, false, nil
}

// Verdict 配额判定投影（plan 矩阵逐字）：Degraded=PG 错误放行标记（上层据此
// 计数 obs 面与告警，T2 消费）。
type Verdict struct {
	Allowed   bool
	Left      int64
	Unlimited bool
	Degraded  bool
}

// Evaluate 谓词纯函数（包级可单测；fail-open 在此层收口，plan 矩阵逐字）：
// err!=nil → 放行 + Degraded + Left 钉 math.MaxInt64（R2-B1：禁零值——零值会让
// 上层 left<=0 判定先触发变 fail-closed）；unlimited → 放行；left<=0 → 拒
// （含超额负 left——429 details 如实携带，语义「余量已穿底」）。
func Evaluate(v Verdict, err error) Verdict {
	if err != nil {
		return Verdict{Allowed: true, Degraded: true, Left: math.MaxInt64}
	}
	if v.Unlimited {
		return Verdict{Allowed: true, Left: v.Left, Unlimited: true}
	}
	return Verdict{Allowed: v.Left > 0, Left: v.Left}
}

// EvaluatePair 组合入口（mint 门槛唯一调用点，R1-F3：禁 handler 散写双方 min
// ——形状漂移之源）：双方各 Remaining → left 取 min（任一 unlimited→unlimited，
// plan 矩阵逐字）→ 复用 Evaluate 收口 fail-open：PG 错误 →
// (Verdict{Allowed:true, Degraded:true, Left:math.MaxInt64}, err)。left 取原始
// 数值 min（unlimited 侧恒 MaxInt64 不约束 min）；T2 的 Hint 消费 (v.Left,
// v.Unlimited) 透传——禁二次查账。
func (s *Service) EvaluatePair(ctx context.Context, hostDev, guestDev string, now time.Time) (Verdict, error) {
	_, hostLeft, hostUnlimited, hostErr := s.Remaining(ctx, hostDev, now)
	_, guestLeft, guestUnlimited, guestErr := s.Remaining(ctx, guestDev, now)
	err := hostErr
	if err == nil {
		err = guestErr
	}
	left := hostLeft
	if guestLeft < left {
		left = guestLeft
	}
	return Evaluate(Verdict{Left: left, Unlimited: hostUnlimited || guestUnlimited}, err), err
}
