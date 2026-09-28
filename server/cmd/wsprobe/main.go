// Command wsprobe 是 U-M1-03 门证据实测工具（非生产路径）：走完
// challenge → 本地签名 → ws.Dial → 首帧鉴权全链后旁听入站帧并按需发心跳，
// 为 45 s 离线判定等实录提供 grep 友好的 stdout 纯文本（每事件一行、
// RFC3339Nano UTC 打点）；错误走 stderr 并以非零码退出。
// U-M1-04 Task 4 ② 扩展：-post-candidates/-post-path/-post-resume 在鉴权首帧
// 完成后经 REST 一次性上报实录数据（Bearer token 经 -token 传入，用法见
// postReports 注释）——仍非生产路径。
// 设备须由外部脚本预先注册——本工具不做注册（brief 步骤①）。
package main

import (
	"bytes"
	"context"
	"crypto/ed25519"
	"crypto/tls"
	"encoding/base64"
	"encoding/json"
	"flag"
	"fmt"
	"io"
	"net/http"
	"os"
	"sync"
	"time"

	"github.com/coder/websocket"

	"github.com/Haijie-Lee/AeroFold/server/internal/auth"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
)

// wsWriteTimeout 单帧写出的有界超时（对齐 ws.OpTimeout 口径）。
const wsWriteTimeout = 5 * time.Second

// dialOptionsFor 构造拨号选项（单设备旁听与 rendezvous 场景共用）：库
// DialOptions 无 insecure 字段，自签场景经 HTTPClient 透传跳过校验配置。
func dialOptionsFor(insecureTLS bool) *ws.DialOptions {
	if !insecureTLS {
		return nil
	}
	return &ws.DialOptions{HTTPClient: &http.Client{
		Transport: &http.Transport{TLSClientConfig: &tls.Config{InsecureSkipVerify: true}},
	}}
}

