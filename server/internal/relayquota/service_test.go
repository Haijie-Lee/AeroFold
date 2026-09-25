package relayquota

import (
	"errors"
	"math"
	"testing"
)

// TestEvaluate 谓词纯函数表驱动（plan 矩阵「谓词（fail-open 在此层）」逐条）：
// err!=nil → 放行 + Degraded + Left 钉 MaxInt64（R2-B1：禁零值——零值会让上层
// left<=0 判定先触发变 fail-closed）；unlimited → 放行；left<=0 → 拒；left>0 → 放行。
func TestEvaluate(t *testing.T) {
	cases := []struct {
		name string
		v    Verdict
		err  error
		want Verdict
	}{
		{"pg error fail-open", Verdict{Left: 0}, errors.New("db down"),
			Verdict{Allowed: true, Degraded: true, Left: math.MaxInt64}},
		{"unlimited allowed", Verdict{Left: math.MaxInt64, Unlimited: true}, nil,
			Verdict{Allowed: true, Left: math.MaxInt64, Unlimited: true}},
		{"exhausted blocked", Verdict{Left: 0}, nil,
			Verdict{Allowed: false, Left: 0}},
		{"over quota negative left blocked", Verdict{Left: -5}, nil,
			Verdict{Allowed: false, Left: -5}},
		{"positive left allowed", Verdict{Left: 42}, nil,
			Verdict{Allowed: true, Left: 42}},
	}
	for _, tc := range cases {
		if got := Evaluate(tc.v, tc.err); got != tc.want {
			t.Errorf("%s: Evaluate(%+v, %v) = %+v, want %+v", tc.name, tc.v, tc.err, got, tc.want)
		}
	}
}
