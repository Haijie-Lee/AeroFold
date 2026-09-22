package httpapi

// 配对预检与配对端点（契约端点表 /api/v1/pair/prepare 与 /api/v1/pair 两行 + plan
// Task 5 共用校验序 1)-8) 逐字）。
// 错误码字面值严格取契约（R-CONTRACT-1）：KEY_INVALID/KEY_EXPIRED/403、
// KEY_ALREADY_USED/RECEIVER_OFFLINE/409、VALIDATION_FAILED/400、RATE_LIMITED/429、
// INTERNAL_ERROR/500——本文件无私造码。鉴权由路由装配处 auth.Middleware 承载。
// AC-04（F2）：/pair 的在线校验发生在会话创建之前；离线 → 409 且 sessions 零新行。
// F3：/pair 对密钥只做定态校验（ResolveByPlaintext 只读），temp 消耗在 accept（Task 6）。

import (
	"errors"
	"log/slog"
	"net/http"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/allowlist"
	"github.com/Haijie-Lee/AeroFold/server/internal/files"
	"github.com/Haijie-Lee/AeroFold/server/internal/keys"
	"github.com/Haijie-Lee/AeroFold/server/internal/presence"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
)

// MaxBatchFiles 单批文件数上限（FR-4.3 :246 + 附录 A :2495；plan §5 常量表唯一出处）。
const MaxBatchFiles = 9

// 出站事件名（SRS §6.6 逐字，R-CONTRACT-2）；其余 4 个事件常量随生产方在 Task 6 落位
// （hub.go EventDevicePresence 同一口径）。
const (
	eventPairRequest      = "pair.request"
	eventTransferIncoming = "transfer.incoming"
)

// pairDeps 配对端点聚合注入（plan §6 逐字；字段全 nil 容忍——挂载前置校验在
// router.go 按 §9 挂载表执行，Limiter 之外的缺项缺一不挂；Files 例外见其注释）。
type pairDeps struct {
	Pool      *store.Pool
	Keys      *keys.Service
	Allowlist *allowlist.Service
	Sessions  *session.Service
	Presence  *presence.Service
	Hub       *ws.Hub
	Limiter   *ratelimit.Limiter
	// Files 文件元数据服务（U-M1-04 R-I5 装配面）。唯一不做 nil 容忍的成员：
	// Q8 行为契约要求 /pair 必落 files 行，静默跳过属违约，故 router.go 将其
	// 列入 pair 组挂载前置（缺一不挂）。
	Files *files.Service
}

// ---- 请求体（§4 请求体矩阵逐字字段名） ----

type pairPrepareRequest struct {
	Key string `json:"key"`
}

// pairRequest /pair 请求体（SRS :2042-2055）；path_preference/strict_direct 等
// C5/C8 字段 U-M1-04 消费，本单元不解码（encoding/json 忽略未知字段）。
// DeviceID 语义见 R-PAIR-KEYSCOPE：仅审计留痕，不参与任何拒绝判定。
type pairRequest struct {
	Key      string     `json:"key"`
	DeviceID string     `json:"device_id"`
	Files    []pairFile `json:"files"`
}

type pairFile struct {
	RelPath string `json:"rel_path"`
	Size    int64  `json:"size"`
	Hash    string `json:"hash"`
}

// ---- 响应体（端点表两行逐字形状） ----

// pairPrepareResponse prepare 响应（SRS :2059-2068 逐字 6 字段）；last_seen_at
// 可空、RFC3339 UTC（§2.4 出口纪律）。
type pairPrepareResponse struct {
	Receiver    pairReceiverIdent `json:"receiver"`
	Online      bool              `json:"online"`
	LastSeenAt  *string           `json:"last_seen_at"`
	KeyType     string            `json:"key_type"`
	NeedConfirm bool              `json:"need_confirm"`
	Allowed     bool              `json:"allowed"`
}

