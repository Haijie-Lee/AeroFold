package httpapi

// diag 体检信令端点（U-M1-05 Task 3 ②；plan §4.2 端点表 + §7 diag 三时序逐字）：
// POST /api/v1/diag/checks（Q5 双语义：body 无 check_id = 发起→201、带 check_id =
// 结果上报→200）、GET /api/v1/diag/checks/{id}（快照）、GET /api/v1/diag/policy。
// 错误码字面值严格取契约 §2.2 表 16 码（R-CONTRACT-1）：VALIDATION_FAILED/400、
// SESSION_NOT_FOUND/404、SESSION_STATE_CONFLICT/409、RATE_LIMITED/429、
// QUOTA_EXCEEDED/429、INTERNAL_ERROR/500——无私造码。
// 限流 = POST IP 维 Check 前置（先于双分支 decode）+ ip 维全计数 Record
//（拒绝/400/409/429 Record(false)、404 不计、成功 Record(true)——Q11，candidates.go
// 判例逐字）；GET 不限流（既有口径）。格式/闭集/上界校验归本包（diag 包只承接
// 已校验值）；nat_type 五值/bottleneck 五值/recommended_path 五值闭集 = SRS 列注释
// 逐字（与 0004 DDL CHECK 同源）。

import (
	"encoding/json"
	"errors"
	"log/slog"
	"net/http"
	"regexp"
	"strconv"
	"strings"
	"time"

	"github.com/go-chi/chi/v5"
	"github.com/jackc/pgx/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/diag"
	"github.com/Haijie-Lee/AeroFold/server/internal/obs"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// diagDeps diag 端点聚合注入（sessionDeps 判例同构）：Pool 供 peer_device_id 引用
// 存在性校验（Q16）；Limiter 仅 POST 双语义消费，nil 跳过（A3 容忍——单测环境不装配）。
type diagDeps struct {
	Diag    *diag.Service
	Pool    *store.Pool
	Limiter *ratelimit.Limiter
}

// diagProfile 闭集 = 契约 §3.9 三值（Q8；DDL CHECK 同源）。
var diagProfile = map[string]bool{"quick": true, "standard": true, "deep": true}

// nat_type/bottleneck/recommended_path 三闭集（SRS :1931/:1946/:1947 列注释逐字；
// 非空才校验——空串 = 不更新该列，部分上报合法）。
var (
	diagNATType = map[string]bool{"nat1": true, "nat2": true, "nat3": true, "nat4": true, "unknown": true}
	diagBottle  = map[string]bool{"uplink": true, "qos_throttle": true, "downlink": true, "disk": true, "none": true}
	diagRecPath = map[string]bool{"lan": true, "ipv4_punch": true, "tcp_punch": true, "ipv6": true, "relay": true}
)

// diagUUIDRe check_id UUID 格式哨兵（36 字符带连字符）：列型 UUID，畸形串直查
// pgx 语法错炸 500——先格式后落查询（plan §4.2 校验行）。
var diagUUIDRe = regexp.MustCompile(`^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$`)

// diagChecksRequest POST /diag/checks 双语义统一请求体（§4.2 逐字键名）：CheckID
// 空 = 发起分支、非空 = 上报分支（Q5）。mbps 以 *string 承接十进制串（pathHandler
// 判例口径）；probe_bytes 三值指针承「nil = 不更新」三态（防分段上报清零）；
// PathResults 原始字节直承（nil/空 = 不更新，非空须合法 JSON）。
type diagChecksRequest struct {
	CheckID string `json:"check_id"`
	// 发起分支（Q5/Q16）
	Profile              string `json:"profile"`
	IncludeRelayBaseline bool   `json:"include_relay_baseline"`
	PeerDeviceID         string `json:"peer_device_id"`
	// 上报分支（Q5 上报面）
	NATType              string            `json:"nat_type"`
	CGNAT                *bool             `json:"cgnat"`
	MultiLayerNAT        *bool             `json:"multi_layer_nat"`
	UDPOutbound          *bool             `json:"udp_outbound"`
	IPv6Present          *bool             `json:"ipv6_present"`
	IPv6InboundReachable *bool             `json:"ipv6_inbound_reachable"`
	UplinkMbps           *string           `json:"uplink_mbps"`
	DownlinkMbps         *string           `json:"downlink_mbps"`
	ProbeBytes           diagProbeBytesReq `json:"probe_bytes"`
	PathResults          json.RawMessage   `json:"path_results"`
	Bottleneck           string            `json:"bottleneck"`
	RecommendedPath      string            `json:"recommended_path"`
}

// diagProbeBytesReq probe_bytes 嵌套对象（§4.2 逐字三键；任一 < 0 → 400——负值可
// 冲抵 24h 累计绕配额）。
type diagProbeBytesReq struct {
	Up       *int64 `json:"up"`
	Down     *int64 `json:"down"`
	ViaRelay *int64 `json:"via_relay"`
}

// diagProbeBytesResp probe_bytes 响应投影（§4.2 GET 快照逐字三键；*int64 直承——
// 三列 NOT NULL DEFAULT 0，读出恒非 nil）。
type diagProbeBytesResp struct {
	Up       *int64 `json:"up"`
	Down     *int64 `json:"down"`
	ViaRelay *int64 `json:"via_relay"`
}

// diagStartResponse 发起响应（§4.2 逐字四键）。
type diagStartResponse struct {
	CheckID     string `json:"check_id"`
	EstBytes    int64  `json:"est_bytes"`
	EstSeconds  int    `json:"est_seconds"`
	NeedConfirm bool   `json:"need_confirm"`
}

// diagSnapshotResponse GET 快照响应（§4.2 逐字：mbps/结论可空指针 → JSON null，
// in_progress 态常态呈现）；nat_type 末位补列（U-M2-04 T5，契约 §3.9 MINOR——
// nil → JSON null，与 recommended_path 同形）。
type diagSnapshotResponse struct {
	CheckID         string             `json:"check_id"`
	Status          string             `json:"status"`
	RecommendedPath *string            `json:"recommended_path"`
	Bottleneck      *string            `json:"bottleneck"`
	UplinkMbps      *string            `json:"uplink_mbps"`
	DownlinkMbps    *string            `json:"downlink_mbps"`
	EstSeconds      int                `json:"est_seconds"`
	ProbeBytes      diagProbeBytesResp `json:"probe_bytes"`
	NATType         *string            `json:"nat_type"`
}

// diagPolicyResponse GET policy 响应（§4.2 逐字四键——含 A6 补的 relay_baseline_default）。
type diagPolicyResponse struct {
	DefaultProfile          string `json:"default_profile"`
	RelayBaselineDefault    bool   `json:"relay_baseline_default"`
	RelayQuotaBytes         int64  `json:"relay_quota_bytes"`
	CellularConfirmRequired bool   `json:"cellular_confirm_required"`
}

// validateMbps Q15 上界校验（KI-015 消费义务——NUMERIC(8,2) 列精度内守卫）：
// ParseFloat 解析 + 解析值 ≤ 999999.99（10^6-0.01）且小数位 ≤ 2。"999999.995"
// 过 ParseFloat 且 < 10^6 但舍入溢出——小数位判定兜住；负值拒（pathHandler 判例：
// 实测吞吐无负值，负向 400 防脏列）。归一 = TrimSpace 原串（校验通过后原串写库，
// diag.Submit 侧 ParseFloat 还原写 NUMERIC——规避浮点精度）。
func validateMbps(s string) (string, bool) {
	t := strings.TrimSpace(s)
	if t == "" {
		return "", false
	}
	// 小数位 ≤ 2 先于数值判定（值可比对受 float 舍入干扰，位数为字符串精确判定）
	if dot := strings.IndexByte(t, '.'); dot >= 0 && len(t)-dot-1 > 2 {
		return "", false
	}
	f, err := strconv.ParseFloat(t, 64)
	if err != nil {
		return "", false
	}
	// NaN 过 ParseFloat 且与任何值比较均 false → 上一版 `f < 0 || f > 上界` 双边界
	// 短路放行；取反区间判定后 NaN 落 !(...) 捕获（FR-1 终审修复）
	if !(f >= 0 && f <= 999999.99) {
		return "", false
	}
	return t, true
}

// postDiagChecksHandler POST /api/v1/diag/checks（§7 diag Start/Submit 双时序）：
// IP Check 前置（双分支共用——先于 decode）→ decode → 按 check_id 有无分叉。
func postDiagChecksHandler(d diagDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		now := time.Now().UTC()
		// IP 维 Check 前置（Q11/R-I7；429 拒绝本身也是失败出口 → Record(IP,false)
		//——candidates.go 判例逐字，先于双分支 decode）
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
		var req diagChecksRequest
		if !decodeJSON(w, r, &req) {
			d.recordIPFailure(r, now)
			return
		}
		if req.CheckID == "" {
			d.diagStartBranch(w, r, deviceID, &req, now)
			return
		}
		d.diagSubmitBranch(w, r, deviceID, &req, now)
	}
}

