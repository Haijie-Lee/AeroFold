package httpapi

// relay-offer 信令面（U-M2-03 T2；plan §3.1 端点表 + wire-contract C.12 逐字）：
//   - accept 成功路径双推 connect.session_offer（sender→host、receiver→guest 各
//     一份角色裁剪载荷；插入点 = pair.accepted 发出后）——pushSessionOffers；
//   - GET /api/v1/sessions/{id}/relay-offer 兜底拉取同形载荷（确定性派生使重铸
//     同 sid，仅 jti/exp 漂移）——relayOfferHandler。
//
// SEC-S5：sid↔session 映射落库点（Pair 面：GET+push 双点落库，幂等重铸由 ON
// CONFLICT 吸收）——Payload 产出 sid 后落 relay_sid_map（srv 侧权威计量上报的
// 唯一 sid→session 解析素材）。
//
// 错误面（端点表逐字，无私造码）：非当事方 404（partyOr404 不泄露存在性口径）、
// pending/终态 409 SESSION_STATE_CONFLICT、key 未配 503 文本
// `ticket key not configured`（同 m2relay handlePair 字面）。鉴权由路由装配处
// auth.Middleware 承载；GET 不限流（sessions 组既有 GET 同口径）。

import (
	"context"
	"errors"
	"log/slog"
	"math"
	"net/http"
	"sync"
	"time"

	"github.com/go-chi/chi/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/obs"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayoffer"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayquota"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
)

// eventConnectSessionOffer connect.session_offer 出站事件名（C.12 注册表逐字）。
const eventConnectSessionOffer = "connect.session_offer"

// warnTicketKeyNotConfigured 「warn 一次」的进程级单发闸（plan §3.7：key 未配
// 只 warn 一次，不随每次 accept/GET 刷屏；not_configured 计数仍逐次落）。
var warnTicketKeyNotConfigured sync.Once

// warnTicketKeyOnce key 未配的统一降级出口：not_configured 计数 + 首次 warn
// （G4：文案无 key 值无票值）。accept 推送跳过与 GET 503 共用，口径单源。
func warnTicketKeyOnce() {
	obs.CountRelayOffer("not_configured")
	warnTicketKeyNotConfigured.Do(func() {
		slog.Warn("relay ticket key not configured; session_offer unavailable (accept push skipped, GET returns 503)")
	})
}

// relayOfferStateAllowed relay-offer 可发状态集合（§3.1 逐字）：accepted 及其后
// 全部非终态 = 13 态中除 pending 与 Terminal 外全部。由闭集谓词派生而非穷举
// ——状态机扩态时新非终态自动纳入，终态仍由 session.Terminal 单点排除。
func relayOfferStateAllowed(state string) bool {
	return session.ValidState(state) && state != session.StatePending && !session.Terminal(state)
}

// relayRoleOf 当事方设备 id → 票角色（relayoffer.RoleMapping 单点消费；调用
// 前置 = partyOr404 已过，deviceID 恒 ∈ {sender, receiver}）。本函数是 handler
// 侧唯一读点——映射颠倒即票 role 错挂、attach 侧 4005/4003（R2 冻结锚）。
func relayRoleOf(rec session.Record, deviceID string) string {
	if deviceID == rec.ReceiverDeviceID {
		return relayoffer.RoleMapping["receiver"]
	}
	return relayoffer.RoleMapping["sender"]
}

