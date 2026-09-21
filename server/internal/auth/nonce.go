// Package auth 提供设备挑战-响应鉴权：nonce 签发/一次性消耗（NonceStore）、
// 设备 JWT（EdDSA）签发与校验（Signer）、Bearer 中间件（Middleware）。
//
// 私钥边界（F8）：设备私钥永不离开客户端——服务端只收公钥与签名；本包 Signer.Key
// 是服务端自己的 JWT 签名密钥（env AEROFOLD_AUTH_PRIVKEY），与设备密钥无关。
//
// 包签名与行为语义逐字钉自 plan「内部包签名」package auth 段；签名串常量
// CanonicalNoncePrefix 为挑战-响应的唯一出处。
package auth

import (
	"context"
	"crypto/rand"
	"encoding/base64"
	"errors"
	"fmt"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// 签名串前缀（plan 常量单一出处）：设备对 UTF-8 字节 prefix+nonce 做 ed25519 签名，
// 服务端按同串验证——域分隔防跨协议签名重放。
const CanonicalNoncePrefix = "aerofold:device-auth:"

// NonceTTL 挑战有效期（SRS :1842，plan 常量表 NonceTTL=120s）；
// 过期挑战不可消耗（Consume 的 expires_at > now 条件）。
const NonceTTL = 120 * time.Second

// nonceEntropy 挑战熵 32 字节；nonce 编码 = base64std（plan 请求体节）。
const nonceEntropy = 32

// 鉴权失败哨兵（plan Err* 逐字）；包装错误以 errors.Is 判定。
var (
	// ErrNonce 挑战无效：不存在、已消耗或已过期（0 行条件 UPDATE）。
	ErrNonce = errors.New("auth: nonce invalid or consumed")
	// ErrDeviceAuth 设备鉴权失败：验签失败/token 过期等（端点与中间件统一映射 401）。
	ErrDeviceAuth = errors.New("auth: device auth failed")
)

// NonceStore 管理一次性挑战（表 device_auth_challenges）。
// F4：nonce 一次性 + 120 s TTL + 原子消耗。
type NonceStore struct{ DB *store.Pool }

// Issue 为 deviceID 签发新挑战：INSERT（nonce, device_id, expires_at=now+NonceTTL）。
// 返回 base64std 编码的 nonce 与过期时刻（challenge 响应 expires_at 字段同源）。
func (n *NonceStore) Issue(deviceID string, now time.Time) (nonce string, expiresAt time.Time, err error) {
	raw := make([]byte, nonceEntropy)
	if _, err := rand.Read(raw); err != nil {
		return "", time.Time{}, fmt.Errorf("auth: read nonce entropy: %w", err)
	}
	nonce = base64.StdEncoding.EncodeToString(raw)
	expiresAt = now.Add(NonceTTL)
	// plan 签名无 ctx 参数：挑战签发/消耗与请求生命周期解耦，用背景上下文
	_, err = n.DB.Exec(context.Background(),
		`INSERT INTO device_auth_challenges (nonce, device_id, expires_at) VALUES ($1, $2, $3)`,
		nonce, deviceID, expiresAt)
	if err != nil {
		return "", time.Time{}, fmt.Errorf("auth: insert challenge: %w", err)
	}
	return nonce, expiresAt, nil
}

// Consume 原子消耗挑战（F3/F4）：单条条件 UPDATE——used_at IS NULL 且未过期才命中，
// 命中即写 used_at 并 RETURNING device_id；并发双 Consumption 由行级互斥保证恰一成功。
// 0 行（不存在/已用/过期）一律 ErrNonce，不区分细节（不向调用方泄露可枚举状态）。
func (n *NonceStore) Consume(nonce string, now time.Time) (deviceID string, err error) {
	err = n.DB.QueryRow(context.Background(),
		`UPDATE device_auth_challenges SET used_at = $1
		 WHERE nonce = $2 AND used_at IS NULL AND expires_at > $1
		 RETURNING device_id`,
		now, nonce).Scan(&deviceID)
	if errors.Is(err, pgx.ErrNoRows) {
		return "", ErrNonce
	}
	if err != nil {
		return "", fmt.Errorf("auth: consume challenge: %w", err)
	}
	return deviceID, nil
}