// diagStartBranch 发起半段（§7 diag Start）：profile 闭集 + peer_device_id 非空
// （400）→ peer 存在性（Q16，400）→ diag.Start → CountChecks → Record(true) → 201。
func (d diagDeps) diagStartBranch(w http.ResponseWriter, r *http.Request, deviceID string, req *diagChecksRequest, now time.Time) {
	if !diagProfile[req.Profile] {
		d.recordIPFailure(r, now)
		writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "profile validation failed",
			map[string]any{"fields": []string{"profile"}})
		return
	}
	if req.PeerDeviceID == "" {
		d.recordIPFailure(r, now)
		writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "peer_device_id is required",
			map[string]any{"fields": []string{"peer_device_id"}})
		return
	}
	// Q16 引用存在性：link_checks.peer_device_id NOT NULL FK，值不存在会炸 500——
	// 先查后插（400 面）
	var one int
	if err := d.Pool.QueryRow(r.Context(),
		`SELECT 1 FROM devices WHERE device_id = $1`, req.PeerDeviceID).Scan(&one); err != nil {
		if errors.Is(err, pgx.ErrNoRows) {
			d.recordIPFailure(r, now)
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "peer_device_id does not exist",
				map[string]any{"fields": []string{"peer_device_id"}})
			return
		}
		writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
		return
	}
	res, err := d.Diag.Start(r.Context(), deviceID, diag.StartInput{
		Profile:              req.Profile,
		IncludeRelayBaseline: req.IncludeRelayBaseline,
		PeerDeviceID:         req.PeerDeviceID,
	}, now)
	if err != nil {
		writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
		return
	}
	obs.CountChecks(req.Profile)
	// 成功 Record（R-I7；计数通道故障不静默放行——candidates 判例同口径）
	if !d.recordIPSuccess(w, r, now) {
		return
	}
	writeJSON(w, http.StatusCreated, diagStartResponse{
		CheckID:     res.CheckID,
		EstBytes:    res.EstBytes,
		EstSeconds:  res.EstSeconds,
		NeedConfirm: res.NeedConfirm,
	})
}

