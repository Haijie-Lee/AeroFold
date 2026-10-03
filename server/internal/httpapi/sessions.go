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
	"strconv"
	"time"

	"github.com/go-chi/chi/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/candidates"
	"github.com/Haijie-Lee/AeroFold/server/internal/files"
	"github.com/Haijie-Lee/AeroFold/server/internal/keys"
	"github.com/Haijie-Lee/AeroFold/server/internal/obs"
	"github.com/Haijie-Lee/AeroFold/server/internal/presence"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayoffer"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayquota"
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
	// Candidates 候选进程内存储（U-M1-04 Task 3 装配；candidates POST/GET 双路由
	// 消费，path/resume-state 不消费）。nil 容忍沿 Files 判例：缺席时仅不挂
	// candidates 双路由（router.go），组内既有路由不受影响。
	Candidates *candidates.Store
	// RelayOffer 中继票 minter（U-M2-03 T2 装配；GET relay-offer 路由挂载前置 +
	// accept 的 connect.session_offer 双推消费）。nil 容忍沿 Files 判例：缺席时
	// 仅不挂 relay-offer 路由、accept 推送静默跳过——信令增强面缺席不动主面；
	// 非 nil 但 key 未配（Configured=false）→ 路由照挂（503）、推送跳过+计数
	//（plan §3.7 降级语义，relayoffer_handler.go warnTicketKeyOnce）。
	RelayOffer *relayoffer.Service
	// RelayQuota 单设备中继配额账本（U-M2-06 T1 装配；POST/GET relay-usage 双路由
	// 消费）。nil 容忍沿 Files 判例：缺席时仅不挂 relay-usage 双路由（router.go），
	// 组内既有路由不受影响；生产 main.go 恒装配（env=0 也装配——R2-B5，off 语义=
	// Remaining 内 unlimited，记账不受 off 影响）。
	RelayQuota *relayquota.Service
}

// ---- 出站 WS 载荷（§4 出站事件逐字表键名） ----

// eventResumeState resume.state 出站事件名（SRS §6.6 :2136 逐字，R-CONTRACT-2；
// v1 误判「§6.6 漏列」已撤销——R-C1）。
const eventResumeState = "resume.state"

// MaxResumeBitmapRanges resume-state bitmap_ranges 长度防炸上界（plan §5 常量表
// 唯一出处；REVISION v1.3 A3——SRS 静默，B4 校验落点）。
const MaxResumeBitmapRanges = 4096

// maxMeasuredMbps path 上报吞吐上界（U-C-01 T4/KI-015 关闭）：NUMERIC(8,2) 列上限
// 999999.99 的 1/10 安全边——≥10^6 原样入库即 500（安全失败无脏写，KI-015 原文），
// 上界拦在 decode 后入库前转 400；100000 远超真实链路量级，正常上报不误伤。
const maxMeasuredMbps = 100000.0

// pathTypes / pathReasons POST path 枚举闭集：path_type 五值 = :1901 列注释 +
// 0002 迁移列注释逐字（A5：SRS :2025 旧词 udp_punch 与 :1901 ipv4_punch 内部
// 不一致，按已建迁移取 ipv4_punch）；selected_reason 五值 = §4 端点表逐字。
var (
	pathTypes = map[string]bool{
		"lan": true, "ipv4_punch": true, "tcp_punch": true, "ipv6": true, "relay": true,
	}
	pathReasons = map[string]bool{
		"fastest": true, "relay_faster_than_direct": true, "strict_direct": true,
		"health_prior": true, "only_available": true,
	}
)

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
		// connect.session_offer 双推（U-M2-03 T2；C.12 时机「插入点 = pair.accepted
		// 发出后」逐字）。RelayOffer 缺席/key 未配在此内部跳过，不影响 accept 200 主面；
		// r.Context() 透传 = rate_hint 的 EvaluatePair 与 GET 面同源（U-M2-08 T7）
		pushSessionOffers(r.Context(), d, rec)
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

// completeSessionRequest POST /{id}/completion 请求体（UR-05 D4）。指针形态承载
// 「缺字段」态：decodeJSON 裸 Decode 无 DisallowUnknownFields，缺字段静默零值——
// nil 才能把「缺字段」与「0」分开（缺 → 400，0 合法）。
type completeSessionRequest struct {
	TransferredBytes *int64 `json:"transferred_bytes"`
}

