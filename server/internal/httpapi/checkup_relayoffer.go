package httpapi

// checkup/relay-offer 体检伪会话票对面（PC-02 C9；plan 决策点 2 重开修订产物）：
// GET relay-offer 投递面按角色裁剪单票、「票对面不外露」是服务不变量（relayoffer
// service.go :1-8）——Layer C solo 环回需 host+guest 双票，原 GET 面无数据源，故
// 开独立端点铸「checkup 伪会话票对」：crypto/rand 新伪会话 id 经 relayoffer 既有
// minter 同路派生 sid/fp（新票 sid 与真实会话 sid 天然不同——双露不破坏「真实会话
// 票面不外露」不变量；禁从真实会话 UUID 直铸双票，那才是泄漏）。响应恰三字段
// {relay_urls, host_ticket, guest_ticket}，relay_urls 与 GET 面同源同构（同一
// Service.URLs）。鉴权由路由装配处 auth.Middleware 承载。
//
// C9B 计量闭合：铸币成功时同请求路径落双行——checkup_relay_offers（伪会话登记，
// internal relay-usage 解析链第二跳判定面）+ relay_sid_map 伪行（伪 sid→伪会话 id，
// m2relay 上报第一跳素材）。禁令：伪行 session_id 列恒为伪会话 id，永不指真实
// session_id——否则占 (真实会话,'relay') 幂等槽毁该会话权威计量（relayquota
// RecordAuthoritative ON CONFLICT DO NOTHING）。

import (
	"crypto/rand"
	"encoding/hex"
	"fmt"
	"log/slog"
	"math"
	"net/http"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/obs"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayquota"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
)

// checkupTicketTTL 体检伪会话票窗上界（brief 钉死 ≤120s：Layer C 30s 上界+冷却
// 余量的体检量级）。仅在 handler 侧经 minter 值拷贝覆写生效——真实会话票 TTL
// （AEROFOLD_RELAY_TICKET_TTL_S）不受影响。
const checkupTicketTTL = 120 * time.Second

// checkupRelayOfferRequest POST /api/v1/checkup/relay-offer 请求体（载荷逐字
// {session_id}：骑既有配对会话，party 检查以其为锚）。
type checkupRelayOfferRequest struct {
	SessionID string `json:"session_id"`
}

// checkupRelayOfferResponse 响应体（brief 逐字三字段；snake_case 对齐仓内 REST
// 载荷惯例——OfferPayload json 标签同形）。host/guest 双票同伪 sid，角色命名沿
// relayticket.RoleHost/RoleGuest 域。
type checkupRelayOfferResponse struct {
	RelayURLs   []string `json:"relay_urls"`
	HostTicket  string   `json:"host_ticket"`
	GuestTicket string   `json:"guest_ticket"`
}

// newCheckupPseudoSessionID 体检伪会话 id：crypto/rand 16 字节 → 32 小写 hex
// （relayoffer randHex 同口径）。仅作 minter HMAC 派生输入，非真实会话标识；
// 熵源故障如实上抛（500 出口，禁静默降级——ID 熵不足绝不可静默，newDeviceID 同纪律）。
func newCheckupPseudoSessionID() (string, error) {
	b := make([]byte, 16)
	if _, err := rand.Read(b); err != nil {
		return "", fmt.Errorf("checkup: read system entropy: %w", err)
	}
	return hex.EncodeToString(b), nil
}

