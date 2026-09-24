package relayoffer

import (
	"bytes"
	"encoding/json"
	"errors"
	"log/slog"
	"os"
	"reflect"
	"regexp"
	"strings"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/relayticket"
)

// testKey/testSessionID/testNow 均为测试域哑值（G4 约束的是真实 key/票据
// 不入 git/docs/日志；此处 key 取 session_offer.json 金样 note 里声明的公开
// 样例值——仅向量复现用，非生产值）。testNow 是金样锁定的历史时刻，只供
// 金样比对用——relayticket.Verify 按墙钟查 exp 且无 now 注入点，凡走 Verify
// 环回的用例时钟必须取 time.Now 邻域，用历史时刻必得过期票。
var (
	testKey       = []byte("aerofold-sample-ticket-key")
	testSessionID = "6f9619ff-8b86-d011-b42d-00c04fc964ff"
	testNow       = time.Date(2026, 9, 24, 11, 0, 0, 0, time.UTC)
	testOrigin    = "https://203-0-113-10.sslip.io"
)

// fakeClock 手动推进的确定性时钟（Now 注入点专用；不推进 = 固定时钟）。
type fakeClock struct{ cur time.Time }

func (c *fakeClock) Now() time.Time          { return c.cur }
func (c *fakeClock) Advance(d time.Duration) { c.cur = c.cur.Add(d) }

// newTestService 返回金样同参服务（sample key + sslip origin + TTL 1h），
// 时钟钉在当前时刻的整秒——Verify 环回不触发过期，且固定时钟可断言确定性。
func newTestService() (*Service, *fakeClock) {
	clock := &fakeClock{cur: time.Now().UTC().Truncate(time.Second)}
	svc := &Service{
		Key:  testKey,
		TTL:  time.Hour,
		URLs: AssembleURLs(testOrigin, []string{"3478", "3479"}),
		Now:  clock.Now,
	}
	return svc, clock
}

// hex32 是 sid/fp 的契约形态：恰 32 个小写 hex（与 relayticket sidRe 同口径）。
var hex32 = regexp.MustCompile(`^[0-9a-f]{32}$`)

// TestDeriveSIDHexForm ①派生形态：sid/fp 同模式异前缀，各恰 32 小写 hex 且
// 互异；值与 session_offer.json 金样独立复核值一致（T0 以 Python 手工编码）。
func TestDeriveSIDHexForm(t *testing.T) {
	sid := deriveHex("sid:", testKey, testSessionID)
	fp := deriveHex("fp:", testKey, testSessionID)
	for name, v := range map[string]string{"sid": sid, "fp": fp} {
		if !hex32.MatchString(v) {
			t.Errorf("%s = %q, 非 32 小写 hex 形态", name, v)
		}
	}
	if sid == fp {
		t.Errorf("sid 与 fp 同值 %q：前缀区分失效", sid)
	}
	// 金样独立复核值（python hmac 口径，见 wire/vectors/session_offer.json note）
	if want := "504d3eae9f2554b1b1fad3e7ca8d29d2"; sid != want {
		t.Errorf("sid = %q, want 金样 %q", sid, want)
	}
	if want := "7eaea1b35410f96cc56e98740232453e"; fp != want {
		t.Errorf("fp = %q, want 金样 %q", fp, want)
	}
}

