package session

// 状态机纯函数表驱动测试（plan Task 4 步骤④，TDD 先红后绿）：23 条 SRS + 3 条
// UR-05 完成上报边 + 2 条离线宽化边（2026-10-01 P0 裁定，撤销 F4）
//（SRS §5.4 边表 :1635-1657 = 2 条入口边 + 21 条状态边）、brief 逐条非法边拒绝
//（含 paused → connecting——R-Q7 撤销裁定钉死该边不存在）、13×13 闭世界核查、
// Terminal 五态、ValidState 全 13 态与拼写负向、NewID 形态、常量数值哨兵
//（R-CONTRACT-4 豁免句：断言即文档）。纯内存，无 DB 依赖（无 tag 单测）。

import (
	"regexp"
	"testing"
	"time"
)

// transitions 为 23 条 SRS + 3 条 UR-05 完成上报边 + 2 条离线宽化边的完整登记
// （plan §7 图逐行 + UR-05 D2 直迁边三行 + 2026-10-01 P0 裁定宽化边两行）。
// entry 行 = [*] 入口边，
// 无 from 形态故 Can 恒 false——落库入口由 Create 承担（集成测试断言两初态）。
var transitions = []struct {
	from, to string
	entry    bool
	can      bool
}{
	{"", StatePending, true, false},                          // [*] → pending：临时密钥配对请求
	{"", StateAccepted, true, false},                         // [*] → accepted：固定密钥白名单直通
	{StatePending, StateAccepted, false, true},               // 接收端接受
	{StatePending, StateRejected, false, true},               // 接收端拒绝
	{StatePending, StateExpired, false, true},                // 超过确认超时
	{StateAccepted, StateConnecting, false, true},            // 开始建链（并行候选竞速）
	{StateConnecting, StateTransferring, false, true},        // 直连建立且速率达标
	{StateConnecting, StateRelayVerifying, false, true},      // 直连全部失败 → 中继短探
	{StateConnecting, StateFailed, false, true},              // 严格直连模式下无可用路径
	{StateRelayVerifying, StateTransferring, false, true},    // 中继验收通过
	{StateRelayVerifying, StateAwaitingConsent, false, true}, // 低于门槛但高于绝对下限
	{StateRelayVerifying, StateFailed, false, true},          // 候选全部不达标
	{StateAwaitingConsent, StateTransferring, false, true},   // 用户确认继续
	{StateAwaitingConsent, StateFailed, false, true},         // 用户取消
	{StateTransferring, StateRelayVerifying, false, true},    // 直连劣化降级中继（须重新验收）
	{StateTransferring, StatePaused, false, true},            // 用户暂停 / 网络中断 / 接收端离线
	{StatePaused, StateTransferring, false, true},            // 恢复（断点续传 · 需接收端在线）
	{StatePaused, StateAbandoned, false, true},               // 超过保留期（默认 7 天）
	{StateTransferring, StateVerifying, false, true},         // 全部分片到位
	{StateVerifying, StateCompleted, false, true},            // 哈希校验通过
	{StateVerifying, StateTransferring, false, true},         // 校验失败，重传异常分片
	{StateTransferring, StateFailed, false, true},            // 重试超限
	{StateTransferring, StateExpired, false, true},           // 空闲超时
	{StateAccepted, StateCompleted, false, true},             // UR-05 D2（非 SRS 边——完成上报直迁）
	{StateConnecting, StateCompleted, false, true},           // UR-05 D2（非 SRS 边——完成上报直迁）
	{StateTransferring, StateCompleted, false, true},         // UR-05 D2（非 SRS 边——完成上报直迁）
	{StateAccepted, StatePaused, false, true},                // 接收端离线宽化裁定边（2026-10-01 P0，撤销 F4：accepted 传输中被杀端可暂停）
	{StateConnecting, StatePaused, false, true},              // 接收端离线宽化裁定边（同上裁定：connecting 建链中被杀端可暂停，让位 60s sweep failed）
}

