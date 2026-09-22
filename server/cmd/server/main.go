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

	"github.com/Haijie-Lee/AeroFold/server/internal/allowlist"
	"github.com/Haijie-Lee/AeroFold/server/internal/audit"
	"github.com/Haijie-Lee/AeroFold/server/internal/auth"
	"github.com/Haijie-Lee/AeroFold/server/internal/httpapi"
	"github.com/Haijie-Lee/AeroFold/server/internal/keys"
	"github.com/Haijie-Lee/AeroFold/server/internal/obs"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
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

	// 数据层装配（plan「路由装配」装配段）：DATABASE_URL → NewPool → Migrate → NewRouter。
	// Signer/keys/audit/Limiter/allowlist 全部落地（Task 6 兑现限流与白名单装配）。
	dsn := os.Getenv("DATABASE_URL")
	if dsn == "" {
		// env 缺失 → 启动报错退出；compose 提供 dev 默认值兜底（GC2）
		logger.Error("DATABASE_URL is required")
		os.Exit(1)
	}
	pool, err := store.NewPool(context.Background(), dsn)
	if err != nil {
		logger.Error("database pool init failed", "err", err)
		os.Exit(1)
	}
	defer pool.Close()

	// 迁移走 pgx stdlib 独立通路，用完即关（不占业务连接）
	migDB, err := pool.SQLDB()
	if err != nil {
		logger.Error("database stdlib handle init failed", "err", err)
		os.Exit(1)
	}
	// forward-only 迁移幂等：goose 逐版本应用嵌入 SQL，重启重复执行为空操作。
	// 30s 有界：DB 不可达时启动失败退出而非无限挂起（终审 F 项）
	migCtx, migCancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer migCancel()
	if err := store.Migrate(migCtx, migDB); err != nil {
		logger.Error("database migrate failed", "err", err)
		os.Exit(1)
	}
	if err := migDB.Close(); err != nil {
		logger.Warn("migrate db close failed", "err", err)
	}

	// Signer 装配（plan「路由装配」装配段）：env 缺失 → 启动报错退出，
	// compose dev 默认值兜底；生产 secret 化挂起④（U-M1-06）。
	privB64 := os.Getenv("AEROFOLD_AUTH_PRIVKEY")
	if privB64 == "" {
		logger.Error("AEROFOLD_AUTH_PRIVKEY is required")
		os.Exit(1)
	}
	signer, err := auth.NewSignerFromSeedB64(privB64)
	if err != nil {
		logger.Error("auth signer init failed", "err", err)
		os.Exit(1)
	}

	// keys/audit 装配（Task 5）：AEROFOLD_KEY_PEPPER 为 Argon2id 服务端秘密，
	// GC2 要求 ≥32 字节随机串——缺失或过短启动报错退出（compose dev 默认值兜底）
	pepper := os.Getenv("AEROFOLD_KEY_PEPPER")
	if len(pepper) < 32 {
		logger.Error("AEROFOLD_KEY_PEPPER is required (at least 32 bytes)")
		os.Exit(1)
	}
	keySvc := &keys.Service{DB: pool, Hasher: &keys.Hasher{Pepper: []byte(pepper)}}
	auditor := &audit.Logger{DB: pool}

	// Limiter/allowlist 装配（Task 6）：均由既有 DATABASE_URL 派生，无新 env（plan A3）
	limiter := &ratelimit.Limiter{DB: pool}
	allowSvc := &allowlist.Service{DB: pool}

	mux, err := httpapi.NewRouter(httpapi.Config{
		Version: version, Pool: pool, Signer: signer, Limiter: limiter,
		Keys: keySvc, Allowlist: allowSvc, Auditor: auditor,
	})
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
