package httpapi

// WS 端点 GET /api/v1/ws（契约 §4.1）：升级后首帧设备签名鉴权（失败统一 close 4401，
// 不区分原因防探测、不写 HTTP 信封——连接已升级）；鉴权成功 → presence.Connect →
// Hub 注册 → Replay → 上线推送 → 读循环（45 s 离线判定 = 每连接定时器，禁轮询，
// Review Focus 1）+ 服务端心跳。
// 事件面（U-M2-03 T3 起为注册表分发，C.12）：入站 device.online 保留内联判定语义
//（等价 Touch）；其余查 Inbound 注册表——未注册 type → debug 忽略不关连接
//（契约 §0 健壮性零回归）+ bad 计数；命中 → 每连接令牌桶限流（G6）→ 同步调
// handler。出站事件由 Hub 投递，事件名逐字 SRS §6.6（R-CONTRACT-2）。

import (
	"context"
	"crypto/ed25519"
	"encoding/base64"
	"encoding/json"
	"errors"
	"log/slog"
	"net/http"
	"sync"
	"sync/atomic"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/auth"
	"github.com/Haijie-Lee/AeroFold/server/internal/obs"
	"github.com/Haijie-Lee/AeroFold/server/internal/presence"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
)

// deviceOnlineEvent 入站事件名（SRS §6.6 逐字，R-CONTRACT-2）。
const deviceOnlineEvent = "device.online"

// wsInboundUnknown 未注册/解帧失败 type 的计数 label 字面（§3.8：不取原始字符串
// ——攻击者可构造任意 type，直塞 label 会撑爆基数，litmus C8）。
const wsInboundUnknown = "unknown"

// InboundHandler 入站注册表处理器签名（U-M2-03 T3，C.12）：payload = 信封内
// payload 原文，目标形态由各注册闭包自行解析（解析失败自归 bad 计数——分发面
// 不感知各事件的 shape）。同步调用；错误不回错误帧（G6，由闭包内部消化）。
type InboundHandler func(ctx context.Context, deviceID string, payload json.RawMessage)

// wsDeps WS 端点聚合注入（plan §6 逐字）；OnPeerOffline 钩子由 Task 6 注入具体实现
// （session.PauseByPeerOffline + transfer.paused 推送），nil 容忍跳过——T3 不反向依赖
// session 包（任务序解耦），T3 测试以计数闭包断言「恰 1 次 + 参数正确」。
type wsDeps struct {
	Pool     *store.Pool
	Signer   *auth.Signer
	Nonces   *auth.NonceStore
	Presence *presence.Service
	Hub      *ws.Hub
	Limiter  *ratelimit.Limiter
	Clock    ws.Clock
	// Inbound 入站事件注册表（U-M2-03 T3，C.12）：type → 载荷处理器。未注册
	// type → 既有「忽略不断链」（§0 零回归）；device.online 不入表（内联语义
	// 保留）。nil/缺注册 = 纯透传面，主链路不受影响。
	Inbound map[string]InboundHandler
	// InboundRate 每连接入站令牌桶速率 msg/s（桶容量=速率，G9
	// AEROFOLD_WS_INBOUND_RATE；env 解析归 T5 装配注入，0 → 桶构造处出厂默认）。
	InboundRate int
	// OnPeerOffline 为「本机某设备判定离线」钩子；nil → 跳过（T3 独立可测）。
	OnPeerOffline func(ctx context.Context, deviceID string, lastSeen time.Time)
}

// wsAuthFrame 鉴权首帧（契约 §4.1 + A3）：与 POST /devices/auth/token 请求体同形
// 三字段 + 可选 last_seq（缺省 0 = 不补发）。
type wsAuthFrame struct {
	DeviceID  string `json:"device_id"`
	Nonce     string `json:"nonce"`
	Signature string `json:"signature"`
	LastSeq   uint64 `json:"last_seq"`
}