// completeSessionHandler POST /api/v1/sessions/{id}/completion（UR-05）：当事方皆可
// 上报（D1 双 party），活态直迁 completed + transferred_bytes/ended_at 落账；已
// completed 幂等返回现记录（零事件），其余态 409（service Complete 三分语义）。
// 响应 = newSessionResponse 10 字段（getSessionHandler 判例——非 accept 空对象面）。
func completeSessionHandler(d sessionDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		rec, ok := partyOr404(w, r, d, chi.URLParam(r, "id"), deviceID)
		if !ok {
			return
		}
		var req completeSessionRequest
		if !decodeJSON(w, r, &req) {
			return
		}
		// 缺字段（nil）/负数 → 400 单一口径；非整数如 1.5 由解码错误天然 400（D4）
		if req.TransferredBytes == nil || *req.TransferredBytes < 0 {
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "transferred_bytes must be a non-negative integer", nil)
			return
		}
		rec, err := d.Sessions.Complete(r.Context(), rec.ID, *req.TransferredBytes, time.Now().UTC())
		if errors.Is(err, session.ErrConflict) {
			writeError(w, r, http.StatusConflict, "SESSION_STATE_CONFLICT", "session state does not accept completion report", nil)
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
		writeJSON(w, http.StatusOK, newSessionResponse(rec))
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

// ---- path / resume-state（U-M1-04 Task 3 ③） ----

// pathReportRequest POST path 请求体（§4 端点表逐字键名）。MeasuredMbps 以 float64
// 承接 JSON 数值——pgx numeric 编码面不收裸 string，经 FormatFloat 归一十进制串
// 传 ReportPath（session 包内 ParseFloat 还原，往返无损）；SelectedReason 指针承
// 「可空、NULL 不覆盖」三态。
type pathReportRequest struct {
	PathType       string   `json:"path_type"`
	MeasuredMbps   *float64 `json:"measured_mbps"`
	SelectedReason *string  `json:"selected_reason"`
}

// pathStateResponse POST path 响应（§4 端点表逐字：恰 {"state"} 一键）。
type pathStateResponse struct {
	State string `json:"state"`
}

// resumeStateRequest POST resume-state 请求体（SRS :2136 四键逐字）。bitmap_ranges
// 为 [idx,crc32c] 二元组数组；file_id 经 ByIDForParty 归属校验（M1 纯转发语义由
// PC-01 M2 收紧取代：空串 400 + 查表 404，见 resumeStateHandler）。
type resumeStateRequest struct {
	FileID           string      `json:"file_id"`
	ContiguousOffset int64       `json:"contiguous_offset"`
	BitmapRanges     [][2]uint64 `json:"bitmap_ranges"`
	VerifiedOK       bool        `json:"verified_ok"`
}

// resumeStateEvent resume.state 载荷（:2136 四键逐字 + 服务端转发补 session_id
// ——REVISION v1.3 A1 修正式）。
type resumeStateEvent struct {
	SessionID        string      `json:"session_id"`
	FileID           string      `json:"file_id"`
	ContiguousOffset int64       `json:"contiguous_offset"`
	BitmapRanges     [][2]uint64 `json:"bitmap_ranges"`
	VerifiedOK       bool        `json:"verified_ok"`
}

// pathHandler POST /api/v1/sessions/{id}/path（§7 时序 2）：IP Check 前置 → decode
// → party → 字段校验 → ReportPath（Q5 分支在 session 包事务内，R-I2）→ 口径②
// 计数（Q7/R-B3：本次 ipv6 且旧值非 ipv6）→ Record → 200 {"state"}。双当事方均
// 可上报（Q4 后写覆盖——成本归因以最终值为准）。
func pathHandler(d sessionDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		now := time.Now().UTC()
		// IP 维 Check 前置（R-I7；429 拒绝即失败出口 → Record(IP,false)）
		if d.Limiter != nil {
			allowed, retryAfter, err := d.Limiter.Check(r.Context(), ratelimit.KindIP, clientIP(r), now)
			if err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
			if !allowed {
				d.recordIPFailure(r, now)
				writeRateLimited(w, r, retryAfter)
				return
			}
		}
		var req pathReportRequest
		if !decodeJSON(w, r, &req) {
			d.recordIPFailure(r, now)
			return
		}
		rec, ok := partyOr404(w, r, d, chi.URLParam(r, "id"), deviceID)
		if !ok {
			return // 404 不计数（candidates 同口径）
		}
		// 字段级校验按冒犯字段报 details.fields（修 M1，审查门 2026-09-22）：
		// path_type 必填五值；selected_reason 携带时须 ∈ 5 值；measured_mbps 携带时
		// 须 ∈ [0, maxMeasuredMbps]（负值防脏列；上界防 NUMERIC(8,2) 撞列 500——
		// KI-015 关闭，U-C-01 T4）
		badField := ""
		switch {
		case !pathTypes[req.PathType]:
			badField = "path_type"
		case req.SelectedReason != nil && !pathReasons[*req.SelectedReason]:
			badField = "selected_reason"
		case req.MeasuredMbps != nil && (*req.MeasuredMbps < 0 || *req.MeasuredMbps > maxMeasuredMbps):
			badField = "measured_mbps"
		}
		if badField != "" {
			d.recordIPFailure(r, now)
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "path validation failed",
				map[string]any{"fields": []string{badField}})
			return
		}
		var mbps *string
		if req.MeasuredMbps != nil {
			// 最短十进制串（-1 精度）往返 ParseFloat 无损；NUMERIC(8,2) 舍入由列约束承担
			s := strconv.FormatFloat(*req.MeasuredMbps, 'f', -1, 64)
			mbps = &s
		}
		next, prev, err := d.Sessions.ReportPath(r.Context(), rec.ID, req.PathType, mbps, req.SelectedReason, now)
		if errors.Is(err, session.ErrConflict) {
			d.recordIPFailure(r, now)
			writeError(w, r, http.StatusConflict, "SESSION_STATE_CONFLICT", "session state does not accept path report", nil)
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
		// 口径②「入站实际可达」（Q7/R-B3）：本次 path_type=ipv6 且旧值非 ipv6 才
		// 计数——近似会话级去重（病态翻转多计已登记 plan §10，落库事实可 SQL 裁决）
		if req.PathType == "ipv6" && prev != "ipv6" {
			obs.CountIPv6Established()
		}
		if !d.recordIPSuccess(w, r, now) {
			return
		}
		writeJSON(w, http.StatusOK, pathStateResponse{State: next.State})
	}
}

