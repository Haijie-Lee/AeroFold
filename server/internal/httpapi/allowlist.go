package httpapi

// 发送方白名单端点（契约 REVISION v1.1 端点表 allowlist 三行 + plan Task 6）。
// 错误码字面值严格取契约（R-CONTRACT-1）：VALIDATION_FAILED/400、
// DEVICE_AUTH_FAILED/401——本文件无私造码。鉴权由路由装配处 auth.Middleware 承载。

import (
	"errors"
	"net/http"
	"strconv"
	"time"

	"github.com/go-chi/chi/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/allowlist"
)

// allowlistAddRequest 请求体（plan「请求体」表 :114 逐字字段名）：
// {sender_device_id: string, public_key_fingerprint: string(64 hex 小写)}。
type allowlistAddRequest struct {
	SenderDeviceID       string `json:"sender_device_id"`
	PublicKeyFingerprint string `json:"public_key_fingerprint"`
}

// isLowerHexDigit 报告 c 是否为小写十六进制字符（0-9 / a-f）。
func isLowerHexDigit(c byte) bool {
	return c >= '0' && c <= '9' || c >= 'a' && c <= 'f'
}

// validateFingerprint 契约 :114「64 hex 小写」逐字校验：大写/混合大小写/非 hex/
// 长度不符一律 false。不复用 hex.DecodeString——它放行大写，违契约。
func validateFingerprint(s string) bool {
	if len(s) != 64 {
		return false
	}
	for i := 0; i < len(s); i++ {
		if !isLowerHexDigit(s[i]) {
			return false
		}
	}
	return true
}

// validDeviceIDCharset 设备号形态校验（U-M1-04 终审评估 #14 当场修复档）：
// sender_device_id 会被拼进 DELETE /allowlist/{sender_device_id} 路由段，含 `/` 等
// 路由段字符时「可增不可删」（chi 单段匹配永不命中，行永久残留）。契约未定字符集，
// 取设备号生成域 [A-Za-z0-9_-]（devices.go deviceIDPrefix+base64url 恰全覆盖）。
func validDeviceIDCharset(s string) bool {
	if len(s) == 0 {
		return false
	}
	for i := 0; i < len(s); i++ {
		c := s[i]
		switch {
		case c >= 'A' && c <= 'Z', c >= 'a' && c <= 'z', c >= '0' && c <= '9', c == '_', c == '-':
		default:
			return false
		}
	}
	return true
}

// allowlistEntry 形状钉自端点表（U-M1-02 3 字段）+ A7 增量（挂起⑧兑现，REVISION v1.2
// 提案表）：last_delivered_at 可空——无会话 → JSON null；时间出口 UTC 归一（见 handler）。
// R-CONTRACT-9：既有 3 字段零删改，本字段为唯一获准的既有响应扩展。
type allowlistEntry struct {
	SenderDeviceID  string  `json:"sender_device_id"`
	Fingerprint     string  `json:"fingerprint"`
	CreatedAt       string  `json:"created_at"`
	LastDeliveredAt *string `json:"last_delivered_at"`
}

type allowlistListResponse struct {
	Entries []allowlistEntry `json:"entries"`
	Cursor  string           `json:"cursor"`
}

// listAllowlistHandler GET /api/v1/allowlist：keyset 分页（cursor/limit 查询参数），
// limit 缺省 50、上限 200、超出钳制（钳制在 allowlist.List 单一出处，同 keys 口径）；
// 游标损坏（ErrMalformedCursor，errors.Is 可判）→ 400 VALIDATION_FAILED。
func listAllowlistHandler(svc *allowlist.Service) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		limit := 50
		if raw := r.URL.Query().Get("limit"); raw != "" {
			n, err := strconv.Atoi(raw)
			if err != nil {
				writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "limit must be an integer", nil)
				return
			}
			limit = n
		}
		entries, cursor, err := svc.List(r.Context(), deviceID, r.URL.Query().Get("cursor"), limit)
		if err != nil {
			// 损坏游标是客户端可控输入 → 400 VALIDATION_FAILED（不落 500，keys 同判例）
			if errors.Is(err, allowlist.ErrMalformedCursor) {
				writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "malformed cursor", nil)
				return
			}
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		items := make([]allowlistEntry, 0, len(entries))
		for _, e := range entries {
			// parked 指针：pgx v5.11 从 timestamptz 扫出的 time 落 time.Local，
			// 出口必须 .UTC().Format(RFC3339)，否则非 UTC 主机输出 +08:00 违约 §2.4
			item := allowlistEntry{
				SenderDeviceID: e.SenderDeviceID,
				Fingerprint:    e.Fingerprint,
				CreatedAt:      e.CreatedAt.UTC().Format(time.RFC3339),
			}
			if e.LastDeliveredAt != nil {
				utc := e.LastDeliveredAt.UTC().Format(time.RFC3339)
				item.LastDeliveredAt = &utc
			}
			items = append(items, item)
		}
		writeJSON(w, http.StatusOK, allowlistListResponse{Entries: items, Cursor: cursor})
	}
}

// addAllowlistHandler POST /api/v1/allowlist：201 {}（端点表逐字）。
// sender_device_id 必填非空、fingerprint 64 hex 小写，任一违反 → 400。
func addAllowlistHandler(svc *allowlist.Service) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		var req allowlistAddRequest
		if !decodeJSON(w, r, &req) {
			return
		}
		switch {
		case req.SenderDeviceID == "":
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "sender_device_id is required", nil)
			return
		case !validDeviceIDCharset(req.SenderDeviceID):
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "sender_device_id contains invalid characters", nil)
			return
		case !validateFingerprint(req.PublicKeyFingerprint):
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "public_key_fingerprint must be 64 lowercase hex characters", nil)
			return
		}
		if err := svc.Add(r.Context(), deviceID, req.SenderDeviceID, req.PublicKeyFingerprint); err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		writeJSON(w, http.StatusCreated, struct{}{})
	}
}

// removeAllowlistHandler DELETE /api/v1/allowlist/{sender_device_id}：200 {}（逐字）。
// 删除幂等（端点表无 404 行）：查无该项同样 200。
func removeAllowlistHandler(svc *allowlist.Service) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		if err := svc.Remove(r.Context(), deviceID, chi.URLParam(r, "sender_device_id")); err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		writeJSON(w, http.StatusOK, struct{}{})
	}
}
