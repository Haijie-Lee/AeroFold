// udppunch：UDP P2P 打洞 spike 客户端（init/resp 双角色，M2 前置验证，非生产代码）。
//
// 关键约束：与服务端的注册/探测和与对端的打洞必须共用同一个本地 UDP socket——
// 换端口 = 换 NAT 映射，对端按注册映射发的包就进不来，打洞必败。
//
// 结束时末行输出单行 JSON（唯一机器可读出口），此前过程事件均为 [evt] 前缀行。
// exit 0 = direct_udp true；1 = 失败；2 = 用法/参数错。
package main

import (
	"encoding/json"
	"flag"
	"fmt"
	"math"
	"net"
	"os"
	"strings"
	"sync"
	"time"
)

type result struct {
	Role         string   `json:"role"`
	ID           string   `json:"id"`
	Observed     string   `json:"observed"`
	PeerAddr     string   `json:"peer_addr"`
	PunchSent    int      `json:"punch_sent"`
	PunchRecv    int      `json:"punch_recv"`
	PunchAckRecv int      `json:"punchack_recv"`
	EchoRTTMs    *float64 `json:"echo_rtt_ms"` // 无样本时 null；取 min 作路径 RTT 基线
	DirectUDP    bool     `json:"direct_udp"`
	ElapsedMs    int64    `json:"elapsed_ms"`
	Error        *string  `json:"error"`
}

type state struct {
	mu           sync.Mutex
	role         string
	done         chan struct{}
	observed     string
	peer         *net.UDPAddr
	firstPunchAt time.Time // resp 首包延迟 200ms，落实「init(a) 先发」
	punchSeq     int
	probeSeq     int
	probeSentAt  time.Time
	punchSent    int
	punchRecv    int
	punchackRecv int
	echoRTT      []float64
	confirmed    bool
}

// 双向确认 = 我发的到了（收到对端 ACK）+ 对方发的也到了（收过直达 PUNCH）→ 提前收工
func (st *state) maybeConfirm() {
	st.mu.Lock()
	defer st.mu.Unlock()
	if !st.confirmed && st.punchRecv > 0 && st.punchackRecv > 0 {
		st.confirmed = true
		close(st.done)
		fmt.Println("[evt] confirmed: bidirectional direct UDP")
	}
}

func evt(format string, a ...any) { fmt.Printf("[evt] "+format+"\n", a...) }

func strp(s string) *string { return &s }

func sendLine(conn *net.UDPConn, to *net.UDPAddr, line string) {
	if _, err := conn.WriteToUDP([]byte(line), to); err != nil {
		fmt.Fprintf(os.Stderr, "[cli] send %q -> %s: %v\n", line, to, err)
	}
}

// waitRead 读包直到 cond 为真或超时；每个包都先过 dispatch
// （打洞期间对端包可能早于本端状态切换到达，统一入口保证不丢事件）
func waitRead(conn *net.UDPConn, st *state, d time.Duration, cond func() bool) bool {
	deadline := time.Now().Add(d)
	buf := make([]byte, 2048)
	for {
		remain := time.Until(deadline)
		if remain <= 0 {
			return false
		}
		conn.SetReadDeadline(time.Now().Add(remain))
		n, from, err := conn.ReadFromUDP(buf)
		if err != nil {
			if ne, ok := err.(net.Error); ok && ne.Timeout() {
				return false
			}
			continue
		}
		dispatch(conn, st, string(buf[:n]), from)
		if cond() {
			return true
		}
	}
}