// diagSubmitBranch 上报半段（§7 diag Submit + 审查门 F2 裁定序，2026-09-22）：
// ① check_id UUID 格式（畸形 400——归属查询的前提，恒最前）→ ② 行归属预检
// （ErrNotFound → 404 不计——资源不存在时字段对错无意义，且不向无权方泄露校验行为）
// → ③ completed 谓词预检（409 Record(false)）→ ④ 字段校验归一（首个违例字段报告
// ——pathHandler badField 判例）→ diag.Submit（事务内权威复检 ②③ 与配额；竞态窗口
// 的 ErrNotFound/ErrConflict 按同面映射）→ CountProbeBytes → Record(true) → 200 {}。
// 预检 SQL 谓词与 diag.Submit 的 UPDATE WHERE / §4.2 completed 统一谓词同式。
func (d diagDeps) diagSubmitBranch(w http.ResponseWriter, r *http.Request, deviceID string, req *diagChecksRequest, now time.Time) {
	if !diagUUIDRe.MatchString(req.CheckID) {
		d.recordIPFailure(r, now)
		writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "check_id validation failed",
			map[string]any{"fields": []string{"check_id"}})
		return
	}
	// ②③ 归属 + completed 预检（单查双面：行缺失 → ErrNoRows；四测量结论列全
	// NULL = in_progress，任一非 NULL → 409）
	var inProgress bool
	if err := d.Pool.QueryRow(r.Context(),
		`SELECT uplink_mbps IS NULL AND downlink_mbps IS NULL AND bottleneck IS NULL AND recommended_path IS NULL
		   FROM link_checks WHERE check_id = $1 AND device_id = $2`,
		req.CheckID, deviceID).Scan(&inProgress); err != nil {
		if errors.Is(err, pgx.ErrNoRows) {
			// 404 不计（审查门 F1：不计 = 不 Record 限流计数，响应照写）
			writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "check not found", nil)
			return
		}
		writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
		return
	}
	if !inProgress {
		d.recordIPFailure(r, now)
		writeError(w, r, http.StatusConflict, "SESSION_STATE_CONFLICT", "check already completed", nil)
		return
	}
	// ④ 校验归一（§4.2 校验行逐序）：闭集字段空串 = 不更新；mbps 过 Q15 后原串传递；
	// probe_bytes 任一负值拒；path_results 省略/null/空 = 不更新，非空须合法 JSON
	badField := ""
	var uplink, downlink *string
	switch {
	case req.NATType != "" && !diagNATType[req.NATType]:
		badField = "nat_type"
	case req.UplinkMbps != nil:
		s, ok := validateMbps(*req.UplinkMbps)
		if !ok {
			badField = "uplink_mbps"
		} else {
			uplink = &s
		}
	}
	if badField == "" && req.DownlinkMbps != nil {
		s, ok := validateMbps(*req.DownlinkMbps)
		if !ok {
			badField = "downlink_mbps"
		} else {
			downlink = &s
		}
	}
	if badField == "" {
		for _, v := range []*int64{req.ProbeBytes.Up, req.ProbeBytes.Down, req.ProbeBytes.ViaRelay} {
			if v != nil && *v < 0 {
				badField = "probe_bytes"
				break
			}
		}
	}
	if badField == "" && req.Bottleneck != "" && !diagBottle[req.Bottleneck] {
		badField = "bottleneck"
	}
	if badField == "" && req.RecommendedPath != "" && !diagRecPath[req.RecommendedPath] {
		badField = "recommended_path"
	}
	var pathResults json.RawMessage
	if badField == "" && len(req.PathResults) > 0 && string(req.PathResults) != "null" {
		if !json.Valid(req.PathResults) {
			badField = "path_results"
		} else {
			pathResults = req.PathResults
		}
	}
	if badField != "" {
		d.recordIPFailure(r, now)
		writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "check report validation failed",
			map[string]any{"fields": []string{badField}})
		return
	}
	err := d.Diag.Submit(r.Context(), deviceID, diag.SubmitInput{
		CheckID:              req.CheckID,
		NATType:              req.NATType,
		CGNAT:                req.CGNAT,
		MultiLayerNAT:        req.MultiLayerNAT,
		UDPOutbound:          req.UDPOutbound,
		IPv6Present:          req.IPv6Present,
		IPv6InboundReachable: req.IPv6InboundReachable,
		UplinkMbps:           uplink,
		DownlinkMbps:         downlink,
		ProbeBytesUp:         req.ProbeBytes.Up,
		ProbeBytesDown:       req.ProbeBytes.Down,
		ProbeBytesViaRelay:   req.ProbeBytes.ViaRelay,
		PathResults:          pathResults,
		Bottleneck:           req.Bottleneck,
		RecommendedPath:      req.RecommendedPath,
	}, now)
	if errors.Is(err, diag.ErrNotFound) {
		// 事务内权威复检的竞态败者（预检后行消失/归属变动）：响应照写——
		// 404 不计指不 Record 限流计数，非不写响应（审查门 F1）
		writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "check not found", nil)
		return
	}
	if errors.Is(err, diag.ErrConflict) {
		d.recordIPFailure(r, now)
		writeError(w, r, http.StatusConflict, "SESSION_STATE_CONFLICT", "check already completed", nil)
		return
	}
	if errors.Is(err, diag.ErrQuotaExceeded) {
		// Q9 配额拒绝不落表；429 码面 RATE_LIMITED 区分（同码不同 code 字面值）
		d.recordIPFailure(r, now)
		writeError(w, r, http.StatusTooManyRequests, "QUOTA_EXCEEDED", "relay probe quota exceeded", nil)
		return
	}
	if err != nil {
		writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
		return
	}
	// obs 计量三 direction 各自仅非 nil 才 Add（零增量不产生样本——obs 契约）
	obs.CountProbeBytes(req.ProbeBytes.Up, req.ProbeBytes.Down, req.ProbeBytes.ViaRelay)
	if !d.recordIPSuccess(w, r, now) {
		return
	}
	writeJSON(w, http.StatusOK, struct{}{})
}