// resumeStateHandler POST /api/v1/sessions/{id}/resume-state（FR-4.6e 触发点，
// §7 时序 3）：IP Check 前置 → decode → file_id 空串 400（PC-01）→ receiver 专属
// （sender/非当事方同 404 不泄露，B6/R-B6）→ receiver 维 Check（R-M5：对齐
// pairHandler KindReceiver 口径）→ file_id 归属查表（PC-01 M2 收紧：不存在/跨会话
// 合流 404 不泄露存在性）→ bitmap_ranges 上限（B4）→ 状态门槛 → 仅 paused 迁移 →
// 转发 sender → Record（receiver + IP 双维）→ 200 {}。connecting/transferring 仅
// 转发不迁移（Q5 逐字）。
func resumeStateHandler(d sessionDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		now := time.Now().UTC()
		if d.Limiter != nil {
			allowed, retryAfter, err := d.Limiter.Check(r.Context(), ratelimit.KindIP, clientIP(r), now)
			if err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
			if !allowed {
				d.recordIPFailure(r, now)
				writeRateLimited(w, r, retryAfter)
				return
			}
		}
		var req resumeStateRequest
		if !decodeJSON(w, r, &req) {
			d.recordIPFailure(r, now)
			return
		}
		// file_id 空串前置校验（PC-01 M2 收紧，契约矩阵锚点：decodeJSON 后、查表前
		// ——400 类校验先于任何查表与副作用，R-I3 同源排序）
		if req.FileID == "" {
			d.recordReceiverFailure(r, deviceID, now)
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "file_id validation failed",
				map[string]any{"fields": []string{"file_id"}})
			return
		}
		rec, ok := partyOr404(w, r, d, chi.URLParam(r, "id"), deviceID)
		if !ok {
			return // 404 不计数（candidates 同口径）
		}
		// receiver 专属：角色不符的同当事方亦 404——先当事方后角色（accept 判例）
		if rec.ReceiverDeviceID != deviceID {
			writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "session not found", nil)
			return
		}
		// receiver 维 Check：归属已确定，拒绝出口双维留痕（pair 第 3) 步在归属未定
		// 时只计 IP 维，此处归属已定故用 recordReceiverFailure——R-M5 口径的落地差异）
		if d.Limiter != nil {
			allowed, retryAfter, err := d.Limiter.Check(r.Context(), ratelimit.KindReceiver, deviceID, now)
			if err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
			if !allowed {
				d.recordReceiverFailure(r, deviceID, now)
				writeRateLimited(w, r, retryAfter)
				return
			}
		}
		// file_id 归属校验（PC-01 M2 收紧，契约矩阵逐字）：ByIDForParty 只见 deviceID
		// 为当事方的行——查无（不存在/非当事方）与命中但属他会同流 404，不泄露
		// file_id 存在性（T1 负例①②响应体同构）。nil 容忍沿 Files 判例：装配缺席时
		// 不做查表（测试装配面，生产 main.go 恒装配）。
		if d.Files != nil {
			row, err := d.Files.ByIDForParty(r.Context(), req.FileID, deviceID)
			if errors.Is(err, files.ErrNotFound) || (err == nil && row.SessionID != rec.ID) {
				d.recordReceiverFailure(r, deviceID, now)
				writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "session or file not found", nil)
				return
			}
			if err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
		}
		// bitmap_ranges 上限（B4）：先于状态门槛——400 类校验全部先于迁移副作用
		//（R-I3 同源排序纪律）
		if len(req.BitmapRanges) > MaxResumeBitmapRanges {
			d.recordReceiverFailure(r, deviceID, now)
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "bitmap_ranges validation failed",
				map[string]any{"fields": []string{"bitmap_ranges"}})
			return
		}
		// 状态门槛（Q5）：paused/transferring/connecting 可报，其余 409
		switch rec.State {
		case session.StatePaused, session.StateTransferring, session.StateConnecting:
		default:
			d.recordReceiverFailure(r, deviceID, now)
			writeError(w, r, http.StatusConflict, "SESSION_STATE_CONFLICT", "session state does not accept resume report", nil)
			return
		}
		// 仅 paused 迁移（conflict 409；恢复顺带清 pause_reason——Transition 同语义）
		if rec.State == session.StatePaused {
			if _, err := d.Sessions.Transition(r.Context(), rec.ID, session.StatePaused, session.StateTransferring, "", "", now); err != nil {
				if errors.Is(err, session.ErrConflict) || errors.Is(err, session.ErrTransition) {
					d.recordReceiverFailure(r, deviceID, now)
					writeError(w, r, http.StatusConflict, "SESSION_STATE_CONFLICT", "session is not paused", nil)
					return
				}
				if errors.Is(err, session.ErrNotFound) {
					writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "session not found", nil)
					return
				}
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
		}
		// 落库后转发发送端（accept 推送同序）；0 投递记 warn（hub 注释承诺）
		if n := d.Hub.Send(rec.SenderDeviceID, eventResumeState, resumeStateEvent{
			SessionID:        rec.ID,
			FileID:           req.FileID,
			ContiguousOffset: req.ContiguousOffset,
			BitmapRanges:     req.BitmapRanges,
			VerifiedOK:       req.VerifiedOK,
		}); n == 0 {
			slog.Warn("session event delivered to 0 connections", "event", eventResumeState, "session_id", rec.ID)
		}
		// 成功 Record：receiver 维 + IP 维（计数通道故障不静默放行）
		if d.Limiter != nil {
			if err := d.Limiter.Record(r.Context(), ratelimit.KindReceiver, deviceID, true, now); err != nil {
				slog.Error("session limiter record failed", "kind", ratelimit.KindReceiver, "err", err)
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
			if !d.recordIPSuccess(w, r, now) {
				return
			}
		}
		writeJSON(w, http.StatusOK, struct{}{})
	}
}

