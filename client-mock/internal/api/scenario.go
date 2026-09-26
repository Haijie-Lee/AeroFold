// 场景驱动 + /__mock 控制面（MOCK-ONLY，dev 工具；对账时单列 MOCK-ONLY 清单，
// 不进 IMPL/EXCLUDED 桶）。场景语义逐字按契约矩阵「场景语义」行。
package api

import (
	"encoding/json"
	"net/http"
	"time"

	"github.com/Haijie-Lee/AeroFold/client-mock/internal/store"
)

// mockTotalBytes — happy 场景进度总量（契约矩阵：total_bytes 104857600）。
const mockTotalBytes = int64(104857600)

// scenarioNames — /__mock/scenario 合法场景集。
var scenarioNames = map[string]bool{"happy": true, "degraded": true, "resume": true, "reject": true, "timeout": true}

// consentDecisions — /__mock/consent 合法决策集（U-UI-03 降级确认 UI 的 dev 接缝）。
var consentDecisions = map[string]bool{"continue": true, "cancel": true, "strict": true}

// consentChan — 每会话的决策通道（缓冲 1：consent POST 先于场景 goroutine 等待也不丢）。
func (s *Server) consentChan(sessionID string) chan string {
	s.mu.Lock()
	defer s.mu.Unlock()
	ch, ok := s.consents[sessionID]
	if !ok {
		ch = make(chan string, 1)
		s.consents[sessionID] = ch
	}
	return ch
}

// handleMockReceiverOnline — 接收端在线切换；切换即广播 device.presence 到全部连接
// （广播型事件，T4-A2 锚）。
func (s *Server) handleMockReceiverOnline(w http.ResponseWriter, r *http.Request) {
	var req struct {
		Online bool `json:"online"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		validationErr(w, r, "body")
		return
	}
	s.st.SetReceiverOnline(req.Online)
	rcv := s.st.Receiver()
	s.hub.broadcast("device.presence", map[string]any{
		"device_id":    rcv.DeviceID,
		"online":       rcv.Online,
		"last_seen_at": rcv.LastSeen,
	})
	w.WriteHeader(http.StatusNoContent)
}

// handleMockScenario — 触发场景 goroutine；session_id 省略 = 最新创建的会话
// （store 按创建时间序，LatestSessionID 取尾部）。
func (s *Server) handleMockScenario(w http.ResponseWriter, r *http.Request) {
	var req struct {
		Name      string `json:"name"`
		SessionID string `json:"session_id"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		validationErr(w, r, "body")
		return
	}
	if !scenarioNames[req.Name] {
		validationErr(w, r, "name")
		return
	}
	sid := req.SessionID
	if sid == "" {
		sid = s.st.LatestSessionID()
	}
	if _, ok := s.st.SessionByID(sid); !ok {
		writeErr(w, r, "SESSION_NOT_FOUND", nil)
		return
	}
	go s.runScenario(req.Name, sid)
	writeJSON(w, http.StatusOK, map[string]any{"session_id": sid, "scenario": req.Name})
}

