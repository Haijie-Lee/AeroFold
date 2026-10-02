package main

import (
	"context"
	"errors"
	"flag"
	"log/slog"
	"net"
	"net/http"
	"os"
	"os/signal"
	"strconv"
	"strings"
	"syscall"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/allowlist"
	"github.com/Haijie-Lee/AeroFold/server/internal/audit"
	"github.com/Haijie-Lee/AeroFold/server/internal/auth"
	"github.com/Haijie-Lee/AeroFold/server/internal/candidates"
	"github.com/Haijie-Lee/AeroFold/server/internal/diag"
	"github.com/Haijie-Lee/AeroFold/server/internal/files"
	"github.com/Haijie-Lee/AeroFold/server/internal/history"
	"github.com/Haijie-Lee/AeroFold/server/internal/httpapi"
	"github.com/Haijie-Lee/AeroFold/server/internal/keys"
	"github.com/Haijie-Lee/AeroFold/server/internal/obs"
	"github.com/Haijie-Lee/AeroFold/server/internal/presence"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/redisc"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayoffer"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayquota"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
	"github.com/Haijie-Lee/AeroFold/server/internal/stunobs"
	"github.com/Haijie-Lee/AeroFold/server/internal/tus"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
)

// version 由构建注入：go build -ldflags "-X main.version=<tag>"；默认 dev。
var version = "dev"

// relayAcceptProbeSeconds 是 D20 探针时长的配置位（包级 var：本单元无消费点，
// 局部 var 会触发 declared-and-not-used 编译错）。挂起登记：D20 探针时长实测
// 裁决（5s vs 30s）挂起，触发器 = 中继通道可用性恢复（KI-018），测量程序已钉
// U-M1-07 plan v3.1——本单元只交付配置位+分支点，实测恢复时经此值接入 accept
// 探针分支（relay-limits.md「D20 占位」节）。
var relayAcceptProbeSeconds = envInt("AEROFOLD_RELAY_ACCEPT_PROBE_SECONDS", 5) //nolint:unused // D20 占位配置位，无消费点属设计（挂起登记见上注）

func envOr(key, fallback string) string {
	if v := os.Getenv(key); v != "" {
		return v
	}
	return fallback
}

// 会合面 env 出厂默认（U-M2-03 G9 六项；§3.6 逐处引用此名单）。WS 入站速率
// 无常量：未设 → 0 → httpapi 桶构造处出厂默认 20（ws.go defaultWSInboundRate
// 单源，装配侧传 0 即「未配置」语义）。
const (
	defaultStunPorts = "3478,3479"
	defaultStunRate  = 10
	defaultStunBurst = 30
	defaultTicketTTL = 3600
)

// envInt 整型 env 解析：未设/空 → fallback；非整数 → warn + fallback（限流与
// TTL 属可调参非安全件，误配降级而非启动失败——与「观测面尽力而为」同口径；
// 密钥类 env 永不经此通道）。值语义（负数/越界钳制）由消费组件自裁决。
func envInt(key string, fallback int) int {
	raw := os.Getenv(key)
	if raw == "" {
		return fallback
	}
	v, err := strconv.Atoi(raw)
	if err != nil {
		slog.Warn("env int parse failed; fallback applied", "key", key, "default", fallback)
		return fallback
	}
	return v
}

// devDefaultAuthPrivkey/devDefaultKeyPepper = compose.dev.yaml 内置 dev 默认值
// （随仓公开——SEC-S1：仅本地/CI 冒烟可用，命中即拒启；字面量三处同源：
// 本文件 / server/compose.dev.yaml / 历史 compose.yaml 旧值，改须三处同窗）。
const (
	devDefaultAuthPrivkey = "LS8+/OhaqHvpoRSpUhRzTRDwappYF15RGibnSd1isqQ="
	devDefaultKeyPepper   = "AZ9x23RhQGUdFSnl2p+MfeOr+oGdlnoH2M+g1m5Miys="
)

