package httpapi

// 候选交换端点（U-M1-04 Task 3 ①；plan §4 端点表 + §7 时序 1（v2 修正序）+
// Q2/Q9/Q10/Q11 逐字）：POST /api/v1/sessions/{id}/candidates（Trickle 批上报，
// 双当事方）与 GET /api/v1/sessions/{id}/candidates（对端累计列表，全状态可拉）。
// U-M2-03 T3 起上报面重构为共享核心 reportCandidates：REST 薄壳与 WS
// connect.candidates 入站闭包（§3.2 C.12 注册表）同调一函数——24 上限、
// type+ip+port 去重、AC-26 幽灵过滤、状态机门槛、对端推送语义只有这一份。
// 错误码字面值严格取契约（R-CONTRACT-1）：VALIDATION_FAILED/400、
// SESSION_NOT_FOUND/404、SESSION_STATE_CONFLICT/409、INTERNAL_ERROR/500——无私造码。
// 鉴权由路由装配处 auth.Middleware 承载；限流 = POST IP 维 Check 前置 + 成功
// Record（R-I7），GET 不限流（§4：与 sessions 组既有端点一致）。

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"log/slog"
	"math"
	"net/http"
	"net/netip"
	"time"

	"github.com/go-chi/chi/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/candidates"
	"github.com/Haijie-Lee/AeroFold/server/internal/obs"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
)

// eventConnectCandidates connect.candidates 出站事件名（SRS §6.6 :2116 逐字，
// R-CONTRACT-2）。
const eventConnectCandidates = "connect.candidates"

// candidateInput POST candidates 请求批内条目（Q10 shape 校验面）。Priority 用
// int64 承接：负值/uint32 溢出须落入 shape 校验（400 fields=["candidates"]）而
// 非 decode 失败——两级分离的可观测差别，R-I3 成对断言依赖此形态。ProbePort =
// 体检探针端口（PC-02 C1 可选扩列）：int 承接非整数（"abc"）落 decodeJSON 既有
// 通用 400 形，域校验（0=缺席免检，1-65535）归 reportCandidates 独立 face。
type candidateInput struct {
	Type      string `json:"type"`
	IP        string `json:"ip"`
	Port      int    `json:"port"`
	Priority  int64  `json:"priority"`
	ProbePort int    `json:"probe_port,omitempty"`
}

// candidatesReportRequest POST candidates 请求体（§4 端点表逐字键名）。IPv6Enabled
// 指针承 Q11「可选 bool、缺省 true」三态：nil = 未携带 = true。
type candidatesReportRequest struct {
	Candidates  []candidateInput `json:"candidates"`
	IPv6Enabled *bool            `json:"ipv6_enabled"`
}

// wsCandidatesRequest connect.candidates WS 专用入站外层（U-M2-03 T3，C.12 注册表
// 逐字）：比 REST body 多 session_id 一键（REST 会话 id 来自 URL param——两形态
// 并存，REST body 不变）；其余字段内嵌 candidatesReportRequest 原样提升，核心
// 校验/过滤语义不分叉。
type wsCandidatesRequest struct {
	SessionID string `json:"session_id"`
	candidatesReportRequest
}

// candidatesResponse GET candidates 响应（Q9 逐字形状）。Candidates 非 nil
// （Store.Peer 恒返回非 nil 空切片）保证终态/Drop 后序列化为 []（R-C3 一致面）。
type candidatesResponse struct {
	Candidates []candidates.Candidate `json:"candidates"`
}

// connectCandidatesEvent connect.candidates 载荷（§4 WS 逐字两键；kept 原文转发）。
type connectCandidatesEvent struct {
	SessionID  string                 `json:"session_id"`
	Candidates []candidates.Candidate `json:"candidates"`
}

