// m2probe — U-M2-01 数据面探针客户端（plan §3.2，docs/plans/2026-09-23-u-m2-01-ws-relay-smoke-plan.md）。
//
// 四模式：dl=收（测 ECS 出站，→/source）；ul=发（测入站，→/sink）；echo=往返健全性（→/echo）；
// idle=零数据挂机保活验证（→/echo，忽略 -max-mib）。
//
// 核心语义（§3.2 逐条）：
//   - 逐窗独立建连（Q3）；窗行恰在窗末输出；窗行数 = 实际执行的窗数
//   - 预算耗尽 → 当前窗立即关连（capped=true，phase="complete"——预算主动关连属正常
//     关闭，B3-4），剩余窗全部跳过不建连，summary 记 skipped:<n>
//   - mbps = bytes×8÷window_sec÷1e6（10^6 bit/s），保留 2 位小数四舍五入；
//     window_sec 恒为名义窗长（capped 窗是协议一致量，勿「修正」）
//   - echo 口径（R1-F13）：bytes 只计客户端发送侧；回发仅作循环一致性存在
//   - 保活并发契约（R2-2）：Ping(ctx) 同步阻塞等 pong，pong 仅在读循环内被库消费——
//     禁止读泵内联调用；结构 = 读泵 + 独立保活 goroutine（15s 一枚 ping 计 RTT）+ 数据泵；
//     死判据 = ping 10s 无 pong（≤30s 口径）→ phase="midstream_cut"
//   - 关连顺序（J1 服务端 reason="peer_close" 保真的关键，自环 + 审查 P0 实证）：
//     置 closing 停发新帧（数据泵帧间检查）→ 等在飞帧落地（写互斥释放）→ ws.Close
//     完成优雅 close 帧交换（服务端读到 close 帧记 peer_close）→ 最后 cancel 读泵/保活。
//     两条铁律：cancel 挂起的 Reader ctx = 库硬拆 TCP（服务端只见 EOF/RST）；cancel
//     在飞写的 ctx 同样 = 库硬拆 TCP（AfterFunc c.close()）——故写 ctx 只挂 connCtx，
//     停发靠 closing 标志而非 ctx 取消
//   - 压缩：coder/websocket v1.8.15 零值 CompressionMode=CompressionDisabled（实测库源
//     compress.go/dial.go/accept.go）——两端均不协商 permessage-deflate，吞吐数=线上字节
package main

import (
	"context"
	"encoding/json"
	"flag"
	"fmt"
	"io"
	"math"
	"net"
	"net/http"
	"net/url"
	"os"
	"os/signal"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/coder/websocket"
)

const (
	frameSize = 262144 // 256 KiB，与服务端一致；plan 预算值均为其整数倍
	pingEvery = 15 * time.Second
	pingWait  = 10 * time.Second
	dialWait  = 10 * time.Second
	writeWait = 10 * time.Second
	recvDead  = 25 * time.Second // 距最近收帧 ≥25s 才可判死（hairpin 实测：饱和链路 pong 排队可达 4-10s+，ping RTT 不是死判据——契约口径「任何帧 ≥30s」的实现代理）
)

const usage = `m2probe -url <ws-base> -mode dl|ul|echo|idle -windows <s,s,...> -max-mib <n> -label <l> [-resolve <ip>] -token <K>
  路径自动拼接：dl→/source，ul→/sink，echo/idle→/echo；idle 忽略 -max-mib
  窗行 JSON + 恰 1 行 summary；exit 0=全 complete，1=任一 upgrade_fail/midstream_cut，2=用法错`

type config struct {
	mode       string
	label      string
	budget     int64 // 字节；0 = 不设限（仅 idle）
	fullURL    string
	httpClient *http.Client
}

type winRow struct {
	Label     string   `json:"label"`
	Mode      string   `json:"mode"`
	WindowSec int      `json:"window_sec"`
	Bytes     int64    `json:"bytes"`
	Mbps      float64  `json:"mbps"`
	Capped    bool     `json:"capped"`
	Phase     string   `json:"phase"`
	RTTms     *float64 `json:"rtt_ms"`
	ElapsedMs int64    `json:"elapsed_ms"`
}

type sumWin struct {
	WindowSec int     `json:"window_sec"`
	Mbps      float64 `json:"mbps"`
	Phase     string  `json:"phase"`
}

type summaryRow struct {
	Role       string   `json:"role"`
	Label      string   `json:"label"`
	Mode       string   `json:"mode"`
	Windows    []sumWin `json:"windows"`
	Skipped    int      `json:"skipped"`
	PhaseFinal string   `json:"phase_final"`
}

