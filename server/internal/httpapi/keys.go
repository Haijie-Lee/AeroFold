package httpapi

// 接收密钥端点（契约 REVISION v1.1 端点表 keys 四行 + plan Task 5）。
// 错误码字面值严格取契约（R-CONTRACT-1）：KEY_SLOT_LIMIT_REACHED/409、
// KEY_INVALID/403、VALIDATION_FAILED/400、DEVICE_AUTH_FAILED/401、
// INTERNAL_ERROR/500——本文件无私造码。鉴权由路由装配处 auth.Middleware 承载。
// F7：密钥写路径与审计在 keys.Service 内部同事务完成，本层只转发 ActorMeta。

import (
	"errors"
	"net/http"
	"strconv"
	"time"

	"github.com/go-chi/chi/v5"
	"github.com/go-chi/chi/v5/middleware"

	"github.com/Haijie-Lee/AeroFold/server/internal/keys"
)

// keysActorMeta 组装审计行动者三元组（A2 取法见 helpers.go；request_id 由 chi 注入）。
func keysActorMeta(r *http.Request) keys.ActorMeta {
	return keys.ActorMeta{IP: clientIP(r), UA: userAgent(r), RequestID: middleware.GetReqID(r.Context())}
}

type keyCreateRequest struct {
	Type string `json:"type"`
	// TTLSeconds nil = 字段未出现；显式 null 同样落 nil（与 PATCH null 裁定同口径）
	TTLSeconds *int `json:"ttl_seconds"`
}

// keyCreateResponse 形状钉自端点表：201 {"key_id","type","prefix","plaintext",
// "expires_at"}；plaintext 仅此一次（列表/轮换旧钥永不回显，规则 H 由 SQL 投影兜底）。
// rotate 响应内层 key 同形状，故共用。
type keyCreateResponse struct {
	KeyID     string `json:"key_id"`
	Type      string `json:"type"`
	Prefix    string `json:"prefix"`
	Plaintext string `json:"plaintext"`
	ExpiresAt string `json:"expires_at"`
}

// createKeysHandler POST /api/v1/receive/keys。
// ttl 校验（plan「请求体」表逐字）：temp 缺省 600、范围 60–3600；fixed 不得带
// ttl_seconds，否则 VALIDATION_FAILED/400。
func createKeysHandler(svc *keys.Service) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		var req keyCreateRequest
		if !decodeJSON(w, r, &req) {
			return
		}
		ttl := 0
		switch {
		case req.Type != "fixed" && req.Type != "temp":
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", `type must be "fixed" or "temp"`, nil)
			return
		case req.Type == "fixed" && req.TTLSeconds != nil:
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "fixed keys must not carry ttl_seconds", nil)
			return
		case req.Type == "temp":
			ttl = int(keys.TempKeyTTLDefault / time.Second) // 缺省 600
			if req.TTLSeconds != nil {
				ttl = *req.TTLSeconds
			}
			// 范围口径以秒为整数比较，与包常量单一出处换算
			if ttl < int(keys.TempKeyTTLMin/time.Second) || ttl > int(keys.TempKeyTTLMax/time.Second) {
				writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "ttl_seconds must be between 60 and 3600", nil)
				return
			}
		}

		now := time.Now().UTC()
		plaintext, id, err := svc.Create(r.Context(), deviceID, req.Type, ttl, now, keysActorMeta(r))
		if errors.Is(err, keys.ErrSlotLimit) {
			writeError(w, r, http.StatusConflict, "KEY_SLOT_LIMIT_REACHED", "fixed key slot limit reached", nil)
			return
		}
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		// expires_at 按 Create 规则重建（Service 签名 plan 逐字只返回 plaintext/id）：
		// fixed → NeverExpires 哨兵；temp → now+ttl。UTC 归一为契约 §2.4 出口纪律。
		expiresAt := keys.NeverExpires
		if req.Type == "temp" {
			expiresAt = now.Add(time.Duration(ttl) * time.Second)
		}
		writeJSON(w, http.StatusCreated, keyCreateResponse{
			KeyID:     id,
			Type:      req.Type,
			Prefix:    plaintext[:4], // prefix = canonical 前 4 字符（与落库口径一致）
			Plaintext: plaintext,
			ExpiresAt: expiresAt.UTC().Format(time.RFC3339),
		})
	}
}

// keyListItem 形状钉自端点表：恰 7 字段；SQL 投影无 key_hash（F7），state 由
// keys.State 现算（F5：状态派生禁 state 列）；rotated_from NULL 序列化为 null。
type keyListItem struct {
	KeyID       string  `json:"key_id"`
	Type        string  `json:"type"`
	Prefix      string  `json:"prefix"`
	CreatedAt   string  `json:"created_at"`
	ExpiresAt   string  `json:"expires_at"`
	State       string  `json:"state"`
	RotatedFrom *string `json:"rotated_from"`
}

