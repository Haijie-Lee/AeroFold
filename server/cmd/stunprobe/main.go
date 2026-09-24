// Command stunprobe STUN 观测面验收仪器（U-M2-03 T5；plan §4-T5 ③）：向
// -host 的 -ports 各 UDP 口发 Binding 子集请求（事务 ID 每口独立随机），解
// XOR-MAPPED-ADDRESS 后每口输出一行 `<port> <ip>:<port>`（目标口 + 映射出口
// 地址）到 stdout。观测目的 = mapping 维：同一源对 3478/3479 两目标端口的
// NAT 出口映射是否一致（V4 三合格终态判读归 T6：相同注明 EIM/不同注明映射
// 依赖 NAT/超时降级注明 SG 未放行）。报错走 stderr 且退出非 0；单口失败不
// 阻其余口（与装配面 warn+跳过同口径），存在任一口失败则退出码 1。协议编
// 解码全量复用 stunobs（C.12 口径单一出处，本命令零协议常量）。
//
// 用法：stunprobe -host <h> [-ports 3478,3479] [-timeout 3]
package main

import (
	"crypto/rand"
	"flag"
	"fmt"
	"net"
	"os"
	"strconv"
	"strings"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/stunobs"
)

func main() {
	host := flag.String("host", "", "目标主机（IP 或域名，如 203.0.113.10）")
	portsFlag := flag.String("ports", "3478,3479", "逗号分隔目标 UDP 端口")
	timeout := flag.Int("timeout", 3, "每口往返超时（秒）")
	flag.Parse()

	if *host == "" {
		fatal(2, "-host 必填")
	}
	ports := parsePorts(*portsFlag)
	if len(ports) == 0 {
		fatal(2, "-ports 无有效条目: %q", *portsFlag)
	}

	exit := 0
	for _, p := range ports {
		ip, port, err := probePort(*host, p, time.Duration(*timeout)*time.Second)
		if err != nil {
			// 单口失败不阻其余口；stdout 零污染（判读脚本按行数计口）
			fmt.Fprintf(os.Stderr, "stunprobe: %s failed: %v\n", p, err)
			exit = 1
			continue
		}
		fmt.Printf("%s %s:%d\n", p, ip, port)
	}
	os.Exit(exit)
}

// probePort 单口探测入口：连目标口后走 probeConn。
func probePort(host string, port string, timeout time.Duration) (net.IP, int, error) {
	conn, err := net.Dial("udp", net.JoinHostPort(host, port))
	if err != nil {
		return nil, 0, err
	}
	defer func() { _ = conn.Close() }()
	return probeConn(conn, timeout)
}

// probeConn 在已连接 UDP socket 上发随机事务 ID 的 Binding → 有界超时收包 →
// 复用 ParseXORMappedAddress 解映射出口地址。（socket 参数化：测试注入自有
// conn 断言映射端口 = 本地端口。）
func probeConn(conn net.Conn, timeout time.Duration) (net.IP, int, error) {
	var txn [12]byte
	if _, err := rand.Read(txn[:]); err != nil {
		return nil, 0, fmt.Errorf("read entropy: %w", err)
	}
	if err := conn.SetDeadline(time.Now().Add(timeout)); err != nil {
		return nil, 0, err
	}
	if _, err := conn.Write(stunobs.BuildBindingRequest(txn)); err != nil {
		return nil, 0, err
	}
	buf := make([]byte, 1500) // 响应应答报头+单属性，MTU 内裕量
	n, err := conn.Read(buf)
	if err != nil {
		return nil, 0, err
	}
	ip, mapped, ok := stunobs.ParseXORMappedAddress(buf[:n], txn)
	if !ok {
		return nil, 0, fmt.Errorf("unrecognized response (%d bytes)", n)
	}
	return ip, mapped, nil
}

// parsePorts 逗号分隔端口表：空白裁剪、空项与非 1-65535 条目丢弃（装配面
// parseStunPorts 同口径的工具侧复刻——两 cmd 分属不同 main 包，不引共享件）。
func parsePorts(raw string) []string {
	var ports []string
	for _, part := range strings.Split(raw, ",") {
		part = strings.TrimSpace(part)
		if part == "" {
			continue
		}
		if n, err := strconv.Atoi(part); err != nil || n < 1 || n > 65535 {
			continue
		}
		ports = append(ports, part)
	}
	return ports
}

// fatal 统一报错出口：stderr + 指定退出码（1=运行失败，2=用法错误）。
func fatal(code int, format string, args ...any) {
	fmt.Fprintf(os.Stderr, "stunprobe: "+format+"\n", args...)
	os.Exit(code)
}
