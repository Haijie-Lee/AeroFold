// m2relay — E4 gate 最小 WS 中继（U-M2-01；U-M2-02 将在此演化生产中继）。
//
// 契约（plan §3.1，docs/plans/2026-09-23-u-m2-01-ws-relay-smoke-plan.md）：
//   - GET /m2relay/healthz → 200 {"status":"ok","version":"e4","uptime_s":<int>}（不产生 conn 日志）
//   - WS  /m2relay/source?token=  升级后满速推送 262144 B 二进制帧直至对端关闭
//   - WS  /m2relay/sink?token=    持续接收、计数、丢弃
//   - WS  /m2relay/echo?token=    对每帧原样回发
//   - token：恒时比较 query "token" vs M2RELAY_TOKEN；不匹配 401（升级前）
//   - 保活：每连接每 15s 一枚 ping（FR-8.17 探测周期），ping 10s 超时 → 关闭（≤30s 判死口径）
//   - 每连接两行日志（opened/closed），reason ∈ peer_close/keepalive_timeout/error:<细节>
//   - remote 取 X-Forwarded-For 首值（Caddy 追加），回落 TCP peer
//
// 并发契约：每连接独立读泵 + 写泵；ping 由独立保活 goroutine 发（coder/websocket
// 的 Ping(ctx) 同步等 pong，pong 仅在读循环消费——禁止在读泵内联调用）。
package main

import (
	"bytes"
	"context"
	"crypto/subtle"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/coder/websocket"
)

const (
	frameSize = 262144 // 256 KiB
	version   = "e4"
	pingEvery = 15 * time.Second
	pingWait  = 10 * time.Second
	recvDead  = 30 * time.Second // 距最近入站活动（数据帧/pong 成功）≥30s 才可判死（契约口径；a-corp-dl2 实证：饱和下行时本端 ping 排在自己数据写队列后面出不去，ping 超时≠对端死）
)

type connStats struct {
	bytesIn  int64
	bytesOut int64
}

func main() {
	token := os.Getenv("M2RELAY_TOKEN")
	if token == "" {
		fmt.Fprintln(os.Stderr, "[m2relay] M2RELAY_TOKEN empty, exit 2")
		os.Exit(2)
	}
	addr := os.Getenv("M2RELAY_ADDR")
	if addr == "" {
		addr = ":8084"
	}
	up := time.Now()

	mux := http.NewServeMux()
	mux.HandleFunc("/m2relay/healthz", func(w http.ResponseWriter, r *http.Request) {
		fmt.Fprintf(w, `{"status":"ok","version":"%s","uptime_s":%d}`, version, int(time.Since(up).Seconds()))
	})
	auth := func(w http.ResponseWriter, r *http.Request) bool {
		got := r.URL.Query().Get("token")
		if subtle.ConstantTimeCompare([]byte(got), []byte(token)) != 1 {
			http.Error(w, "unauthorized", http.StatusUnauthorized)
			return false
		}
		return true
	}
	mux.HandleFunc("/m2relay/source", func(w http.ResponseWriter, r *http.Request) {
		if !auth(w, r) {
			return
		}
		serveConn(w, r, modeSource)
	})
	mux.HandleFunc("/m2relay/sink", func(w http.ResponseWriter, r *http.Request) {
		if !auth(w, r) {
			return
		}
		serveConn(w, r, modeSink)
	})
	mux.HandleFunc("/m2relay/echo", func(w http.ResponseWriter, r *http.Request) {
		if !auth(w, r) {
			return
		}
		serveConn(w, r, modeEcho)
	})

	srv := &http.Server{Addr: addr, Handler: mux}
	fmt.Printf("[m2relay] listening %s version=%s\n", addr, version)
	if err := srv.ListenAndServe(); err != nil {
		fmt.Fprintf(os.Stderr, "[m2relay] listen: %v\n", err)
		os.Exit(1)
	}
}

type connMode int

const (
	modeSource connMode = iota
	modeSink
	modeEcho
)

func (m connMode) path() string {
	switch m {
	case modeSource:
		return "/m2relay/source"
	case modeSink:
		return "/m2relay/sink"
	default:
		return "/m2relay/echo"
	}
}

func remoteOf(r *http.Request) string {
	if xff := r.Header.Get("X-Forwarded-For"); xff != "" {
		if i := strings.IndexByte(xff, ','); i >= 0 {
			return strings.TrimSpace(xff[:i])
		}
		return strings.TrimSpace(xff)
	}
	return r.RemoteAddr
}