func wsHandler(d wsDeps) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		conn, err := ws.Accept(w, r)
		if err != nil {
			return // 握手拒绝：库已写出 HTTP 响应（405/400/426，纯状态码）
		}
		conn.SetReadLimit(ws.MaxMessageBytes)
		// 路由挂载已保证 Clock 非 nil（§9）；此处兜底使 handler 独立可用
		clock := d.Clock
		if clock == nil {
			clock = ws.NewRealClock()
		}

		deviceID, lastSeq, now, ok := wsAuthenticate(conn, r, d, clock)
		if !ok {
			return // WriteClose(4401) 已统一执行（含窗口超时）
		}
		wsServe(r.Context(), conn, d, clock, deviceID, lastSeq, now)
	}
}

// wsAuthenticate 首帧设备签名鉴权（brief ③ 检查序逐字）：
// 鉴权窗口 = clock.AfterFunc(AuthTimeout, close4401)（主路径，fakeClock 可推进）+
// SetReadDeadline 兜底（首帧读毕必须清除，防误杀读循环）；顺序：首帧（必须 text）→
// JSON 形态校验 → 限流双维 Check → Consume → 查公钥（revoked_at IS NULL）→ 归属
// 核对 → ed25519.Verify → Record 双维（ok=验签结果，对齐 tokenHandler 口径）。
// 任一步失败 → WriteClose(CloseAuthFailed, "auth failed") 并返回（统一码防探测）。
func wsAuthenticate(conn *ws.Conn, r *http.Request, d wsDeps, clock ws.Clock) (deviceID string, lastSeq uint64, now time.Time, ok bool) {
	close4401 := func() {
		ctx, cancel := context.WithTimeout(context.Background(), ws.OpTimeout)
		defer cancel()
		_ = conn.WriteClose(ctx, ws.CloseAuthFailed, "auth failed")
	}
	// 兜底 deadline 与主路径同窗：fakeClock 场景它由真实时间承载（测试不推进真实时间、
	// 恒晚于 fakeClock 推进触发）；生产两者近似对齐
	_ = conn.SetReadDeadline(clock.Now().Add(ws.AuthTimeout))
	authTimer := clock.AfterFunc(ws.AuthTimeout, close4401)

	kind, payload, err := conn.ReadMessage(r.Context())
	if err != nil {
		// 窗口超时（timer 已发 4401，此处幂等）或客户端断开——统一 4401 口径
		authTimer.Stop()
		close4401()
		return "", 0, time.Time{}, false
	}
	authTimer.Stop()
	_ = conn.SetReadDeadline(time.Time{}) // 兜底 deadline 只辖首帧，读循环前必须清除

	fail := func() (string, uint64, time.Time, bool) {
		close4401()
		return "", 0, time.Time{}, false
	}

	if kind != ws.MessageText {
		return fail() // 契约：首帧为 text JSON（binary 亦判鉴权失败，不区分原因）
	}
	var f wsAuthFrame
	if err := json.Unmarshal(payload, &f); err != nil {
		return fail()
	}
	sig, err := base64.StdEncoding.DecodeString(f.Signature)
	if f.DeviceID == "" || f.Nonce == "" || err != nil || len(sig) != ed25519.SignatureSize {
		return fail()
	}

	now = clock.Now().UTC()
	// 限流双维 Check（nil 容忍沿用 A3）；Check 内部错误同回 4401（升级后无信封），
	// 服务端日志留因
	if d.Limiter != nil {
		allowed, _, err := d.Limiter.Check(r.Context(), ratelimit.KindDevice, f.DeviceID, now)
		if err != nil {
			slog.Error("ws auth limiter check failed", "kind", ratelimit.KindDevice, "err", err)
			return fail()
		}
		if !allowed {
			return fail()
		}
		allowed, _, err = d.Limiter.Check(r.Context(), ratelimit.KindIP, clientIP(r), now)
		if err != nil {
			slog.Error("ws auth limiter check failed", "kind", ratelimit.KindIP, "err", err)
			return fail()
		}
		if !allowed {
			return fail()
		}
	}

	nonceOwner, err := d.Nonces.Consume(f.Nonce, now)
	if err != nil {
		if !errors.Is(err, auth.ErrNonce) {
			slog.Error("ws auth consume failed", "err", err)
		}
		return fail() // 无效/已用/过期与 DB 错统一 4401，不泄露可枚举状态
	}

	var pub []byte
	err = d.Pool.QueryRow(r.Context(),
		`SELECT public_key FROM devices WHERE device_id = $1 AND revoked_at IS NULL`,
		f.DeviceID).Scan(&pub)
	if err != nil {
		if !errors.Is(err, pgx.ErrNoRows) {
			slog.Error("ws auth device query failed", "err", err)
		}
		return fail() // 不存在/已吊销与 DB 错统一 4401
	}
	// 归属交叉核对：堵「A 的 nonce + B 的公钥」组合攻击（对齐 tokenHandler）
	if nonceOwner != f.DeviceID {
		return fail()
	}
	verified := ed25519.Verify(pub, []byte(auth.CanonicalNoncePrefix+f.Nonce), sig)

	// Record 双维 ok=验签结果（tokenHandler 同口径：device 维失败计数触发落锁、
	// IP 维全计数；第 5 次失败的连接本身已 4401，锁自下一连接起经 Check 生效）
	if d.Limiter != nil {
		if err := d.Limiter.Record(r.Context(), ratelimit.KindDevice, f.DeviceID, verified, now); err != nil {
			slog.Error("ws auth limiter record failed", "kind", ratelimit.KindDevice, "err", err)
			return fail()
		}
		if err := d.Limiter.Record(r.Context(), ratelimit.KindIP, clientIP(r), verified, now); err != nil {
			slog.Error("ws auth limiter record failed", "kind", ratelimit.KindIP, "err", err)
			return fail()
		}
	}
	if !verified {
		return fail()
	}
	return f.DeviceID, f.LastSeq, now, true
}