// validateCandidateShape Q10 shape 级校验（先于 Filter——Filter 假定 IP 可解析）：
// type ∈ 四值闭集、ip netip 可解析、port 1-65535、priority 非负且 ≤ uint32 上限。
// 任一非法整批拒（调用方写 400 fields=["candidates"]）；地址合规性（幽灵族剔除）
// 不在此层——违规剔条不拒批（Q6 Trickle 语义）。
func validateCandidateShape(batch []candidateInput) bool {
	for _, c := range batch {
		switch c.Type {
		case candidates.TypeLAN, candidates.TypeSrflx, candidates.TypeIPv6, candidates.TypeRelay:
		default:
			return false
		}
		if c.Port < 1 || c.Port > 65535 || c.Priority < 0 || c.Priority > math.MaxUint32 {
			return false
		}
		if _, err := netip.ParseAddr(c.IP); err != nil {
			return false
		}
	}
	return true
}

// toCandidates shape 已过的请求批 → Store/Filter 输入形状（R-M2 同构转换；调用
// 前置 = validateCandidateShape 已通过，uint32 收窄安全）。ProbePort 原文透传
// （kept 逐字转发面的一部分，PC-02 C1）。
func toCandidates(batch []candidateInput) []candidates.Candidate {
	out := make([]candidates.Candidate, len(batch))
	for i, c := range batch {
		out[i] = candidates.Candidate{Type: c.Type, IP: c.IP, Port: c.Port, Priority: uint32(c.Priority), ProbePort: c.ProbePort}
	}
	return out
}

// peerOf 当事方的对端 id（Store 以 partyID 为键、不感知角色——对端由调用方自算）。
func peerOf(rec session.Record, deviceID string) string {
	if deviceID == rec.SenderDeviceID {
		return rec.ReceiverDeviceID
	}
	return rec.SenderDeviceID
}

// ---- 共享核心（U-M2-03 T3 ①，§3.2 单源） ----

// reportResult 候选上报结果（§3.2 逐字形状）：Kept = 过滤后批大小（转发载荷
// 条数）。当前两调用方均不消费——留作核心返回形状的契约锚（断言即文档）。
type reportResult struct{ Kept int }

// reportErrorKind 上报错误六值分类（§3.2 逐字五值：shape|state_gate|state_conflict|
// notfound|internal + PC-02 C1 增 probe_port——独立 fields 面要求新 kind）。
// 两种 409 细分 state_gate/state_conflict 是为让 REST 壳层
// 按 kind 还原既有两种 message 体（读门槛 vs 迁移冲突，字面不同）。
type reportErrorKind string

const (
	reportShape         reportErrorKind = "shape"          // shape/单批上限 → 400 VALIDATION_FAILED
	reportStateGate     reportErrorKind = "state_gate"     // 状态门槛（读取面）→ 409「does not accept candidates」
	reportStateConflict reportErrorKind = "state_conflict" // 迁移冲突（并发面）→ 409「is not accepted」
	reportNotFound      reportErrorKind = "notfound"       // 查无/非当事方 → 404（不泄露存在性）
	reportProbePort     reportErrorKind = "probe_port"     // probe_port 域外 → 400 VALIDATION_FAILED fields=["probe_port"]
	reportInternal      reportErrorKind = "internal"       // 基础设施错误 → 500
)

// reportError typed error 携带 kind（§3.2）：REST 壳层按 kind 还原码与 message，
// WS 入站侧按 kind 仅 warn+计数（不回错误帧，G6）。err 保留底层 sentinel
// （session.ErrConflict 等）——errors.Is 经 Unwrap 穿透，禁字符串匹配判别
// （CONVENTIONS 错误处理条）。
type reportError struct {
	kind reportErrorKind
	err  error
}

func (e *reportError) Error() string { return string(e.kind) + ": " + e.err.Error() }

// Unwrap 供 errors.Is/As 穿透到底层 sentinel（typed error 的判别双通道之二）。
func (e *reportError) Unwrap() error { return e.err }

