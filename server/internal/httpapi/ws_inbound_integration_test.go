//go:build integration

// WS 入站半程集成测试（U-M2-03 T3 ⑤，真 PG + 真 Redis，fakeClock 零 sleep）：
// connect.candidates 入站注册表端到端——上报→对端推送、REST+WS 双通道重报经
// Store 去重恰一次推送、每连接令牌桶（20 ok + 恰 5 slow）、坏载荷/未知 type
// 不断链、device.online G1 回归。六例全走 sessions 全量 fixture（sessFixture
// ——Inbound 注册表随 Sessions+Candidates 注入挂载，且 /metrics 只在此栈暴露，
// ws 裸 fixture 不挂 /metrics 不可作计数断言面）。计数断言经 /metrics 文本面
// 前后差（obs 计数器为包级非导出单例——既有差值口径）；本地无服务跳过属预期，
// CI integration job 真跑。
package httpapi

import (
	"encoding/json"
	"io"
	"net/http"
	"strconv"
	"strings"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/candidates"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
)

// mNameWSInbound /metrics 面上的入站分发 counter 名（名称哨兵归 obs 单测）。
const mNameWSInbound = "aerofold_ws_inbound_total"

// wsCandidatesPayload connect.candidates 出站载荷解码面（两键逐字 + kept 原文）。
type wsCandidatesPayload struct {
	SessionID  string                 `json:"session_id"`
	Candidates []candidates.Candidate `json:"candidates"`
}

// wsInboundMetric 抓 aerofold_ws_inbound_total{type,result} 样本值（懒注册未触达
// 无行 → 0；metricsCounter 的带 label 变体——CounterVec 行形如 name{...} v；
// baseURL 形参使 sessFixture/wsFixture 两栈通用）。
func wsInboundMetric(t *testing.T, baseURL, typ, result string) float64 {
	t.Helper()
	resp, err := http.Get(baseURL + "/metrics")
	if err != nil {
		t.Fatalf("GET /metrics: %v", err)
	}
	defer func() { _ = resp.Body.Close() }()
	raw, err := io.ReadAll(resp.Body)
	if err != nil {
		t.Fatalf("read /metrics: %v", err)
	}
	for _, line := range strings.Split(string(raw), "\n") {
		after, ok := strings.CutPrefix(line, mNameWSInbound+"{")
		if !ok {
			continue
		}
		idx := strings.LastIndex(after, "}")
		if idx < 0 {
			continue
		}
		labels := after[:idx]
		if !strings.Contains(labels, `type="`+typ+`"`) || !strings.Contains(labels, `result="`+result+`"`) {
			continue
		}
		v, err := strconv.ParseFloat(strings.TrimSpace(after[idx+1:]), 64)
		if err != nil {
			t.Fatalf("parse sample %q: %v", after, err)
		}
		return v
	}
	return 0
}

// wsInboundMetricDelta 轮询至指标增量达 want 或超时返终值（counterDelta 判例
// 移植：presence 可见先于计数器落地，立读竞速 = G1 flake 根因）。
func wsInboundMetricDelta(t *testing.T, baseURL, typ, result string, snap, want float64, wait time.Duration) float64 {
	t.Helper()
	deadline := time.Now().Add(wait)
	for {
		if got := wsInboundMetric(t, baseURL, typ, result) - snap; got == want {
			return got
		} else if time.Now().After(deadline) {
			return got
		}
		time.Sleep(10 * time.Millisecond)
	}
}

// wsSendCandidates 写一帧 connect.candidates 入站（C.12 信封 + wsCandidatesRequest
// 外层；单批候选直传）。
func wsSendCandidates(t *testing.T, conn *ws.Conn, sessionID string, batch []any) {
	t.Helper()
	sendFrame(t, conn, map[string]any{
		"type": eventConnectCandidates,
		"payload": map[string]any{
			"session_id": sessionID,
			"candidates": batch,
		},
	})
}

// wsReceiveConnectCandidates 收一帧并断言 type=connect.candidates，返回载荷解码。
func wsReceiveConnectCandidates(t *testing.T, frames chan string) wsCandidatesPayload {
	t.Helper()
	env := receiveFrame(t, frames)
	if env.Type != eventConnectCandidates {
		t.Fatalf("type = %q, want %s", env.Type, eventConnectCandidates)
	}
	var cc wsCandidatesPayload
	if err := json.Unmarshal(env.Payload, &cc); err != nil {
		t.Fatalf("payload: %v", err)
	}
	return cc
}

