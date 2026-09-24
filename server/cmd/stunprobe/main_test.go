package main

// stunprobe 单测（U-M2-03 T5）：端口表解析边界 + 单口探测全链环回——环回侧
// 直接用 stunobs.Serve 当服务端，验证仪器与观测面的协议互认（同一 C.12 口径
// 的两侧消费）。

import (
	"net"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/stunobs"
)

// TestParsePorts 端口表解析：裁剪/空项/越界丢弃与合法透传。
func TestParsePorts(t *testing.T) {
	cases := []struct {
		name string
		raw  string
		want int
	}{
		{"出厂双口", "3478,3479", 2},
		{"空白空项裁剪", " 3478 , ,3479 ", 2},
		{"越界丢弃", "0,1,65535,65536", 2},
		{"非数字丢弃", "x,3478", 1},
		{"全无效 → 空", "x,y", 0},
		{"空串 → 空", "", 0},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := len(parsePorts(tc.raw)); got != tc.want {
				t.Fatalf("parsePorts(%q) 长度 = %d, want %d", tc.raw, got, tc.want)
			}
		})
	}
}

// TestProbePortLoopback 全链环回：stunobs.Serve 假服务端 + probeConn 客户端
// （注入自有 conn 才能断言映射端口 = 本地端口——net.Dial 的本地口不可预知），
// 验证仪器与观测面的协议互认（同一 C.12 口径的两侧消费）。
func TestProbePortLoopback(t *testing.T) {
	server, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("server bind: %v", err)
	}
	defer func() { _ = server.Close() }()
	stop := make(chan struct{})
	defer close(stop)
	go stunobs.Serve(server, nil, nil, stop) // limiter nil = 不限流（单测便利面）

	conn, err := net.Dial("udp", server.LocalAddr().String())
	if err != nil {
		t.Fatalf("dial: %v", err)
	}
	defer func() { _ = conn.Close() }()
	ip, port, err := probeConn(conn, 3*time.Second)
	if err != nil {
		t.Fatalf("probeConn: %v", err)
	}
	laddr := conn.LocalAddr().(*net.UDPAddr)
	if port != laddr.Port || !ip.Equal(net.IPv4(127, 0, 0, 1)) {
		t.Fatalf("mapped = %s:%d, want 127.0.0.1:%d", ip, port, laddr.Port)
	}
}

// TestProbePortUnreachable 无监听口 → 超时非零退出路径（err != nil）。
func TestProbePortUnreachable(t *testing.T) {
	// UDP 无连接：写往无监听口在 Windows 上首写可"成功"，靠读超时判失败——
	// 短超时（200ms）保持测试快速且口径与生产一致
	if _, _, err := probePort("127.0.0.1", "1", 200*time.Millisecond); err == nil {
		t.Fatal("无监听口应超时报错")
	}
}