type pairReceiverIdent struct {
	DeviceID string `json:"device_id"`
	Name     string `json:"name"`
	Platform string `json:"platform"`
}

// pairAcceptedResponse fixed+白名单+在线直通响应：恰 {"session_id"} 一键（逐字契约
// §3.5；负向断言「响应体不含 "state" 键」由集成测试以原始子串扫描钉死）。
type pairAcceptedResponse struct {
	SessionID string `json:"session_id"`
}

// pairPendingResponse pending 四字段逐字（SRS :2084-2091）；confirm_timeout_seconds
// 数值唯一出处 = session.ConfirmTimeout（R-CONTRACT-4）。
type pairPendingResponse struct {
	SessionID             string `json:"session_id"`
	State                 string `json:"state"`
	ExpiresAt             string `json:"expires_at"`
	ConfirmTimeoutSeconds int    `json:"confirm_timeout_seconds"`
}

// ---- 出站 WS 载荷（§4 出站事件逐字表 A4 键名） ----

// pairRequestEvent pair.request 载荷：sender 三元组 + ip + files 含 hash（SRS :2112
// 「发送方设备名、IP、文件清单、总大小」）。
type pairRequestEvent struct {
	SessionID  string       `json:"session_id"`
	Sender     wsSenderFull `json:"sender"`
	IP         string       `json:"ip"`
	Files      []wsFileFull `json:"files"`
	TotalBytes int64        `json:"total_bytes"`
}

// transferIncomingEvent transfer.incoming 载荷：sender 二元组、files 无 hash
// （SRS :2133「固定密钥免确认投递通知（仅提示，无需操作）」）。
type transferIncomingEvent struct {
	SessionID  string        `json:"session_id"`
	Sender     wsSenderBrief `json:"sender"`
	Files      []wsFileBrief `json:"files"`
	TotalBytes int64         `json:"total_bytes"`
}

type wsSenderFull struct {
	DeviceID string `json:"device_id"`
	Name     string `json:"name"`
	Platform string `json:"platform"`
}

type wsSenderBrief struct {
	DeviceID string `json:"device_id"`
	Name     string `json:"name"`
}

type wsFileFull struct {
	RelPath string `json:"rel_path"`
	Size    int64  `json:"size"`
	Hash    string `json:"hash"`
}

type wsFileBrief struct {
	RelPath string `json:"rel_path"`
	Size    int64  `json:"size"`
}

// pairTarget 共用校验序 1)-6) 的产物：命中密钥行、接收端归属与二元判定。
type pairTarget struct {
	keyID, deviceID, keyType string
	// recvName/recvPlatform 接收端展示信息（prepare 响应 receiver 三元组）。
	recvName, recvPlatform string
	// senderName/senderPlatform 发送端展示信息（WS 载荷 sender 三元组/二元组）。
	senderName, senderPlatform string
	// allowed = fixed 且白名单命中；needConfirm = temp 或 fixed 非白名单（FR-3.8）。
	allowed     bool
	needConfirm bool
}

// pairPrepareHandler POST /api/v1/pair/prepare：不下发凭证、不消耗密钥、不建会话；
// 成功解析出接收端后建 presence 订阅（R-PRESENCE-SUB 双点之一，FR-4.6b 上线提醒）。
func pairPrepareHandler(d pairDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		sender, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		var req pairPrepareRequest
		if !decodeJSON(w, r, &req) {
			// 400 失败出口（brief「失败路径计数」段：含 400 VALIDATION_FAILED）
			d.recordIPFailure(r, time.Now().UTC())
			return
		}
		now := time.Now().UTC()
		target, ok := d.resolvePairTarget(w, r, sender, req.Key, now)
		if !ok {
			return
		}
		// prepare 专属：online/last_seen_at 取 presence.Status（离线不拒绝——
		// FR-4.6b 发送端据此置灰，二次拦截留给 /pair）
		online, lastSeen, err := d.Presence.Status(r.Context(), target.deviceID)
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		// R-PRESENCE-SUB：watcher = Bearer 主体（与 /pair 双点）
		d.Hub.Subscribe(sender, target.deviceID)
		// 8) 成功路径 Record（成功响应前执行，计数通道故障不静默放行）
		if !d.recordSuccess(w, r, target.deviceID, now) {
			return
		}
		resp := pairPrepareResponse{
			Receiver: pairReceiverIdent{
				DeviceID: target.deviceID,
				Name:     target.recvName,
				Platform: target.recvPlatform,
			},
			Online:      online,
			KeyType:     target.keyType,
			NeedConfirm: target.needConfirm,
			Allowed:     target.allowed,
		}
		if lastSeen != nil {
			utc := lastSeen.UTC().Format(time.RFC3339)
			resp.LastSeenAt = &utc
		}
		writeJSON(w, http.StatusOK, resp)
	}
}

