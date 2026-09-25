package obs

import (
	"sync"

	"github.com/prometheus/client_golang/prometheus"
)

// 业务三计数器（U-M1-04，plan §3 Q7 + §5 常量段；NFR-2.11 双口径 + Q6 幽灵
// 过滤条数）。默认 registry：NFR-5.2 面板经 /metrics 直接抓取。注册经
// sync.Once 幂等——计数器为包级单例，测试二进制内重复 import/多测试函数触达
// 均恰注册一次，MustRegister 不 panic（plan §10 风险表缓解）。懒注册：首次
// Count* 调用才挂载，未触达的 counter 不出现在 /metrics（无样本即无行，无害）。
var (
	ipv6CandidateSessions = prometheus.NewCounter(prometheus.CounterOpts{
		Name: "aerofold_sessions_ipv6_candidates_total",
		Help: "口径① IPv6 地址可得：首次出现有效 ipv6 候选的会话数（NFR-2.11，Store.Add firstIPv6 触发）",
	})
	ipv6Established = prometheus.NewCounter(prometheus.CounterOpts{
		Name: "aerofold_sessions_ipv6_established_total",
		Help: "口径② 入站实际可达：path_type=ipv6 且 prevPathType 非 ipv6 的上报数（NFR-2.11，R-B3 近似去重）",
	})
	ghostFiltered = prometheus.NewCounter(prometheus.CounterOpts{
		Name: "aerofold_candidates_ghost_filtered_total",
		Help: "被服务端过滤剔除的候选条数（Q6 幽灵地址 + Q11 ipv6_enabled 剔除同口径）",
	})
	metricsOnce sync.Once
)

// diag 两计数器（U-M1-05 Task 1，plan §6 obs 段 + §7 diag Start/Submit 消费）：
// checks 按 profile 分桶、probe_bytes 按 direction 三桶——bytes 为 Add 值而非
// Inc（流量计量 FR-9.11），非 nil 才 Add（零增量不产生样本，懒出首行）。
var (
	diagChecks = prometheus.NewCounterVec(prometheus.CounterOpts{
		Name: "aerofold_diag_checks_total",
		Help: "链路体检发起数（按 profile=quick|standard|deep 分桶，Start 成功 INSERT 后 +1）",
	}, []string{"profile"})
	diagProbeBytes = prometheus.NewCounterVec(prometheus.CounterOpts{
		Name: "aerofold_diag_probe_bytes_total",
		Help: "探针流量字节累计（按 direction=up|down|via_relay 分桶，Submit 各非 nil 才 Add）",
	}, []string{"direction"})
	// relayOffers 中继票 offer 发放计数器（U-M2-03 plan §3.8 简写
	// relay_offers_total，落地带 aerofold_ 前缀与既有业务 counter 同族）：
	// result=minted（成功产出一个角色裁剪载荷）| not_configured（票 key 未配，
	// accept 推送跳过 / GET relay-offer 503）。
	relayOffers = prometheus.NewCounterVec(prometheus.CounterOpts{
		Name: "aerofold_relay_offers_total",
		Help: "中继票 offer 发放数（按 result=minted|not_configured 分桶；accept 推送与 GET relay-offer 共用）",
	}, []string{"result"})
	// wsInbound WS 入站分发计数器（U-M2-03 plan §3.8 简写 ws_inbound_total，
	// 落地带 aerofold_ 前缀与既有业务 counter 同族）：type=注册表注册名（含
	// device.online）|unknown（未注册/解帧失败一律记字面 unknown——不取原始
	// 字符串，防攻击者构造 type 撑爆 label 基数，litmus C8 同源纪律）；
	// result=ok（成功消费：device.online 内联 / 注册闭包内容级成功）|bad（不可
	// 路由/载荷被拒）|slow（每连接令牌桶超限）——每帧恰一次 result 自增（终审
	// P1-1：分发面记可路由性，注册 type 的 ok/bad 归闭包）。
	wsInbound = prometheus.NewCounterVec(prometheus.CounterOpts{
		Name: "aerofold_ws_inbound_total",
		Help: "WS 入站事件分发数（按 type=注册名|unknown 与 result=ok|bad|slow 分桶）",
	}, []string{"type", "result"})
	// stunRequests STUN 观测面请求计数器（U-M2-03 T4 plan §3.8 简写
	// stun_requests_total，落地带 aerofold_ 前缀同族）：result=respond（按
	// Binding 子集产出响应，含 alt=nil 同口回落——U-M2-04 fallback 闸）|drop
	// （非 Binding 报头或限流超限——limited 计入 drop）|malformed（报头合而
	// 结构坏/非 IPv4 源，含 discovery decline）|respond_alt（经备口 socket
	// 发出的行为发现响应，U-M2-04 CHANGE-PORT-lite）。唯一调用点 = stunobs
	// ServeAlt 分流面（T2 起自 Serve 迁入）。
	stunRequests = prometheus.NewCounterVec(prometheus.CounterOpts{
		Name: "aerofold_stun_requests_total",
		Help: "STUN 观测面请求数（按 result=respond|drop|malformed|respond_alt 分桶；限流超限计入 drop；respond_alt=经备口回包）",
	}, []string{"result"})
	// relayQuotaRejections 中继配额门槛计数器（U-M2-06 T2 plan 矩阵「观测三件套」
	// 逐字）：reason=quota（门槛 429 拒——双方任一超额）|degraded（PG 错误
	// fail-open 放行留痕——限额是成本闸非安全闸，拒/放行两向皆可观测）。label
	// 只经调用点字面值进入（C8 闭集纪律同族）。
	relayQuotaRejections = prometheus.NewCounterVec(prometheus.CounterOpts{
		Name: "aerofold_relay_quota_rejections_total",
		Help: "中继配额门槛计数（按 reason=quota|degraded 分桶；429 拒绝记 quota，PG 错误放行记 degraded）",
	}, []string{"reason"})
)

