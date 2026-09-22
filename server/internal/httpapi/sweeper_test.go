package httpapi

// sweeper 终态清理接线单测（U-M1-04 Task 4 ①）：dropTerminalCandidates 的三桶
// 并集语义、nil 容忍与幂等。fakeClock 推进触发真迁移的端到端面（Sweep 需真 PG）
// 归集成用例 TestCandidatesClearedAfterDrop（candidates_integration_test.go）——
// 本机无 Docker，该面只写不跑（brief 纪律），本地单测以 Store 真实例直注覆盖接线
// 逻辑本身。

import (
	"testing"

	"github.com/Haijie-Lee/AeroFold/server/internal/candidates"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
)

// TestDropTerminalCandidatesThreeBuckets 三桶并集逐一 Drop（§7 时序 5）：结果集
// 内会话双端候选清空（Peer 返回空），结果集外会话原样保留——排除「全局清空」
// 假阳性；同桶重放不误伤（Store.Drop 幂等契约）。
func TestDropTerminalCandidatesThreeBuckets(t *testing.T) {
	st := candidates.New()
	add := func(sid string) {
		for _, party := range []string{"sender-dev", "receiver-dev"} {
			if _, _, err := st.Add(sid, party, []candidates.Candidate{
				{Type: candidates.TypeLAN, IP: "192.168.1.1", Port: 5000, Priority: 1},
			}); err != nil {
				t.Fatalf("Add %s/%s: %v", sid, party, err)
			}
		}
	}
	const kept = "sess-untouched"
	for _, sid := range []string{"sess-confirm", "sess-idle", "sess-abandoned", kept} {
		add(sid)
	}
	d := sessionDeps{Candidates: st}
	dropTerminalCandidates(d, session.SweepResult{
		ConfirmExpired: []string{"sess-confirm"},
		IdleExpired:    []string{"sess-idle"},
		Abandoned:      []string{"sess-abandoned"},
	})
	for _, sid := range []string{"sess-confirm", "sess-idle", "sess-abandoned"} {
		for _, party := range []string{"sender-dev", "receiver-dev"} {
			if got := st.Peer(sid, party); len(got) != 0 {
				t.Fatalf("Peer(%s, %s) = %+v, want 空（三桶终态均 Drop）", sid, party, got)
			}
		}
	}
	for _, party := range []string{"sender-dev", "receiver-dev"} {
		if got := st.Peer(kept, party); len(got) != 1 {
			t.Fatalf("Peer(%s, %s) = %d 条, want 保留 1 条（结果集外不动）", kept, party, len(got))
		}
	}
	// 同桶重放：幂等且不波及保留会话
	dropTerminalCandidates(d, session.SweepResult{ConfirmExpired: []string{"sess-confirm"}})
	if got := st.Peer(kept, "sender-dev"); len(got) != 1 {
		t.Fatalf("replay 后 Peer = %d 条, want 仍 1（幂等 + 不误伤）", len(got))
	}
}

// TestDropTerminalCandidatesNilStore nil 容忍：单测/既有装配（TestSweeperExpires
// PendingPushesTimeout）不带 Candidates 字段，清扫循环不得 panic（同 Files 判例）。
func TestDropTerminalCandidatesNilStore(t *testing.T) {
	dropTerminalCandidates(sessionDeps{}, session.SweepResult{
		ConfirmExpired: []string{"s1"}, IdleExpired: []string{"s2"}, Abandoned: []string{"s3"},
	})
}