// getDiagCheckHandler GET /api/v1/diag/checks/{id}（§7 diag Snapshot——只读不限流）：
// check_id 畸形 400（同发起校验）→ Snapshot（本设备专属，ErrNotFound → 404）→ 200。
func getDiagCheckHandler(d diagDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		deviceID, ok := authedDeviceID(w, r)
		if !ok {
			return
		}
		checkID := chi.URLParam(r, "id")
		if !diagUUIDRe.MatchString(checkID) {
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "check_id validation failed",
				map[string]any{"fields": []string{"check_id"}})
			return
		}
		sn, err := d.Diag.Snapshot(r.Context(), checkID, deviceID)
		if errors.Is(err, diag.ErrNotFound) {
			writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "check not found", nil)
			return
		}
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		writeJSON(w, http.StatusOK, diagSnapshotResponse{
			CheckID:         sn.CheckID,
			Status:          sn.Status,
			RecommendedPath: sn.RecommendedPath,
			Bottleneck:      sn.Bottleneck,
			UplinkMbps:      sn.UplinkMbps,
			DownlinkMbps:    sn.DownlinkMbps,
			EstSeconds:      sn.EstSeconds,
			ProbeBytes: diagProbeBytesResp{
				Up:       sn.ProbeBytesUp,
				Down:     sn.ProbeBytesDown,
				ViaRelay: sn.ProbeBytesViaRelay,
			},
			NATType: sn.NATType,
		})
	}
}

