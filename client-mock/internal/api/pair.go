// 配对族 — POST /pair/prepare、POST /pair（契约 §3.5；密钥表/幂等语义按 U-UI-02 plan T2）。
package api

import (
	"encoding/json"
	"net/http"
	"time"

	"github.com/Haijie-Lee/AeroFold/client-mock/internal/store"
)

// keyTable — 有效密钥恰两把（契约矩阵「设备/密钥 mock 值」行）；表外一律 KEY_INVALID 403。
var keyTable = map[string]string{
	"AF7K-2M9Q":                  "temp",
	"AF-2M9QX8VHKND4TQEC7RJ1PW5": "fixed",
}

// pairPrepareResp — need_confirm = 临时密钥恒 true（人工确认流），固定密钥 false。
type pairPrepareResp struct {
	Receiver    receiverInfo `json:"receiver"`
	Online      bool         `json:"online"`
	NeedConfirm bool         `json:"need_confirm"`
}

type receiverInfo struct {
	DeviceID string `json:"device_id"`
	Name     string `json:"name"`
	Platform string `json:"platform"`
}

// handlePairPrepare — 发送前预检：不下发凭证、不消耗密钥（契约 §3.5）。
// 在线态只读快照；真正的竞态拦截在 /pair 复检（T2「prepare 通过后仍复检」）。
func (s *Server) handlePairPrepare(w http.ResponseWriter, r *http.Request) {
	var req struct {
		Key string `json:"key"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		validationErr(w, r, "body")
		return
	}
	keyType, ok := keyTable[req.Key]
	if !ok {
		writeErr(w, r, "KEY_INVALID", nil)
		return
	}
	rcv := s.st.Receiver()
	writeJSON(w, http.StatusOK, pairPrepareResp{
		Receiver:    receiverInfo{DeviceID: rcv.DeviceID, Name: rcv.Name, Platform: rcv.Platform},
		Online:      rcv.Online,
		NeedConfirm: keyType == "temp",
	})
}

type pairReq struct {
	Key            string           `json:"key"`
	Files          []store.FileMeta `json:"files"`
	PathPreference string           `json:"path_preference"`
	StrictDirect   bool             `json:"strict_direct"`
	IPv6Enabled    bool             `json:"ipv6_enabled"`
}

// handlePair — 提交密钥+文件清单。顺序 = 鉴权（中间件）→ Idempotency-Key 必带 →
// 幂等重放 → 密钥校验 → 接收端在线复检（竞态拦截点）→ 建会话。
// 两密钥形态字段并给（{session_id} ⊂ {session_id,state,expires_at,...}）：契约 §3.5 是
// 「或」关系，§0 允许字段超集，下游 consent/GET 均需 session_id（plan T2 定稿）。
func (s *Server) handlePair(w http.ResponseWriter, r *http.Request) {
	dev, _ := deviceFrom(r)
	idemKey := r.Header.Get("Idempotency-Key")
	if idemKey == "" {
		validationErr(w, r, "Idempotency-Key")
		return
	}

	// 幂等重放：命中即逐字节回放首次 2xx 响应（缓存只存 2xx，4xx 不缓存 → 失败可重试）
	if ent, ok := s.st.GetIdem(idemKey, dev.DeviceID); ok {
		writeRaw(w, ent.Status, ent.Body)
		return
	}

	var req pairReq
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		validationErr(w, r, "body")
		return
	}
	keyType, ok := keyTable[req.Key]
	if !ok {
		writeErr(w, r, "KEY_INVALID", nil)
		return
	}
	// 竞态拦截语义：prepare 通过后 pair 仍复检在线态；offline → 409 附 last_seen_at
	rcv := s.st.Receiver()
	if !rcv.Online {
		writeErr(w, r, "RECEIVER_OFFLINE", map[string]any{"last_seen_at": rcv.LastSeen})
		return
	}

	var expiresAt *time.Time
	state := "accepted"
	if keyType == "temp" {
		state = "pending"
		t := time.Now().Add(120 * time.Second) // confirm_timeout 契约定版 120s
		expiresAt = &t
	}
	sess := s.st.CreateSession(dev.DeviceID, req.Key, keyType, state, req.Files, req.IPv6Enabled, expiresAt)

	// 临时密钥 pair 无任何 WS 外发（无接收端客户端）；pending 会话由 /__mock 场景推进
	var resp map[string]any
	if keyType == "fixed" {
		resp = map[string]any{"session_id": sess.SessionID}
	} else {
		resp = map[string]any{
			"session_id":              sess.SessionID,
			"state":                   "pending",
			"expires_at":              expiresAt.UTC().Format(time.RFC3339),
			"confirm_timeout_seconds": 120,
		}
	}

	// marshal 在缓存前做一次：缓存字节 = 响应字节，重放天然逐字节一致
	body, err := json.Marshal(resp)
	if err != nil {
		writeErr(w, r, "INTERNAL_ERROR", nil)
		return
	}
	s.st.PutIdem(idemKey, dev.DeviceID, http.StatusOK, body)
	writeRaw(w, http.StatusOK, body)
}
