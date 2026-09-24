// Package stunobs 是服务端 UDP 观测端点（U-M2-03 plan §3.5；wire-contract
// C.12 STUN 观测口径）：手写 STUN Binding 子集——请求 0x0001 / 成功响应
// 0x0101、magic cookie 0x2112A442、单 XOR-MAPPED-ADDRESS 属性 0x0020。观测
// 目的 = mapping 维：同一源对 3478/3479 两目标端口的 NAT 出口映射是否变化
// （filtering 维单公网 IP 无法出清，U-M2-04 只吃 lite 口径）。防放大三闸
// （Review Focus 4）：只回源写、per-源 IP 令牌桶、非 Binding/畸形静默丢。
// 零新增依赖（G2）：编解码与限流全标准库手写，判例同 relay.Shaper /
// httpapi inboundBucket。金样向量 = wire/vectors/stun_binding.json（T0 冻结，
// Go 测试全量消费）。
package stunobs

import (
	"encoding/binary"
	"net"
)

// STUN 报文常量（RFC 5389 §6/§15；值域冻结于 C.12）。
const (
	// headerSize STUN 报头：2B 类型 + 2B 消息长 + 4B magic cookie + 12B 事务 ID。
	headerSize = 20

	// magicCookie 带显式 uint32 类型：Go 移位规则下「无类型常量 >> 非常量
	// 移位数」会把上下文类型（byte 提取处的 byte）传入常量本身致编译期溢出
	//——带类型常量走运行时 uint32 移位 + byte() 截断，语义正确。
	magicCookie          = uint32(0x2112A442)
	bindingRequest       = 0x0001
	bindingSuccess       = 0x0101
	attrXORMappedAddress = 0x0020

	// xorMappedV4ValueLen IPv4 值域：1B 保留(0x00) + 1B family(0x01) + 2B
	// X-Port + 4B X-Address（RFC 5389 §15.2；T0 金样逐字节锚）。
	xorMappedV4ValueLen = 8

	// maxPacketSize 读缓冲上界：子集面合法 Binding 请求远小于一 MTU；超长数据
	// 报在此截断后「20+msgLen==len(b)」必不成立而静默丢（不为其扩缓冲）。
	maxPacketSize = 1500
)

// IsBindingRequest 报头级闸（§3.5 冻结三条件）：≥20B、类型 0x0001、magic
// cookie 0x2112A442。只裁「可否按 Binding 处理」，不含属性结构——drop 与
// malformed 的计数分流以此为界（Serve：报头不过 → drop，报头过而处理拒 →
// malformed）。
func IsBindingRequest(b []byte) bool {
	return len(b) >= headerSize &&
		binary.BigEndian.Uint16(b[0:2]) == bindingRequest &&
		binary.BigEndian.Uint32(b[4:8]) == magicCookie
}

// validAttrs 报头之后的结构排畸（RFC 5389 数据报语义）：msgLen 与数据报实际
// 长度严格相等（UDP 数据报即完整消息，尾随字节即畸形），属性序列按 4B 对齐
// TLV 步进，越界/截断即假。属性值不解析——子集响应只依赖事务 ID 与传输层源
// 地址，走查只为排畸（T0 向量「截断属性 drop」由本闸兜住）。前置条件：调用
// 方已过 IsBindingRequest（len(b) ≥ headerSize，b[2:4] 可安全读取）。
func validAttrs(b []byte) bool {
	if headerSize+int(binary.BigEndian.Uint16(b[2:4])) != len(b) {
		return false
	}
	for off := headerSize; off < len(b); {
		if len(b)-off < 4 {
			return false
		}
		attrLen := int(binary.BigEndian.Uint16(b[off+2 : off+4]))
		off += 4 + (attrLen+3)&^3 // TLV 头 4B + 值域补齐到 4B 边界
		if off > len(b) {
			return false
		}
	}
	return true
}

// MappedAddress 构造 Binding 成功响应（0x0101）：单 XOR-MAPPED-ADDRESS 属性、
// 事务 ID 原样回带。X-Port = 端口低 16 位 ⊕ cookie 高 16 位（0x2112）；
// X-Address = IPv4 ⊕ cookie（C.12 回包口径逐字）。非 IPv4 源按 0.0.0.0 编码
// ——wired 路径由 ProcessRequest 的 IPv4 闸先拦（子集冻结 IPv4），纯函数保持
// 全值域可用、不 panic。
func MappedAddress(srcIP net.IP, srcPort int, txnID [12]byte) []byte {
	resp := make([]byte, headerSize+4+xorMappedV4ValueLen)
	binary.BigEndian.PutUint16(resp[0:2], bindingSuccess)
	binary.BigEndian.PutUint16(resp[2:4], 4+xorMappedV4ValueLen) // 消息长 = 单属性
	binary.BigEndian.PutUint32(resp[4:8], magicCookie)
	copy(resp[8:20], txnID[:])
	a := resp[headerSize:]
	binary.BigEndian.PutUint16(a[0:2], attrXORMappedAddress)
	binary.BigEndian.PutUint16(a[2:4], xorMappedV4ValueLen)
	v := a[4:]
	v[1] = 0x01 // family = IPv4（v[0] 保留字节已由 make 清零）
	// X-Port：uint16 截断即端口低 16 位，异或 cookie 高 16 位（0x2112）
	binary.BigEndian.PutUint16(v[2:4], uint16(srcPort)^uint16(magicCookie>>16))
	ip4 := srcIP.To4()
	if ip4 == nil {
		ip4 = net.IPv4zero.To4()
	}
	// cookie 逐字节展开异或：uint32 >> 非常量移位走运行时，byte() 截断取低
	// 8 位即对应字节（0x21/0x12/0xA4/0x42）
	for i := 0; i < 4; i++ {
		v[4+i] = ip4[i] ^ byte(magicCookie>>(8*(3-i)))
	}
	return resp
}
