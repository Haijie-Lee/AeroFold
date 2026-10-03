package httpapi

// WS 入站分发单测（U-M2-03 T3，纯内存无 DB、无 build tag）：Inbound 注册表路由
// 断言（命中/未注册/解帧失败/device.online 内联/桶超限）、每连接令牌桶（容量=
// 速率、线性回流、出厂默认）、kind→契约码体五值逐值还原、入站外层结构解包与
// 闭包坏载荷计数、每帧恰一次 result 自增锁死（终审 P1-1）。真 PG/Redis 的
// 端到端链路归 ws_inbound_integration_test.go（integration tag；两文件同包
// 编译，标识符命名互相避让）。
// 计数断言经 prometheus.DefaultGatherer 读默认 registry（obs 计数器为包级非导出
// 单例，testutil 跨包不可达——candidates_integration_test /metrics 差值口径的
// 无 HTTP 等价实现）。

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"sync"
	"testing"
	"time"

	"github.com/prometheus/client_golang/prometheus"

	"github.com/Haijie-Lee/AeroFold/server/internal/obs"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
)

// dispatchClock 单测时钟：手动 Now/Advance（桶只消费 Now；AfterFunc 恒空
// stopper——分发面不挂定时器）。
type dispatchClock struct {
	mu  sync.Mutex
	now time.Time
}

func newDispatchClock() *dispatchClock {
	return &dispatchClock{now: time.Date(2026, 9, 25, 12, 0, 0, 0, time.UTC)}
}

func (c *dispatchClock) Now() time.Time {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.now
}

func (c *dispatchClock) Advance(d time.Duration) {
	c.mu.Lock()
	c.now = c.now.Add(d)
	c.mu.Unlock()
}

func (c *dispatchClock) AfterFunc(time.Duration, func()) ws.Stopper { return dispatchStopper{} }

type dispatchStopper struct{}

func (dispatchStopper) Stop() {}

// inboundCounter 读 aerofold_ws_inbound_total{type,result} 当前值；懒注册未触达
// 无样本 → 0（与 testutil.ToFloat64 零值语义一致）。
func inboundCounter(t *testing.T, typ, result string) float64 {
	t.Helper()
	fams, err := prometheus.DefaultGatherer.Gather()
	if err != nil {
		t.Fatalf("gather: %v", err)
	}
	for _, f := range fams {
		if f.GetName() != "aerofold_ws_inbound_total" {
			continue
		}
		for _, m := range f.GetMetric() {
			var typV, resV string
			for _, l := range m.GetLabel() {
				switch l.GetName() {
				case "type":
					typV = l.GetValue()
				case "result":
					resV = l.GetValue()
				}
			}
			if typV == typ && resV == result {
				return m.GetCounter().GetValue()
			}
		}
	}
	return 0
}

// TestInboundBucketCapacityEqualsRate 容量=速率（§3.6「连发第 rate+1 条触发
// slow」口径）+ 线性回流（足额整秒）与不足额半秒（1.5 枚只够消 1 枚，不足 1
// 不预支）。
func TestInboundBucketCapacityEqualsRate(t *testing.T) {
	c := newDispatchClock()
	b := newInboundBucket(3, c)
	for i := 0; i < 3; i++ {
		if !b.Allow() {
			t.Fatalf("第 %d 枚 Allow=false, 满桶应可消", i+1)
		}
	}
	if b.Allow() {
		t.Fatal("第 4 枚 Allow=true, 桶容量=速率应拒")
	}
	c.Advance(time.Second) // 回流 3 枚
	for i := 0; i < 3; i++ {
		if !b.Allow() {
			t.Fatalf("整秒回流后第 %d 枚 Allow=false", i+1)
		}
	}
	if b.Allow() {
		t.Fatal("整秒回流后第 4 枚应拒")
	}
	c.Advance(500 * time.Millisecond) // 回流 1.5 枚
	if !b.Allow() {
		t.Fatal("半秒回流后首枚应可消")
	}
	if b.Allow() {
		t.Fatal("半秒回流仅 1.5 枚，第二枚应拒（不足 1 不预支）")
	}
}

