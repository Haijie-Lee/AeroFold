package httpapi

// 历史会话端点（UR-01，契约 §3.8 GET /history 首个实现 + plan §4 响应 schema）。
// 错误码字面值严格取契约（allowlist 同纪律）：VALIDATION_FAILED/400、
// DEVICE_AUTH_FAILED/401——本文件无私造码。鉴权由路由装配处 auth.Middleware 承载。

import (
	"errors"
	"net/http"
	"strconv"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/history"
)

// historyDeps 历史端点装配件（后续扩展在此追加注入项）。
type historyDeps struct {
	History *history.Service
}

// historyItem 响应行（plan §4 契约矩阵 11 字段逐字）：可空三件用 *string——NULL →
// JSON null 且键恒在（sessions view / allowlist LastDeliveredAt 同惯例）；时间出口
// UTC 归一见 handler。
type historyItem struct {
	SessionID        string  `json:"session_id"`
	Role             string  `json:"role"`
	PeerDeviceID     string  `json:"peer_device_id"`
	KeyType          string  `json:"key_type"`
	State            string  `json:"state"`
	PathType         *string `json:"path_type"`
	TotalBytes       int64   `json:"total_bytes"`
	TransferredBytes int64   `json:"transferred_bytes"`
	CreatedAt        string  `json:"created_at"`
	AcceptedAt       *string `json:"accepted_at"`
	EndedAt          *string `json:"ended_at"`
}

// historyListResponse 信封：items/next_cursor 为本端点新契约字段名（allowlist 判例
// entries/cursor 有意不同勿抄——彩排 F3）；next_cursor 用 *string，无更多页 → null。
type historyListResponse struct {
	Items      []historyItem `json:"items"`
	NextCursor *string       `json:"next_cursor"`
}

// listHistoryHandler GET /api/v1/history：keyset 分页（cursor/limit 查询参数），
// limit 解析与 400 面对齐 allowlist（非整数 → 400 VALIDATION_FAILED）；钳制在
// history.List 单一出处（allowlist 口径：handler 不重复钳制）；游标损坏
// （ErrMalformedCursor，errors.Is 可判）→ 400 VALIDATION_FAILED "malformed cursor"。
func listHistoryHandler(deps historyDeps) http.HandlerFunc {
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
		rows, next, err := deps.History.List(r.Context(), deviceID, r.URL.Query().Get("cursor"), limit)
		if err != nil {
			// 损坏游标是客户端可控输入 → 400 VALIDATION_FAILED（不落 500，allowlist 同判例）
			if errors.Is(err, history.ErrMalformedCursor) {
				writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "malformed cursor", nil)
				return
			}
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		items := make([]historyItem, 0, len(rows))
		for _, row := range rows {
			item := historyItem{
				SessionID:        row.SessionID,
				Role:             row.Role,
				PeerDeviceID:     row.PeerDeviceID,
				KeyType:          row.KeyType,
				State:            row.State,
				PathType:         row.PathType,
				TotalBytes:       row.TotalBytes,
				TransferredBytes: row.TransferredBytes,
				// UTC() 归一不可省：pgx 从 timestamptz 扫出的 time 落 time.Local，
				// 非 UTC 主机输出 +08:00 违约契约 §2.4（me/sessions 同注）
				CreatedAt: row.CreatedAt.UTC().Format(time.RFC3339),
			}
			if row.AcceptedAt != nil {
				utc := row.AcceptedAt.UTC().Format(time.RFC3339)
				item.AcceptedAt = &utc
			}
			if row.EndedAt != nil {
				utc := row.EndedAt.UTC().Format(time.RFC3339)
				item.EndedAt = &utc
			}
			items = append(items, item)
		}
		// 空串 = 无更多页 → nil → JSON null（plan §4 next_cursor 定案，非空串形态）
		var nextCursor *string
		if next != "" {
			nextCursor = &next
		}
		writeJSON(w, http.StatusOK, historyListResponse{Items: items, NextCursor: nextCursor})
	}
}