// TestPairDeterministic ②确定性：同输入（同 key/同 sessionID/同时钟）产出
// 同 sid/同 fp/同 iat/exp；但票字面仍互异——确定性 ≠ 同票，jti 每票独立。
func TestPairDeterministic(t *testing.T) {
	svc, _ := newTestService() // 固定时钟（不推进）→ 同输入判定成立
	sid1, h1, g1, exp1, err := svc.Pair(testSessionID)
	if err != nil {
		t.Fatalf("Pair#1: %v", err)
	}
	sid2, h2, g2, exp2, err := svc.Pair(testSessionID)
	if err != nil {
		t.Fatalf("Pair#2: %v", err)
	}
	if sid1 != sid2 {
		t.Errorf("sid 不确定：%q vs %q", sid1, sid2)
	}
	if !exp1.Equal(exp2) {
		t.Errorf("expiresAt 不确定：%v vs %v", exp1, exp2)
	}
	c1, err := relayticket.Verify(testKey, h1)
	if err != nil {
		t.Fatalf("Verify host#1: %v", err)
	}
	c2, err := relayticket.Verify(testKey, h2)
	if err != nil {
		t.Fatalf("Verify host#2: %v", err)
	}
	if c1.FP != c2.FP {
		t.Errorf("fp 不确定：%q vs %q", c1.FP, c2.FP)
	}
	if c1.IssuedAt.Unix() != c2.IssuedAt.Unix() || c1.ExpiresAt.Unix() != c2.ExpiresAt.Unix() {
		t.Errorf("iat/exp 不确定：%d/%d vs %d/%d",
			c1.IssuedAt.Unix(), c1.ExpiresAt.Unix(), c2.IssuedAt.Unix(), c2.ExpiresAt.Unix())
	}
	if c1.ID == c2.ID {
		t.Error("两次铸造 jti 同值：确定性被误实现为同票缓存")
	}
	if h1 == h2 || g1 == g2 {
		t.Error("票字面跨次铸造相同：jti 独立性失效")
	}
}

// TestPairVerifyRoundTrip ③环回：两票 relayticket.Verify 全通过，role/sid/
// MaxAttach=16/V/fp/exp 逐项正确。MaxAttach 必须显式断言——Verify 不查此
// 字段（R4：漏填 0 不报错，要到 m2relay attach 侧才炸 4005）。
func TestPairVerifyRoundTrip(t *testing.T) {
	svc, clock := newTestService()
	sid, hostTok, guestTok, exp, err := svc.Pair(testSessionID)
	if err != nil {
		t.Fatalf("Pair: %v", err)
	}
	for name, tt := range map[string]struct {
		tok  string
		role string
	}{
		"host":  {hostTok, relayticket.RoleHost},
		"guest": {guestTok, relayticket.RoleGuest},
	} {
		c, err := relayticket.Verify(testKey, tt.tok)
		if err != nil {
			t.Fatalf("%s 票 Verify: %v", name, err)
		}
		if c.V != relayticket.Version {
			t.Errorf("%s v = %d, want %d", name, c.V, relayticket.Version)
		}
		if c.SID != sid {
			t.Errorf("%s sid = %q, want %q", name, c.SID, sid)
		}
		if c.Role != tt.role {
			t.Errorf("%s role = %q, want %q", name, c.Role, tt.role)
		}
		if c.MaxAttach != 16 {
			// 显式断言的原因见函数注释：Verify 对 max_attach 形同盲区
			t.Errorf("%s max_attach = %d, want 16", name, c.MaxAttach)
		}
		if c.FP != deriveHex("fp:", testKey, testSessionID) {
			t.Errorf("%s fp = %q, want HMAC 派生值", name, c.FP)
		}
		if c.IssuedAt.Unix() != clock.cur.Unix() {
			t.Errorf("%s iat = %d, want %d", name, c.IssuedAt.Unix(), clock.cur.Unix())
		}
		if c.ExpiresAt.Unix() != exp.Unix() || exp.Unix() != clock.cur.Add(time.Hour).Unix() {
			t.Errorf("%s exp/返回值不一致：claims %d, 返回 %d, want %d",
				name, c.ExpiresAt.Unix(), exp.Unix(), clock.cur.Add(time.Hour).Unix())
		}
	}
}

