package httpapi

// 幂等执法中间件（U-C-01 T3，C-7 = 契约 §2.4 :84 逐字落地）：仅包裹三端点
// /pair、/sessions/{id}/candidates、/diag/checks（包裹点在 router.go 注册处——
// 恰三处调用 withIdempotency，其余路径结构性直通）。流程：
//  ① 缺头 / ② 头非法（空、>128 字符、非可打印 ASCII）→ 400 VALIDATION_FAILED，
//     details.fields[0]="Idempotency-Key"（字符串数组形 = 全仓约定，禁对象形）；
//  ③ SET idem:v1:{method}:{path}:{key} "IN_FLIGHT" NX EX 86400 原子门——成功放行，
//     响应完成后 SETEX 快照 {status, body_sha256, body}（5xx 则 DEL 占位允许重试）；
//     失败 = GET 旧值：IN_FLIGHT → 409 IDEMPOTENCY_CONFLICT（"request in flight"）；
//     否则比对请求体 sha256：同体重放（原 status+body + 响应头 Idempotency-Replayed:
//     true），异体 → 409 IDEMPOTENCY_CONFLICT。
// 请求体读取上限 1MiB，超限 → 413 PAYLOAD_TOO_LARGE（码表既有，契约 :62）。
// IDEMPOTENCY_CONFLICT 为 v1.2 新增码（plan T5-E4 入契，C-7 授权先用）。

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"io"
	"log/slog"
	"net/http"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/redisc"
)

// 幂等常量（C-7 数值唯一出处）。
const (
	idemHeader       = "Idempotency-Key"
	idemKeyMaxLen    = 128
	idemBodyMaxBytes = 1 << 20 // 1MiB
	idemKeyPrefix    = "idem:v1:"
	idemInFlight     = "IN_FLIGHT"
	idemTTL          = 24 * time.Hour // EX 86400
)

// IdemStore 幂等快照存储最小面（ctx 首参）。Get 保持 redisc.GetString 的 (val, ok, err)
// 三值面——缺键 (ok=false) 与错误分离，中间件对错误 fail-closed（500 不放行，镜像
// ratelimit Check 错误口径）：Redis 不可用时静默放行会把「强制执法」退化为装饰。
type IdemStore interface {
	Get(ctx context.Context, key string) (val string, ok bool, err error)
	SetNX(ctx context.Context, key, val string, ttl time.Duration) (bool, error)
	SetEx(ctx context.Context, key, val string, ttl time.Duration) error
	Del(ctx context.Context, key string) error
}

// rediscIdemStore 把 redisc.Client 适配为 IdemStore。redisc 不直接实现接口：其 Del
// 为变参签名与接口单参形不满足 Go 方法集，且该包承诺「最小命令面」不扩四方法；
// SetEx 走既有 SetString（SET + ttl 与 SETEX 同义），Get 走 GetString。
type rediscIdemStore struct{ c *redisc.Client }

// NewIdemStore 装配点入口（main.go 消费）；返回接口形态防 redisc.Client 泄入路由层。
func NewIdemStore(c *redisc.Client) IdemStore { return rediscIdemStore{c: c} }

func (s rediscIdemStore) Get(ctx context.Context, key string) (string, bool, error) {
	return s.c.GetString(ctx, key)
}

func (s rediscIdemStore) SetNX(ctx context.Context, key, val string, ttl time.Duration) (bool, error) {
	return s.c.SetNX(ctx, key, val, ttl)
}

func (s rediscIdemStore) SetEx(ctx context.Context, key, val string, ttl time.Duration) error {
	return s.c.SetString(ctx, key, val, ttl)
}

func (s rediscIdemStore) Del(ctx context.Context, key string) error {
	return s.c.Del(ctx, key)
}

// idemSnapshot 快照值（JSON 落 Redis）；BodySHA256 = 首次请求体 hex 摘要，重放判定锚。
type idemSnapshot struct {
	Status     int    `json:"status"`
	BodySHA256 string `json:"body_sha256"`
	Body       string `json:"body"`
}

// idemResponseRecorder 捕获 status+body（C-7 机制②：5xx 判定以捕获 status 为准，
// 非 next 链路事后推断）。Flusher 透传：三端点虽为纯 JSON（流式刷新不适用），
// 保留接口断言防上游 middleware（RequestID 等）类型断言踩空；Hijacker 不透传——
// WS 端点不在三端点内，hijack 风险结构性不适用（本注释即说明位）。
type idemResponseRecorder struct {
	http.ResponseWriter
	status int
	body   bytes.Buffer
}

func (w *idemResponseRecorder) WriteHeader(code int) {
	if w.status == http.StatusOK && code != http.StatusOK {
		// 首次 WriteHeader 才生效：net/http 对二次调用已告警，此处只保证捕获值取首拍
		w.status = code
	}
	w.ResponseWriter.WriteHeader(code)
}

func (w *idemResponseRecorder) Write(b []byte) (int, error) {
	w.body.Write(b)
	return w.ResponseWriter.Write(b)
}

func (w *idemResponseRecorder) Flush() {
	if f, ok := w.ResponseWriter.(http.Flusher); ok {
		f.Flush()
	}
}

