package httpapi

// 会话端点（契约端点表 /api/v1/sessions 三行 + plan Task 6 步骤①逐字）：
// GET /{id}（当事方可见）、POST /{id}/accept（receiver 专属）、POST /{id}/reject
//（receiver 专属）。错误码字面值严格取契约（R-CONTRACT-1）：SESSION_NOT_FOUND/404、
// SESSION_STATE_CONFLICT/409、KEY_ALREADY_USED/409、VALIDATION_FAILED/400、
// KEY_INVALID/403、DEVICE_AUTH_FAILED/401、INTERNAL_ERROR/500——本文件无私造码。
// 鉴权由路由装配处 auth.Middleware 承载。A8⑤：CONFIRM_TIMEOUT 无 HTTP 出口——
// 确认超时只经 WS pair.timeout 表达（sweeper.go）。

import (
	"errors"
	"log/slog"
	"net/http"
	"time"

	"github.com/go-chi/chi/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/files"
	"github.com/Haijie-Lee/AeroFold/server/internal/keys"
	"github.com/Haijie-Lee/AeroFold/server/internal/presence"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
)

// 出站事件名（SRS §6.6 逐字，R-CONTRACT-2；pair.request/transfer.incoming 在 pair.go）。
const (
	eventPairAccepted   = "pair.accepted"
	eventPairRejected   = "pair.rejected"
	eventPairTimeout    = "pair.timeout"
	eventTransferPaused = "transfer.paused"
	pausedReasonOffline = "peer_offline" // 契约 §4.2 transfer.paused reason 枚举逐字
)

// sessionDeps 会话端点聚合注入（plan §6 逐字；挂载前置 = Pool+Signer+Sessions+Keys+
// Hub+Presence 齐备，§9 挂载表。Limiter 依 plan 逐字保留——契约端点表 sessions 三行
// 无 RATE_LIMITED 行，本期不消费）。
type sessionDeps struct {
	Pool     *store.Pool
	Sessions *session.Service
	Keys     *keys.Service
	Presence *presence.Service
	Hub      *ws.Hub
	Limiter  *ratelimit.Limiter
	// Files 文件元数据服务（U-M1-04 R-C2 装配；plan §6 未列本字段——POST files
	// handler 的注入面按 pairDeps.Files 同构补齐）。nil 容忍：缺席时仅不挂
	// POST files 路由（router.go），组内既有三路由不受影响。
	Files *files.Service
}

// ---- 出站 WS 载荷（§4 出站事件逐字表键名） ----

// pairAcceptedEvent pair.accepted 载荷：candidates 恒存在为空数组（A8④：键名取契约
// §4.2 的 candidates；由 U-M1-04 填充），空切片（非 nil）保证序列化为 []。
type pairAcceptedEvent struct {
	SessionID  string   `json:"session_id"`
	Candidates []string `json:"candidates"`
}

// pairRejectedEvent pair.rejected 载荷（SRS :2114）。
type pairRejectedEvent struct {
	SessionID string `json:"session_id"`
	Reason    string `json:"reason"`
}

// pairTimeoutEvent pair.timeout 载荷（SRS :2115「确认超时」）。
type pairTimeoutEvent struct {
	SessionID string `json:"session_id"`
}

// transferPausedEvent transfer.paused 载荷（契约 §4.2 :207 逐字，本单元只产 peer_offline）。
type transferPausedEvent struct {
	SessionID string `json:"session_id"`
	Reason    string `json:"reason"`
}

// ---- 响应体（端点表 A5 形状逐字 10 字段） ----

// sessionResponse GET /sessions/{id} 响应（A5）。可空指针 → JSON null；时间出口
// UTC RFC3339（§2.4 出口纪律，pgx 回程落 time.Local 必须 .UTC() 归一——me.go 同注释）。
type sessionResponse struct {
	SessionID        string  `json:"session_id"`
	State            string  `json:"state"`
	KeyType          string  `json:"key_type"`
	TotalBytes       int64   `json:"total_bytes"`
	TransferredBytes int64   `json:"transferred_bytes"`
	PauseReason      *string `json:"pause_reason"`
	RejectReason     *string `json:"reject_reason"`
	CreatedAt        string  `json:"created_at"`
	AcceptedAt       *string `json:"accepted_at"`
	EndedAt          *string `json:"ended_at"`
}

// rejectSessionRequest POST /{id}/reject 请求体（契约 §3.6 :130：reason 非空、≤256 字符）。
type rejectSessionRequest struct {
	Reason string `json:"reason"`
}

// maxRejectReason reason 长度上限（契约 §3.6 :130 逐字 256）。
const maxRejectReason = 256

// filesUpsertRequest POST /{id}/files 请求体（plan §4 端点表 R-C2 行逐字键名；
// 条目形状复用 files.InputFile 的 json 标签——与 /pair files[] 同构，R-M2）。
type filesUpsertRequest struct {
	Files []files.InputFile `json:"files"`
}

