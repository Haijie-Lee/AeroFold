package httpapi

import (
	"net/http"

	"github.com/go-chi/chi/v5/middleware"
)

// errorEnvelope 形状钉自 API 契约 v1.0 §2.1（.campaign/evidence/m0/u02-api-contract.md）。
// 本单元无业务错误调用方——404/405 走框架默认纯 HTTP 状态码（2026-09-22 用户裁定：
// 契约 §2.2 错误码表无通用 404/405 码，不私造）；本 helper 供后续单元使用，
// code 字面值一律取自契约 §2.2，禁止在本包新增码表外字面值。
type errorEnvelope struct {
	Error     string         `json:"error"`
	Message   string         `json:"message"`
	Details   map[string]any `json:"details,omitempty"`
	RequestID string         `json:"request_id"`
}

// writeError 按契约 §2.1 信封写错误响应；request_id 取 chi middleware.RequestID。
func writeError(w http.ResponseWriter, r *http.Request, status int, code, message string, details map[string]any) {
	writeJSON(w, status, errorEnvelope{
		Error:     code,
		Message:   message,
		Details:   details,
		RequestID: middleware.GetReqID(r.Context()),
	})
}
