package main

import (
	"context"
	"errors"
	"flag"
	"log/slog"
	"net/http"
	"os"
	"os/signal"
	"syscall"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/httpapi"
	"github.com/Haijie-Lee/AeroFold/server/internal/obs"
)

// version 由构建注入：go build -ldflags "-X main.version=<tag>"；默认 dev。
var version = "dev"

func envOr(key, fallback string) string {
	if v := os.Getenv(key); v != "" {
		return v
	}
	return fallback
}

func main() {
	addr := flag.String("addr", envOr("SERVER_ADDR", ":8080"), "HTTP 监听地址")
	flag.Parse()

	obs.InitLogging()
	logger := slog.Default()

	mux, err := httpapi.NewRouter(httpapi.Config{Version: version})
	if err != nil {
		logger.Error("router init failed", "err", err)
		os.Exit(1)
	}

	srv := &http.Server{
		Addr:              *addr,
		Handler:           mux,
		ReadHeaderTimeout: 10 * time.Second,
	}

	go func() {
		logger.Info("aerofold-server listening", "addr", *addr, "version", version)
		if err := srv.ListenAndServe(); err != nil && !errors.Is(err, http.ErrServerClosed) {
			logger.Error("listen failed", "err", err)
			os.Exit(1)
		}
	}()

	stop := make(chan os.Signal, 1)
	signal.Notify(stop, syscall.SIGINT, syscall.SIGTERM)
	<-stop

	// Compose stop / 滚动升级依赖 graceful shutdown（SRS §7.3：服务端可随时重启）。
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	if err := srv.Shutdown(ctx); err != nil {
		logger.Error("graceful shutdown failed", "err", err)
	}
	logger.Info("aerofold-server stopped")
}
