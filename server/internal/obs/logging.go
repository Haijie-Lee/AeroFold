// Package obs 提供可观测基线（NFR-5.2）：结构化日志与 Prometheus 指标。
package obs

import (
	"io"
	"log/slog"
	"os"
)

// NewLogger 返回 JSON slog，输出到 w。容器环境的稳定输出通道是 stdout，
// 由 Docker 日志驱动收集（NFR-5.2 结构化日志）。
func NewLogger(w io.Writer) *slog.Logger {
	return slog.New(slog.NewJSONHandler(w, &slog.HandlerOptions{Level: slog.LevelInfo}))
}

// InitLogging 把默认 slog 设为 JSON → stdout。
func InitLogging() {
	slog.SetDefault(NewLogger(os.Stdout))
}
