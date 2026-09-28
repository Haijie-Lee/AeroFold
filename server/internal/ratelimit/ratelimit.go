// Package ratelimit 设备鉴权限流与锁定（plan「内部包签名」ratelimit 段逐字）。
// Check/Record 拆分：Check 只读（拒绝判定），Record 写入（留痕 + 触发落锁）。
// receiver 维常量与计数规则本单元就绪，接线挂 U-M1-03（挂起⑥）。
package ratelimit

import (
	"context"
	"errors"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// 主体维度字面值（auth_attempts.subject_kind / lockouts.subject_kind）。
// 无类型字符串常量：Check/Record 签名 plan 逐字为 string 形参，常量直接可用。
const (
	KindDevice   = "device"
	KindIP       = "ip"
	KindReceiver = "receiver"
)

// 限流矩阵常量（plan「常量」表逐字；单一出处）：
// device 5 次失败/60s → 锁 900s；ip 200 次/60s；receiver 10 次/60s。
// 2026-09-28 用户裁定 IPLimit 放宽 10 倍（20→200）：客户端门控轮询场景 20/60s 误伤
// 正常使用，真实根修=客户端降频（SendScreen 轮询 30s）双管下。
const (
	DeviceFailLimit = 5
	IPLimit         = 200
	ReceiverLimit   = 10
	// Lock 为 device 维落锁时长——唯一定义时长的维（R-RATELIMIT-SURFACE：
	// Record 落 lockouts 行仅 device 维执行）。
	Lock = 900 * time.Second
	// attemptWindow 三个维度共用的计数窗口（常量表 5/60s、20/60s、10/60s 的 60s）。
	attemptWindow = 60 * time.Second
)

// BackoffSteps 退避阶梯（plan 常量逐字）；Check 窗口计数超限时取
// BackoffSteps[min(n,4)] 作 retry_after_seconds 建议（唯一外露点）。
var BackoffSteps = [5]time.Duration{
	0,
	2 * time.Second,
	5 * time.Second,
	15 * time.Second,
	60 * time.Second,
}

// backoffFor 退避选择纯函数：min(n,4) 索引阶梯，n 越界双向钳制。
func backoffFor(n int) time.Duration {
	if n < 0 {
		n = 0
	}
	if n > 4 {
		n = 4
	}
	return BackoffSteps[n]
}

// Limiter 限流器（plan 逐字）；DB 注入由装配完成。
type Limiter struct{ DB *store.Pool }

// Check 只读拒绝判定（plan 逐字：lockouts 命中 → allowed=false + until-now；
// 否则查窗口计数判断是否已超限）。
//
// 两分支与维度的关系按 R-RATELIMIT-SURFACE：
//   - lockouts 命中 → retryAfter=until-now（device 维主路径，任何维度命中都拒绝）；
//   - 无 lockouts 行但窗口计数超限 → retryAfter=backoffFor(n)（IP/receiver 维主路径）。
//
// device 维刻意不做窗口计数拒绝：其锁定恒由 lockouts 行承载——若此处也按窗口
// 计数拒绝，until 被回拨（测试解锁路径/人工解封）后窗口内旧失败仍会把该设备
// 永久卡死，锁将永远无法解除。
func (l *Limiter) Check(ctx context.Context, subjectKind, subject string, now time.Time) (allowed bool, retryAfter time.Duration, err error) {
	var until time.Time
	err = l.DB.QueryRow(ctx,
		`SELECT until FROM lockouts WHERE subject_kind = $1 AND subject = $2 AND until > $3`,
		subjectKind, subject, now).Scan(&until)
	switch {
	case err == nil:
		return false, until.Sub(now), nil
	case !errors.Is(err, pgx.ErrNoRows):
		return false, 0, err
	}

	// lockouts 未命中：仅 ip/receiver 维有窗口计数拒绝路径（理由见函数注释）
	var limit int
	switch subjectKind {
	case KindIP:
		limit = IPLimit
	case KindReceiver:
		limit = ReceiverLimit
	default:
		return true, 0, nil
	}
	var n int
	if err := l.DB.QueryRow(ctx,
		`SELECT count(*) FROM auth_attempts
		   WHERE subject_kind = $1 AND subject = $2 AND created_at >= $3`,
		subjectKind, subject, now.Add(-attemptWindow)).Scan(&n); err != nil {
		return false, 0, err
	}
	if n >= limit {
		return false, backoffFor(n), nil
	}
	return true, 0, nil
}

// Record 写入一次尝试并执行计数规则（plan 逐字）：auth_attempts INSERT 显式
// created_at=$now（GC5：窗口测试可注入时钟，零 sleep）；计数规则 device 维仅
// ok=false 计数、ip/receiver 维全计数（INSERT 恒执行，全/仅体现在窗口计数谓词）。
// 超限落锁仅 device 维：第 5 次失败（窗口内失败数含本行达 DeviceFailLimit）→
// lockouts upsert until=now+Lock，自下一请求 Check 生效（第 5 次请求本身 401）。
func (l *Limiter) Record(ctx context.Context, subjectKind, subject string, ok bool, now time.Time) error {
	if _, err := l.DB.Exec(ctx,
		`INSERT INTO auth_attempts (subject_kind, subject, ok, created_at) VALUES ($1, $2, $3, $4)`,
		subjectKind, subject, ok, now); err != nil {
		return err
	}
	if subjectKind != KindDevice || ok {
		return nil
	}
	var n int
	if err := l.DB.QueryRow(ctx,
		`SELECT count(*) FROM auth_attempts
		   WHERE subject_kind = $1 AND subject = $2 AND ok = false AND created_at >= $3`,
		KindDevice, subject, now.Add(-attemptWindow)).Scan(&n); err != nil {
		return err
	}
	if n < DeviceFailLimit {
		return nil
	}
	// upsert：已锁设备在锁内继续失败时刷新 until（锁不因重复失败而提前失效）
	_, err := l.DB.Exec(ctx,
		`INSERT INTO lockouts (subject_kind, subject, until, reason)
		 VALUES ($1, $2, $3, $4)
		 ON CONFLICT (subject_kind, subject) DO UPDATE SET until = EXCLUDED.until, reason = EXCLUDED.reason`,
		KindDevice, subject, now.Add(Lock), "device_auth_failures")
	return err
}