// pairHandler POST /api/v1/pair：校验序 1)-6)（共用）→ files 校验 → 在线二次校验
// （仅 /pair）→ 成功 Record → 建会话 → 订阅 → 落库后推送 → 响应。
func pairHandler(d pairDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		sender, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		var req pairRequest
		if !decodeJSON(w, r, &req) {
			d.recordIPFailure(r, time.Now().UTC())
			return
		}
		now := time.Now().UTC()
		target, ok := d.resolvePairTarget(w, r, sender, req.Key, now)
		if !ok {
			return
		}

		// pair 专属：files[] 校验（归属已确定 → 失败另加 receiver 维计数）
		totalBytes, ok := validatePairFiles(req.Files)
		if !ok {
			d.recordReceiverFailure(r, target.deviceID, now)
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "files validation failed",
				map[string]any{"fields": []string{"files"}})
			return
		}

		// 7) 在线校验（仅 /pair，FR-4.6c F2 + AC-04）：离线 → 409 + details.last_seen_at
		//（A8①：信封 details 优先于 SRS 顶层示例）且不建会话行
		online, lastSeen, err := d.Presence.Status(r.Context(), target.deviceID)
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		if !online {
			d.recordReceiverFailure(r, target.deviceID, now)
			writeError(w, r, http.StatusConflict, "RECEIVER_OFFLINE", "receiver is offline",
				map[string]any{"last_seen_at": formatLastSeen(lastSeen)})
			return
		}

		// 8) 成功路径 Record（receiver 维留痕 + IP 维）
		if !d.recordSuccess(w, r, target.deviceID, now) {
			return
		}

		// 建会话：fixed 白名单在线 → accepted 直通；否则 pending（temp 恒 pending，
		// fixed 非白名单降级 pending——FR-3.8）。keyID 恒非空（resolve 命中行）。
		state := session.StatePending
		if target.keyType == "fixed" && target.allowed {
			state = session.StateAccepted
		}
		rec, err := d.Sessions.Create(r.Context(), sender, target.deviceID, target.keyID, target.keyType, state, totalBytes, now)
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		// Q8（I6 裁定）：files 行落库是 /pair 的不可逆副作用，排在 Subscribe/Send
		// 推送之前——失败 → 500 且不推送（接收端未获通知由发送端 GET /sessions/{id}
		// 对账或重建会话兜底，plan 风险表行 1）；会话行已建不回滚（U-M1-03 accept
		// Consume 判例同序）。fixed 直通与 temp pending 两路径同 Behavior。
		if err := d.Files.CreateForSession(r.Context(), rec.ID, toInputFiles(req.Files), now); err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		// R-PRESENCE-SUB 双点之二；落库后推送（brief「落库后推送」顺序逐字）
		d.Hub.Subscribe(sender, target.deviceID)

		if state == session.StateAccepted {
			briefFiles := make([]wsFileBrief, len(req.Files))
			for i, f := range req.Files {
				briefFiles[i] = wsFileBrief{RelPath: f.RelPath, Size: f.Size}
			}
			if n := d.Hub.Send(target.deviceID, eventTransferIncoming, transferIncomingEvent{
				SessionID:  rec.ID,
				Sender:     wsSenderBrief{DeviceID: sender, Name: target.senderName},
				Files:      briefFiles,
				TotalBytes: totalBytes,
			}); n == 0 {
				// 0 投递记 warn（hub 注释承诺 + 风险登记「单实例假设」观测点）
				slog.Warn("pair event delivered to 0 connections", "event", eventTransferIncoming)
			}
			writeJSON(w, http.StatusOK, pairAcceptedResponse{SessionID: rec.ID})
			return
		}

		fullFiles := make([]wsFileFull, len(req.Files))
		for i, f := range req.Files {
			fullFiles[i] = wsFileFull(f)
		}
		if n := d.Hub.Send(target.deviceID, eventPairRequest, pairRequestEvent{
			SessionID: rec.ID,
			Sender: wsSenderFull{
				DeviceID: sender, Name: target.senderName, Platform: target.senderPlatform,
			},
			IP:         clientIP(r),
			Files:      fullFiles,
			TotalBytes: totalBytes,
		}); n == 0 {
			slog.Warn("pair event delivered to 0 connections", "event", eventPairRequest)
		}
		writeJSON(w, http.StatusOK, pairPendingResponse{
			SessionID:             rec.ID,
			State:                 session.StatePending,
			ExpiresAt:             now.Add(session.ConfirmTimeout).UTC().Format(time.RFC3339),
			ConfirmTimeoutSeconds: int(session.ConfirmTimeout / time.Second),
		})
	}
}