// TestCanAllTransitions 逐条走查 28 行：26 条状态边 Can 必真；2 条入口边 Can 必假
// （[*] 不是状态，入口属 Create 职责）。行数守卫防登记表与 SRS+UR-05+离线宽化边表漂移。
func TestCanAllTransitions(t *testing.T) {
	if len(transitions) != 28 {
		t.Fatalf("登记行数 = %d, want 28（SRS §5.4 边表 :1635-1657 逐行 + UR-05 直迁边 3 行 + 离线宽化裁定边 2 行）", len(transitions))
	}
	canCount := 0
	for _, tr := range transitions {
		if got := Can(tr.from, tr.to); got != tr.can {
			t.Errorf("Can(%q, %q) = %v, want %v", tr.from, tr.to, got, tr.can)
		}
		if tr.can {
			canCount++
		}
	}
	if canCount != 26 {
		t.Fatalf("状态边数 = %d, want 26（28 条转移 = 26 状态边 + 2 入口边）", canCount)
	}
}

// TestCanClosedWorld 全 13×13 交叉积闭世界核查：邻接表恰 26 条边、集合外恒 false。
// 任何未来误加边（如「宽容边集」回潮）在此炸出——这是 R-Q7 的机器钉子。
func TestCanClosedWorld(t *testing.T) {
	flat := map[string]bool{}
	for from, tos := range edges {
		if !ValidState(from) {
			t.Fatalf("邻接表出现非 13 态的 from %q", from)
		}
		for to := range tos {
			if !ValidState(to) {
				t.Fatalf("邻接表出现非 13 态的 to %q", to)
			}
			flat[from+"->"+to] = true
		}
	}
	if len(flat) != 26 {
		t.Fatalf("邻接表边数 = %d, want 26", len(flat))
	}
	for _, tr := range transitions {
		if tr.entry {
			continue
		}
		if !flat[tr.from+"->"+tr.to] {
			t.Errorf("SRS 边 %q->%q 未登记进邻接表", tr.from, tr.to)
		}
	}
	for _, from := range allStates {
		for _, to := range allStates {
			if got, want := Can(from, to), flat[from+"->"+to]; got != want {
				t.Errorf("Can(%q, %q) = %v, want %v（闭世界：仅边表 26 条为真）", from, to, got, want)
			}
		}
	}
}

// TestCanIllegalEdges brief ④ 逐条非法边（闭世界测试的说明性登记，每条对应一次
// 真实误用面）。paused → connecting 为 R-Q7 撤销裁定钉子：恢复必须走 transferring。
func TestCanIllegalEdges(t *testing.T) {
	illegal := [][2]string{
		{StatePending, StateFailed},         // 未接受不可直接失败
		{StateCompleted, StateTransferring}, // 终态不可复活
		{StateRejected, StateAccepted},      // 终态不可复活
		{StatePaused, StateCompleted},       // 暂停必须经 transferring 回路
		{StateExpired, StatePending},        // 终态不可回到初始
		{StateAbandoned, StatePaused},       // 终态不可复活
		{StatePaused, StateConnecting},      // R-Q7：该边不存在
	}
	if len(illegal) < 7 {
		t.Fatalf("非法边用例 = %d, want ≥ 7（brief ④）", len(illegal))
	}
	for _, e := range illegal {
		if Can(e[0], e[1]) {
			t.Errorf("Can(%q, %q) = true, want false（非法边）", e[0], e[1])
		}
	}
}

