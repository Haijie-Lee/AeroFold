package httpapi

import (
	"crypto/ed25519"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"errors"
	"net/http"
	"time"

	"github.com/go-chi/chi/v5"
	"github.com/jackc/pgx/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/auth"
	"github.com/Haijie-Lee/AeroFold/server/internal/presence"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// 设备注册与挑战-响应鉴权端点（契约 §2.2/§2.3 + plan REVISION v1.1）。
// 错误码字面值严格取契约（R-CONTRACT-1）：VALIDATION_FAILED/400、
// DEVICE_AUTH_FAILED/401、DEVICE_REVOKED/403（SEC-02 吊销不复活）、
// RATE_LIMITED/429（Task 6 限流接线）、INTERNAL_ERROR/500——本文件无私造码。
// 私钥边界（F8）：服务端只收公钥与签名，注册/验签全程不出现设备私钥。

// deviceIDPrefix + 22 字符 base64url 随机 = device_id 形态（plan 常量单一出处）；
// key_id 的 key_ 形态属 Task 5，勿在此实现。
const deviceIDPrefix = "dev_"

// entropyForRawURL22 返回使 base64.RawURLEncoding 恰得 22 字符所需字节数（16）。
const deviceIDEntropy = 16

type registerRequest struct {
	PublicKey string `json:"public_key"`
	Platform  string `json:"platform"`
	Name      string `json:"name"`
}

// registerResponse 形状钉自端点表：200 {"device_id","server_nonce"}——注册即返回
// 新挑战（幂等重注册同样发新 nonce），客户端无需再打一次 challenge。
type registerResponse struct {
	DeviceID    string `json:"device_id"`
	ServerNonce string `json:"server_nonce"`
}

type challengeRequest struct {
	DeviceID string `json:"device_id"`
}

type challengeResponse struct {
	Nonce     string `json:"nonce"`
	ExpiresAt string `json:"expires_at"`
}

type tokenRequest struct {
	DeviceID  string `json:"device_id"`
	Nonce     string `json:"nonce"`
	Signature string `json:"signature"`
}

// tokenResponse 形状钉自端点表：{"device_token","token_type":"Bearer","expires_at"}。
type tokenResponse struct {
	DeviceToken string `json:"device_token"`
	TokenType   string `json:"token_type"`
	ExpiresAt   string `json:"expires_at"`
}

// maxJSONBodyBytes JSON 请求体统一上限 1 MiB（SEC-S3；idempotency 三端点同值先例
// idemBodyMaxBytes——idempotency 中间件已重置体 ≤1MiB，本闸再包一层不截断）。
const maxJSONBodyBytes = 1 << 20

// decodeJSON 解码 JSON 请求体；体超 1 MiB → 413 PAYLOAD_TOO_LARGE（SEC-S3），
// 其余解码失败 → 400 VALIDATION_FAILED 并返回 false。
func decodeJSON(w http.ResponseWriter, r *http.Request, dst any) bool {
	r.Body = http.MaxBytesReader(w, r.Body, maxJSONBodyBytes)
	if err := json.NewDecoder(r.Body).Decode(dst); err != nil {
		var maxErr *http.MaxBytesError
		if errors.As(err, &maxErr) {
			writeError(w, r, http.StatusRequestEntityTooLarge, "PAYLOAD_TOO_LARGE",
				"request body exceeds 1 MiB", nil)
			return false
		}
		writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "request body is not valid JSON", nil)
		return false
	}
	return true
}

// newDeviceID 生成 dev_+22 字符 base64url 随机 id；crypto/rand 失败直接报错
// （ID 熵不足绝不可静默降级）。
func newDeviceID() (string, error) {
	raw := make([]byte, deviceIDEntropy)
	if _, err := rand.Read(raw); err != nil {
		return "", err
	}
	return deviceIDPrefix + base64.RawURLEncoding.EncodeToString(raw), nil
}

// fingerprintHex = hex(sha256(public_key)) 小写（plan 注册语义）。
func fingerprintHex(pub []byte) string {
	sum := sha256.Sum256(pub)
	return hex.EncodeToString(sum[:])
}

