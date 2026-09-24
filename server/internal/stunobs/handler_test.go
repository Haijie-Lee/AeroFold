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

// ---- U-M2-04 T2：ServeAlt 双口分流 + fallback 闸 ----

// tryReadFrom 读一包并连同源地址返回；wait 内无包 → (nil, nil)（超时属预期
// 路径时不 Fatal）。ServeAlt 断言需按响应源地址判主口/备口，tryRead 不返回
// addr 故另立此helper。
func tryReadFrom(t *testing.T, c net.PacketConn, wait time.Duration) ([]byte, net.Addr) {
	t.Helper()
	_ = c.SetReadDeadline(time.Now().Add(wait))
	buf := make([]byte, maxPacketSize)
	n, addr, err := c.ReadFrom(buf)
	if err != nil {
		var ne net.Error
		if errors.As(err, &ne) && ne.Timeout() {
			return nil, nil
		}
		t.Fatalf("read udp: %v", err)
	}
	return buf[:n], addr
}

// changeIPReq 构造 change-ip-only 请求（CHANGE-REQUEST 值 = changeIPFlag）：
// decline 判据——单公网 IP 硬约束下换地址请求无第二地址可换（C.12）。
func changeIPReq(txnByte byte) []byte {
	b := bindingReq(txnByte)
	b[2], b[3] = 0x00, 0x08 // msgLen = 单 CHANGE-REQUEST 属性（4B 头 + 4B 值）
	return append(b, 0x00, 0x03, 0x00, 0x04, 0x00, 0x00, 0x00, 0x04)
}

// counterDelta 轮询 result 桶相对 snap 的增量至 want（wait 上界后返回实际值）：
// ServeAlt 的计数在 WriteTo 之后执行，客户端收到包与计数落地间存在调度窗——
// 「收到响应即断言计数」会偶发读到旧值，轮询至既定增量出现消除该 flake。
func counterDelta(t *testing.T, result string, snap, want float64, wait time.Duration) float64 {
	t.Helper()
	deadline := time.Now().Add(wait)
	for {
		if got := stunCounter(t, result) - snap; got == want {
			return got
		} else if time.Now().After(deadline) {
			return got
		}
		time.Sleep(10 * time.Millisecond)
	}
}

// fillTxn 以单一字节填充 12B 事务 ID（多包区分；与 bindingReq 同惯例）。
func fillTxn(v byte) [12]byte {
	var txn [12]byte
	for i := range txn {
		txn[i] = v
	}
	return txn
}

// TestServeAltCrossSocketsRespondAlt 双口交叉互指（T3 装配形态的进程内锚）：
// CHANGE-PORT 请求经主口进入、响应经备口 socket 发出——客户端收到的响应源
// 端口 = 兄弟口（filtering 维 alt_ok 判据的机器钉子）；响应内容与普通响应
// 逐字节相同（viaAlt 只改发送 socket——litmus B2）；计数 respond_alt=1、
// respond 不动。
func TestServeAltCrossSocketsRespondAlt(t *testing.T) {
	primary, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen udp primary: %v", err)
	}
	defer func() { _ = primary.Close() }()
	alt, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen udp alt: %v", err)
	}
	defer func() { _ = alt.Close() }()

	stop := make(chan struct{})
	donePrimary := make(chan struct{})
	doneAlt := make(chan struct{})
	go func() {
		defer close(donePrimary)
		ServeAlt(primary, alt, ProcessRequestDiscovery, nil, stop)
	}()
	go func() {
		defer close(doneAlt)
		ServeAlt(alt, primary, ProcessRequestDiscovery, nil, stop)
	}()

	snapRespondAlt, snapRespond := stunCounter(t, "respond_alt"), stunCounter(t, "respond")

	cli, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen udp client: %v", err)
	}
	defer func() { _ = cli.Close() }()

	txn := fillTxn(0x33)
	writeReq(t, cli, primary.LocalAddr(), BuildChangePortRequest(txn))
	resp, from := tryReadFrom(t, cli, 2*time.Second)
	if resp == nil {
		t.Fatal("CHANGE-PORT 请求 2s 内未收到备口响应")
	}
	altPort := alt.LocalAddr().(*net.UDPAddr).Port
	if got := from.(*net.UDPAddr).Port; got != altPort {
		t.Fatalf("响应源端口 = %d, want 备口 %d（viaAlt 兄弟口回包）", got, altPort)
	}
	want := MappedAddress(net.IPv4(127, 0, 0, 1), cli.LocalAddr().(*net.UDPAddr).Port, txn)
	if !bytes.Equal(resp, want) {
		t.Fatalf("响应 = %x, want %x（应与普通响应逐字节相同）", resp, want)
	}
	if got := counterDelta(t, "respond_alt", snapRespondAlt, 1, 2*time.Second); got != 1 {
		t.Fatalf("respond_alt 增量 = %v, want 1", got)
	}
	if got := stunCounter(t, "respond") - snapRespond; got != 0 {
		t.Fatalf("respond 增量 = %v, want 0（备口回包不占 respond 桶）", got)
	}

	close(stop)
	for _, d := range []chan struct{}{donePrimary, doneAlt} {
		select {
		case <-d:
		case <-time.After(3 * time.Second):
			t.Fatal("stop 关闭后 ServeAlt 3s 未退出")
		}
	}
}

