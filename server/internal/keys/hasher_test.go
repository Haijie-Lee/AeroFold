package keys

import (
	"encoding/base64"
	"errors"
	"strings"
	"testing"

	"golang.org/x/crypto/argon2"
)

// 固定向量（brief 步骤③）：expectedEncoded 按 plan 规则 C「首跑生成回填」——
// 占位空串使本用例在实现落地后保持红，取首跑输出回填后转绿。
const (
	fixedVectorPlaintext = "AF7K-2M9Q"
	fixedVectorPepper    = "0123456789abcdef0123456789abcdef"
	// expectedEncoded 为首跑 Hash 输出回填值（plan 规则 C）；TestFixedVector 以独立
	// oracle 重算校验，防止 Hash/Verify 同漂移。
	expectedEncoded = "$argon2id$v=19$m=65536,t=3,p=4$qZPBOu4kWzxua/CyHX8kKA$Lg+6Y/ISQ7AF7EQZcZmfXRKv1UP2T1zzoAl9JTE8L5o"
)

// argon2Header 为编码串头部逐字期望值（plan Review Focus 2）。
const argon2Header = "$argon2id$v=19$m=65536,t=3,p=4$"

func newTestHasher() *Hasher { return &Hasher{Pepper: []byte(fixedVectorPepper)} }

func mustHash(t *testing.T, h *Hasher, canonical string) string {
	t.Helper()
	enc, err := h.Hash(canonical)
	if err != nil {
		t.Fatalf("Hash(%q) 意外报错: %v", canonical, err)
	}
	return enc
}

// TestHashSaltUnique 同输入两次 Hash 随机盐必产生不同编码串，且两次结果均可 Verify。
func TestHashSaltUnique(t *testing.T) {
	h := newTestHasher()
	a := mustHash(t, h, "AF7K2M9Q")
	b := mustHash(t, h, "AF7K2M9Q")
	if a == b {
		t.Error("同输入两次 Hash 的编码串相同, 随机盐未生效")
	}
	for _, enc := range []string{a, b} {
		if ok, err := h.Verify(enc, "AF7K2M9Q"); err != nil || !ok {
			t.Errorf("Verify(Hash 输出) = (%v, %v), 期望 (true, nil)", ok, err)
		}
	}
}

// TestHasherVerify 验证正/反例与篡改 tag：反例返回 (false, nil) 而非报错。
func TestHasherVerify(t *testing.T) {
	h := newTestHasher()
	enc := mustHash(t, h, "AF7K2M9Q")

	if ok, err := h.Verify(enc, "AF7K2M9Q"); err != nil || !ok {
		t.Errorf("Verify 正例 = (%v, %v), 期望 (true, nil)", ok, err)
	}
	if ok, err := h.Verify(enc, "AF7K2M9R"); err != nil || ok {
		t.Errorf("Verify 反例 = (%v, %v), 期望 (false, nil)", ok, err)
	}

	// 篡改 tag 末字符（保持合法 b64）：口令不符语义, 应为 (false, nil)
	last := enc[len(enc)-1]
	flipped := byte('A')
	if last == 'A' {
		flipped = 'B'
	}
	tampered := enc[:len(enc)-1] + string(flipped)
	ok, err := h.Verify(tampered, "AF7K2M9Q")
	if err != nil || ok {
		t.Errorf("Verify 篡改 tag = (%v, %v), 期望 (false, nil)", ok, err)
	}
}

// TestHasherEncodedHeader 编码头逐字断言（brief 步骤②）。
func TestHasherEncodedHeader(t *testing.T) {
	enc := mustHash(t, newTestHasher(), "AF7K2M9Q")
	if !strings.HasPrefix(enc, argon2Header) {
		t.Errorf("编码头非逐字匹配:\n 得: %q\n 期望前缀: %q", enc[:min(len(enc), 40)], argon2Header)
	}
	// 结构：$argon2id $ v=19 $ m=… $ salt $ tag → 5 个 '$' 6 段
	if got := strings.Count(enc, "$"); got != 5 {
		t.Errorf("'$' 数 = %d, 期望 5", got)
	}
}