// defaultWSInboundRate 入站令牌桶出厂默认（G9：AEROFOLD_WS_INBOUND_RATE=20；
// env 解析归 T5 装配，此处是 0 值兜底口径的唯一出处）。桶容量=速率（§3.6：
// 「连发第 21 条触发 slow」即 capacity=20 口径）。
const defaultWSInboundRate = 20

// inboundBucket 每连接入站令牌桶（G6；手写不引 x/time——G2，relay.Shaper 同判）：
// 容量=速率，构造即满桶，时间按线性速率回流。读写都在读循环单 goroutine，
// 仍上锁（与「定时器跨 goroutine」同源的防御性口径，成本可忽略）。
type inboundBucket struct {
	rate   int
	clock  ws.Clock // 速率与时钟均经构造参数注入（exit-gate F6：fakeClock 推进可确定性测「恰 5 slow」）
	mu     sync.Mutex
	tokens float64
	last   time.Time
}

// newInboundBucket 构造满桶；rate ≤ 0 → 出厂默认（装配未注入时的兜底口径）。
func newInboundBucket(rate int, clock ws.Clock) *inboundBucket {
	if rate <= 0 {
		rate = defaultWSInboundRate
	}
	return &inboundBucket{rate: rate, clock: clock, tokens: float64(rate), last: clock.Now()}
}

// Allow 消一枚令牌；不足即 false（不预支不排队——超限静默丢弃口径）。
func (b *inboundBucket) Allow() bool {
	b.mu.Lock()
	defer b.mu.Unlock()
	now := b.clock.Now()
	if el := now.Sub(b.last); el > 0 {
		b.tokens += el.Seconds() * float64(b.rate)
		if full := float64(b.rate); b.tokens > full {
			b.tokens = full // 封顶容量
		}
		b.last = now
	}
	if b.tokens < 1 {
		return false
	}
	b.tokens--
	return true
}

