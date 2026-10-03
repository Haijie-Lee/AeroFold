//go:build integration

// 候选交换 / path 上报 / resume-state 集成测试（U-M1-04 Task 3 ⑤，真 PG + 真 Redis，
// fakeClock 零 sleep；本地无服务跳过属预期，CI integration job 真跑）。复用
// sessions_integration_test.go 的 sessFixture 全量装配（candidates 双路由随
// Candidates 注入挂载）与 ws 集成测试助手（collectFrames/receiveFrame/spinUntil）。
// 计数器断言经 /metrics 文本面前后差（obs 计数器为包级非导出单例，testutil 不可
// 跨包触达——R-M8 差值口径的等价实现）。
package httpapi

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"strconv"
	"strings"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/candidates"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
)

// /metrics 面上的三个业务 counter 名（Q7；名称哨兵归 obs 单测，此处只取值）。
const (
	mNameIPv6Cands = "aerofold_sessions_ipv6_candidates_total"
	mNameIPv6Estab = "aerofold_sessions_ipv6_established_total"
	mNameGhost     = "aerofold_candidates_ghost_filtered_total"
)

// metricsCounter 抓 /metrics 某 counter 样本值；懒注册未触达无行 → 0（与
// testutil.ToFloat64 的零值语义一致）。
func metricsCounter(t *testing.T, fx *sessFixture, name string) float64 {
	t.Helper()
	resp, err := fx.ts.Client().Get(fx.ts.URL + "/metrics")
	if err != nil {
		t.Fatalf("GET /metrics: %v", err)
	}
	defer func() { _ = resp.Body.Close() }()
	raw, err := io.ReadAll(resp.Body)
	if err != nil {
		t.Fatalf("read /metrics: %v", err)
	}
	for _, line := range strings.Split(string(raw), "\n") {
		if after, ok := strings.CutPrefix(line, name+" "); ok {
			v, err := strconv.ParseFloat(strings.TrimSpace(after), 64)
			if err != nil {
				t.Fatalf("parse %s sample %q: %v", name, after, err)
			}
			return v
		}
	}
	return 0
}

// sessResetIPBucket 清空本 fixture 的 IP 限流桶（pairFixture.cleanupIP 同法）：
// 高频用例单桶请求数可贴 IPLimit(20/60s)，分段清桶防 429 混入业务断言。
func (fx *sessFixture) sessResetIPBucket() {
	_, _ = fx.pool.Exec(context.Background(),
		`DELETE FROM auth_attempts WHERE subject_kind = 'ip' AND subject = $1`, fx.ip)
}

// sessAcceptPair temp 密钥全链至 accepted（receiver 须已在线——/pair 在线门槛）。
func sessAcceptPair(t *testing.T, fx *sessFixture, sender, receiver sessDevice, plain string) string {
	t.Helper()
	sid := fx.sessPairPending(sender, plain)
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/accept", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("accept = %d (%s)", code, raw)
	}
	return sid
}

// sessTransition 直调边表迁移（建状态起点用；不经 HTTP 是既有判例——
// TestPeerOfflinePauses 同法）。
func sessTransition(t *testing.T, fx *sessFixture, sid, from, to string) {
	t.Helper()
	svc := &session.Service{DB: fx.pool}
	if _, err := svc.Transition(context.Background(), sid, from, to, "", "", fx.fc.Now()); err != nil {
		t.Fatalf("Transition %s->%s: %v", from, to, err)
	}
}

// sessEventCount 读会话迁移事件行数（成对断言「零新增」面）。
func sessEventCount(t *testing.T, fx *sessFixture, sid string) int {
	t.Helper()
	var n int
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT count(*) FROM transfer_events WHERE session_id = $1`, sid).Scan(&n); err != nil {
		t.Fatalf("event count %s: %v", sid, err)
	}
	return n
}

// sessPathRow 读会话行 path_* 投影（mbps ::text 归一 NUMERIC(8,2) 文本形态）。
func sessPathRow(t *testing.T, fx *sessFixture, sid string) (state, pathType string, mbps, reason *string) {
	t.Helper()
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT state, COALESCE(path_type, ''), path_measured_mbps::text, path_selected_reason
		   FROM sessions WHERE session_id = $1`, sid).
		Scan(&state, &pathType, &mbps, &reason); err != nil {
		t.Fatalf("path row %s: %v", sid, err)
	}
	return
}

// candEntry 请求体条目简写。
func candEntry(typ, ip string, port int, pri int) map[string]any {
	return map[string]any{"type": typ, "ip": ip, "port": port, "priority": pri}
}

// expectCandidates 断言响应/载荷中的候选数组逐项相等（kept 逐字；顺序敏感）。
func expectCandidates(t *testing.T, got []candidates.Candidate, want ...candidates.Candidate) {
	t.Helper()
	if len(got) != len(want) {
		t.Fatalf("candidates = %+v, want %+v", got, want)
	}
	for i := range want {
		if got[i] != want[i] {
			t.Fatalf("candidates[%d] = %+v, want %+v（kept 原文逐字）", i, got[i], want[i])
		}
	}
}

// expectNoFrame 非阻塞断言帧通道为空（M2，审查门 2026-09-22）：400 腿的零转发
// 结构性保证 = handler 各校验出口不调 Hub.Send，此处补显式观测面；非阻塞 select
// 免 sleep（GC5）。
func expectNoFrame(t *testing.T, frames chan string) {
	t.Helper()
	select {
	case raw := <-frames:
		t.Fatalf("不应有转发帧, got %s", raw)
	default:
	}
}

