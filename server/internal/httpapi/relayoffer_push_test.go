package httpapi

// pushSessionOffers 推送面 rate_hint 填充单测（U-M2-08 T7；无 DB 无 tag——真 PG
// 集成面归 relayoffer_integration_test.go / quota_gate_integration_test.go）。
// 捕获面 = httptest 真 WS 握手（ws.Accept/Dial 导出 API，conn_test serveWS 同形）
// + 真 Hub/Outbound：pushSessionOffers 的投递路径全程真实，仅配额账本缺席（nil
// quota = GET 面既有集成 fixture 形态，R3-F1）。

import (
	"context"
	"encoding/json"
	"math"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/relayoffer"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
)

// pushTestKey 固定测试向量 key（session_offer.json 金样 note 声明的公开样例值，
// 与 relayoffer_integration_test.go relayTestKey 同源——非生产值，G3 合成占位）。
var pushTestKey = []byte("aerofold-sample-ticket-key")

// pushCapture 双设备捕获面：httptest 真 WS 握手各挂一条真 Outbound 进真 Hub，
// registered 通道同步注册完成（零 sleep，R-CONTRACT-5）；hold 先于 ts.Close 释放
// （Cleanup LIFO：先关客户端、再放 handler、最后收 server）。
type pushCapture struct {
	hub    *ws.Hub
	hosts  *ws.Conn // sender 侧读端（host 票载荷）
	guests *ws.Conn // receiver 侧读端（guest 票载荷）
}

func newPushCapture(t *testing.T) *pushCapture {
	t.Helper()
	c := &pushCapture{hub: ws.NewHub()}
	hold := make(chan struct{})
	start := make(chan struct{}, 2)
	ts := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		conn, err := ws.Accept(w, r)
		if err != nil {
			return
		}
		// 设备身份按路径尾段分流（真 Hub 注册表键 = deviceID）
		dev := r.URL.Path[len("/ws/"):]
		c.hub.Add(dev, ws.NewOutbound(conn, ws.NewRealClock()))
		start <- struct{}{}
		// 帧排空循环：库仅在 Read 侧应答 close 帧——无此循环客户端 Close 握手
		// 必等满库内超时（每连接 5s）；生产形态本就是读循环+出站写并发，安全
		go func() {
			ctx := context.Background()
			for {
				if _, _, err := conn.ReadMessage(ctx); err != nil {
					return
				}
			}
		}()
		<-hold // 连接保持到测试收尾，防 handler 早退撕裂写面
	}))
	t.Cleanup(func() {
		close(hold)
		ts.Close()
	})
	c.hosts = c.dial(t, ts, start, testPushHostDev)
	c.guests = c.dial(t, ts, start, testPushGuestDev)
	return c
}

// 双设备身份（与 rec 双方 deviceID 一致——Hub 注册表键 = deviceID）。
const (
	testPushHostDev  = "dev-push-host"
	testPushGuestDev = "dev-push-guest"
)

// dial 客户端侧真拨号（dev 设备身份进 URL 路径供 handler 分流）。
func (c *pushCapture) dial(t *testing.T, ts *httptest.Server, start chan struct{}, dev string) *ws.Conn {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	t.Cleanup(cancel)
	conn, err := ws.Dial(ctx, "ws://"+ts.Listener.Addr().String()+"/ws/"+dev, nil)
	if err != nil {
		t.Fatalf("dial capture ws: %v", err)
	}
	t.Cleanup(func() {
		// 有界优雅关闭（rendezvous closeConn 同判例）——收尾不拖测试时长
		closeCtx, closeCancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer closeCancel()
		_ = conn.Close(closeCtx)
	})
	select {
	case <-start:
	case <-ctx.Done():
		t.Fatalf("capture handler never registered outbound")
	}
	return conn
}

