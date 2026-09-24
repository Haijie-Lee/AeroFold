package httpapi

// relayoffer_handler 纯函数单测（U-M2-03 T2；无 DB 无 tag——真 PG/Redis 集成面
// 归 relayoffer_integration_test.go）：状态门槛 13 态闭集全枚举表驱动（§3.1
// 状态集合的机器钉子）+ 当事方→票角色映射的 handler 侧唯一读点（R2 冻结锚）。

import (
	"testing"

	"github.com/Haijie-Lee/AeroFold/server/internal/session"
)

// TestRelayOfferStateAllowed 13 态全枚举 + 越集串表驱动：accepted 及其后全部
// 非终态（7 态）可发；pending 与五终态拒绝；未知/形变串经 ValidState 前置一并拒。
// 表内合法态恰 13 守卫闭世界——session 包 allStates 未导出，13 即 SRS §5.4 冻结
// 总数（session/state.go）；状态机扩态必炸本断言强制复审本表。
func TestRelayOfferStateAllowed(t *testing.T) {
	tests := []struct {
		name  string
		state string
		want  bool
	}{
		{"accepted", session.StateAccepted, true},
		{"connecting", session.StateConnecting, true},
		{"transferring", session.StateTransferring, true},
		{"relay_verifying", session.StateRelayVerifying, true},
		{"awaiting_consent", session.StateAwaitingConsent, true},
		{"paused", session.StatePaused, true},
		{"verifying", session.StateVerifying, true},
		{"pending 未 accepted", session.StatePending, false},
		{"rejected 终态", session.StateRejected, false},
		{"expired 终态", session.StateExpired, false},
		{"completed 终态", session.StateCompleted, false},
		{"failed 终态", session.StateFailed, false},
		{"abandoned 终态", session.StateAbandoned, false},
		{"空串", "", false},
		{"大小写形变", "Accepted", false},
		{"表外状态名", "failed_over", false},
	}
	covered := 0
	for _, tt := range tests {
		if got := relayOfferStateAllowed(tt.state); got != tt.want {
			t.Errorf("%s: relayOfferStateAllowed(%q) = %v, want %v", tt.name, tt.state, got, tt.want)
		}
		if session.ValidState(tt.state) {
			covered++
		}
	}
	if covered != 13 {
		t.Errorf("表内合法态 = %d, want 13（SRS §5.4 冻结总数；状态机扩态未复审）", covered)
	}
}

// TestRelayRoleOf 当事方→票角色（relayoffer.RoleMapping 单点消费）：sender→host、
// receiver→guest——映射颠倒会让票 role 错挂，attach 侧 4005/4003（R2）。
func TestRelayRoleOf(t *testing.T) {
	rec := session.Record{SenderDeviceID: "dev_sender", ReceiverDeviceID: "dev_receiver"}
	if got := relayRoleOf(rec, "dev_sender"); got != "host" {
		t.Errorf("relayRoleOf(sender) = %q, want host", got)
	}
	if got := relayRoleOf(rec, "dev_receiver"); got != "guest" {
		t.Errorf("relayRoleOf(receiver) = %q, want guest", got)
	}
}
