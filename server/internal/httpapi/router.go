// Package httpapi 装配服务端 HTTP 路由。
//
// 业务挂载位（后续单元追加，本单元零业务逻辑）：
// /api/v1/devices（U-M1-02）、/api/v1/pair（U-M1-03）、/api/v1/sessions（U-M1-03）、
// /api/v1/uploads（U-M1-05，Q2 裁定：创建行 = POST /uploads）、/api/v1/diag（U-M1-05）、
// candidates 交换（U-M1-04）。GET /downloads/{file_id} M1 不挂载（Q3——挂载位随
// 降级数据面单元落地追加）。
package httpapi

import (
	"context"
	"log/slog"
	"net/http"
	"os"
	"time"

	"github.com/go-chi/chi/v5"
	"github.com/go-chi/chi/v5/middleware"

	"github.com/Haijie-Lee/AeroFold/server/internal/allowlist"
	"github.com/Haijie-Lee/AeroFold/server/internal/audit"
	"github.com/Haijie-Lee/AeroFold/server/internal/auth"
	"github.com/Haijie-Lee/AeroFold/server/internal/candidates"
	"github.com/Haijie-Lee/AeroFold/server/internal/diag"
	"github.com/Haijie-Lee/AeroFold/server/internal/files"
	"github.com/Haijie-Lee/AeroFold/server/internal/history"
	"github.com/Haijie-Lee/AeroFold/server/internal/keys"
	"github.com/Haijie-Lee/AeroFold/server/internal/obs"
	"github.com/Haijie-Lee/AeroFold/server/internal/presence"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/redisc"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayoffer"
	"github.com/Haijie-Lee/AeroFold/server/internal/relayquota"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
	"github.com/Haijie-Lee/AeroFold/server/internal/tus"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
)

