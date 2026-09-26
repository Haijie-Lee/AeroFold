// 错误信封与错误码表 — 逐字守 docs/api/contract-v1.md §2.1/§2.2（U-UI-02 T1）。
//
// 信封四字段 {error, message, details, request_id}；错误码全量 16 项，
// HTTP 状态映射逐行一致——映射唯一真源 = 本文件 errTable（errors_test.go 逐行钉死）。
package api

import (
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"net/http"
)

// errSpec — 单错误码的 HTTP 状态与面向用户的可读描述（契约 §2.2「语义」列改写）。
type errSpec struct {
	HTTP    int
	Message string
}

// errTable — 契约 §2.2 全 16 行逐行入表；禁造表外码（Global Constraint 5）。
// details 落点由调用方给：RECEIVER_OFFLINE→last_seen_at、RATE_LIMITED→retry_after_seconds
// （mock 恒 60）、VALIDATION_FAILED→fields 数组（契约矩阵「details 落点」行）。
var errTable = map[string]errSpec{
	"RECEIVER_OFFLINE":       {409, "接收端离线"},
	"KEY_INVALID":            {403, "密钥错误或已吊销"},
	"KEY_EXPIRED":            {403, "临时密钥过期"},
	"KEY_ALREADY_USED":       {409, "临时密钥已消耗"},
	"NOT_IN_ALLOWLIST":       {403, "发送端设备不在白名单"},
	"CONFIRM_TIMEOUT":        {409, "临时密钥确认超时"},
	"SESSION_NOT_FOUND":      {404, "会话不存在或不属于本设备"},
	"SESSION_STATE_CONFLICT": {409, "当前会话状态不允许该操作"},
	"TICKET_EXPIRED":         {401, "会话票据过期"},
	"DEVICE_AUTH_FAILED":     {401, "设备鉴权失败"},
	"RATE_LIMITED":           {429, "触发限流"},
	"QUOTA_EXCEEDED":         {429, "中继流量配额超限"},
	"UPLOAD_OFFSET_MISMATCH": {409, "续传偏移不一致"},
	"PAYLOAD_TOO_LARGE":      {413, "请求体超出大小上限"},
	"VALIDATION_FAILED":      {400, "请求字段校验失败"},
	"INTERNAL_ERROR":         {500, "服务端内部错误"},
}

// rateLimitRetryAfter — RATE_LIMITED 的 details.retry_after_seconds 恒 60（契约矩阵）。
const rateLimitRetryAfter = 60

// writeErr — 按码写 §2.1 信封；request_id = 12hex crypto/rand（排障用，契约 §2.1）。
// 表外码走 INTERNAL_ERROR 兜底（dev 工具：宁可 500 也不静默 200）。
func writeErr(w http.ResponseWriter, r *http.Request, code string, details map[string]any) {
	spec, ok := errTable[code]
	if !ok {
		code = "INTERNAL_ERROR"
		spec = errTable[code]
	}
	if details == nil {
		details = map[string]any{}
	}
	// RATE_LIMITED 的 retry_after 是契约级附随字段，统一在此注入防调用点漏带
	if code == "RATE_LIMITED" {
		if _, has := details["retry_after_seconds"]; !has {
			details["retry_after_seconds"] = rateLimitRetryAfter
		}
	}
	body := map[string]any{
		"error":      code,
		"message":    spec.Message,
		"details":    details,
		"request_id": requestID(),
	}
	writeJSON(w, spec.HTTP, body)
}

// requestID — 6 字节 crypto/rand → 12 hex 小写。
func requestID() string {
	b := make([]byte, 6)
	if _, err := rand.Read(b); err != nil {
		return "req-err" // crypto/rand 失败极罕见；占位保信封四字段结构完整
	}
	return hex.EncodeToString(b)
}

// validationErr — VALIDATION_FAILED 快捷：details.fields 数组（契约 §2.2）。
func validationErr(w http.ResponseWriter, r *http.Request, fields ...string) {
	writeErr(w, r, "VALIDATION_FAILED", map[string]any{"fields": fields})
}

// writeRaw — 原样写响应字节（幂等重放专用：缓存字节与首发字节同源，天然逐字节一致）。
func writeRaw(w http.ResponseWriter, status int, body []byte) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	w.Write(body)
}

// writeJSON — 统一 JSON 出口：状态先行、Content-Type 显式；json.Marshal 对
// map 键按字典序输出（编码确定 → T2 幂等缓存「逐字节重放」有稳定字节源）。
func writeJSON(w http.ResponseWriter, status int, v any) {
	b, err := json.Marshal(v)
	if err != nil {
		// 兜底：marshal 失败对 map[string]any 实际不可达，但信封纪律优先于静默 200
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(http.StatusInternalServerError)
		fmt.Fprint(w, `{"error":"INTERNAL_ERROR","message":"marshal failed","details":{},"request_id":""}`)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	w.Write(b)
}