// TestCandidatesFullChainConnectingToTransferring 全链（brief ⑤-1）：temp 全链至
// accepted → sender POST candidates → 200 {} + 对端收 connect.candidates（kept 原文）
// + GET state=connecting（accepted→connecting 触发点）→ POST path → 200
// {"state":"transferring"}（connecting→transferring 触发点）+ path_* 三列落库 +
// ipv6 两口径各 +1。
func TestCandidatesFullChainConnectingToTransferring(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("cand-chain-sender")
	receiver := fx.register("cand-chain-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	rConn := fx.sessConnect(receiver)
	rFrames, _ := collectFrames(t, rConn)
	sConn := fx.sessConnect(sender)
	sFrames, _ := collectFrames(t, sConn)

	sid := sessAcceptPair(t, fx, sender, receiver, plain)
	if env := receiveFrame(t, sFrames); env.Type != "pair.accepted" {
		t.Fatalf("type = %q, want pair.accepted", env.Type)
	}
	// receiver 帧序：pair.request（/pair 时）先于 connect.candidates
	if env := receiveFrame(t, rFrames); env.Type != "pair.request" {
		t.Fatalf("type = %q, want pair.request", env.Type)
	}
	c1, e1 := metricsCounter(t, fx, mNameIPv6Cands), metricsCounter(t, fx, mNameIPv6Estab)

	batch := []any{
		candEntry("lan", "192.168.1.10", 5000, 100),
		candEntry("ipv6", "2606:4700::1111", 5001, 90),
	}
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/candidates", sender.token,
		map[string]any{"candidates": batch})
	if code != http.StatusOK {
		t.Fatalf("post candidates = %d (%s)", code, raw)
	}
	if m := sessDecode(t, raw); len(m) != 0 {
		t.Fatalf("body = %v, want {}", m)
	}
	// 对端（receiver）收 connect.candidates：载荷两键逐字、kept 原文保序
	env := receiveFrame(t, rFrames)
	if env.Type != "connect.candidates" {
		t.Fatalf("type = %q, want connect.candidates", env.Type)
	}
	var cc struct {
		SessionID  string                 `json:"session_id"`
		Candidates []candidates.Candidate `json:"candidates"`
	}
	if err := json.Unmarshal(env.Payload, &cc); err != nil {
		t.Fatalf("payload: %v", err)
	}
	if cc.SessionID != sid {
		t.Fatalf("payload session_id = %q, want %q", cc.SessionID, sid)
	}
	expectCandidates(t, cc.Candidates,
		candidates.Candidate{Type: "lan", IP: "192.168.1.10", Port: 5000, Priority: 100},
		candidates.Candidate{Type: "ipv6", IP: "2606:4700::1111", Port: 5001, Priority: 90})

	// 状态门槛触发点①：accepted → connecting
	code, raw = fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid, receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("get = %d (%s)", code, raw)
	}
	if m := sessDecode(t, raw); m["state"] != "connecting" {
		t.Fatalf("state = %v, want connecting（POST candidates 触发点）", m["state"])
	}

	// POST path：connecting → transferring + 响应恰 {"state"} 一键
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/path", sender.token,
		map[string]any{"path_type": "ipv6", "measured_mbps": 42.5, "selected_reason": "fastest"})
	if code != http.StatusOK {
		t.Fatalf("post path = %d (%s)", code, raw)
	}
	if m := sessDecode(t, raw); len(m) != 1 || m["state"] != "transferring" {
		t.Fatalf("path body = %v, want exactly {state:transferring}", m)
	}
	state, pathType, mbps, reason := sessPathRow(t, fx, sid)
	if state != "transferring" || pathType != "ipv6" || mbps == nil || *mbps != "42.50" || reason == nil || *reason != "fastest" {
		t.Fatalf("path cols = (%s, %s, %v, %v), want (transferring, ipv6, 42.50, fastest)", state, pathType, mbps, reason)
	}
	// ipv6 两口径各恰 +1：口径① firstIPv6、口径② prevPathType 空串 → ipv6
	if got := metricsCounter(t, fx, mNameIPv6Cands) - c1; got != 1 {
		t.Fatalf("口径① delta = %v, want 1", got)
	}
	if got := metricsCounter(t, fx, mNameIPv6Estab) - e1; got != 1 {
		t.Fatalf("口径② delta = %v, want 1", got)
	}
}

// TestCandidatesGateTransferringPaused S1 门扩钉子（RB-01，2026-10-01）：transferring
// 与 paused 态 POST candidates → 200 {} + 零迁移（幂等面同 connecting，Q5+S1 裁定）
// + 对端照收 connect.candidates 转发（换端口保证 added>0——去重键=type+ip+port，
// priority 不参与）。其余态仍 409 由负矩阵既有 pending 腿钉死。帧 drain 两点：
// pair.request 与 accepted 腿的转发帧显式消费，步 4/5 的 type 断言以通道空为基线
// （receiveFrame 不过滤 type，负矩阵同款纪律）。
func TestCandidatesGateTransferringPaused(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("gate-sender")
	receiver := fx.register("gate-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	rConn := fx.sessConnect(receiver)
	rFrames, _ := collectFrames(t, rConn)
	sConn := fx.sessConnect(sender)
	_, _ = collectFrames(t, sConn)

	sid := sessAcceptPair(t, fx, sender, receiver, plain)
	// receiver 帧序：pair.request（/pair 时）先于一切 candidates 转发——消费积压帧
	receiveFrame(t, rFrames)

	// accepted 态既有行为顺带固锚：200 {} + accepted→connecting 触发点
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/candidates", sender.token,
		map[string]any{"candidates": []any{candEntry("lan", "192.168.2.1", 50001, 1)}})
	if code != http.StatusOK {
		t.Fatalf("post candidates(accepted) = %d (%s)", code, raw)
	}
	if m := sessDecode(t, raw); len(m) != 0 {
		t.Fatalf("body = %v, want {}", m)
	}
	if state, _ := fx.sessState(t, sid); state != "connecting" {
		t.Fatalf("state = %q, want connecting（POST candidates 触发点）", state)
	}
	// drain：added>0 触发 Hub.Send 转发（accepted 腿），消费归零基线
	receiveFrame(t, rFrames)

	// transferring 态门扩三断言：200 {}；零迁移；对端收 connect.candidates 载荷
	// session_id=sid（端口 50002——换端口才保证 added>0 走转发）
	sessTransition(t, fx, sid, session.StateConnecting, session.StateTransferring)
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/candidates", sender.token,
		map[string]any{"candidates": []any{candEntry("lan", "192.168.2.1", 50002, 1)}})
	if code != http.StatusOK {
		t.Fatalf("post candidates(transferring) = %d (%s)", code, raw)
	}
	if m := sessDecode(t, raw); len(m) != 0 {
		t.Fatalf("body = %v, want {}", m)
	}
	if state, _ := fx.sessState(t, sid); state != "transferring" {
		t.Fatalf("state = %q, want transferring（零迁移）", state)
	}
	env := receiveFrame(t, rFrames)
	if env.Type != "connect.candidates" {
		t.Fatalf("type = %q, want connect.candidates", env.Type)
	}
	var cc struct {
		SessionID string `json:"session_id"`
	}
	if err := json.Unmarshal(env.Payload, &cc); err != nil {
		t.Fatalf("payload: %v", err)
	}
	if cc.SessionID != sid {
		t.Fatalf("payload session_id = %q, want %q", cc.SessionID, sid)
	}

	// paused 态门扩三断言（:246-250 判例原样直迁；端口 50003 同款）
	svc := &session.Service{DB: fx.pool}
	if _, err := svc.Transition(context.Background(), sid, session.StateTransferring, session.StatePaused,
		"peer_offline", "", fx.fc.Now()); err != nil {
		t.Fatalf("pause: %v", err)
	}
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/candidates", sender.token,
		map[string]any{"candidates": []any{candEntry("lan", "192.168.2.1", 50003, 1)}})
	if code != http.StatusOK {
		t.Fatalf("post candidates(paused) = %d (%s)", code, raw)
	}
	if m := sessDecode(t, raw); len(m) != 0 {
		t.Fatalf("body = %v, want {}", m)
	}
	if state, _ := fx.sessState(t, sid); state != "paused" {
		t.Fatalf("state = %q, want paused（零迁移）", state)
	}
	env = receiveFrame(t, rFrames)
	if env.Type != "connect.candidates" {
		t.Fatalf("type = %q, want connect.candidates（paused 照投递）", env.Type)
	}
	if err := json.Unmarshal(env.Payload, &cc); err != nil {
		t.Fatalf("payload: %v", err)
	}
	if cc.SessionID != sid {
		t.Fatalf("payload session_id = %q, want %q", cc.SessionID, sid)
	}
}