func dispatch(conn *net.UDPConn, st *state, line string, from *net.UDPAddr) {
	f := strings.Fields(strings.TrimSpace(line))
	if len(f) == 0 {
		return
	}
	switch f[0] {
	case "ACK": // ACK OBSERVED <ip:port>
		if len(f) >= 3 {
			st.mu.Lock()
			st.observed = f[2]
			st.mu.Unlock()
			evt("ack observed=%s", f[2])
		}
	case "PEER": // PEER <ip:port>
		if len(f) < 2 {
			return
		}
		pa, err := net.ResolveUDPAddr("udp", f[1])
		if err != nil {
			evt("bad PEER addr %q: %v", f[1], err)
			return
		}
		st.mu.Lock()
		// 周期 REG 会触发服务端重发 PEER：同址幂等忽略，不重置首发时序
		if st.peer != nil && st.peer.String() == pa.String() {
			st.mu.Unlock()
			return
		}
		delay := time.Duration(0)
		if st.role == "resp" {
			delay = 200 * time.Millisecond
		}
		st.peer = pa
		st.firstPunchAt = time.Now().Add(delay)
		st.mu.Unlock()
		evt("peer=%s, start punching (resp_first_delay=%s)", pa, delay)
	case "ECHO": // 服务端对 PUNCH 探测的回显 → RTT 样本
		if len(f) >= 2 {
			st.mu.Lock()
			if !st.probeSentAt.IsZero() {
				rtt := float64(time.Since(st.probeSentAt).Microseconds()) / 1000.0
				st.echoRTT = append(st.echoRTT, rtt)
				evt("echo seq=%s rtt=%.2fms", f[1], rtt)
			}
			st.mu.Unlock()
		}
	case "PUNCH": // 对端直达包 = 打洞成功的直接证据；ACK 回给实际发送者（from，而非注册映射）
		if len(f) >= 2 {
			st.mu.Lock()
			st.punchRecv++
			n := st.punchRecv
			st.mu.Unlock()
			sendLine(conn, from, "PUNCH-ACK "+f[1])
			evt("punch_recv seq=%s from=%s (n=%d)", f[1], from, n)
			st.maybeConfirm()
		}
	case "PUNCH-ACK":
		if len(f) >= 2 {
			st.mu.Lock()
			st.punchackRecv++
			n := st.punchackRecv
			st.mu.Unlock()
			evt("punchack seq=%s (n=%d)", f[1], n)
			st.maybeConfirm()
		}
	default:
		fmt.Fprintf(os.Stderr, "[cli] unknown %q from %s\n", line, from)
	}
}

// 周期发送器：注册起每 2s 向服务端发 PUNCH 探测（测 RTT/连通）、每 3s 重发 REG
// （刷新服务端注册 + 触发 PEER 重发，消除单包依赖）；拿到 PEER 后每 interval 向对端
// 发 PUNCH（seq 递增），resp 按 firstPunchAt 延迟首发
func writer(conn *net.UDPConn, st *state, saddr *net.UDPAddr, id string, interval time.Duration) {
	st.mu.Lock()
	st.probeSeq++
	seq := st.probeSeq
	st.probeSentAt = time.Now()
	st.mu.Unlock()
	sendLine(conn, saddr, fmt.Sprintf("PUNCH %d", seq)) // 立即首发一枚探测，不等首个 tick

	probe := time.NewTicker(2 * time.Second)
	reReg := time.NewTicker(3 * time.Second)
	punch := time.NewTicker(interval)
	defer probe.Stop()
	defer reReg.Stop()
	defer punch.Stop()
	for {
		select {
		case <-st.done:
			return
		case <-reReg.C:
			sendLine(conn, saddr, "REG "+id)
		case <-probe.C:
			st.mu.Lock()
			st.probeSeq++
			seq := st.probeSeq
			st.probeSentAt = time.Now()
			st.mu.Unlock()
			sendLine(conn, saddr, fmt.Sprintf("PUNCH %d", seq))
		case <-punch.C:
			st.mu.Lock()
			peer, early := st.peer, time.Now().Before(st.firstPunchAt)
			if peer == nil || early {
				st.mu.Unlock()
				continue
			}
			st.punchSeq++
			st.punchSent++
			seq := st.punchSeq
			st.mu.Unlock()
			sendLine(conn, peer, fmt.Sprintf("PUNCH %d", seq))
		}
	}
}

func minOf(v []float64) float64 {
	m := v[0]
	for _, x := range v[1:] {
		if x < m {
			m = x
		}
	}
	return m
}

