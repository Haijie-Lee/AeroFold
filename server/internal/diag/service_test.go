package diag

// diag 纯函数矩阵单测（plan §9 全格逐字断言，TDD 先红后绿）：est 五格、
// needConfirm 三格、quotaExceeded 三格（含恰 100 边界——谓词严格大于）、
// statusOf 三格、NewCheckID UUIDv4 位断言（36 字符带连字符形态，0 基 14/19，
// 13/17 是去横线口径的陷阱位——§9 钉死）。Service DB 路径由集成测试覆盖
//（diag_integration_test.go，需 DATABASE_URL）。

import (
	"strings"
	"testing"
)

// strPtr §9 指定的测试内取址助手（statusOf 断言矩阵消费）。
func strPtr(s string) *string { return &s }

// TestEstBytesFor §9 est 五格逐字：bytes 随 includeRelay 翻倍、seconds 恒定
// （§4.2 est 裁定）；standard 沿用 quick 参数（Q8 Ruling）。
func TestEstBytesFor(t *testing.T) {
	for _, tc := range []struct {
		profile      string
		includeRelay bool
		wantBytes    int64
		wantSeconds  int
	}{
		{"quick", false, 30_000_000, 10},
		{"quick", true, 60_000_000, 10},
		{"deep", false, 225_000_000, 30},
		{"deep", true, 450_000_000, 30},
		{"standard", false, 30_000_000, 10},
	} {
		gotBytes, gotSeconds, ok := EstBytesFor(tc.profile, tc.includeRelay)
		if !ok {
			t.Fatalf("EstBytesFor(%q, %v) ok = false, want true", tc.profile, tc.includeRelay)
		}
		if gotBytes != tc.wantBytes || gotSeconds != tc.wantSeconds {
			t.Errorf("EstBytesFor(%q, %v) = (%d, %d), want (%d, %d)",
				tc.profile, tc.includeRelay, gotBytes, gotSeconds, tc.wantBytes, tc.wantSeconds)
		}
	}
	// 未知 profile → false（§6 签名契约：ok 返回值的存在意义）
	if _, _, ok := EstBytesFor("turbo", false); ok {
		t.Error(`EstBytesFor("turbo", false) ok = true, want false`)
	}
}

// TestNeedConfirm Q14 三格：仅 deep 需确认。
func TestNeedConfirm(t *testing.T) {
	if needConfirm("quick") {
		t.Error(`needConfirm("quick") = true, want false`)
	}
	if needConfirm("standard") {
		t.Error(`needConfirm("standard") = true, want false`)
	}
	if !needConfirm("deep") {
		t.Error(`needConfirm("deep") = false, want true`)
	}
}

// TestQuotaExceeded §9 三格含恰 100 边界：谓词严格大于（sum+incoming > quota）。
func TestQuotaExceeded(t *testing.T) {
	if quotaExceeded(60, 39, 100) {
		t.Error("quotaExceeded(60, 39, 100) = true, want false（99≤100 落表）")
	}
	if !quotaExceeded(60, 41, 100) {
		t.Error("quotaExceeded(60, 41, 100) = false, want true（101>100 拒）")
	}
	if quotaExceeded(60, 40, 100) {
		t.Error("quotaExceeded(60, 40, 100) = true, want false（恰 100 边界不拒——谓词严格大于）")
	}
}

// TestStatusOf §9 三格：completed 统一谓词四字段任一非空/非 NULL → completed。
func TestStatusOf(t *testing.T) {
	if got := statusOf(nil, strPtr("3.5"), "uplink", ""); got != "completed" {
		t.Errorf("statusOf(nil, %q, \"uplink\", \"\") = %q, want completed", "3.5", got)
	}
	if got := statusOf(strPtr("0"), nil, "", ""); got != "completed" {
		t.Errorf("statusOf(%q, nil, \"\", \"\") = %q, want completed", "0", got)
	}
	if got := statusOf(nil, nil, "", ""); got != "in_progress" {
		t.Errorf("statusOf(nil, nil, \"\", \"\") = %q, want in_progress", got)
	}
}

// TestNewCheckID UUIDv4 形态钉死：36 字符 8-4-4-4-12 带连字符、0 基 s[14]=='4'
// （version）、s[19] ∈ "89ab"（variant）、其余位十六进制、两次生成不同值。
func TestNewCheckID(t *testing.T) {
	s, err := NewCheckID()
	if err != nil {
		t.Fatalf("NewCheckID: %v", err)
	}
	if len(s) != 36 {
		t.Fatalf("len(checkID) = %d, want 36（UUID 带连字符形态）", len(s))
	}
	for _, i := range []int{8, 13, 18, 23} {
		if s[i] != '-' {
			t.Errorf("s[%d] = %q, want '-'（8-4-4-4-12 分组）", i, string(s[i]))
		}
	}
	// §9：位断言用带连字符口径的 0 基 14/19，勿用去横线口径的 13/17
	if s[14] != '4' {
		t.Errorf("s[14] = %q, want '4'（version 4）", string(s[14]))
	}
	if !strings.ContainsRune("89ab", rune(s[19])) {
		t.Errorf("s[19] = %q, want one of \"89ab\"（RFC 4122 variant）", string(s[19]))
	}
	for i := 0; i < len(s); i++ {
		if s[i] == '-' {
			continue
		}
		if !strings.ContainsRune("0123456789abcdef", rune(s[i])) {
			t.Errorf("s[%d] = %q, want lowercase hex digit", i, string(s[i]))
		}
	}
	s2, err := NewCheckID()
	if err != nil {
		t.Fatalf("NewCheckID (2nd): %v", err)
	}
	if s == s2 {
		t.Error("两次 NewCheckID 同值——随机源失效")
	}
}
