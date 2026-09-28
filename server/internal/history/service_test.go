package history

// 纯函数单测（UR-01 T1）：cursor 编解码 round-trip + 畸形输入表驱动 + limit 钳制。
// 不涉网不涉 DB——List 的 SQL 面由 httpapi integration 测试跑真 PG 覆盖。

import (
	"errors"
	"testing"
	"time"
)

func TestClampLimit(t *testing.T) {
	cases := []struct {
		name string
		in   int
		want int
	}{
		{"negative defaults", -5, 50},
		{"zero defaults", 0, 50},
		{"one passes", 1, 1},
		{"default boundary", 50, 50},
		{"upper boundary", 200, 200},
		{"over clamps", 201, 200},
		{"far over clamps", 999, 200},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := clampLimit(tc.in); got != tc.want {
				t.Fatalf("clampLimit(%d) = %d, want %d", tc.in, got, tc.want)
			}
		})
	}
}

func TestCursorRoundTrip(t *testing.T) {
	cases := []struct {
		name string
		at   time.Time
		id   string
	}{
		{"utc nanos", time.Date(2026, 9, 28, 12, 0, 0, 123456789, time.UTC), "sess_abc"},
		{"zero nanos trimmed by RFC3339Nano", time.Date(2026, 1, 2, 3, 4, 5, 0, time.UTC), "sess_x"},
		{"non-utc zone normalizes to same instant", time.Date(2026, 9, 28, 20, 0, 0, 999999999, time.FixedZone("CST", 8*3600)), "sess_y"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			cur := encodeCursor(tc.at, tc.id)
			gotAt, gotID, err := decodeCursor(cur)
			if err != nil {
				t.Fatalf("decodeCursor(%q): %v", cur, err)
			}
			// 时刻相等即可（编码侧 UTC 归一，时区不需保形）；纳秒精度不丢——
			// 同刻多行的次序由第二段 session_id 复合区分
			if !gotAt.Equal(tc.at) {
				t.Errorf("instant = %v, want %v", gotAt, tc.at)
			}
			if gotID != tc.id {
				t.Errorf("id = %q, want %q", gotID, tc.id)
			}
		})
	}
}

func TestDecodeCursorMalformed(t *testing.T) {
	cases := []struct {
		name   string
		cursor string
	}{
		{"no comma", "garbage"},
		{"empty", ""},
		{"bad month", "2026-13-45T00:00:00Z,sess_x"},
		{"not a timestamp", "someday,sess_x"},
		{"id itself is invalid timestamp", "sess_x,2026-09-28T00:00:00Z"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			_, _, err := decodeCursor(tc.cursor)
			// 统一哨兵可判：HTTP 层据此映射 400 而非 500（allowlist 同判例）
			if !errors.Is(err, ErrMalformedCursor) {
				t.Fatalf("decodeCursor(%q) err = %v, want ErrMalformedCursor", tc.cursor, err)
			}
		})
	}
}