// reportResponseOf kind → 契约码体（映射集中此一处）：REST 壳层按 kind 还原
// 原码与 message（语义逐字不变——U-M1-04 既有出口逐字对齐）；countIP = 该出口
// 是否记 IP 维失败留痕（既有口径：400/409 计、404/500 不计——「404 不计数」
// brief 逐字）。
func reportResponseOf(kind reportErrorKind) (status int, code, message string, fields []string, countIP bool) {
	switch kind {
	case reportShape:
		return http.StatusBadRequest, "VALIDATION_FAILED", "candidates validation failed", []string{"candidates"}, true
	case reportProbePort:
		return http.StatusBadRequest, "VALIDATION_FAILED", "candidates validation failed", []string{"probe_port"}, true
	case reportStateGate:
		return http.StatusConflict, "SESSION_STATE_CONFLICT", "session state does not accept candidates", nil, true
	case reportStateConflict:
		return http.StatusConflict, "SESSION_STATE_CONFLICT", "session is not accepted", nil, true
	case reportNotFound:
		return http.StatusNotFound, "SESSION_NOT_FOUND", "session not found", nil, false
	default:
		return http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil, false
	}
}

// writeReportError typed error → 契约码体出口（REST 壳层专用；WS 侧不走此函数
// ——G6 不回错误帧）。核心恒返回 *reportError，非该形态按 internal 防御兜底。
func writeReportError(w http.ResponseWriter, r *http.Request, d sessionDeps, err error, now time.Time) {
	var re *reportError
	kind := reportInternal
	if errors.As(err, &re) {
		kind = re.kind
	}
	status, code, message, fields, countIP := reportResponseOf(kind)
	if countIP {
		d.recordIPFailure(r, now)
	}
	var details map[string]any
	if fields != nil {
		details = map[string]any{"fields": fields}
	}
	writeError(w, r, status, code, message, details)
}