var phaseRank = map[string]int{"complete": 0, "upgrade_fail": 1, "midstream_cut": 2}

func main() {
	flag.Usage = func() { fmt.Fprintln(os.Stderr, usage) }
	baseURL := flag.String("url", "", "WS 基址（如 wss://host/m2relay）")
	mode := flag.String("mode", "", "dl|ul|echo|idle")
	windowsStr := flag.String("windows", "", "逗号分隔窗秒，逐窗独立建连")
	maxMib := flag.Int("max-mib", 0, "字节预算 MiB（idle 忽略；其余模式必填 >0）")
	label := flag.String("label", "", "标签，逐行透传")
	resolve := flag.String("resolve", "", "可选：钉 IP 直拨（TLS SNI 仍用 url 域名）")
	token := flag.String("token", "", "M2RELAY_TOKEN 值")
	flag.Parse()

	if *baseURL == "" {
		fatalUsage("-url 必填")
	}
	switch *mode {
	case "dl", "ul", "echo", "idle":
	default:
		fatalUsage("-mode 必须为 dl|ul|echo|idle，得 %q", *mode)
	}
	if *windowsStr == "" {
		fatalUsage("-windows 必填（无缺省）")
	}
	var windows []int
	for _, p := range strings.Split(*windowsStr, ",") {
		p = strings.TrimSpace(p)
		n, err := strconv.Atoi(p)
		if err != nil || n <= 0 {
			fatalUsage("-windows 段 %q 非正整数", p)
		}
		windows = append(windows, n)
	}
	if *mode != "idle" && *maxMib <= 0 {
		fatalUsage("-mode %s 要求 -max-mib > 0（idle 才允许缺省）", *mode)
	}
	if *token == "" {
		fatalUsage("-token 必填")
	}

	u, err := url.Parse(*baseURL)
	if err != nil || u.Host == "" || (u.Scheme != "ws" && u.Scheme != "wss") {
		fatalUsage("-url 非法 ws/wss 基址: %q", *baseURL)
	}
	suffix := map[string]string{"dl": "source", "ul": "sink", "echo": "echo", "idle": "echo"}[*mode]
	u.Path = strings.TrimRight(u.Path, "/") + "/" + suffix
	q := u.Query()
	q.Set("token", *token)
	u.RawQuery = q.Encode()

	budget := int64(0)
	if *mode != "idle" {
		budget = int64(*maxMib) << 20
	}
	cfg := &config{
		mode:       *mode,
		label:      *label,
		budget:     budget,
		fullURL:    u.String(),
		httpClient: buildHTTPClient(u, *resolve),
	}

	rootCtx, stop := signal.NotifyContext(context.Background(), os.Interrupt)
	defer stop()

	var rows []winRow
	skipped := 0
	cappedOnce := false
	for _, sec := range windows {
		if cappedOnce { // 预算尽：剩余窗全部跳过不建连（R2-3）
			skipped++
			continue
		}
		row := runWindow(rootCtx, cfg, sec)
		b, _ := json.Marshal(row)
		fmt.Println(string(b))
		rows = append(rows, row)
		if row.Capped {
			cappedOnce = true
		}
	}

	sw := make([]sumWin, 0, len(rows))
	worst := "complete"
	for _, r := range rows {
		sw = append(sw, sumWin{WindowSec: r.WindowSec, Mbps: r.Mbps, Phase: r.Phase})
		if phaseRank[r.Phase] > phaseRank[worst] {
			worst = r.Phase
		}
	}
	sb, _ := json.Marshal(summaryRow{Role: "summary", Label: cfg.label, Mode: cfg.mode, Windows: sw, Skipped: skipped, PhaseFinal: worst})
	fmt.Println(string(sb))

	code := 0
	for _, r := range rows {
		if r.Phase != "complete" {
			code = 1
		}
	}
	os.Exit(code)
}

func fatalUsage(format string, a ...any) {
	fmt.Fprintf(os.Stderr, "m2probe: "+format+"\n", a...)
	flag.Usage()
	os.Exit(2)
}

func buildHTTPClient(u *url.URL, resolve string) *http.Client {
	d := &net.Dialer{Timeout: dialWait}
	dc := d.DialContext
	if resolve != "" {
		host := u.Hostname()
		dc = func(ctx context.Context, network, addr string) (net.Conn, error) {
			if h, p, err := net.SplitHostPort(addr); err == nil && h == host {
				addr = net.JoinHostPort(resolve, p)
			}
			return d.DialContext(ctx, network, addr)
		}
	}
	return &http.Client{Transport: &http.Transport{DialContext: dc}}
}