// serveConn 承载一条 WS 连接的完整生命周期（保活/读泵/写泵/日志）。
func serveConn(w http.ResponseWriter, r *http.Request, mode connMode) {
	start := time.Now()
	ctx, cancel := context.WithCancel(r.Context())
	defer cancel()

	ws, err := websocket.Accept(w, r, nil)
	if err != nil {
		fmt.Fprintf(os.Stderr, "[m2relay] accept %s: %v\n", mode.path(), err)
		return
	}
	// 库默认读上限 32768 B 会把 262144 B 帧打死在半途（T3 自环例 1 实证：read limited at 32769 bytes）
	ws.SetReadLimit(frameSize)
	remote := remoteOf(r)
	st := &connStats{}
	fmt.Printf("[m2relay] conn path=%s remote=%s opened\n", mode.path(), remote)

	var lastInNano atomic.Int64 // 契约死判据：最近一次入站活动（数据帧/pong 成功）
	touchIn := func() { lastInNano.Store(time.Now().UnixNano()) }
	touchIn()

	var (
		mu     sync.Mutex // 保护 reason
		reason = "peer_close"
	)
	var peerClosed atomic.Bool // 对端正常关闭：此后本端任何失败不得改写 reason（J1 判据保真）
	// 对端关闭语义（错误不得毒化 reason）：读泵已置位 peerClosed、本端 ctx 已取消，或
	// 错误链含 net.ErrClosed——close 交换回程中库先终止在飞写/ping、读泵尚未置位的竞态窗
	// （T3 dl 自环实证，哨兵=库内部关连接），均属对端关闭而非故障
	harmless := func(err error) bool {
		return peerClosed.Load() || ctx.Err() != nil || errors.Is(err, net.ErrClosed)
	}
	fail := func(fmtStr string, a ...any) {
		mu.Lock()
		reason = "error:" + fmt.Sprintf(fmtStr, a...)
		mu.Unlock()
		cancel()
	}

	// 保活 goroutine：每 15s 一枚 ping（10s 超时）——独立于读泵/写泵（plan §3.1 并发契约）。
	// ping 失败≠判死：饱和下行时本端 ping 排在自己数据帧写队列后面，超时只说明出口拥塞；
	// 仅入站活动（数据帧/pong）断流 ≥recvDead 才判 keepalive_timeout（a-corp-dl2 实证修正）
	go func() {
		t := time.NewTicker(pingEvery)
		defer t.Stop()
		for {
			select {
			case <-ctx.Done():
				return
			case <-t.C:
				pctx, pcancel := context.WithTimeout(ctx, pingWait)
				err := ws.Ping(pctx)
				pcancel()
				if err != nil {
					if peerClosed.Load() || ctx.Err() != nil {
						return // 对端已正常关连，不覆盖 reason
					}
					// source 模式不判 keepalive 死：客户端设计上不发数据，饱和自推下本端
					// ping 排在自己数据写队列后面根本出不去（a-corp-dl2 两连杀实证）——
					// 写成功即存活证明，异常对端由写超时（error:sourcewrite）抓住
					if mode != modeSource && time.Since(time.Unix(0, lastInNano.Load())) >= recvDead {
						mu.Lock()
						reason = "keepalive_timeout"
						mu.Unlock()
						cancel()
						return
					}
					continue // 拥塞排队：下个 tick 重试
				}
				touchIn()
			}
		}
	}()

	frame := make([]byte, frameSize)
	var wg sync.WaitGroup

	// 读泵：控制帧由库在 Read 中处理（自动回 pong）；数据帧按模式处置
	wg.Add(1)
	go func() {
		defer wg.Done()
		for {
			typ, rd, err := ws.Reader(ctx)
			if err != nil {
				if ctx.Err() != nil {
					return // 本端主动关闭（窗口逻辑/保活），reason 已定
				}
				if websocket.CloseStatus(err) == websocket.StatusNormalClosure ||
					websocket.CloseStatus(err) == websocket.StatusGoingAway {
					peerClosed.Store(true)
					cancel()
					return // reason 保持 peer_close
				}
				fail("read:%v", err)
				return
			}
			// coder/websocket 的 Reader 流式给出帧体（无前置帧长）：echo 用 buffer 聚齐后回发
			var buf bytes.Buffer
			n, err := io.Copy(&buf, rd)
			if err != nil {
				fail("readbody:%v", err)
				return
			}
			if typ == websocket.MessageBinary {
				mu.Lock()
				st.bytesIn += n
				mu.Unlock()
				touchIn()
				if mode == modeEcho {
					// 回发在读泵内执行：coder/websocket 内部写锁串行化，与保活 ping 并发安全
					select {
					case <-ctx.Done():
						return
					default:
					}
					wctx, wcancel := context.WithTimeout(ctx, 10*time.Second)
					werr := writeFrame(ws, wctx, buf.Bytes())
					wcancel()
					if werr != nil {
						if harmless(werr) {
							return
						}
						fail("echowrite:%v", werr)
						return
					}
					mu.Lock()
					st.bytesOut += n
					mu.Unlock()
				}
			}
		}
	}()

	// 写泵：source 满速推帧；sink 无数据出口（仅保活帧）
	if mode == modeSource {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for {
				select {
				case <-ctx.Done():
					return
				default:
				}
				wctx, wcancel := context.WithTimeout(ctx, 30*time.Second)
				err := writeFrame(ws, wctx, frame)
				wcancel()
				if err != nil {
					if harmless(err) {
						return
					}
					fail("sourcewrite:%v", err)
					return
				}
				mu.Lock()
				st.bytesOut += frameSize
				mu.Unlock()
			}
		}()
	}

	wg.Wait()
	mu.Lock()
	rs := reason
	mu.Unlock()
	fmt.Printf("[m2relay] conn path=%s remote=%s closed bytes_in=%d bytes_out=%d dur_s=%.2f reason=\"%s\"\n",
		mode.path(), remote, st.bytesIn, st.bytesOut, time.Since(start).Seconds(), rs)
	_ = ws.Close(websocket.StatusInternalError, "server closing")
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