// TestVerifyParamMismatch 参数漂移/结构非法必须报错而非静默重算（brief 步骤②；
// plan Review Focus 2）。参数与常量不一致 → ErrParamMismatch；结构/b64 非法 → ErrMalformedHash。
func TestVerifyParamMismatch(t *testing.T) {
	h := newTestHasher()
	base := mustHash(t, h, "AF7K2M9Q")
	saltPart := strings.Split(base, "$")[4]

	cases := []struct {
		name    string
		encoded string
		want    error
	}{
		{"m 漂移", strings.Replace(base, "$m=65536,", "$m=32768,", 1), ErrParamMismatch},
		{"t 漂移", strings.Replace(base, ",t=3,", ",t=4,", 1), ErrParamMismatch},
		{"p 漂移", strings.Replace(base, ",p=4$", ",p=2$", 1), ErrParamMismatch},
		{"v 漂移", strings.Replace(base, "$v=19$", "$v=18$", 1), ErrParamMismatch},
		{"tag 长度漂移", argon2Header + saltPart + "$AAAA", ErrParamMismatch},
		{"算法漂移", strings.Replace(base, "argon2id", "argon2i", 1), ErrMalformedHash},
		{"非 PHC 串", "not-a-phc-string", ErrMalformedHash},
		{"段数不足", argon2Header, ErrMalformedHash},
		{"盐非 b64", argon2Header + "!!!$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA", ErrMalformedHash},
	}
	for _, tc := range cases {
		ok, err := h.Verify(tc.encoded, "AF7K2M9Q")
		if ok || !errors.Is(err, tc.want) {
			t.Errorf("Verify(%s) = (%v, %v), 期望 (false, %v)", tc.name, ok, err, tc.want)
		}
	}
}

// TestFixedVector 固定向量：回填串必须等于按钉死顺序 canonical+pepper 独立重算的结果
// （oracle 不经 Hasher, 防 Hash/Verify 同漂移），且 Verify 正/反例行为正确。
func TestFixedVector(t *testing.T) {
	h := newTestHasher()
	canonical, err := Canonicalize(fixedVectorPlaintext)
	if err != nil {
		t.Fatalf("Canonicalize(%q) 意外报错: %v", fixedVectorPlaintext, err)
	}
	if canonical != "AF7K2M9Q" {
		t.Fatalf("固定向量 canonical = %q, 期望 \"AF7K2M9Q\"", canonical)
	}

	if expectedEncoded == "" {
		// 回填阶段：首跑输出真实串后人工回填 expectedEncoded, 此分支随之消失
		got := mustHash(t, h, canonical)
		t.Fatalf("expectedEncoded 尚未回填; 首跑结果: %s", got)
	}

	if !strings.HasPrefix(expectedEncoded, argon2Header) {
		t.Fatalf("回填串头部不合法: %q", expectedEncoded)
	}
	parts := strings.Split(expectedEncoded, "$")
	if len(parts) != 6 {
		t.Fatalf("回填串段数 = %d, 期望 6", len(parts))
	}
	salt, err := base64.RawStdEncoding.DecodeString(parts[4])
	if err != nil {
		t.Fatalf("回填串 salt 非法: %v", err)
	}
	// 独立 oracle：IDKey 输入顺序钉死 canonical+pepper, 参数换算 KiB 只除一次 1024
	wantTag := argon2.IDKey([]byte(canonical+fixedVectorPepper), salt, Argon2Time, Argon2Memory/1024, Argon2Threads, 32)
	want := argon2Header + parts[4] + "$" + base64.RawStdEncoding.EncodeToString(wantTag)
	if expectedEncoded != want {
		t.Fatalf("固定向量不匹配:\n 回填: %s\n 重算: %s", expectedEncoded, want)
	}

	if ok, err := h.Verify(expectedEncoded, canonical); err != nil || !ok {
		t.Errorf("Verify(固定向量) = (%v, %v), 期望 (true, nil)", ok, err)
	}
	if ok, err := h.Verify(expectedEncoded, "ZZZZZZZZ"); err != nil || ok {
		t.Errorf("Verify(固定向量, 反例) = (%v, %v), 期望 (false, nil)", ok, err)
	}
}
