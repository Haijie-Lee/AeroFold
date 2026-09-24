// 会话族 — 8 端点 + 内存状态机（U-UI-02 T3；状态集全集出处 =
// docs/designs/web-ui/state-data-contract.md §1：pending/accepted/connecting/relay_verifying/
// awaiting_consent/transferring/paused/completed/rejected/failed/expired/abandoned）。
package api

import (
	"encoding/json"
	"errors"
	"net/http"
	"strings"
	"time"

	"github.com/Haijie-Lee/AeroFold/client-mock/internal/store"
)

// errStateConflict — 非 pending 会话上执行 accept/reject 的哨兵（映射 409 SESSION_STATE_CONFLICT）。
var errStateConflict = errors.New("session state conflict")

// candidateTypes — 契约 §3.6 枚举：lan|ipv4_srflx|ipv6|relay。
var candidateTypes = map[string]bool{"lan": true, "ipv4_srflx": true, "ipv6": true, "relay": true}

// sessionOf — 归属校验一体化的读点：不存在或不属本设备一律 404 SESSION_NOT_FOUND
// （契约语义：404 同时覆盖「不存在」与「不属于本设备」，不泄露他人会话存在性）。
// 返回值拷贝：读路径持锁取快照，与场景 goroutine 的 MutateSession 写隔离（R4，-race 实证）。
func (s *Server) sessionOf(r *http.Request, id string) (store.Session, bool) {
	dev, _ := deviceFrom(r)
	sess, ok := s.st.SessionByID(id)
	if !ok || sess.DeviceID != dev.DeviceID {
		return store.Session{}, false
	}
	return sess, true
}

// handleSessionGet — {session_id, state, progress:{bytes_sent,total_bytes}, path_type?, updated_at}。
func (s *Server) handleSessionGet(w http.ResponseWriter, r *http.Request) {
	sess, ok := s.sessionOf(r, r.PathValue("id"))
	if !ok {
		writeErr(w, r, "SESSION_NOT_FOUND", nil)
		return
	}
	progress := map[string]any{"bytes_sent": sess.BytesSent, "total_bytes": sess.TotalBytes}
	resp := map[string]any{
		"session_id": sess.SessionID,
		"state":      sess.State,
		"progress":   progress,
		"updated_at": sess.UpdatedAt.UTC().Format(time.RFC3339),
	}
	if sess.PathType != "" { // path_type 契约为可选字段（?），未定时不下发
		resp["path_type"] = sess.PathType
	}
	writeJSON(w, http.StatusOK, resp)
}

// transition — accept/reject 共用推进：pending → 目标态；其余 409（T3「同冲突规则」）。
func (s *Server) transition(w http.ResponseWriter, r *http.Request, target string, apply func(*store.Session)) {
	id := r.PathValue("id")
	dev, _ := deviceFrom(r)
	err := s.st.MutateSession(id, func(sess *store.Session) error {
		if sess.DeviceID != dev.DeviceID {
			return store.ErrNotFound
		}
		if sess.State != "pending" {
			return errStateConflict
		}
		apply(sess)
		sess.State = target
		return nil
	})
	writeTransitionResult(w, r, err)
}

// writeTransitionResult — 哨兵 error → HTTP 语义的唯一映射点。
func writeTransitionResult(w http.ResponseWriter, r *http.Request, err error) {
	switch {
	case err == nil:
		w.WriteHeader(http.StatusNoContent)
	case errors.Is(err, store.ErrNotFound):
		writeErr(w, r, "SESSION_NOT_FOUND", nil)
	case errors.Is(err, errStateConflict):
		writeErr(w, r, "SESSION_STATE_CONFLICT", nil)
	default:
		writeErr(w, r, "INTERNAL_ERROR", nil)
	}
}

// handleSessionAccept — 空 body → 204；pending→accepted。
func (s *Server) handleSessionAccept(w http.ResponseWriter, r *http.Request) {
	s.transition(w, r, "accepted", func(*store.Session) {})
}

