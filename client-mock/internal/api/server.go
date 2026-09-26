// HTTP 装配层 — ServeMux 方法路由（Go 1.22+，方案选定记录：不引 chi）+ Bearer 鉴权中间件。
package api

import (
	"context"
	"net/http"
	"strings"
	"sync"
	"time"

	"github.com/Haijie-Lee/AeroFold/client-mock/internal/store"
)

// Server — 持 store 的路由装配体；hub = WS 连接表，consents = 会话降级确认决策通道。
// 测试经 Handler() 套 httptest 真服务器（禁 fake conn）。
type Server struct {
	st       *store.Store
	hub      *wsHub
	mu       sync.Mutex
	consents map[string]chan string
}

// NewServer — 装配入口。
func NewServer(st *store.Store) *Server {
	return &Server{st: st, hub: newWSHub(), consents: map[string]chan string{}}
}

// Handler — 注册全部路由并包鉴权；后续任务（T2 pair、T3 sessions、T4 ws/__mock）
// 在此追加 HandleFunc 行。
func (s *Server) Handler() http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("GET /api/v1/health", s.handleHealth)
	mux.HandleFunc("POST /api/v1/devices/register", s.handleRegister)
	mux.HandleFunc("GET /api/v1/devices/me", s.handleMe)
	mux.HandleFunc("GET /api/v1/devices/{id}/presence", s.handlePresence)
	mux.HandleFunc("POST /api/v1/pair/prepare", s.handlePairPrepare)
	mux.HandleFunc("POST /api/v1/pair", s.handlePair)
	mux.HandleFunc("GET /api/v1/sessions/{id}", s.handleSessionGet)
	mux.HandleFunc("POST /api/v1/sessions/{id}/accept", s.handleSessionAccept)
	mux.HandleFunc("POST /api/v1/sessions/{id}/reject", s.handleSessionReject)
	mux.HandleFunc("POST /api/v1/sessions/{id}/candidates", s.handleSessionCandidatesPost)
	mux.HandleFunc("GET /api/v1/sessions/{id}/candidates", s.handleSessionCandidatesGet)
	mux.HandleFunc("POST /api/v1/sessions/{id}/path", s.handleSessionPath)
	mux.HandleFunc("POST /api/v1/sessions/{id}/resume-state", s.handleSessionResumeState)
	mux.HandleFunc("POST /api/v1/sessions/{id}/files", s.handleSessionFiles)
	mux.HandleFunc("GET /api/v1/ws", s.handleWS)
	// /__mock/* 控制面（MOCK-ONLY，免鉴权——鉴权豁免面）
	mux.HandleFunc("POST /__mock/receiver/online", s.handleMockReceiverOnline)
	mux.HandleFunc("POST /__mock/scenario", s.handleMockScenario)
	mux.HandleFunc("POST /__mock/consent", s.handleMockConsent)
	mux.HandleFunc("GET /__mock/state", s.handleMockState)
	return s.auth(mux)
}

// handleHealth — 契约 §3.1；capabilities 取发送端消费子集（契约矩阵 T1 行）。
func (s *Server) handleHealth(w http.ResponseWriter, r *http.Request) {
	writeJSON(w, http.StatusOK, map[string]any{
		"version":      "mock-1.0.0",
		"time":         nowRFC3339(),
		"capabilities": []string{"pair", "fixed_key", "temp_key"},
	})
}

// authExempt — 鉴权豁免面（契约矩阵「鉴权豁免面」行）：health、register、ws（WS 鉴权走
// 首帧 device.auth，T4）、/__mock/*（mock 控制面，dev 工具）。
func authExempt(r *http.Request) bool {
	if r.Method == http.MethodGet && r.URL.Path == "/api/v1/health" {
		return true
	}
	if r.Method == http.MethodPost && r.URL.Path == "/api/v1/devices/register" {
		return true
	}
	if r.URL.Path == "/api/v1/ws" {
		return true
	}
	return strings.HasPrefix(r.URL.Path, "/__mock/")
}

// auth — Bearer 中间件：豁免面放行；其余必须持注册 token，无效 → 401 DEVICE_AUTH_FAILED；
// 命中设备挂入 context（handleMe 等取「本设备」的唯一来源）。
func (s *Server) auth(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if authExempt(r) {
			next.ServeHTTP(w, r)
			return
		}
		dev, ok := s.st.DeviceByToken(bearerToken(r))
		if !ok {
			writeErr(w, r, "DEVICE_AUTH_FAILED", nil)
			return
		}
		next.ServeHTTP(w, r.WithContext(context.WithValue(r.Context(), deviceCtxKey{}, dev)))
	})
}

type deviceCtxKey struct{}

// deviceFrom — 取鉴权中间件挂入的本设备（值拷贝）。
func deviceFrom(r *http.Request) (store.Device, bool) {
	dev, ok := r.Context().Value(deviceCtxKey{}).(store.Device)
	return dev, ok
}

// bearerToken — 解 `Authorization: Bearer <token>`；形态不符返回空串（必然查表失败 → 401）。
func bearerToken(r *http.Request) string {
	h := r.Header.Get("Authorization")
	const prefix = "Bearer "
	if !strings.HasPrefix(h, prefix) {
		return ""
	}
	return strings.TrimPrefix(h, prefix)
}

// nowRFC3339 — 契约 §2.4 时间约定：RFC 3339 UTC（…Z）。
func nowRFC3339() string {
	return time.Now().UTC().Format(time.RFC3339)
}
