package httpapi

import (
	"encoding/json"
	"errors"
	"net/http"
	"strconv"
	"strings"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/auth"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// 设备自管理端点（me GET/PATCH/DELETE，契约 REVISION v1.1 端点表三行）。
// 错误码字面值严格取契约（R-CONTRACT-1）：VALIDATION_FAILED/400、
// DEVICE_AUTH_FAILED/401、INTERNAL_ERROR/500——本文件无私造码。
// 鉴权由路由装配处的 auth.Middleware 承载（F6：每请求校验 devices.revoked_at）。

// meResponse 形状钉自端点表：200 {"device_id","name","platform","receiving_paused","created_at"}。
// PATCH 成功响应同 GET（端点表「200 同 GET」），故 GET/PATCH 共用此形状。
type meResponse struct {
	DeviceID        string `json:"device_id"`
	Name            string `json:"name"`
	Platform        string `json:"platform"`
	ReceivingPaused bool   `json:"receiving_paused"`
	CreatedAt       string `json:"created_at"`
}

// scanMeRow 把 RETURNING/SELECT 行装入 meResponse；created_at 为 timestamptz，
// 出口统一 RFC3339（与 challenge/token 的 expires_at 同一格式口径）。
func scanMeRow(row pgx.Row) (meResponse, error) {
	var resp meResponse
	var createdAt time.Time
	err := row.Scan(&resp.DeviceID, &resp.Name, &resp.Platform, &resp.ReceivingPaused, &createdAt)
	if err != nil {
		return resp, err
	}
	// UTC() 归一不可省：pgx 从 timestamptz 扫出的 time 落 time.Local，
	// 直接 Format 在非 UTC 时区主机（Task 7 的 ecs-prod）会输出 +08:00 违约契约 §2.4
	resp.CreatedAt = createdAt.UTC().Format(time.RFC3339)
	return resp, nil
}

// authedDeviceID 取中间件注入的主体；缺值只可能源于装配疏漏（/me 恒在 auth.Middleware
// 之下），按 401 兜底而非 500——不因内部错误向调用方暴露装配形态。
func authedDeviceID(w http.ResponseWriter, r *http.Request) (string, bool) {
	deviceID, ok := auth.DeviceIDFrom(r.Context())
	if !ok {
		writeError(w, r, http.StatusUnauthorized, "DEVICE_AUTH_FAILED", "device authentication failed", nil)
	}
	return deviceID, ok
}

// meHandler GET /api/v1/devices/me：按端点表返回本设备当前行。
// revoked_at IS NULL 与中间件同谓词：两查之间被解绑的窗口请求按 401 拒绝。
func meHandler(pool *store.Pool) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		resp, err := scanMeRow(pool.QueryRow(r.Context(),
			`SELECT device_id, name, platform, receiving_paused, created_at
			   FROM devices WHERE device_id = $1 AND revoked_at IS NULL`, deviceID))
		if errors.Is(err, pgx.ErrNoRows) {
			writeError(w, r, http.StatusUnauthorized, "DEVICE_AUTH_FAILED", "device not found or revoked", nil)
			return
		}
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		writeJSON(w, http.StatusOK, resp)
	}
}

// patchMeHandler PATCH /api/v1/devices/me：端点表「{name?: string(≤128),
// receiving_paused?: bool}；两字段全缺 → VALIDATION_FAILED；未知字段 → VALIDATION_FAILED」。
// 显式 map[string]json.RawMessage 解码判定「字段是否出现」：出现且类型非法 → 400；
// 出现且 null 视同未出现（plan 裁定：解码到指针保持 nil）；未出现 → 不动；全未出现 → 400。
func patchMeHandler(pool *store.Pool) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		var fields map[string]json.RawMessage
		// SEC-02：体上限与全 API 统一 1 MiB（maxJSONBodyBytes）——map 解码形态历史上
		// 不经 decodeJSON，超限须先于校验/DB 拦下，防巨值 RawMessage 全量驻留堆
		r.Body = http.MaxBytesReader(w, r.Body, maxJSONBodyBytes)
		// 空 body（io.EOF）与非 JSON 体同归此路 → 400；不得静默当「无更新」
		if err := json.NewDecoder(r.Body).Decode(&fields); err != nil {
			var maxErr *http.MaxBytesError
			if errors.As(err, &maxErr) {
				writeError(w, r, http.StatusRequestEntityTooLarge, "PAYLOAD_TOO_LARGE", "request body exceeds 1 MiB", nil)
				return
			}
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "request body is not valid JSON", nil)
			return
		}
		for k := range fields {
			if k != "name" && k != "receiving_paused" {
				writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "unknown field: "+k, nil)
				return
			}
		}
		var name *string
		var paused *bool
		if raw, ok := fields["name"]; ok {
			if err := json.Unmarshal(raw, &name); err != nil {
				writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "name must be a string", nil)
				return
			}
		}
		if raw, ok := fields["receiving_paused"]; ok {
			if err := json.Unmarshal(raw, &paused); err != nil {
				writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "receiving_paused must be a boolean", nil)
				return
			}
		}
		// null 视同未出现的落点：两个指针仍为 nil 即「全缺」→ 400
		if name == nil && paused == nil {
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "at least one of name or receiving_paused is required", nil)
			return
		}
		// name 约束与 register 同口径（非空 ≤128）：register 拒绝空名，PATCH 不得绕过
		if name != nil && (*name == "" || len(*name) > 128) {
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "name must be at most 128 characters", nil)
			return
		}

		// SET 子句按出现字段动态拼装（字段名是编译期字面量，非用户输入，无注入面）；
		// 占位符序号随 args 追加递增，device_id 恒为末位
		sets := make([]string, 0, 2)
		args := make([]any, 0, 3)
		if name != nil {
			args = append(args, *name)
			sets = append(sets, "name = $"+strconv.Itoa(len(args)))
		}
		if paused != nil {
			args = append(args, *paused)
			sets = append(sets, "receiving_paused = $"+strconv.Itoa(len(args)))
		}
		args = append(args, deviceID)
		// RETURNING 全形状：PATCH 响应同 GET（端点表），单语句免二次查询
		upd := `UPDATE devices SET ` + strings.Join(sets, ", ") +
			` WHERE device_id = $` + strconv.Itoa(len(args)) + ` AND revoked_at IS NULL
			  RETURNING device_id, name, platform, receiving_paused, created_at`
		resp, err := scanMeRow(pool.QueryRow(r.Context(), upd, args...))
		if errors.Is(err, pgx.ErrNoRows) {
			writeError(w, r, http.StatusUnauthorized, "DEVICE_AUTH_FAILED", "device not found or revoked", nil)
			return
		}
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		writeJSON(w, http.StatusOK, resp)
	}
}

// deleteMeHandler DELETE /api/v1/devices/me：置 revoked_at=now（端点表逐字）。
// 谓词 revoked_at IS NULL 使语句本身幂等；重复 DELETE 已被中间件 401 拦截，
// 两查窗口竞态下 0 行影响仍按 200 {} 返回（照实幂等语义）。
func deleteMeHandler(pool *store.Pool) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		if _, err := pool.Exec(r.Context(),
			`UPDATE devices SET revoked_at = $2 WHERE device_id = $1 AND revoked_at IS NULL`,
			deviceID, time.Now().UTC()); err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		writeJSON(w, http.StatusOK, struct{}{})
	}
}
