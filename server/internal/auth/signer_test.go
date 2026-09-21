package auth

import (
	"crypto/ed25519"
	"crypto/rand"
	"encoding/base64"
	"errors"
	"testing"
	"time"
)

// newTestSigner 生成随机 seed 的 Signer（单测无需固定密钥）。
func newTestSigner(t *testing.T) *Signer {
	t.Helper()
	seed := make([]byte, 32)
	if _, err := rand.Read(seed); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	s, err := NewSignerFromSeedB64(base64.StdEncoding.EncodeToString(seed))
	if err != nil {
		t.Fatalf("NewSignerFromSeedB64: %v", err)
	}
	return s
}

// TestSignerRoundTrip 钉核心不变量：Issue 的 token 可被 Verify 还原 device_id，
// 且 exp = now+TokenTTL（契约语义：device_token TTL 600 s）。
func TestSignerRoundTrip(t *testing.T) {
	s := newTestSigner(t)
	now := time.Now().UTC().Truncate(time.Second)

	tok, exp, err := s.Issue("dev_abc", now)
	if err != nil {
		t.Fatalf("Issue: %v", err)
	}
	if !exp.Equal(now.Add(TokenTTL)) {
		t.Errorf("expiresAt = %v, want %v", exp, now.Add(TokenTTL))
	}

	got, err := s.Verify(tok, now.Add(time.Second))
	if err != nil {
		t.Fatalf("Verify: %v", err)
	}
	if got != "dev_abc" {
		t.Errorf("deviceID = %q, want %q", got, "dev_abc")
	}
}

// TestSignerVerifyExpired 过期 token 必须 ErrDeviceAuth（契约裁定：过期归
// DEVICE_AUTH_FAILED，不另设码）；校验时点用参数 now 而非墙钟（F-时间注入）。
func TestSignerVerifyExpired(t *testing.T) {
	s := newTestSigner(t)
	now := time.Now().UTC()

	tok, _, err := s.Issue("dev_abc", now.Add(-2*TokenTTL))
	if err != nil {
		t.Fatalf("Issue: %v", err)
	}
	if _, err := s.Verify(tok, now); !errors.Is(err, ErrDeviceAuth) {
		t.Fatalf("Verify expired: err = %v, want ErrDeviceAuth", err)
	}
}

// TestSignerVerifyTampered 坏签（载荷被改）必须 ErrDeviceAuth。
func TestSignerVerifyTampered(t *testing.T) {
	s := newTestSigner(t)
	now := time.Now().UTC()

	tok, _, err := s.Issue("dev_abc", now)
	if err != nil {
		t.Fatalf("Issue: %v", err)
	}
	// 逐字节翻转 token 串中段一个字符，保证解析仍走 Verify 路径而非结构坏
	b := []byte(tok)
	if b[len(b)/2] == 'a' {
		b[len(b)/2] = 'b'
	} else {
		b[len(b)/2] = 'a'
	}
	if _, err := s.Verify(string(b), now); !errors.Is(err, ErrDeviceAuth) {
		t.Fatalf("Verify tampered: err = %v, want ErrDeviceAuth", err)
	}
}

// TestSignerWrongKey 他钥签发必须拒——keyfunc 用 signer 自身公钥。
func TestSignerWrongKey(t *testing.T) {
	now := time.Now().UTC()
	tok, _, err := newTestSigner(t).Issue("dev_abc", now)
	if err != nil {
		t.Fatalf("Issue: %v", err)
	}
	if _, err := newTestSigner(t).Verify(tok, now); !errors.Is(err, ErrDeviceAuth) {
		t.Fatalf("Verify with wrong key: err = %v, want ErrDeviceAuth", err)
	}
}

// TestNewSignerFromSeedB64Invalid seed 解码契约：base64std、恰 32 字节，
// 其余一律报错且不产出半成品 Signer。
func TestNewSignerFromSeedB64Invalid(t *testing.T) {
	cases := []struct {
		name string
		b64  string
	}{
		{"not base64", "!!!not-base64!!!"},
		{"31 bytes", base64.StdEncoding.EncodeToString(make([]byte, 31))},
		{"33 bytes", base64.StdEncoding.EncodeToString(make([]byte, 33))},
		{"empty", ""},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			s, err := NewSignerFromSeedB64(tc.b64)
			if err == nil {
				t.Fatalf("expected error, got signer %v", s != nil)
			}
			if s != nil {
				t.Errorf("signer must be nil on error")
			}
		})
	}
}

// TestNewSignerFromSeedB64ValidSeedDeterminism 同 seed 必产出同一密钥——
// compose dev 默认值跨重启签出的 token 必须可互验（ed25519.NewKeyFromSeed 语义钉死）。
func TestNewSignerFromSeedB64ValidSeedDeterminism(t *testing.T) {
	seed := make([]byte, 32)
	if _, err := rand.Read(seed); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	b64 := base64.StdEncoding.EncodeToString(seed)
	a, err := NewSignerFromSeedB64(b64)
	if err != nil {
		t.Fatalf("NewSignerFromSeedB64 a: %v", err)
	}
	b, err := NewSignerFromSeedB64(b64)
	if err != nil {
		t.Fatalf("NewSignerFromSeedB64 b: %v", err)
	}
	if !a.Key.Public().(ed25519.PublicKey).Equal(b.Key.Public().(ed25519.PublicKey)) {
		t.Fatal("same seed yielded different public keys")
	}
}