// pushSessionOffers accept 成功路径的 offer 双推（plan §4-T2 步骤①；C.12 时机
// 「accept 成功后各推当事方一份，插入点 = pair.accepted 发出后」逐字）。推送只达
// 当前连接集（Hub 无离线缓冲，晚建连走 GET 兜底），0 投递记 warn（hub 注释承诺）。
// RelayOffer 缺席静默跳过（nil 容忍判例）；key 未配跳过+计数+首次 warn——offer
// 是信令增强面，任何失败不阻断 accept 200 主面（plan §3.7 降级语义）。
//
// rate_hint 填充（U-M2-08 T7；D-15 裁定推送不执法）：verdict 为 pair 级，循环外
// 单次评估双角色共享（与 GET relay-offer 面同源 EvaluatePair，缺省=放行形态逐字
// 同款）；EvaluatePair 失败已在 Evaluate 内收口为 Degraded 放行 Verdict → 短路
// 恒 0 且不阻断推送——推送=通知面，永不因配额查询失败停推（429 语义不进推送通道，
// 执法点维持 pair accept + relay-offer GET + relay-usage 记账三处）。
func pushSessionOffers(ctx context.Context, d sessionDeps, rec session.Record) {
	if d.RelayOffer == nil {
		return
	}
	if !d.RelayOffer.Configured() {
		warnTicketKeyOnce()
		return
	}
	// 与 GET 面 :119-126 逐字同款的缺省/评估形态；err 显式弃用（同 GET 面——
	// Evaluate 收口后 Degraded 位即失败证据）
	v := relayquota.Verdict{Allowed: true, Unlimited: true, Left: math.MaxInt64}
	if d.RelayQuota != nil {
		v, _ = d.RelayQuota.EvaluatePair(ctx, rec.SenderDeviceID, rec.ReceiverDeviceID, time.Now().UTC())
	}
	for _, deviceID := range []string{rec.SenderDeviceID, rec.ReceiverDeviceID} {
		p, err := d.RelayOffer.Payload(rec.ID, relayRoleOf(rec, deviceID))
		if err != nil {
			// RoleMapping 冻结正确时 ErrBadRole 不可达；防御性留痕不阻断主面
			slog.Warn("session offer assemble failed", "session_id", rec.ID, "err", err)
			continue
		}
		// SEC-S5 落库（push 点，R3 补）：accept 常态推送路径与 GET 兜底双点同形
		// ——漏本点则仅收推送未 GET 的会话无 sid_map 行，权威上报 404→m2relay
		// drop→自报兜底，权威计量通道对常态会话失效（审查 Important-1）。Pool
		// 缺席跳过（nil 容忍判例——push 单测 fixture 无 DB 形态）；失败 warn 不
		// 阻断推送主面（降级语义同 GET 面）；双方各调一次同 sid，重放由
		// ON CONFLICT (sid) DO NOTHING 幂等吸收
		if d.Pool != nil {
			if insertErr := d.Pool.InsertSIDMap(ctx, p.SID, rec.ID); insertErr != nil {
				slog.Warn("relay sid map insert failed", "session_id", rec.ID, "err", insertErr)
			}
		}
		// rate_hint 策略填充（U-M2-08 T7）：三短路与 GET 面逐字同款（Degraded /
		// nil quota / nil Hint → 保持 Payload 字面 0）；入参 = verdict 透传，
		// 禁二次查账（R1-F3 同源）
		if !v.Degraded && d.RelayQuota != nil && d.RelayOffer.Hint != nil {
			p.RateHint = d.RelayOffer.Hint(v.Left, v.Unlimited)
		}
		obs.CountRelayOffer("minted")
		if n := d.Hub.Send(deviceID, eventConnectSessionOffer, p); n == 0 {
			slog.Warn("session event delivered to 0 connections", "event", eventConnectSessionOffer, "session_id", rec.ID)
		}
	}
}

