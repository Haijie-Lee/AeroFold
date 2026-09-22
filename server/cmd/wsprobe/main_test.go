package main

// -post-* 请求体归一纯函数单测（U-M1-04 Task 4 ②）：候选批数组包批/对象透传、
// path 可选键省略、resume 载荷缺键本地拦截。I/O 与 fatal 面不在单测范围（实录
// 链实测覆盖，Task 5）。

import (
	"encoding/json"
	"testing"
)

// TestCandidatesRequestBody -post-candidates 值归一：JSON 数组 = 候选批，包成
// {"candidates":…}（§4 端点表形状）；JSON 对象 = 整请求体透传（Q11 ipv6_enabled
// 实录链需要）；非法 JSON 报错。
func TestCandidatesRequestBody(t *testing.T) {
	body, err := candidatesRequestBody(`[{"type":"lan","ip":"192.168.1.10","port":5000,"priority":100}]`)
	if err != nil {
		t.Fatalf("array: %v", err)
	}
	m, ok := body.(map[string]any)
	if !ok {
		t.Fatalf("body type = %T, want map（包批形态）", body)
	}
	cands, ok := m["candidates"].([]any)
	if !ok || len(cands) != 1 {
		t.Fatalf("candidates = %#v, want 恰 1 条批", m["candidates"])
	}

	body, err = candidatesRequestBody(`{"candidates":[],"ipv6_enabled":false}`)
	if err != nil {
		t.Fatalf("object: %v", err)
	}
	raw, marshalErr := json.Marshal(body)
	if marshalErr != nil {
		t.Fatalf("marshal passthrough: %v", marshalErr)
	}
	if string(raw) != `{"candidates":[],"ipv6_enabled":false}` {
		t.Fatalf("passthrough = %s, want 原样透传", raw)
	}

	if _, err := candidatesRequestBody(`not-json`); err == nil {
		t.Fatal("非法 JSON 应报错")
	}
}

// TestPathRequestBody POST path 请求体组装：可选键缺省时不出现在 map（序列化
// 省略）——measured_mbps <0 与 selected_reason 空串均视为不上报。
func TestPathRequestBody(t *testing.T) {
	full := pathRequestBody("ipv6", 42.5, "fastest")
	if len(full) != 3 || full["path_type"] != "ipv6" || full["measured_mbps"] != 42.5 || full["selected_reason"] != "fastest" {
		t.Fatalf("full = %#v, want 三键齐", full)
	}
	bare := pathRequestBody("lan", -1, "")
	if len(bare) != 1 || bare["path_type"] != "lan" {
		t.Fatalf("bare = %#v, want 仅 path_type（缺省键不上报）", bare)
	}
}

// TestResumeRequestBody -post-resume 载荷校验：:2136 四键可解、file_id 缺失本地
// 先拦（服务端纯转发语义不查表，错误前移到工具侧）。
func TestResumeRequestBody(t *testing.T) {
	p, err := resumeRequestBody(`{"file_id":"file_x","contiguous_offset":123,"bitmap_ranges":[[0,7]],"verified_ok":true}`)
	if err != nil || p.FileID != "file_x" || p.ContiguousOffset != 123 || !p.VerifiedOK ||
		len(p.BitmapRanges) != 1 || p.BitmapRanges[0] != [2]uint64{0, 7} {
		t.Fatalf("p=%+v err=%v", p, err)
	}
	if _, err := resumeRequestBody(`{"contiguous_offset":1}`); err == nil {
		t.Fatal("缺 file_id 应报错（本地先拦）")
	}
	if _, err := resumeRequestBody(`{`); err == nil {
		t.Fatal("非法 JSON 应报错")
	}
}
