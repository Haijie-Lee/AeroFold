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

// registerBusinessMetrics 三计数器一次性挂默认 registry（仅经 metricsOnce 达）。
func registerBusinessMetrics() {
	prometheus.MustRegister(ipv6CandidateSessions, ipv6Established, ghostFiltered)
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
