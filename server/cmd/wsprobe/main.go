// Command wsprobe 是 U-M1-03 门证据实测工具（非生产路径）：走完
// challenge → 本地签名 → ws.Dial → 首帧鉴权全链后旁听入站帧并按需发心跳，
// 为 45 s 离线判定等实录提供 grep 友好的 stdout 纯文本（每事件一行、
// RFC3339Nano UTC 打点）；错误走 stderr 并以非零码退出。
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
	"net/http"
	"os"
	"sync"
	"time"

	"github.com/coder/websocket"

	"github.com/Haijie-Lee/AeroFold/server/internal/auth"
	"github.com/Haijie-Lee/AeroFold/server/internal/ws"
)

// wsWriteTimeout 单帧写出的有界超时（对齐 httpapi.wsOpTimeout 口径）。
const wsWriteTimeout = 5 * time.Second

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
	flag.Parse()

	if *url == "" || *seedB64 == "" || *device == "" {
		fatal("flags -url / -seed / -device 均必填")
	}
	seed, err := base64.StdEncoding.DecodeString(*seedB64)
	if err != nil || len(seed) != ed25519.SeedSize {
		fatal("-seed 需为 base64std 编码的 %d 字节 ed25519 seed: %v", ed25519.SeedSize, err)
	}
	nonce := fetchChallenge(*api, *device)
	priv := ed25519.NewKeyFromSeed(seed)
	// 签名串 = 常量前缀+nonce（auth.CanonicalNoncePrefix 单一出处，与服务端验签同串）
	sig := ed25519.Sign(priv, []byte(auth.CanonicalNoncePrefix+nonce))

	var dialOpts *ws.DialOptions
	if *insecureTLS {
		// 库 DialOptions 无 insecure 字段：经 HTTPClient 透传自签场景的跳过校验配置
		dialOpts = &ws.DialOptions{HTTPClient: &http.Client{
			Transport: &http.Transport{TLSClientConfig: &tls.Config{InsecureSkipVerify: true}},
		}}
	}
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
	out("challenge ok nonce_len=%d", len(cr.Nonce))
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