// registerHandler POST /api/v1/devices/register（免鉴权）。
// 幂等 upsert by public_key：存在 → 复用 device_id + platform/name 覆盖 + last_seen_at=now；
// **revoked_at 不重置**（SEC-02：吊销态不随免鉴权 register 复活）——已吊销 → 403
// DEVICE_REVOKED（fail-fast：不签发 nonce）。不存在 → 新 device_id（revoked_at 列默认 NULL）。
// 单条 INSERT ... ON CONFLICT (public_key) DO UPDATE 实现，天然免并发注册竞态。
// 限流（SEC-02 接线）：IP 维 Check 先于读体（超限 IP 不进入 JSON 解析——S2+S3 叠加面；
// 与 challenge 的 decode-先序相反系有意：register 是唯一免鉴权写路径）；成功 Record(true)
// 镜像 challenge、403 路径 Record(false)（KI-008 语义：可疑尝试计数）。
func registerHandler(pool *store.Pool, nonces *auth.NonceStore, limiter *ratelimit.Limiter) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		now := time.Now().UTC()
		if limiter != nil {
			allowed, retryAfter, err := limiter.Check(r.Context(), ratelimit.KindIP, clientIP(r), now)
			if err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
			if !allowed {
				writeRateLimited(w, r, retryAfter)
				return
			}
		}
		var req registerRequest
		if !decodeJSON(w, r, &req) {
			return
		}
		pub, err := base64.StdEncoding.DecodeString(req.PublicKey)
		switch {
		case err != nil || len(pub) != ed25519.PublicKeySize:
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "public_key must be base64std of 32-byte ed25519 public key", nil)
			return
		case req.Platform == "" || len(req.Platform) > 64:
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "platform is required and must be at most 64 characters", nil)
			return
		case req.Name == "" || len(req.Name) > 128:
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "name is required and must be at most 128 characters", nil)
			return
		}

		deviceID, err := newDeviceID()
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		// 冲突分支复用既有 device_id（RETURNING 取真实落库值）；EXCLUDED.* = 本次请求值。
		// SEC-02：SET 去 revoked_at=NULL——吊销态存续由 RETURNING revoked_at 判定收口
		upsert := `INSERT INTO devices (device_id, public_key, fingerprint, platform, name, last_seen_at)
		           VALUES ($1, $2, $3, $4, $5, $6)
		           ON CONFLICT (public_key) DO UPDATE
		             SET platform = EXCLUDED.platform,
		                 name = EXCLUDED.name, last_seen_at = EXCLUDED.last_seen_at
		           RETURNING device_id, revoked_at`
		var revokedAt *time.Time
		err = pool.QueryRow(r.Context(), upsert,
			deviceID, pub, fingerprintHex(pub), req.Platform, req.Name, now).Scan(&deviceID, &revokedAt)
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		if revokedAt != nil {
			// 吊销设备重注册：计 IP 维可疑尝试（KI-008 语义）后 403，不签发 nonce
			if limiter != nil {
				if err := limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), false, now); err != nil {
					writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
					return
				}
			}
			writeError(w, r, http.StatusForbidden, "DEVICE_REVOKED", "device is revoked", nil)
			return
		}

		nonce, _, err := nonces.Issue(deviceID, now)
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		if limiter != nil {
			if err := limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), true, now); err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
		}
		writeJSON(w, http.StatusOK, registerResponse{DeviceID: deviceID, ServerNonce: nonce})
	}
}

// writeRateLimited 输出契约 429 RATE_LIMITED 信封；retry_after_seconds 为 int 秒
// （向上取整：剩余 <1s 时截断会序列化成 0，误导客户端立即重试）。
func writeRateLimited(w http.ResponseWriter, r *http.Request, retryAfter time.Duration) {
	secs := int((retryAfter + time.Second - 1) / time.Second)
	if secs < 0 {
		secs = 0
	}
	writeError(w, r, http.StatusTooManyRequests, "RATE_LIMITED", "rate limit exceeded",
		map[string]any{"retry_after_seconds": secs})
}

