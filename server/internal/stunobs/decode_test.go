package stunobs

// decode.go 单测（U-M2-03 T5）：BuildBindingRequest/ParseXORMappedAddress 与
// T4 编码面（ProcessRequest/MappedAddress）的全链环回——解码函数正确性以「经
// 生产处理路径回环后取回原源地址」为判据，而非自写双向对照。

import (
	"bytes"
	"crypto/rand"
	"net"
	"testing"
)

// TestParseRoundtrip 环回：随机事务 ID 与多组源地址经 BuildBindingRequest →
// ProcessRequest（生产处理路径）→ ParseXORMappedAddress 后逐字节还原。
func TestParseRoundtrip(t *testing.T) {
	addrs := []struct {
		ip   string
		port int
	}{
		{"192.168.1.10", 5000},
		{"10.0.0.1", 65535}, // 端口上界
		{"203.0.113.7", 1},  // 端口下界
		{"255.255.255.255", 3478},
	}
	for _, a := range addrs {
		var txn [12]byte
		if _, err := rand.Read(txn[:]); err != nil {
			t.Fatalf("rand txn: %v", err)
		}
		req := BuildBindingRequest(txn)
		resp, ok := ProcessRequest(req, net.ParseIP(a.ip), a.port)
		if !ok {
			t.Fatalf("%s: ProcessRequest 拒绝合法 Binding", a.ip)
		}
		ip, port, ok := ParseXORMappedAddress(resp, txn)
		if !ok {
			t.Fatalf("%s: 解析失败 resp=% x", a.ip, resp)
		}
		if port != a.port || !bytes.Equal(ip, net.ParseIP(a.ip).To4()) {
			t.Fatalf("环回失配: got %s:%d, want %s:%d", ip, port, a.ip, a.port)
		}
	}
}

// TestParseRejects 防御面：非成功响应/事务不匹配/截断/家族非 IPv4 一律
// ok=false（探针侧「该口失败」单一口径）。
func TestParseRejects(t *testing.T) {
	var txn [12]byte
	resp, ok := ProcessRequest(BuildBindingRequest(txn), net.IPv4(127, 0, 0, 1), 40000)
	if !ok {
		t.Fatal("基准响应构造失败")
	}

	// 事务 ID 篡改（异 txn 回带必须拒——防跨请求错配）
	other := txn
	other[0] ^= 0xFF
	if _, _, ok := ParseXORMappedAddress(resp, other); ok {
		t.Fatal("异事务 ID 应拒绝")
	}
	// 请求是 0x0001 而非 0x0101：响应类型闸
	if _, _, ok := ParseXORMappedAddress(BuildBindingRequest(txn), txn); ok {
		t.Fatal("Binding 请求当响应应拒绝")
	}
	// 截断报文
	for _, n := range []int{0, 8, 19, 20, 28, len(resp) - 1} {
		if _, _, ok := ParseXORMappedAddress(resp[:n], txn); ok {
			t.Fatalf("截断到 %d 字节应拒绝", n)
		}
	}
	// 非 IPv4 家族（family=0x02）：伪造 MAPPED 值域
	bad := append([]byte(nil), resp...)
	bad[len(resp)-xorMappedV4ValueLen+1] = 0x02
	if _, _, ok := ParseXORMappedAddress(bad, txn); ok {
		t.Fatal("family 非 IPv4 应拒绝")
	}
	// 无 XOR-MAPPED-ADDRESS 属性的合法 0x0101（零属性响应）
	bare := MappedAddress(net.IPv4(127, 0, 0, 1), 40000, txn)[:headerSize]
	binaryMsgLen(bare, 0)
	if _, _, ok := ParseXORMappedAddress(bare, txn); ok {
		t.Fatal("缺属性应拒绝")
	}
}

// binaryMsgLen 直改报文消息长域（测试内私有辅助，绕开未导出编码函数）。
func binaryMsgLen(b []byte, n uint16) {
	b[2] = byte(n >> 8)
	b[3] = byte(n)
}
