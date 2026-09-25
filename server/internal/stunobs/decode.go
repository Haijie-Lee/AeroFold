// 解码辅助（U-M2-03 T5 新增文件；T4 产物 codec.go 零改动）：Binding 请求构造
// 与 XOR-MAPPED-ADDRESS 解析两个纯函数，供 cmd/stunprobe 复用本包口径——wire
// 常量单一出处仍在本文件所在包（C.12 冻结值），探针侧禁止二次声明协议常量。

package stunobs

import (
	"bytes"
	"encoding/binary"
	"net"
)

// BuildBindingRequest 构造 Binding 请求（0x0001、msgLen 0、magic cookie、事务
// ID 原样置入）——恰 20 字节报头、零属性（观测子集的最小合法请求形态）。
func BuildBindingRequest(txnID [12]byte) []byte {
	req := make([]byte, headerSize)
	binary.BigEndian.PutUint16(req[0:2], bindingRequest)
	binary.BigEndian.PutUint32(req[4:8], magicCookie)
	copy(req[8:20], txnID[:])
	return req
}

// BuildChangePortRequest 构造携带 CHANGE-REQUEST 属性的 Binding 请求（U-M2-04
// T4 探针构造侧，§3.3 逐字）：20B 报头（msgLen=8）+ 单 CHANGE-REQUEST 属性
// （4B 值 = change-port 位）。change-IP 位不置——CHANGE-PORT-lite 口径只请求
// 换端口（单公网 IP 下换地址请求会被观测面 decline）。属性号与位掩码经包内
// 常量引用 discovery.go 单一出处（本文件头注：探针侧禁二次声明协议常量）。
func BuildChangePortRequest(txnID [12]byte) []byte {
	req := make([]byte, headerSize+4+4)
	binary.BigEndian.PutUint16(req[0:2], bindingRequest)
	binary.BigEndian.PutUint16(req[2:4], 4+4) // 消息长 = 单 CHANGE-REQUEST 属性
	binary.BigEndian.PutUint32(req[4:8], magicCookie)
	copy(req[8:20], txnID[:])
	a := req[headerSize:]
	binary.BigEndian.PutUint16(a[0:2], attrChangeRequest)
	binary.BigEndian.PutUint16(a[2:4], 4)
	// changePortFlag 为无类型常量：PutUint32 提供上下文类型，与 T0 金样值
	// 0x00000002 逐字节锚定（discovery_test.go 消费侧断言）
	binary.BigEndian.PutUint32(a[4:8], changePortFlag)
	return req
}

// ParseXORMappedAddress 解析 Binding 成功响应（0x0101）中的 XOR-MAPPED-ADDRESS
// （0x0020，IPv4）：报头类型/cookie/事务 ID 回带一致校验后按 TLV 走查属性表
// （长度域约束在 resp 边界内，防畸形响应越界读）。ok=false = 非成功响应/事务
// 不匹配/家族非 IPv4/属性缺失或截断——探针侧一律视为该口失败（不区分原因，
// 与观测面静默丢同口径）。
func ParseXORMappedAddress(resp []byte, txnID [12]byte) (ip net.IP, port int, ok bool) {
	if len(resp) < headerSize ||
		binary.BigEndian.Uint16(resp[0:2]) != bindingSuccess ||
		binary.BigEndian.Uint32(resp[4:8]) != magicCookie ||
		!bytes.Equal(resp[8:20], txnID[:]) {
		return nil, 0, false
	}
	msgLen := int(binary.BigEndian.Uint16(resp[2:4]))
	if headerSize+msgLen > len(resp) {
		return nil, 0, false
	}
	for off := headerSize; off+4 <= headerSize+msgLen; {
		attrType := binary.BigEndian.Uint16(resp[off : off+2])
		attrLen := int(binary.BigEndian.Uint16(resp[off+2 : off+4]))
		valOff := off + 4
		if valOff+attrLen > headerSize+msgLen {
			return nil, 0, false // 值域越出消息边界：畸形响应
		}
		if attrType == attrXORMappedAddress && attrLen == xorMappedV4ValueLen {
			v := resp[valOff : valOff+xorMappedV4ValueLen]
			if v[1] != 0x01 {
				return nil, 0, false // family 非 IPv4（子集冻结口径）
			}
			port = int(binary.BigEndian.Uint16(v[2:4]) ^ uint16(magicCookie>>16))
			ip = make(net.IP, 4)
			// cookie 逐字节展开异或（MappedAddress 编码侧的逆变换，同一移位口径）
			for i := 0; i < 4; i++ {
				ip[i] = v[4+i] ^ byte(magicCookie>>(8*(3-i)))
			}
			return ip, port, true
		}
		off = valOff + (attrLen+3)&^3 // TLV 头 4B + 值域补齐到 4B 边界（codec 同式）
	}
	return nil, 0, false
}