func main() {
	url := flag.String("url", "", "ws:// 或 wss:// 完整 WS 地址（如 wss://host/api/v1/ws）")
	seedB64 := flag.String("seed", "", "base64std 32 字节 ed25519 seed")
	device := flag.String("device", "", "device_id（须已由外部脚本注册）")
	api := flag.String("api", "http://127.0.0.1:8080", "REST 基址")
	listen := flag.Int("listen", 60, "listen 时长（秒），到时优雅退出")
	noHeartbeat := flag.Bool("no-heartbeat", false, "完全不发心跳帧（45 s 离线判定实录用）")
	sendOnline := flag.Bool("send-online", false, "鉴权成功后立即发一帧 device.online")
	insecureTLS := flag.Bool("insecure-tls", false, "wss 自签证书跳过校验（ECS Caddy localhost）")
	heartbeatSecs := flag.Int("heartbeat-secs", 15, "心跳间隔秒（与服务端 HeartbeatInterval 同值）")
	// —— U-M1-04 Task 4 ② 一次性 REST 上报（实录用）：三 flag 可组合，鉴权首帧
	// 完成后按 candidates→path→resume-state 固定序各调一次 ——
	sessionID := flag.String("session", "", "目标会话 id（-post-* 任一启用时必填）")
	token := flag.String("token", "", "Bearer JWT（REST 上报用；nonce 被 WS 首帧 Consume，须经外部脚本先换 token，见 postReports 注释）")
	postCandidates := flag.String("post-candidates", "", "候选 JSON 批（数组→包成 {\"candidates\":…}；对象→整请求体透传，可携 ipv6_enabled）")
	postPath := flag.String("post-path", "", "path_type 上报（lan|ipv4_punch|tcp_punch|ipv6|relay）")
	measuredMbps := flag.Float64("measured-mbps", -1, "随 -post-path 上报的实测 Mbps（<0 = 不上报）")
	selectedReason := flag.String("selected-reason", "", "随 -post-path 上报的择路原因（空串 = 不上报）")
	postResume := flag.String("post-resume", "", "resume-state 载荷 JSON（file_id/contiguous_offset/bitmap_ranges/verified_ok）")
	// —— U-M2-03 T5 场景化编排（rendezvous.go）；U-P-02 T1 增 diag（diag.go）——
	scenario := flag.String("scenario", "", "空 = 既有单设备旁听模式；rendezvous = 双设备自含会合编排（stdout 六行 NAME=value）；diag = diag 体检闭环仪器（stdout 五行 NAME=value）")
	timeoutSecs := flag.Int("timeout", 30, "rendezvous 编排整体超时（秒）")
	flag.Parse()

	if *scenario != "" {
		if *scenario != scenarioRendezvous && *scenario != scenarioDiag {
			fatal("未知 -scenario %q（支持: rendezvous, diag）", *scenario)
		}
		if *url != "" || *seedB64 != "" || *device != "" {
			prog("-scenario %s 忽略单设备模式 flags（-url/-seed/-device 等）", *scenario)
		}
		if *scenario == scenarioRendezvous {
			runRendezvous(*api, dialOptionsFor(*insecureTLS), time.Duration(*timeoutSecs)*time.Second)
			return
		}
		// diag：exit 语义 = runDiag 返回 error → 1（五行输出已在函数内打满）
		if err := runDiag(*api); err != nil {
			os.Exit(1)
		}
		return
	}

	if *url == "" || *seedB64 == "" || *device == "" {
		fatal("flags -url / -seed / -device 均必填")
	}
	if (*postCandidates != "" || *postPath != "" || *postResume != "") && (*sessionID == "" || *token == "") {
		fatal("-post-candidates/-post-path/-post-resume 任一启用时 -session 与 -token 均必填")
	}
	seed, err := base64.StdEncoding.DecodeString(*seedB64)
	if err != nil || len(seed) != ed25519.SeedSize {
		fatal("-seed 需为 base64std 编码的 %d 字节 ed25519 seed: %v", ed25519.SeedSize, err)
	}
	nonce := fetchChallenge(*api, *device)
	priv := ed25519.NewKeyFromSeed(seed)
	// 签名串 = 常量前缀+nonce（auth.CanonicalNoncePrefix 单一出处，与服务端验签同串）
	sig := ed25519.Sign(priv, []byte(auth.CanonicalNoncePrefix+nonce))

	dialOpts := dialOptionsFor(*insecureTLS)
	ctx, cancel := context.WithTimeout(context.Background(), time.Duration(*listen)*time.Second)
	defer cancel()
	conn, err := ws.Dial(ctx, *url, dialOpts)
	if err != nil {
		fatal("dial %s: %v", *url, err)
	}
	out("dial ok url=%s device=%s", *url, *device)

	first, err := json.Marshal(struct {
		DeviceID  string `json:"device_id"`
		Nonce     string `json:"nonce"`
		Signature string `json:"signature"`
	}{*device, nonce, base64.StdEncoding.EncodeToString(sig)})
	if err != nil {
		fatal("marshal first frame: %v", err)
	}

	var wmu sync.Mutex // 库约束：同一连接同时至多一个写者，首帧/online/心跳共用互斥
	write := func(p []byte) error {
		wmu.Lock()
		defer wmu.Unlock()
		wctx, wcancel := context.WithTimeout(ctx, wsWriteTimeout)
		defer wcancel()
		return conn.WriteText(wctx, p)
	}
	if err := write(first); err != nil {
		fatal("write first frame: %v", err)
	}
	out("first frame sent")

	if *sendOnline {
		if err := write([]byte(`{"type":"device.online"}`)); err != nil {
			fatal("write device.online: %v", err)
		}
		out("device.online sent")
	}
	if !*noHeartbeat {
		// device.online 被服务端等价 Touch（httpapi 读循环刷新 45 s 判定定时器）
		go heartbeat(ctx, write, *heartbeatSecs)
	}

	// 一次性 REST 上报（U-M1-04 Task 4 ②）：鉴权首帧完成后、读循环启动前顺序
	// 执行（brief ② 时序锚点）；任一步失败在 postReports 内 fatal 非零退出
	if *postCandidates != "" || *postPath != "" || *postResume != "" {
		postReports(*api, *sessionID, *token, *postCandidates, *postPath, *measuredMbps, *selectedReason, *postResume)
	}

	// 读循环用独立 context：listen 到期先走优雅关闭（库 close 握手让 Read 以
	// close status 收尾），再取消读——保证 closed 行抓到真实 close code
	readCtx, readCancel := context.WithCancel(context.Background())
	defer readCancel()
	readDone := make(chan struct{})
	go func() {
		defer close(readDone)
		for {
			_, payload, err := conn.ReadMessage(readCtx)
			if err != nil {
				// 库错误原样透传（conn.go）：CloseStatus 提取应用层码（4401/1001），
				// 非 close 错误（含 ctx 取消）为 -1
				out("closed code=%d err=%v", int(websocket.CloseStatus(err)), err)
				return
			}
			out("type=%s payload=%s", frameType(payload), payload)
		}
	}()

	select {
	case <-readDone:
		// 服务端先关（45 s 判定实录的 code=1001 即此路径）：closed 行已打，
		// 立即退出，不等 listen 时长——实录脚本以该行为终态证据
	case <-ctx.Done():
		out("listen %ds elapsed, closing", *listen)
		cctx, ccancel := context.WithTimeout(context.Background(), wsWriteTimeout)
		defer ccancel()
		_ = conn.Close(cctx) // 优雅关闭；库幂等，服务端已关时为 no-op
		<-readDone
	}
}

