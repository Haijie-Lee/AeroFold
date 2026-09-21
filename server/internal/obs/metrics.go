package obs

import (
	"net/http"

	"github.com/prometheus/client_golang/prometheus/promhttp"
)

// MetricsHandler 暴露 Prometheus 指标（NFR-5.2）。默认 registry：
// go_*/process_* 运行时指标开箱即得；业务指标（会话数、中继占比等）由后续单元注册。
func MetricsHandler() http.Handler {
	return promhttp.Handler()
}
