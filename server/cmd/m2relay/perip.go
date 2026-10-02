// perip.go — SEC-05 SEC-S5 前半：/pair 升级前 per-IP 并发闸（WS 连接成本闸的进程内
// 单实例形态；拒绝点在票据升级前，不进 close code 注册表，先例=breaker）。
package main

import (
	"net"
	"net/http"
	"strings"
	"sync"
	"sync/atomic"
)

// ipGate 单 IP 并发腿计数闸。彩排裁定：sync.Map 非泛型，用互斥锁+普通 map——闸路径
// 低频（每腿升级前恰一次），锁内查建删全段持锁；原子值只承担桶位跨锁读（计数判断）。
type ipGate struct {
	mu    sync.Mutex
	m     map[string]*atomic.Int64
	limit int64
}

func newIPGate(limit int64) *ipGate {
	return &ipGate{m: make(map[string]*atomic.Int64), limit: limit}
}

// acquire limit<=0=闸关恒放行（0=逃生口，出厂 32）；否则锁内查建计数，<limit 才占位。
func (g *ipGate) acquire(ip string) bool {
	if g.limit <= 0 {
		return true
	}
	g.mu.Lock()
	defer g.mu.Unlock()
	c, ok := g.m[ip]
	if !ok {
		c = &atomic.Int64{}
		g.m[ip] = c
	}
	if c.Load() >= g.limit {
		return false
	}
	c.Add(1)
	return true
}

// release 锁内退位；归零删键（防 map 按 IP 无界增长——长尾客户端集是常态）。
func (g *ipGate) release(ip string) {
	g.mu.Lock()
	defer g.mu.Unlock()
	c, ok := g.m[ip]
	if !ok {
		return
	}
	if c.Add(-1) <= 0 { // atomic.Int64 无 Sub 方法：退位=Add(-1)（锁内退位，与查建同锁序）
		delete(g.m, ip)
	}
}

// clientIP 闸键：trustProxy 且 XFF 非空→取最后一个逗号段（末跳=接入代理亲手追加的
// 一段；XFF 首段客户端可自行注入，最不可信）；否则 TCP peer host（SplitHostPort
// 失败裸返 RemoteAddr 原值）。注意与 remoteOf（XFF 首值，仅 conn 日志展示）语义
// 不同——闸键必须取最可信一段，勿合并。
func clientIP(r *http.Request, trustProxy bool) string {
	if trustProxy {
		if xff := r.Header.Get("X-Forwarded-For"); xff != "" {
			parts := strings.Split(xff, ",")
			return strings.TrimSpace(parts[len(parts)-1])
		}
	}
	host, _, err := net.SplitHostPort(r.RemoteAddr)
	if err != nil {
		return r.RemoteAddr
	}
	return host
}