// registerBusinessMetrics 九计数器一次性挂默认 registry（仅经 metricsOnce 达；
// sync.Once 守护 MustRegister——测试内重复触达不 panic，判例同上三计数器）。
func registerBusinessMetrics() {
	prometheus.MustRegister(ipv6CandidateSessions, ipv6Established, ghostFiltered, diagChecks, diagProbeBytes, relayOffers, wsInbound, stunRequests, relayQuotaRejections)
}

// CountIPv6CandidateSession 口径①：首次出现有效 ipv6 候选的会话数 +1（Task 3
// handler 在 Store.Add 返回 firstIPv6=true 时调用）。
func CountIPv6CandidateSession() {
	metricsOnce.Do(registerBusinessMetrics)
	ipv6CandidateSessions.Inc()
}

// CountIPv6Established 口径②：入站实际可达 +1（Task 3 handler 在
// path_type==ipv6 且 prevPathType!="ipv6" 时调用——R-B3）。
func CountIPv6Established() {
	metricsOnce.Do(registerBusinessMetrics)
	ipv6Established.Inc()
}

// CountGhostFiltered 累计被剔候选 n 条（handler 在 Filter 返回 ghost>0 时调用；
// Q11 ipv6_enabled 剔除同口径计数）。
func CountGhostFiltered(n int) {
	metricsOnce.Do(registerBusinessMetrics)
	ghostFiltered.Add(float64(n))
}

// CountChecks 体检发起数 +1（Task 3 handler 在 Start 成功 INSERT 后按 profile 调用
// ——§7 diag Start 时序「obs CountChecks(profile)」落点）。
func CountChecks(profile string) {
	metricsOnce.Do(registerBusinessMetrics)
	diagChecks.WithLabelValues(profile).Inc()
}

// CountProbeBytes 探针流量字节累计（Task 3 handler 在 Submit 的条件 UPDATE 受影响
// 后调用——§7 diag Submit 时序落点）：三 direction 各自仅非 nil 才 Add，nil 表示
// 本次上报未携带该向（零增量不产生样本——计划 §6 注释逐字口径）。
func CountProbeBytes(up, down, viaRelay *int64) {
	metricsOnce.Do(registerBusinessMetrics)
	if up != nil {
		diagProbeBytes.WithLabelValues("up").Add(float64(*up))
	}
	if down != nil {
		diagProbeBytes.WithLabelValues("down").Add(float64(*down))
	}
	if viaRelay != nil {
		diagProbeBytes.WithLabelValues("via_relay").Add(float64(*viaRelay))
	}
}

// CountRelayOffer 中继票 offer 发放计数（U-M2-03 §3.8）：accept 推送与 GET
// relay-offer 每成功产出一个角色裁剪载荷记 minted；票 key 未配（推送跳过 /
// GET 503）记 not_configured。label 只经调用点两处字面值进入（litmus C8 防
// 基数膨胀同源纪律）。
func CountRelayOffer(result string) {
	metricsOnce.Do(registerBusinessMetrics)
	relayOffers.WithLabelValues(result).Inc()
}

// CountWSInbound WS 入站分发计数（U-M2-03 §3.8；唯一调用点 = httpapi ws.go
// 分发面与 candidates.go candidatesInboundHandler 注册闭包——每帧恰一处
// result 自增）：typ 只允许注册表闭集值（注册名 / device.online）或
// 字面 unknown——线上原始 type 字符串未经注册闸禁入 label（C8 纪律）；
// result ∈ ok|bad|slow。
func CountWSInbound(typ, result string) {
	metricsOnce.Do(registerBusinessMetrics)
	wsInbound.WithLabelValues(typ, result).Inc()
}

// CountSTUNRequest STUN 观测面请求计数（U-M2-03 §3.8；唯一调用点 = stunobs
// ServeAlt 分流面——U-M2-04 T2 起自 Serve 迁入）：result ∈
// respond|drop|malformed|respond_alt，label 只经该闭集字面值进入（C8 纪律
// 同上）。
func CountSTUNRequest(result string) {
	metricsOnce.Do(registerBusinessMetrics)
	stunRequests.WithLabelValues(result).Inc()
}

// CountRelayQuotaRejection 中继配额门槛计数（U-M2-06 T2；唯一调用点 =
// relayOfferHandler 门槛分支）：reason ∈ quota|degraded 闭集字面值——quota=
// 超额 429 拒，degraded=PG 错误 fail-open 放行留痕（C8 纪律同上）。
func CountRelayQuotaRejection(reason string) {
	metricsOnce.Do(registerBusinessMetrics)
	relayQuotaRejections.WithLabelValues(reason).Inc()
}