// handleSessionReject — {"reason"} → 204；pending→rejected（reason 留存供场景回放）。
func (s *Server) handleSessionReject(w http.ResponseWriter, r *http.Request) {
	var req struct {
		Reason string `json:"reason"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		validationErr(w, r, "body")
		return
	}
	s.transition(w, r, "rejected", func(sess *store.Session) { sess.Reason = req.Reason })
}

type candidatesReq struct {
	Candidates []store.Candidate `json:"candidates"`
}

// handleSessionCandidatesPost — Idempotency-Key 必带（契约 §2.4 强制面）；C6：
// ipv6_enabled=false（创建时记录）时候选含 `:` 的 ipv6 地址 → 400 VALIDATION_FAILED。
func (s *Server) handleSessionCandidatesPost(w http.ResponseWriter, r *http.Request) {
	dev, _ := deviceFrom(r)
	idemKey := r.Header.Get("Idempotency-Key")
	if idemKey == "" {
		validationErr(w, r, "Idempotency-Key")
		return
	}
	if ent, ok := s.st.GetIdem(idemKey, dev.DeviceID); ok { // 204 也入幂等缓存（2xx）
		writeRaw(w, ent.Status, ent.Body)
		return
	}
	id := r.PathValue("id")
	sess, ok := s.sessionOf(r, id)
	if !ok {
		writeErr(w, r, "SESSION_NOT_FOUND", nil)
		return
	}
	var req candidatesReq
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		validationErr(w, r, "body")
		return
	}
	for _, c := range req.Candidates {
		if !candidateTypes[c.Type] {
			validationErr(w, r, "candidates")
			return
		}
		// C6 判据用 ip 含 `:` 而非 type==ipv6：与 plan 逐字一致（地址形态优先于声明）
		if !sess.IPv6Enabled && strings.Contains(c.IP, ":") {
			validationErr(w, r, "candidates")
			return
		}
	}
	err := s.st.MutateSession(id, func(sess *store.Session) error {
		sess.Candidates = req.Candidates
		return nil
	})
	if err != nil {
		writeErr(w, r, "SESSION_NOT_FOUND", nil)
		return
	}
	// 204 无体；缓存空体 2xx 供同 key 重放
	s.st.PutIdem(idemKey, dev.DeviceID, http.StatusNoContent, nil)
	w.WriteHeader(http.StatusNoContent)
}

// handleSessionCandidatesGet — 拉取本会话候选列表（mock 单端语义：就是上报过的那份）。
func (s *Server) handleSessionCandidatesGet(w http.ResponseWriter, r *http.Request) {
	sess, ok := s.sessionOf(r, r.PathValue("id"))
	if !ok {
		writeErr(w, r, "SESSION_NOT_FOUND", nil)
		return
	}
	if sess.Candidates == nil {
		sess.Candidates = []store.Candidate{} // 空表也要出 [] 而非 null（客户端遍历友好）
	}
	writeJSON(w, http.StatusOK, map[string]any{"candidates": sess.Candidates})
}

// handleSessionPath — 建链结果上报（C5）：measured_mbps<0 或 ≥10^6 → 400（KI-015 上界
// 意识）；纯存储不驱动状态机（T3 逐字）。
func (s *Server) handleSessionPath(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	if _, ok := s.sessionOf(r, id); !ok {
		writeErr(w, r, "SESSION_NOT_FOUND", nil)
		return
	}
	var req struct {
		PathType     string  `json:"path_type"`
		MeasuredMbps float64 `json:"measured_mbps"`
		RTTMs        float64 `json:"rtt_ms"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		validationErr(w, r, "body")
		return
	}
	if req.MeasuredMbps < 0 || req.MeasuredMbps >= 1e6 {
		validationErr(w, r, "measured_mbps")
		return
	}
	err := s.st.MutateSession(id, func(sess *store.Session) error {
		sess.PathType = req.PathType
		return nil
	})
	if err != nil {
		writeErr(w, r, "SESSION_NOT_FOUND", nil)
		return
	}
	w.WriteHeader(http.StatusNoContent)
}

// handleSessionResumeState — 接收端续传状态上报（R→C→S 的 mock 留存点）。
func (s *Server) handleSessionResumeState(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	if _, ok := s.sessionOf(r, id); !ok {
		writeErr(w, r, "SESSION_NOT_FOUND", nil)
		return
	}
	var req map[string]any
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		validationErr(w, r, "body")
		return
	}
	err := s.st.MutateSession(id, func(sess *store.Session) error {
		sess.ResumeState = req
		return nil
	})
	if err != nil {
		writeErr(w, r, "SESSION_NOT_FOUND", nil)
		return
	}
	w.WriteHeader(http.StatusNoContent)
}

// handleSessionFiles — 声明文件元数据（直连路径仅控制面登记，契约 §3.6 注）。
func (s *Server) handleSessionFiles(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	if _, ok := s.sessionOf(r, id); !ok {
		writeErr(w, r, "SESSION_NOT_FOUND", nil)
		return
	}
	var req struct {
		Files []store.FileMeta `json:"files"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		validationErr(w, r, "body")
		return
	}
	err := s.st.MutateSession(id, func(sess *store.Session) error {
		sess.Files = req.Files
		return nil
	})
	if err != nil {
		writeErr(w, r, "SESSION_NOT_FOUND", nil)
		return
	}
	w.WriteHeader(http.StatusNoContent)
}
