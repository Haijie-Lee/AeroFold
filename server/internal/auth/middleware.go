package auth

import (
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"strings"
	"time"

	"github.com/go-chi/chi/v5/middleware"
	"github.com/jackc/pgx/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// ContextKey 是 context 注入键的自有类型（context.WithValue 要求非原生键类型防碰撞）。
type ContextKey string

// CtxDeviceID 中间件成功后注入的键；下游用 DeviceIDFrom 消费，勿直接断言取值。
const CtxDeviceID ContextKey = "device_id"

// bearerPrefix 按 plan「Bearer 解析」逐字：scheme + 单空格，共 7 字符。
const bearerPrefix = "Bearer "

// DeviceIDFrom 从 context 还原中间件注入的 device_id；无键或空串均视为未认证主体。
func DeviceIDFrom(ctx context.Context) (string, bool) {
	id, ok := ctx.Value(CtxDeviceID).(string)
	return id, ok && id != ""
}

// authErrorEnvelope 与 httpapi.errorEnvelope 同形（契约 §2.1 信封）。auth 不能反向
// import httpapi（httpapi.Config 持 *auth.Signer 会成环），故按契约在此重写形状——
// 字段名逐字：error/message/details(omitempty)/request_id。
type authErrorEnvelope struct {
	Error     string         `json:"error"`
	Message   string         `json:"message"`
	Details   map[string]any `json:"details,omitempty"`
	RequestID string         `json:"request_id"`
}

// Middleware 返回 Bearer 设备鉴权中间件（F6）：token 校验通过后仍必须实时查
// devices.revoked_at——JWT 自包含期内设备可能已被解绑，每请求都核对吊销状态。
// 任一失败 → 401 DEVICE_AUTH_FAILED 信封；DB 故障 → 500 INTERNAL_ERROR（基础设施
// 故障不得伪装成客户端鉴权失败）；成功 → device_id 注入 context 后放行。
func Middleware(signer *Signer, db *store.Pool) func(http.Handler) http.Handler {
	return func(next http.Handler) http.Handler {
		return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			unauthorized := func() {
				w.Header().Set("Content-Type", "application/json; charset=utf-8")
				w.WriteHeader(http.StatusUnauthorized)
				_ = json.NewEncoder(w).Encode(authErrorEnvelope{
					Error:     "DEVICE_AUTH_FAILED",
					Message:   "device authentication failed",
					RequestID: middleware.GetReqID(r.Context()),
				})
			}

			h := r.Header.Get("Authorization")
			if !strings.HasPrefix(h, bearerPrefix) {
				unauthorized()
				return
			}
			deviceID, err := signer.Verify(strings.TrimSpace(h[len(bearerPrefix):]), time.Now().UTC())
			if err != nil {
				unauthorized()
				return
			}

			// revoked_at IS NULL 每请求校验（F6）；SELECT true 足够——只关心存在性
			var ok bool
			err = db.QueryRow(r.Context(),
				`SELECT true FROM devices WHERE device_id = $1 AND revoked_at IS NULL`,
				deviceID).Scan(&ok)
			if errors.Is(err, pgx.ErrNoRows) {
				unauthorized()
				return
			}
			if err != nil {
				w.Header().Set("Content-Type", "application/json; charset=utf-8")
				w.WriteHeader(http.StatusInternalServerError)
				_ = json.NewEncoder(w).Encode(authErrorEnvelope{
					Error:     "INTERNAL_ERROR",
					Message:   "internal error",
					RequestID: middleware.GetReqID(r.Context()),
				})
				return
			}

			next.ServeHTTP(w, r.WithContext(context.WithValue(r.Context(), CtxDeviceID, deviceID)))
		})
	}
}