// secretGuard SEC-03 默认机密闸：两秘密任一命中公开 dev 默认且未显式
// AEROFOLD_ALLOW_INSECURE_DEFAULTS=1 = 拒启（返回错误）。空值不放行——空值
// fail-fast 由既有空检查承担（本闸只管「有值但是公开默认值」的漏覆盖面）。
func secretGuard(privB64, pepper string) error {
	if os.Getenv("AEROFOLD_ALLOW_INSECURE_DEFAULTS") == "1" {
		return nil
	}
	if privB64 == devDefaultAuthPrivkey {
		return errors.New("AEROFOLD_AUTH_PRIVKEY is the public dev default; set a real secret, or AEROFOLD_ALLOW_INSECURE_DEFAULTS=1 for local/CI smoke only")
	}
	if pepper == devDefaultKeyPepper {
		return errors.New("AEROFOLD_KEY_PEPPER is the public dev default; set a real secret, or AEROFOLD_ALLOW_INSECURE_DEFAULTS=1 for local/CI smoke only")
	}
	return nil
}

// parseStunPorts 解析 AEROFOLD_STUN_PORTS（逗号分隔）：空白裁剪、空项与
// 非 1-65535 条目丢弃（canonical 十进制回填防 "03478" 进 offer 载荷）。
// raw 为空 → 出厂默认双口；全部条目无效 → 空 slice，调用方据此降级禁用观测面。
func parseStunPorts(raw string) []string {
	if strings.TrimSpace(raw) == "" {
		return []string{"3478", "3479"}
	}
	var ports []string
	for _, part := range strings.Split(raw, ",") {
		part = strings.TrimSpace(part)
		if part == "" {
			continue
		}
		if n, err := strconv.Atoi(part); err != nil || n < 1 || n > 65535 {
			slog.Warn("stun port entry invalid; skipped", "port", part)
			continue
		} else {
			part = strconv.Itoa(n)
		}
		ports = append(ports, part)
	}
	return ports
}

// buildRelayOffer 中继票 minter 装配（U-M2-03 T5 ①）：key 空 → Configured=false
// +warn 一次（httpapi 运行时降级面另有首次 warn 单发闸，此为启动面口径）；
// TTL ≤ 0 会使票即发即过期（attach 必 4003），误配回退出厂默认。URLs 由
// AEROFOLD_PUBLIC_ORIGIN 构造期预组装（未配 → 零值空数组，无 Host 头兜底）。
func buildRelayOffer(logger *slog.Logger, stunPorts []string) *relayoffer.Service {
	key := os.Getenv("M2RELAY_TICKET_KEY")
	if key == "" {
		logger.Warn("M2RELAY_TICKET_KEY is empty; relay offers disabled (accept push skipped, GET relay-offer returns 503)")
	}
	ttlS := envInt("AEROFOLD_RELAY_TICKET_TTL_S", defaultTicketTTL)
	if ttlS <= 0 {
		logger.Warn("AEROFOLD_RELAY_TICKET_TTL_S must be positive; fallback applied",
			"value", ttlS, "default", defaultTicketTTL)
		ttlS = defaultTicketTTL
	}
	svc := &relayoffer.Service{
		Key:  []byte(key),
		TTL:  time.Duration(ttlS) * time.Second,
		URLs: relayoffer.AssembleURLs(os.Getenv("AEROFOLD_PUBLIC_ORIGIN"), stunPorts),
	}
	// [U-M2-06 T3] rate_hint 策略注入：env AEROFOLD_RELAY_HINT_MAX_MBPS 默认
	// 0=关（RateHint 策略表 MaxMbps<=0 → 恒 0，与金样 rate_hint:0 自洽）。启动期
	// 读值经闭包封存（env 进程生命周期不变）；恒注入——off 语义在策略表收口（与
	// RelayQuota 恒装配 R2-B5 同口径），handler 侧 nil 检查仅防御面。
	maxMbps := envInt("AEROFOLD_RELAY_HINT_MAX_MBPS", 0)
	svc.Hint = func(pairLeft int64, unlimited bool) int {
		return relayoffer.RateHint(pairLeft, unlimited, relayoffer.HintConfig{MaxMbps: maxMbps})
	}
	return svc
}