// TestPairRemint ④重铸：同 sessionID 二次铸造得同 sid（确定性派生），但
// jti 与 exp 各自漂移——无状态重铸契约，供 GET relay-offer 兜底通道。
func TestPairRemint(t *testing.T) {
	svc, clock := newTestService()
	sid1, h1, g1, exp1, err := svc.Pair(testSessionID)
	if err != nil {
		t.Fatalf("Pair#1: %v", err)
	}
	clock.Advance(time.Minute)
	sid2, h2, g2, exp2, err := svc.Pair(testSessionID)
	if err != nil {
		t.Fatalf("Pair#2: %v", err)
	}
	if sid1 != sid2 {
		t.Errorf("重铸 sid 漂移：%q vs %q（确定性派生被破坏）", sid1, sid2)
	}
	if !exp1.Before(exp2) {
		t.Errorf("重铸 exp 未随时钟推进：exp1 %v 不早于 exp2 %v", exp1, exp2)
	}
	hc1, _ := relayticket.Verify(testKey, h1)
	hc2, _ := relayticket.Verify(testKey, h2)
	gc1, _ := relayticket.Verify(testKey, g1)
	gc2, _ := relayticket.Verify(testKey, g2)
	if hc1.ID == hc2.ID || gc1.ID == gc2.ID {
		t.Error("重铸 jti 未漂移：host/guest 至少一对跨次同值")
	}
}

// TestPayloadRoleTrimming ⑤角色裁剪：host 载荷只含 host 票（无 guest 票字
// 面），guest 对称；两载荷同 sid/同 expires_at，JSON 恰八字段、无票对面
// 附带键（host_ticket/guest_ticket 不得外露）。
func TestPayloadRoleTrimming(t *testing.T) {
	svc, _ := newTestService()
	pHost, err := svc.Payload(testSessionID, relayticket.RoleHost)
	if err != nil {
		t.Fatalf("Payload host: %v", err)
	}
	pGuest, err := svc.Payload(testSessionID, relayticket.RoleGuest)
	if err != nil {
		t.Fatalf("Payload guest: %v", err)
	}
	ch, err := relayticket.Verify(testKey, pHost.Ticket)
	if err != nil {
		t.Fatalf("host 载荷票 Verify: %v", err)
	}
	if ch.Role != relayticket.RoleHost {
		t.Errorf("host 载荷票 role = %q, want host（裁剪语义核心）", ch.Role)
	}
	cg, err := relayticket.Verify(testKey, pGuest.Ticket)
	if err != nil {
		t.Fatalf("guest 载荷票 Verify: %v", err)
	}
	if cg.Role != relayticket.RoleGuest {
		t.Errorf("guest 载荷票 role = %q, want guest", cg.Role)
	}
	if pHost.SID != pGuest.SID {
		t.Errorf("两载荷 sid 不一致：%q vs %q", pHost.SID, pGuest.SID)
	}
	if !pHost.ExpiresAt.Equal(pGuest.ExpiresAt) {
		t.Errorf("两载荷 expires_at 不一致：%v vs %v", pHost.ExpiresAt, pGuest.ExpiresAt)
	}
	hostJSON, _ := json.Marshal(pHost)
	if strings.Contains(string(hostJSON), pGuest.Ticket) {
		t.Error("host 载荷 JSON 含 guest 票字面（裁剪失效）")
	}
	// 形态裁剪：恰八字段（C.12 逐字），票对面字段不得出现
	for name, p := range map[string]OfferPayload{"host": pHost, "guest": pGuest} {
		b, _ := json.Marshal(p)
		var m map[string]any
		if err := json.Unmarshal(b, &m); err != nil {
			t.Fatalf("%s 载荷非 JSON: %v", name, err)
		}
		if len(m) != 8 {
			t.Errorf("%s 载荷字段数 = %d, want 8（C.12 八字段逐字）", name, len(m))
		}
		for _, bad := range []string{"host_ticket", "guest_ticket"} {
			if _, ok := m[bad]; ok {
				t.Errorf("%s 载荷泄漏 %s 键（票对面外露）", name, bad)
			}
		}
	}
}

