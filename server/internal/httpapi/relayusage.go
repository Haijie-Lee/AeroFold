package httpapi

// relay-usage 上报与余量两端点（U-M2-06 T1；契约 §3.6 端点表两行 + plan 矩阵
// 「上报端点」节逐字）：
//   - POST /api/v1/sessions/{id}/relay-usage 上报本端中继用量：校验链 = auth →
//     session.Get 当事方 404 → reporter 闭集 400 → reporter==调用方会话角色 400
//    （R1-B4 防代报多算）→ bytes>0 400 → Record；同会话同报告方重放 = 幂等吸收
//     200 {"recorded":false}（上报语义是「通知」非「创建资源」→ 200 非 409）；
//   - GET 同路径当事方余量查询：used/quota_bytes 字段直出、禁 used+left 反推
//    （R1-F8/R3-F3：unlimited 时 left=MaxInt64 反推必溢出）；quota=0 →
//     unlimited:true；PG 不可用 → 503 如实错误面——查询路径不做 fail-open 假 200
//    （R1-F13）。
//
// 错误码字面值严格取契约 §2.2 词表（VALIDATION_FAILED/INTERNAL_ERROR——plan 矩阵
// 「BAD_REQUEST」为先例形态词，以 contract-v1.md §2.2 词表为准）；503 搀
// INTERNAL_ERROR 码 = 契约端点表行逐字。上报路径不做 fail-open：PG 不可用 → 账未
// 落 503，客户端可重试（幂等重放吸收）。鉴权由路由装配处 auth.Middleware 承载。

import (
	"fmt"
	"log/slog"
	"net/http"
	"time"

	"github.com/go-chi/chi/v5"
)

// relayUsageReportRequest POST relay-usage 请求体（契约端点表逐字键名）。
type relayUsageReportRequest struct {
	Reporter string `json:"reporter"`
	Bytes    int64  `json:"bytes"`
}

// relayUsageReportResponse POST 响应（契约端点表逐字：recorded + left 两键恒在
// ——幂等重放同形，仅 recorded=false）。left=上报方当月余量。
type relayUsageReportResponse struct {
	Recorded bool  `json:"recorded"`
	Left     int64 `json:"left"`
}

// relayUsageResponse GET 响应（契约端点表逐字四键；quota_bytes/used 直出禁反推）。
type relayUsageResponse struct {
	QuotaBytes int64 `json:"quota_bytes"`
	Used       int64 `json:"used"`
	Left       int64 `json:"left"`
	Unlimited  bool  `json:"unlimited"`
}

// relayUsageReportHandler POST /api/v1/sessions/{id}/relay-usage（校验链矩阵逐字
// ——链序不可换：400 类校验全在当事方 404 之后、Record 副作用之前，R-I3 同源
// 排序纪律）。
func relayUsageReportHandler(d sessionDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		var req relayUsageReportRequest
		if !decodeJSON(w, r, &req) {
			return
		}
		rec, ok := partyOr404(w, r, d, chi.URLParam(r, "id"), deviceID)
		if !ok {
			return
		}
		// reporter 闭集（0005 列注释 host|guest|diag 中 REST 上报面只收前两者——
		// diag 由 diag.Submit 服务端内部并账，不经本端点）
		if req.Reporter != "host" && req.Reporter != "guest" {
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "reporter must be host or guest", nil)
			return
		}
		// reporter==调用方会话角色（R1-B4）：sender 只能报 host、receiver 只能报
		// guest——防 guest 虚报 host 名义字节多算对方；映射复用 relayRoleOf 单源
		//（session.Get 双列谓词判定：deviceID==receiver → guest，else host）
		if req.Reporter != relayRoleOf(rec, deviceID) {
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "reporter does not match caller session role", nil)
			return
		}
		if req.Bytes <= 0 {
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "bytes must be positive", nil)
			return
		}
		now := time.Now().UTC()
		// 权威计量取代闸（SEC-05 Task 4；SEC-S4 防双计核心）：权威事件已在 →
		// 自报不入账（权威值取代非叠加），月账不变。响应形状零变更（recorded/left
		// 两键恒在，仅取值路径——brief 步骤 2 逐字）。查询错误走原 Record 路径
		//（fail-open 同包纪律：查询错不吞自报——fail-open 只保护判定路径，此处
		// 是记账前置查询）
		if ab, exists, err := d.RelayQuota.AuthoritativeBytes(r.Context(), rec.ID); err == nil && exists {
			// rec.ID 截 8 = G3 脱敏纪律（键名 sid 沿 brief 消息字面，值挂会话 id
			// ——本面仅见会话 id，sid 从未到达客户端上报面）
			slog.Warn(fmt.Sprintf("relay usage superseded sid=%.8s reported=%d authoritative=%d", rec.ID, req.Bytes, ab))
			_, left, _, rErr := d.RelayQuota.Remaining(r.Context(), deviceID, now)
			if rErr != nil {
				// 账未被写而余量读失败：与主路径同款 503 单一错误出口（重试安全
				// ——重放仍命中取代闸）
				writeError(w, r, http.StatusServiceUnavailable, "INTERNAL_ERROR", "relay usage ledger unavailable", nil)
				return
			}
			writeJSON(w, http.StatusOK, relayUsageReportResponse{Recorded: false, Left: left})
			return
		}
		recorded, err := d.RelayQuota.Record(r.Context(), deviceID, rec.ID, req.Reporter, req.Bytes, now)
		if err != nil {
			// 上报路径如实 503（账未落，客户端可重试——fail-open 只保护判定路径）
			writeError(w, r, http.StatusServiceUnavailable, "INTERNAL_ERROR", "relay usage ledger unavailable", nil)
			return
		}
		// left 取上报后当月余量（非入参回显）；账已落而余量读失败仍 503——重试
		// 安全（幂等键吸收重复上报，recorded:false 兜底），错误面单一出口
		_, left, _, rErr := d.RelayQuota.Remaining(r.Context(), deviceID, now)
		if rErr != nil {
			writeError(w, r, http.StatusServiceUnavailable, "INTERNAL_ERROR", "relay usage ledger unavailable", nil)
			return
		}
		writeJSON(w, http.StatusOK, relayUsageReportResponse{Recorded: recorded, Left: left})
	}
}

// relayUsageQueryHandler GET /api/v1/sessions/{id}/relay-usage（当事方余量查询）：
// used=Remaining 的 used 账面直出、quota_bytes=QuotaBytes 字段直出——两者禁
// used+left 反推（unlimited 时 left=MaxInt64 反推溢出，R1-F8 同款陷阱堵全）。
// 查询路径不做 fail-open 假 200：PG 不可用 503 如实错误面（R1-F13）。
func relayUsageQueryHandler(d sessionDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		if _, ok := partyOr404(w, r, d, chi.URLParam(r, "id"), deviceID); !ok {
			return
		}
		used, left, unlimited, err := d.RelayQuota.Remaining(r.Context(), deviceID, time.Now().UTC())
		if err != nil {
			writeError(w, r, http.StatusServiceUnavailable, "INTERNAL_ERROR", "relay usage ledger unavailable", nil)
			return
		}
		writeJSON(w, http.StatusOK, relayUsageResponse{
			QuotaBytes: d.RelayQuota.QuotaBytes,
			Used:       used,
			Left:       left,
			Unlimited:  unlimited,
		})
	}
}
