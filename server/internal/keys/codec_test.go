package keys

import (
	"bytes"
	"errors"
	"testing"
)

// mustDecode 测试辅助：正向用例中解码失败直接 Fatal。
func mustDecode(t *testing.T, s string) []byte {
	t.Helper()
	b, err := DecodeCrockford(s)
	if err != nil {
		t.Fatalf("DecodeCrockford(%q) 意外报错: %v", s, err)
	}
	return b
}

// mustEncode26 生成规范 26 字符串（16 字节定长密钥形态），供非规范填充位用例篡改末字符。
func mustEncode26(t *testing.T) string {
	t.Helper()
	b := bytes.Repeat([]byte{0xA5}, 16)
	s, err := EncodeCrockford(b, FixedKeyChars)
	if err != nil {
		t.Fatalf("EncodeCrockford 16 字节 → 26 字符意外报错: %v", err)
	}
	return s
}

// TestCrockfordRoundTripAllChars 覆盖全部 32 个字母表字符：每个字符置于 8 字符串
// 首位（其余补 '0'），Decode→Encode 必须还原原串（brief 步骤②：全 32 字符往返）。
func TestCrockfordRoundTripAllChars(t *testing.T) {
	if got := len(crockfordAlphabet); got != 32 {
		t.Fatalf("alphabet 长度 = %d, 期望 32", got)
	}
	for i := 0; i < len(crockfordAlphabet); i++ {
		s := string(crockfordAlphabet[i]) + "0000000"
		b := mustDecode(t, s)
		got, err := EncodeCrockford(b, TempKeyChars)
		if err != nil {
			t.Fatalf("EncodeCrockford(%x, %d) 意外报错: %v", b, TempKeyChars, err)
		}
		if got != s {
			t.Errorf("往返失败: %q → %x → %q", s, b, got)
		}
	}
}

// TestDecodeAliasMerge 归并等价（plan Review Focus 1）：I、L 与 1 解码一致，O 与 0 一致。
func TestDecodeAliasMerge(t *testing.T) {
	groups := []struct {
		base    string
		aliases []string
	}{
		{"A17K2M9Q", []string{"AI7K2M9Q", "AL7K2M9Q"}},
		{"A07K2M9Q", []string{"AO7K2M9Q"}},
	}
	for _, g := range groups {
		base := mustDecode(t, g.base)
		for _, alias := range g.aliases {
			got := mustDecode(t, alias)
			if !bytes.Equal(got, base) {
				t.Errorf("归并失败: Decode(%q) = %x, 期望与 Decode(%q) = %x 一致", alias, got, g.base, base)
			}
		}
	}
}

// TestDecodeStrictErrors 严格解码拒绝项（brief 步骤②）：U、小写、非法字符、空串、
// 非规范尾部填充位（合法编码篡改末字符为低 2 位非零的同字母表字符）。
func TestDecodeStrictErrors(t *testing.T) {
	valid26 := mustEncode26(t)
	cases := []struct {
		name string
		in   string
		want error
	}{
		{"单字符 U", "U", ErrInvalidEncoding},
		{"含 U 串", "AF7K2U9Q", ErrInvalidEncoding},
		{"小写串", "af7k2m9q", ErrInvalidEncoding},
		{"连字符不剥离", "AF7K-2M9Q", ErrInvalidEncoding},
		{"空串", "", ErrInvalidEncoding},
		{"末字符低 2 位非零", valid26[:25] + "V", ErrNonCanonical},
		{"末字符最低位非零", valid26[:25] + "1", ErrNonCanonical},
		{"孤立 1 尾部 5 位填充非零", "1", ErrNonCanonical},
	}
	for _, tc := range cases {
		_, err := DecodeCrockford(tc.in)
		if !errors.Is(err, tc.want) {
			t.Errorf("DecodeCrockford(%q) err = %v, 期望 %v (%s)", tc.in, err, tc.want, tc.name)
		}
	}
}