// reportCandidates 候选上报共享核心（U-M2-03 T3 ①；REST POST 与 WS
// connect.candidates 双通道唯一语义源）。时序 = U-M1-04 §7 时序 1（v2 修正序）
// 逐字：party → 状态门槛读取（只读不迁移）→ shape 校验 → 批量上限 → Filter
// （Q6 幽灵）→ ipv6_enabled 剔除（Q11）→ ghost 计数 + warn → Transition（仅
// accepted）→ Store.Add（去重+累计上限）→ firstIPv6 计数 → 对端转发。
// R-I3 排序纪律：400（shape/上限）全部先于 Transition——拒绝路径零状态迁移、
// 零计数。
// 转发门槛 = Store 去重后确有新增（added>0）：Trickle 客户端会重报（store.go
// 包注逐字），REST+WS 双通道重报同批经 Store 去重后对端恰收一次推送（plan §4-T3
// 验收逐字）——纯重复批静默成功不推送。错误恒为 *reportError（kind 六值，
// PC-02 C1 增 probe_port）。
func reportCandidates(ctx context.Context, d sessionDeps, deviceID, sessionID string, req candidatesReportRequest) (reportResult, error) {
	rec, err := d.Sessions.Get(ctx, sessionID, deviceID)
	if errors.Is(err, session.ErrNotFound) {
		// 查无与非当事方同 404（Get 的 SQL 谓词已按当事方过滤，不泄露存在性）
		return reportResult{}, &reportError{kind: reportNotFound, err: err}
	}
	if err != nil {
		return reportResult{}, &reportError{kind: reportInternal, err: err}
	}
	// 状态门槛读取（Q5+S1 裁定 2026-10-01：accepted/connecting/transferring/paused
	// 可报，其余 409；transferring/paused 收=续传重打洞面——幂等面同 connecting，
	// 不迁移，迁移动作在各校验全过之后）
	switch rec.State {
	case session.StateAccepted, session.StateConnecting, session.StateTransferring, session.StatePaused:
	default:
		return reportResult{}, &reportError{kind: reportStateGate,
			err: fmt.Errorf("%w: state %q does not accept candidates", session.ErrConflict, rec.State)}
	}
	// Q10 shape 级（先于 Filter——Filter 假定 IP 可解析）与 Q2 单批上限（1-24，
	// 常量引 candidates.MaxCandidatesPerParty 保持单一事实源）同归 shape（REST
	// 400 fields=["candidates"]），均发生在任何副作用之前
	if !validateCandidateShape(req.Candidates) ||
		len(req.Candidates) < 1 || len(req.Candidates) > candidates.MaxCandidatesPerParty {
		return reportResult{}, &reportError{kind: reportShape,
			err: errors.New("candidates batch failed shape or size validation")}
	}
	// probe_port 可选域校验（PC-02 C1）：0=缺席免检，携则 1-65535——独立于批级
	// shape face（fields=["candidates"]），契约钉 fields=["probe_port"]（400 不落
	// 库锚点）；位于一切副作用之前（R-I3 排序纪律：拒绝路径零迁移零计数）
	for _, c := range req.Candidates {
		if c.ProbePort < 0 || c.ProbePort > 65535 {
			return reportResult{}, &reportError{kind: reportProbePort,
				err: errors.New("candidates probe_port out of range")}
		}
	}
	// 过滤级两连：Q6 幽灵族剔条 + Q11 ipv6_enabled=false 再剔 type=ipv6——
	// 同口径计入 ghost，剔条不拒批（Trickle 语义）
	kept, ghost := candidates.Filter(toCandidates(req.Candidates))
	if req.IPv6Enabled != nil && !*req.IPv6Enabled {
		noIPv6 := make([]candidates.Candidate, 0, len(kept))
		for _, c := range kept {
			if c.Type == candidates.TypeIPv6 {
				ghost++
				continue
			}
			noIPv6 = append(noIPv6, c)
		}
		kept = noIPv6
	}
	if ghost > 0 {
		// 计数出口先于迁移（§7-1 步序）；warn 不含地址值（Q6 红线同源）
		obs.CountGhostFiltered(ghost)
		slog.Warn("candidates filtered", "session_id", rec.ID, "ghost", ghost)
	}
	// 迁移（仅 accepted；connecting/transferring/paused 幂等不动）。此后失败只剩 409/500——
	// 已生效副作用不回滚（U-M1-03 accept Consume 判例同构）
	if rec.State == session.StateAccepted {
		_, err = d.Sessions.Transition(ctx, rec.ID, session.StateAccepted, session.StateConnecting, "", "", time.Now().UTC())
		if errors.Is(err, session.ErrConflict) || errors.Is(err, session.ErrTransition) {
			return reportResult{}, &reportError{kind: reportStateConflict, err: err}
		}
		if errors.Is(err, session.ErrNotFound) {
			return reportResult{}, &reportError{kind: reportNotFound, err: err}
		}
		if err != nil {
			return reportResult{}, &reportError{kind: reportInternal, err: err}
		}
	}
	added, firstIPv6, err := d.Candidates.Add(rec.ID, deviceID, kept)
	if errors.Is(err, candidates.ErrTooMany) {
		// 累计超限（Q2 per-party 24）：shape（REST 400）；已发生的 accepted→
		// connecting 迁移不回滚（§7-1 v2 修正序下 Add 位于迁移之后——幂等重试
		// 不重复迁移）
		return reportResult{}, &reportError{kind: reportShape, err: err}
	}
	if err != nil {
		return reportResult{}, &reportError{kind: reportInternal, err: err}
	}
	if firstIPv6 {
		// Q7 口径①「IPv6 地址可得」：Store 会话级标记恰一次触发（双端都报不双计）
		obs.CountIPv6CandidateSession()
	}
	// 空批不转发（§4 逐字）、纯重复批不重复打扰对端（见函数注）；转发载荷 =
	// kept 原文（批内条目逐字，U-M1-04 载荷语义不变）；0 投递记 warn（hub 注释承诺）
	if added > 0 {
		if n := d.Hub.Send(peerOf(rec, deviceID), eventConnectCandidates, connectCandidatesEvent{
			SessionID:  rec.ID,
			Candidates: kept,
		}); n == 0 {
			slog.Warn("session event delivered to 0 connections", "event", eventConnectCandidates, "session_id", rec.ID)
		}
	}
	return reportResult{Kept: len(kept)}, nil
}