// candidatesRequestBody 把 -post-candidates 值归一为请求体：JSON 数组 = 候选批，
// 包成 {"candidates":[...]}（§4 端点表形状）；JSON 对象 = 整请求体透传（支持
// ipv6_enabled 等 Q11 可选键——Task 5 实录链的 v6off 批由此上报）。
func candidatesRequestBody(v string) (any, error) {
	var raw any
	if err := json.Unmarshal([]byte(v), &raw); err != nil {
		return nil, err
	}
	if arr, ok := raw.([]any); ok {
		return map[string]any{"candidates": arr}, nil
	}
	return raw, nil
}

// pathRequestBody 组 POST path 请求体：measured_mbps（<0 不上报）与
// selected_reason（空串不上报）缺省时键不出现于 JSON（map 形态天然省略）。
func pathRequestBody(pathType string, mbps float64, reason string) map[string]any {
	body := map[string]any{"path_type": pathType}
	if mbps >= 0 {
		body["measured_mbps"] = mbps
	}
	if reason != "" {
		body["selected_reason"] = reason
	}
	return body
}

// resumePayload -post-resume 载荷（:2136 四键逐字；类型镜像 httpapi.resumeStateEvent）。
type resumePayload struct {
	FileID           string      `json:"file_id"`
	ContiguousOffset int64       `json:"contiguous_offset"`
	BitmapRanges     [][2]uint64 `json:"bitmap_ranges"`
	VerifiedOK       bool        `json:"verified_ok"`
}

// resumeRequestBody 校验并归一 -post-resume 值：须解出 :2136 四键载荷且 file_id
// 非空——服务端纯转发语义不查表（M1），最常见缺键在工具侧先拦（错误前移）。
func resumeRequestBody(v string) (resumePayload, error) {
	var p resumePayload
	if err := json.Unmarshal([]byte(v), &p); err != nil {
		return resumePayload{}, err
	}
	if p.FileID == "" {
		return resumePayload{}, fmt.Errorf("file_id 缺失/为空")
	}
	return p, nil
}