// getDiagPolicyHandler GET /api/v1/diag/policy（§5 常量纯函数投影，只读不限流）。
func getDiagPolicyHandler(d diagDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		if _, ok := authedDeviceID(w, r); !ok {
			return
		}
		p := diag.DefaultPolicy()
		writeJSON(w, http.StatusOK, diagPolicyResponse{
			DefaultProfile:          p.DefaultProfile,
			RelayBaselineDefault:    p.RelayBaselineDefault,
			RelayQuotaBytes:         p.RelayQuotaBytes,
			CellularConfirmRequired: p.CellularConfirmRequired,
		})
	}
}

// ---- 限流留痕助手（diagDeps 版；sessionDeps 同名方法同口径——聚合各自带份） ----

// recordIPSuccess diag POST 端点的 IP 维成功留痕：Record 先于成功响应，计数通道
// 故障不静默放行（→500）。
func (d diagDeps) recordIPSuccess(w http.ResponseWriter, r *http.Request, now time.Time) bool {
	if d.Limiter == nil {
		return true
	}
	if err := d.Limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), true, now); err != nil {
		slog.Error("diag limiter record failed", "kind", ratelimit.KindIP, "err", err)
		writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
		return false
	}
	return true
}

// recordIPFailure IP 维失败留痕（decode 400 / Check 拒绝 / 业务 400·409·429 出口
// 共用）；留痕失败降级为日志：拒绝判定已成立，不因计数通道故障改写业务响应。
func (d diagDeps) recordIPFailure(r *http.Request, now time.Time) {
	if d.Limiter == nil {
		return
	}
	if err := d.Limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), false, now); err != nil {
		slog.Error("diag limiter record failed", "kind", ratelimit.KindIP, "err", err)
	}
}