// candidatesInboundHandler connect.candidates 入站闭包（U-M2-03 T3 步骤③；
// 注册点 = router.go ws 挂载段）。解 wsCandidatesRequest → reportCandidates
// （与 REST 单源）；载荷解析失败与六值错误分类一律仅 warn + bad 计数，不回
// 错误帧（G6 坏帧不断链——WS 面无 HTTP 信封可写，补报归客户端 Trickle 语义）。
// 本闭包同时是该 type 帧唯一的 result 记账点（ok/bad 按内容级结果二选一；
// 分发面不预记 ok——每帧恰一次自增，终审 P1-1）。
func candidatesInboundHandler(d sessionDeps) InboundHandler {
	return func(ctx context.Context, deviceID string, payload json.RawMessage) {
		var req wsCandidatesRequest
		if err := json.Unmarshal(payload, &req); err != nil {
			obs.CountWSInbound(eventConnectCandidates, "bad")
			slog.Warn("ws inbound candidates dropped", "type", eventConnectCandidates, "err", err)
			return
		}
		if _, err := reportCandidates(ctx, d, deviceID, req.SessionID, req.candidatesReportRequest); err != nil {
			var re *reportError
			kind := reportInternal
			if errors.As(err, &re) {
				kind = re.kind
			}
			obs.CountWSInbound(eventConnectCandidates, "bad")
			// warn 供归因：kind 分类 + 文本；session_id 为会话 UUID 非凭据
			//（既有日志面同口径），票据/sid 不经此路径
			slog.Warn("ws inbound candidates rejected", "type", eventConnectCandidates,
				"kind", string(kind), "err", err)
			return
		}
		obs.CountWSInbound(eventConnectCandidates, "ok")
	}
}

// postCandidatesHandler POST /api/v1/sessions/{id}/candidates（U-M2-03 T3 ① 改
// 薄壳）：IP Check 前置 → decode → reportCandidates 共享核心 → 按 kind 还原
// 码体。语义逐字不变（§4-T3 ①：429/400/409/404 码体与 Record 时序保持，两种
// 409 message 体按 state_gate/state_conflict 分别还原——还原表见
// reportResponseOf 单一映射点）。
func postCandidatesHandler(d sessionDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		now := time.Now().UTC()
		// IP 维 Check 前置（R-I7）；429 拒绝本身也是失败出口 → Record(IP,false)
		//（resolvePairTarget 第 1) 步判例）。壳层自留：WS 入站无此面（每连接
		// 令牌桶承担，G6），核心函数不感知限流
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
		var req candidatesReportRequest
		if !decodeJSON(w, r, &req) {
			d.recordIPFailure(r, now)
			return
		}
		if _, err := reportCandidates(r.Context(), d, deviceID, chi.URLParam(r, "id"), req); err != nil {
			writeReportError(w, r, d, err, now)
			return
		}
		// 成功 Record（R-I7；计数通道故障不静默放行——pair recordSuccess 同口径）
		if !d.recordIPSuccess(w, r, now) {
			return
		}
		writeJSON(w, http.StatusOK, struct{}{})
	}
}

// getCandidatesHandler GET /api/v1/sessions/{id}/candidates（Q9）：对端累计列表
// （按上报序去重）。全状态可拉（R-C3）——终态经 sweeper Drop 后返回空列表（接线
// 归 Task 4）；当事方即可，不限流。
func getCandidatesHandler(d sessionDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		rec, ok := partyOr404(w, r, d, chi.URLParam(r, "id"), deviceID)
		if !ok {
			return
		}
		writeJSON(w, http.StatusOK, candidatesResponse{Candidates: d.Candidates.Peer(rec.ID, deviceID)})
	}
}
