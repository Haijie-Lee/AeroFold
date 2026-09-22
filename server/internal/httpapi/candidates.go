package httpapi

// 候选交换端点（U-M1-04 Task 3 ①；plan §4 端点表 + §7 时序 1（v2 修正序）+
// Q2/Q9/Q10/Q11 逐字）：POST /api/v1/sessions/{id}/candidates（Trickle 批上报，
// 双当事方）与 GET /api/v1/sessions/{id}/candidates（对端累计列表，全状态可拉）。
// 错误码字面值严格取契约（R-CONTRACT-1）：VALIDATION_FAILED/400、
// SESSION_NOT_FOUND/404、SESSION_STATE_CONFLICT/409、INTERNAL_ERROR/500——无私造码。
// 鉴权由路由装配处 auth.Middleware 承载；限流 = POST IP 维 Check 前置 + 成功
// Record（R-I7），GET 不限流（§4：与 sessions 组既有端点一致）。

import (
	"errors"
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
// 非 decode 失败——两级分离的可观测差别，R-I3 成对断言依赖此形态。
type candidateInput struct {
	Type     string `json:"type"`
	IP       string `json:"ip"`
	Port     int    `json:"port"`
	Priority int64  `json:"priority"`
}

// candidatesReportRequest POST candidates 请求体（§4 端点表逐字键名）。IPv6Enabled
// 指针承 Q11「可选 bool、缺省 true」三态：nil = 未携带 = true。
type candidatesReportRequest struct {
	Candidates  []candidateInput `json:"candidates"`
	IPv6Enabled *bool            `json:"ipv6_enabled"`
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
// 前置 = validateCandidateShape 已通过，uint32 收窄安全）。
func toCandidates(batch []candidateInput) []candidates.Candidate {
	out := make([]candidates.Candidate, len(batch))
	for i, c := range batch {
		out[i] = candidates.Candidate{Type: c.Type, IP: c.IP, Port: c.Port, Priority: uint32(c.Priority)}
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

// postCandidatesHandler POST /api/v1/sessions/{id}/candidates。§7 时序 1（v2 修正序）
// 逐字：IP Check 前置 → decode → party → 状态门槛读取（只读不迁移）→ shape 校验 →
// 批量上限 → Filter（Q6 幽灵）→ ipv6_enabled 剔除（Q11）→ ghost 计数 + warn →
// Transition（仅 accepted）→ Store.Add（去重+累计上限）→ firstIPv6 计数 →
// kept>0 转发对端 → Record(IP, true) → 200 {}。
// R-I3 排序纪律：400（shape/上限）全部先于 Transition——拒绝路径零状态迁移、
// 零计数（集成测试成对断言）。
func postCandidatesHandler(d sessionDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		now := time.Now().UTC()
		// IP 维 Check 前置（R-I7）；429 拒绝本身也是失败出口 → Record(IP,false)
		//（resolvePairTarget 第 1) 步判例）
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
		rec, ok := partyOr404(w, r, d, chi.URLParam(r, "id"), deviceID)
		if !ok {
			return // 404 不计数：失败出口计数口径 = 400/409/429 三类（brief 逐字）
		}
		// 状态门槛读取（Q5：accepted/connecting 可报，其余 409；幂等面——
		// connecting 不迁移，迁移动作在各校验全过之后）
		switch rec.State {
		case session.StateAccepted, session.StateConnecting:
		default:
			d.recordIPFailure(r, now)
			writeError(w, r, http.StatusConflict, "SESSION_STATE_CONFLICT", "session state does not accept candidates", nil)
			return
		}
		// Q10 shape 级（先于 Filter）与 Q2 单批上限（1-24，常量引
		// candidates.MaxCandidatesPerParty 保持单一事实源）同归 400
		// fields=["candidates"]，均发生在任何副作用之前
		if !validateCandidateShape(req.Candidates) {
			d.recordIPFailure(r, now)
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "candidates validation failed",
				map[string]any{"fields": []string{"candidates"}})
			return
		}
		if len(req.Candidates) < 1 || len(req.Candidates) > candidates.MaxCandidatesPerParty {
			d.recordIPFailure(r, now)
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "candidates validation failed",
				map[string]any{"fields": []string{"candidates"}})
			return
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
		// 迁移（仅 accepted；connecting 幂等不动）。此后失败只剩 409/500——
		// 已生效副作用不回滚（U-M1-03 accept Consume 判例同构）
		if rec.State == session.StateAccepted {
			next, err := d.Sessions.Transition(r.Context(), rec.ID, session.StateAccepted, session.StateConnecting, "", "", now)
			if errors.Is(err, session.ErrConflict) || errors.Is(err, session.ErrTransition) {
				d.recordIPFailure(r, now)
				writeError(w, r, http.StatusConflict, "SESSION_STATE_CONFLICT", "session is not accepted", nil)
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
			rec = next
		}
		_, firstIPv6, err := d.Candidates.Add(rec.ID, deviceID, kept)
		if errors.Is(err, candidates.ErrTooMany) {
			// 累计超限（Q2 per-party 24）：400；已发生的 accepted→connecting 迁移
			// 不回滚（§7-1 v2 修正序下 Add 位于迁移之后——幂等重试不重复迁移）
			d.recordIPFailure(r, now)
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "candidates validation failed",
				map[string]any{"fields": []string{"candidates"}})
			return
		}
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		if firstIPv6 {
			// Q7 口径①「IPv6 地址可得」：Store 会话级标记恰一次触发（双端都报不双计）
			obs.CountIPv6CandidateSession()
		}
		// kept==0 不转发空批（§4 逐字），照常 200；0 投递记 warn（hub 注释承诺）
		if len(kept) > 0 {
			if n := d.Hub.Send(peerOf(rec, deviceID), eventConnectCandidates, connectCandidatesEvent{
				SessionID:  rec.ID,
				Candidates: kept,
			}); n == 0 {
				slog.Warn("session event delivered to 0 connections", "event", eventConnectCandidates, "session_id", rec.ID)
			}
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
