// 设备族 — POST /devices/register、GET /devices/me、GET /devices/{id}/presence（契约 §3.2）。
package api

import (
	"encoding/base64"
	"encoding/json"
	"net/http"
)

// handleRegister — 免鉴权。body {public_key(ed25519 base64), platform, name} →
// {device_id, server_nonce, token}。响应字段是契约 §3.2（{device_id, server_nonce}）的
// 超集：mock 直接下发不透明 token 免二次换票（§0 客户端兼容原则允许字段超集；
// token 永不过期 = 对齐快照挂起①）。dev 简化：不校验 key 形态（T6 smoke 用伪 key 直通）。
func (s *Server) handleRegister(w http.ResponseWriter, r *http.Request) {
	var req struct {
		PublicKey string `json:"public_key"`
		Platform  string `json:"platform"`
		Name      string `json:"name"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		validationErr(w, r, "body")
		return
	}
	// base64 解码 std/raw 双尝试（T6 smoke 的无 padding 值走 RawStdEncoding）；
	// 解码失败存 nil——注册照常成功，WS 验签时自然 4401
	pub, _ := base64.StdEncoding.DecodeString(req.PublicKey)
	if len(pub) == 0 {
		pub, _ = base64.RawStdEncoding.DecodeString(req.PublicKey)
	}
	dev := s.st.RegisterDevice(pub, req.Platform, req.Name)
	writeJSON(w, http.StatusOK, map[string]any{
		"device_id":    dev.DeviceID,
		"server_nonce": dev.Nonce,
		"token":        dev.Token,
	})
}

// handleMe — 本设备信息。mock 单连接语义下 online 恒 true（契约矩阵「devices 读面」行）。
func (s *Server) handleMe(w http.ResponseWriter, r *http.Request) {
	dev, _ := deviceFrom(r)
	writeJSON(w, http.StatusOK, map[string]any{
		"device_id":    dev.DeviceID,
		"platform":     dev.Platform,
		"name":         dev.Name,
		"online":       true,
		"last_seen_at": nowRFC3339(),
	})
}

// presenceResp — last_seen_at 需要三态（固定值/now/null），用指针承载 null。
type presenceResp struct {
	DeviceID   string  `json:"device_id"`
	Online     bool    `json:"online"`
	LastSeenAt *string `json:"last_seen_at"`
}

// handlePresence — 目标设备在线状态（FR-4.6b 发送按钮解锁依据）。
// 未知 device_id → 200 {device_id:<原样回显>, online:false, last_seen_at:null}
// （mock 简化，不回 404——入对账注记，T5）。
func (s *Server) handlePresence(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	dev, ok := s.st.DeviceByID(id)
	if !ok {
		writeJSON(w, http.StatusOK, presenceResp{DeviceID: id, Online: false})
		return
	}
	ls := dev.LastSeen
	writeJSON(w, http.StatusOK, presenceResp{DeviceID: dev.DeviceID, Online: dev.Online, LastSeenAt: &ls})
}
