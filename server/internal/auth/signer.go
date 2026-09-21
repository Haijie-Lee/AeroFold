package auth

import (
	"crypto/ed25519"
	"crypto/rand"
	"encoding/base64"
	"fmt"
	"time"

	"github.com/golang-jwt/jwt/v5"
)

// TokenTTL 设备 JWT 有效期（用户裁定 600 s，对齐 SRS §6.1.3 票据族；REVISION 语义注记）。
const TokenTTL = 600 * time.Second

// seedLen = ed25519 seed 字节数；jtiEntropy 16 字节 → base64url 恰 22 字符（与 device_id 形态一致的紧凑度）。
const (
	seedLen    = 32
	jtiEntropy = 16
)

// Signer 签发与校验设备 JWT（alg=EdDSA）。Key 即服务端签名私钥，来自
// env AEROFOLD_AUTH_PRIVKEY = base64std(32B seed)（GC2）。
type Signer struct{ Key ed25519.PrivateKey }

// NewSignerFromSeedB64 从 base64std 编码的 32 字节 ed25519 seed 构造 Signer；
// 解码失败或长度 ≠ seedLen 一律报错（不静默截断/填充——密钥材料错配必须启动期暴露）。
func NewSignerFromSeedB64(b64 string) (*Signer, error) {
	seed, err := base64.StdEncoding.DecodeString(b64)
	if err != nil {
		return nil, fmt.Errorf("auth: decode AEROFOLD_AUTH_PRIVKEY: %w", err)
	}
	if len(seed) != seedLen {
		return nil, fmt.Errorf("auth: AEROFOLD_AUTH_PRIVKEY must decode to %d bytes, got %d", seedLen, len(seed))
	}
	return &Signer{Key: ed25519.NewKeyFromSeed(seed)}, nil
}

// Issue 为 deviceID 签发 JWT：alg=EdDSA，claims{sub,jti,iat,exp}，exp=now+TokenTTL。
// SignedString 直接接受 ed25519.PrivateKey（实现 crypto.Signer，golang-jwt 原生支持）。
func (s *Signer) Issue(deviceID string, now time.Time) (token string, expiresAt time.Time, err error) {
	jti := make([]byte, jtiEntropy)
	if _, err := rand.Read(jti); err != nil {
		return "", time.Time{}, fmt.Errorf("auth: read jti entropy: %w", err)
	}
	expiresAt = now.Add(TokenTTL)
	claims := jwt.RegisteredClaims{
		Subject:   deviceID,
		ID:        base64.RawURLEncoding.EncodeToString(jti),
		IssuedAt:  jwt.NewNumericDate(now),
		ExpiresAt: jwt.NewNumericDate(expiresAt),
	}
	signed, err := jwt.NewWithClaims(jwt.SigningMethodEdDSA, claims).SignedString(s.Key)
	if err != nil {
		return "", time.Time{}, fmt.Errorf("auth: sign device token: %w", err)
	}
	return signed, expiresAt, nil
}

// Verify 校验 token 并返回 sub（device_id）。
// 防 alg 混淆：WithValidMethods 白名单只放 EdDSA（header.alg 混入 HS/RS 家族直接拒）；
// 时点校验用参数 now 而非墙钟（时间注入，Global Constraints 5 的测试可达性）；
// 过期/坏签/结构坏/缺 exp 一律 ErrDeviceAuth（契约裁定：过期归 DEVICE_AUTH_FAILED 同码）。
func (s *Signer) Verify(token string, now time.Time) (deviceID string, err error) {
	claims := &jwt.RegisteredClaims{}
	// 解析即校验：方法白名单、签名、exp/iat 时点校验都在 ParseWithClaims 内完成
	if _, err := jwt.ParseWithClaims(token, claims,
		func(*jwt.Token) (any, error) { return s.Key.Public(), nil },
		jwt.WithValidMethods([]string{jwt.SigningMethodEdDSA.Alg()}),
		jwt.WithTimeFunc(func() time.Time { return now }),
		// 服务端签发的 token 恒含 exp；无 exp 的 token 视为无效而非永不过期
		jwt.WithExpirationRequired(),
	); err != nil {
		return "", fmt.Errorf("%w: %v", ErrDeviceAuth, err)
	}
	if claims.Subject == "" {
		// sub 是下游（devices 查询/context 注入）的主体来源，空 sub 不可通过
		return "", ErrDeviceAuth
	}
	return claims.Subject, nil
}