// TestPayloadBadRole ⑥非法角色：role ∉ {host,guest} → ErrBadRole。特别含
// sender/receiver——信令角色须先经 RoleMapping 映射，Payload 不代做（映射
// 单点在 RoleMapping，误传信令角色必须显型报错而非静默吞下）。
func TestPayloadBadRole(t *testing.T) {
	svc, _ := newTestService()
	for _, role := range []string{"admin", "", "sender", "receiver", "Host"} {
		if _, err := svc.Payload(testSessionID, role); !errors.Is(err, ErrBadRole) {
			t.Errorf("Payload(role=%q) err = %v, want ErrBadRole", role, err)
		}
	}
}

// TestNotConfigured ⑦未配置：Key 空 → Configured()=false，Pair/Payload 均
// ErrNotConfigured（调用方映射 503 `ticket key not configured` 并跳过推送）。
func TestNotConfigured(t *testing.T) {
	svc := &Service{TTL: time.Hour, Now: (&fakeClock{cur: testNow}).Now}
	if svc.Configured() {
		t.Error("空 key 的 Configured() = true, want false")
	}
	if _, _, _, _, err := svc.Pair(testSessionID); !errors.Is(err, ErrNotConfigured) {
		t.Errorf("Pair err = %v, want ErrNotConfigured", err)
	}
	if _, err := svc.Payload(testSessionID, relayticket.RoleHost); !errors.Is(err, ErrNotConfigured) {
		t.Errorf("Payload err = %v, want ErrNotConfigured", err)
	}
	// 对照：非空 key 即视为已配置（Configured 是 len 判定，非内容判定）
	if s := (&Service{Key: []byte("x")}); !s.Configured() {
		t.Error("非空 key 的 Configured() = false, want true")
	}
}

// TestAssembleURLs ⑧组装：litmus C5 变换规则逐条——https→wss（http→ws 对
// 称）+ /m2relay/pair；STUNServers = URL.Host+":"+p；非 http(s) 开头视为裸
// host；空 origin → 零值 URLs。
func TestAssembleURLs(t *testing.T) {
	tests := []struct {
		name      string
		origin    string
		stunPorts []string
		want      URLs
	}{
		{
			"https origin 全量",
			"https://203-0-113-10.sslip.io", []string{"3478", "3479"},
			URLs{
				RelayBase:   "wss://203-0-113-10.sslip.io/m2relay/pair",
				STUNServers: []string{"203-0-113-10.sslip.io:3478", "203-0-113-10.sslip.io:3479"},
			},
		},
		{
			"裸 host 视为无 scheme",
			"example.com", []string{"3478", "3479"},
			URLs{
				RelayBase:   "wss://example.com/m2relay/pair",
				STUNServers: []string{"example.com:3478", "example.com:3479"},
			},
		},
		{
			"裸 host 带端口",
			"example.com:8080", []string{"3478"},
			URLs{RelayBase: "wss://example.com:8080/m2relay/pair", STUNServers: []string{"example.com:8080:3478"}},
		},
		{
			"http scheme 映射 ws",
			"http://host:8080", []string{"3478"},
			URLs{RelayBase: "ws://host:8080/m2relay/pair", STUNServers: []string{"host:8080:3478"}},
		},
		{
			"尾斜杠容忍",
			"https://host/", []string{"3478"},
			URLs{RelayBase: "wss://host/m2relay/pair", STUNServers: []string{"host:3478"}},
		},
		{
			"空 origin → 零值 URLs（两数组空）",
			"", []string{"3478"},
			URLs{RelayBase: "", STUNServers: []string{}},
		},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			got := AssembleURLs(tt.origin, tt.stunPorts)
			if !reflect.DeepEqual(got, tt.want) {
				t.Errorf("AssembleURLs(%q) = %+v, want %+v", tt.origin, got, tt.want)
			}
		})
	}
}