func main() {
	role := flag.String("role", "", "init | resp")
	id := flag.String("id", "", "注册 id（spike 固定配对 a/b）")
	server := flag.String("server", "127.0.0.1:9400", "udppunch-server 地址")
	dur := flag.Duration("dur", 60*time.Second, "打洞窗口时长")
	interval := flag.Duration("interval", 200*time.Millisecond, "PUNCH 发包间隔")
	// 端口映射场景：路由器把公网 UDP 9400 转发到本机时，客户端必须绑同一端口，
	// 否则对端按 observed 映射打进来的包到不了本进程
	port := flag.Int("port", 0, "本地绑定 UDP 端口（0=系统分配；端口映射场景与映射端口一致）")
	flag.Parse()

	res := result{Role: *role, ID: *id}
	code := 1
	// defer 里出 JSON + 定 exit code：保证 JSON 是 stdout 末行，任何失败路径都产出一行
	defer func() {
		b, _ := json.Marshal(res)
		fmt.Println(string(b))
		os.Exit(code)
	}()

	if (*role != "init" && *role != "resp") || *id == "" {
		fmt.Fprintln(os.Stderr, "usage: udppunch -role init|resp -id <id> [-server host:9400] [-dur 60s] [-interval 200ms] [-port 0]")
		res.Error = strp("bad usage")
		code = 2
		return
	}
	saddr, err := net.ResolveUDPAddr("udp", *server)
	if err != nil {
		res.Error = strp("bad -server: " + err.Error())
		code = 2
		return
	}

	start := time.Now()
	end := start.Add(*dur)
	conn, err := net.ListenUDP("udp", &net.UDPAddr{Port: *port}) // 注册与打洞共用此 socket（见文件头）；-port 固定端口供端口映射场景
	if err != nil {
		res.Error = strp("listen: " + err.Error())
		return
	}
	st := &state{role: *role, done: make(chan struct{})}
	evt("local=%s server=%s role=%s id=%s", conn.LocalAddr(), saddr, *role, *id)

	go writer(conn, st, saddr, *id, *interval)

	// 阶段 1：REG 重试至多 3 次（2s/次等 ACK）
	regOK := false
	for i := 1; i <= 3 && !regOK; i++ {
		sendLine(conn, saddr, "REG "+*id)
		regOK = waitRead(conn, st, 2*time.Second, func() bool { return st.observed != "" })
	}
	if !regOK {
		res.Error = strp("no ACK from server after 3 REG")
		return
	}

	// 阶段 2：等 PEER（对端映射），窗口到 end 为止；期间探测照发
	if !waitRead(conn, st, time.Until(end), func() bool { return st.peer != nil }) {
		res.Observed = st.observed
		res.Error = strp(fmt.Sprintf("no PEER within %s", *dur))
		res.ElapsedMs = time.Since(start).Milliseconds()
		return
	}

	// 阶段 3：打洞中。读循环跑到双向确认或窗口结束
	for time.Now().Before(end) {
		st.mu.Lock()
		c := st.confirmed
		st.mu.Unlock()
		if c {
			break
		}
		waitRead(conn, st, 500*time.Millisecond, func() bool {
			st.mu.Lock()
			defer st.mu.Unlock()
			return st.confirmed
		})
	}

	st.mu.Lock()
	res.Observed = st.observed
	if st.peer != nil {
		res.PeerAddr = st.peer.String()
	}
	res.PunchSent = st.punchSent
	res.PunchRecv = st.punchRecv
	res.PunchAckRecv = st.punchackRecv
	samples := append([]float64(nil), st.echoRTT...)
	st.mu.Unlock()

	if len(samples) > 0 {
		m := math.Round(minOf(samples)*100) / 100
		res.EchoRTTMs = &m
	}
	res.DirectUDP = res.PunchRecv > 0 // 收到对端直达包 = 打洞成功
	res.ElapsedMs = time.Since(start).Milliseconds()
	if !res.DirectUDP {
		res.Error = strp(fmt.Sprintf("no inbound PUNCH within %s", *dur))
		code = 1
	} else {
		code = 0
	}
	evt("done direct_udp=%v punch=%d/%d acks=%d elapsed=%dms",
		res.DirectUDP, res.PunchSent, res.PunchRecv, res.PunchAckRecv, res.ElapsedMs)
}