// wsDispatchInbound 入站事件分发（U-M2-03 T3 步骤②，C.12 注册表语义）：
// 信封解 type/payload → 查注册表（device.online 内联保留：Touch 已在读循环
// 先行，此处只参与同桶限流与计数）→ 未注册/解帧失败 → 既有「忽略不断链」+
// bad（label 记字面 unknown）→ 命中 → 每连接令牌桶 → 超限 slow 静默（不回
// 错误帧）→ 同步调 handler。
// 计数口径（终审 P1-1）：每帧全链路恰一次 result 自增——分发面只记「可路由
// 性」（bad/slow；device.online 内联无 handler，分发即成功记 ok），注册 type
// 的 ok/bad 由注册闭包按内容级结果自计（candidatesInboundHandler）。分发面
// 预记 ok 会与闭包叠加成每帧 +2，坏内容帧更落 ok+bad 双标。
// label 纪律（C8）：进入计数的 type 恒为 unknown 字面或已过注册闸的注册名
// （map 键闭集/device.online 常量），线上原始字符串到不了 label。
func wsDispatchInbound(ctx context.Context, d wsDeps, inbound *inboundBucket, deviceID string, payload []byte) {
	var m struct {
		Type    string          `json:"type"`
		Payload json.RawMessage `json:"payload"`
	}
	if err := json.Unmarshal(payload, &m); err != nil {
		obs.CountWSInbound(wsInboundUnknown, "bad")
		slog.Debug("ws inbound frame ignored", "device_id", deviceID, "err", err)
		return
	}
	handler, registered := d.Inbound[m.Type]
	if !registered && m.Type != deviceOnlineEvent {
		// 契约 §0：未处理事件读 type → debug 忽略且不关连接（零回归）
		obs.CountWSInbound(wsInboundUnknown, "bad")
		slog.Debug("ws inbound event ignored", "type", m.Type, "device_id", deviceID)
		return
	}
	if !inbound.Allow() {
		obs.CountWSInbound(m.Type, "slow")
		return
	}
	if registered {
		// ok/bad 由闭包按内容级结果自计（每帧恰一次 result 的闭包半边）
		handler(ctx, deviceID, m.Payload)
		return
	}
	// device.online 内联（无 handler）：分发即成功 → ok（唯一在分发面记 ok 的路径）
	obs.CountWSInbound(m.Type, "ok")
}