// TestResumeStatePausedToTransferring FR-4.6e（brief ⑤-2）：paused 会话 → receiver
// POST resume-state → 200 {} + state=transferring + pause_reason 清空 + 发送端收
// resume.state 帧载荷逐字（:2136 四键 + session_id，REVISION A1）；transferring 再报
// 仅转发不迁移（Q5）、事件零新增。
func TestResumeStatePausedToTransferring(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("resume-sender")
	receiver := fx.register("resume-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	sConn := fx.sessConnect(sender)
	sFrames, _ := collectFrames(t, sConn)
	rConn := fx.sessConnect(receiver)
	_, _ = collectFrames(t, rConn)

	sid := sessAcceptPair(t, fx, sender, receiver, plain)
	if env := receiveFrame(t, sFrames); env.Type != "pair.accepted" {
		t.Fatalf("type = %q, want pair.accepted", env.Type)
	}
	sessTransition(t, fx, sid, session.StateAccepted, session.StateConnecting)
	sessTransition(t, fx, sid, session.StateConnecting, session.StateTransferring)
	svc := &session.Service{DB: fx.pool}
	if _, err := svc.Transition(context.Background(), sid, session.StateTransferring, session.StatePaused,
		"peer_offline", "", fx.fc.Now()); err != nil {
		t.Fatalf("pause: %v", err)
	}
	// PC-01 收紧适配：resume-state 的 file_id 须真实存在且属本会话（M1 时任意串可
	// 过）——钉字面 id 直插 fixture 行，下游 resume.state 载荷逐字断言零改动；
	// 会话行清理时经 FK ON DELETE CASCADE 带走，无需单独清理
	if _, err := fx.pool.Exec(context.Background(),
		`INSERT INTO files (file_id, session_id, rel_path, size, hash, state)
		 VALUES ('file_abcdefghijklmnopqrstuv', $1, 'resume.bin', 10, NULL, 'pending')`, sid); err != nil {
		t.Fatalf("seed file row: %v", err)
	}

	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/resume-state", receiver.token,
		map[string]any{"file_id": "file_abcdefghijklmnopqrstuv", "contiguous_offset": 12345,
			"bitmap_ranges": [][2]uint64{{0, 111}, {1, 222}}, "verified_ok": true})
	if code != http.StatusOK {
		t.Fatalf("resume-state = %d (%s)", code, raw)
	}
	if m := sessDecode(t, raw); len(m) != 0 {
		t.Fatalf("body = %v, want {}", m)
	}
	// DB：paused → transferring + pause_reason 清空（Transition 恢复语义）
	state, pause := fx.sessState(t, sid)
	if state != "transferring" || pause != nil {
		t.Fatalf("session = (%q, %v), want (transferring, NULL)", state, pause)
	}
	// 发送端收 resume.state：五键载荷逐字
	env := receiveFrame(t, sFrames)
	if env.Type != "resume.state" {
		t.Fatalf("type = %q, want resume.state", env.Type)
	}
	var rs resumeStateEvent
	if err := json.Unmarshal(env.Payload, &rs); err != nil {
		t.Fatalf("payload: %v", err)
	}
	// 逐键断言（结构体含切片不可比较；键名/取值 = :2136 逐字 + session_id）
	if rs.SessionID != sid || rs.FileID != "file_abcdefghijklmnopqrstuv" || rs.ContiguousOffset != 12345 ||
		rs.VerifiedOK != true || len(rs.BitmapRanges) != 2 ||
		rs.BitmapRanges[0] != [2]uint64{0, 111} || rs.BitmapRanges[1] != [2]uint64{1, 222} {
		t.Fatalf("payload = %+v, want session_id=%s file_id=file_abcdefghijklmnopqrstuv offset=12345 ranges=[[0,111],[1,222]] verified_ok=true", rs, sid)
	}
	if !strings.Contains(string(env.Payload), `"verified_ok":true`) {
		t.Fatalf("payload = %s, want verified_ok:true 逐字", env.Payload)
	}

	// transferring 再报：仅转发不迁移（Q5）、事件零新增
	events := sessEventCount(t, fx, sid)
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/resume-state", receiver.token,
		map[string]any{"file_id": "file_abcdefghijklmnopqrstuv", "contiguous_offset": 23456,
			"bitmap_ranges": [][2]uint64{{2, 333}}, "verified_ok": false})
	if code != http.StatusOK {
		t.Fatalf("resume-state(again) = %d (%s)", code, raw)
	}
	if state, _ := fx.sessState(t, sid); state != "transferring" {
		t.Fatalf("state = %q, want transferring（仅转发）", state)
	}
	if got := sessEventCount(t, fx, sid); got != events {
		t.Fatalf("events = %d → %d, want 不变（仅转发无迁移）", events, got)
	}
	env = receiveFrame(t, sFrames)
	if env.Type != "resume.state" {
		t.Fatalf("type = %q, want resume.state（仅转发仍投递）", env.Type)
	}
}