// handleMockConsent — 降级确认决策注入。continue 分支在此同步置
// transferring/relay：保证 POST 返回后 GET 立即可断言（T4-A4 的确定性锚），
// 事件推进仍由等待中的场景 goroutine 完成。
func (s *Server) handleMockConsent(w http.ResponseWriter, r *http.Request) {
	var req struct {
		SessionID string `json:"session_id"`
		Decision  string `json:"decision"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		validationErr(w, r, "body")
		return
	}
	if !consentDecisions[req.Decision] {
		validationErr(w, r, "decision")
		return
	}
	if _, ok := s.st.SessionByID(req.SessionID); !ok {
		writeErr(w, r, "SESSION_NOT_FOUND", nil)
		return
	}
	if req.Decision == "continue" {
		s.st.MutateSession(req.SessionID, func(x *store.Session) error {
			if x.State == "awaiting_consent" {
				x.State = "transferring"
				x.PathType = "relay"
			}
			return nil
		})
	}
	select { // 已有待决策则丢弃重复注入（dev 工具，重复 consent 无意义）
	case s.consentChan(req.SessionID) <- req.Decision:
	default:
	}
	w.WriteHeader(http.StatusNoContent)
}

// handleMockState — 全量内存态 JSON dump（结构自便，测试只用 HTTP 200 判定）。
func (s *Server) handleMockState(w http.ResponseWriter, r *http.Request) {
	writeJSON(w, http.StatusOK, map[string]any{
		"devices":  s.st.Devices(),
		"sessions": s.st.Sessions(),
		"now":      nowRFC3339(),
	})
}

// runScenario — 场景分发；事件一律发属主 sender 连接（会话型定向）。
func (s *Server) runScenario(name, sid string) {
	sess, ok := s.st.SessionByID(sid)
	if !ok {
		return
	}
	owner := sess.DeviceID
	switch name {
	case "happy":
		s.scnHappy(sid, owner)
	case "degraded":
		s.scnDegraded(sid, owner)
	case "resume":
		s.scnResume(sid, owner)
	case "reject":
		s.scnReject(sid, owner, "receiver_declined")
	case "timeout":
		s.scnTimeout(sid, owner)
	}
}

// mutateState — 场景内状态推进快捷（MutateSession 的场景侧薄封装）。
func (s *Server) mutateState(sid string, fn func(*store.Session)) {
	_ = s.st.MutateSession(sid, func(x *store.Session) error { fn(x); return nil })
}

// progressToCompleted — 共享推进段：每 500ms 一帧 transfer.progress，bytes 递增到顶
// → 置 completed → transfer.completed。
func (s *Server) progressToCompleted(sid, owner string) {
	sent := int64(0)
	step := mockTotalBytes / 10 // 10 帧 ≈ 5s：≥3 帧断言富余，10 轮并发测总量可控
	for sent < mockTotalBytes {
		time.Sleep(500 * time.Millisecond)
		sent += step
		if sent > mockTotalBytes {
			sent = mockTotalBytes
		}
		s.mutateState(sid, func(x *store.Session) { x.BytesSent = sent })
		s.hub.sendToDevice(owner, "transfer.progress", map[string]any{
			"session_id":  sid,
			"bytes_sent":  sent,
			"total_bytes": mockTotalBytes,
		})
	}
	s.mutateState(sid, func(x *store.Session) { x.State = "completed" })
	s.hub.sendToDevice(owner, "transfer.completed", map[string]any{"session_id": sid})
}

// scnHappy — happy：pair.accepted→connect.progress→connect.established(lan)→
// progress→completed（契约矩阵「场景语义」行）。
func (s *Server) scnHappy(sid, owner string) {
	s.mutateState(sid, func(x *store.Session) { x.State = "accepted" })
	s.hub.sendToDevice(owner, "pair.accepted", map[string]any{"session_id": sid, "candidates": []any{}})
	s.mutateState(sid, func(x *store.Session) { x.State = "connecting" })
	s.hub.sendToDevice(owner, "connect.progress", map[string]any{"session_id": sid, "step": "punch", "label": "直连打洞中"})
	s.mutateState(sid, func(x *store.Session) { x.State = "transferring"; x.PathType = "lan"; x.TotalBytes = mockTotalBytes })
	s.hub.sendToDevice(owner, "connect.established", map[string]any{
		"session_id": sid, "path_type": "lan", "measured_mbps": 92.0, "rtt_ms": 2.5,
	})
	s.progressToCompleted(sid, owner)
}

// scnDegraded — degraded：fallback.verifying→fallback.verdict{below_floor}→
// awaiting_consent → 等 /__mock/consent：continue→completed；cancel→rejected；
// strict→connect.failed{strict_mode_blocked}→failed。
func (s *Server) scnDegraded(sid, owner string) {
	s.mutateState(sid, func(x *store.Session) { x.State = "accepted" })
	s.hub.sendToDevice(owner, "pair.accepted", map[string]any{"session_id": sid, "candidates": []any{}})
	s.mutateState(sid, func(x *store.Session) { x.State = "relay_verifying" })
	s.hub.sendToDevice(owner, "fallback.verifying", map[string]any{
		"session_id": sid, "relay_region": "cn-east-1", "probe_seconds": 2,
	})
	s.mutateState(sid, func(x *store.Session) { x.State = "awaiting_consent" })
	s.hub.sendToDevice(owner, "fallback.verdict", map[string]any{
		"session_id": sid, "relay_region": "cn-east-1", "measured_mbps": 3.2, "verdict": "below_floor",
	})
	decision := <-s.consentChan(sid)
	switch decision {
	case "continue":
		s.progressToCompleted(sid, owner)
	case "cancel":
		s.mutateState(sid, func(x *store.Session) { x.State = "rejected"; x.Reason = "consent_cancelled" })
		s.hub.sendToDevice(owner, "pair.rejected", map[string]any{"session_id": sid, "reason": "consent_cancelled"})
	case "strict":
		s.hub.sendToDevice(owner, "connect.failed", map[string]any{"session_id": sid, "reason": "strict_mode_blocked"})
		s.mutateState(sid, func(x *store.Session) { x.State = "failed" })
	}
}

// scnResume — resume：transfer.paused{peer_offline}→2s 后推 resume.state（模拟接收端
// 上报经 C 转发）→transferring→completed。
func (s *Server) scnResume(sid, owner string) {
	s.mutateState(sid, func(x *store.Session) { x.State = "paused" })
	s.hub.sendToDevice(owner, "transfer.paused", map[string]any{"session_id": sid, "reason": "peer_offline"})
	time.Sleep(2 * time.Second) // plan 钉死的 2s 间隔，勿改（对齐「恢复」体感）
	s.hub.sendToDevice(owner, "resume.state", map[string]any{
		"session_id": sid, "file_id": "f1", "contiguous_offset": 1048576,
		"bitmap_ranges": []any{}, "verified_ok": true,
	})
	s.mutateState(sid, func(x *store.Session) { x.State = "transferring" })
	s.progressToCompleted(sid, owner)
}

// scnReject — reject：pair.rejected{reason} + 会话置 rejected。
func (s *Server) scnReject(sid, owner, reason string) {
	s.mutateState(sid, func(x *store.Session) { x.State = "rejected"; x.Reason = reason })
	s.hub.sendToDevice(owner, "pair.rejected", map[string]any{"session_id": sid, "reason": reason})
}

// scnTimeout — timeout：pair.timeout + 会话置 expired（确认超时语义）。
func (s *Server) scnTimeout(sid, owner string) {
	s.mutateState(sid, func(x *store.Session) { x.State = "expired" })
	s.hub.sendToDevice(owner, "pair.timeout", map[string]any{"session_id": sid})
}
