// Package session 实现会话状态机（13 状态 / 28 条转移 = 23 条逐字 SRS §5.4 边表
// + 3 条 UR-05 完成上报直迁边 + 2 条离线宽化边，2026-10-01 P0 裁定）与
// sessions/transfer_events 持久化（plan §6 session Service 段 + §7 持久化点）。
//
// 纯函数（ValidState/Terminal/Can/NewID 与常量）在本文件；Service 写路径在
// service.go（条件 UPDATE 乐观并发 + 同事务事件成对落库）。
package session

import (
	"crypto/rand"
	"encoding/base64"
	"fmt"
	"time"
)

// 13 状态常量（plan §6 逐字；字面值逐字 SRS §5.4 :1635-1662，禁造状态——F4/GC2）。
const (
	StatePending, StateAccepted, StateRejected, StateExpired = "pending", "accepted", "rejected", "expired"
	StateConnecting, StateTransferring, StateRelayVerifying  = "connecting", "transferring", "relay_verifying"
	StateAwaitingConsent, StatePaused, StateVerifying        = "awaiting_consent", "paused", "verifying"
	StateCompleted, StateFailed, StateAbandoned              = "completed", "failed", "abandoned"
)

// allStates 为 13 态闭集切片（ValidState 的数据面、闭世界测试的枚举面共用）。
var allStates = []string{
	StatePending, StateAccepted, StateRejected, StateExpired,
	StateConnecting, StateTransferring, StateRelayVerifying,
	StateAwaitingConsent, StatePaused, StateVerifying,
	StateCompleted, StateFailed, StateAbandoned,
}

// states 为 13 态集合（ValidState O(1) 查询），从 allStates 派生避免双处维护。
var states = func() map[string]bool {
	m := make(map[string]bool, len(allStates))
	for _, s := range allStates {
		m[s] = true
	}
	return m
}()

// 时序与形态常量（plan §5 常量表 session 段 = 数值唯一出处，其余一律引用常量名
// ——R-CONTRACT-4）。SweepInterval 与 presence.HeartbeatInterval 同值但语义独立
// （sweeper 粒度 vs 心跳周期，常量表已显式登记，不得互相「归一」）。
const (
	ConfirmTimeout     = 120 * time.Second  // pending 确认超时（附录 A :2506）
	IdleTimeout        = 30 * time.Minute   // transferring 空闲超时（附录 A :2514）
	AbandonedRetention = 7 * 24 * time.Hour // paused 保留期（C21 :91）
	SweepInterval      = 15 * time.Second   // sweeper 周期（plan 裁定）
	// ConnectingSweepTimeout 为 Sweep 第四桶阈值（connecting 滞留判死 → failed，
	// U-C-01 T2/C-6）。60s 裁决依据：NFR-2.7 打洞预算 ≤12s 的 5 倍安全边，慢链路
	// 不误杀；relay_verifying 为独立态不承担 connecting 超时；60s = SweepInterval
	// 15s × 4，滞留至多多留一个清扫粒度档。
	ConnectingSweepTimeout = 60 * time.Second
	IDPrefix               = "sess_" // 会话 id 前缀（R-ID-FORM，与 dev_/key_ 同构）
)

// edges 为 26 条状态→状态边邻接表（闭集）。28 条转移 = 本表 26 条 + 2 条入口边
// （[*] → pending/accepted，无 from 形态，由 Create 承担）；5 行终态注记
// （终态 → [*]）不计边。闭世界语义：集合外任意 (from,to) 恒 false——含
// paused → connecting（R-Q7 撤销裁定：该边不存在，恢复必须经 transferring）。
// 26 = 21 条 SRS 状态边 +3 完成上报直迁边（UR-05 D2，非 SRS 边）+2 离线宽化边
// （accepted/connecting → paused：2026-10-01 P0 裁定，撤销 F4——RB-03 S-A 实测
// 全树无 transferring 写点，PauseByPeerOffline 原谓词成死代码）。
var edges = map[string]map[string]bool{
	StatePending:         {StateAccepted: true, StateRejected: true, StateExpired: true},
	StateAccepted:        {StateConnecting: true, StateCompleted: true, StatePaused: true},
	StateConnecting:      {StateTransferring: true, StateRelayVerifying: true, StateFailed: true, StateCompleted: true, StatePaused: true},
	StateRelayVerifying:  {StateTransferring: true, StateAwaitingConsent: true, StateFailed: true},
	StateAwaitingConsent: {StateTransferring: true, StateFailed: true},
	StateTransferring:    {StateRelayVerifying: true, StatePaused: true, StateVerifying: true, StateFailed: true, StateExpired: true, StateCompleted: true},
	StatePaused:          {StateTransferring: true, StateAbandoned: true},
	StateVerifying:       {StateCompleted: true, StateTransferring: true},
}

// ValidState 报告 s 是否 13 态之一（大小写/空白敏感，拼写负向由 state_test 钉死）。
func ValidState(s string) bool { return states[s] }

// Terminal 报告五终态（plan §7 图 24 行）。终态不计边：edges 无以其为 from 的行，
// 故 Terminal 态上 Can 恒 false。
func Terminal(s string) bool {
	switch s {
	case StateCompleted, StateRejected, StateFailed, StateExpired, StateAbandoned:
		return true
	default:
		return false
	}
}

// Can 报告 from→to 是否状态机允许的转移。非法迁移由 HTTP 层映射
// SESSION_STATE_CONFLICT/409（GC1 零新码；包级 ErrTransition 同码）。
func Can(from, to string) bool { return edges[from][to] }

// NewID 生成 sess_ + 22 字符 base64url 随机 id（R-ID-FORM）。16B 经
// RawURLEncoding 恰 22 字符无填充；crypto/rand 失败直接报错不降级。
func NewID() (string, error) {
	raw := make([]byte, 16)
	if _, err := rand.Read(raw); err != nil {
		return "", fmt.Errorf("session: read random: %w", err)
	}
	return IDPrefix + base64.RawURLEncoding.EncodeToString(raw), nil
}