// TestPathAndCandidatesNegativeMatrix 负断言矩阵（brief ⑤-4）：pending + candidates
// → 409；accepted + path → 409；shape 非法批 400 且零迁移零计数零事件（R-I3 成对）；
// 单批 25 → 400；非当事方 404（不泄露）；sender resume-state → 404（B6）；pending +
// resume-state → 409；bitmap 4097 → 400 fields=["bitmap_ranges"]；GET 全状态可拉
// （pending 亦可，R-C3）。
func TestPathAndCandidatesNegativeMatrix(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("neg-sender")
	receiver := fx.register("neg-receiver")
	stranger := fx.register("neg-stranger")
	plain, _ := fx.sessCreateKey(receiver)
	rConn := fx.sessConnect(receiver)
	rFrames, _ := collectFrames(t, rConn)

	sid := fx.sessPairPending(sender, plain)
	// 消费 /pair 的 pair.request 帧：后续 400 腿的「零转发」断言以通道空为判据（M2）
	receiveFrame(t, rFrames)
	// pending + GET candidates → 200 空列表（GET 全状态可拉，当事方即可）
	code, raw := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/candidates", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("get(pending) = %d (%s)", code, raw)
	}
	if m := sessDecode(t, raw); len(m) != 1 {
		t.Fatalf("get body = %v, want exactly {candidates:[]}", m)
	}
	// pending + POST candidates → 409
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/candidates", sender.token,
		map[string]any{"candidates": []any{candEntry("lan", "192.168.2.1", 1, 1)}})
	if code != http.StatusConflict {
		t.Fatalf("post candidates(pending) = %d (%s), want 409", code, raw)
	}
	if got := sessDecode(t, raw)["error"]; got != "SESSION_STATE_CONFLICT" {
		t.Fatalf("error = %v, want SESSION_STATE_CONFLICT", got)
	}

	// accept 同一会话（temp 密钥在此消耗——同密钥再 accept 必 409 KEY_ALREADY_USED，
	// 故后续 accepted 断言须仍打在本会话上）
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/accept", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("accept = %d (%s)", code, raw)
	}
	// accepted + POST path → 409（无 accepted→transferring 边：未报候选不得建链完成）
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/path", sender.token,
		map[string]any{"path_type": "lan"})
	if code != http.StatusConflict {
		t.Fatalf("post path(accepted) = %d (%s), want 409", code, raw)
	}
	if got := sessDecode(t, raw)["error"]; got != "SESSION_STATE_CONFLICT" {
		t.Fatalf("error = %v, want SESSION_STATE_CONFLICT", got)
	}

	// shape 非法批 → 400 且零迁移零计数零事件（成对断言，R-I3）
	eventsBefore := sessEventCount(t, fx, sid)
	ghostBefore := metricsCounter(t, fx, mNameGhost)
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/candidates", sender.token,
		map[string]any{"candidates": []any{candEntry("banana", "192.168.2.1", 1, 1)}})
	if code != http.StatusBadRequest {
		t.Fatalf("post candidates(bad shape) = %d (%s), want 400", code, raw)
	}
	m := sessDecode(t, raw)
	if m["error"] != "VALIDATION_FAILED" {
		t.Fatalf("error = %v, want VALIDATION_FAILED", m["error"])
	}
	fields, _ := m["details"].(map[string]any)["fields"].([]any)
	if len(fields) != 1 || fields[0] != "candidates" {
		t.Fatalf("fields = %v, want [candidates]", m["details"])
	}
	expectNoFrame(t, rFrames) // shape 400 零转发腿（R-I3，结构性保证 + 显式断言）
	overCap := make([]any, candidates.MaxCandidatesPerParty+1)
	for i := range overCap {
		overCap[i] = candEntry("lan", fmt.Sprintf("192.168.3.%d", i+1), i+1, 1)
	}
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/candidates", sender.token,
		map[string]any{"candidates": overCap})
	if code != http.StatusBadRequest {
		t.Fatalf("post candidates(25) = %d (%s), want 400", code, raw)
	}
	if got := sessDecode(t, raw)["error"]; got != "VALIDATION_FAILED" {
		t.Fatalf("error = %v, want VALIDATION_FAILED", got)
	}
	expectNoFrame(t, rFrames) // 超限 400 零转发腿（R-I3，同上）
	if got := metricsCounter(t, fx, mNameGhost) - ghostBefore; got != 0 {
		t.Fatalf("ghost delta = %v, want 0（400 零计数）", got)
	}
	if got := sessEventCount(t, fx, sid); got != eventsBefore {
		t.Fatalf("events = %d → %d, want 不变（400 零事件）", eventsBefore, got)
	}
	if state, _ := fx.sessState(t, sid); state != "accepted" {
		t.Fatalf("state = %q, want accepted（400 零迁移）", state)
	}

	// 非当事方：candidates POST/GET 与 path 全 404 不泄露
	fx.sessResetIPBucket()
	for _, tc := range []struct {
		name, method, path string
	}{{"stranger post candidates", http.MethodPost, "/candidates"},
		{"stranger get candidates", http.MethodGet, "/candidates"},
		{"stranger post path", http.MethodPost, "/path"}} {
		code, raw = fx.sessAuthed(tc.method, "/api/v1/sessions/"+sid+tc.path, stranger.token,
			map[string]any{"candidates": []any{candEntry("lan", "192.168.2.2", 1, 1)}})
		if code != http.StatusNotFound {
			t.Fatalf("%s = %d (%s), want 404", tc.name, code, raw)
		}
		if got := sessDecode(t, raw)["error"]; got != "SESSION_NOT_FOUND" {
			t.Fatalf("%s error = %v, want SESSION_NOT_FOUND", tc.name, got)
		}
	}
	// sender 调 resume-state → 404（receiver 专属，角色不符同码不泄露——B6）
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/resume-state", sender.token,
		map[string]any{"file_id": "file_x", "contiguous_offset": 0, "bitmap_ranges": [][2]uint64{}, "verified_ok": true})
	if code != http.StatusNotFound {
		t.Fatalf("sender resume-state = %d (%s), want 404", code, raw)
	}
	if got := sessDecode(t, raw)["error"]; got != "SESSION_NOT_FOUND" {
		t.Fatalf("error = %v, want SESSION_NOT_FOUND", got)
	}

	// pending 会话上的 resume-state：bitmap 超限先于状态门槛（B4 校验落点）→ 400；
	// 合法 bitmap + pending → 409（状态门槛其余态拒绝）。sid2 须用新密钥（F2，审查门
	// 2026-09-22）：首个 temp 密钥已在本会话 accept 时 ConsumeByKeyID 烧毁，同 plain
	// 再 pair 必 409 KEY_ALREADY_USED
	plain2, _ := fx.sessCreateKey(receiver)
	sid2 := fx.sessPairPending(sender, plain2)
	// PC-01 收紧适配：bitmap 400 腿与状态门槛 409 腿须先过 file_id 归属查表才能
	// 到达各自的门——为 sid2 直插 fixture 行（404 面「查无 file_id」负例已由
	// sessions_integration_test.go TestResumeStateFileIDNotInSession 钉死）
	sid2File := "file_pc01negmatrix000000001"
	if _, err := fx.pool.Exec(context.Background(),
		`INSERT INTO files (file_id, session_id, rel_path, size, hash, state)
		 VALUES ($1, $2, 'neg.bin', 10, NULL, 'pending')`, sid2File, sid2); err != nil {
		t.Fatalf("seed file row: %v", err)
	}
	fx.sessResetIPBucket()
	bigRanges := make([][2]uint64, MaxResumeBitmapRanges+1)
	for i := range bigRanges {
		bigRanges[i] = [2]uint64{uint64(i), 1}
	}
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid2+"/resume-state", receiver.token,
		map[string]any{"file_id": sid2File, "contiguous_offset": 0, "bitmap_ranges": bigRanges, "verified_ok": true})
	if code != http.StatusBadRequest {
		t.Fatalf("resume-state(bitmap 4097) = %d (%s), want 400", code, raw)
	}
	m = sessDecode(t, raw)
	fields, _ = m["details"].(map[string]any)["fields"].([]any)
	if m["error"] != "VALIDATION_FAILED" || len(fields) != 1 || fields[0] != "bitmap_ranges" {
		t.Fatalf("error/details = %v / %v, want VALIDATION_FAILED [bitmap_ranges]", m["error"], m["details"])
	}
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid2+"/resume-state", receiver.token,
		map[string]any{"file_id": sid2File, "contiguous_offset": 0, "bitmap_ranges": [][2]uint64{}, "verified_ok": true})
	if code != http.StatusConflict {
		t.Fatalf("resume-state(pending) = %d (%s), want 409", code, raw)
	}
	if got := sessDecode(t, raw)["error"]; got != "SESSION_STATE_CONFLICT" {
		t.Fatalf("error = %v, want SESSION_STATE_CONFLICT", got)
	}
}