// relayOfferHandler GET /api/v1/sessions/{id}/relay-offer（§3.1 端点表逐字）：
// party（partyOr404，非当事方与查无同 404）→ 状态门槛（pending/终态 409）→
// key 未配 503 → Payload 本角色裁剪 → 200 OfferPayload。幂等：重铸同 sid
// 新 jti/exp，供错过 accept 推送的一方兜底重取。
func relayOfferHandler(d sessionDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		rec, ok := partyOr404(w, r, d, chi.URLParam(r, "id"), deviceID)
		if !ok {
			return
		}
		if !relayOfferStateAllowed(rec.State) {
			writeError(w, r, http.StatusConflict, "SESSION_STATE_CONFLICT", "session state does not allow relay offer", nil)
			return
		}
		if !d.RelayOffer.Configured() {
			warnTicketKeyOnce()
			// 同 m2relay handlePair：http.Error 纯文本（非 JSON 信封）——部署
			// 缺 key 必须显型而非静默 404
			http.Error(w, "ticket key not configured", http.StatusServiceUnavailable)
			return
		}
		// 配额门槛（U-M2-06 T2 矩阵①逐字：StateAllowed/Configured 之后、Payload
		// 之前 429 早退省构造）。v 缺省=放行形态（R3-F1/B1 钉死禁零值缺省：零值
		// Left=0 会让 RelayQuota 为 nil 的路径误触 429 fail-closed，且既有
		// relayoffer 集成 fixture 恒走 nil 路径——零值缺省=CI 必红）
		v := relayquota.Verdict{Allowed: true, Unlimited: true, Left: math.MaxInt64}
		if d.RelayQuota != nil {
			// EvaluatePair 组合入口唯一调用点（R1-F3 禁 handler 散写双方 min——
			// 形状漂移之源）；err 已在 Evaluate 内收口为 Degraded 放行 Verdict，
			// 此处显式弃用=矩阵伪码逐字。参数顺序无关 min 结果（双方各按
			// deviceID 查账）
			v, _ = d.RelayQuota.EvaluatePair(r.Context(), rec.SenderDeviceID, rec.ReceiverDeviceID, time.Now().UTC())
		}
		if !v.Unlimited && v.Left <= 0 {
			// 双方任一超额即拒（语义钉死：会话是共享成本）；429 走 HTTP 层不进
			// close code 注册表（9 值钉死）——QUOTA_EXCEEDED 为契约 §2.2 扩行
			// 既有码；details 携带 left（超额负值如实过，客户端可自证）
			obs.CountRelayQuotaRejection("quota")
			writeError(w, r, http.StatusTooManyRequests, "QUOTA_EXCEEDED",
				"relay quota exceeded for session party", map[string]any{"left": v.Left})
			return
		}
		if v.Degraded {
			// fail-open 放行但必须留痕（R1：PG 抖动不可演变为无观测误伤——
			// 限额是成本闸非安全闸）
			obs.CountRelayQuotaRejection("degraded")
		}
		p, err := d.RelayOffer.Payload(rec.ID, relayRoleOf(rec, deviceID))
		if errors.Is(err, relayoffer.ErrNotConfigured) {
			// Configured 检查后的防御分支（key 构造后恒不热变，正常不可达）：
			// 与上方同文同码，错误面单一出口
			warnTicketKeyOnce()
			http.Error(w, "ticket key not configured", http.StatusServiceUnavailable)
			return
		}
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		// SEC-S5 落库（GET 兜底点；push 面同形落库，双点幂等由 ON CONFLICT 吸收）：
		// hub 不回传 session_id，srv 侧权威上报仅凭
		// sid 反查（internal relay-usage 的 LookupSIDMap 消费本行）。失败不阻断
		// offer 主面——降级 = 该会话权威上报 404→m2relay drop→自报兜底（brief
		// 步骤 3 逐字）；重挂/GET 重铸同 sid 由 ON CONFLICT (sid) DO NOTHING 幂等吸收
		if err := d.Pool.InsertSIDMap(r.Context(), p.SID, rec.ID); err != nil {
			slog.Warn("relay sid map insert failed", "session_id", rec.ID, "err", err)
		}
		obs.CountRelayOffer("minted")
		// rate_hint 策略填充（U-M2-06 T3 矩阵②逐字：Payload 之后、响应写出之前）。
		// 入参 = ① EvaluatePair 透传的 (v.Left, v.Unlimited)——禁二次查账（R1-F3
		// 同源）。三短路面全落「保持 Payload 字面 0」：Degraded（故障期不下发策略
		// 建议，R2-B2）、RelayQuota 缺席（既有集成 fixture 防御面，R3-F1）、Hint
		// 未注入（默认关装配）。
		if !v.Degraded && d.RelayQuota != nil && d.RelayOffer.Hint != nil {
			p.RateHint = d.RelayOffer.Hint(v.Left, v.Unlimited)
		}
		writeJSON(w, http.StatusOK, p)
	}
}