// TestWSInboundCandidatesForwardToPeer 验收①（WS 上报→对端收出站推送）：WS 通道
// 上报有效批 → 对端收 connect.candidates（kept 原文保序）+ accepted→connecting
// 触发点 + GET 对端视图同面。
func TestWSInboundCandidatesForwardToPeer(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("wsin-sender")
	receiver := fx.register("wsin-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	rConn := fx.sessConnect(receiver)
	rFrames, _ := collectFrames(t, rConn)
	sConn := fx.sessConnect(sender)

	sid := sessAcceptPair(t, fx, sender, receiver, plain)
	// receiver 帧序：pair.request（/pair 时）先于 connect.candidates
	if env := receiveFrame(t, rFrames); env.Type != "pair.request" {
		t.Fatalf("type = %q, want pair.request", env.Type)
	}

	wsSendCandidates(t, sConn, sid, []any{
		candEntry("lan", "192.168.60.1", 5000, 100),
		candEntry("ipv6", "2606:4700::7777", 5001, 90),
	})
	cc := wsReceiveConnectCandidates(t, rFrames)
	if cc.SessionID != sid {
		t.Fatalf("payload session_id = %q, want %q", cc.SessionID, sid)
	}
	expectCandidates(t, cc.Candidates,
		candidates.Candidate{Type: "lan", IP: "192.168.60.1", Port: 5000, Priority: 100},
		candidates.Candidate{Type: "ipv6", IP: "2606:4700::7777", Port: 5001, Priority: 90})

	// 状态门槛触发点①：accepted → connecting（与 REST 同一核心函数）
	if state, _ := fx.sessState(t, sid); state != "connecting" {
		t.Fatalf("state = %q, want connecting（WS 上报触发迁移）", state)
	}
	// GET 对端视图同面：receiver 看到 sender 的累计批（去重后原文）
	code, raw := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/candidates", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("get = %d (%s)", code, raw)
	}
	var resp candidatesResponse
	if err := json.Unmarshal(raw, &resp); err != nil {
		t.Fatalf("get body: %v", err)
	}
	expectCandidates(t, resp.Candidates,
		candidates.Candidate{Type: "lan", IP: "192.168.60.1", Port: 5000, Priority: 100},
		candidates.Candidate{Type: "ipv6", IP: "2606:4700::7777", Port: 5001, Priority: 90})
}

// TestWSAndRESTCandidatesDedupSinglePush 验收②（REST+WS 双通道重报→Store 去重
// 恰一次推送）：WS 报 X → 推送#1；REST 重报同批 X → 200 但 Store 去重不再推送
// （共享核心 added>0 才转发——Trickle 重报不重复打扰对端）；REST 报新批 Y →
// 推送#2。帧序论证：X(REST 重报) 先于 Y 处理完成（同客户端顺序请求，
// response→request 传递 happens-before）且 WS 连接按序投递——第二帧直见 Y
// 即证 X 重报零推送。
func TestWSAndRESTCandidatesDedupSinglePush(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("dedup-sender")
	receiver := fx.register("dedup-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	rConn := fx.sessConnect(receiver)
	rFrames, _ := collectFrames(t, rConn)
	sConn := fx.sessConnect(sender)

	sid := sessAcceptPair(t, fx, sender, receiver, plain)
	if env := receiveFrame(t, rFrames); env.Type != "pair.request" {
		t.Fatalf("type = %q, want pair.request", env.Type)
	}

	x := []any{candEntry("lan", "192.168.70.1", 6001, 10)}
	y := []any{candEntry("lan", "192.168.70.2", 6002, 20)}

	// ① WS 首报 X → 推送#1
	wsSendCandidates(t, sConn, sid, x)
	cc := wsReceiveConnectCandidates(t, rFrames)
	expectCandidates(t, cc.Candidates,
		candidates.Candidate{Type: "lan", IP: "192.168.70.1", Port: 6001, Priority: 10})

	// ② REST 重报同批 X：200 {}（成功面不变）但零推送（Store 去重）
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/candidates", sender.token,
		map[string]any{"candidates": x})
	if code != http.StatusOK {
		t.Fatalf("rest re-report = %d (%s)", code, raw)
	}

	// ③ REST 报新批 Y → 推送#2 必为 Y（见函数注帧序论证）
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/candidates", sender.token,
		map[string]any{"candidates": y})
	if code != http.StatusOK {
		t.Fatalf("rest new batch = %d (%s)", code, raw)
	}
	cc = wsReceiveConnectCandidates(t, rFrames)
	expectCandidates(t, cc.Candidates,
		candidates.Candidate{Type: "lan", IP: "192.168.70.2", Port: 6002, Priority: 20})

	// Store 视角收尾：对端累计恰 [X, Y] 各一份（type+ip+port 去重）
	code, raw = fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/candidates", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("get = %d (%s)", code, raw)
	}
	var resp candidatesResponse
	if err := json.Unmarshal(raw, &resp); err != nil {
		t.Fatalf("get body: %v", err)
	}
	expectCandidates(t, resp.Candidates,
		candidates.Candidate{Type: "lan", IP: "192.168.70.1", Port: 6001, Priority: 10},
		candidates.Candidate{Type: "lan", IP: "192.168.70.2", Port: 6002, Priority: 20})
}