// TestCandidatesDedupGetAndCap25 GET 对端列表逐字（去重保留首条 R-M1、上报序）+
// 累计上限：双端交替报满 24 后第 25 新键 → 400（Q2 per-party）。
func TestCandidatesDedupGetAndCap25(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("cap-sender")
	receiver := fx.register("cap-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	fx.sessConnect(receiver)

	sid := sessAcceptPair(t, fx, sender, receiver, plain)
	post := func(dev sessDevice, batch []any) (int, []byte) {
		return fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/candidates", dev.token,
			map[string]any{"candidates": batch})
	}
	get := func(dev sessDevice) []candidates.Candidate {
		code, raw := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/candidates", dev.token, nil)
		if code != http.StatusOK {
			t.Fatalf("get candidates = %d (%s)", code, raw)
		}
		var resp candidatesResponse
		if err := json.Unmarshal(raw, &resp); err != nil {
			t.Fatalf("get body: %v (%s)", err, raw)
		}
		return resp.Candidates
	}
	lanAt := func(i, pri int) map[string]any {
		return candEntry("lan", fmt.Sprintf("192.168.20.%d", i+1), 6000+i, pri)
	}
	asCands := func(pairs ...[2]int) []candidates.Candidate {
		out := make([]candidates.Candidate, len(pairs))
		for i, p := range pairs {
			out[i] = candidates.Candidate{Type: "lan", IP: fmt.Sprintf("192.168.20.%d", p[0]+1), Port: 6000 + p[0], Priority: uint32(p[1])}
		}
		return out
	}

	// sender 批 1：12 条（首条 pri=100 供保留首条断言）
	if code, raw := post(sender, []any{lanAt(0, 100), lanAt(1, 1), lanAt(2, 1), lanAt(3, 1), lanAt(4, 1), lanAt(5, 1),
		lanAt(6, 1), lanAt(7, 1), lanAt(8, 1), lanAt(9, 1), lanAt(10, 1), lanAt(11, 1)}); code != http.StatusOK {
		t.Fatalf("b1 = %d (%s)", code, raw)
	}
	// GET 语义：sender 看到对端（receiver，尚空）；receiver 看到 sender 的 12 条按上报序
	expectCandidates(t, get(sender))
	expectCandidates(t, get(receiver), asCands([2]int{0, 100}, [2]int{1, 1}, [2]int{2, 1}, [2]int{3, 1},
		[2]int{4, 1}, [2]int{5, 1}, [2]int{6, 1}, [2]int{7, 1}, [2]int{8, 1}, [2]int{9, 1}, [2]int{10, 1}, [2]int{11, 1})...)
	// 去重保留首条：同键重报（仅 priority 变）不新增不改首条；混入 1 新键
	if code, raw := post(sender, []any{lanAt(0, 999), lanAt(12, 1)}); code != http.StatusOK {
		t.Fatalf("dedup batch = %d (%s)", code, raw)
	}
	expectCandidates(t, get(receiver), asCands([2]int{0, 100}, [2]int{1, 1}, [2]int{2, 1}, [2]int{3, 1},
		[2]int{4, 1}, [2]int{5, 1}, [2]int{6, 1}, [2]int{7, 1}, [2]int{8, 1}, [2]int{9, 1}, [2]int{10, 1}, [2]int{11, 1}, [2]int{12, 1})...)
	// receiver 累计 11 条（上限 per-party 隔离：sender 13 条不占 receiver 配额）
	receiverBatch := make([]any, 11)
	for i := range receiverBatch {
		receiverBatch[i] = candEntry("lan", fmt.Sprintf("192.168.21.%d", i+1), 7000+i, 5)
	}
	if code, raw := post(receiver, receiverBatch); code != http.StatusOK {
		t.Fatalf("receiver batch = %d (%s)", code, raw)
	}
	expectCandidates(t, get(sender), func() []candidates.Candidate {
		out := make([]candidates.Candidate, 11)
		for i := range out {
			out[i] = candidates.Candidate{Type: "lan", IP: fmt.Sprintf("192.168.21.%d", i+1), Port: 7000 + i, Priority: 5}
		}
		return out
	}()...)
	// sender 补至 24 后第 25 新键 → 400（Q2；上限判定 held 兜 0 由 store 单测钉）
	senderRest := make([]any, 11)
	for i := range senderRest {
		senderRest[i] = candEntry("lan", fmt.Sprintf("192.168.22.%d", i+1), 8000+i, 1)
	}
	if code, raw := post(sender, senderRest); code != http.StatusOK {
		t.Fatalf("fill batch = %d (%s)", code, raw)
	}
	fx.sessResetIPBucket()
	code, raw := post(sender, []any{candEntry("lan", "192.168.23.1", 9001, 1)})
	if code != http.StatusBadRequest {
		t.Fatalf("25th new key = %d (%s), want 400", code, raw)
	}
	m := sessDecode(t, raw)
	fields, _ := m["details"].(map[string]any)["fields"].([]any)
	if m["error"] != "VALIDATION_FAILED" || len(fields) != 1 || fields[0] != "candidates" {
		t.Fatalf("error/details = %v / %v, want VALIDATION_FAILED [candidates]", m["error"], m["details"])
	}
	// 超限批零副作用：receiver 视角仍 24 条
	if got := len(get(receiver)); got != candidates.MaxCandidatesPerParty {
		t.Fatalf("after cap get = %d, want 24（超限零副作用）", got)
	}
}

// TestGhostBatchFilteredAndCounted 幽灵族批（brief ⑤：AC-26 端到端面）：混提
// Teredo/6to4/ULA/链路本地/环回 + 合法 GUA → 200 不拒批、转发载荷只含合法项、
// CountGhostFiltered 前后差恰 5（R-M8）。
func TestGhostBatchFilteredAndCounted(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("ghost-sender")
	receiver := fx.register("ghost-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	rConn := fx.sessConnect(receiver)
	rFrames, _ := collectFrames(t, rConn)

	sid := sessAcceptPair(t, fx, sender, receiver, plain)
	// receiver 帧序：pair.request 先于 connect.candidates
	if env := receiveFrame(t, rFrames); env.Type != "pair.request" {
		t.Fatalf("type = %q, want pair.request", env.Type)
	}
	ghostBefore := metricsCounter(t, fx, mNameGhost)
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/candidates", sender.token,
		map[string]any{"candidates": []any{
			candEntry("ipv6", "2001:0:9c0:ffff::1", 1, 1),  // Teredo 2001::/32（F-A，CI 35721927117：原样例五组无 :: 属非法字面量，shape 400 系服务端正确行为——测试数据改合法地址）
			candEntry("ipv6", "2002:c000:201::1", 1, 1),    // 6to4 2002::/16
			candEntry("ipv6", "fd00::1", 1, 1),             // ULA fc00::/7（非 GUA）
			candEntry("ipv6", "fe80::1", 1, 1),             // 链路本地 fe80::/10
			candEntry("ipv6", "::1", 1, 1),                 // 环回
			candEntry("ipv6", "2606:4700::4321", 4321, 10), // 合法 GUA 2000::/3
		}})
	if code != http.StatusOK {
		t.Fatalf("ghost batch = %d (%s)", code, raw)
	}
	if got := metricsCounter(t, fx, mNameGhost) - ghostBefore; got != 5 {
		t.Fatalf("ghost delta = %v, want 5", got)
	}
	env := receiveFrame(t, rFrames)
	if env.Type != "connect.candidates" {
		t.Fatalf("type = %q, want connect.candidates", env.Type)
	}
	var cc struct {
		SessionID  string                 `json:"session_id"`
		Candidates []candidates.Candidate `json:"candidates"`
	}
	if err := json.Unmarshal(env.Payload, &cc); err != nil {
		t.Fatalf("payload: %v", err)
	}
	if cc.SessionID != sid {
		t.Fatalf("session_id = %q, want %q", cc.SessionID, sid)
	}
	// 转发载荷只含合法项（kept 原文；剔条不拒批）
	expectCandidates(t, cc.Candidates, candidates.Candidate{Type: "ipv6", IP: "2606:4700::4321", Port: 4321, Priority: 10})
	// GET 对端列表同面：仅 GUA
	code, raw = fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/candidates", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("get = %d (%s)", code, raw)
	}
	var resp candidatesResponse
	if err := json.Unmarshal(raw, &resp); err != nil {
		t.Fatalf("get body: %v", err)
	}
	expectCandidates(t, resp.Candidates, candidates.Candidate{Type: "ipv6", IP: "2606:4700::4321", Port: 4321, Priority: 10})
}

