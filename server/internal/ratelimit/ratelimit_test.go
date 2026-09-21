package ratelimit

import (
	"testing"
	"time"
)

// TestBackoffFor 退避阶梯纯函数（plan 常量 BackoffSteps=[0,2,5,15,60]s，
// 取 BackoffSteps[min(n,4)]；R-RATELIMIT-SURFACE 唯一外露点）。
func TestBackoffFor(t *testing.T) {
	cases := []struct {
		n    int
		want time.Duration
	}{
		{0, 0}, // 阶梯首项（防御负计数）
		{1, 2 * time.Second},
		{2, 5 * time.Second},
		{3, 15 * time.Second},
		{4, 60 * time.Second},
		{5, 60 * time.Second},  // min(5,4)=4 → 顶格
		{20, 60 * time.Second}, // IP 维超限时 n=20 → 仍顶格
		{-3, 0},                // 负数钳到首项
	}
	for _, tc := range cases {
		if got := backoffFor(tc.n); got != tc.want {
			t.Errorf("backoffFor(%d) = %v, want %v", tc.n, got, tc.want)
		}
	}
}
