package presence

// 哨兵单测（Task 3，无 tag）：钉死数值链双向口径（规则 H）与 Redis 键名逐字。
// 防两类反向改动：①「统一成 45 s 心跳」类常量漂移；②键前缀改名。
// 数值断言即文档（R-CONTRACT-4 测试字面豁免）。

import (
	"testing"
	"time"
)

func TestPresenceNumericChain(t *testing.T) {
	if HeartbeatInterval != 15*time.Second {
		t.Fatalf("HeartbeatInterval = %v, want 15s（C23：15 s 心跳）", HeartbeatInterval)
	}
	if MissedHeartbeatWindows != 3 {
		t.Fatalf("MissedHeartbeatWindows = %d, want 3（连续 3 次丢失）", MissedHeartbeatWindows)
	}
	// 双向哨兵：45 s 必须由 15 s × 3 派生——任一侧被单独改动即失败
	if PresenceTTL != HeartbeatInterval*MissedHeartbeatWindows {
		t.Fatalf("PresenceTTL = %v, want HeartbeatInterval×MissedHeartbeatWindows = %v",
			PresenceTTL, HeartbeatInterval*MissedHeartbeatWindows)
	}
	if PresenceTTL != 45*time.Second {
		t.Fatalf("PresenceTTL = %v, want 45s（判定上限）", PresenceTTL)
	}
	if PresencePollInterval != 5*time.Second {
		t.Fatalf("PresencePollInterval = %v, want 5s（客户端侧，服务端不消费）", PresencePollInterval)
	}
}

func TestPresenceKey(t *testing.T) {
	if got := Key("dev_x"); got != "af:presence:dev_x" {
		t.Fatalf("Key(dev_x) = %q, want af:presence:dev_x", got)
	}
	if got := Key(""); got != "af:presence:" {
		t.Fatalf("Key(\"\") = %q, want bare prefix", got)
	}
}