// challengeHandler POST /api/v1/devices/auth/challenge（免鉴权）。
// device 查无或已 revoked → 401 DEVICE_AUTH_FAILED（端点表错误列逐字）。
func challengeHandler(pool *store.Pool, nonces *auth.NonceStore, limiter *ratelimit.Limiter) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		var req challengeRequest
		if !decodeJSON(w, r, &req) {
			return
		}
		if req.DeviceID == "" {
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "device_id is required", nil)
			return
		}

		// 限流（Task 6 接线）：IP 维 Check 在业务前拒绝已超限主体（429 携
		// retry_after_seconds）；Limiter nil 跳过（A3 nil 容忍——单测环境不装配，
		// main.go 装配后恒非 nil）。窗口计时取同一 now，后续 Record 沿用。
		now := time.Now().UTC()
		if limiter != nil {
			allowed, retryAfter, err := limiter.Check(r.Context(), ratelimit.KindIP, clientIP(r), now)
			if err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
			if !allowed {
				writeRateLimited(w, r, retryAfter)
				return
			}
		}

		var ok bool
		err := pool.QueryRow(r.Context(),
			`SELECT true FROM devices WHERE device_id = $1 AND revoked_at IS NULL`,
			req.DeviceID).Scan(&ok)
		if errors.Is(err, pgx.ErrNoRows) {
			// 401 而非 404：不向未认证方泄露 device_id 存在性（端点表无 404 行）
			// KI-008（U-C-01 T1）：401 计入 IP 维（撤销「401 不计数」，堵无限打 DB 盲区）
			if limiter != nil {
				if err := limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), false, now); err != nil {
					writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
					return
				}
			}
			writeError(w, r, http.StatusUnauthorized, "DEVICE_AUTH_FAILED", "device not found or revoked", nil)
			return
		}
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}

		nonce, expiresAt, err := nonces.Issue(req.DeviceID, now)
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		// IP 维 Record(ok=true)：挑战成功留痕；429（Check 拒绝）无 Record 点不计数。
		// 401 分支自 U-C-01 T1 起计 Record(false)（KI-008 关闭，撤销 U-M1-03
		// 「401 不计数」复议结论：垃圾请求不计锁可无限打 DB）
		if limiter != nil {
			if err := limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), true, now); err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
		}
		writeJSON(w, http.StatusOK, challengeResponse{
			Nonce:     nonce,
			ExpiresAt: expiresAt.Format(time.RFC3339),
		})
	}
}

// tokenHandler POST /api/v1/devices/auth/token（免鉴权）。
// 顺序（编排裁定「先 Consume 后验签，更严」）：双维 Check（device+IP）→ Consume
// （原子，烧掉 nonce）→ 查 device 公钥 → 归属交叉核对 → ed25519.Verify(CanonicalNonce)
// → Record(ok=验签结果) → Signer.Issue。
// 验签失败 / nonce 无效·已用·过期 / token 签发失败统一 401 DEVICE_AUTH_FAILED（端点表同码）。
func tokenHandler(pool *store.Pool, nonces *auth.NonceStore, signer *auth.Signer, limiter *ratelimit.Limiter) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		var req tokenRequest
		if !decodeJSON(w, r, &req) {
			return
		}
		sig, err := base64.StdEncoding.DecodeString(req.Signature)
		switch {
		case req.DeviceID == "" || req.Nonce == "":
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "device_id and nonce are required", nil)
			return
		case err != nil || len(sig) != ed25519.SignatureSize:
			writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", "signature must be base64std of 64-byte ed25519 signature", nil)
			return
		}

		// 限流（Task 6 接线）：device+IP 双维 Check 先于 nonce 消耗与验签
		//（被拒请求不烧 nonce、不计失败）；Limiter nil 跳过（A3 nil 容忍）。
		now := time.Now().UTC()
		if limiter != nil {
			allowed, retryAfter, err := limiter.Check(r.Context(), ratelimit.KindDevice, req.DeviceID, now)
			if err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
			if !allowed {
				writeRateLimited(w, r, retryAfter)
				return
			}
			allowed, retryAfter, err = limiter.Check(r.Context(), ratelimit.KindIP, clientIP(r), now)
			if err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
			if !allowed {
				writeRateLimited(w, r, retryAfter)
				return
			}
		}

		// F3/F4：条件 UPDATE 原子消耗——并发重放恰一成功，验证耗时窗口内不可重放
		nonceOwner, err := nonces.Consume(req.Nonce, now)
		if err != nil {
			if errors.Is(err, auth.ErrNonce) {
				// KI-008（U-C-01 T1）：验签前 401 三分支计 IP 维失败，防分支绕过计数
				if limiter != nil {
					if err := limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), false, now); err != nil {
						writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
						return
					}
				}
				writeError(w, r, http.StatusUnauthorized, "DEVICE_AUTH_FAILED", "nonce invalid or consumed", nil)
				return
			}
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}

		var pub []byte
		err = pool.QueryRow(r.Context(),
			`SELECT public_key FROM devices WHERE device_id = $1 AND revoked_at IS NULL`,
			req.DeviceID).Scan(&pub)
		if errors.Is(err, pgx.ErrNoRows) {
			if limiter != nil {
				if err := limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), false, now); err != nil {
					writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
					return
				}
			}
			writeError(w, r, http.StatusUnauthorized, "DEVICE_AUTH_FAILED", "device not found or revoked", nil)
			return
		}
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		// nonce 归属与请求 device_id 交叉核对：堵「A 的 nonce + B 的公钥」组合攻击
		if nonceOwner != req.DeviceID {
			if limiter != nil {
				if err := limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), false, now); err != nil {
					writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
					return
				}
			}
			writeError(w, r, http.StatusUnauthorized, "DEVICE_AUTH_FAILED", "nonce does not belong to device", nil)
			return
		}
		// F8：只验签名（ CanonicalNonce = prefix+nonce 的 UTF-8 字节），服务端无私钥
		verified := ed25519.Verify(pub, []byte(auth.CanonicalNoncePrefix+req.Nonce), sig)

		// Record(ok=验签结果)（Task 6 接线）：device 维仅失败计数（暴力破解锁来源）、
		// IP 维全计数；401 与发 token 两路都先留痕——第 5 次失败请求本身回 401，
		// 锁自下一请求起经 Check 生效（R-RATELIMIT-SURFACE）
		if limiter != nil {
			if err := limiter.Record(r.Context(), ratelimit.KindDevice, req.DeviceID, verified, now); err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
			if err := limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), verified, now); err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
		}
		if !verified {
			writeError(w, r, http.StatusUnauthorized, "DEVICE_AUTH_FAILED", "signature verification failed", nil)
			return
		}

		tokenStr, expiresAt, err := signer.Issue(req.DeviceID, now)
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		writeJSON(w, http.StatusOK, tokenResponse{
			DeviceToken: tokenStr,
			TokenType:   "Bearer",
			ExpiresAt:   expiresAt.Format(time.RFC3339),
		})
	}
}