// TestKeyCharsEntropy 断言 26/8 字符的长度与熵位覆盖（plan「常量」表：130≥128、40=40）
// 及定长往返与 Encode 超容量报错。
func TestKeyCharsEntropy(t *testing.T) {
	if got := FixedKeyChars * 5; got != 130 || got < 128 {
		t.Errorf("FixedKeyChars*5 = %d, 期望 130 且 ≥128", got)
	}
	if got := TempKeyChars * 5; got != 40 {
		t.Errorf("TempKeyChars*5 = %d, 期望 40", got)
	}

	fixed := bytes.Repeat([]byte{0x37}, 16)
	s26, err := EncodeCrockford(fixed, FixedKeyChars)
	if err != nil {
		t.Fatalf("EncodeCrockford 16 字节意外报错: %v", err)
	}
	if len(s26) != FixedKeyChars {
		t.Errorf("编码长度 = %d, 期望 %d", len(s26), FixedKeyChars)
	}
	if got := mustDecode(t, s26); !bytes.Equal(got, fixed) {
		t.Errorf("fixed 往返失败: %x → %s → %x", fixed, s26, got)
	}

	temp := []byte{1, 2, 3, 4, 5}
	s8, err := EncodeCrockford(temp, TempKeyChars)
	if err != nil {
		t.Fatalf("EncodeCrockford 5 字节意外报错: %v", err)
	}
	if len(s8) != TempKeyChars {
		t.Errorf("编码长度 = %d, 期望 %d", len(s8), TempKeyChars)
	}
	if got := mustDecode(t, s8); !bytes.Equal(got, temp) {
		t.Errorf("temp 往返失败: %x → %s → %x", temp, s8, got)
	}

	if _, err := EncodeCrockford(make([]byte, 17), FixedKeyChars); !errors.Is(err, ErrOverflow) {
		t.Errorf("17 字节 → 26 字符期望 ErrOverflow, 得 %v", err)
	}
	if _, err := EncodeCrockford(make([]byte, 6), TempKeyChars); !errors.Is(err, ErrOverflow) {
		t.Errorf("6 字节 → 8 字符期望 ErrOverflow, 得 %v", err)
	}
}

// TestCanonicalize 规范化（brief 步骤②）：小写+连字符 → 裸大写串；
// 别名 I/L/O/U 必须报错（Decode 会静默归并，放行即产生别名混淆）；非规范填充位报错。
func TestCanonicalize(t *testing.T) {
	got, err := Canonicalize("af7k-2m9q")
	if err != nil {
		t.Fatalf("Canonicalize(\"af7k-2m9q\") 意外报错: %v", err)
	}
	if got != "AF7K2M9Q" {
		t.Errorf("Canonicalize(\"af7k-2m9q\") = %q, 期望 \"AF7K2M9Q\"", got)
	}

	if got, err := Canonicalize("AF7K2M9Q"); err != nil || got != "AF7K2M9Q" {
		t.Errorf("已规范串应原样返回, 得 (%q, %v)", got, err)
	}

	for _, s := range []string{"af7k-2m9i", "AF7K2M9L", "AF7K2M9O", "AF7K2M9U"} {
		if _, err := Canonicalize(s); err == nil {
			t.Errorf("Canonicalize(%q) 含别名字符, 期望报错得 nil", s)
		}
	}

	if _, err := Canonicalize(mustEncode26(t)[:25] + "V"); !errors.Is(err, ErrNonCanonical) {
		t.Errorf("非规范填充位期望 ErrNonCanonical, 得 %v", err)
	}

	if _, err := Canonicalize("----"); err == nil {
		t.Error("全连字符（规范化后为空串）期望报错, 得 nil")
	}
	if _, err := Canonicalize("AF7K2M9Q "); !errors.Is(err, ErrInvalidEncoding) {
		t.Errorf("尾随空格期望 ErrInvalidEncoding, 得 %v", err)
	}
	// Unicode 膨胀特例钉死：ToUpper 会把 ß 映射为 SS（合法密钥串），ASCII 大写必须拒绝
	if _, err := Canonicalize("ß7K2M9Q"); !errors.Is(err, ErrInvalidEncoding) {
		t.Errorf("Unicode 膨胀字符期望 ErrInvalidEncoding, 得 %v", err)
	}
}
