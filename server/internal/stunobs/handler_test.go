package stunobs

// Serve 单测（U-M2-03 T4）：真实 UDP 环回（127.0.0.1 随机高端口——测试间不
// 串扰，Windows 本地端口绑定健壮性口径）、计数分流 respond/drop/malformed
// 前后差断言（obs 计数器为包级非导出单例，testutil 跨包不可达 → 经
// prometheus.DefaultGatherer 差值口径，httpapi ws_inbound_test 同判例）、
// 限流超限计入 drop、只回源写、stop/conn 双路径退出。

import (
	"bytes"
	"encoding/hex"
	"errors"
	"net"
	"testing"
	"time"

	"github.com/prometheus/client_golang/prometheus"
)

// stunCounter 读 aerofold_stun_requests_total{result} 当前值；懒注册未触达无
// 样本 → 0（与 testutil.ToFloat64 零值语义一致）。
func stunCounter(t *testing.T, result string) float64 {
	t.Helper()
	fams, err := prometheus.DefaultGatherer.Gather()
	if err != nil {
		t.Fatalf("gather: %v", err)
	}
	for _, f := range fams {
		if f.GetName() != "aerofold_stun_requests_total" {
			continue
		}
		for _, m := range f.GetMetric() {
			for _, l := range m.GetLabel() {
				if l.GetName() == "result" && l.GetValue() == result {
					return m.GetCounter().GetValue()
				}
			}
		}
	}
	return 0
}

// startServe 起一条本地 UDP 随机端口 + 后台 Serve，返回 (conn, stop, done)。
func startServe(t *testing.T, h Handler, limiter *RateLimiter) (net.PacketConn, chan struct{}, chan struct{}) {
	t.Helper()
	conn, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen udp: %v", err)
	}
	stop := make(chan struct{})
	done := make(chan struct{})
	go func() {
		Serve(conn, h, limiter, stop)
		close(done)
	}()
	return conn, stop, done
}

// awaitStop 等待 Serve 退出（3s 上界——readIdlePoll=500ms 的充裕倍数）。
func awaitStop(t *testing.T, stop chan struct{}, done chan struct{}) {
	t.Helper()
	close(stop)
	select {
	case <-done:
	case <-time.After(3 * time.Second):
		t.Fatal("stop 关闭后 Serve 3s 未退出")
	}
}

// writeReq 向 addr 发一包（失败即 Fatal——后续断言失去前提）。
func writeReq(t *testing.T, c net.PacketConn, addr net.Addr, b []byte) {
	t.Helper()
	if _, err := c.WriteTo(b, addr); err != nil {
		t.Fatalf("write udp: %v", err)
	}
}

// tryRead 读一包；wait 内无包 → nil（超时属预期路径时不 Fatal）。
func tryRead(t *testing.T, c net.PacketConn, wait time.Duration) []byte {
	t.Helper()
	_ = c.SetReadDeadline(time.Now().Add(wait))
	buf := make([]byte, maxPacketSize)
	n, _, err := c.ReadFrom(buf)
	if err != nil {
		var ne net.Error
		if errors.As(err, &ne) && ne.Timeout() {
			return nil
		}
		t.Fatalf("read udp: %v", err)
	}
	return buf[:n]
}

// bindingReq 构造最小合法 Binding 请求（msgLen=0，事务 ID 全填 txnByte 便于
// 多包区分）。
func bindingReq(txnByte byte) []byte {
	b := make([]byte, 20)
	b[0], b[1] = 0x00, 0x01
	b[4], b[5], b[6], b[7] = 0x21, 0x12, 0xA4, 0x42
	for i := 8; i < 20; i++ {
		b[i] = txnByte
	}
	return b
}

func nonBindingType2() []byte {
	b := bindingReq(0x02)
	b[0], b[1] = 0x00, 0x02
	return b
}

// TestServeRespondsToSource 只回源写 + 响应内容正确（响应必须抵达发送方本身，
// 且经 MappedAddress 期望值逐字节比对——源端口取客户端真实随机端口）。
func TestServeRespondsToSource(t *testing.T) {
	conn, stop, done := startServe(t, nil, nil)
	defer func() { _ = conn.Close() }()
	cli, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen udp: %v", err)
	}
	defer func() { _ = cli.Close() }()

	writeReq(t, cli, conn.LocalAddr(), bindingReq(0x77))
	resp := tryRead(t, cli, 2*time.Second)
	if resp == nil {
		t.Fatal("Binding 请求 2s 内未收到响应")
	}
	var txn [12]byte
	copy(txn[:], bindingReq(0x77)[8:20])
	want := MappedAddress(net.IPv4(127, 0, 0, 1), cli.LocalAddr().(*net.UDPAddr).Port, txn)
	if !bytes.Equal(resp, want) {
		t.Fatalf("响应 = %x, want %x", resp, want)
	}
	awaitStop(t, stop, done)
}

