// Package relayoffer 是中继票唯一 minter（U-M2-03 plan §3.4）：由会话 UUID
// 经 HMAC-SHA256 确定性派生 sid/fp，铸同 sid 的 host+guest 票对
// （wire-contract-relay.md C.10 [MODIFIED]）；投递面（connect.session_offer
// 出站事件 / GET relay-offer 响应，C.12）按角色裁剪为单票——最小授权，票对
// 面不外露。派生确定性使 GET 兜底重铸可得同 sid（仅 jti/exp 漂移）。
package relayoffer

import (
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"log/slog"
	"net/url"
	"strings"
	"time"

	"github.com/golang-jwt/jwt/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/relayticket"
)

// maxAttach 票面 attach 预算（§3.3 钉 16）。漏填 0 在 Verify 侧不报错，要
// 到 m2relay Hub attach 时才炸 4005——故此处是唯一填值点且有环回专测钉住。
const maxAttach = 16

// ErrNotConfigured/ErrBadRole 供调用方 errors.Is 判别映射协议码：
// ErrNotConfigured→503 文本 `ticket key not configured`（plan §3.1，同
// m2relay 口径）+ accept 推送跳过；ErrBadRole→400（编程性入参错误）。
var (
	ErrNotConfigured = errors.New("relayoffer: ticket key not configured")
	ErrBadRole       = errors.New("relayoffer: bad role")
)

// RoleMapping 信令角色→票角色唯一映射点（§3.3 冻结：sender=host、
// receiver=guest）。map 无法声明为 Go 常量，以包级 var 承载；全仓只此一处
// 定义——映射颠倒会让票 role 错挂，attach 侧 4005/4003（R2 冻结锚）。
var RoleMapping = map[string]string{"sender": "host", "receiver": "guest"}

// URLs 是 offer 载荷 relay_urls/stun_servers 两字段的构造期唯一来源
// （AEROFOLD_PUBLIC_ORIGIN 预组装后注入 Service；无 Host 头兜底——现实入口
// :8080 明文直发，Host 头必产坏值，C.10 注记）。
type URLs struct {
	RelayBase   string
	STUNServers []string
}

// AssembleURLs 按 litmus C5 钉死的变换规则组装 URLs：
//   - origin 形如 https://host → RelayBase = scheme 映射（https→wss，
//     http→ws 对称）+ /m2relay/pair；STUNServers = [URL.Host+":"+p for p in
//     stunPorts]（host 含端口时原样拼接，如 host:8080:3478）
//   - origin 非 http(s) 开头 → 视为裸 host，RelayBase = wss://<host>/m2relay/pair
//   - origin 为空 → 零值 URLs（RelayBase 空、STUNServers 空数组——客户端
//     回退已知配置）
func AssembleURLs(origin string, stunPorts []string) URLs {
	if origin == "" {
		// make 而非 nil：钉 JSON 语义为 []（C.12「两数组为空」），null 不合规
		return URLs{STUNServers: make([]string, 0, len(stunPorts))}
	}
	origin = strings.TrimSuffix(origin, "/")
	host := origin
	base := "wss://" + origin + "/m2relay/pair"
	if u, err := url.Parse(origin); err == nil && (u.Scheme == "http" || u.Scheme == "https") {
		// scheme 检查先行：裸 host:port 会被 url.Parse 误读成 scheme，
		// 只有 http(s) 才认 Host 字段为权威（剥离 scheme/路径歧义）
		scheme := "ws"
		if u.Scheme == "https" {
			scheme = "wss"
		}
		host = u.Host
		base = scheme + "://" + u.Host + "/m2relay/pair"
	}
	stun := make([]string, 0, len(stunPorts))
	for _, p := range stunPorts {
		stun = append(stun, host+":"+p)
	}
	return URLs{RelayBase: base, STUNServers: stun}
}

// Service 是 minter 本体。派生无状态（同输入同输出 sid/fp），重铸只漂移
// jti/exp；零值 Service 未配置（Key 空），由 main 构造期注入真实件。
type Service struct {
	Key  []byte           // M2RELAY_TICKET_KEY 原始字节（HS256 签名 key，非 hex 解码口径）
	TTL  time.Duration    // 票有效期（默认 3600s，env AEROFOLD_RELAY_TICKET_TTL_S）
	URLs URLs             // relay_urls/stun_servers 唯一来源（AssembleURLs 产出）
	Now  func() time.Time // nil → time.Now（测试注 fake clock；调用点兜底，stunobs RateLimiter 同判例）
	// Hint rate_hint 策略可选项（U-M2-06 T3）：nil → 恒 0（Payload 字面 0 不变，
	// 既有测试零回归）。非 nil 由装配点 buildRelayOffer 注入 RateHint 闭包；消费点
	// = handler GET relay-offer 矩阵②（Payload 后、响应前）与 accept 推送面
	// pushSessionOffers（U-M2-08 T7 起同源消费——入参=EvaluatePair 透传余量，两
	// 面同短路；推送面只填充不执法，D-15）——Payload 本体不知配额，mint 纯 mint，
	// 歧义最小化。
	Hint func(pairLeft int64, unlimited bool) int
}

// Configured 报告票 key 是否已配置（Key 非空）；调用方据此决定不挂
// relay-offer 路由 / accept 推送跳过（key 未配只降级信令增强面，主面不受损）。
func (s *Service) Configured() bool { return len(s.Key) > 0 }