// postReports 鉴权首帧完成后的一次性 REST 上报（U-M1-04 Task 4 ②，实录用——
// 仍非生产路径）：candidates → path → resume-state 固定序（brief 步骤①②③，
// 三 flag 可任意组合），任一步失败 fatal 非零退出（stdout 实录流不被污染）。
// Bearer token 须经 -token 传入：WS 首帧鉴权会 Consume nonce（httpapi ws.go——
// nonce 单次使用），本工具的 challenge+签名串不能复用换 token，故由外部脚本
// 先行「POST /api/v1/devices/auth/challenge → 本地签名 → POST
// /api/v1/devices/auth/token」取 JWT 再传入（最小改动裁定，brief ②）；HTTP
// 调用复用 fetchChallenge 的 10s 超时口径。
func postReports(api, sessID, token, candJSON, pathType string, mbps float64, reason, resumeJSON string) {
	client := &http.Client{Timeout: 10 * time.Second}
	post := func(name, path string, body any) {
		buf, err := json.Marshal(body)
		if err != nil {
			fatal("marshal %s body: %v", name, err)
		}
		req, err := http.NewRequest(http.MethodPost, api+"/api/v1/sessions/"+sessID+path, bytes.NewReader(buf))
		if err != nil {
			fatal("build %s request: %v", name, err)
		}
		req.Header.Set("Content-Type", "application/json")
		req.Header.Set("Authorization", "Bearer "+token)
		resp, err := client.Do(req)
		if err != nil {
			fatal("post %s: %v", name, err)
		}
		defer func() { _ = resp.Body.Close() }()
		raw, err := io.ReadAll(resp.Body)
		if err != nil {
			fatal("post %s: read response: %v", name, err)
		}
		if resp.StatusCode != http.StatusOK {
			fatal("post %s: status=%d body=%s", name, resp.StatusCode, bytes.TrimSpace(raw))
		}
		out("post %s ok resp=%s", name, bytes.TrimSpace(raw))
	}
	if candJSON != "" {
		body, err := candidatesRequestBody(candJSON)
		if err != nil {
			fatal("-post-candidates 需为合法 JSON: %v", err)
		}
		post("candidates", "/candidates", body)
	}
	if pathType != "" {
		post("path", "/path", pathRequestBody(pathType, mbps, reason))
	}
	if resumeJSON != "" {
		body, err := resumeRequestBody(resumeJSON)
		if err != nil {
			fatal("-post-resume 需为 resume-state 载荷 JSON（file_id/contiguous_offset/bitmap_ranges/verified_ok）: %v", err)
		}
		post("resume-state", "/resume-state", body)
	}
}

// heartbeat 周期发 device.online 心跳帧；写失败即连接已死，静默退出由读循环打 closed 行。
func heartbeat(ctx context.Context, write func([]byte) error, secs int) {
	t := time.NewTicker(time.Duration(secs) * time.Second)
	defer t.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case <-t.C:
			if err := write([]byte(`{"type":"device.online"}`)); err != nil {
				return
			}
			out("heartbeat sent")
		}
	}
}

// fetchChallenge POST {api}/api/v1/devices/auth/challenge 并解出 nonce；
// 非 200 / 解码失败即 fatal（工具无重试，实录脚本看 stderr 判失败）。
func fetchChallenge(api, device string) string {
	return fetchChallengeLogged(api, device, out)
}

// fetchChallengeLogged challenge 的日志出口可插拔版（U-M2-03 T5）：rendezvous
// 场景传 prog 走 stderr——stdout 专属六行 NAME=value（eval 消费面零污染）。
func fetchChallengeLogged(api, device string, logf func(string, ...any)) string {
	body, err := json.Marshal(struct {
		DeviceID string `json:"device_id"`
	}{device})
	if err != nil {
		fatal("marshal challenge body: %v", err)
	}
	client := &http.Client{Timeout: 10 * time.Second}
	resp, err := client.Post(api+"/api/v1/devices/auth/challenge", "application/json", bytes.NewReader(body))
	if err != nil {
		fatal("challenge: %v", err)
	}
	defer func() { _ = resp.Body.Close() }()
	var cr struct {
		Nonce string `json:"nonce"`
	}
	if err := json.NewDecoder(resp.Body).Decode(&cr); err != nil || resp.StatusCode != http.StatusOK || cr.Nonce == "" {
		fatal("challenge: status=%d decode err=%v", resp.StatusCode, err)
	}
	logf("challenge ok nonce_len=%d", len(cr.Nonce))
	return cr.Nonce
}

// frameType 从入站 payload 解顶层 type 字段（出站信封 {type,seq,ts,payload}）；
// 解析失败返回 "?"，payload 原文仍完整打印供实录比对。
func frameType(payload []byte) string {
	var m struct {
		Type string `json:"type"`
	}
	if json.Unmarshal(payload, &m) == nil && m.Type != "" {
		return m.Type
	}
	return "?"
}

// out 每事件一行到 stdout：[RFC3339Nano UTC] 前缀，实录脚本按行 grep。
func out(format string, args ...any) {
	fmt.Printf("[%s] %s\n", time.Now().UTC().Format(time.RFC3339Nano), fmt.Sprintf(format, args...))
}

// fatal 错误走 stderr 并非零退出（stdout 保持纯文本实录流不被污染）。
func fatal(format string, args ...any) {
	fmt.Fprintf(os.Stderr, "wsprobe: "+format+"\n", args...)
	os.Exit(1)
}
