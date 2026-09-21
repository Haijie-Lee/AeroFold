package keys

import (
	"testing"
	"time"
)

// State() 派生优先级与严格时间边界（plan Review Focus 3）：
//   - 过期判定 expires_at < now（恰好相等不算过期）
//   - 宽限判定 now <= grace_expires_at（恰好相等算宽限内）
//   - 优先级 revoked > used > expired > grace > active
//   - R-STATE-GRACE（编排者裁定，压过 brief 直译）：rotated 行（grace_expires_at
//     非空）宽限滑出后派生 revoked，不回落 active
//
// 全部注入 now 构造，零 sleep（GC5）。
func TestStatePriorityAndBoundaries(t *testing.T) {
	t0 := time.Date(2026, 9, 22, 12, 0, 0, 0, time.UTC)
	expiredAt := t0.Add(-1 * time.Second)     // 已过有效期
	notExpiredAt := t0.Add(600 * time.Second) // 有效期内
	yes := t0
	no := (*time.Time)(nil)

	cases := []struct {
		name string
		rec  Record
		now  time.Time
		want string
	}{
		{"active within expiry", Record{ExpiresAt: &notExpiredAt}, t0, "active"},
		{"expires_at == now is NOT expired (strict <)", Record{ExpiresAt: &yes}, t0, "active"},
		{"expires_at < now is expired", Record{ExpiresAt: &expiredAt}, t0, "expired"},
		{"grace nil with past expiry", Record{ExpiresAt: &expiredAt, GraceExpiresAt: no}, t0, "expired"},
		// grace 只在 expires_at 未过时可达（优先级 expired > grace）：宽限主场景是
		// rotated fixed（expires_at=NeverExpires 恒不 expired）
		{"grace at now == grace_expires_at (inclusive)", Record{ExpiresAt: &notExpiredAt, GraceExpiresAt: &yes}, t0, "grace"},
		{"expired beats still-open grace window (priority)", Record{ExpiresAt: &expiredAt, GraceExpiresAt: &notExpiredAt}, t0, "expired"},
		{"rotated fixed within grace", Record{ExpiresAt: &NeverExpires, GraceExpiresAt: &notExpiredAt}, t0, "grace"},
		{"expired beats grace window even when grace slid", Record{ExpiresAt: &expiredAt, GraceExpiresAt: &yes}, t0.Add(time.Nanosecond), "expired"},
		{"used beats expired and grace", Record{ExpiresAt: &expiredAt, GraceExpiresAt: &yes, UsedAt: &yes}, t0, "used"},
		{"revoked beats used/expired/grace", Record{ExpiresAt: &expiredAt, GraceExpiresAt: &yes, UsedAt: &yes, RevokedAt: &yes}, t0, "revoked"},
		{"fixed NeverExpires never expires", Record{ExpiresAt: &NeverExpires}, time.Date(9999, 12, 31, 23, 59, 59, 0, time.UTC), "active"},
		// R-STATE-GRACE：宽限滑出 → revoked（不回落 active）；used/revoked_at 仍按优先级压过
		{"rotated fixed one ns past grace is revoked (R-STATE-GRACE)", Record{ExpiresAt: &NeverExpires, GraceExpiresAt: &yes}, t0.Add(time.Nanosecond), "revoked"},
		{"rotated fixed well past grace is revoked", Record{ExpiresAt: &NeverExpires, GraceExpiresAt: &notExpiredAt}, t0.Add(601 * time.Second), "revoked"},
		{"used beats slid grace", Record{ExpiresAt: &NeverExpires, GraceExpiresAt: &yes, UsedAt: &yes}, t0.Add(time.Nanosecond), "used"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := State(tc.rec, tc.now); got != tc.want {
				t.Fatalf("State = %q, want %q (rec: %+v, now: %v)", got, tc.want, tc.rec, tc.now)
			}
		})
	}
}
