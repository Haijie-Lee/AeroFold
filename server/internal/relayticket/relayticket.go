// Package relayticket 定义 m2relay 配对票据（JWT HS256）的唯一 claims 形态与
// Mint/Verify（U-M2-02 plan §3.2：本包是 claims 契约唯一真源）。
//
// Verify 只做无状态前四步：alg==HS256 → 签名 → exp → sid/role 形态；
// 第 5 步（该 sid attach 计数 < max_attach）是有状态检查，由 internal/relay
// 的 Hub 承担（失败→close 4005），本包不做。
package relayticket

import (
	"errors"
	"fmt"
	"regexp"

	"github.com/golang-jwt/jwt/v5"
)

// Version 票据格式版本（claims v 字段）。Verify 不检查 v：格式演进时由
// minter 侧升版，形态步只关心当下可解释字段，避免旧票被整批判死。
const Version = 1

// 角色取值域（Verify 形态步白名单；客户端 Noise_XX 角色推导亦读此值，§3.9）。
const (
	RoleHost  = "host"
	RoleGuest = "guest"
)

// ErrExpired/ErrInvalid 供调用方按 §3.5 映射 close code：
// ErrExpired→4003 SESSION_EXPIRED；ErrInvalid→4004 TICKET_INVALID。
// 底层 jwt 错误只保留文本（%v）不进错误链——jwt 内部哨兵不属于公共错误面。
var (
	ErrExpired = errors.New("relayticket: ticket expired")
	ErrInvalid = errors.New("relayticket: ticket invalid")
)

// Claims 契约逐字字段：v/sid/role/fp/iat/exp/jti/max_attach（§3.2 JSON）。
// exp/iat/jti 由嵌入 jwt.RegisteredClaims 承载——其 JSON 键恰为 exp/iat/jti
// 且全 omitempty（嵌入不引入多余键），并让 ParseWithClaims 自动完成 exp 时点校验。
type Claims struct {
	jwt.RegisteredClaims
	V         int    `json:"v"`
	SID       string `json:"sid"`
	Role      string `json:"role"`
	FP        string `json:"fp"`
	MaxAttach int    `json:"max_attach"`
}

// sid 形态钉 32 个小写 hex：客户端 E2E prologue 用 sid 的 32 字符 ASCII 原文
// （§3.9 litmus#12），大小写不归一会导致同 sid 出现两种字节形。
var sidRe = regexp.MustCompile(`^[0-9a-f]{32}$`)

// Mint 以 key（HS256 原始字节，任意非空长度）把 c 签成紧凑 JWS。
// 刻意不校验 claims 形态：Verify 拒收的畸形票必须可被铸造出来，
// 上层（Hub/CLI）测试要靠 Mint 构造坏票。
func Mint(key []byte, c Claims) (string, error) {
	// 空 HMAC key 会产出可被任何人伪造的票，必须在铸造侧即暴露
	if len(key) == 0 {
		return "", errors.New("relayticket: mint: empty key")
	}
	signed, err := jwt.NewWithClaims(jwt.SigningMethodHS256, c).SignedString(key)
	if err != nil {
		return "", fmt.Errorf("relayticket: sign ticket: %w", err)
	}
	return signed, nil
}

// Verify 校验 token 并还原 claims（只做前四步，见包注释）。
// 签名钉 (key, token) 两参——时点校验用墙钟，无 now 注入点；
// 测试过期路径以负 ttl 铸票表达，不依赖时钟注入。
func Verify(key []byte, token string) (Claims, error) {
	if len(key) == 0 {
		return Claims{}, fmt.Errorf("%w: empty key", ErrInvalid)
	}
	var c Claims
	// WithValidMethods 在动 key 之前钉死 alg=HS256：none 与其他家族
	// （HS512/RS256…）直接拒——算法混淆面收口在解析层而非签名层。
	// WithExpirationRequired：无 exp 的票视为无效而非永不过期。
	_, err := jwt.ParseWithClaims(token, &c,
		func(*jwt.Token) (any, error) { return key, nil },
		jwt.WithValidMethods([]string{jwt.SigningMethodHS256.Alg()}),
		jwt.WithExpirationRequired(),
	)
	if err != nil {
		if errors.Is(err, jwt.ErrTokenExpired) {
			// 过期单独立型：4003（会话已死）与 4004（票不可信）语义不同，
			// Hub 据此选不同 close code（§3.5）。
			return Claims{}, fmt.Errorf("%w: %v", ErrExpired, err)
		}
		return Claims{}, fmt.Errorf("%w: %v", ErrInvalid, err)
	}
	if !sidRe.MatchString(c.SID) {
		return Claims{}, fmt.Errorf("%w: sid %q not 32 lowercase hex", ErrInvalid, c.SID)
	}
	if c.Role != RoleHost && c.Role != RoleGuest {
		return Claims{}, fmt.Errorf("%w: role %q not in {host,guest}", ErrInvalid, c.Role)
	}
	return c, nil
}
