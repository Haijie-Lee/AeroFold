package httpapi

import (
	"encoding/json"
	"net/http"
	"time"
)

// healthResponse 形状钉自 API 契约 v1.0 §3.1（.campaign/evidence/m0/u02-api-contract.md:90）：
// {version, time, capabilities}；time = RFC 3339 UTC（契约 §2.4）。
// FR-1.4 的「延迟」由客户端 RTT 测得并展示，响应体不含延迟字段（R-CONTRACT-1 契约优先）。
type healthResponse struct {
	Version      string   `json:"version"`
	Time         string   `json:"time"`
	Capabilities []string `json:"capabilities"`
}

func healthHandler(version string) http.HandlerFunc {
	return func(w http.ResponseWriter, _ *http.Request) {
		writeJSON(w, http.StatusOK, healthResponse{
			Version: version,
			Time:    time.Now().UTC().Format(time.RFC3339),
			// capabilities 随能力上线追加，词表见契约 :90：U-M1-05 §4.3 一次补全
			// 五个已上线值（pair/fixed_key/temp_key 为 U-M1-03 已上线未消费词表值，
			// tus_fallback/diag 为本单元上线；stun/relay 留 U-M1-06）。
			Capabilities: []string{"pair", "fixed_key", "temp_key", "tus_fallback", "diag"},
		})
	}
}

// livenessHandler 供容器 healthcheck 探活（wget --spider），不进契约。
func livenessHandler(w http.ResponseWriter, _ *http.Request) {
	w.WriteHeader(http.StatusOK)
	_, _ = w.Write([]byte("ok"))
}

func writeJSON(w http.ResponseWriter, status int, v any) {
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(v)
}
