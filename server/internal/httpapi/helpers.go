package httpapi

import (
	"net"
	"net/http"
	"strings"
)

// 本文件兑现 plan「路由装配」A2 裁定的客户端元信息提取；消费点：
// Task 5 audit ActorMeta（IP/UA/request_id）与 Task 6 限流主体（IP 维）。

// clientIP 按 A2 裁定提取真实客户端 IP：X-Forwarded-For 首跳存在则取首跳
// （生产仅经 Caddy 反代，首跳 = Caddy 注入的客户端 IP）；否则取 RemoteAddr 的
// host 部分（8080 仅 dev/CI 直连）。XFF 伪造风险已登记 plan 风险表
// （恶直连 dev 端口可污染限流主体；生产 8080 不对外，处置 = 拓扑约束）。
// 不用 chi middleware.RealIP：v5.3.2 已弃用（见 router.go）。
func clientIP(r *http.Request) string {
	if xff := r.Header.Get("X-Forwarded-For"); xff != "" {
		// 首跳 TrimSpace 后仍为空（纯空白/逗号开头等构造头）视同不存在：
		// 空串作限流主体会把所有此类请求并成单桶
		first, _, _ := strings.Cut(xff, ",")
		if ip := strings.TrimSpace(first); ip != "" {
			return ip
		}
	}
	if host, _, err := net.SplitHostPort(r.RemoteAddr); err == nil {
		return host
	}
	// RemoteAddr 无端口属非典型形态（如测试直塞裸 IP）：原样返回，不因取法失败而丢主体
	return r.RemoteAddr
}

// userAgent 返回 User-Agent 头原值（A2：不解析、不裁剪）。
func userAgent(r *http.Request) string {
	return r.Header.Get("User-Agent")
}
