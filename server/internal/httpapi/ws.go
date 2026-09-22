package httpapi

// WS 端点 GET /api/v1/ws（契约 §4.1）：升级后首帧设备签名鉴权（失败统一 close 4401，
// 不区分原因防探测、不写 HTTP 信封——连接已升级）；鉴权成功 → presence.Connect →
// Hub 注册 → Replay → 上线推送 → 读循环（45 s 离线判定 = 每连接定时器，禁轮询，
// Review Focus 1）+ 服务端心跳。
// 事件面：入站仅 device.online 参与判定语义（等价 Touch），其余读 type → debug 忽略
// 不关连接（契约 §0 健壮性）；出站事件由 Hub 投递，事件名逐字 SRS §6.6（R-CONTRACT-2）。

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
	"github.com/Haijie-Lee/AeroFold/server/internal/presence"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
)

// deviceOnlineEvent 入站事件名（SRS §6.6 逐字，R-CONTRACT-2）。
const deviceOnlineEvent = "device.online"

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

// wsServe 鉴权成功后的连接生命周期：presence 上线 → Hub 注册 → 补发 → 上线推送 →
// 读循环（每入站数据帧刷新 45 s 离线定时器）+ 心跳旁路；fire 与读循环退出共用同一
// sync.Once 清理（幂等——客户端 close 与定时器双触发只执行一次）。
func wsServe(ctx context.Context, conn *ws.Conn, d wsDeps, clock ws.Clock, deviceID string, lastSeq uint64, now time.Time) {
	outbound := ws.NewOutbound(conn, clock)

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
			var m struct {
				Type string `json:"type"`
			}
			_ = json.Unmarshal(payload, &m)
			if m.Type != deviceOnlineEvent {
				// 契约 §0：未处理事件读 type → debug 忽略且不关连接
				slog.Debug("ws inbound event ignored", "type", m.Type, "device_id", deviceID)
			}
		}
	}
}

// closeWithCode 有界关闭（升级后失败路径）。
func closeWithCode(conn *ws.Conn, code int, reason string) {
	ctx, cancel := context.WithTimeout(context.Background(), ws.OpTimeout)
	defer cancel()
	_ = conn.WriteClose(ctx, code, reason)
}
