package httpapi

// tus 降级信令端点（U-M1-05 Task 3 ①；plan §4.1 端点表 + §7 四时序逐字）：
// POST /api/v1/uploads（Creation 语义——Q2 补契约缺口）、PATCH/HEAD/DELETE
// /api/v1/uploads/{upload_id}。错误码字面值严格取契约 §2.2 表 16 码（R-CONTRACT-1）：
// VALIDATION_FAILED/400、SESSION_NOT_FOUND/404、SESSION_STATE_CONFLICT/409、
// UPLOAD_OFFSET_MISMATCH/409、PAYLOAD_TOO_LARGE/413、INTERNAL_ERROR/500——无私造码。
// 鉴权由路由装配处 auth.Middleware 承载；tus 组零限流（Q11——PATCH 数据面高频，
// IP 桶会打断分片上传）。

import (
	"errors"
	"net/http"
	"strconv"
	"strings"
	"time"

	"github.com/go-chi/chi/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/tus"
)

// tusDeps tus 端点聚合注入（sessionDeps 判例同构）：Q11 零限流故无 Limiter 字段。
type tusDeps struct {
	Tus *tus.Service
}

// tusCreateRequest POST /uploads 请求体（§4.1 逐字两键；Upload-Length 走请求头）。
type tusCreateRequest struct {
	SessionID string `json:"session_id"`
	FileID    string `json:"file_id"`
}

// writeHeadHeaders HEAD 响应专用出口（R2：勿用 writeJSON——它写 body；Go 对 HEAD
// 剥 body 但勿依赖）。四头直设 + WriteHeader(200)：Upload-Offset/Upload-Length/
// Upload-Offset-Authority（SRS :2100 逐字 receiver-reported——M1 实为 server-counted，
// 头值照契约定版）/Tus-Resumable。Upload-Expires 契约 §3.7 未定版 → 不返回（Q1 挂起）。
func writeHeadHeaders(w http.ResponseWriter, offset, length int64) {
	h := w.Header()
	h.Set("Upload-Offset", strconv.FormatInt(offset, 10))
	h.Set("Upload-Length", strconv.FormatInt(length, 10))
	h.Set("Upload-Offset-Authority", "receiver-reported")
	h.Set("Tus-Resumable", tus.TusVersion)
	w.WriteHeader(http.StatusOK)
}

// createUploadHandler POST /api/v1/uploads（§7 Create 时序）：decode → Upload-Length
// 头解析（必填 ≥0）→ tus.Create（404/409/400 面在 Service 内逐序判定）→ 201 三头
// Location/Upload-Offset: 0/Tus-Resumable（§4.1 逐字；body 空——契约只定响应头）。
func createUploadHandler(d tusDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		var req tusCreateRequest
		if !decodeJSON(w, r, &req) {
			return
		}
		// 字段在场校验（§4.1 错误行）：decodeJSON 对零值不报错，缺 session_id/
		// file_id 会落进 Service 层 404/错配歧义——在场缺失就地 400 消歧
		if req.SessionID == "" || req.FileID == "" {
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "session_id and file_id are required", nil)
			return
		}
		// Upload-Length 头必填 ≥0（tus Creation 语义——Q2 裁定）：缺/非整数/负
		// 同归 400 VALIDATION_FAILED
		length, err := strconv.ParseInt(r.Header.Get("Upload-Length"), 10, 64)
		if err != nil || length < 0 {
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "Upload-Length header is required and must be a non-negative integer", nil)
			return
		}
		uploadID, err := d.Tus.Create(r.Context(), deviceID, req.SessionID, req.FileID, length, time.Now().UTC())
		if errors.Is(err, tus.ErrNotFound) {
			writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "session or file not found", nil)
			return
		}
		if errors.Is(err, tus.ErrConflict) {
			writeError(w, r, http.StatusConflict, "SESSION_STATE_CONFLICT", "session or file state does not accept upload creation", nil)
			return
		}
		if errors.Is(err, tus.ErrValidation) {
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "file does not belong to session", nil)
			return
		}
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		h := w.Header()
		h.Set("Location", "/api/v1/uploads/"+uploadID)
		h.Set("Upload-Offset", "0")
		h.Set("Tus-Resumable", tus.TusVersion)
		w.WriteHeader(http.StatusCreated)
	}
}

