package stunobs

// codec 单测（U-M2-03 T4；plan §4 T4「向量 ≥6 条全消费 + 畸形边界值表永不
// panic」）。金样 = T0 Python struct 独立编码的 wire/vectors/stun_binding.json；
// 本文件另写一份独立解码方向（XOR 回解还原 src_ip/src_port）——编码/解码两
// 方向互证，同一错公式无法两头同时过（plan「XOR 值以 Python 独立编码断言」
// 的 Go 侧对偶）。

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"net"
	"os"
	"testing"
)

// decodeXORMapped 从响应报文独立回解 XOR-MAPPED-ADDRESS（不复用实现侧任何
// 编码函数）：返回 (映射后 IPv4, 端口)。
func decodeXORMapped(t *testing.T, resp []byte) (net.IP, int) {
	t.Helper()
	if len(resp) != headerSize+4+xorMappedV4ValueLen {
		t.Fatalf("响应长度 %d ≠ 32", len(resp))
	}
	if got := binary.BigEndian.Uint16(resp[0:2]); got != bindingSuccess {
		t.Fatalf("响应类型 %#x ≠ %#x", got, bindingSuccess)
	}
	if got := binary.BigEndian.Uint32(resp[4:8]); got != magicCookie {
		t.Fatalf("响应 cookie = %#x ≠ %#x", got, magicCookie)
	}
	a := resp[headerSize:]
	if got := binary.BigEndian.Uint16(a[0:2]); got != attrXORMappedAddress {
		t.Fatalf("响应属性类型 %#x ≠ %#x", got, attrXORMappedAddress)
	}
	if got := binary.BigEndian.Uint16(a[2:4]); got != xorMappedV4ValueLen {
		t.Fatalf("响应属性长度 %d ≠ %d", got, xorMappedV4ValueLen)
	}
	v := a[4:]
	if v[0] != 0x00 || v[1] != 0x01 { // 保留 0x00 + family 0x01 (IPv4)
		t.Fatalf("属性保留/family = %#02x %#02x, want 00 01", v[0], v[1])
	}
	port := int(binary.BigEndian.Uint16(v[2:4]) ^ uint16(magicCookie>>16))
	ip := make(net.IP, 4)
	for i := 0; i < 4; i++ {
		// magicCookie 已带 uint32 类型（codec.go 常量注释）：byte() 运行时截断
		ip[i] = v[4+i] ^ byte(magicCookie>>(8*(3-i)))
	}
	return ip, port
}

// TestBindingVectors T0 金样全量消费（V1：向量文件在 Go 测试中被消费即活口
// ——删向量/改向量即此处炸出）。respond 两条：响应逐字节比对 + XOR 独立回解
// 还原源；drop 四条：ok=false 且不得携带 response_hex（schema 自洽）。
func TestBindingVectors(t *testing.T) {
	raw, err := os.ReadFile("../../../wire/vectors/stun_binding.json")
	if err != nil {
		t.Fatalf("读向量： %v", err)
	}
	var vecs []struct {
		Name        string `json:"name"`
		RequestHex  string `json:"request_hex"`
		SrcIP       string `json:"src_ip"`
		SrcPort     int    `json:"src_port"`
		Expect      string `json:"expect"`
		ResponseHex string `json:"response_hex"`
	}
	if err := json.Unmarshal(raw, &vecs); err != nil {
		t.Fatalf("解析 stun_binding.json： %v", err)
	}
	if len(vecs) < 6 {
		t.Fatalf("向量数 %d < 6（T0 冻结下限）", len(vecs))
	}
	for _, v := range vecs {
		req, err := hex.DecodeString(v.RequestHex)
		if err != nil {
			t.Fatalf("向量 %s request_hex 非法： %v", v.Name, err)
		}
		resp, ok := ProcessRequest(req, net.ParseIP(v.SrcIP), v.SrcPort)
		switch v.Expect {
		case "respond":
			if !ok {
				t.Fatalf("向量 %s 应 respond，得 drop", v.Name)
			}
			want, err := hex.DecodeString(v.ResponseHex)
			if err != nil {
				t.Fatalf("向量 %s response_hex 非法： %v", v.Name, err)
			}
			if !bytes.Equal(resp, want) {
				t.Fatalf("向量 %s 响应 = %x, want %x", v.Name, resp, want)
			}
			gotIP, gotPort := decodeXORMapped(t, resp)
			if !gotIP.Equal(net.ParseIP(v.SrcIP)) || gotPort != v.SrcPort {
				t.Fatalf("向量 %s 回解 %v:%d ≠ 源 %s:%d", v.Name, gotIP, gotPort, v.SrcIP, v.SrcPort)
			}
		case "drop":
			if ok {
				t.Fatalf("向量 %s 应 drop，得响应 %x", v.Name, resp)
			}
			if v.ResponseHex != "" {
				t.Fatalf("向量 %s 为 drop 却携带 response_hex（schema 违约）", v.Name)
			}
		default:
			t.Fatalf("向量 %s expect=%q 非法（闭集 respond|drop）", v.Name, v.Expect)
		}
	}
}