// IdempotencyMiddleware 构造执法中间件（C-7 签名逐字）。store 错误一律 500 不放行
// （fail-closed，理由见 IdemStore 注释）；快照写失败只记日志——响应已真实完成，
// 快照缺失的代价是下次同 key 请求按在途/异体冲突处理，不得反向 500 打破已成功响应。
func IdempotencyMiddleware(store IdemStore) func(http.Handler) http.Handler {
	return func(next http.Handler) http.Handler {
		return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			key := r.Header.Get(idemHeader)
			// ① 缺头 → 400（details 字符串数组形）
			if key == "" {
				writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", idemHeader+" header is required",
					map[string]any{"fields": []string{idemHeader}})
				return
			}
			// ② 头非法 → 400：>128 字符或含非可打印 ASCII（0x21-0x7E 外，含空格——
			// 头值首尾空格跨客户端修剪行为不一，入键即埋重放歧义）
			if len(key) > idemKeyMaxLen || !isPrintableASCII(key) {
				writeError(w, r, http.StatusBadRequest, "VALIDATION_FAILED", idemHeader+" must be at most 128 printable ASCII characters",
					map[string]any{"fields": []string{idemHeader}})
				return
			}
			// 请求体全量读取（sha256 判定需要）；超 1MiB → 413（LimitReader +1 探越界）
			raw, err := io.ReadAll(io.LimitReader(r.Body, idemBodyMaxBytes+1))
			if err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
			if len(raw) > idemBodyMaxBytes {
				writeError(w, r, http.StatusRequestEntityTooLarge, "PAYLOAD_TOO_LARGE", "request body exceeds 1 MiB", nil)
				return
			}
			r.Body = io.NopCloser(bytes.NewReader(raw))

			// redis key 的 {path} = r.URL.Path 实际路径（含真实 session id——重放域 =
			// 同资源路径，C-7 机制①逐字）；{method} 并入防同路径异方法串键
			redisKey := idemKeyPrefix + r.Method + ":" + r.URL.Path + ":" + key
			acquired, err := store.SetNX(r.Context(), redisKey, idemInFlight, idemTTL)
			if err != nil {
				writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
				return
			}
			if !acquired {
				old, ok, err := store.Get(r.Context(), redisKey)
				if err != nil {
					writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil)
					return
				}
				// SetNX 失败而 GET 无值：占位在两步间被 DEL（5xx 重试窗口的并发请求），
				// 按在途冲突处理最保守——客户端重试即可（占位已不存在，请求会走首次路径）
				if !ok || old == idemInFlight {
					writeError(w, r, http.StatusConflict, "IDEMPOTENCY_CONFLICT", "request in flight", nil)
					return
				}
				var snap idemSnapshot
				if err := json.Unmarshal([]byte(old), &snap); err != nil {
					// 快照损坏属数据被外部改动：fail-closed 409，不放行重复处理
					writeError(w, r, http.StatusConflict, "IDEMPOTENCY_CONFLICT", "request in flight", nil)
					return
				}
				if sha256Hex(raw) != snap.BodySHA256 {
					writeError(w, r, http.StatusConflict, "IDEMPOTENCY_CONFLICT", idemHeader+" reused with different request body", nil)
					return
				}
				// 同体重放：原 status+body + Idempotency-Replayed: true（契约逐字）
				w.Header().Set("Idempotency-Replayed", "true")
				w.Header().Set("Content-Type", "application/json; charset=utf-8")
				w.WriteHeader(snap.Status)
				_, _ = w.Write([]byte(snap.Body))
				return
			}

			// 首次放行：捕获 status+body 后按结果落快照或清占位
			rec := &idemResponseRecorder{ResponseWriter: w, status: http.StatusOK}
			next.ServeHTTP(rec, r)
			if rec.status >= 500 {
				// 5xx：DEL 占位允许重试（C-7 逐字）；DEL 失败只记日志——占位 TTL 兜底
				if dErr := store.Del(r.Context(), redisKey); dErr != nil {
					slog.Error("idempotency del inflight failed", "key", redisKey, "err", dErr)
				}
				return
			}
			snap, _ := json.Marshal(idemSnapshot{
				Status:     rec.status,
				BodySHA256: sha256Hex(raw),
				Body:       rec.body.String(),
			})
			if err := store.SetEx(r.Context(), redisKey, string(snap), idemTTL); err != nil {
				slog.Error("idempotency snapshot store failed", "key", redisKey, "err", err)
			}
		})
	}
}

// withIdempotency 路由注册唯一包裹口：IdemStore 缺席原样返回（nil 容忍，单测环境
// 不装配 Redis；main.go 生产恒装配）。三端点包裹点必须且只能经此（router.go 恰三处）。
func withIdempotency(store IdemStore, h http.HandlerFunc) http.HandlerFunc {
	if store == nil {
		return h
	}
	mw := IdempotencyMiddleware(store)
	return mw(h).ServeHTTP
}

// isPrintableASCII 报告 s 是否全部为可打印可见 ASCII（0x21-0x7E，不含空格）。
func isPrintableASCII(s string) bool {
	for i := 0; i < len(s); i++ {
		if s[i] < 0x21 || s[i] > 0x7E {
			return false
		}
	}
	return len(s) > 0
}

// sha256Hex 请求体摘要（hex 小写，镜像 devices.go fingerprintHex 口径）。
func sha256Hex(b []byte) string {
	sum := sha256.Sum256(b)
	return hex.EncodeToString(sum[:])
}