// readPushedOffer 读一帧信封并解出 connect.session_offer 载荷：OfferPayload 解码
// （json tag 实文逐字）+ 原始键集 map（wire 键名在场钉子）。读不到帧即 fatal
// （推送被静默跳过时红灯显型，不容忍）。
func readPushedOffer(t *testing.T, conn *ws.Conn) (relayoffer.OfferPayload, map[string]any) {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	_, raw, err := conn.ReadMessage(ctx)
	if err != nil {
		t.Fatalf("read pushed frame: %v", err)
	}
	var env ws.Envelope
	if err := json.Unmarshal(raw, &env); err != nil {
		t.Fatalf("envelope not JSON: %v", err)
	}
	if env.Type != "connect.session_offer" {
		t.Fatalf("frame type = %q, want connect.session_offer", env.Type)
	}
	var p relayoffer.OfferPayload
	if err := json.Unmarshal(env.Payload, &p); err != nil {
		t.Fatalf("offer payload: %v", err)
	}
	var m map[string]any
	if err := json.Unmarshal(env.Payload, &m); err != nil {
		t.Fatalf("offer map: %v", err)
	}
	return p, m
}

// TestPushSessionOffersRateHint 推送面 rate_hint 填充两用例（U-M2-08 T7 表驱动
// 具名，期望值钉法；D-15：推送=通知面不执法，填充与 GET relay-offer 面同源同短路）：
//   - ①hint 关闭（默认 env=0 → buildRelayOffer 恒注入闭包 MaxMbps=0 同款）→
//     推送载荷 rate_hint==0（绝对值断言）；
//   - ②hint 开启（env=100 同款闭包）→ 推送载荷 rate_hint == 同配置下 GET
//     relay-offer 返回值（同源等值断言，绝对值由 hint.go 计算链决定不手写）。
//
// GET 面参照值 = 同 deps 下 GET handler 的精确计算链：nil quota（R3-F1 既有集成
// fixture 形态）→ 放行缺省 Verdict{Allowed:true, Unlimited:true, Left:MaxInt64}
// → 三短路同款（relayoffer_handler.go GET 面 :159-161 同款条件）→
// RateHint(Left, Unlimited, cfg)。真 PG 非零余量下的等值断言（非 trivial 值）
// 归 CI integration job（本地无 PG，quota_gate 同口径 skip 属预期）。
func TestPushSessionOffersRateHint(t *testing.T) {
	tests := []struct {
		name        string
		maxMbps     int // env AEROFOLD_RELAY_HINT_MAX_MBPS 的装配镜像值
		wantAbsZero bool
	}{
		{"hint 关闭（默认 env=0）→ rate_hint==0", 0, true},
		{"hint 开启（env=100）→ 与 GET 同源等值", 100, false},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			// minter 镜像 buildRelayOffer 恒注入形态：Hint 闭包封存 MaxMbps，
			// off 语义在策略表收口（cmd/server/main.go :125-132 逐字同构）
			svc := &relayoffer.Service{
				Key: pushTestKey,
				TTL: time.Hour,
				Hint: func(pairLeft int64, unlimited bool) int {
					return relayoffer.RateHint(pairLeft, unlimited, relayoffer.HintConfig{MaxMbps: tt.maxMbps})
				},
			}
			pc := newPushCapture(t)
			d := sessionDeps{Hub: pc.hub, RelayOffer: svc} // RelayQuota 缺席 = GET 面 fixture 形态
			rec := session.Record{
				ID:               "sess-push-hint-0001",
				SenderDeviceID:   testPushHostDev,
				ReceiverDeviceID: testPushGuestDev,
			}
			pushSessionOffers(context.Background(), d, rec)

			for dev, conn := range map[string]*ws.Conn{"host": pc.hosts, "guest": pc.guests} {
				p, m := readPushedOffer(t, conn)
				if _, ok := m["rate_hint"]; !ok {
					// wire 键名以 OfferPayload json tag 实文逐字为准（C-J 同口径）
					t.Fatalf("%s 推送载荷缺 rate_hint 键: %v", dev, m)
				}
				// 同源等值断言：nil quota 下 GET 面精确计算链（见函数注释）
				wantGet := relayoffer.RateHint(math.MaxInt64, true, relayoffer.HintConfig{MaxMbps: tt.maxMbps})
				if p.RateHint != wantGet {
					t.Errorf("%s 推送 rate_hint = %d, want GET 同源值 %d", dev, p.RateHint, wantGet)
				}
				if tt.wantAbsZero && p.RateHint != 0 {
					t.Errorf("%s hint 关闭推送 rate_hint = %d, want 0（绝对值断言）", dev, p.RateHint)
				}
			}
		})
	}
}