// wsServe 鉴权成功后的连接生命周期：presence 上线 → Hub 注册 → 补发 → 上线推送 →
// 读循环（每入站数据帧刷新 45 s 离线定时器）+ 心跳旁路；fire 与读循环退出共用同一
// sync.Once 清理（幂等——客户端 close 与定时器双触发只执行一次）。
func wsServe(ctx context.Context, conn *ws.Conn, d wsDeps, clock ws.Clock, deviceID string, lastSeq uint64, now time.Time) {
	outbound := ws.NewOutbound(conn, clock)
	// 每连接入站令牌桶（G6）：随连接生灭，速率取装配注入值（0 → 出厂默认）。
	// 变量名避让读循环既有 inbound 时间戳局部变量
	bucket := newInboundBucket(d.InboundRate, clock)

	// lastInbound 由读循环写、清理路径读（跨 goroutine）——atomic 承载（UnixNano）
	var lastInbound atomic.Int64
	lastInbound.Store(now.UnixNano()) // 鉴权首帧即最后入站帧

	// 定时器变量由读循环（Stop+重建）与清理路径（Stop）跨 goroutine 触碰，tmu 串行化
	var tmu sync.Mutex
	var offline, ping ws.Stopper

	var cleanupOnce sync.Once
	cleanup := func() {
		cleanupOnce.Do(func() {
			tmu.Lock()
			if offline != nil {
				offline.Stop()
			}
			if ping != nil {
				ping.Stop()
			}
			tmu.Unlock()
			// 客户端断开时 r.Context() 已取消：清理的 PG/Redis 写用背景有界上下文
			cctx, cancel := context.WithTimeout(context.Background(), ws.OpTimeout)
			defer cancel()
			lastSeen := time.Unix(0, lastInbound.Load()).UTC()
			if err := d.Presence.Disconnect(cctx, deviceID, lastSeen); err != nil {
				slog.Error("ws presence disconnect failed", "device_id", deviceID, "err", err)
			}
			d.Hub.Remove(deviceID, outbound)
			// 0 投递记 warn（hub 注释承诺 + 风险登记「单实例假设」行的第一观测点）；
			// 多数设备无订阅者属常态，warn 仅作观测不告警，不含敏感值
			if n := d.Hub.NotifyPresence(deviceID, false, lastSeen); n == 0 {
				slog.Warn("ws presence notify delivered to 0 subscribers",
					"event", ws.EventDevicePresence, "device_id", deviceID, "online", false)
			}
			_ = conn.WriteClose(cctx, ws.CloseHeartbeatTimeout, "heartbeat timeout")
			if d.OnPeerOffline != nil {
				d.OnPeerOffline(cctx, deviceID, lastSeen) // Task 6 注入；最后调用（brief 顺序逐字）
			}
		})
	}

	if err := d.Presence.Connect(ctx, deviceID, now); err != nil {
		slog.Error("ws presence connect failed", "device_id", deviceID, "err", err)
		closeWithCode(conn, ws.CloseInternalError, "internal error")
		return
	}
	d.Hub.Add(deviceID, outbound)
	if lastSeq > 0 {
		// A3：仅首帧可选 last_seq > 0 时补发缓冲内 seq > last_seq 的条目；
		// 补发失败 = 连接已坏 → 走统一清理（移除注册 + 离线推送 + 关闭）
		if err := outbound.Replay(lastSeq); err != nil {
			slog.Warn("ws replay failed", "device_id", deviceID, "err", err)
			cleanup()
			return
		}
	}
	// 上线推送 0 投递记 warn（同 cleanup 处：hub 注释承诺 + 单实例假设观测点）
	if n := d.Hub.NotifyPresence(deviceID, true, now); n == 0 {
		slog.Warn("ws presence notify delivered to 0 subscribers",
			"event", ws.EventDevicePresence, "device_id", deviceID, "online", true)
	}

	// 服务端心跳：每 HeartbeatInterval 一发 ping（同一注入 clock，测试可推进）；
	// 写失败（连接已死）即清理并停止重挂——清理后偶发的重挂定时器会在死连接上
	// 写失败并自终止（Once 幂等，无泄漏面）
	var pingFn func()
	pingFn = func() {
		pctx, cancel := context.WithTimeout(context.Background(), ws.OpTimeout)
		defer cancel()
		if err := conn.WritePing(pctx); err != nil {
			cleanup()
			return
		}
		tmu.Lock()
		ping = clock.AfterFunc(presence.HeartbeatInterval, pingFn)
		tmu.Unlock()
	}

	tmu.Lock()
	offline = clock.AfterFunc(presence.PresenceTTL, cleanup) // 45 s 判定：每连接定时器（禁轮询）
	ping = clock.AfterFunc(presence.HeartbeatInterval, pingFn)
	tmu.Unlock()

	for {
		kind, payload, err := conn.ReadMessage(ctx)
		if err != nil {
			cleanup() // 客户端 close / 断连 / 读限——与定时器触发共用 Once
			return
		}
		// 仅库上浮的 text/binary 计入判定（服务端 ping / 客户端 pong 由库内部处理不上浮）
		inbound := clock.Now().UTC()
		lastInbound.Store(inbound.UnixNano())
		// 顺序契约：先 Stop+重挂离线定时器，后 Touch（判例 CI 35721927117 / ECS 复现
		// 2026-09-22）：Touch 的 Redis 键值变化是集成测试的同步点（waitPresenceValue），
		// 重挂必须先于它落盘——原序 Touch→重挂下，读循环 goroutine 被负载饿掉、于测试
		// 的最终 fakeClock.Advance 中途才醒来重挂时，clock.Now() 已读到 Advance 终点，
		// 45s 定时器挂到窗外永不触发，HB45 的 close 断言自旋 10s 假失败。语义不变：
		// 重挂仍以当前时钟计 45s；Touch 失败不关连接、判定靠本地定时器兜底（原语义）。
		tmu.Lock()
		offline.Stop()
		offline = clock.AfterFunc(presence.PresenceTTL, cleanup)
		tmu.Unlock()
		if err := d.Presence.Touch(ctx, deviceID, inbound); err != nil {
			// 不关连接：Redis 抖动只损失本次刷新，后续帧重试；判定靠本地定时器兜底
			slog.Warn("ws presence touch failed", "device_id", deviceID, "err", err)
		}
		if kind == ws.MessageText {
			// 注册表分发（U-M2-03 T3；Touch/定时器重挂已先行——G1 判定语义
			// 不受限流与分发结果影响）
			wsDispatchInbound(ctx, d, bucket, deviceID, payload)
		}
	}
}

// closeWithCode 有界关闭（升级后失败路径）。
func closeWithCode(conn *ws.Conn, code int, reason string) {
	ctx, cancel := context.WithTimeout(context.Background(), ws.OpTimeout)
	defer cancel()
	_ = conn.WriteClose(ctx, code, reason)
}