// TestInboundBucketDefaultRate rate=0 → 出厂默认 20（G9 出厂值的兜底口径）。
func TestInboundBucketDefaultRate(t *testing.T) {
	b := newInboundBucket(0, newDispatchClock())
	allowed := 0
	for b.Allow() {
		allowed++
	}
	if allowed != defaultWSInboundRate {
		t.Fatalf("默认桶可消 = %d, want %d", allowed, defaultWSInboundRate)
	}
}

// TestWSInboundDispatchRouting 注册表路由断言（T3 步骤②逐面）：命中 → 同步调
// handler 且载荷原文透传（分发面零 ok 计数——记账权在闭包，终审 P1-1）；
// 未注册 type → 忽略不断链 + bad/unknown（不取原始字符串）；解帧失败 → 同
// bad/unknown；device.online → 内联 ok 不查表；桶超限 → slow 静默（handler
// 不调）；时钟回流后恢复调用。
func TestWSInboundDispatchRouting(t *testing.T) {
	c := newDispatchClock()
	deps := wsDeps{Clock: c, InboundRate: 2} // 小桶使 slow 段可达
	var calls []string
	var gotPayload json.RawMessage
	deps.Inbound = map[string]InboundHandler{
		eventConnectCandidates: func(_ context.Context, deviceID string, payload json.RawMessage) {
			calls = append(calls, deviceID)
			gotPayload = payload
		},
	}
	bucket := newInboundBucket(deps.InboundRate, c)
	dev := "dev-route-1"
	ctx := context.Background()
	const payloadRaw = `{"session_id":"s-1","candidates":[]}`
	frame := []byte(`{"type":"connect.candidates","payload":` + payloadRaw + `}`)

	// ① 命中：handler 收 (deviceID, payload 原文)；分发面零 ok 计数（stub 未计
	// 则全链路 0——ok 归注册闭包，双击锁死见 CountedOnce 用例）
	okBefore := inboundCounter(t, eventConnectCandidates, "ok")
	wsDispatchInbound(ctx, deps, bucket, dev, frame)
	if len(calls) != 1 || calls[0] != dev {
		t.Fatalf("handler calls = %v, want [%s]（注册表路由）", calls, dev)
	}
	if string(gotPayload) != payloadRaw {
		t.Fatalf("handler payload = %s, want 原文 %s", gotPayload, payloadRaw)
	}
	if got := inboundCounter(t, eventConnectCandidates, "ok") - okBefore; got != 0 {
		t.Fatalf("ok delta = %v, want 0（分发面不预记 ok——计数归注册闭包）", got)
	}

	// ② 未注册 type：handler 不调 + bad/unknown（§0 忽略不断链 + C8 label 纪律）
	badBefore := inboundCounter(t, wsInboundUnknown, "bad")
	wsDispatchInbound(ctx, deps, bucket, dev, []byte(`{"type":"pair.gossip","x":1}`))
	if len(calls) != 1 {
		t.Fatalf("handler calls = %d, want 仍 1（未注册不路由）", len(calls))
	}
	if got := inboundCounter(t, wsInboundUnknown, "bad") - badBefore; got != 1 {
		t.Fatalf("bad/unknown delta = %v, want 1", got)
	}

	// ③ 解帧失败（非法 JSON）：同 bad/unknown——type 取不出，原始串不入 label
	wsDispatchInbound(ctx, deps, bucket, dev, []byte(`{broken`))
	if got := inboundCounter(t, wsInboundUnknown, "bad") - badBefore; got != 2 {
		t.Fatalf("bad/unknown delta = %v, want 2", got)
	}

	// ④ device.online 内联：ok/device.online 计数、不经 Inbound 表调 handler
	okDevBefore := inboundCounter(t, deviceOnlineEvent, "ok")
	wsDispatchInbound(ctx, deps, bucket, dev, []byte(`{"type":"device.online"}`))
	if len(calls) != 1 {
		t.Fatalf("handler calls = %d, want 仍 1（内联语义不查表）", len(calls))
	}
	if got := inboundCounter(t, deviceOnlineEvent, "ok") - okDevBefore; got != 1 {
		t.Fatalf("ok/device.online delta = %v, want 1", got)
	}

	// ⑤ 桶超限（容量 2：①④各消 1 枚已空）：slow/<注册名> 静默、handler 不调
	slowBefore := inboundCounter(t, eventConnectCandidates, "slow")
	wsDispatchInbound(ctx, deps, bucket, dev, frame)
	wsDispatchInbound(ctx, deps, bucket, dev, frame)
	if len(calls) != 1 {
		t.Fatalf("handler calls = %d, want 仍 1（超限静默不调）", len(calls))
	}
	if got := inboundCounter(t, eventConnectCandidates, "slow") - slowBefore; got != 2 {
		t.Fatalf("slow delta = %v, want 2", got)
	}

	// ⑥ 回流恢复：推进 1s（+2 枚）→ 首枚可消、handler 恢复调用
	c.Advance(time.Second)
	wsDispatchInbound(ctx, deps, bucket, dev, frame)
	if len(calls) != 2 {
		t.Fatalf("handler calls = %d, want 2（回流后恢复）", len(calls))
	}
}