// TestIsBindingRequestBoundary 报头闸三条件逐边界（≥20B / 类型 0x0001 /
// cookie 0x2112A442）：永不 panic。
func TestIsBindingRequestBoundary(t *testing.T) {
	req := make([]byte, 20)
	req[0], req[1] = 0x00, 0x01
	req[4], req[5], req[6], req[7] = 0x21, 0x12, 0xA4, 0x42
	badCookie := append([]byte{}, req...)
	badCookie[4] = 0xde
	partialCookie := append([]byte{}, req...)
	partialCookie[7] = 0x43
	type0x0101 := append([]byte{}, req...)
	type0x0101[0], type0x0101[1] = 0x01, 0x01
	type0x0002 := append([]byte{}, req...)
	type0x0002[0], type0x0002[1] = 0x00, 0x02
	tail := append(append([]byte{}, req...), 0x00)

	for _, tc := range []struct {
		name string
		b    []byte
		want bool
	}{
		{"nil", nil, false},
		{"空包", []byte{}, false},
		{"19字节-差一", make([]byte, 19), false},
		{"20字节-全零", make([]byte, 20), false},
		{"20字节-合法请求", req, true},
		{"21字节-合法+尾字节（结构归validAttrs）", tail, true},
		{"类型0x0101-响应非请求", type0x0101, false},
		{"类型0x0002-非Binding", type0x0002, false},
		{"坏cookie", badCookie, false},
		{"cookie部分匹配", partialCookie, false},
	} {
		if got := IsBindingRequest(tc.b); got != tc.want {
			t.Errorf("%s: IsBindingRequest = %v, want %v", tc.name, got, tc.want)
		}
	}
}

// TestMappedAddress 构造方向 + 独立解码方向互证：X-Port/X-Address 异或还原、
// 事务 ID 原样回带。
func TestMappedAddress(t *testing.T) {
	var txn [12]byte
	for i := range txn {
		txn[i] = byte(i + 1)
	}
	resp := MappedAddress(net.IPv4(203, 0, 113, 7), 34780, txn)
	gotIP, gotPort := decodeXORMapped(t, resp)
	if !gotIP.Equal(net.IPv4(203, 0, 113, 7).To4()) || gotPort != 34780 {
		t.Fatalf("回解 %v:%d ≠ 203.0.113.7:34780", gotIP, gotPort)
	}
	if !bytes.Equal(resp[8:20], txn[:]) {
		t.Fatalf("事务 ID 未原样回带: %x ≠ %x", resp[8:20], txn[:])
	}
}

// TestMappedAddressNonIPv4 子集冻结 IPv4：非 IPv4 源按 0.0.0.0 编码、不 panic
// （wired 路径由 ProcessRequest 的 IPv4 闸先拦，此为纯函数全值域兜底）。
func TestMappedAddressNonIPv4(t *testing.T) {
	var txn [12]byte
	resp := MappedAddress(net.IPv6loopback, 1, txn)
	gotIP, gotPort := decodeXORMapped(t, resp)
	if !gotIP.Equal(net.IPv4zero.To4()) || gotPort != 1 {
		t.Fatalf("非 IPv4 源应编码 0.0.0.0:%d, got %v:%d", 1, gotIP, gotPort)
	}
}

// TestProcessRequestMalformedTable 畸形边界值表（永不 panic）+ 三闸分类：
// 报头坏 → drop（false），报头好而结构坏/非 IPv4 → false（Serve 侧归
// malformed 桶），结构完好 → 响应可独立回解到源。
func TestProcessRequestMalformedTable(t *testing.T) {
	hdr := func(msgLen uint16) []byte {
		b := make([]byte, 20)
		b[0], b[1] = 0x00, 0x01
		binary.BigEndian.PutUint16(b[2:4], msgLen)
		b[4], b[5], b[6], b[7] = 0x21, 0x12, 0xA4, 0x42
		return b
	}
	ip4 := net.IPv4(10, 0, 0, 9)
	for _, tc := range []struct {
		name   string
		b      []byte
		src    net.IP
		wantOK bool
	}{
		{"nil包", nil, ip4, false},
		{"空包", []byte{}, ip4, false},
		{"19字节", make([]byte, 19), ip4, false},
		{"纯报头无属性", hdr(0), ip4, true},
		{"零长属性结构完好", append(hdr(4), 0x00, 0x00, 0x00, 0x00), ip4, true},
		{"属性值3字节补齐4B边界", append(hdr(8), 0x00, 0x20, 0x00, 0x03, 0xaa, 0xbb, 0xcc, 0x00), ip4, true}, // 值 3B+padding 1B，msgLen=8 齐
		{"msgLen超报-截断属性", append(hdr(8), 0x00, 0x20, 0x00, 0x08), ip4, false},
		{"msgLen齐-属性len超界", append(hdr(4), 0x00, 0x20, 0xff, 0xff), ip4, false},
		{"msgLen齐-属性后残3字节", append(append(hdr(7), 0x00, 0x00, 0x00, 0x00), 0xaa, 0xbb, 0xcc), ip4, false},
		{"msgLen欠报-尾随字节", append(hdr(0), 0xaa, 0xbb, 0xcc, 0xdd), ip4, false},
		{"报头坏cookie", []byte{0x00, 0x01, 0x00, 0x00, 0xde, 0xad, 0xbe, 0xef}, ip4, false},
		{"非IPv4源", hdr(0), net.IPv6loopback, false},
	} {
		resp, ok := ProcessRequest(tc.b, tc.src, 40000)
		if ok != tc.wantOK {
			t.Errorf("%s: ProcessRequest ok = %v, want %v", tc.name, ok, tc.wantOK)
			continue
		}
		if !ok {
			continue
		}
		gotIP, gotPort := decodeXORMapped(t, resp)
		if !gotIP.Equal(tc.src.To4()) || gotPort != 40000 {
			t.Errorf("%s: 回解 %v:%d ≠ 源 %v:40000", tc.name, gotIP, gotPort, tc.src)
		}
	}
}
