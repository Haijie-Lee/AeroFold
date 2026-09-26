package httpapi

// sweeper（plan Task 6 步骤②逐字）：StartSweeper 经注入时钟以 session.SweepInterval
// 周期驱动 session.Sweep 三桶清扫（R-CONTRACT-5：定时判定全部经 clock——生产传
// ws.NewRealClock()，测试传 fakeClock 手动 Advance 零 sleep）。ConfirmExpired 桶
//（pending→expired）推 pair.timeout{"session_id"} 给 sender 与 receiver（§4 出站事件
// 表 C→S/R 行）；transferring→expired 与 paused→abandoned 只迁移不推送——本单元无
// 对应 WS 事件（挂起登记，编号 M1 收口统一分配）。

import (
	"context"
	"log/slog"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/session"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
)

// SessionDeps 为 sessionDeps 的导出别名：plan §9 main.go 装配段须构造该聚合传入
// StartSweeper，而 plan §6 定名小写（包外不可命名，§9 的调用形态按字面不可编译）
// ——别名是该自相矛盾的最小修正，字段与语义零改动。
type SessionDeps = sessionDeps

// StartSweeper 启动清扫循环。ticker = 链式 clock.AfterFunc（Clock 接口无 Ticker 抽象
// ——与 wsServe 心跳重挂同机制；fakeClock 同轮 Advance 内到期即触发，重挂参与同轮
// 判定，长 Advance 不丢拍）。ctx 取消后不再重挂（至多一次在途触发见 ctx 已取消后
// 空转返回），生产由 main 的 shutdown ctx 承载生命周期。
func StartSweeper(ctx context.Context, d sessionDeps, clock ws.Clock) {
	var sweep func()
	sweep = func() {
		if ctx.Err() != nil {
			return // 已取消：停止重挂，循环自然消亡
		}
		sweepOnce(ctx, d, clock.Now())
		clock.AfterFunc(session.SweepInterval, sweep)
	}
	clock.AfterFunc(session.SweepInterval, sweep)
}

// sweepOnce 单轮清扫 + ConfirmExpired 桶的 pair.timeout 双端推送 + 三桶终态会话
// 的候选缓存清理（§7 时序 5，U-M1-04 Task 4 接线）。清扫错误只记日志不上抛——
// sweeper 是伴生循环，单轮失败（DB 抖动）不得终止后续轮次。
func sweepOnce(ctx context.Context, d sessionDeps, now time.Time) {
	res, err := d.Sessions.Sweep(ctx, now)
	if err != nil {
		slog.Error("session sweep failed", "err", err)
		return
	}
	// §7 时序 5（U-M1-04 Task 4）：三桶终态迁移会话逐一 Drop 候选缓存——候选是
	// 瞬态转发数据（Q1），会话入终态后 GET 全状态可拉语义下恒返回空列表（R-C3
	// 一致面）。Drop 无错误返回（plan §6 签名：幂等 delete，brief「错误仅日志不
	// 中断清扫」由签名结构性满足）；置于 ConfirmExpired 早退之前，三桶全覆盖且不
	// 受推送路径失败影响。Candidates nil 容忍（单测环境 StartSweeper 不带该字段，
	// 同 sessionDeps.Files 判例）。
	dropTerminalCandidates(d, res)
	if len(res.ConfirmExpired) == 0 {
		return
	}
	// SweepResult 只含 session_id（Task 4 交付面）：按 id 批量回读当事方两端再推送。
	// 行已被并发删除则不出现于结果集——推送循环天然跳过，无需补查
	rows, err := d.Pool.Query(ctx,
		`SELECT session_id, sender_device_id, receiver_device_id FROM sessions WHERE session_id = ANY($1)`,
		res.ConfirmExpired)
	if err != nil {
		slog.Error("session sweep party lookup failed", "err", err)
		return
	}
	defer rows.Close()
	for rows.Next() {
		var sessionID, senderID, receiverID string
		if err := rows.Scan(&sessionID, &senderID, &receiverID); err != nil {
			slog.Error("session sweep party scan failed", "err", err)
			return
		}
		// 双端各推一帧（§4 逐字：C→S/R）；0 投递记 warn（hub 注释承诺观测点）
		for _, target := range [...]string{senderID, receiverID} {
			if n := d.Hub.Send(target, eventPairTimeout, pairTimeoutEvent{SessionID: sessionID}); n == 0 {
				slog.Warn("session event delivered to 0 connections", "event", eventPairTimeout, "session_id", sessionID)
			}
		}
	}
	if err := rows.Err(); err != nil {
		slog.Error("session sweep party iteration failed", "err", err)
	}
}

// dropTerminalCandidates §7 时序 5 落点：Sweep 四桶结果并集逐会话 Drop。独立成
// 函数仅为可测性（candidates.Store 真实例直注免 DB——sweeper_test.go）；调用方
// 唯一（sweepOnce），错误面不存在（Store.Drop 无返回值，幂等 no-op 契约）。
// ConnectTimeout 并入（U-C-01 T2/C-6）：滞留 connecting 会话候选缓存不 Drop 即
// TODO 2026-09-22 行危害原文，第四桶终态同享清理。
func dropTerminalCandidates(d sessionDeps, res session.SweepResult) {
	if d.Candidates == nil {
		return
	}
	for _, bucket := range [...][]string{res.ConfirmExpired, res.IdleExpired, res.Abandoned, res.ConnectTimeout} {
		for _, id := range bucket {
			d.Candidates.Drop(id)
		}
	}
}