// TestReportPathBranchMatrix POST path 状态门槛的 Q5 分支决策矩阵（Task 3 ②）：
// 三活态各 (from,to,migrate) 逐格钉死——connecting→transferring 迁移、transferring
// 仅列更新（无迁移）、paused→transferring 迁移（FR-4.6e 触发点）；accepted 无
// accepted→transferring 边（未报候选不得建链完成）、pending 与终态与其余活态
// 一律 ok=false（handler 层 409）。
func TestReportPathBranchMatrix(t *testing.T) {
	cases := []struct {
		state               string
		wantFrom, wantTo    string
		wantMigrate, wantOK bool
	}{
		{StateConnecting, StateConnecting, StateTransferring, true, true},
		{StateTransferring, StateTransferring, StateTransferring, false, true},
		{StatePaused, StatePaused, StateTransferring, true, true},
		{StateAccepted, "", "", false, false},
		{StatePending, "", "", false, false},
		{StateExpired, "", "", false, false}, // 终态
		{StateCompleted, "", "", false, false},
		{StateRelayVerifying, "", "", false, false},
		{StateAwaitingConsent, "", "", false, false},
		{StateVerifying, "", "", false, false},
		{"no_such_state", "", "", false, false},
	}
	for _, tc := range cases {
		from, to, migrate, ok := reportPathBranch(tc.state)
		if from != tc.wantFrom || to != tc.wantTo || migrate != tc.wantMigrate || ok != tc.wantOK {
			t.Errorf("reportPathBranch(%q) = (%q, %q, %v, %v), want (%q, %q, %v, %v)",
				tc.state, from, to, migrate, ok, tc.wantFrom, tc.wantTo, tc.wantMigrate, tc.wantOK)
		}
	}
}

// TestTerminal 五终态真、八活态与拼写负向假。
func TestTerminal(t *testing.T) {
	for _, s := range []string{StateCompleted, StateRejected, StateFailed, StateExpired, StateAbandoned} {
		if !Terminal(s) {
			t.Errorf("Terminal(%q) = false, want true", s)
		}
	}
	for _, s := range []string{StatePending, StateAccepted, StateConnecting, StateTransferring,
		StateRelayVerifying, StateAwaitingConsent, StatePaused, StateVerifying} {
		if Terminal(s) {
			t.Errorf("Terminal(%q) = true, want false", s)
		}
	}
	for _, s := range []string{"", "Completed", "expired "} {
		if Terminal(s) {
			t.Errorf("Terminal(%q) = true, want false（拼写负向）", s)
		}
	}
}

// TestValidState 全 13 态真；大小写/空白/拼写负向假（plan Task 4 步骤④ 逐字两例在内）。
func TestValidState(t *testing.T) {
	if len(allStates) != 13 {
		t.Fatalf("allStates = %d 项, want 13", len(allStates))
	}
	for _, s := range allStates {
		if !ValidState(s) {
			t.Errorf("ValidState(%q) = false, want true", s)
		}
		if Terminal(s) == false && Can(s, s) {
			t.Errorf("自环边 Can(%q, %q) 必假（SRS 边表无自环）", s, s)
		}
	}
	for _, s := range []string{"Pending", "connecting ", "", "transfering", "relay-verifying"} {
		if ValidState(s) {
			t.Errorf("ValidState(%q) = true, want false（拼写负向）", s)
		}
	}
}

// TestNewID 形态 = sess_ + 22 字符 base64url（R-ID-FORM），且可唯一生成。
func TestNewID(t *testing.T) {
	re := regexp.MustCompile(`^sess_[A-Za-z0-9_-]{22}$`)
	seen := map[string]bool{}
	for i := 0; i < 100; i++ {
		id, err := NewID()
		if err != nil {
			t.Fatalf("NewID: %v", err)
		}
		if !re.MatchString(id) {
			t.Fatalf("NewID() = %q, 形态不符 sess_+22 base64url", id)
		}
		if seen[id] {
			t.Fatalf("NewID 重复：%s", id)
		}
		seen[id] = true
	}
}

// TestConstants 常量数值哨兵（plan §5 常量表 session 段逐值；断言即文档，
// 防「统一/顺手改值」类漂移——与 presence 包双向哨兵同纪律）。
func TestConstants(t *testing.T) {
	if ConfirmTimeout != 120*time.Second {
		t.Errorf("ConfirmTimeout = %v, want 120s", ConfirmTimeout)
	}
	if IdleTimeout != 30*time.Minute {
		t.Errorf("IdleTimeout = %v, want 30m", IdleTimeout)
	}
	if AbandonedRetention != 7*24*time.Hour {
		t.Errorf("AbandonedRetention = %v, want 7d", AbandonedRetention)
	}
	if SweepInterval != 15*time.Second {
		t.Errorf("SweepInterval = %v, want 15s", SweepInterval)
	}
	if IDPrefix != "sess_" {
		t.Errorf("IDPrefix = %q, want sess_", IDPrefix)
	}
}
