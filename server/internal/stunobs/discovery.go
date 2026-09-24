// NAT 行为发现（U-M2-04 plan §3.3；wire-contract C.12 [MODIFIED 2026-09-25]
// CHANGE-PORT-lite 口径）：在既有 Binding 子集之上识别 RFC 5780 CHANGE-REQUEST
// 属性——仅认 change-port 位（响应经备口 socket 发出，filtering 维判据）；
// change-IP 参与即 decline（单公网 IP 硬约束下无第二地址可换，RFC 5780 双址
// 前提不成立）。属性缺失或值掩码后为 0 一律委托既有 ProcessRequest——U-M2-03
// 子集语义零回归由「委托」构造性保证。金样向量 = wire/vectors/nat_discovery.json
// （T0 Python 独立编码，Go 测试全量消费）。防放大三闸与只回源不变量不豁免：
// viaAlt 仅改发送 socket，不改响应内容与目的地址（litmus B2 裁定）。

package stunobs

import (
	"encoding/binary"
	"net"
)

// RFC 5780 §7.2 行为发现常量（R2 审查经原文预核 + T0 Python 独立编码互证；
// 值域冻结于 C.12）。未导出：包内单一出处（decode.go 构造侧同包引用，探针侧
// 禁二次声明——decode.go 头注纪律延续）。
const (
	// attrChangeRequest CHANGE-REQUEST 属性号。
	attrChangeRequest = 0x0003

	// changeIPFlag / changePortFlag CHANGE-REQUEST 值域位掩码。判定前值先按
	// 二者按位或（0x06）掩码：保留位按 RFC 5780 忽略（plan R3-3）。
	changeIPFlag   = 0x04
	changePortFlag = 0x02
)

// HandlerV2 双口行为发现处理签名（§3.3 逐字）：viaAlt=true = 响应内容不变、
// 经备口 socket 发送；ok=false = 静默丢（decline 归 malformed 桶，计数分层
// 语义同 Serve——向量 expect=drop 表单元级无响应）。
type HandlerV2 func(packet []byte, srcIP net.IP, srcPort int) (resp []byte, viaAlt bool, ok bool)

// ProcessRequestDiscovery 行为发现请求处理（§3.3 判定序逐字）：报头闸
// （IsBindingRequest）→ 结构闸（validAttrs）→ IPv4 源闸 → TLV 走查定位
// CHANGE-REQUEST（attrLen≠4 → decline，闸口发现 3）→ 4B 值按 0x06 掩码再判：
// 属性缺失或掩码后=0 → 委托既有 ProcessRequest 产出普通响应 viaAlt=false；
// 仅 change-port → 响应与普通响应逐字节相同（XOR-MAPPED-ADDRESS 单属性不加
// 不减）viaAlt=true；change-IP 参与（含双位）→ decline。三闸复用既有实现，
// 判定语义与 ProcessRequest 同序同界——普通路径逐字节相等锚因此天然成立
// （litmus D7/R1-F9）。
func ProcessRequestDiscovery(b []byte, srcIP net.IP, srcPort int) (resp []byte, viaAlt bool, ok bool) {
	if !IsBindingRequest(b) || !validAttrs(b) || srcIP.To4() == nil {
		return nil, false, false
	}
	// validAttrs 已保证 msgLen 与数据报严格相等且属性序列 4B 对齐不越界，本
	// 走查无需重复排畸——只为定位首个 CHANGE-REQUEST 读其 4B 值域。
	var flags int
	hasChange := false
	msgLen := int(binary.BigEndian.Uint16(b[2:4]))
	for off := headerSize; off < headerSize+msgLen; {
		attrLen := int(binary.BigEndian.Uint16(b[off+2 : off+4]))
		if binary.BigEndian.Uint16(b[off:off+2]) == attrChangeRequest {
			hasChange = true
			if attrLen != 4 {
				return nil, false, false // 值域非 4B：decline（T0 向量 bad-attrlen 锚）
			}
			// 值先按 0x06 掩码再判：保留位（含 RFC 5780 未定义位）不参与决策
			flags = int(binary.BigEndian.Uint32(b[off+4:off+8])) & (changeIPFlag | changePortFlag)
			break
		}
		off += 4 + (attrLen+3)&^3 // TLV 头 4B + 值域补齐到 4B 边界（codec 同式）
	}
	switch {
	case !hasChange || flags == 0:
		// 属性缺失或掩码后=0（change-zero-flags 向量）：委托既有子集响应器
		resp, ok = ProcessRequest(b, srcIP, srcPort)
		return resp, false, ok
	case flags == changePortFlag:
		// 仅 change-port：响应内容与普通响应逐字节相同（litmus B2——viaAlt
		// 只改发送 socket 不改内容），发送面分流由 ServeAlt 承接（T2）
		resp, ok = ProcessRequest(b, srcIP, srcPort)
		return resp, true, ok
	default:
		// change-IP 参与（单设或双位）：decline——响应换源地址超出单 IP 口径
		return nil, false, false
	}
}

// adaptV2 既有 Handler 升格为 HandlerV2（§3.3；litmus C1）：h==nil → nil
// （ServeAlt 侧命中兜底而非包装空指针）；否则 viaAlt 恒 false——单口语义下
// 既有处理器的响应只走主口，行为发现路径不掺入。
func adaptV2(h Handler) HandlerV2 {
	if h == nil {
		return nil
	}
	return func(p []byte, ip net.IP, port int) ([]byte, bool, bool) {
		r, ok := h(p, ip, port)
		return r, false, ok
	}
}
