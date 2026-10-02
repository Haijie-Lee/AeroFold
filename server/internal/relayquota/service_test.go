package relayquota

import (
	"errors"
	"math"
	"strings"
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

// TestRecordAuthoritativeSQLShape 纸面锚（SEC-05 T3 步骤 5）：断言 RecordAuthoritative
// 三 SQL 常量包含关键形态，防模板漂移——G7 表别名限定勘误形态（CI 36131328971：
// DO UPDATE 裸列名 42702/EXCLUDED 错列名 42703）逐字锚定。真库语义=CI 首跑闭合
// （integration 家族 DATABASE_URL 门控，本地 skip——skip≠证据，CI-deferred）。
func TestRecordAuthoritativeSQLShape(t *testing.T) {
	cases := []struct {
		name, sql, want string
	}{
		{"event idempotent key", recordAuthEventSQL, "ON CONFLICT (session_id, reporter) DO NOTHING"},
		{"host delta base", recordAuthHostSQL, "reporter = 'host'"},
		{"ledger alias qualified", recordAuthLedgerSQL, "AS dru"},
		{"ledger delta expression", recordAuthLedgerSQL, "dru.bytes_used + EXCLUDED.bytes_used"},
	}
	for _, tc := range cases {
		if !strings.Contains(tc.sql, tc.want) {
			t.Errorf("%s: SQL 缺关键形态 %q（模板漂移）：%q", tc.name, tc.want, tc.sql)
		}
	}
}