// Config 携带路由装配所需注入项。
type Config struct {
	// Version 注入 /api/v1/health 响应（FR-1.4 服务端版本展示）。
	Version string
	// Pool 数据层连接池。nil 容忍（plan A3 裁定）：nil 时仅注册
	// health/healthz/metrics（单测零值 Config 用法不变）；非 nil 时业务路由挂载——
	// 挂载位随 Task 4/5/6 各端点包落地逐一追加。
	Pool *store.Pool
	// Signer 设备 JWT 签名器（Task 3）。devices 组路由要求 Pool 与 Signer 双非 nil
	// 才挂载（main.go 侧 env 缺失即退出，生产二者恒齐备）。
	Signer *auth.Signer
	// Keys 密钥生命周期服务（Task 5）。receive 组要求 Pool+Signer+Keys 三者非 nil
	// 才挂载（nil 容忍沿用 devices 口径）。密钥审计由 Service 内部同事务完成（F7），
	// Auditor 为 plan「路由装配」逐字预留字段，本任务端点层不直接消费。
	Keys *keys.Service
	// Limiter 鉴权限流器（Task 6）。devices 组挂载不要求它（nil 跳过限流，A3 nil
	// 容忍口径——单测环境不装配；main.go 装配后恒非 nil，无新 env，由 DATABASE_URL 派生）。
	Limiter *ratelimit.Limiter
	// Allowlist 发送方白名单服务（Task 6）。allowlist 组要求 Pool+Signer+Allowlist
	// 三者非 nil 才挂载（与 receive 组同口径）。
	Allowlist *allowlist.Service
	// History 历史会话投影服务（UR-01，契约 §3.8）。history 组要求 Pool+Signer+
	// History 三者非 nil 才挂载（allowlist 组同口径 nil 容忍；生产装配位 =
	// cmd/server/main.go——缺席则端点静默不挂载，彩排 F1）。
	History *history.Service
	// Sessions 会话状态机服务（U-M1-03 T5）。/api/v1/pair 组挂载前置 = Pool+Signer+
	// Keys+Allowlist+Sessions+Presence+Hub 七者齐备（§9 挂载表，缺一不挂，nil 容忍
	// 沿用既有口径）。
	Sessions *session.Service
	// Candidates 候选进程内存储（U-M1-04 T3 装配）。sessions 组内 candidates
	// POST/GET 双路由以它为挂载前置（Files 同判例——组内既有路由不受影响）；
	// path/resume-state 不消费它。
	Candidates *candidates.Store
	// Files 文件元数据服务（U-M1-04 T1，R-I5 装配面）。pair 组挂载前置追加其一
	//（Q8 行为契约要求 /pair 必落 files 行，handler 不做 nil 容忍——缺席即缺一不挂）；
	// sessions 组的 POST files 路由同以它为挂载前置（组内既有三路由不受影响）。
	Files *files.Service
	// Diag 链路体检信令服务（U-M1-05 T3）。diag 组挂载前置 = Pool+Signer+Diag
	// 三者齐备（nil 容忍沿 devices 口径）；组内 POST 的 Limiter 缺席由 handler
	// 侧 nil 跳过（A3 口径），不作为挂载前置。
	Diag *diag.Service
	// Tus tus 降级信令服务（U-M1-05 T3）。uploads 组挂载前置 = Pool+Signer+Tus
	// 三者齐备（nil 容忍同口径）；组内零限流（Q11），无 Limiter 前置。
	Tus *tus.Service
	// Auditor 密钥审计写入器（Task 5 装配位；消费点见 Keys 注释）。
	Auditor *audit.Logger
	// Redis 客户端（U-M1-03 T1）。/api/v1/ws 挂载要求 Pool+Signer+Redis+Hub+Presence
	// 五者齐备（§9 挂载表，缺一不挂，nil 容忍口径沿用 devices 组）。
	Redis *redisc.Client
	// Presence 在线状态服务（U-M1-03 T3）。
	Presence *presence.Service
	// RelayOffer 中继票 minter（U-M2-03 T2）。sessions 组内 GET relay-offer 路由
	// 以它为挂载前置（Files/Candidates 同判例——组内既有路由不受影响）；accept 的
	// connect.session_offer 双推消费同一字段，缺席时推送静默跳过（nil 容忍口径）。
	// 装配位 = cmd/server/main.go 构造（T5；key 未配 → Configured=false，路由照挂
	// 走 503 降级）。
	RelayOffer *relayoffer.Service
	// RelayQuota 单设备中继配额账本（U-M2-06 T1）。sessions 组内 POST/GET
	// relay-usage 双路由以它为挂载前置（Files/Candidates/RelayOffer 同判例——
	// 组内既有路由不受影响）。装配位 = cmd/server/main.go 恒装配（env
	// AEROFOLD_RELAY_DEVICE_QUOTA_BYTES 默认 0=off 也装配——R2-B5；与 diag.Service.
	// RelayQuota 同一实例，R2-A2）。
	RelayQuota *relayquota.Service
	// Hub 进程内连接注册表与订阅表（U-M1-03 T3）。
	Hub *ws.Hub
	// Clock 注入时钟（U-M1-03 T3；R-CONTRACT-5：全部定时判定经注入时钟）。
	// nil → ws.NewRealClock()（生产由 main.go 显式装配，测试可注入 fakeClock）。
	Clock ws.Clock
	// WSInboundRate WS 入站每连接令牌桶速率 msg/s（U-M2-03 T3/G9；桶容量=速率，
	// env AEROFOLD_WS_INBOUND_RATE 解析归 T5 装配注入；0 → 桶构造处出厂默认 20）。
	WSInboundRate int
	// IdemStore 幂等快照存储（U-C-01 T3/C-7）。契约 §2.4 三端点（/pair、
	// /sessions/{id}/candidates、/diag/checks）强制执法的挂载前置；缺席跳过执法
	//（nil 容忍沿 Limiter 口径——单测环境不装配，main.go 生产恒装配）。
	IdemStore IdemStore
}