// startSTUN STUN 观测面装配（U-M2-03 T5 ①；U-M2-04 T3 重构）：先全部
// net.ListenPacket 收集 conns，再按口数分流启动 serve——恰 2 口交叉互指
// ServeAlt（CHANGE-PORT 响应经兄弟口 socket 回源，filtering 维判据的数据面
// 基础），口数≠2 退化 Serve（单口薄包装：CHANGE-PORT 同口回落 R1-B1；0 口
// 不启动任何 serve）。单口失败 warn+跳过（观测面尽力而为，主面不退——plan
// §4-T5 逐字）；全口失败仅 warn 禁用。令牌桶全口共享单实例（per-源 IP 预算
// 不随端口数翻倍，两口本就观测同一 NAT 出口映射；RateLimiter 内部有锁，并发
// 安全）。返回打开的 conn 列表，关闭权在调用方（Serve/ServeAlt 不代关——T4
// 契约，见 main 停机序）。
func startSTUN(logger *slog.Logger, stunPorts []string, stop <-chan struct{}) []net.PacketConn {
	limiter := stunobs.NewRateLimiter(envInt("AEROFOLD_STUN_RATE", defaultStunRate),
		envInt("AEROFOLD_STUN_BURST", defaultStunBurst), nil)
	var conns []net.PacketConn
	for _, p := range stunPorts {
		conn, err := net.ListenPacket("udp", ":"+p)
		if err != nil {
			logger.Warn("stun port listen failed; skipped", "port", p, "err", err)
			continue
		}
		conns = append(conns, conn)
		logger.Info("stun observation listening", "port", p)
	}
	// 先集齐再启动 serve：ServeAlt 的备口实参须是已打开的兄弟口 socket——
	// 逐口边开边起会让先起的那条循环在兄弟口尚未 listen 的窗口内把 viaAlt
	// 响应落进 alt==nil 之前的同口回落分支，交叉互指语义即残缺
	if len(conns) == 2 {
		go stunobs.ServeAlt(conns[0], conns[1], stunobs.ProcessRequestDiscovery, limiter, stop)
		go stunobs.ServeAlt(conns[1], conns[0], stunobs.ProcessRequestDiscovery, limiter, stop)
	} else {
		// 退化路径（口数≠2）：维持既有形态——CHANGE-PORT 在此形态下命中
		// ServeAlt 的 alt==nil 同口回落分支（响应源端口=主口，探针据此判
		// server_unsupported 而非超时误判 nat3——R1-B1）
		for _, conn := range conns {
			go stunobs.Serve(conn, nil, limiter, stop)
		}
	}
	if len(conns) == 0 {
		logger.Warn("stun observation disabled: no usable ports")
	}
	return conns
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
	// SEC-03 默认机密闸：公开默认值漏覆盖即拒启（显式 ALLOW 才放行——dev/CI）
	if err := secretGuard(privB64, pepper); err != nil {
		logger.Error("insecure default secret refused", "err", err)
		os.Exit(1)
	}
	keySvc := &keys.Service{DB: pool, Hasher: &keys.Hasher{Pepper: []byte(pepper)}}
	auditor := &audit.Logger{DB: pool}

	// Limiter/allowlist 装配（Task 6）：均由既有 DATABASE_URL 派生，无新 env（plan A3）
	limiter := &ratelimit.Limiter{DB: pool}
	allowSvc := &allowlist.Service{DB: pool}

	// [UR-01 T1] 历史会话投影装配：GET /api/v1/history 消费；由既有 DATABASE_URL
	// 派生，无新 env（与 Limiter/allowlist 同口径）。漏此注入则 router nil 容忍
	// 跳过挂载——integration（自建 Router 注入）全绿而真服务器端点静默 404（彩排 F1）
	historySvc := &history.Service{DB: pool}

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

	// [U-M2-06 T1] 中继配额账本装配（恒装配——R2-B5：env=0 也装配，off 语义=
	// Remaining 内 QuotaBytes<=0 → unlimited，记账不受 off 影响）。本处为 env
	// AEROFOLD_RELAY_DEVICE_QUOTA_BYTES 唯一装配点（R1-F1，禁另读 env）：envInt
	// 返 int → NewService 实参处显式 int64 转换（R3-F5）→ 同一实例双注入
	// sessionDeps.RelayQuota 与 diag.Service.RelayQuota（R2-A2）。
	relayQuotaSvc := relayquota.NewService(pool, int64(envInt("AEROFOLD_RELAY_DEVICE_QUOTA_BYTES", 0)))

	// [U-M1-05 T3] diag/tus 装配：tus.NewService 双参注入（装配序在 files 之后——
	// Files 字段依赖）；均由既有 DATABASE_URL 派生，无新 env。diagnostics 组与
	// uploads 组挂载前置见 router.go Config 注释。diag 并账注入同一 relayQuotaSvc
	// 实例（U-M2-06 T1，R2-A2）
	diagSvc := diag.NewService(pool)
	diagSvc.RelayQuota = relayQuotaSvc
	tusSvc := tus.NewService(pool, filesSvc)

	// [U-M2-03 T5] 会合面装配：STUN 双口先解析（URLs 与监听同一 ports 单源），
	// minter 由 M2RELAY_TICKET_KEY/AEROFOLD_RELAY_TICKET_TTL_S/AEROFOLD_PUBLIC_ORIGIN
	// 构造（key 空 → Configured=false 只降级信令增强面，主面不受损——§3.7）；
	// WS 入站速率未设 → 0 → 桶构造处出厂默认 20（G9）
	stunPorts := parseStunPorts(envOr("AEROFOLD_STUN_PORTS", defaultStunPorts))
	relaySvc := buildRelayOffer(logger, stunPorts)
	stunStop := make(chan struct{})
	stunConns := startSTUN(logger, stunPorts, stunStop)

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
		Keys: keySvc, Allowlist: allowSvc, Auditor: auditor, History: historySvc,
		Redis: redis, Presence: presenceSvc, Hub: hub, Clock: wsClock,
		Sessions: sessionSvc, Files: filesSvc, Candidates: candStore,
		Diag: diagSvc, Tus: tusSvc,
		// 幂等执法存储（U-C-01 T3/C-7）：契约 §2.4 三端点强制——复用同一 redis
		// 客户端实例，经 NewIdemStore 适配防 redisc.Client 泄入路由层
		IdemStore: httpapi.NewIdemStore(redis),
		// 会合面注入（U-M2-03 T5）：RelayOffer 挂 GET relay-offer 路由 + accept
		// 双推；WSInboundRate 为每连接入站令牌桶速率（0 → 组件出厂默认）。
		// RelayQuota 挂 POST/GET relay-usage 双路由（U-M2-06 T1，恒装配）
		RelayOffer:    relaySvc,
		RelayQuota:    relayQuotaSvc,
		WSInboundRate: envInt("AEROFOLD_WS_INBOUND_RATE", 0),
	})
	if err != nil {
		logger.Error("router init failed", "err", err)
		os.Exit(1)
	}

	srv := &http.Server{
		Addr:    *addr,
		Handler: mux,
		// SEC-S8 超时补齐：ReadHeader 10s（slowloris 头相）；Read/Write 5min——tus PATCH
		// 64MiB 体 @受限上行 4Mbps≈134s 需 ≥3min 窗（5min=2.2× 裕度）；Idle 120s 收
		// keep-alive 空闲连接。WS 经 coder/websocket 在 h1.1 反代（Caddy 默认）下
		// hijack，超时不触及 hijacked 连接（h2c 流式形态未启用——启用时须复核）。
		ReadHeaderTimeout: 10 * time.Second,
		ReadTimeout:       5 * time.Minute,
		WriteTimeout:      5 * time.Minute,
		IdleTimeout:       120 * time.Second,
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

	// UDP 观测面停机（U-M2-03 T5）：先闭 stop 通道（Serve 读循环至多一个空转
	// 周期内退出），再 Close 套接字——关闭权在调用方（Serve 不代关，T4 契约）；
	// 双触发安全（stop 关闭 + conn 关闭任一先行均幂等返回，Close 报错忽略）
	close(stunStop)
	for _, c := range stunConns {
		if err := c.Close(); err != nil {
			logger.Warn("stun conn close failed", "err", err)
		}
	}

	// Compose stop / 滚动升级依赖 graceful shutdown（SRS §7.3：服务端可随时重启）。
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	if err := srv.Shutdown(ctx); err != nil {
		logger.Error("graceful shutdown failed", "err", err)
	}
	logger.Info("aerofold-server stopped")
}
