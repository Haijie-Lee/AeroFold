// perip_test.go 承载 per-IP 并发闸单测（SEC-05 plan T5 验证期望）：
//   - 闸上限/退位/归零删键（map 不按 IP 无界增长）
//   - limit 0 = 闸关恒放行
//   - clientIP 闸键取 XFF 末跳（接入代理亲手追加段最可信）与回落面
package main

import (
	"net/http"
	"net/http/httptest"
	"testing"
)

func TestIPGateCapRelease(t *testing.T) {
	g := newIPGate(2)
	// 两次 acquire 语义有状态（各耗一格）但实参同文——SA4000 要求拆语句
	if !g.acquire("1.1.1.1") {
		t.Fatal("first acquire must pass under limit 2")
	}
	if !g.acquire("1.1.1.1") {
		t.Fatal("second acquire must pass under limit 2")
	}
	if g.acquire("1.1.1.1") {
		t.Fatal("third acquire over limit 2 must fail")
	}
	g.release("1.1.1.1")
	if !g.acquire("1.1.1.1") {
		t.Fatal("acquire after release must pass")
	}
}

func TestIPGateOff(t *testing.T) {
	g := newIPGate(0)
	for i := 0; i < 100; i++ {
		if !g.acquire("1.1.1.1") {
			t.Fatalf("limit 0 gate must always admit (iteration %d)", i)
		}
	}
}

func TestIPGateReleaseZeroDeletes(t *testing.T) {
	g := newIPGate(2)
	g.acquire("2.2.2.2")
	g.release("2.2.2.2")
	g.mu.Lock()
	n := len(g.m)
	g.mu.Unlock()
	if n != 0 {
		t.Fatalf("gate map size after release-to-zero = %d, want 0 (key deleted)", n)
	}
}

func TestClientIPXFFLastHop(t *testing.T) {
	xffReq := httptest.NewRequest(http.MethodGet, pathPair, nil)
	xffReq.Header.Set("X-Forwarded-For", "1.1.1.1, 2.2.2.2")
	xffReq.RemoteAddr = "10.0.0.9:5555"
	if got := clientIP(xffReq, true); got != "2.2.2.2" {
		t.Fatalf("clientIP with XFF + trust = %q, want last hop 2.2.2.2", got)
	}
	noXFF := httptest.NewRequest(http.MethodGet, pathPair, nil)
	noXFF.RemoteAddr = "10.0.0.9:5555"
	if got := clientIP(noXFF, true); got != "10.0.0.9" {
		t.Fatalf("clientIP without XFF = %q, want RemoteAddr host 10.0.0.9", got)
	}
	if got := clientIP(xffReq, false); got != "10.0.0.9" {
		t.Fatalf("clientIP with XFF but trust=false = %q, want RemoteAddr host 10.0.0.9", got)
	}
}
