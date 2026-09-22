package files

// files Service 单测（plan Task 1 ②，TDD 先红后绿）：NewID 形态与唯一性
//（对齐 session/state_test.go TestNewID 判例——R-M3：file_ 前缀 + 22 字符
// base64url）。纯内存，无 DB 依赖（无 tag 单测）；SQL 路径归集成测试（真 PG）。

import (
	"regexp"
	"testing"
)

// TestNewID 形态 = file_ + 22 字符 base64url（R-ID-FORM 判例，与 sess_/dev_/key_
// 同构），且可唯一生成。
func TestNewID(t *testing.T) {
	re := regexp.MustCompile(`^file_[A-Za-z0-9_-]{22}$`)
	seen := map[string]bool{}
	for i := 0; i < 100; i++ {
		id, err := NewID()
		if err != nil {
			t.Fatalf("NewID: %v", err)
		}
		if !re.MatchString(id) {
			t.Fatalf("NewID() = %q, 形态不符 file_+22 base64url", id)
		}
		if seen[id] {
			t.Fatalf("NewID 重复：%s", id)
		}
		seen[id] = true
	}
}