// TestIPv6DisabledStripsIPv6 ipv6_enabled=false（Q11）：合法 GUA 亦被服务端剔除
// （计 ghost）、转发载荷无 ipv6 条目。
func TestIPv6DisabledStripsIPv6(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("v6off-sender")
	receiver := fx.register("v6off-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	rConn := fx.sessConnect(receiver)
	rFrames, _ := collectFrames(t, rConn)

	sid := sessAcceptPair(t, fx, sender, receiver, plain)
	// receiver 帧序：pair.request 先于 connect.candidates
	if env := receiveFrame(t, rFrames); env.Type != "pair.request" {
		t.Fatalf("type = %q, want pair.request", env.Type)
	}
	ghostBefore := metricsCounter(t, fx, mNameGhost)
	c1 := metricsCounter(t, fx, mNameIPv6Cands)
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/candidates", sender.token,
		map[string]any{"candidates": []any{
			candEntry("lan", "192.168.30.1", 1, 1),
			candEntry("ipv6", "2606:4700::5678", 2, 2),
		}, "ipv6_enabled": false})
	if code != http.StatusOK {
		t.Fatalf("v6off batch = %d (%s)", code, raw)
	}
	// ipv6 条目计入 ghost（Q11 与 Q6 同口径）；口径①不触发（条目未入 Store）
	if got := metricsCounter(t, fx, mNameGhost) - ghostBefore; got != 1 {
		t.Fatalf("ghost delta = %v, want 1", got)
	}
	if got := metricsCounter(t, fx, mNameIPv6Cands) - c1; got != 0 {
		t.Fatalf("口径① delta = %v, want 0（ipv6 条目被剔不触发）", got)
	}
	env := receiveFrame(t, rFrames)
	if env.Type != "connect.candidates" {
		t.Fatalf("type = %q, want connect.candidates", env.Type)
	}
	if strings.Contains(string(env.Payload), "2606:4700::5678") || strings.Contains(string(env.Payload), `"ipv6"`) {
		t.Fatalf("payload = %s, want 无 ipv6 条目", env.Payload)
	}
	var cc struct {
		SessionID  string                 `json:"session_id"`
		Candidates []candidates.Candidate `json:"candidates"`
	}
	if err := json.Unmarshal(env.Payload, &cc); err != nil {
		t.Fatalf("payload: %v", err)
	}
	expectCandidates(t, cc.Candidates, candidates.Candidate{Type: "lan", IP: "192.168.30.1", Port: 1, Priority: 1})
}

// TestIPv6CountersOnceEach 两口径恰一次语义（Q7/R-B3）：口径①会话级——对端再报
// GUA 不双计；口径②——ipv6→ipv6 不计、翻转 lan→ipv6 再计（近似去重行为钉子）。
func TestIPv6CountersOnceEach(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("cnt-sender")
	receiver := fx.register("cnt-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	fx.sessConnect(receiver)

	sid := sessAcceptPair(t, fx, sender, receiver, plain)
	c1 := metricsCounter(t, fx, mNameIPv6Cands)
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/candidates", sender.token,
		map[string]any{"candidates": []any{candEntry("ipv6", "2606:4700::a001", 1, 1)}})
	if code != http.StatusOK {
		t.Fatalf("batch1 = %d (%s)", code, raw)
	}
	if got := metricsCounter(t, fx, mNameIPv6Cands) - c1; got != 1 {
		t.Fatalf("口径① delta = %v, want 1（首次）", got)
	}
	// 对端再报 GUA：会话级标记已置——不双计（Q7 口径①修订裁定 2026-09-22）
	fx.sessResetIPBucket()
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/candidates", receiver.token,
		map[string]any{"candidates": []any{candEntry("ipv6", "2408:8207::a002", 2, 2)}})
	if code != http.StatusOK {
		t.Fatalf("batch2 = %d (%s)", code, raw)
	}
	if got := metricsCounter(t, fx, mNameIPv6Cands) - c1; got != 1 {
		t.Fatalf("口径① delta = %v, want 仍 1（会话级恰一次）", got)
	}

	e1 := metricsCounter(t, fx, mNameIPv6Estab)
	postPath := func(pt string) {
		t.Helper()
		code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/path", sender.token,
			map[string]any{"path_type": pt})
		if code != http.StatusOK {
			t.Fatalf("post path(%s) = %d (%s)", pt, code, raw)
		}
	}
	postPath("ipv6") // connecting→transferring，prev="" → +1
	if got := metricsCounter(t, fx, mNameIPv6Estab) - e1; got != 1 {
		t.Fatalf("口径② delta = %v, want 1（首次 ipv6）", got)
	}
	postPath("ipv6") // prev=ipv6 → 不计
	if got := metricsCounter(t, fx, mNameIPv6Estab) - e1; got != 1 {
		t.Fatalf("口径② delta = %v, want 仍 1（prev=ipv6 不计）", got)
	}
	postPath("lan")  // 仅列更新
	postPath("ipv6") // prev=lan → 再计（R-B3 病态翻转多计的行为面）
	if got := metricsCounter(t, fx, mNameIPv6Estab) - e1; got != 2 {
		t.Fatalf("口径② delta = %v, want 2（翻转后再计——R-B3 近似口径）", got)
	}
}