// resolvePairTarget 共用校验序 1)-6)（brief 逐字）。失败出口已写响应并按「失败路径
// 计数」段留痕后返回 false；成功时**不** Record（第 8) 步由各 Handler 在端点专属
// 校验全部通过后执行——files 400 等专属失败仍须落 receiver 维）。
func (d pairDeps) resolvePairTarget(w http.ResponseWriter, r *http.Request, sender, key string, now time.Time) (pairTarget, bool) {
	var zero pairTarget
	ip := clientIP(r)
	lim := d.Limiter // nil 容忍沿用 A3（单测环境不装配；main.go 装配后恒非 nil）

	// 1) IP 维 Check（429 前置拒绝本身也是失败出口 → Record(IP,false)，brief 逐字）
	if lim != nil {
		allowed, retryAfter, err := lim.Check(r.Context(), ratelimit.KindIP, ip, now)
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return zero, false
		}
		if !allowed {
			d.recordIPFailure(r, now)
			writeRateLimited(w, r, retryAfter)
			return zero, false
		}
	}

	// 2) PrefixCandidates：廉价前缀扫描只取候选（不跑 Argon2，被限流请求不耗 CPU）；
	// Canonicalize 失败 → ErrNotFound → 403 KEY_INVALID
	candidates, err := d.Keys.PrefixCandidates(r.Context(), key)
	if err != nil {
		if errors.Is(err, keys.ErrNotFound) {
			d.recordIPFailure(r, now)
			writeError(w, r, http.StatusForbidden, "KEY_INVALID", "key invalid", nil)
			return zero, false
		}
		writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
		return zero, false
	}

	// 3) receiver 维 Check：候选去重后逐一 Check，任一拒绝 → 429。候选未定归属
	//（Argon2 未跑），receiver 维不落计数——被拒桶可能即候选自身（Check/Record
	// 分离口径，对齐 tokenHandler 的 device 维 Check 拒绝不 Record）
	if lim != nil {
		seen := make(map[string]struct{}, len(candidates))
		for _, c := range candidates {
			if _, dup := seen[c.DeviceID]; dup {
				continue
			}
			seen[c.DeviceID] = struct{}{}
			allowed, retryAfter, err := lim.Check(r.Context(), ratelimit.KindReceiver, c.DeviceID, now)
			if err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return zero, false
			}
			if !allowed {
				d.recordIPFailure(r, now)
				writeRateLimited(w, r, retryAfter)
				return zero, false
			}
		}
	}

	// 4) ResolveByPlaintext：Argon2 逐候选校验（信号量内）；终态映射 brief 逐字。
	// 定态返回值仅用于错误分流（可消费即继续），故以 _ 承接
	_, keyID, deviceID, rerr := d.Keys.ResolveByPlaintext(r.Context(), key, now)
	switch {
	case rerr == nil: // active/grace，可继续
	case errors.Is(rerr, keys.ErrExpired):
		d.recordReceiverFailure(r, deviceID, now) // 归属已确定
		writeError(w, r, http.StatusForbidden, "KEY_EXPIRED", "key expired", nil)
		return zero, false
	case errors.Is(rerr, keys.ErrUsed):
		d.recordReceiverFailure(r, deviceID, now)
		writeError(w, r, http.StatusConflict, "KEY_ALREADY_USED", "key already used", nil)
		return zero, false
	case errors.Is(rerr, keys.ErrRevoked):
		d.recordReceiverFailure(r, deviceID, now)
		writeError(w, r, http.StatusForbidden, "KEY_INVALID", "key invalid", nil)
		return zero, false
	case errors.Is(rerr, keys.ErrNotFound):
		// 查无归属 → 仅 IP 维
		d.recordIPFailure(r, now)
		writeError(w, r, http.StatusForbidden, "KEY_INVALID", "key invalid", nil)
		return zero, false
	default:
		// 基础设施故障（含库内哈希损坏）：不计任何失败（tokenHandler DB 错 500 同口径）
		writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
		return zero, false
	}

	// 命中 type 不在 ResolveByPlaintext 返回值内（§6 签名逐字四返回值）：按 key_id
	// 回读一行（PK 查询；行刚命中即存在，读不到属数据竞争级异常按 500）
	var keyType string
	if err := d.Pool.QueryRow(r.Context(),
		`SELECT type FROM receive_keys WHERE key_id = $1`, keyID).Scan(&keyType); err != nil {
		writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
		return zero, false
	}

	// 5) 接收端 devices 行：revoked_at IS NULL 与 receiving_paused → 403 KEY_INVALID
	//（FR-3.9 暂停接收门控 + A8②「KEY_INVALID 语义扩为接收端暂停接收」）
	var recvName, recvPlatform string
	var paused bool
	err = d.Pool.QueryRow(r.Context(),
		`SELECT name, platform, receiving_paused FROM devices WHERE device_id = $1 AND revoked_at IS NULL`,
		deviceID).Scan(&recvName, &recvPlatform, &paused)
	if errors.Is(err, pgx.ErrNoRows) {
		d.recordReceiverFailure(r, deviceID, now)
		writeError(w, r, http.StatusForbidden, "KEY_INVALID", "key invalid", nil)
		return zero, false
	}
	if err != nil {
		writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
		return zero, false
	}
	if paused {
		d.recordReceiverFailure(r, deviceID, now)
		writeError(w, r, http.StatusForbidden, "KEY_INVALID", "key invalid", nil)
		return zero, false
	}

	// 6) 白名单（仅 fixed）：非白名单不拒绝，置 need_confirm=true（FR-3.8）；
	// Allows 按发送端指纹匹配（同设备换公钥即失配）。发送端行由 auth.Middleware
	// 恒保证存在且未吊销，展示信息顺带取出供 WS 载荷与 prepare 响应使用。
	target := pairTarget{
		keyID: keyID, deviceID: deviceID, keyType: keyType,
		recvName: recvName, recvPlatform: recvPlatform,
		allowed: false, needConfirm: keyType == "temp",
	}
	var fp string
	err = d.Pool.QueryRow(r.Context(),
		`SELECT fingerprint, name, platform FROM devices WHERE device_id = $1`, sender).
		Scan(&fp, &target.senderName, &target.senderPlatform)
	if err != nil {
		writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
		return zero, false
	}
	if keyType == "fixed" {
		allowed, err := d.Allowlist.Allows(r.Context(), deviceID, fp)
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return zero, false
		}
		target.allowed = allowed
		target.needConfirm = !allowed
	}
	return target, true
}