// TestServeAltFallbackSameSocket fallback 闸（§2 Review Focus 3 / R1-B1）：
// Serve 薄包装（alt=nil 路径）下 CHANGE-PORT 请求获得同口回落响应——禁
// drop（drop 会致探针超时误判 nat3），计数 respond=1、respond_alt=0。
func TestServeAltFallbackSameSocket(t *testing.T) {
	conn, stop, done := startServe(t, nil, nil) // Serve = ServeAlt(conn, nil, …)
	defer func() { _ = conn.Close() }()
	cli, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen udp: %v", err)
	}
	defer func() { _ = cli.Close() }()

	snapRespond, snapRespondAlt := stunCounter(t, "respond"), stunCounter(t, "respond_alt")

	writeReq(t, cli, conn.LocalAddr(), BuildChangePortRequest(fillTxn(0x44)))
	resp, from := tryReadFrom(t, cli, 2*time.Second)
	if resp == nil {
		t.Fatal("CHANGE-PORT 请求应有同口回落响应（fallback 闸禁 drop）")
	}
	mainPort := conn.LocalAddr().(*net.UDPAddr).Port
	if got := from.(*net.UDPAddr).Port; got != mainPort {
		t.Fatalf("响应源端口 = %d, want 主口 %d（alt=nil 应同口回落）", got, mainPort)
	}
	if got := counterDelta(t, "respond", snapRespond, 1, 2*time.Second); got != 1 {
		t.Fatalf("respond 增量 = %v, want 1（同口回落计 respond）", got)
	}
	if got := stunCounter(t, "respond_alt") - snapRespondAlt; got != 0 {
		t.Fatalf("respond_alt 增量 = %v, want 0", got)
	}
	awaitStop(t, stop, done)
}

// TestServeAltPlainBindingRegression plain Serve 薄包装回归（U-M2-03 子集语义
// 零回归）：普通 Binding 请求行为与计数不变——响应源端口=主口、respond=1、
// respond_alt=0。
func TestServeAltPlainBindingRegression(t *testing.T) {
	conn, stop, done := startServe(t, nil, nil)
	defer func() { _ = conn.Close() }()
	cli, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen udp: %v", err)
	}
	defer func() { _ = cli.Close() }()

	snapRespond, snapRespondAlt := stunCounter(t, "respond"), stunCounter(t, "respond_alt")

	txn := fillTxn(0x55)
	writeReq(t, cli, conn.LocalAddr(), BuildBindingRequest(txn))
	resp, from := tryReadFrom(t, cli, 2*time.Second)
	if resp == nil {
		t.Fatal("普通 Binding 请求 2s 内未收到响应")
	}
	mainPort := conn.LocalAddr().(*net.UDPAddr).Port
	if got := from.(*net.UDPAddr).Port; got != mainPort {
		t.Fatalf("响应源端口 = %d, want 主口 %d", got, mainPort)
	}
	want := MappedAddress(net.IPv4(127, 0, 0, 1), cli.LocalAddr().(*net.UDPAddr).Port, txn)
	if !bytes.Equal(resp, want) {
		t.Fatalf("响应 = %x, want %x", resp, want)
	}
	if got := counterDelta(t, "respond", snapRespond, 1, 2*time.Second); got != 1 {
		t.Fatalf("respond 增量 = %v, want 1", got)
	}
	if got := stunCounter(t, "respond_alt") - snapRespondAlt; got != 0 {
		t.Fatalf("respond_alt 增量 = %v, want 0（普通 Binding 不入备口桶）", got)
	}
	awaitStop(t, stop, done)
}

// TestServeAltDeclineChangeIP decline 判据（change-ip-only）：change-IP 参与
// 即 decline——无响应 + malformed=1（§3.3「decline 亦落 malformed 桶」，与
// 既有「h 拒=malformed」同源）。
func TestServeAltDeclineChangeIP(t *testing.T) {
	conn, stop, done := startServe(t, nil, nil)
	defer func() { _ = conn.Close() }()
	cli, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen udp: %v", err)
	}
	defer func() { _ = cli.Close() }()

	snapMalformed, snapRespond := stunCounter(t, "malformed"), stunCounter(t, "respond")

	writeReq(t, cli, conn.LocalAddr(), changeIPReq(0x66))
	if got := tryRead(t, cli, 300*time.Millisecond); got != nil {
		t.Fatal("change-ip-only 不应有响应（decline）")
	}
	if got := stunCounter(t, "malformed") - snapMalformed; got != 1 {
		t.Fatalf("malformed 增量 = %v, want 1（decline 归 malformed 桶）", got)
	}
	if got := stunCounter(t, "respond") - snapRespond; got != 0 {
		t.Fatalf("respond 增量 = %v, want 0", got)
	}
	awaitStop(t, stop, done)
}