// TestWSInboundRateLimitTwentyOkFiveSlow 验收③（连发 25 条 → 前 20 ok、恰 5
// slow，桶容量=速率=20 出厂默认）：计数经 /metrics 前后差；slow 帧在分发门前
// 整帧丢弃——Store 累计恰 20 条（第 21-25 条零副作用）；连接存活（回流后
// device.online 通过）。桶为每连接独立——对端连接不受影响。
func TestWSInboundRateLimitTwentyOkFiveSlow(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("rate-sender")
	receiver := fx.register("rate-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	rConn := fx.sessConnect(receiver)
	rFrames, _ := collectFrames(t, rConn)
	sConn := fx.sessConnect(sender)

	sid := sessAcceptPair(t, fx, sender, receiver, plain)
	if env := receiveFrame(t, rFrames); env.Type != "pair.request" {
		t.Fatalf("type = %q, want pair.request", env.Type)
	}

	okBefore := wsInboundMetric(t, fx.ts.URL, eventConnectCandidates, "ok")
	slowBefore := wsInboundMetric(t, fx.ts.URL, eventConnectCandidates, "slow")
	onlineBefore := wsInboundMetric(t, fx.ts.URL, deviceOnlineEvent, "ok")

	// 连发 25 条（每批一个新键；本连接桶容量 20）：写序 = 服务端处理序（WS
	// 有序 + 读循环单 goroutine），slow 恰在第 21-25 条落定
	for i := 0; i < 25; i++ {
		wsSendCandidates(t, sConn, sid, []any{
			candEntry("lan", "192.168.75.1", 7000+i, 1),
		})
	}
	spinUntil(t, func() bool {
		return wsInboundMetric(t, fx.ts.URL, eventConnectCandidates, "slow")-slowBefore >= 5
	})
	if got := wsInboundMetric(t, fx.ts.URL, eventConnectCandidates, "slow") - slowBefore; got != 5 {
		t.Fatalf("slow delta = %v, want 恰 5（第 21-25 条）", got)
	}
	if got := wsInboundMetric(t, fx.ts.URL, eventConnectCandidates, "ok") - okBefore; got != 20 {
		t.Fatalf("ok delta = %v, want 前 20 条（桶容量=速率=20）", got)
	}
	// slow 帧零副作用：Store 累计恰 20 条（第 21-25 条未触达核心函数）
	code, raw := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/candidates", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("get = %d (%s)", code, raw)
	}
	var resp candidatesResponse
	if err := json.Unmarshal(raw, &resp); err != nil {
		t.Fatalf("get body: %v", err)
	}
	if len(resp.Candidates) != 20 {
		t.Fatalf("store entries = %d, want 20（slow 帧零副作用）", len(resp.Candidates))
	}

	// 连接存活：推进 1s 回流 → device.online 通过（同桶）+ presence Touch 刷新
	fx.fc.Advance(time.Second)
	sendFrame(t, sConn, map[string]any{"type": "device.online"})
	fx.sessWaitPresenceAt(sender.id, fx.base.Add(time.Second))
	if got := wsInboundMetric(t, fx.ts.URL, deviceOnlineEvent, "ok") - onlineBefore; got != 1 {
		t.Fatalf("ok/device.online delta = %v, want 1（存活侧证）", got)
	}
}

