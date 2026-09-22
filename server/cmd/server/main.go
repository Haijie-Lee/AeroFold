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
	"github.com/Haijie-Lee/AeroFold/server/internal/candidates"
	"github.com/Haijie-Lee/AeroFold/server/internal/diag"
	"github.com/Haijie-Lee/AeroFold/server/internal/files"
	"github.com/Haijie-Lee/AeroFold/server/internal/httpapi"
	"github.com/Haijie-Lee/AeroFold/server/internal/keys"
	"github.com/Haijie-Lee/AeroFold/server/internal/obs"
	"github.com/Haijie-Lee/AeroFold/server/internal/presence"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/redisc"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
	"github.com/Haijie-Lee/AeroFold/server/internal/tus"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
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

	// [T1] Redis 装配（U-M1-03 R1）：REDIS_ADDR/REDIS_PASSWORD → redisc.New（建连+PING 5s 有界），
	// 装配失败 = 启动退出（编排 R1 硬要求，与 DATABASE_URL/pepper 同口径）。REDIS_ADDR 默认
	// redis:6379 由 compose env 供（§9 装配分期）；本任务只装配 Redis——Hub/presence/session
	// 属 T3/T4 产物，不可前向引用，Config.Redis 字段由 T3 加入后接线。
	redis, err := redisc.New(context.Background(), envOr("REDIS_ADDR", "redis:6379"), os.Getenv("REDIS_PASSWORD"))
	if err != nil {
		logger.Error("redis init failed", "err", err)
		os.Exit(1)
	}
	// 优雅停机关闭连接（§9：srv.Shutdown 后 redis.Close()）；T1 阶段该值暂无路由消费点
	defer func() { _ = redis.Close() }()

	// [T3] WS 装配（U-M1-03）：Hub + presence.Service + 时钟 → 挂 /api/v1/ws。
	// OnPeerOffline 钩子的具体实现由 T6 注入（session.PauseByPeerOffline + 推送），
	// T3 不反向依赖 session 包（任务序解耦）；[T4]/[T5]/[T6] 装配位见 §9 分期表。
	hub := ws.NewHub()
	presenceSvc := &presence.Service{Redis: redis, DB: pool}
	wsClock := ws.NewRealClock()

	// [T4]/[T5] 会话状态机装配（U-M1-03）：Config.Sessions → 挂 /api/v1/pair
	//（OnPeerOffline 钩子注入与 sweeper 启动属 T6）
	sessionSvc := &session.Service{DB: pool}

	// [U-M1-04 T1] files 元数据装配（R-I5）：/pair 落 files 行（Q8）与 POST files
	// 端点共用；无新 env，由既有 DATABASE_URL 派生（与 Limiter/allowlist 同口径）
	filesSvc := &files.Service{DB: pool}

	// [U-M1-04 T3] 候选进程内存储装配（Q1）：candidates POST/GET 双路由消费；
	// 进程内形态局限（重启丢失、多实例不可用）与挂起⑨同源——候选是瞬态转发数据，
	// 客户端 Trickle 会重报
	candStore := candidates.New()

	// [U-M1-05 T3] diag/tus 装配：tus.NewService 双参注入（装配序在 files 之后——
	// Files 字段依赖）；均由既有 DATABASE_URL 派生，无新 env。diagnostics 组与
	// uploads 组挂载前置见 router.go Config 注释
	diagSvc := diag.NewService(pool)
	tusSvc := tus.NewService(pool, filesSvc)

	// [T6] sweeper 装配（U-M1-03 T6；§9 分期）：OnPeerOffline 钩子在 router.go 装配处
	// 注入（须与 Hub/Sessions 同源——钩子内直接引用二者）；清扫循环挂 rootCtx，
	// shutdown 取消后 ticker 不再重挂（sweeper.StartSweeper 的 ctx 语义）
	rootCtx, rootCancel := context.WithCancel(context.Background())
	defer rootCancel()
	go httpapi.StartSweeper(rootCtx, httpapi.SessionDeps{
		Pool:     pool,
		Sessions: sessionSvc,
		Keys:     keySvc,
		Presence: presenceSvc,
		Hub:      hub,
		Limiter:  limiter,
		// Candidates 注入（U-M1-04 Task 4 审查 High 修复 2026-09-22）：缺此行则
		// sweepOnce→dropTerminalCandidates 因 nil 容忍直接 return——§7 时序 5 的
		// 生产终态清理整条链成死代码，终态会话候选缓存永不清理（GET 脏列表 +
		// 无界累积）。须与 :157 router Config 同源同一实例
		Candidates: candStore,
	}, wsClock)

	mux, err := httpapi.NewRouter(httpapi.Config{
		Version: version, Pool: pool, Signer: signer, Limiter: limiter,
		Keys: keySvc, Allowlist: allowSvc, Auditor: auditor,
		Redis: redis, Presence: presenceSvc, Hub: hub, Clock: wsClock,
		Sessions: sessionSvc, Files: filesSvc, Candidates: candStore,
		Diag: diagSvc, Tus: tusSvc,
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
	rootCancel() // 先停 sweeper ticker（在途一轮见 ctx 已取消即空转返回），再排空连接

	// Compose stop / 滚动升级依赖 graceful shutdown（SRS §7.3：服务端可随时重启）。
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	if err := srv.Shutdown(ctx); err != nil {
		logger.Error("graceful shutdown failed", "err", err)
	}
	logger.Info("aerofold-server stopped")
}