// TestCandidatesClearedAfterDrop 终态空列表（R-C3 一致面）× sweeper 真接线（§7
// 时序 5；U-M1-04 Task 4 ③ 改造：原「直调 fx.cands.Drop 等价模拟」升级为真
// StartSweeper 推进触发——空列表来自 sweepOnce 调用的 Drop，非测试直调）。三桶
// 各一直建会话（created_at/last_activity_at 锚定 fc.base——HTTP 建会话用真实时钟，
// 锚进 fakeClock 需脆弱的 setup 时长假设，TestSweeperExpiresPendingPushesTimeout
// 同判例）；候选直注双 party 的真实 Store 实例（pending 态 HTTP POST candidates 本
// 就 409——Q5 门槛；本用例验证的是 Drop 接线而非上报链路，直注不损失待验语义）。
// 全程不连任何 WS：离线判定定时器随连接建立（ws.go），无连接即无 peer_offline
// 干扰，transferring 会话可安全等 IdleExpired/Abandoned 桶。
func TestCandidatesClearedAfterDrop(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("drop-sender")
	receiver := fx.register("drop-receiver")
	svc := &session.Service{DB: fx.pool}
	_, keyID := fx.sessCreateKey(receiver) // key_id 列 REFERENCES receive_keys——直建会话须真密钥行
	sessAt := func(state string) string {
		t.Helper()
		rec, err := svc.Create(context.Background(), sender.id, receiver.id, keyID, "temp", state, 10, fx.base)
		if err != nil {
			t.Fatalf("Create(%s): %v", state, err)
		}
		return rec.ID
	}
	confirm := sessAt(session.StatePending)    // 桶① pending→expired（created_at 锚 base）
	idle := sessAt(session.StateAccepted)      // 桶② transferring→expired
	abandoned := sessAt(session.StateAccepted) // 桶③ paused→abandoned
	untouched := sessAt(session.StatePending)  // 结果集外哨兵：即迁 rejected——不满足任何桶谓词
	sessTransition(t, fx, untouched, session.StatePending, session.StateRejected)
	for _, sid := range []string{idle, abandoned} {
		sessTransition(t, fx, sid, session.StateAccepted, session.StateConnecting)
		sessTransition(t, fx, sid, session.StateConnecting, session.StateTransferring)
	}
	sessTransition(t, fx, abandoned, session.StateTransferring, session.StatePaused)
	for _, sid := range []string{confirm, idle, abandoned, untouched} {
		for _, party := range []string{sender.id, receiver.id} {
			if _, _, err := fx.cands.Add(sid, party, []candidates.Candidate{
				{Type: candidates.TypeLAN, IP: "192.168.40.1", Port: 1, Priority: 1},
			}); err != nil {
				t.Fatalf("Add %s/%s: %v", sid, party, err)
			}
		}
	}
	StartSweeper(context.Background(), sessionDeps{Pool: fx.pool, Sessions: svc, Hub: fx.hub, Candidates: fx.cands}, fx.fc)

	// 单次 Advance 覆盖三桶严格大于边界（last_activity/created_at 均 = base，15s
	// tick 网格）：confirm 首中 base+135s、idle base+1815s、abandoned base+7d+15s
	// ——终点取 7d+IdleTimeout+45s 富余覆盖全部
	fx.fc.Advance(session.AbandonedRetention + session.IdleTimeout + 45*time.Second)

	// DB：三桶各迁移到位（迁移与 Drop 同在 sweepOnce 一轮——空列表确由 sweeper 触发）
	for _, tc := range []struct{ sid, want string }{
		{confirm, "expired"}, {idle, "expired"}, {abandoned, "abandoned"},
	} {
		if state, _ := fx.sessState(t, tc.sid); state != tc.want {
			t.Fatalf("state(%s) = %q, want %s（sweeper 迁移到位）", tc.sid, state, tc.want)
		}
	}
	// 三桶终态 GET → 200 {"candidates":[]}：恰一键、非 nil 空数组（序列化 []）
	for _, sid := range []string{confirm, idle, abandoned} {
		code, raw := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/candidates", receiver.token, nil)
		if code != http.StatusOK {
			t.Fatalf("get after sweep(%s) = %d (%s)", sid, code, raw)
		}
		if m := sessDecode(t, raw); len(m) != 1 {
			t.Fatalf("get body(%s) = %v, want exactly {candidates:[]}", sid, m)
		}
		var resp candidatesResponse
		if err := json.Unmarshal(raw, &resp); err != nil {
			t.Fatalf("get body(%s): %v", sid, err)
		}
		if resp.Candidates == nil || len(resp.Candidates) != 0 {
			t.Fatalf("candidates(%s) = %v, want 非 nil 空数组（sweeper Drop 生效）", sid, resp.Candidates)
		}
	}
	// 结果集外哨兵：候选原样保留——空列表来自 per-session Drop，非全局清空
	code, raw := fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+untouched+"/candidates", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("get untouched = %d (%s)", code, raw)
	}
	var keep candidatesResponse
	if err := json.Unmarshal(raw, &keep); err != nil {
		t.Fatalf("get untouched body: %v", err)
	}
	expectCandidates(t, keep.Candidates,
		candidates.Candidate{Type: candidates.TypeLAN, IP: "192.168.40.1", Port: 1, Priority: 1})
}

// TestMeasuredMbpsUpperBound KI-015 关闭断言（U-C-01 T4）：measured_mbps ∈
// [0, maxMeasuredMbps] 上界执法三用例——100000（恰上界）非 400 且完整走通
// connecting→transferring；100000.01 → 400 VALIDATION_FAILED 且
// details.fields[0]="measured_mbps"（字符串数组形）；999999（KI-015 原事故值，
// ≥10^6 撞 NUMERIC(8,2) 的起点）→ 400。校验位于 ReportPath 之前，三腿均以
// connecting 会话为起点防状态语义干扰。
func TestMeasuredMbpsUpperBound(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("ki015-sender")
	receiver := fx.register("ki015-receiver")
	_ = fx.sessConnect(receiver)

	// 每腿独立会话（temp 密钥 accept 即消耗——同 TestPathAndCandidatesNegativeMatrix 判语）
	mkConnecting := func() string {
		plain, _ := fx.sessCreateKey(receiver)
		sid := sessAcceptPair(t, fx, sender, receiver, plain)
		sessTransition(t, fx, sid, session.StateAccepted, session.StateConnecting)
		return sid
	}

	// 恰上界 100000：非 400，进入后续语义（迁移 transferring + 落库）
	sid := mkConnecting()
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/path", sender.token,
		map[string]any{"path_type": "ipv6", "measured_mbps": 100000.0})
	if code != http.StatusOK {
		t.Fatalf("post path(mbps=100000) = %d (%s), want 200", code, raw)
	}
	if m := sessDecode(t, raw); m["state"] != "transferring" {
		t.Fatalf("state = %v, want transferring（上界值完整走通迁移）", m["state"])
	}
	if _, _, mbps, _ := sessPathRow(t, fx, sid); mbps == nil || *mbps != "100000.00" {
		t.Fatalf("path mbps = %v, want 100000.00（NUMERIC(8,2) 落库）", mbps)
	}

	// 超界 0.01：400 + fields[0]="measured_mbps"
	fx.sessResetIPBucket()
	sid = mkConnecting()
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/path", sender.token,
		map[string]any{"path_type": "ipv6", "measured_mbps": 100000.01})
	if code != http.StatusBadRequest {
		t.Fatalf("post path(mbps=100000.01) = %d (%s), want 400", code, raw)
	}
	m := sessDecode(t, raw)
	if m["error"] != "VALIDATION_FAILED" {
		t.Fatalf("error = %v, want VALIDATION_FAILED", m["error"])
	}
	fields, _ := m["details"].(map[string]any)["fields"].([]any)
	if len(fields) != 1 || fields[0] != "measured_mbps" {
		t.Fatalf("fields = %v, want [measured_mbps]", m["details"])
	}

	// KI-015 原事故值 999999 → 400 钉住（原行为：入库 500）
	fx.sessResetIPBucket()
	sid = mkConnecting()
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/path", sender.token,
		map[string]any{"path_type": "lan", "measured_mbps": 999999})
	if code != http.StatusBadRequest {
		t.Fatalf("post path(mbps=999999) = %d (%s), want 400", code, raw)
	}
	if got := sessDecode(t, raw)["error"]; got != "VALIDATION_FAILED" {
		t.Fatalf("error = %v, want VALIDATION_FAILED", got)
	}
}

