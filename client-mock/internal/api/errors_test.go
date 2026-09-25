// 错误码表与信封测试 — T1-A2：16 码 → HTTP 映射逐行断言 + 信封四字段逐字断言。
package api

import (
	"encoding/json"
	"net/http/httptest"
	"reflect"
	"regexp"
	"testing"
)

// TestErrorTableHTTPMapping — 契约 §2.2 全 16 行逐行钉 HTTP 状态；
// 表外新增/删行由 len(errTable)!=16 兜底防漂移。
func TestErrorTableHTTPMapping(t *testing.T) {
	cases := []struct {
		name     string
		code     string
		wantHTTP int
	}{
		{"RECEIVER_OFFLINE_409", "RECEIVER_OFFLINE", 409},
		{"KEY_INVALID_403", "KEY_INVALID", 403},
		{"KEY_EXPIRED_403", "KEY_EXPIRED", 403},
		{"KEY_ALREADY_USED_409", "KEY_ALREADY_USED", 409},
		{"NOT_IN_ALLOWLIST_403", "NOT_IN_ALLOWLIST", 403},
		{"CONFIRM_TIMEOUT_409", "CONFIRM_TIMEOUT", 409},
		{"SESSION_NOT_FOUND_404", "SESSION_NOT_FOUND", 404},
		{"SESSION_STATE_CONFLICT_409", "SESSION_STATE_CONFLICT", 409},
		{"TICKET_EXPIRED_401", "TICKET_EXPIRED", 401},
		{"DEVICE_AUTH_FAILED_401", "DEVICE_AUTH_FAILED", 401},
		{"RATE_LIMITED_429", "RATE_LIMITED", 429},
		{"QUOTA_EXCEEDED_429", "QUOTA_EXCEEDED", 429},
		{"UPLOAD_OFFSET_MISMATCH_409", "UPLOAD_OFFSET_MISMATCH", 409},
		{"PAYLOAD_TOO_LARGE_413", "PAYLOAD_TOO_LARGE", 413},
		{"VALIDATION_FAILED_400", "VALIDATION_FAILED", 400},
		{"INTERNAL_ERROR_500", "INTERNAL_ERROR", 500},
	}
	if len(errTable) != 16 {
		t.Fatalf("errTable 应恰 16 项（契约 §2.2 全量），实得 %d", len(errTable))
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			spec, ok := errTable[tc.code]
			if !ok {
				t.Fatalf("错误码 %s 未入表", tc.code)
			}
			if spec.HTTP != tc.wantHTTP {
				t.Fatalf("%s HTTP = %d, want %d", tc.code, spec.HTTP, tc.wantHTTP)
			}
			if spec.Message == "" {
				t.Fatalf("%s message 不得为空（信封字段逐字）", tc.code)
			}
		})
	}
}

// TestWriteErrEnvelope — §2.1 信封四字段逐字：error/message/details/request_id 全在且值正确。
func TestWriteErrEnvelope(t *testing.T) {
	cases := []struct {
		name        string
		code        string
		details     map[string]any
		wantDetails map[string]any
	}{
		{
			name:        "带 details RECEIVER_OFFLINE",
			code:        "RECEIVER_OFFLINE",
			details:     map[string]any{"last_seen_at": "2026-09-25T00:00:00Z"},
			wantDetails: map[string]any{"last_seen_at": "2026-09-25T00:00:00Z"},
		},
		{
			name:        "RATE_LIMITED 自动附 retry_after_seconds_60",
			code:        "RATE_LIMITED",
			details:     nil,
			wantDetails: map[string]any{"retry_after_seconds": float64(60)},
		},
		{
			name:        "VALIDATION_FAILED_fields 数组",
			code:        "VALIDATION_FAILED",
			details:     map[string]any{"fields": []string{"Idempotency-Key"}},
			wantDetails: map[string]any{"fields": []any{"Idempotency-Key"}},
		},
		{"nil details 展开", "KEY_INVALID", nil, map[string]any{}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			rec := httptest.NewRecorder()
			req := httptest.NewRequest("POST", "/api/v1/pair", nil)
			writeErr(rec, req, tc.code, tc.details)

			if got := rec.Code; got != errTable[tc.code].HTTP {
				t.Fatalf("status = %d, want %d", got, errTable[tc.code].HTTP)
			}
			// 信封按四字段显式解出逐字断言（禁 map 整体比对吞掉多余/缺失键）
			var env struct {
				Error     string         `json:"error"`
				Message   string         `json:"message"`
				Details   map[string]any `json:"details"`
				RequestID string         `json:"request_id"`
			}
			if err := json.Unmarshal(rec.Body.Bytes(), &env); err != nil {
				t.Fatalf("响应非合法 JSON: %v\nbody=%s", err, rec.Body.String())
			}
			if env.Error != tc.code {
				t.Fatalf("error = %q, want %q", env.Error, tc.code)
			}
			if env.Message == "" {
				t.Fatal("message 不得为空")
			}
			if len(env.Details) != len(tc.wantDetails) {
				t.Fatalf("details 键数 = %d, want %d（%v）", len(env.Details), len(tc.wantDetails), env.Details)
			}
			for k, want := range tc.wantDetails {
				got, ok := env.Details[k]
				// DeepEqual 而非 !=：fields 为 []any 切片，== 不可比较会 panic
				if !ok || !reflect.DeepEqual(got, want) {
					t.Fatalf("details[%q] = %v, want %v", k, got, want)
				}
			}
			if !regexp.MustCompile(`^[0-9a-f]{12}$`).MatchString(env.RequestID) {
				t.Fatalf("request_id = %q, want 12hex 小写", env.RequestID)
			}
		})
	}
}