// runWindow 执行单窗：升级 → 读泵/保活/数据泵并发 → 优雅关连交换 → 窗行。
// 所有库调用的 ctx 都挂 connCtx（不挂窗定时器）——窗末由 main 的 timer 触发关连
// 流程；Reader/ping 若挂 wctx 式定时 ctx，窗末 cancel 会被库当致命错硬拆 TCP。
func runWindow(rootCtx context.Context, cfg *config, sec int) winRow {
	row := winRow{Label: cfg.label, Mode: cfg.mode, WindowSec: sec, Phase: "midstream_cut"}
	start := time.Now()

	connCtx, connCancel := context.WithCancel(rootCtx)
	defer connCancel()

	dialCtx, dialCancel := context.WithTimeout(connCtx, dialWait)
	ws, _, err := websocket.Dial(dialCtx, cfg.fullURL, &websocket.DialOptions{HTTPClient: cfg.httpClient})
	dialCancel()
	if err != nil {
		row.Phase = "upgrade_fail"
		row.ElapsedMs = time.Since(start).Milliseconds()
		return row
	}
	// 库默认读上限 32768 B 会把 echo/dl 的 262144 B 帧打死（read.go defaultReadLimit 实证）
	ws.SetReadLimit(frameSize)

	winStart := time.Now()

	var (
		mu      sync.Mutex
		bytesCt int64
		rttMin  = math.MaxFloat64
		haveRTT bool
	)
	var dead atomic.Bool    // 窗内真实死亡（保活超时/读错误/协议错），非关连路径
	var capped atomic.Bool  // 预算耗尽主动关连
	var closing atomic.Bool // main 已进入关连交换期：泵的错误一律静默退出

	// 契约死判据（§3.1/§3.2）：距最近一次收到任何帧（数据/pong）≥ recvDead。
	// 保活 ping 失败≠死亡——饱和链路上 pong 排在数据队列后面（hairpin-dl1 实证：
	// 60s 窗 25s 处误杀）；仅当连数据也断流 recvDead 才判死
	var lastRecvNano atomic.Int64

	// cap 信号：connCtx 必须在 close 交换完成前保持存活——v1.8.15 中任何挂库方法的
	// ctx 取消 = 库硬拆整条 TCP（自环例 1/2 实证：先 cancel 后 Close → 服务端只见 RST）
	capCh := make(chan struct{})
	var capOnce sync.Once
	capNow := func() {
		capOnce.Do(func() {
			capped.Store(true)
			close(capCh)
		})
	}

	addBytes := func(n int64) int64 {
		mu.Lock()
		bytesCt += n
		v := bytesCt
		mu.Unlock()
		return v
	}
	getBytes := func() int64 {
		mu.Lock()
		defer mu.Unlock()
		return bytesCt
	}
	recordRTT := func(d time.Duration) {
		ms := float64(d) / float64(time.Millisecond)
		mu.Lock()
		if !haveRTT || ms < rttMin {
			rttMin = ms
			haveRTT = true
		}
		mu.Unlock()
	}
	die := func() {
		dead.Store(true)
		connCancel()
	}
	touchRecv := func() { lastRecvNano.Store(time.Now().UnixNano()) }
	silent := func() bool { // 关连期/收口路径上的错误不算死亡
		return closing.Load() || connCtx.Err() != nil || capped.Load()
	}

	var wgRead, wgData sync.WaitGroup

	touchRecv() // 死判据基线：建连即视为收到帧（零值=1970 会使首败即死）

	// 保活 goroutine：15s 一枚 ping（10s 超时）计 RTT；失败仅在连收帧也断流
	// recvDead 时才判死（§3.2 R2-2 + hairpin 实测修正）
	wgRead.Add(1)
	go func() {
		defer wgRead.Done()
		t := time.NewTicker(pingEvery)
		defer t.Stop()
		for {
			select {
			case <-connCtx.Done():
				return
			case <-t.C:
				pctx, pcancel := context.WithTimeout(connCtx, pingWait)
				t0 := time.Now()
				perr := ws.Ping(pctx)
				pcancel()
				if perr != nil {
					if !silent() && time.Since(time.Unix(0, lastRecvNano.Load())) >= recvDead {
						die()
					}
					continue // pong 排队≠死亡：数据断流超限由上面判死，否则下个 tick 重试
				}
				touchRecv()
				recordRTT(time.Since(t0))
			}
		}
	}()

	// 读泵：控制帧由库在 Read 中处理（回 pong、应答对端 ping）；dl 计数触发预算关连
	wgRead.Add(1)
	go func() {
		defer wgRead.Done()
		for {
			_, rd, err := ws.Reader(connCtx)
			if err != nil {
				// 服务端 close 帧回程（关连交换完成）= 正常终态，非死亡
				if st := websocket.CloseStatus(err); st != websocket.StatusNormalClosure &&
					st != websocket.StatusGoingAway && !silent() {
					die()
				}
				return
			}
			if cfg.mode == "dl" {
				if _, cerr := io.Copy(countWriter{add: addBytes}, rd); cerr != nil {
					if !silent() {
						die()
					}
					return
				}
				touchRecv()
				if cfg.budget > 0 && getBytes() >= cfg.budget {
					capNow()
					return
				}
			} else {
				if _, cerr := io.Copy(io.Discard, rd); cerr != nil {
					if !silent() {
						die()
					}
					return
				}
				touchRecv()
			}
		}
	}()

	// 数据泵（ul/echo）：整帧写至预算尽立即关连；idle 无数据泵。
	// 写 ctx 挂 connCtx（不可挂会被收口取消的泵级 ctx——取消在飞写 ctx = 库硬拆 TCP，
	// 优雅交换无从发生，审查 P0 实证）；停发靠帧间 closing 检查，在飞帧自然落地。
	if cfg.mode == "ul" || cfg.mode == "echo" {
		wgData.Add(1)
		go func() {
			defer wgData.Done()
			frame := make([]byte, frameSize)
			for {
				if connCtx.Err() != nil || closing.Load() {
					return
				}
				chunk := frame
				if cfg.budget > 0 {
					remain := cfg.budget - getBytes()
					if remain <= 0 {
						capNow()
						return
					}
					if remain < frameSize {
						chunk = frame[:remain] // 防御分支：plan 预算均整帧倍数，正常不触发
					}
				}
				wctx, wcancel := context.WithTimeout(connCtx, writeWait)
				werr := writeFrame(ws, wctx, chunk)
				wcancel()
				if werr != nil {
					// 收口引起的写错误静默；真实卡死（writeWait 超时/对端消失）判死
					if connCtx.Err() != nil || capped.Load() {
						return
					}
					die()
					return
				}
				if cfg.budget > 0 && addBytes(int64(len(chunk))) >= cfg.budget {
					capNow()
					return
				}
			}
		}()
	}

	// 窗末 / 预算 / 死亡 / 中断，任一即收口
	timer := time.NewTimer(time.Duration(sec) * time.Second)
	defer timer.Stop()
	select {
	case <-timer.C:
	case <-capCh:
	case <-connCtx.Done():
	}

	// 收口顺序（见文件头注）：置 closing 停发新帧 → 等在飞帧落地（写互斥释放，Close
	// 才进得去）→ 优雅 close 交换 → 拆读泵/保活。绝不取消在飞写的 ctx（硬拆 TCP）
	closing.Store(true)
	dch := make(chan struct{})
	go func() {
		wgData.Wait()
		close(dch)
	}()
	select {
	case <-dch:
	case <-time.After(writeWait): // 在飞写 ctx 自带 writeWait 上限，必退；兜底防挂
	}
	// v1.8.15 Close(code, reason) 自带 5s 写超时 + 5s 等对端回程（close.go:88），无 ctx 形参
	_ = ws.Close(websocket.StatusNormalClosure, "m2probe window end")
	connCancel()

	rch := make(chan struct{})
	go func() {
		wgRead.Wait()
		close(rch)
	}()
	select {
	case <-rch:
	case <-time.After(3 * time.Second): // Close+cancel 已解塞读/保活，不应触达
	}

	row.ElapsedMs = time.Since(winStart).Milliseconds()
	row.Bytes = getBytes()
	if capped.Load() {
		row.Capped = true
		row.Phase = "complete" // 预算主动关连属正常关闭（B3-4）
	} else if !dead.Load() && rootCtx.Err() == nil {
		row.Phase = "complete"
	}
	if row.Bytes > 0 {
		row.Mbps = math.Round(float64(row.Bytes)*8/float64(sec)/1e6*100) / 100
	}
	if haveRTT {
		mu.Lock()
		v := rttMin
		mu.Unlock()
		row.RTTms = &v
	}
	return row
}

type countWriter struct{ add func(int64) int64 }

func (w countWriter) Write(p []byte) (int, error) {
	w.add(int64(len(p)))
	return len(p), nil
}

func writeFrame(ws *websocket.Conn, ctx context.Context, b []byte) error {
	w, err := ws.Writer(ctx, websocket.MessageBinary)
	if err != nil {
		return err
	}
	if _, err := w.Write(b); err != nil {
		return err
	}
	return w.Close()
}