// newSessionResponse Record → A5 投影（时间出口 UTC 归一集中此处，处理器零散格式化）。
func newSessionResponse(rec session.Record) sessionResponse {
	resp := sessionResponse{
		SessionID:        rec.ID,
		State:            rec.State,
		KeyType:          rec.KeyType,
		TotalBytes:       rec.TotalBytes,
		TransferredBytes: rec.TransferredBytes,
		PauseReason:      rec.PauseReason,
		RejectReason:     rec.RejectReason,
		CreatedAt:        rec.CreatedAt.UTC().Format(time.RFC3339),
	}
	if rec.AcceptedAt != nil {
		utc := rec.AcceptedAt.UTC().Format(time.RFC3339)
		resp.AcceptedAt = &utc
	}
	if rec.EndedAt != nil {
		utc := rec.EndedAt.UTC().Format(time.RFC3339)
		resp.EndedAt = &utc
	}
	return resp
}

// partyOr404 当事方校验共用出口：查无与非当事方同归 404（session.Get 的 SQL 谓词
// 已按 deviceID IN (sender, receiver) 过滤，不泄露存在性）；其余基础设施错误 → 500。
func partyOr404(w http.ResponseWriter, r *http.Request, d sessionDeps, sessionID, deviceID string) (session.Record, bool) {
	rec, err := d.Sessions.Get(r.Context(), sessionID, deviceID)
	if errors.Is(err, session.ErrNotFound) {
		writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "session not found", nil)
		return session.Record{}, false
	}
	if err != nil {
		writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
		return session.Record{}, false
	}
	return rec, true
}

// getSessionHandler GET /api/v1/sessions/{id}：sender 或 receiver 皆可见（端点表
// Bearer 列「须为 sender 或 receiver」），A5 形状响应。
func getSessionHandler(d sessionDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		rec, ok := partyOr404(w, r, d, chi.URLParam(r, "id"), deviceID)
		if !ok {
			return
		}
		writeJSON(w, http.StatusOK, newSessionResponse(rec))
	}
}

// acceptSessionHandler POST /api/v1/sessions/{id}/accept：receiver 专属（sender 调
// → 404 同口径不泄露）。temp 密钥先 ConsumeByKeyID 原子消耗后 Transition（brief ①
// 顺序逐字：消耗失败会话保持 pending——Review Focus 4 双花成对语义）；fixed 密钥
// 永不消耗（R-Q2）。成功推 pair.accepted{candidates:[]} 给发送端。
func acceptSessionHandler(d sessionDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		rec, ok := partyOr404(w, r, d, chi.URLParam(r, "id"), deviceID)
		if !ok {
			return
		}
		// receiver 专属校验放在当事方查询之后：非当事方与 sender 皆 404（不泄露
		// 存在性，端点表「SESSION_NOT_FOUND/404」单一拒绝口径）
		if rec.ReceiverDeviceID != deviceID {
			writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "session not found", nil)
			return
		}
		// 非 pending 先拒绝（409）：不得在无 SRS 边可走的状态上消耗密钥——消耗是
		// 不可逆副作用，必须排在状态守卫之后
		if rec.State != session.StatePending {
			writeError(w, r, http.StatusConflict, "SESSION_STATE_CONFLICT", "session is not pending", nil)
			return
		}
		// temp 先消耗（F3 条件 UPDATE 原子烧毁）；ErrUsed → 409 且会话保持 pending
		//（此时零状态迁移发生——brief ①「消耗失败时不得已迁移状态」的实现即此顺序）
		now := time.Now().UTC()
		if rec.KeyType == "temp" {
			err := d.Keys.ConsumeByKeyID(r.Context(), rec.KeyID, now, keysActorMeta(r))
			switch {
			case err == nil:
			case errors.Is(err, keys.ErrUsed):
				writeError(w, r, http.StatusConflict, "KEY_ALREADY_USED", "key already used", nil)
				return
			case errors.Is(err, keys.ErrNotFound), errors.Is(err, keys.ErrRevoked), errors.Is(err, keys.ErrExpired):
				// 密钥在 pair→accept 之间被删/吊销/过期：A8② KEY_INVALID 语义
				//「密钥错误/已吊销」复用，会话保持 pending（无 SRS 边可走）
				writeError(w, r, http.StatusForbidden, "KEY_INVALID", "key invalid", nil)
				return
			default:
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
		}
		// 消耗成功后迁移：并发冲突（另一请求已迁移/行消失）→ 409。Ruling（brief ①
		// 逐字）：temp 场景 ConsumeByKeyID 已生效不可回滚——接受端重试场景下发送端
		// 可重建会话、接收端不双花，该不对称由编排者裁定接受
		rec, err := d.Sessions.Transition(r.Context(), rec.ID, session.StatePending, session.StateAccepted, "", "", now)
		if errors.Is(err, session.ErrConflict) || errors.Is(err, session.ErrTransition) {
			writeError(w, r, http.StatusConflict, "SESSION_STATE_CONFLICT", "session is not pending", nil)
			return
		}
		if errors.Is(err, session.ErrNotFound) {
			writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "session not found", nil)
			return
		}
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		// 落库后推送（pair.go 同序）；发送端离线（0 投递）记 warn——hub 注释承诺
		if n := d.Hub.Send(rec.SenderDeviceID, eventPairAccepted, pairAcceptedEvent{
			SessionID:  rec.ID,
			Candidates: []string{},
		}); n == 0 {
			slog.Warn("session event delivered to 0 connections", "event", eventPairAccepted, "session_id", rec.ID)
		}
		writeJSON(w, http.StatusOK, struct{}{})
	}
}

