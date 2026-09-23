// udppunch-server：UDP P2P 打洞可行性 spike 的注册/观测服务端（M2 前置验证，非生产代码）。
//
// 协议（一个 UDP 数据报一行，空格分词）：
//
//	客户端 → 服务端：REG <id> / PUNCH <seq>
//	服务端 → 客户端：ACK OBSERVED <ip:port> / PEER <ip:port> / ECHO <seq>
//
// 配对规则：spike 固定 id a↔b；双方都已在注册表时互相下发对端映射，客户端随即开始互发 PUNCH。
package main

import (
	"flag"
	"fmt"
	"net"
	"os"
	"sort"
	"strings"
	"sync"
	"time"
)

type regEntry struct {
	addr    *net.UDPAddr
	lastReg time.Time // 仅 REG 刷新；客户端全程 ≤120s（等待 60 + 打洞 60）且每 3s 重 REG
}

type server struct {
	mu     sync.Mutex
	reg    map[string]*regEntry // id → 最近一次 REG 的来源 addr（即客户端公网映射）
	rx, tx uint64
}

// regTTL：超时未重 REG 即视为死端。陈旧条目不得参与配对——否则晚到的一方会拿到
// 已退出客户端的死映射，PUNCH 全部落空还产出误导性「配对成功」日志
const regTTL = 150 * time.Second

// 固定配对：spike 只关心 a/b 这一对；其他 id 仅记录，不下发 PEER
func peerOf(id string) string {
	switch id {
	case "a":
		return "b"
	case "b":
		return "a"
	}
	return ""
}

func (s *server) send(conn *net.UDPConn, to *net.UDPAddr, line string) {
	if _, err := conn.WriteToUDP([]byte(line), to); err != nil {
		fmt.Fprintf(os.Stderr, "[srv] send %q -> %s: %v\n", line, to, err)
		return
	}
	s.mu.Lock()
	s.tx++
	s.mu.Unlock()
}

func (s *server) handle(conn *net.UDPConn, line string, from *net.UDPAddr) {
	f := strings.Fields(strings.TrimSpace(line))
	if len(f) == 0 {
		return
	}
	s.mu.Lock()
	s.rx++
	s.mu.Unlock()

	switch f[0] {
	case "REG":
		if len(f) < 2 {
			fmt.Fprintf(os.Stderr, "[srv] bad REG from %s: %q\n", from, line)
			return
		}
		id := f[1]
		s.mu.Lock()
		s.reg[id] = &regEntry{addr: from, lastReg: time.Now()}
		s.mu.Unlock()
		fmt.Fprintf(os.Stderr, "[srv] REG %s from %s\n", id, from)
		// ACK 携带服务端视角的映射地址，客户端据此得知自身公网形态（NAT 外侧地址）
		s.send(conn, from, fmt.Sprintf("ACK OBSERVED %s", from))
		if pid := peerOf(id); pid != "" {
			s.mu.Lock()
			pe, ok := s.reg[pid]
			var pa *net.UDPAddr
			if ok && time.Since(pe.lastReg) <= regTTL {
				pa = pe.addr // 过期对端不参与配对（等其重 REG 或被清扫）
			}
			s.mu.Unlock()
			if pa != nil {
				// 双方齐了：各发对端映射。重复 REG（如地址变化）会重发 PEER，客户端幂等处理
				fmt.Fprintf(os.Stderr, "[srv] pair %s<->%s, sending PEER\n", id, pid)
				s.send(conn, from, fmt.Sprintf("PEER %s", pa))
				s.send(conn, pa, fmt.Sprintf("PEER %s", from))
			}
		}
	case "PUNCH":
		// 回显用于验证「客户端→服务端」UDP 连通性并测 RTT
		if len(f) >= 2 {
			s.send(conn, from, fmt.Sprintf("ECHO %s", f[1]))
		}
	default:
		fmt.Fprintf(os.Stderr, "[srv] unknown %q from %s\n", line, from)
	}
}

func main() {
	addr := flag.String("addr", ":9400", "UDP 监听地址（自环测试用 127.0.0.1:9400 避开安全组）")
	flag.Parse()

	raddr, err := net.ResolveUDPAddr("udp", *addr)
	if err != nil {
		fmt.Fprintf(os.Stderr, "[srv] bad -addr: %v\n", err)
		os.Exit(2)
	}
	conn, err := net.ListenUDP("udp", raddr)
	if err != nil {
		fmt.Fprintf(os.Stderr, "[srv] listen: %v\n", err)
		os.Exit(1)
	}

	s := &server{reg: map[string]*regEntry{}}
	start := time.Now()

	// stdout 只承载 30s 状态行；过程日志全走 stderr，便于云端 nohup 时分离归档
	go func() {
		for range time.Tick(30 * time.Second) {
			s.mu.Lock()
			for id, e := range s.reg {
				if time.Since(e.lastReg) > regTTL {
					fmt.Fprintf(os.Stderr, "[srv] expire %s (last REG %s ago) addr=%s\n",
						id, time.Since(e.lastReg).Round(time.Second), e.addr)
					delete(s.reg, id)
				}
			}
			ids := make([]string, 0, len(s.reg))
			for id, e := range s.reg {
				ids = append(ids, id+"="+e.addr.String())
			}
			rx, tx := s.rx, s.tx
			s.mu.Unlock()
			sort.Strings(ids)
			fmt.Printf("[stat] up=%s reg=[%s] rx=%d tx=%d\n",
				time.Since(start).Round(time.Second), strings.Join(ids, " "), rx, tx)
		}
	}()

	fmt.Fprintf(os.Stderr, "[srv] listening udp %s\n", *addr)
	buf := make([]byte, 1500)
	for {
		n, from, err := conn.ReadFromUDP(buf)
		if err != nil {
			fmt.Fprintf(os.Stderr, "[srv] read: %v\n", err)
			continue
		}
		s.handle(conn, string(buf[:n]), from)
	}
}