// validatePairFiles files[] 校验（§4 请求体节逐字）：1 ≤ len ≤ MaxBatchFiles(9)、
// rel_path 非空且 ≤1024 字符、size > 0；越界归一 false（HTTP 层写 details.fields）。
// 返回 total_bytes = sum(size)。
func validatePairFiles(files []pairFile) (int64, bool) {
	if len(files) < 1 || len(files) > MaxBatchFiles {
		return 0, false
	}
	var total int64
	for _, f := range files {
		if f.RelPath == "" || len(f.RelPath) > 1024 || f.Size <= 0 {
			return 0, false
		}
		total += f.Size
	}
	return total, true
}

// toInputFiles pair 请求体文件项 → files.Service 输入（R-M2 形状转换，字段逐一对应；
// 调用前置 = validatePairFiles 已通过）。
func toInputFiles(fs []pairFile) []files.InputFile {
	out := make([]files.InputFile, len(fs))
	for i, f := range fs {
		out[i] = files.InputFile{RelPath: f.RelPath, Size: f.Size, Hash: f.Hash}
	}
	return out
}

// recordSuccess 校验序第 8) 步：receiver 维成功留痕 + IP 维；失败 → 500（对齐
// tokenHandler：Record 先于成功响应，计数通道故障不静默放行）。
func (d pairDeps) recordSuccess(w http.ResponseWriter, r *http.Request, receiverID string, now time.Time) bool {
	if d.Limiter == nil {
		return true
	}
	if err := d.Limiter.Record(r.Context(), ratelimit.KindReceiver, receiverID, true, now); err != nil {
		slog.Error("pair limiter record failed", "kind", ratelimit.KindReceiver, "err", err)
		writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
		return false
	}
	if err := d.Limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), true, now); err != nil {
		slog.Error("pair limiter record failed", "kind", ratelimit.KindIP, "err", err)
		writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
		return false
	}
	return true
}

