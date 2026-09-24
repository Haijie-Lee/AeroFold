// STUN 观测面请求处理与 UDP 读循环（U-M2-03 plan §3.5）：ProcessRequest 纯
// 函数 + Serve 计数分流接线（stun_requests_total 的唯一调用点，obs 同族计数
// 器）。分流口径（§3.8 闭集）：respond = 按子集产出响应；drop = 非 Binding
// 报头或限流超限（limited 计入 drop）；malformed = 报头合而结构坏/非 IPv4。

package stunobs

import (
	"errors"
	"log/slog"
	"net"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/obs"
)

// stun_requests_total result 三桶字面（§3.8 闭集）。label 只经下列常量进入
// 计数（litmus C8 防基数纪律——裸字符串不得绕过）。
const (
	resultRespond   = "respond"
	resultDrop      = "drop"
	resultMalformed = "malformed"
)

// Handler 单包处理签名（§3.5 逐字）：ok=false = 静默丢（不回包）。
type Handler func(packet []byte, srcIP net.IP, srcPort int) (resp []byte, ok bool)

// ProcessRequest 子集请求处理：报头闸（IsBindingRequest）→ 结构闸
// （validAttrs）→ IPv4 源闸 → Binding 成功响应。任一闸不过 ok=false，不回包
// 不回错——响应只依赖事务 ID 与传输层源地址，无任何报文内容回显面（防放大
// 与反射，Review Focus 4）。
func ProcessRequest(b []byte, srcIP net.IP, srcPort int) ([]byte, bool) {
	if !IsBindingRequest(b) || !validAttrs(b) || srcIP.To4() == nil {
		return nil, false
	}
	var txn [12]byte
	copy(txn[:], b[8:20])
	return MappedAddress(srcIP, srcPort, txn), true
}

// readIdlePoll 无流量空转周期：读恒带此 deadline，stop 关闭后至多一个周期内
// 退出（T5 优雅停机的时序上界；代价仅空转下每 500ms 一次唤醒）。
const readIdlePoll = 500 * time.Millisecond

// Serve UDP 读循环（§3.5 逐字签名）：限流（超限 → drop）→ IsBindingRequest
// （不过 → drop）→ h（拒 → malformed）→ 只回源写 + respond 计数。h nil →
// ProcessRequest（生产唯一接法；参数留 Handler 为 §3.5 签名冻结）。limiter
// nil → 不限流（单测便利面；生产装配恒注入）。stop 关闭或 conn 关闭即返回；
// conn 的关闭权在调用方（Serve 不代关——T5 停机序自持生命周期）。
func Serve(conn net.PacketConn, h Handler, limiter *RateLimiter, stop <-chan struct{}) {
	if h == nil {
		h = ProcessRequest
	}
	buf := make([]byte, maxPacketSize)
	for {
		select {
		case <-stop:
			return
		default:
		}
		// 有界阻塞读：空转周期必回查 stop（无流量也可停机）
		_ = conn.SetReadDeadline(time.Now().Add(readIdlePoll))
		n, addr, err := conn.ReadFrom(buf)
		if err != nil {
			select {
			case <-stop:
				return
			default:
			}
			if errors.Is(err, net.ErrClosed) {
				return // conn 已被调用方关闭：退出防热循环
			}
			var ne net.Error
			if errors.As(err, &ne) && ne.Timeout() {
				continue
			}
			// 瞬态读错不退面（观测面尽力而为）；只记 err 不记对端——G4：
			// STUN 观测不记完整对端 IP 进结构化日志
			slog.Warn("stunobs udp read failed", "err", err)
			continue
		}
		ua, isUDP := addr.(*net.UDPAddr)
		if !isUDP {
			obs.CountSTUNRequest(resultDrop)
			continue
		}
		// 限流先于解析（超限包不做任何处理工作；limited 计入 drop——§3.8 逐字）
		if limiter != nil && !limiter.Allow(ua.IP) {
			obs.CountSTUNRequest(resultDrop)
			continue
		}
		if !IsBindingRequest(buf[:n]) {
			obs.CountSTUNRequest(resultDrop) // 非 Binding 静默丢
			continue
		}
		resp, ok := h(buf[:n], ua.IP, ua.Port)
		if !ok {
			obs.CountSTUNRequest(resultMalformed)
			continue
		}
		// 只回源写（防放大铁闸）：WriteTo 地址恒为 ReadFrom 的原始源地址
		if _, err := conn.WriteTo(resp, addr); err != nil {
			slog.Warn("stunobs udp write failed", "err", err)
		}
		// respond = 分类计数（报文+策略合 Response 即计）；投递失败不占桶仅
		// warn——计数语义是「请求分类」而非「投递成功」，与 §3.8 桶名对齐
		obs.CountSTUNRequest(resultRespond)
	}
}