// TestWSInboundRegisteredFrameCountedOncePerFrame 终审 P1-1 双击锁死用例：注册
// handler 自身也计 result（复刻 candidatesInboundHandler 契约——内容级成功 →
// ok、失败 → bad 二选一），分发面不得再记，每帧全链路恰一次自增。旧实现分发面
// 预记 ok，本用例两断言在旧码下必红：成功帧 ok=2、坏内容帧 ok+bad 双标。
func TestWSInboundRegisteredFrameCountedOncePerFrame(t *testing.T) {
	c := newDispatchClock()
	deps := wsDeps{Clock: c, InboundRate: 4}
	deps.Inbound = map[string]InboundHandler{
		eventConnectCandidates: func(_ context.Context, _ string, payload json.RawMessage) {
			// 闭包侧记账契约的最小复刻：内容级结果决定 ok/bad，恰记其一
			var body struct {
				OK bool `json:"ok"`
			}
			if err := json.Unmarshal(payload, &body); err != nil || !body.OK {
				obs.CountWSInbound(eventConnectCandidates, "bad")
				return
			}
			obs.CountWSInbound(eventConnectCandidates, "ok")
		},
	}
	bucket := newInboundBucket(deps.InboundRate, c)
	dev := "dev-once-1"
	ctx := context.Background()
	frame := []byte(`{"type":"connect.candidates","payload":{"ok":true}}`)
	badFrame := []byte(`{"type":"connect.candidates","payload":{"ok":false}}`)

	// 成功帧：ok 恰 +1（闭包自计、分发面不叠加）
	okBefore := inboundCounter(t, eventConnectCandidates, "ok")
	wsDispatchInbound(ctx, deps, bucket, dev, frame)
	if got := inboundCounter(t, eventConnectCandidates, "ok") - okBefore; got != 1 {
		t.Fatalf("ok delta = %v, want 恰 1（旧双击实现此处为 2）", got)
	}

	// 坏内容帧：bad 恰 +1 且 ok 不动（禁 ok+bad 双标）
	badBefore := inboundCounter(t, eventConnectCandidates, "bad")
	wsDispatchInbound(ctx, deps, bucket, dev, badFrame)
	if got := inboundCounter(t, eventConnectCandidates, "bad") - badBefore; got != 1 {
		t.Fatalf("bad delta = %v, want 恰 1", got)
	}
	if got := inboundCounter(t, eventConnectCandidates, "ok") - okBefore; got != 1 {
		t.Fatalf("ok delta = %v, want 仍 1（坏内容帧禁 ok+bad 双标）", got)
	}
}

