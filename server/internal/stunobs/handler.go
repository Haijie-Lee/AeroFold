// STUN 观测面请求处理与 Serve 薄包装（U-M2-03 plan §3.5；U-M2-04 T2 起 UDP
// 读循环与 stun_requests_total 计数分流骨架移至 discovery.go ServeAlt——唯一
// 调用点随迁）。分流口径（§3.8 闭集 + U-M2-04 扩展）：respond = 按子集产出
// 响应（含 alt=nil 同口回落）；respond_alt = 经备口 socket 回包；drop = 非
// Binding 报头或限流超限（limited 计入 drop）；malformed = 报头合而结构坏/
// 非 IPv4 源（discovery decline 同桶）。

package stunobs

import (
	"net"
)

// stun_requests_total result 桶字面（§3.8 闭集；U-M2-04 扩 respond_alt——经
// 备口 socket 发出的行为发现响应）。label 只经下列常量进入计数（litmus C8
// 防基数纪律——裸字符串不得绕过）。
const (
	resultRespond    = "respond"
	resultRespondAlt = "respond_alt"
	resultDrop       = "drop"
	resultMalformed  = "malformed"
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

// Serve 单口薄包装（U-M2-04 §3.3 逐字）：ServeAlt(conn, nil, adaptV2(h),
// limiter, stop)——读循环、限流、计数分流全在 ServeAlt；h 经 adaptV2 升格
// （nil→nil 直传，命中 ServeAlt 的 h==nil 兜底，R1-F7）。alt=nil 时
// CHANGE-PORT 请求获同口回落响应（计 respond 非 respond_alt——R1-B1 fallback
// 闸：探针据响应源端口=主口判 server_unsupported，禁 drop）。T4 契约延续：
// 不代关 conn、只回源写；签名零改动（回归面）。
func Serve(conn net.PacketConn, h Handler, limiter *RateLimiter, stop <-chan struct{}) {
	ServeAlt(conn, nil, adaptV2(h), limiter, stop)
}