// checkupRelayOfferHandler POST /api/v1/checkup/relay-offer（§3.9 端点节逐字）：
// party（partyOr404 复用，非当事方与查无同 404 不泄露存在性——GET relay-offer
// 判例）→ 每设备限流（ratelimit.KindReceiver 维：仓内唯一窗口计数设备维，
// resume-state「归属已确定后 Check」同位同款；404 不计数同口径）→ key 未配 503
// 文本 `ticket key not configured`（GET 面同字面）→ relayquota 配额门槛（GET
// relay-offer 逐字同款缺省/评估形态：「扣减」判例=既有 offer 消费面即 mint 时点
// 判定，真实扣减仍在 usage 记账侧）→ 铸伪会话票对 → 200。状态门槛（C9 审查
// Minor ⑤折入，原「pending 亦可」裁定废止）：体检骑 accepted 起四态会话
// （candidates 门同 idiom），pending/终态 → 404 同形。
func checkupRelayOfferHandler(d sessionDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		now := time.Now().UTC()
		var req checkupRelayOfferRequest
		if !decodeJSON(w, r, &req) {
			d.recordIPFailure(r, now)
			return
		}
		// session_id 必填前置校验（resume-state file_id 判例：decode 后、查表前，
		// 400 类校验先于任何查表与副作用）
		if req.SessionID == "" {
			d.recordIPFailure(r, now)
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "session_id validation failed",
				map[string]any{"fields": []string{"session_id"}})
			return
		}
		rec, ok := partyOr404(w, r, d, req.SessionID, deviceID)
		if !ok {
			return // 404 不计数（candidates/resume-state 同口径）
		}
		// 会话状态门槛（C9 审查 Minor ⑤折入）：candidates.go:207-211 判例同 idiom
		// 四态开关——体检骑 accepted 起四态会话；pending/终态 → 404 同形（与查无/
		// 非当事方同码，不泄露状态面），404 不计数同口径
		switch rec.State {
		case session.StateAccepted, session.StateConnecting, session.StateTransferring, session.StatePaused:
		default:
			writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "session not found", nil)
			return
		}
		// 每设备限流（brief 钉「每设备限流」）：KindReceiver 是 receiver 维窗口
		// 计数（10/60s 全计数），pair accept 与 resume-state 已共享该桶——第三
		// 消费者沿共享预算先例（更保守向：滥用更难非更易）。拒绝出口双维留痕
		//（resume-state recordReceiverFailure 同款）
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
		if !d.RelayOffer.Configured() {
			warnTicketKeyOnce()
			// 业务拒绝记窗（C9 审查 Minor ⑥折入：resume-state 判例——业务拒绝均
			// recordReceiverFailure；key 未配属服务侧缺陷暴露，窗上记该设备失败与
			// GET 面同类暴露更宽的既有口径对齐，本处只对齐判例不扩 GET）
			d.recordReceiverFailure(r, deviceID, now)
			// GET relay-offer 同款：http.Error 纯文本（非 JSON 信封），同 m2relay 字面
			http.Error(w, "ticket key not configured", http.StatusServiceUnavailable)
			return
		}
		// 配额门槛（GET relay-offer 逐字同款：缺省=放行形态，禁零值缺省——R3-F1/B1；
		// EvaluatePair 组合入口唯一调用点，err 已收口 Degraded 放行）
		v := relayquota.Verdict{Allowed: true, Unlimited: true, Left: math.MaxInt64}
		if d.RelayQuota != nil {
			v, _ = d.RelayQuota.EvaluatePair(r.Context(), rec.SenderDeviceID, rec.ReceiverDeviceID, time.Now().UTC())
		}
		if !v.Unlimited && v.Left <= 0 {
			obs.CountRelayQuotaRejection("quota")
			// 业务拒绝记窗（Minor ⑥同上：429 配额尽属归属已确定的业务拒绝——
			// resume-state 判例「业务拒绝均记窗」）
			d.recordReceiverFailure(r, deviceID, now)
			writeError(w, r, http.StatusTooManyRequests, "QUOTA_EXCEEDED",
				"relay quota exceeded for session party", map[string]any{"left": v.Left})
			return
		}
		if v.Degraded {
			// fail-open 放行留痕（R1：PG 抖动不可演变为无观测误伤——GET 面同款）
			obs.CountRelayQuotaRejection("degraded")
		}
		// 伪会话票对：minter 值拷贝仅覆写 TTL（Service 全值/闭包字段无锁，拷贝安全）
		// ——同 Key 派生路径、同 URLs 源、同 Hint，真实会话票 TTL 不动；新伪会话 id
		// 使 sid 与真实会话 sid 天然不同（设计钉死：禁从真实会话 UUID 直铸双票）
		pseudoID, err := newCheckupPseudoSessionID()
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		minter := *d.RelayOffer
		minter.TTL = checkupTicketTTL
		pseudoSID, hostTicket, guestTicket, expiresAt, err := minter.Pair(pseudoID)
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		// relay_urls 同 GET 面源（Service.URLs；OfferPayload :144-147 组装语义逐字：
		// RelayBase 空 → 空 JSON 数组非 null）
		relayURLs := make([]string, 0, 1)
		if minter.URLs.RelayBase != "" {
			relayURLs = append(relayURLs, minter.URLs.RelayBase)
		}
		// 成功留痕先于响应（recordSuccess 判例：计数通道故障不静默放行——限流
		// 窗口计数依赖本次 Record，漏记则每设备限流失效）
		if d.Limiter != nil {
			if err := d.Limiter.Record(r.Context(), ratelimit.KindReceiver, deviceID, true, now); err != nil {
				slog.Error("checkup limiter record failed", "kind", ratelimit.KindReceiver, "err", err)
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
			if !d.recordIPSuccess(w, r, now) {
				return
			}
		}
		// C9B 计量闭合插行（与铸币同请求路径；置于成功留痕后——500 出口不留孤儿行，
		// Pool 由路由挂载门保证在场，router.go checkup 组 mount 前置）。失败 warn 不
		// 阻断主面（relayoffer GET/push 双点 sid_map 落库同款降级语义）——该伪会话
		// 权威上报将走原路径 404→m2relay drop，与真实会话落库失败同构。次序=登记行
		// 先落（第二跳判定面）、伪 sid_map 行后落（第一跳解析面）；session_id 列恒
		// 伪会话 id（禁令：指真实 id 即占 (真实会话,'relay') 幂等槽毁权威计量）
		if err := d.Pool.InsertCheckupRelayOffer(r.Context(), pseudoID, rec.ID, deviceID, expiresAt); err != nil {
			slog.Warn("checkup relay offer insert failed", "session_id", rec.ID, "err", err)
		}
		if err := d.Pool.InsertSIDMap(r.Context(), pseudoSID, pseudoID); err != nil {
			slog.Warn("relay sid map insert failed", "session_id", rec.ID, "err", err)
		}
		obs.CountRelayOffer("minted")
		writeJSON(w, http.StatusOK, checkupRelayOfferResponse{
			RelayURLs:   relayURLs,
			HostTicket:  hostTicket,
			GuestTicket: guestTicket,
		})
	}
}