// TestReportErrorKindToResponseMapping kind→契约码体六值逐值（§3.2：REST 壳层
// 按 kind 还原原码与 message——U-M1-04 既有出口逐字对齐；两种 409 message 体
// 分别还原；PC-02 C1 增 probe_port 行）。fields/countIP 同面断言（404/500 不计
// IP 失败留痕）。
func TestReportErrorKindToResponseMapping(t *testing.T) {
	for _, tc := range []struct {
		kind    reportErrorKind
		status  int
		code    string
		message string
		fields  []string
		countIP bool
	}{
		{reportShape, http.StatusBadRequest, "VALIDATION_FAILED", "candidates validation failed", []string{"candidates"}, true},
		{reportProbePort, http.StatusBadRequest, "VALIDATION_FAILED", "candidates validation failed", []string{"probe_port"}, true},
		{reportStateGate, http.StatusConflict, "SESSION_STATE_CONFLICT", "session state does not accept candidates", nil, true},
		{reportStateConflict, http.StatusConflict, "SESSION_STATE_CONFLICT", "session is not accepted", nil, true},
		{reportNotFound, http.StatusNotFound, "SESSION_NOT_FOUND", "session not found", nil, false},
		{reportInternal, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil, false},
	} {
		status, code, message, fields, countIP := reportResponseOf(tc.kind)
		if status != tc.status || code != tc.code || message != tc.message || countIP != tc.countIP {
			t.Errorf("%s → (%d, %s, %q, countIP=%v), want (%d, %s, %q, countIP=%v)",
				tc.kind, status, code, message, countIP, tc.status, tc.code, tc.message, tc.countIP)
		}
		if len(fields) != len(tc.fields) {
			t.Errorf("%s fields = %v, want %v", tc.kind, fields, tc.fields)
			continue
		}
		for i := range fields {
			if fields[i] != tc.fields[i] {
				t.Errorf("%s fields[%d] = %q, want %q", tc.kind, i, fields[i], tc.fields[i])
			}
		}
	}
}

// TestReportErrorWrapsSentinel typed error 双通道判别：errors.As 取 kind、
// errors.Is 穿透到底层 sentinel（CONVENTIONS「禁字符串匹配错误文本」的机器钉）。
func TestReportErrorWrapsSentinel(t *testing.T) {
	err := &reportError{kind: reportStateGate,
		err: fmt.Errorf("%w: state %q does not accept candidates", session.ErrConflict, "transferring")}
	var re *reportError
	if !errors.As(err, &re) || re.kind != reportStateGate {
		t.Fatalf("errors.As kind = %+v, want reportStateGate", re)
	}
	if !errors.Is(err, session.ErrConflict) {
		t.Fatal("errors.Is 未能穿透到底层 session.ErrConflict")
	}
}

// TestWSInboundCandidatesRequestUnmarshal 入站外层结构（C.12 逐字）：session_id
// 顶层键 + 内嵌字段提升（candidates/ipv6_enabled 三态）。
func TestWSInboundCandidatesRequestUnmarshal(t *testing.T) {
	var req wsCandidatesRequest
	raw := `{"session_id":"sid-uuid","candidates":[{"type":"lan","ip":"192.168.1.1","port":1,"priority":3}],"ipv6_enabled":false}`
	if err := json.Unmarshal([]byte(raw), &req); err != nil {
		t.Fatalf("unmarshal: %v", err)
	}
	if req.SessionID != "sid-uuid" {
		t.Fatalf("session_id = %q, want sid-uuid", req.SessionID)
	}
	if len(req.Candidates) != 1 || req.Candidates[0].Type != "lan" ||
		req.Candidates[0].IP != "192.168.1.1" || req.Candidates[0].Port != 1 || req.Candidates[0].Priority != 3 {
		t.Fatalf("candidates = %+v, want 内嵌字段提升原样", req.Candidates)
	}
	if req.IPv6Enabled == nil || *req.IPv6Enabled {
		t.Fatalf("ipv6_enabled = %v, want false（显式携带）", req.IPv6Enabled)
	}
	// 缺省 ipv6_enabled → nil（Q11 三态：nil = 未携带 = true，核心消费面语义）
	var bare wsCandidatesRequest
	if err := json.Unmarshal([]byte(`{"session_id":"x"}`), &bare); err != nil {
		t.Fatalf("unmarshal bare: %v", err)
	}
	if bare.IPv6Enabled != nil {
		t.Fatalf("缺省 ipv6_enabled = %v, want nil", bare.IPv6Enabled)
	}
}

// TestCandidatesInboundHandlerBadPayloadCounted 闭包坏载荷面（G6）：解析失败仅
// bad 计数、不 panic 不触达依赖（零值 sessionDeps——解帧失败路径先于 Sessions
// 消费返回）。
func TestCandidatesInboundHandlerBadPayloadCounted(t *testing.T) {
	h := candidatesInboundHandler(sessionDeps{})
	badBefore := inboundCounter(t, eventConnectCandidates, "bad")
	h(context.Background(), "dev-bad", json.RawMessage(`"not-an-object"`))
	if got := inboundCounter(t, eventConnectCandidates, "bad") - badBefore; got != 1 {
		t.Fatalf("bad delta = %v, want 1（载荷解析失败仅计数）", got)
	}
}