type keyListResponse struct {
	Keys   []keyListItem `json:"keys"`
	Cursor string        `json:"cursor"`
}

// listKeysHandler GET /api/v1/receive/keys：keyset 分页（cursor/limit 查询参数）。
// limit 缺省 50、上限 200 超出钳制——与 Task 6 allowlist 同一口径，钳制在
// keys.List 内单一出处；游标损坏（ErrMalformedCursor，errors.Is 可判）→ 400。
func listKeysHandler(svc *keys.Service) http.HandlerFunc {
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
		records, cursor, err := svc.List(r.Context(), deviceID, r.URL.Query().Get("cursor"), limit)
		if err != nil {
			// 损坏游标是客户端可控输入 → 400 VALIDATION_FAILED（不落 500）
			if errors.Is(err, keys.ErrMalformedCursor) {
				writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "malformed cursor", nil)
				return
			}
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		// state 以读取时刻现算；时间出口 .UTC().Format——pgx 从 timestamptz 扫出的
		// time 落 time.Local，不归一在非 UTC 主机会输出 +08:00 违约契约 §2.4
		now := time.Now().UTC()
		items := make([]keyListItem, 0, len(records))
		for _, rec := range records {
			items = append(items, keyListItem{
				KeyID:       rec.ID,
				Type:        rec.Type,
				Prefix:      rec.Prefix,
				CreatedAt:   rec.CreatedAt.UTC().Format(time.RFC3339),
				ExpiresAt:   rec.ExpiresAt.UTC().Format(time.RFC3339),
				State:       keys.State(rec, now),
				RotatedFrom: rec.RotatedFrom,
			})
		}
		writeJSON(w, http.StatusOK, keyListResponse{Keys: items, Cursor: cursor})
	}
}

type keyRotateRequest struct {
	Immediate bool `json:"immediate"` // 缺省 false（宽限轮换）
}

type keyOldKeyResponse struct {
	KeyID string `json:"key_id"`
	State string `json:"state"`
}

type keyRotateResponse struct {
	Key    keyCreateResponse `json:"key"`
	OldKey keyOldKeyResponse `json:"old_key"`
}

// rotateKeysHandler POST /api/v1/receive/keys/{id}/rotate：旧钥不存在/非本设备/
// 已 used/revoked/expired 同归 403 KEY_INVALID（端点表错误列逐字）。
func rotateKeysHandler(svc *keys.Service) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		keyID := chi.URLParam(r, "id")
		var req keyRotateRequest
		if !decodeJSON(w, r, &req) {
			return
		}
		plaintext, newID, err := svc.Rotate(r.Context(), deviceID, keyID, req.Immediate, time.Now().UTC(), keysActorMeta(r))
		if err != nil {
			if errors.Is(err, keys.ErrNotFound) || errors.Is(err, keys.ErrUsed) ||
				errors.Is(err, keys.ErrRevoked) || errors.Is(err, keys.ErrExpired) {
				writeError(w, r, http.StatusForbidden, "KEY_INVALID", "key invalid or not rotatable", nil)
				return
			}
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		// 新行 type/expires_at 回读补齐响应（Rotate 签名 plan 逐字不返回二者；
		// 行刚由本请求事务提交，读不到属 500）——避免在 handler 复刻轮换的 ttl 规则
		var row keyCreateResponse
		var expiresAt time.Time
		err = svc.DB.QueryRow(r.Context(),
			`SELECT key_id, type, prefix, expires_at FROM receive_keys WHERE key_id = $1 AND device_id = $2`,
			newID, deviceID).Scan(&row.KeyID, &row.Type, &row.Prefix, &expiresAt)
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		row.Plaintext = plaintext
		row.ExpiresAt = expiresAt.UTC().Format(time.RFC3339)

		// old_key.state = 轮换后派生态（grace/revoked）——经 VerifyPlaintext 旧明文
		// 定态即同口径；此处直接按 Rotate 落库结果派生，免再跑一轮 Argon2
		oldState := keys.StateGrace
		if req.Immediate {
			oldState = keys.StateRevoked
		}
		writeJSON(w, http.StatusOK, keyRotateResponse{
			Key:    row,
			OldKey: keyOldKeyResponse{KeyID: keyID, State: oldState},
		})
	}
}

// deleteKeysHandler DELETE /api/v1/receive/keys/{id}：撤销 → 200 {}（端点表逐字）。
// 不存在/非本设备/已撤销 → 403 KEY_INVALID。
func deleteKeysHandler(svc *keys.Service) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		err := svc.Revoke(r.Context(), deviceID, chi.URLParam(r, "id"), time.Now().UTC(), keysActorMeta(r))
		if errors.Is(err, keys.ErrNotFound) || errors.Is(err, keys.ErrRevoked) {
			writeError(w, r, http.StatusForbidden, "KEY_INVALID", "key invalid or already revoked", nil)
			return
		}
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		writeJSON(w, http.StatusOK, struct{}{})
	}
}