// TestGoldenVector ⑨金样序列化逐字段：以金样同参铸造 host 载荷，序列化后与
// wire/vectors/session_offer.json 逐字段比对——ticket 为 <jwt-sample> 字面
// 占位，以实际铸票替换后比对（金样 note 声明的消费方向）。
func TestGoldenVector(t *testing.T) {
	raw, err := os.ReadFile("../../../wire/vectors/session_offer.json")
	if err != nil {
		t.Fatalf("读金样: %v", err)
	}
	var golden map[string]any
	if err := json.Unmarshal(raw, &golden); err != nil {
		t.Fatalf("金样非 JSON: %v", err)
	}
	// 金样专属服务：时钟钉金样历史时刻（expires_at = 2026-09-24T12:00:00Z
	// 由 testNow+TTL 锁定）；本用例只序列化不走 Verify，历史时刻无过期问题
	svc := &Service{
		Key:  testKey,
		TTL:  time.Hour,
		URLs: AssembleURLs(testOrigin, []string{"3478", "3479"}),
		Now:  (&fakeClock{cur: testNow}).Now,
	}
	p, err := svc.Payload(golden["session_id"].(string), relayticket.RoleHost)
	if err != nil {
		t.Fatalf("Payload: %v", err)
	}
	ours, err := json.Marshal(p)
	if err != nil {
		t.Fatalf("载荷序列化: %v", err)
	}
	var got map[string]any
	if err := json.Unmarshal(ours, &got); err != nil {
		t.Fatalf("载荷非 JSON: %v", err)
	}
	// 占位替换后逐字段比对（八字段恰全覆盖，多键少键都算偏离 C.12）
	golden["ticket"] = p.Ticket
	fields := []string{"session_id", "sid", "role", "ticket", "relay_urls", "stun_servers", "expires_at", "rate_hint"}
	if len(got) != len(fields) {
		t.Errorf("载荷键数 = %d, want %d", len(got), len(fields))
	}
	for _, k := range fields {
		gv, ok := got[k]
		if !ok {
			t.Errorf("载荷缺键 %q", k)
			continue
		}
		if !reflect.DeepEqual(gv, golden[k]) {
			t.Errorf("字段 %q = %v, want 金样 %v", k, gv, golden[k])
		}
	}
}

// TestPairLogRedacted 映射日志脱敏（G4/D8）：Pair 后 slog 输出恰一行映射，
// 含 session_id 与 sid 的 %.8s 截断形态；全量 sid 与票前缀 eyJ 不得出现。
func TestPairLogRedacted(t *testing.T) {
	var buf bytes.Buffer
	prev := slog.Default()
	slog.SetDefault(slog.New(slog.NewTextHandler(&buf, &slog.HandlerOptions{Level: slog.LevelInfo})))
	defer slog.SetDefault(prev)

	svc, _ := newTestService()
	sid, _, _, _, err := svc.Pair(testSessionID)
	if err != nil {
		t.Fatalf("Pair: %v", err)
	}
	out := buf.String()
	if !strings.Contains(out, "relay offer minted") {
		t.Errorf("日志缺 msg：\n%s", out)
	}
	if !strings.Contains(out, "session_id="+testSessionID) {
		t.Errorf("日志缺 session_id：\n%s", out)
	}
	if !strings.Contains(out, "sid="+sid[:8]) {
		t.Errorf("日志缺 sid=%.8s 截断形态（应含 sid=%s）：\n%s", sid[:8], sid[:8], out)
	}
	if strings.Contains(out, sid) {
		t.Errorf("日志含全量 sid（脱敏失效）：\n%s", out)
	}
	if strings.Contains(out, "eyJ") {
		t.Errorf("日志含票前缀 eyJ（G4 失守）：\n%s", out)
	}
}

// TestRoleMappingSinglePoint RoleMapping 冻结断言（R2）：sender=host、
// receiver=guest，全仓唯一映射点颠倒即全系统票角色颠倒。
func TestRoleMappingSinglePoint(t *testing.T) {
	want := map[string]string{"sender": "host", "receiver": "guest"}
	if !reflect.DeepEqual(RoleMapping, want) {
		t.Fatalf("RoleMapping = %v, want %v（冻结点：颠倒→attach 4005/4003）", RoleMapping, want)
	}
}