// ---- 限流留痕助手（sessionDeps 版，pair.go pairDeps 同名同口径） ----

// recordIPSuccess sessions 组 POST 端点的 IP 维成功留痕（pair recordSuccess 单维
// 版）：Record 先于成功响应，计数通道故障不静默放行（→500）。
func (d sessionDeps) recordIPSuccess(w http.ResponseWriter, r *http.Request, now time.Time) bool {
	if d.Limiter == nil {
		return true
	}
	if err := d.Limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), true, now); err != nil {
		slog.Error("session limiter record failed", "kind", ratelimit.KindIP, "err", err)
		writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
		return false
	}
	return true
}

// recordIPFailure IP 维失败留痕（decode 400 / Check 拒绝 / 业务 400·409 出口共用）；
// 留痕失败降级为日志：拒绝判定已成立，不因计数通道故障改写业务响应（pair 同口径）。
func (d sessionDeps) recordIPFailure(r *http.Request, now time.Time) {
	if d.Limiter == nil {
		return
	}
	if err := d.Limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), false, now); err != nil {
		slog.Error("session limiter record failed", "kind", ratelimit.KindIP, "err", err)
	}
}

// recordReceiverFailure 归属已确定的失败出口：IP + receiver 双维落（pair
// recordReceiverFailure 同构；bitmap 400 / 状态 409 / Check 拒绝共用）。
func (d sessionDeps) recordReceiverFailure(r *http.Request, receiverID string, now time.Time) {
	d.recordIPFailure(r, now)
	if d.Limiter == nil {
		return
	}
	if err := d.Limiter.Record(r.Context(), ratelimit.KindReceiver, receiverID, false, now); err != nil {
		slog.Error("session limiter record failed", "kind", ratelimit.KindReceiver, "err", err)
	}
}
