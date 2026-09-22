package keys

import (
	"context"
	"errors"
	"testing"
	"time"
)

// 无 tag 单测（plan R-CONTRACT-6 TDD）：钉死「Canonicalize 先于任何 DB 访问」与
// 「canonical 串短于 prefix 宽度先拒绝」两条次序约束——用零值 Service（DB=nil）
//
//	若实现先查库或先切片，这里将以 nil 指针 / slice 越界panic 形式变红。
func TestResolveGlobalRejectsBeforeDBAccess(t *testing.T) {
	svc := &Service{} // DB nil：任何先查库的实现都会 panic
	now := time.Now().UTC()
	ctx := context.Background()

	t.Run("canonicalize failure to ErrNotFound", func(t *testing.T) {
		// 含 I（Crockford 字母表外）与连字符混排：Canonicalize 必败
		for _, bad := range []string{"", "INVALID", "----", "AB-C/EF"} {
			if _, _, _, err := svc.ResolveByPlaintext(ctx, bad, now); !errors.Is(err, ErrNotFound) {
				t.Errorf("ResolveByPlaintext(%q) err = %v, want ErrNotFound", bad, err)
			}
			if _, err := svc.PrefixCandidates(ctx, bad); !errors.Is(err, ErrNotFound) {
				t.Errorf("PrefixCandidates(%q) err = %v, want ErrNotFound", bad, err)
			}
		}
	})

	t.Run("canonical shorter than prefix width to ErrNotFound", func(t *testing.T) {
		// "00" 是合法 canonical（尾部填充位为零）但只有 2 字符 < prefix 宽度：
		// 任何密钥（8/26 字符）都不可能命中，且 canonical[:4] 会越界——必须在查库前拒绝
		if _, _, _, err := svc.ResolveByPlaintext(ctx, "00", now); !errors.Is(err, ErrNotFound) {
			t.Errorf("ResolveByPlaintext(\"00\") err = %v, want ErrNotFound", err)
		}
		if _, err := svc.PrefixCandidates(ctx, "00"); !errors.Is(err, ErrNotFound) {
			t.Errorf("PrefixCandidates(\"00\") err = %v, want ErrNotFound", err)
		}
	})
}

// FixedKeyPrefixChars 必须是 prefixChars 的导出别名（plan §5 常量表：单一出处不双写）。
func TestFixedKeyPrefixCharsAlias(t *testing.T) {
	if FixedKeyPrefixChars != prefixChars {
		t.Fatalf("FixedKeyPrefixChars = %d, want alias of prefixChars = %d", FixedKeyPrefixChars, prefixChars)
	}
	if FixedKeyPrefixChars != 4 {
		t.Fatalf("FixedKeyPrefixChars = %d, want 4", FixedKeyPrefixChars)
	}
}
