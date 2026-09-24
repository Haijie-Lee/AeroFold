// Command m2relay-ticket 开发/部署铸票 CLI（U-M2-02 plan §3.2）。
// U-M2-03 上线后为唯一 minter，本 CLI 降为 dev/自环用途（§3.10 交接面）。
// stdout 仅输出 NAME=value 行（HOST_TICKET=/GUEST_TICKET=），供
// `eval "$(m2relay-ticket ...)"` 直接消费；一切报错走 stderr 且退出非 0。
package main

import (
	"crypto/rand"
	"encoding/hex"
	"flag"
	"fmt"
	"os"
	"regexp"
	"time"

	"github.com/golang-jwt/jwt/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/relayticket"
)

// 与 relayticket 包内形态校验同一口径：恰 32 个小写 hex（E2E prologue 按字节消费）。
var sidRe = regexp.MustCompile(`^[0-9a-f]{32}$`)

func main() {
	role := flag.String("role", "", "host|guest；缺省铸同 sid 的 host+guest 一对")
	sidIn := flag.String("sid", "auto", "会话 sid：32 位小写 hex，或 auto=随机生成")
	ttl := flag.Int("ttl", 3600, "票据有效期（秒）")
	maxAttach := flag.Int("max-attach", 16, "max_attach（attach 计数由 Hub 强制，超限关 4005）")
	flag.Parse()

	if *role != "" && *role != relayticket.RoleHost && *role != relayticket.RoleGuest {
		fatal(2, "role 必须为 host|guest，得到 %q", *role)
	}
	if *ttl <= 0 {
		fatal(2, "ttl 必须为正整数秒，得到 %d", *ttl)
	}
	if *maxAttach <= 0 {
		fatal(2, "max-attach 必须为正整数，得到 %d", *maxAttach)
	}
	sid := *sidIn
	if sid == "" || sid == "auto" {
		sid = randHex(16) // 16 字节 → 恰 32 小写 hex
	} else if !sidRe.MatchString(sid) {
		fatal(2, "sid 必须为 32 位小写 hex 或 auto，得到 %q", sid)
	}

	// key 只从环境读且按原始字节用（不做 hex 解码——plan 验证命令用
	// `printf 'a%.0s' {1..32}` 这类非 hex 串，解码口径会直接失败）
	key := os.Getenv("M2RELAY_TICKET_KEY")
	if key == "" {
		fatal(1, "M2RELAY_TICKET_KEY 未设置或为空")
	}

	now := time.Now().UTC()
	fp := randHex(16) // litmus#11：CLI 铸造 fp 取值钉死 = 随机 16 字节 hex；一对票共享同一指纹

	roles := []string{relayticket.RoleHost, relayticket.RoleGuest}
	if *role != "" {
		roles = []string{*role}
	}
	for _, r := range roles {
		c := relayticket.Claims{
			V:         relayticket.Version,
			SID:       sid,
			Role:      r,
			FP:        fp,
			MaxAttach: *maxAttach,
			RegisteredClaims: jwt.RegisteredClaims{
				IssuedAt:  jwt.NewNumericDate(now),
				ExpiresAt: jwt.NewNumericDate(now.Add(time.Duration(*ttl) * time.Second)),
				ID:        randHex(16), // jti 每票独立随机
			},
		}
		tok, err := relayticket.Mint([]byte(key), c)
		if err != nil {
			fatal(1, "mint %s ticket: %v", r, err)
		}
		name := "HOST_TICKET"
		if r == relayticket.RoleGuest {
			name = "GUEST_TICKET"
		}
		fmt.Printf("%s=%s\n", name, tok)
	}
}

// randHex 返回 nBytes 字节密码学随机数的 hex（2*nBytes 小写字符）。
func randHex(nBytes int) string {
	b := make([]byte, nBytes)
	if _, err := rand.Read(b); err != nil {
		// 系统熵源故障属环境级致命，无降级路径
		fatal(1, "read system entropy: %v", err)
	}
	return hex.EncodeToString(b)
}

// fatal 统一报错出口：stderr + 指定退出码（1=运行失败，2=用法错误）。
func fatal(code int, format string, args ...any) {
	fmt.Fprintf(os.Stderr, "m2relay-ticket: "+format+"\n", args...)
	os.Exit(code)
}