// postUploadPatchHandler PATCH /api/v1/uploads/{upload_id}（§7 Patch 时序）：
// Upload-Offset 头 + Content-Type 前缀校验（不符 400）→ r.Body 直传 Service
// （丢弃计数——M1 零数据面 Q1；w 由 handler 持有，Service 不触 ResponseWriter）→
// 204 两头 Upload-Offset: <新偏移>/Tus-Resumable。
func postUploadPatchHandler(d tusDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		offset, err := strconv.ParseInt(r.Header.Get("Upload-Offset"), 10, 64)
		if err != nil || offset < 0 {
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "Upload-Offset header is required and must be a non-negative integer", nil)
			return
		}
		// 前缀比对（契约 §3.7 必填头）：tus 客户端可携 charset 等参数，前缀语义足够；
		// 头缺失时前缀不命中同归 400
		if !strings.HasPrefix(r.Header.Get("Content-Type"), "application/offset+octet-stream") {
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "Content-Type must be application/offset+octet-stream", nil)
			return
		}
		newOffset, err := d.Tus.Patch(r.Context(), deviceID, chi.URLParam(r, "upload_id"), offset, r.Body, time.Now().UTC())
		if errors.Is(err, tus.ErrNotFound) {
			writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "upload not found", nil)
			return
		}
		if errors.Is(err, tus.ErrOffsetMismatch) {
			writeError(w, r, http.StatusConflict, "UPLOAD_OFFSET_MISMATCH", "Upload-Offset does not match current offset", nil)
			return
		}
		if errors.Is(err, tus.ErrConflict) {
			writeError(w, r, http.StatusConflict, "SESSION_STATE_CONFLICT", "session state does not accept patch", nil)
			return
		}
		if errors.Is(err, tus.ErrTooLarge) {
			writeError(w, r, http.StatusRequestEntityTooLarge, "PAYLOAD_TOO_LARGE", "patch body exceeds upload length", nil)
			return
		}
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		h := w.Header()
		h.Set("Upload-Offset", strconv.FormatInt(newOffset, 10))
		h.Set("Tus-Resumable", tus.TusVersion)
		w.WriteHeader(http.StatusNoContent)
	}
}

// headUploadHandler HEAD /api/v1/uploads/{upload_id}（§7 Head 时序）：成功 200 四头
// 走 writeHeadHeaders 专用出口（R2）；错误面信封照常（Go 对 HEAD 请求剥 body——
// 客户端按状态码判别，头不剥，§9 断言纪律）。
func headUploadHandler(d tusDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		offset, length, err := d.Tus.Head(r.Context(), deviceID, chi.URLParam(r, "upload_id"))
		if errors.Is(err, tus.ErrNotFound) {
			writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "upload not found", nil)
			return
		}
		if errors.Is(err, tus.ErrConflict) {
			writeError(w, r, http.StatusConflict, "SESSION_STATE_CONFLICT", "session state does not accept head", nil)
			return
		}
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		writeHeadHeaders(w, offset, length)
	}
}

// deleteUploadHandler DELETE /api/v1/uploads/{upload_id}（§7 Delete 时序）：
// 204 + Tus-Resumable 头（tus 1.0 全响应口径；body 空）。副作用 = files.upload_id
// 置 NULL（file.state 不动、transferred_bytes 不清——Q13，复创时重置）。
func deleteUploadHandler(d tusDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		err := d.Tus.Delete(r.Context(), deviceID, chi.URLParam(r, "upload_id"), time.Now().UTC())
		if errors.Is(err, tus.ErrNotFound) {
			writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "upload not found", nil)
			return
		}
		if errors.Is(err, tus.ErrConflict) {
			writeError(w, r, http.StatusConflict, "SESSION_STATE_CONFLICT", "session state does not accept delete", nil)
			return
		}
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		w.Header().Set("Tus-Resumable", tus.TusVersion)
		w.WriteHeader(http.StatusNoContent)
	}
}
