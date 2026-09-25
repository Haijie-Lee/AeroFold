package stunobs

// discovery 单测（U-M2-04 T1；plan §4 T1「向量六条表驱动全消费 + change-port-ok
// 构造侧位掩码锚 + 普通包零回归锚」）。金样 = T0 Python struct 独立编码的
// wire/vectors/nat_discovery.json；向量读取沿用 TestBindingVectors 既有读法
// （路径解析一致，litmus D2）。手工 decline 用例以裸字面量独立构造报文——不
// 复用实现侧常量，与 T0 Python 独立编码同纪律（同一错常量无法两头同时过）。

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"net"
	"os"
	"testing"
)

// TestDiscoveryVectors T0 金样六条全量消费（V1/V2）：respond 条断言 resp 与
// response_hex 逐字节一致且 viaAlt == alt_response（缺省 false）；drop 条断言
// decline 三零（nil,false,false）且不携带 response_hex（schema 自洽）。
// change-port-ok 条另断言 BuildChangePortRequest(txn) == request_hex 逐字节
// 相等——构造侧位掩码直接锚（R1-F12）。
func TestDiscoveryVectors(t *testing.T) {
	raw, err := os.ReadFile("../../../wire/vectors/nat_discovery.json")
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
		AltResponse bool   `json:"alt_response"`
	}
	if err := json.Unmarshal(raw, &vecs); err != nil {
		t.Fatalf("解析 nat_discovery.json： %v", err)
	}
	if len(vecs) != 6 {
		t.Fatalf("向量数 %d ≠ 6（T0 冻结）", len(vecs))
	}
	for _, v := range vecs {
		req, err := hex.DecodeString(v.RequestHex)
		if err != nil {
			t.Fatalf("向量 %s request_hex 非法： %v", v.Name, err)
		}
		resp, viaAlt, ok := ProcessRequestDiscovery(req, net.ParseIP(v.SrcIP), v.SrcPort)
		switch v.Expect {
		case "respond":
			if !ok {
				t.Fatalf("向量 %s 应 respond，得 decline", v.Name)
			}
			if viaAlt != v.AltResponse {
				t.Fatalf("向量 %s viaAlt = %v, want alt_response=%v", v.Name, viaAlt, v.AltResponse)
			}
			want, err := hex.DecodeString(v.ResponseHex)
			if err != nil {
				t.Fatalf("向量 %s response_hex 非法： %v", v.Name, err)
			}
			if !bytes.Equal(resp, want) {
				t.Fatalf("向量 %s 响应 = %x, want %x", v.Name, resp, want)
			}
		case "drop":
			if ok || viaAlt || resp != nil {
				t.Fatalf("向量 %s 应 decline(nil,false,false)，得 (%x,%v,%v)", v.Name, resp, viaAlt, ok)
			}
			if v.ResponseHex != "" {
				t.Fatalf("向量 %s 为 drop 却携带 response_hex（schema 违约）", v.Name)
			}
		default:
			t.Fatalf("向量 %s expect=%q 非法（闭集 respond|drop）", v.Name, v.Expect)
		}
		// 构造侧位掩码锚：以向量请求的 txnID 经 BuildChangePortRequest 重建
		// 报文，须与 T0 Python 独立编码的 request_hex 逐字节相等（仅
		// change-port-ok——其余条非本构造函数的目标形态或刻意畸形）
		if v.Name == "change-port-ok" {
			var txn [12]byte
			copy(txn[:], req[8:20])
			if got := BuildChangePortRequest(txn); !bytes.Equal(got, req) {
				t.Fatalf("向量 %s BuildChangePortRequest = %x, want request_hex %x", v.Name, got, req)
			}
		}
	}
}

// TestDiscoveryHandmade 手工用例（plan §4 T1）：change-ip-only / 双位 →
// decline；保留位经 0x06 掩码不参与决策（R3-3——裸值非 0x02/0x06 却分别落在
// alt / decline，证明掩码先于判定）；无属性普通包与既有 ProcessRequest 输出
// 逐字节相等（零回归锚，V2）。
func TestDiscoveryHandmade(t *testing.T) {
	var txn [12]byte
	for i := range txn {
		txn[i] = byte(i + 1)
	}
	// 独立构造：裸字面量拼报文，不复用 attrChangeRequest/changeIPFlag 等实现
	// 侧常量（若实现常量错，向量侧已炸；此处再以独立值钉行为）
	mkChange := func(value uint32) []byte {
		b := make([]byte, headerSize+8)
		binary.BigEndian.PutUint16(b[0:2], 0x0001)
		binary.BigEndian.PutUint16(b[2:4], 8)
		binary.BigEndian.PutUint32(b[4:8], 0x2112A442)
		copy(b[8:20], txn[:])
		binary.BigEndian.PutUint16(b[20:22], 0x0003)
		binary.BigEndian.PutUint16(b[22:24], 4)
		binary.BigEndian.PutUint32(b[24:28], value)
		return b
	}
	src := net.IPv4(192, 0, 2, 77)
	const port = 51000
	for _, tc := range []struct {
		name    string
		value   uint32
		wantAlt bool
		wantOK  bool
	}{
		{"change-ip-only", 0x00000004, false, false},
		{"change-both-双位", 0x00000006, false, false},
		{"保留位+双位掩码后仍decline", 0x0000000E, false, false},
		{"保留位+仅port掩码后alt", 0xFFFFFFFA, true, true}, // 低 6 位 111010 → 掩 0x06 后 = 0x02
	} {
		resp, viaAlt, ok := ProcessRequestDiscovery(mkChange(tc.value), src, port)
		if ok != tc.wantOK || viaAlt != tc.wantAlt {
			t.Errorf("%s: = (viaAlt=%v, ok=%v), want (viaAlt=%v, ok=%v)", tc.name, viaAlt, ok, tc.wantAlt, tc.wantOK)
			continue
		}
		if !ok {
			if resp != nil {
				t.Errorf("%s: decline 却携带响应 %x", tc.name, resp)
			}
			continue
		}
		// alt 路径「不加不减属性」：响应须与普通响应逐字节相同（litmus B2）
		if want, _ := ProcessRequest(mkChange(tc.value), src, port); !bytes.Equal(resp, want) {
			t.Errorf("%s: alt 响应 = %x, want 普通响应 %x（逐字节）", tc.name, resp, want)
		}
	}

	// 零回归锚：无属性普通包 → ProcessRequestDiscovery 输出与既有
	// ProcessRequest 三返回值逐项相等（委托路径的回归哨兵）
	plain := BuildBindingRequest(txn)
	wantResp, wantOK := ProcessRequest(plain, src, port)
	gotResp, gotAlt, gotOK := ProcessRequestDiscovery(plain, src, port)
	if gotOK != wantOK || gotAlt {
		t.Fatalf("普通包 = (viaAlt=%v, ok=%v), want (false, ProcessRequest ok=%v)", gotAlt, gotOK, wantOK)
	}
	if !bytes.Equal(gotResp, wantResp) {
		t.Fatalf("普通包响应 = %x, want ProcessRequest 输出 %x（逐字节）", gotResp, wantResp)
	}
}