// TestWSInboundCandidatesBadPayloadDrops 验收④（坏 payload 缺 session_id → 连接
// 存活 + bad 计数）：缺 session_id 经核心落 notfound 分类——G6 仅 warn + bad 计数
// 不回错误帧；后续 device.online 正常处理（不断链侧证）、补 session_id 的正常帧
// 恢复可用（Trickle 补报语义）。
func TestWSInboundCandidatesBadPayloadDrops(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("badsid-sender")
	receiver := fx.register("badsid-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	rConn := fx.sessConnect(receiver)
	rFrames, _ := collectFrames(t, rConn)
	sConn := fx.sessConnect(sender)

	sid := sessAcceptPair(t, fx, sender, receiver, plain)
	if env := receiveFrame(t, rFrames); env.Type != "pair.request" {
		t.Fatalf("type = %q, want pair.request", env.Type)
	}

	badBefore := wsInboundMetric(t, fx.ts.URL, eventConnectCandidates, "bad")
	// 缺 session_id 的候选帧（C.12 外层缺一键）
	sendFrame(t, sConn, map[string]any{
		"type":    eventConnectCandidates,
		"payload": map[string]any{"candidates": []any{candEntry("lan", "192.168.76.1", 1, 1)}},
	})
	spinUntil(t, func() bool {
		return wsInboundMetric(t, fx.ts.URL, eventConnectCandidates, "bad")-badBefore >= 1
	})
	if got := wsInboundMetric(t, fx.ts.URL, eventConnectCandidates, "bad") - badBefore; got != 1 {
		t.Fatalf("bad delta = %v, want 1", got)
	}
	// 连接存活：device.online 照常处理（Touch 刷新 = 读循环未断）
	fx.fc.Advance(time.Second)
	sendFrame(t, sConn, map[string]any{"type": "device.online"})
	fx.sessWaitPresenceAt(sender.id, fx.base.Add(time.Second))

	// 健全面：补上 session_id 的正常帧仍可用
	wsSendCandidates(t, sConn, sid, []any{candEntry("lan", "192.168.76.9", 9, 9)})
	if cc := wsReceiveConnectCandidates(t, rFrames); len(cc.Candidates) != 1 {
		t.Fatalf("candidates = %+v, want 恰 1 条（坏帧后恢复）", cc.Candidates)
	}
}

// TestWSInboundUnknownTypeIgnored 验收⑤（未知 type → 连接存活，§0 回归）：
// 未注册 type 计 bad/unknown（字面 label）且连接不断——后续 device.online 照常。
func TestWSInboundUnknownTypeIgnored(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("wsin-unknown")
	conn := fx.sessConnect(sender)

	badBefore := wsInboundMetric(t, fx.ts.URL, wsInboundUnknown, "bad")
	sendFrame(t, conn, map[string]any{"type": "pair.gossip", "x": 1})
	spinUntil(t, func() bool {
		return wsInboundMetric(t, fx.ts.URL, wsInboundUnknown, "bad")-badBefore >= 1
	})
	// 连接存活：推进 1s 后 device.online 处理如常（G1 判定语义）
	fx.fc.Advance(time.Second)
	sendFrame(t, conn, map[string]any{"type": "device.online"})
	fx.sessWaitPresenceAt(sender.id, fx.base.Add(time.Second))
}

// TestWSInboundDeviceOnlineTouchG1 验收⑥（device.online → presence Touch 正常，
// G1 回归）：入站 device.online 走同桶 + ok 计数，判定语义（Touch 刷新 presence
// 键值）与 T3 前逐字一致。
func TestWSInboundDeviceOnlineTouchG1(t *testing.T) {
	fx := newSessFixture(t)
	dev := fx.register("wsin-touch")
	conn := fx.sessConnect(dev)

	okBefore := wsInboundMetric(t, fx.ts.URL, deviceOnlineEvent, "ok")

	// 推进 1s 使 Touch 期望值可区分（Connect 写 atStr(0)）
	fx.fc.Advance(time.Second)
	sendFrame(t, conn, map[string]any{"type": "device.online"})
	fx.sessWaitPresenceAt(dev.id, fx.base.Add(time.Second))

	if got := wsInboundMetricDelta(t, fx.ts.URL, deviceOnlineEvent, "ok", okBefore, 1, 2*time.Second); got != 1 {
		t.Fatalf("ok/device.online delta = %v, want 1（同桶 + ok 计数）", got)
	}
}
