package httpapi

// internal relay-usage 权威计量上报端点（SEC-05 Task 4；SEC-S4 权威计量通道 srv 侧
// 收口，契约 §3.10 逐字）：m2relay → srv 服务间内部面——Bearer 报告 token 鉴权
// （env AEROFOLD_RELAY_REPORT_TOKEN，恒时比较防时序侧信道），不挂 auth.Middleware
// （设备 JWT 面之外）。token 未配置 → 路由不注册（router.go 装配门）= 同路径恒 404
// ——端点存在性即密钥配置状态（负空间语义，契约 §3.10）。本面非客户端契约。
//
// 校验链（序不可换——R-I3 同源排序纪律）：token 401 → 解码 400（decodeJSON 内置
// 1MiB MaxBytesReader，SEC-02 形态，禁二次包裹）→ bytes_total≤0 400 →
// LookupSIDMap 404 → checkup 分支（C9B：伪会话登记命中 → 记 (伪会话 id,'checkup')
// 独立幂等槽归 requester，跳过 GetParties）→ GetParties 404（同码不泄露缺失阶段）
// → RecordAuthoritative（replace 语义，防双计——SEC-S4 核心）→ 200
// {"recorded":<bool>}。PG 非查无错误如实 503——上报面不做 fail-open 假 200
//（relayusage.go 同口径）。

import (
	"crypto/subtle"
	"errors"
	"net/http"
	"strings"
	"time"

	"github.com/jackc/pgx/v5"
)

// internalRelayUsageRequest 请求体（契约 §3.10 键名逐字）。
type internalRelayUsageRequest struct {
	SID        string `json:"sid"`
	BytesTotal int64  `json:"bytes_total"`
}

// internalRelayUsageResponse 响应体（recorded=false = 权威事件幂等重放吸收——
// 上报语义是「通知」非「创建资源」→ 200 非 409，relayusage.go 同裁定）。
type internalRelayUsageResponse struct {
	Recorded bool `json:"recorded"`
}

// internalRelayUsageHandler POST /api/v1/internal/relay-usage（挂载门控见
// router.go：token 空或依赖缺席 = 不注册）。
func internalRelayUsageHandler(d sessionDeps, token string) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		// Bearer 读法契约逐字；got 与 token 恒时比较（长度不等返回 0 = 拒）——
		// 防时序侧信道（brief 步骤 1 逐字），不经任何提前短路的非常时比较
		got := strings.TrimPrefix(r.Header.Get("Authorization"), "Bearer ")
		if subtle.ConstantTimeCompare([]byte(got), []byte(token)) != 1 {
			writeError(w, r, http.StatusUnauthorized, "AUTH_FAILED", "relay report token invalid", nil)
			return
		}
		var req internalRelayUsageRequest
		if !decodeJSON(w, r, &req) {
			return
		}
		if req.BytesTotal <= 0 {
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "bytes_total must be positive", nil)
			return
		}
		// sid→session 反查（SEC-S5 srv 侧唯一解析面）；查无映射与会话行缺席同归
		// 404 SESSION_NOT_FOUND——不泄露缺失阶段，m2relay 侧可经 GET relay-offer
		// 重取自愈（幂等重铸同 sid）
		sessionID, err := d.Pool.LookupSIDMap(r.Context(), req.SID)
		if err != nil {
			if errors.Is(err, pgx.ErrNoRows) {
				writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "unknown relay session", nil)
				return
			}
			writeError(w, r, http.StatusServiceUnavailable, "INTERNAL_ERROR", "relay usage ledger unavailable", nil)
			return
		}
		// C9B checkup 分支：第一跳命中且伪会话登记命中（TTL 内）→ 权威计量改记
		// (伪会话 id,'checkup') 独立幂等槽、月账归 requester 设备，跳过 GetParties
		//（伪会话 id 非真实会话，原路必 404；与真实 (真实会话,'relay') 槽物理隔离）。
		// reporter='checkup' 扩 0005 闭集（'host'|'guest'|'diag'|'relay'|'checkup'，
		// kind 维度单列=看板可分，FR-9.11）；Record 复用事件+月账同事务幂等双保险。
		// 配额口径裁定（C9B 首跑核实）：事件入账制——checkup 字节入 requester 月配额
		// 池，mint 侧仅 EvaluatePair 判定无预扣（既有 offer 消费面同构，防体检旁路）。
		// 未命中新表 = 原路径零变（真实会话解析链不动）。
		if requesterID, lookupErr := d.Pool.LookupCheckupRelayOffer(r.Context(), sessionID, time.Now().UTC()); lookupErr == nil {
			recorded, recordErr := d.RelayQuota.Record(r.Context(), requesterID, sessionID, "checkup", req.BytesTotal, time.Now().UTC())
			if recordErr != nil {
				// 上报路径如实 503（账未落，m2relay 可重试——原路径同口径）
				writeError(w, r, http.StatusServiceUnavailable, "INTERNAL_ERROR", "relay usage ledger unavailable", nil)
				return
			}
			writeJSON(w, http.StatusOK, internalRelayUsageResponse{Recorded: recorded})
			return
		} else if !errors.Is(lookupErr, pgx.ErrNoRows) {
			writeError(w, r, http.StatusServiceUnavailable, "INTERNAL_ERROR", "relay usage ledger unavailable", nil)
			return
		}
		// sender = 权威计量归账设备（m2relay 上报方固定为 'relay'，月账修正量 =
		// 权威字节 − host 自报，replace 语义在 Service 内收口）
		sender, _, err := d.Sessions.GetParties(r.Context(), sessionID)
		if err != nil {
			if errors.Is(err, pgx.ErrNoRows) {
				writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "unknown relay session", nil)
				return
			}
			writeError(w, r, http.StatusServiceUnavailable, "INTERNAL_ERROR", "relay usage ledger unavailable", nil)
			return
		}
		recorded, err := d.RelayQuota.RecordAuthoritative(r.Context(), sender, sessionID, req.BytesTotal, time.Now().UTC())
		if err != nil {
			// 上报路径如实 503（账未落，m2relay 可重试——fail-open 只保护判定路径）
			writeError(w, r, http.StatusServiceUnavailable, "INTERNAL_ERROR", "relay usage ledger unavailable", nil)
			return
		}
		writeJSON(w, http.StatusOK, internalRelayUsageResponse{Recorded: recorded})
	}
}