func NewRouter(cfg Config) (http.Handler, error) {
	r := chi.NewRouter()

	r.Use(middleware.RequestID) // 契约 §2.1 request_id 来源
	// 不用 chi middleware.RealIP：v5.3.2 已弃用（IP 欺骗漏洞，staticcheck SA1019）。
	// 真实客户端 IP 提取已兑现（本任务）：helpers.go clientIP 按 A2 裁定取
	// X-Forwarded-For 首跳、否则 RemoteAddr host——消费点为 Task 5 audit 与 Task 6 限流。

	// 契约 §3.1：GET /api/v1/health 免鉴权（契约 :23 豁免表）。
	r.Get("/api/v1/health", healthHandler(cfg.Version))
	// /healthz 为容器探针端点，不进 API 契约（契约豁免表里的是 /api/v1/health）。
	r.Get("/healthz", livenessHandler)
	// NFR-5.2：Prometheus 指标暴露（T2 接入 obs.MetricsHandler 挂载 /metrics）。
	r.Mount("/metrics", obs.MetricsHandler())

	// devices 组（register/challenge/token 免鉴权；Task 4 在组内以 auth.Middleware 挂 /me）
	if cfg.Pool != nil && cfg.Signer != nil {
		nonces := &auth.NonceStore{DB: cfg.Pool}
		r.Route("/api/v1/devices", func(dr chi.Router) {
			mountDevicesRoutes(dr, cfg.Pool, nonces, cfg.Signer, cfg.Limiter)
			// presence 子组（U-M1-03 追加派工，§9「既有组内追加」行）：GET /{id}/presence
			// 挂同一 auth.Middleware；Presence 缺席不挂（nil 容忍沿用既有口径）。
			// 不扩 mountDevicesRoutes 签名——避免波及其既有调用点（ws_integration_test）
			if cfg.Presence != nil {
				dr.Group(func(pr chi.Router) {
					pr.Use(auth.Middleware(cfg.Signer, cfg.Pool))
					pr.Get("/{id}/presence", devicePresenceHandler(cfg.Presence, cfg.Limiter))
				})
			}
		})
	}

	// WS 组（Task 3）：升级后首帧设备签名鉴权。挂载前置 = Pool+Signer+Redis+Hub+Presence
	// 五者齐备（§9 挂载表；Signer 为「服务端完整装配」信号——WS 鉴权本身不走 JWT）；
	// Clock nil → NewRealClock（R-CONTRACT-5 的生产时间源）
	if cfg.Pool != nil && cfg.Signer != nil && cfg.Redis != nil && cfg.Hub != nil && cfg.Presence != nil {
		clock := cfg.Clock
		if clock == nil {
			clock = ws.NewRealClock()
		}
		nonces := &auth.NonceStore{DB: cfg.Pool}
		deps := wsDeps{
			Pool:        cfg.Pool,
			Signer:      cfg.Signer,
			Nonces:      nonces,
			Presence:    cfg.Presence,
			Hub:         cfg.Hub,
			Limiter:     cfg.Limiter,
			Clock:       clock,
			InboundRate: cfg.WSInboundRate,
		}
		// connect.candidates 入站注册（U-M2-03 T3 步骤③，C.12）：Sessions+
		// Candidates 齐备才注册（Files/Candidates 挂载前置同判例——缺席时该
		// type 落「未注册」走既有忽略不断链，主面不受损）。闭包捕获会话面
		// 最小件组装 sessionDeps 调共享核心 reportCandidates（与 REST 单源，
		// §3.2）；限流不经 REST Limiter——每连接令牌桶在 ws.go 承担（G6）。
		if cfg.Sessions != nil && cfg.Candidates != nil {
			deps.Inbound = map[string]InboundHandler{
				eventConnectCandidates: candidatesInboundHandler(sessionDeps{
					Sessions:   cfg.Sessions,
					Hub:        cfg.Hub,
					Candidates: cfg.Candidates,
				}),
			}
		}
		// FR-4.6d 接线（Task 6 步骤③ brief 逐字 + 2026-10-01 P0 宽化裁定）：接收端
		// 离线判定 → 其 accepted/connecting/transferring 会话迁移 paused（pause_reason=
		// 'peer_offline'）→ 向发送端推 transfer.paused。
		// 错误只记日志不 panic——离线清理路径不得因 DB 抖动崩连接 goroutine；钩子在
		// hub.Remove 之后调用（ws.go 清理序），此时接收端连接已移除、Send 给 sender
		// 走的是另一条连接。Sessions 缺席（T3 独立装配）→ 保持 nil 跳过
		if cfg.Sessions != nil {
			deps.OnPeerOffline = func(ctx context.Context, deviceID string, lastSeen time.Time) {
				recs, err := cfg.Sessions.PauseByPeerOffline(ctx, deviceID, clock.Now())
				if err != nil {
					slog.Error("ws peer offline pause failed", "device_id", deviceID, "err", err)
					return
				}
				for _, rec := range recs {
					if n := cfg.Hub.Send(rec.SenderDeviceID, eventTransferPaused, transferPausedEvent{
						SessionID: rec.ID,
						Reason:    pausedReasonOffline,
					}); n == 0 {
						slog.Warn("session event delivered to 0 connections",
							"event", eventTransferPaused, "session_id", rec.ID)
					}
				}
			}
		}
		r.Get("/api/v1/ws", wsHandler(deps))
	}

	// receive/keys 组（Task 5）：端点表 Bearer 列——全部挂同一 auth.Middleware 之下，
	// 路径 /api/v1/receive/keys；nil 容忍与 devices 同口径（Pool+Signer+Keys 齐备才挂）
	if cfg.Pool != nil && cfg.Signer != nil && cfg.Keys != nil {
		r.Route("/api/v1/receive", func(rr chi.Router) {
			rr.Use(auth.Middleware(cfg.Signer, cfg.Pool))
			rr.Post("/keys", createKeysHandler(cfg.Keys))
			rr.Get("/keys", listKeysHandler(cfg.Keys))
			rr.Post("/keys/{id}/rotate", rotateKeysHandler(cfg.Keys))
			rr.Delete("/keys/{id}", deleteKeysHandler(cfg.Keys))
		})
	}

	// allowlist 组（Task 6）：端点表 Bearer 列——挂 auth.Middleware 之下，
	// /api/v1/allowlist（GET 列表/POST 增/DELETE 按 sender_device_id 删）；
	// nil 容忍与 receive 组同口径（Pool+Signer+Allowlist 齐备才挂）
	if cfg.Pool != nil && cfg.Signer != nil && cfg.Allowlist != nil {
		r.Route("/api/v1/allowlist", func(ar chi.Router) {
			ar.Use(auth.Middleware(cfg.Signer, cfg.Pool))
			ar.Get("/", listAllowlistHandler(cfg.Allowlist))
			ar.Post("/", addAllowlistHandler(cfg.Allowlist))
			ar.Delete("/{sender_device_id}", removeAllowlistHandler(cfg.Allowlist))
		})
	}

	// history 组（UR-01，契约 §3.8）：GET /api/v1/history 挂 auth.Middleware 之下，
	// 当事方双向 sessions 投影+keyset 分页；nil 容忍与 allowlist 组同口径
	//（Pool+Signer+History 齐备才挂）
	if cfg.Pool != nil && cfg.Signer != nil && cfg.History != nil {
		r.Route("/api/v1/history", func(hr chi.Router) {
			hr.Use(auth.Middleware(cfg.Signer, cfg.Pool))
			hr.Get("/", listHistoryHandler(historyDeps{History: cfg.History}))
		})
	}

	// pair 组（U-M1-03 T5）：端点表 Bearer 列——POST /prepare（预检，不下发凭证不
	// 消耗密钥）与 POST /（/api/v1/pair 本体，409 二次在线校验）；挂载前置 =
	// Pool+Signer+Keys+Allowlist+Sessions+Presence+Hub+Files 八者齐备（§9 挂载表 +
	// U-M1-04 R-I5 追加 Files，缺一不挂——Q8 要求 /pair 必落 files 行）
	if cfg.Pool != nil && cfg.Signer != nil && cfg.Keys != nil && cfg.Allowlist != nil &&
		cfg.Sessions != nil && cfg.Presence != nil && cfg.Hub != nil && cfg.Files != nil {
		r.Route("/api/v1/pair", func(pr chi.Router) {
			pr.Use(auth.Middleware(cfg.Signer, cfg.Pool))
			deps := pairDeps{
				Pool:      cfg.Pool,
				Keys:      cfg.Keys,
				Allowlist: cfg.Allowlist,
				Sessions:  cfg.Sessions,
				Presence:  cfg.Presence,
				Hub:       cfg.Hub,
				Limiter:   cfg.Limiter,
				Files:     cfg.Files,
			}
			pr.Post("/prepare", pairPrepareHandler(deps))
			// 幂等执法（U-C-01 T3/C-7）：契约 §2.4 强制三端点之一；另两处 = sessions
			// 组 candidates POST 与 diag 组 checks POST，恰三处经 withIdempotency
			pr.Post("/", withIdempotency(cfg.IdemStore, pairHandler(deps)))
		})
	}

	// sessions 组（U-M1-03 T6）：端点表 Bearer 列——GET/{id}（当事方可见）与
	// POST accept/reject（receiver 专属）同挂 auth.Middleware 之下；挂载前置 =
	// Pool+Signer+Sessions+Keys+Hub+Presence 六者齐备（§9 挂载表，缺一不挂，
	// nil 容忍沿用既有口径）
	if cfg.Pool != nil && cfg.Signer != nil && cfg.Sessions != nil && cfg.Keys != nil &&
		cfg.Hub != nil && cfg.Presence != nil {
		r.Route("/api/v1/sessions", func(sr chi.Router) {
			sr.Use(auth.Middleware(cfg.Signer, cfg.Pool))
			sdeps := sessionDeps{
				Pool:       cfg.Pool,
				Sessions:   cfg.Sessions,
				Keys:       cfg.Keys,
				Presence:   cfg.Presence,
				Hub:        cfg.Hub,
				Limiter:    cfg.Limiter,
				Files:      cfg.Files,
				Candidates: cfg.Candidates,
				RelayOffer: cfg.RelayOffer,
				RelayQuota: cfg.RelayQuota,
			}
			sr.Get("/{id}", getSessionHandler(sdeps))
			sr.Post("/{id}/accept", acceptSessionHandler(sdeps))
			sr.Post("/{id}/reject", rejectSessionHandler(sdeps))
			// POST completion（UR-05）：完成上报直迁 completed；幂等在语义层（D1），
			// 不进幂等键执法——accept/reject 同形态裸挂
			sr.Post("/{id}/completion", completeSessionHandler(sdeps))
			// POST files（U-M1-04 R-C2）：Files 缺席不挂本路由（devices 组 presence
			// 子组先例——组内追加路由以自身依赖为挂载前置，不影响既有三路由）
			if cfg.Files != nil {
				sr.Post("/{id}/files", filesUpsertHandler(sdeps))
			}
			// candidates POST/GET（U-M1-04 T3）：Candidates 缺席不挂双路由（Files
			// 同判例）；path/resume-state 依赖均为组级前置，随组挂载
			if cfg.Candidates != nil {
				// 幂等执法（U-C-01 T3/C-7）：契约 §2.4 强制三端点之二（POST 幂等，
				// GET 无副作用不裹）
				sr.Post("/{id}/candidates", withIdempotency(cfg.IdemStore, postCandidatesHandler(sdeps)))
				sr.Get("/{id}/candidates", getCandidatesHandler(sdeps))
			}
			// GET relay-offer（U-M2-03 T2）：RelayOffer 缺席不挂（Files/Candidates
			// 同判例——组内追加路由以自身依赖为挂载前置）；accept 推送同走 sdeps
			// 内部 nil 判断，两处缺席口径单源
			if cfg.RelayOffer != nil {
				sr.Get("/{id}/relay-offer", relayOfferHandler(sdeps))
			}
			// POST/GET relay-usage（U-M2-06 T1）：RelayQuota 缺席不挂双路由
			//（Files/Candidates/RelayOffer 同判例——组内追加路由以自身依赖为挂载
			// 前置）；生产恒装配故恒挂，校验链与错误面见 relayusage.go
			if cfg.RelayQuota != nil {
				sr.Post("/{id}/relay-usage", relayUsageReportHandler(sdeps))
				sr.Get("/{id}/relay-usage", relayUsageQueryHandler(sdeps))
			}
			sr.Post("/{id}/path", pathHandler(sdeps))
			sr.Post("/{id}/resume-state", resumeStateHandler(sdeps))
		})
	}

	// checkup 组（PC-02 C9）：POST /relay-offer 体检伪会话票对——GET relay-offer
	// 单票裁剪不变量使取票对无数据源（plan 决策点 2 重开修订产物），独立端点
	// 铸伪会话票对（真实会话票面不外露不变量保持，见 checkup_relayoffer.go）。
	// 挂载前置 = Pool+Signer+Sessions+RelayOffer 四者齐备（nil 容忍沿 sessions 组
	// 判例——party 查询与 minter 是端点本体，缺席不挂）；RelayQuota/Limiter 缺席
	// 由 handler 侧 nil 跳过（A3 口径——GET relay-offer 同款缺省放行形态）。
	if cfg.Pool != nil && cfg.Signer != nil && cfg.Sessions != nil && cfg.RelayOffer != nil {
		r.Route("/api/v1/checkup", func(cr chi.Router) {
			cr.Use(auth.Middleware(cfg.Signer, cfg.Pool))
			cr.Post("/relay-offer", checkupRelayOfferHandler(sessionDeps{
				Pool:       cfg.Pool,
				Sessions:   cfg.Sessions,
				Limiter:    cfg.Limiter,
				RelayOffer: cfg.RelayOffer,
				RelayQuota: cfg.RelayQuota,
			}))
		})
	}

	// uploads 组（U-M1-05 T3）：tus 1.0 降级信令四方法——POST /（Creation 语义，
	// Q2 补契约缺口）与 PATCH/HEAD/DELETE /{upload_id}，全组挂 auth.Middleware
	//（契约 :23 豁免表无 uploads 行）；零限流（Q11）。挂载前置 = Pool+Signer+Tus
	// 三者齐备（nil 容忍沿 devices 口径）。GET /downloads/{file_id} M1 不挂载
	//（Q3——恒错端点比不挂更误导；挂载位：随降级数据面单元落地追加）。
	if cfg.Pool != nil && cfg.Signer != nil && cfg.Tus != nil {
		r.Route("/api/v1/uploads", func(tr chi.Router) {
			tr.Use(auth.Middleware(cfg.Signer, cfg.Pool))
			td := tusDeps{Tus: cfg.Tus}
			tr.Post("/", createUploadHandler(td))
			tr.Patch("/{upload_id}", postUploadPatchHandler(td))
			tr.Head("/{upload_id}", headUploadHandler(td))
			tr.Delete("/{upload_id}", deleteUploadHandler(td))
		})
	}

	// diag 组（U-M1-05 T3）：体检信令三端点——POST /checks（Q5 双语义：发起/上报）、
	// GET /checks/{id}（快照）、GET /policy，全组挂 auth.Middleware；POST 的 IP
	// Check 在 handler 内前置（先于双分支 decode——Q11），GET 不限流（既有口径）。
	// 挂载前置 = Pool+Signer+Diag 三者齐备（nil 容忍沿 devices 口径）。
	if cfg.Pool != nil && cfg.Signer != nil && cfg.Diag != nil {
		r.Route("/api/v1/diag", func(dr chi.Router) {
			dr.Use(auth.Middleware(cfg.Signer, cfg.Pool))
			dd := diagDeps{Diag: cfg.Diag, Pool: cfg.Pool, Limiter: cfg.Limiter}
			// 幂等执法（U-C-01 T3/C-7）：契约 §2.4 强制三端点之三
			dr.Post("/checks", withIdempotency(cfg.IdemStore, postDiagChecksHandler(dd)))
			dr.Get("/checks/{id}", getDiagCheckHandler(dd))
			dr.Get("/policy", getDiagPolicyHandler(dd))
		})
	}

	// internal relay-usage（SEC-05 Task 4；SEC-S4 权威计量通道，契约 §3.10）：
	// m2relay → srv 服务间内部面，不挂 auth.Middleware（Bearer 报告 token 鉴权在
	// handler 内恒时比较）。token 空 = 不注册 = 同路径恒 404（端点存在性即密钥配置
	// 状态，负空间语义）；依赖缺席不挂（缺一不挂口径，sessions 组判例）。env 直读
	// 装配位 = 本函数（main.go 零改动——brief 步骤 4 逐字）。
	if token := os.Getenv("AEROFOLD_RELAY_REPORT_TOKEN"); token != "" &&
		cfg.Pool != nil && cfg.Sessions != nil && cfg.RelayQuota != nil {
		r.Post("/api/v1/internal/relay-usage", internalRelayUsageHandler(sessionDeps{
			Pool:       cfg.Pool,
			Sessions:   cfg.Sessions,
			RelayQuota: cfg.RelayQuota,
		}, token))
	}

	return r, nil
}