// recordIPFailure IP 维失败留痕（decodeJSON 400 与 Check 拒绝出口共用）；留痕失败
// 降级为日志：拒绝判定已成立，不因计数通道故障改写业务响应（ws.go auth 路径同口径）。
func (d pairDeps) recordIPFailure(r *http.Request, now time.Time) {
	if d.Limiter == nil {
		return
	}
	if err := d.Limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), false, now); err != nil {
		slog.Error("pair limiter record failed", "kind", ratelimit.KindIP, "err", err)
	}
}

// recordReceiverFailure 归属已确定（key 解析 + 归属成功）的失败出口：IP 维 +
// receiver 维双落（brief「候选接收端已识别的失败另加 Record(receiver, ok=false)」）。
func (d pairDeps) recordReceiverFailure(r *http.Request, receiverID string, now time.Time) {
	if d.Limiter == nil {
		return
	}
	d.recordIPFailure(r, now)
	if err := d.Limiter.Record(r.Context(), ratelimit.KindReceiver, receiverID, false, now); err != nil {
		slog.Error("pair limiter record failed", "kind", ratelimit.KindReceiver, "err", err)
	}
}

// formatLastSeen presence last_seen_at 出口（可空；RFC3339 UTC——§2.4 出口纪律；
// A8①：RECEIVER_OFFLINE 的 last_seen_at 置于信封 details 内）。
func formatLastSeen(ts *time.Time) any {
	if ts == nil {
		return nil
	}
	return ts.UTC().Format(time.RFC3339)
}