// Pair 由 sessionID 铸同 sid 的 host+guest 票对（C.10 [MODIFIED]：minter
// 产出物 = 票对）。sid/fp 确定性派生，jti 每票独立随机——重挂场景同 sid
// 新票。副作用：slog.Info 一行 session_id↔sid 映射（D8 归因锚），sid=%.8s
// 截断口径且无票值（G4：票/凭据不入日志）。
func (s *Service) Pair(sessionID string) (sid, hostTicket, guestTicket string, expiresAt time.Time, err error) {
	if !s.Configured() {
		return "", "", "", time.Time{}, ErrNotConfigured
	}
	now := s.Now
	if now == nil {
		now = time.Now
	}
	sid = deriveHex("sid:", s.Key, sessionID)
	// fp 只入票不出载荷（C.12）；一对票共享同一指纹（m2relay-ticket 先例）
	fp := deriveHex("fp:", s.Key, sessionID)
	t := now().UTC()
	expiresAt = t.Add(s.TTL)
	if hostTicket, err = s.mint(sid, fp, relayticket.RoleHost, t, expiresAt); err != nil {
		return "", "", "", time.Time{}, err
	}
	if guestTicket, err = s.mint(sid, fp, relayticket.RoleGuest, t, expiresAt); err != nil {
		return "", "", "", time.Time{}, err
	}
	slog.Info("relay offer minted", "session_id", sessionID, "sid", fmt.Sprintf("%.8s", sid))
	return sid, hostTicket, guestTicket, expiresAt, nil
}

// Payload 产出单角色裁剪载荷（C.12 八字段逐字；出站事件与 REST 响应同形）。
// role 必须已是票角色域值（host|guest）——信令角色（sender/receiver）由调用
// 方先经 RoleMapping 映射，本函数不代做；越域值拒 ErrBadRole。
func (s *Service) Payload(sessionID, role string) (OfferPayload, error) {
	if role != relayticket.RoleHost && role != relayticket.RoleGuest {
		return OfferPayload{}, ErrBadRole
	}
	sid, hostTicket, guestTicket, expiresAt, err := s.Pair(sessionID)
	if err != nil {
		return OfferPayload{}, err
	}
	ticket := hostTicket
	if role == relayticket.RoleGuest {
		ticket = guestTicket
	}
	relayURLs := make([]string, 0, 1)
	if s.URLs.RelayBase != "" {
		relayURLs = append(relayURLs, s.URLs.RelayBase)
	}
	stun := s.URLs.STUNServers
	if stun == nil {
		stun = []string{} // 钉 JSON [] 而非 null（C.12「两数组为空」）
	}
	return OfferPayload{
		SessionID:   sessionID,
		SID:         sid,
		Role:        role,
		Ticket:      ticket,
		RelayURLs:   relayURLs,
		STUNServers: stun,
		ExpiresAt:   expiresAt,
		RateHint:    0, // 字面 0=填充点锚（U-M2-06 T3：handler ② 以 Service.Hint 透传更新；nil/默认关恒 0——金样自洽）
	}, nil
}

// OfferPayload 是 connect.session_offer 出站事件 / GET relay-offer 响应的
// 八字段载荷（C.12 逐字；金样 wire/vectors/session_offer.json）。
type OfferPayload struct {
	SessionID   string    `json:"session_id"`
	SID         string    `json:"sid"`
	Role        string    `json:"role"`
	Ticket      string    `json:"ticket"`
	RelayURLs   []string  `json:"relay_urls"`
	STUNServers []string  `json:"stun_servers"`
	ExpiresAt   time.Time `json:"expires_at"` // RFC3339（time.Time 默认编组）
	RateHint    int       `json:"rate_hint"`
}

// mint 单票铸造，Claims 填值钉死 = §3.3（沿 cmd/m2relay-ticket main.go:62-74
// 先例：V=relayticket.Version、fp 票对共享、jti 每票独立随机、iat/exp 显式）。
func (s *Service) mint(sid, fp, role string, iat, exp time.Time) (string, error) {
	tok, err := relayticket.Mint(s.Key, relayticket.Claims{
		V:         relayticket.Version,
		SID:       sid,
		Role:      role,
		FP:        fp,
		MaxAttach: maxAttach,
		RegisteredClaims: jwt.RegisteredClaims{
			IssuedAt:  jwt.NewNumericDate(iat),
			ExpiresAt: jwt.NewNumericDate(exp),
			ID:        randHex(), // jti 每票独立（重铸漂移的载体，确定性派生不含它）
		},
	})
	if err != nil {
		return "", fmt.Errorf("relayoffer: mint %s ticket: %w", role, err)
	}
	return tok, nil
}

// deriveHex = hex(HMAC-SHA256(key, prefix+sessionID) 前 16 字节)——恰 32 个
// 小写 hex。sid 与 fp 同模式异前缀（C.12）；前 16 字节截断是契约钉死形态
// （E2E prologue 按 32 字符 ASCII 消费），非全摘要。
func deriveHex(prefix string, key []byte, sessionID string) string {
	mac := hmac.New(sha256.New, key)
	mac.Write([]byte(prefix + sessionID))
	return hex.EncodeToString(mac.Sum(nil)[:16])
}

// randHex 返回 16 字节密码学随机数的 32 字符小写 hex（jti 用；沿
// m2relay-ticket randHex(16) 先例——plan §3.3「随机 16hex」即此口径）。
func randHex() string {
	b := make([]byte, 16)
	if _, err := rand.Read(b); err != nil {
		// 系统熵源故障属环境级致命，库内无降级路径可走（CLI 侧同判例直接退出）
		panic("relayoffer: read system entropy: " + err.Error())
	}
	return hex.EncodeToString(b)
}