// TestCandidatesProbePort probe_port 扩列（PC-02 C1）三腿：①合法——含 probe_port
// 的候选对端转发可见（connect.candidates kept 原文）+ GET 回读往返，同批缺席项
// （不带 probe_port）零语义变；②超域 65536 → 400 VALIDATION_FAILED
// fields=["probe_port"] 且零副作用（不落库不转发不迁移，R-I3 同源；本批 Review
// Focus #5 负例注入锚点）；③非整数（"abc"）→ decodeJSON 既有通用 400 形（json
// 反序列化失败属既有通用路径，不定制 fields）。
func TestCandidatesProbePort(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("probe-sender")
	receiver := fx.register("probe-receiver")
	plain, _ := fx.sessCreateKey(receiver)
	rConn := fx.sessConnect(receiver)
	rFrames, _ := collectFrames(t, rConn)
	sConn := fx.sessConnect(sender)
	sFrames, _ := collectFrames(t, sConn)

	sid := sessAcceptPair(t, fx, sender, receiver, plain)
	if env := receiveFrame(t, sFrames); env.Type != "pair.accepted" {
		t.Fatalf("type = %q, want pair.accepted", env.Type)
	}
	// receiver 帧序：pair.request（/pair 时）先于 connect.candidates
	if env := receiveFrame(t, rFrames); env.Type != "pair.request" {
		t.Fatalf("type = %q, want pair.request", env.Type)
	}

	// 腿①：合法含 probe_port 与缺席项各一——转发载荷与 GET 回读均逐字往返
	withProbe := map[string]any{"type": "lan", "ip": "192.168.50.1", "port": 5000, "priority": 100, "probe_port": 9443}
	absent := candEntry("lan", "192.168.50.2", 5001, 90)
	code, raw := fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/candidates", sender.token,
		map[string]any{"candidates": []any{withProbe, absent}})
	if code != http.StatusOK {
		t.Fatalf("post candidates(probe_port) = %d (%s)", code, raw)
	}
	wantPair := []candidates.Candidate{
		{Type: "lan", IP: "192.168.50.1", Port: 5000, Priority: 100, ProbePort: 9443},
		{Type: "lan", IP: "192.168.50.2", Port: 5001, Priority: 90},
	}
	env := receiveFrame(t, rFrames)
	if env.Type != "connect.candidates" {
		t.Fatalf("type = %q, want connect.candidates", env.Type)
	}
	var cc struct {
		SessionID  string                 `json:"session_id"`
		Candidates []candidates.Candidate `json:"candidates"`
	}
	if err := json.Unmarshal(env.Payload, &cc); err != nil {
		t.Fatalf("payload: %v", err)
	}
	if cc.SessionID != sid {
		t.Fatalf("payload session_id = %q, want %q", cc.SessionID, sid)
	}
	expectCandidates(t, cc.Candidates, wantPair...) // 转发对端可见（kept 原文含 probe_port）
	code, raw = fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/candidates", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("get candidates = %d (%s)", code, raw)
	}
	var resp candidatesResponse
	if err := json.Unmarshal(raw, &resp); err != nil {
		t.Fatalf("get body: %v", err)
	}
	expectCandidates(t, resp.Candidates, wantPair...) // GET 回读往返
	// 缺席项线格式零污染（C1 审查 M-2）：omitempty 面原始字节级键缺席负断言
	var rawEntries struct {
		Candidates []json.RawMessage `json:"candidates"`
	}
	if err := json.Unmarshal(raw, &rawEntries); err != nil {
		t.Fatalf("get body raw: %v", err)
	}
	for _, rc := range rawEntries.Candidates {
		if !strings.Contains(string(rc), "192.168.50.2") {
			continue
		}
		var kv map[string]json.RawMessage
		if err := json.Unmarshal(rc, &kv); err != nil {
			t.Fatalf("entry raw: %v", err)
		}
		if _, has := kv["probe_port"]; has {
			t.Fatalf("absent candidate carries probe_port key on wire: %s", rc)
		}
	}

	// 腿②：超域 65536 → 400 fields=["probe_port"]；零副作用（不落库不转发）
	fx.sessResetIPBucket()
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/candidates", sender.token,
		map[string]any{"candidates": []any{map[string]any{"type": "lan", "ip": "192.168.50.3", "port": 5002, "priority": 1, "probe_port": 65536}}})
	if code != http.StatusBadRequest {
		t.Fatalf("post candidates(probe_port=65536) = %d (%s), want 400", code, raw)
	}
	m := sessDecode(t, raw)
	fields, _ := m["details"].(map[string]any)["fields"].([]any)
	if m["error"] != "VALIDATION_FAILED" || len(fields) != 1 || fields[0] != "probe_port" {
		t.Fatalf("error/details = %v / %v, want VALIDATION_FAILED [probe_port]", m["error"], m["details"])
	}
	expectNoFrame(t, rFrames) // 400 零转发腿（R-I3，结构性保证 + 显式断言）
	code, raw = fx.sessAuthed(http.MethodGet, "/api/v1/sessions/"+sid+"/candidates", receiver.token, nil)
	if code != http.StatusOK {
		t.Fatalf("get after 400 = %d (%s)", code, raw)
	}
	if err := json.Unmarshal(raw, &resp); err != nil {
		t.Fatalf("get body: %v", err)
	}
	expectCandidates(t, resp.Candidates, wantPair...) // 400 不落库（仍恰腿①两条）

	// 腿③：非整数（"abc"）→ decodeJSON 既有通用 400 形（无 details.fields 定制）
	fx.sessResetIPBucket()
	code, raw = fx.sessAuthed(http.MethodPost, "/api/v1/sessions/"+sid+"/candidates", sender.token,
		map[string]any{"candidates": []any{map[string]any{"type": "lan", "ip": "192.168.50.3", "port": 5002, "priority": 1, "probe_port": "abc"}}})
	if code != http.StatusBadRequest {
		t.Fatalf("post candidates(probe_port=abc) = %d (%s), want 400", code, raw)
	}
	m = sessDecode(t, raw)
	if m["error"] != "VALIDATION_FAILED" || m["message"] != "request body is not valid JSON" {
		t.Fatalf("error/message = %v / %v, want decodeJSON 通用 400 形", m["error"], m["message"])
	}
	if _, has := m["details"]; has {
		t.Fatalf("details = %v, want 无（decodeJSON 通用形不定制 fields）", m["details"])
	}
}