// TestServeCounterSplit 计数分流（§3.5「respond/drop/malformed 在此接线」）：
// respond×1（合法 Binding）、drop×2（短包 + 非 Binding 类型——报头闸前静默）、
// malformed×1（报头合而属性截断——T0 向量 drop-truncated-attr 同构报文）；
// 计数断言用前后差值（包级单例跨用例累计，差值口径免串扰）。
func TestServeCounterSplit(t *testing.T) {
	conn, stop, done := startServe(t, nil, nil)
	defer func() { _ = conn.Close() }()
	cli, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen udp: %v", err)
	}
	defer func() { _ = cli.Close() }()

	snap := map[string]float64{"respond": stunCounter(t, "respond"), "drop": stunCounter(t, "drop"), "malformed": stunCounter(t, "malformed")}

	writeReq(t, cli, conn.LocalAddr(), bindingReq(1))
	if got := tryRead(t, cli, 2*time.Second); got == nil {
		t.Fatal("合法 Binding 应有响应")
	}
	writeReq(t, cli, conn.LocalAddr(), bindingReq(2)[:10]) // 短包 → drop
	if got := tryRead(t, cli, 300*time.Millisecond); got != nil {
		t.Fatal("短包不应有响应")
	}
	writeReq(t, cli, conn.LocalAddr(), nonBindingType2()) // 非 Binding 类型 → drop
	if got := tryRead(t, cli, 300*time.Millisecond); got != nil {
		t.Fatal("非 Binding 类型不应有响应")
	}
	trunc, _ := hex.DecodeString("000100082112a44299887766554433221100ffee0020") // 属性截断 → malformed
	writeReq(t, cli, conn.LocalAddr(), trunc)
	if got := tryRead(t, cli, 300*time.Millisecond); got != nil {
		t.Fatal("属性截断不应有响应")
	}

	for result, want := range map[string]float64{"respond": 1, "drop": 2, "malformed": 1} {
		if got := stunCounter(t, result) - snap[result]; got != want {
			t.Fatalf("stun_requests_total{%s} 增量 = %v, want %v", result, got, want)
		}
	}
	awaitStop(t, stop, done)
}

// TestServeRateLimitCountsAsDrop 限流超限计入 drop（§3.8「limited 计入 drop」
// 逐字）：burst=1 第 2 包超限静默丢，且分类为 drop 而非 malformed。
func TestServeRateLimitCountsAsDrop(t *testing.T) {
	limiter := NewRateLimiter(1, 1, nil) // 真实时钟：紧邻两包间回流不足一枚
	conn, stop, done := startServe(t, nil, limiter)
	defer func() { _ = conn.Close() }()
	cli, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen udp: %v", err)
	}
	defer func() { _ = cli.Close() }()

	snapRespond, snapDrop := stunCounter(t, "respond"), stunCounter(t, "drop")

	writeReq(t, cli, conn.LocalAddr(), bindingReq(1))
	if got := tryRead(t, cli, 2*time.Second); got == nil {
		t.Fatal("桶内第 1 包应有响应")
	}
	writeReq(t, cli, conn.LocalAddr(), bindingReq(2))
	if got := tryRead(t, cli, 300*time.Millisecond); got != nil {
		t.Fatal("超限第 2 包不应有响应")
	}
	if got := stunCounter(t, "respond") - snapRespond; got != 1 {
		t.Fatalf("respond 增量 = %v, want 1", got)
	}
	if got := stunCounter(t, "drop") - snapDrop; got != 1 {
		t.Fatalf("drop 增量 = %v, want 1（limited 计入 drop）", got)
	}
	awaitStop(t, stop, done)
}

// TestServeStopWithoutTraffic 空转面停机：无任何流量时关 stop，Serve 至多
// readIdlePoll 后退出（T5 优雅停机时序上界的机器钉子）。
func TestServeStopWithoutTraffic(t *testing.T) {
	conn, stop, done := startServe(t, nil, nil)
	defer func() { _ = conn.Close() }()
	awaitStop(t, stop, done)
}

// TestServeReturnsOnClosedConn 调用方先关 conn：Serve 经 net.ErrClosed 退出防
// 热循环；stop 与 conn 关闭双触发同安全（退出路径幂等）。
func TestServeReturnsOnClosedConn(t *testing.T) {
	conn, stop, done := startServe(t, nil, nil)
	_ = conn.Close()
	select {
	case <-done:
	case <-time.After(3 * time.Second):
		t.Fatal("conn 关闭后 Serve 未退出（热循环风险）")
	}
	awaitStop(t, stop, done)
}