// rejectSessionHandler POST /api/v1/sessions/{id}/reject：receiver 专属；reason 非空
// 且 ≤256（契约 §3.6 :130）否则 400；成功推 pair.rejected{session_id,reason} 给发送端。
func rejectSessionHandler(d sessionDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		var req rejectSessionRequest
		if !decodeJSON(w, r, &req) {
			return
		}
		if req.Reason == "" || len(req.Reason) > maxRejectReason {
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "reason is required and must be at most 256 characters", nil)
			return
		}
		rec, ok := partyOr404(w, r, d, chi.URLParam(r, "id"), deviceID)
		if !ok {
			return
		}
		if rec.ReceiverDeviceID != deviceID {
			writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "session not found", nil)
			return
		}
		rec, err := d.Sessions.Transition(r.Context(), rec.ID, session.StatePending, session.StateRejected, "", req.Reason, time.Now().UTC())
		if errors.Is(err, session.ErrConflict) || errors.Is(err, session.ErrTransition) {
			writeError(w, r, http.StatusConflict, "SESSION_STATE_CONFLICT", "session is not pending", nil)
			return
		}
		if errors.Is(err, session.ErrNotFound) {
			writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "session not found", nil)
			return
		}
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		if n := d.Hub.Send(rec.SenderDeviceID, eventPairRejected, pairRejectedEvent{
			SessionID: rec.ID,
			Reason:    req.Reason,
		}); n == 0 {
			slog.Warn("session event delivered to 0 connections", "event", eventPairRejected, "session_id", rec.ID)
		}
		writeJSON(w, http.StatusOK, struct{}{})
	}
}

// filesUpsertHandler POST /api/v1/sessions/{id}/files（plan R-C2 认领；§7 时序 4
// 逐字：decode → party → 状态门槛 → 批量与字段校验 → UpsertMetadata → 200 {}）。
// 元数据声明端点：直连路径下仅登记元数据、数据不经此接口（SRS §6.5 端点表
// POST /sessions/{id}/files 行锚点词「声明文件元数据」），故无 WS 推送；
// 状态门槛 = accepted/connecting/transferring（plan §4 表「元数据声明」行逐字），
// 其余（含 pending 与终态）→ 409。
func filesUpsertHandler(d sessionDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		var req filesUpsertRequest
		if !decodeJSON(w, r, &req) {
			return
		}
		rec, ok := partyOr404(w, r, d, chi.URLParam(r, "id"), deviceID)
		if !ok {
			return
		}
		// 状态门槛先于字段校验（brief 步骤⑤顺序逐字）；与 accept 同判：门槛外
		// 不做任何写副作用
		switch rec.State {
		case session.StateAccepted, session.StateConnecting, session.StateTransferring:
		default:
			writeError(w, r, http.StatusConflict, "SESSION_STATE_CONFLICT", "session state does not allow file metadata declaration", nil)
			return
		}
		if !validateUpsertFiles(req.Files) {
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "files validation failed",
				map[string]any{"fields": []string{"files"}})
			return
		}
		if err := d.Files.UpsertMetadata(r.Context(), rec.ID, req.Files); err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		writeJSON(w, http.StatusOK, struct{}{})
	}
}

// validateUpsertFiles POST files 请求体校验：1 ≤ len ≤ MaxBatchFiles(9)、rel_path
// 非空且 ≤1024 字符、size > 0——口径与 pair.go validatePairFiles 逐字对齐
// （同一 R-M2 形状；上限复用 MaxBatchFiles 常量，plan §4「MaxBatchFiles 复用」）。
func validateUpsertFiles(fs []files.InputFile) bool {
	if len(fs) < 1 || len(fs) > MaxBatchFiles {
		return false
	}
	for _, f := range fs {
		if f.RelPath == "" || len(f.RelPath) > 1024 || f.Size <= 0 {
			return false
		}
	}
	return true
}