// mountDevicesRoutes 在 Pool 与 Signer 齐备时挂载 devices 组（A3 nil 容忍：二者缺一不挂）。
// register/challenge/token 免鉴权；challenge/token 的限流经 limiter 注入（nil 跳过）；
// /me 子路由（Task 4）经 auth.Middleware 保护——
// F6：中间件每请求实时校验 devices.revoked_at，DELETE me 后旧 token 即由它拦截为 401。
func mountDevicesRoutes(r chi.Router, pool *store.Pool, nonces *auth.NonceStore, signer *auth.Signer, limiter *ratelimit.Limiter) {
	r.Post("/register", registerHandler(pool, nonces, limiter))
	r.Post("/auth/challenge", challengeHandler(pool, nonces, limiter))
	r.Post("/auth/token", tokenHandler(pool, nonces, signer, limiter))
	r.Group(func(mr chi.Router) {
		mr.Use(auth.Middleware(signer, pool))
		mr.Get("/me", meHandler(pool))
		mr.Patch("/me", patchMeHandler(pool))
		mr.Delete("/me", deleteMeHandler(pool))
	})
}

// devicePresenceResponse 形状钉自端点表（:124 逐字三键）：恰
// {"device_id","online","last_seen_at"}；last_seen_at 可空（RFC3339 UTC 出口纪律）。
type devicePresenceResponse struct {
	DeviceID   string  `json:"device_id"`
	Online     bool    `json:"online"`
	LastSeenAt *string `json:"last_seen_at"`
}

// devicePresenceHandler GET /api/v1/devices/{id}/presence（U-M1-03 追加派工：plan §4
// 端点表 :124 + R-PAIR-STATUS-404）。限流对齐 challengeHandler 口径：IP 维 Check 业务
// 前置（429 携 retry_after_seconds）、成功路径 Record(ok=true)、Record 失败 500 不放行、
// Limiter nil 跳过（A3）。R-PAIR-STATUS-404：未知 device_id 不查存在性——presence.Status
// 的 Redis 未命中回退 devices.last_seen_at，行查无返回 (false, nil, nil)，恰为响应的
// online:false + last_seen_at:null；device_id 回显路径参数原样。
// plan §6 签名为单参 (p *presence.Service)：IP 维限流是端点表错误列要求（追加派工
// 明确「对齐 challenge 端点口径」），limiter 形参为该矛盾的补充，偏差随报告登记。
func devicePresenceHandler(p *presence.Service, limiter *ratelimit.Limiter) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		if _, ok := authedDeviceID(w, r); !ok {
			return
		}
		now := time.Now().UTC()
		if limiter != nil {
			allowed, retryAfter, err := limiter.Check(r.Context(), ratelimit.KindIP, clientIP(r), now)
			if err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
			if !allowed {
				writeRateLimited(w, r, retryAfter)
				return
			}
		}
		deviceID := chi.URLParam(r, "id")
		online, lastSeen, err := p.Status(r.Context(), deviceID)
		if err != nil {
			writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
			return
		}
		if limiter != nil {
			if err := limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), true, now); err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
		}
		resp := devicePresenceResponse{DeviceID: deviceID, Online: online}
		if lastSeen != nil {
			// parked 指针：pgx 回程 time 落 time.Local，出口必须 UTC 归一（me.go 同注释）
			utc := lastSeen.UTC().Format(time.RFC3339)
			resp.LastSeenAt = &utc
		}
		writeJSON(w, http.StatusOK, resp)
	}
}
