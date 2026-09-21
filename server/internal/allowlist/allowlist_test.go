package allowlist

import (
	"errors"
	"testing"
	"time"
)

// TestClampLimit limit 钳制单一出处：缺省 50、上限 200、超出钳制不报错（plan Task 6）。
func TestClampLimit(t *testing.T) {
	cases := []struct {
		in, want int
	}{
		{0, 50},  // 未传 = 缺省
		{-5, 50}, // 非法负值同缺省（与 keys.List 口径一致）
		{1, 1},
		{50, 50},
		{200, 200},
		{201, 200}, // 上限钳制
		{10000, 200},
	}
	for _, tc := range cases {
		if got := clampLimit(tc.in); got != tc.want {
			t.Errorf("clampLimit(%d) = %d, want %d", tc.in, got, tc.want)
		}
	}
}

// TestDecodeCursorRoundtrip 合法游标（<created_at RFC3339Nano>,<sender_device_id>）解析往返。
func TestDecodeCursorRoundtrip(t *testing.T) {
	at := time.Date(2026, 9, 22, 8, 30, 5, 123456789, time.UTC)
	raw := at.Format(time.RFC3339Nano) + ",dev_abcDEF123456789012345"
	gotAt, gotID, err := decodeCursor(raw)
	if err != nil {
		t.Fatalf("decodeCursor(%q): %v", raw, err)
	}
	if !gotAt.Equal(at) {
		t.Errorf("time = %v, want %v", gotAt, at)
	}
	if gotID != "dev_abcDEF123456789012345" {
		t.Errorf("id = %q, want dev_abcDEF123456789012345", gotID)
	}
}

// TestDecodeCursorMalformed 游标损坏判例同 keys：无逗号 / 坏时间戳 / 空串
// 统一 errors.Is 可判的 ErrMalformedCursor（HTTP 层映射 400）。
func TestDecodeCursorMalformed(t *testing.T) {
	cases := []string{
		"no-comma-at-all",            // 缺逗号
		"",                           // 空串
		"2026-09-22T08:00:00Z",       // 有时间无逗号
		"not-a-time,dev_x",           // 坏时间戳
		"2026-13-99T99:00:00Z,dev_x", // 字段越界
	}
	for _, cur := range cases {
		if _, _, err := decodeCursor(cur); !errors.Is(err, ErrMalformedCursor) {
			t.Errorf("decodeCursor(%q) err = %v, want ErrMalformedCursor", cur, err)
		}
	}
}
