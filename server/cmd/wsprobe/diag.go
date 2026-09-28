// diag 场景编排（U-P-02 T1；KI-020 归类实验仪器）：自含单设备编排——注册 →
// challenge 换 REST JWT → POST /diag/checks 发起（Start 分支）→ 双 GET 快照钉
// in_progress 形态（nat_type/uplink null）→ POST 上报（Submit 分支）→ 末次 GET
// 钉 completed 值回显。证服务端「status 由上报驱动」链完备，为 KI-020 改判供
// 实验指针（U-M2-08 t9-diag 只发起不上报 → 恒 in_progress 即此契约形态，非缺陷；
// 双语义分叉实证 = httpapi/diag.go:183-187）。
//
// 输出面纪律（plan §4 输出行逐字）：stdout 恰五行 NAME=value（DIAG_DEVICE 用
// %.8s 截断——G3 同源口径；CHECK_ID 是资源 id 非凭据，全值）；任一断言失败后续
// 行照常打印，VERDICT=FAIL 且返回 error（main 据此 exit 1）；进度/断言失败全走
// stderr（prog，JWT 零出现）。注册/challenge/token 骨架硬失败沿用既有 fatal 面
// （同 rendezvous：编排骨架失败无 stdout 半程输出）。

package main

import (
	"bytes"
	"crypto/rand"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"io"
	"math"
	"net/http"
	"strconv"
	"time"
)

// 场景取值与 diag 专用设备命名：platform/name 钉 wsprobe-diag——prod 设备表按名
// 归类实验行，与 rendezvous 的 wsprobe 设备区分（§7 prod DB 脚印同量级可控）。
const (
	scenarioDiag   = "diag"
	diagDeviceName = "wsprobe-diag"
	diagChecksPath = "/api/v1/diag/checks"
)

// diagSettleDelay 双 GET 间隔：est_seconds=10 量级内的观察窗，证 in_progress
// 形态恒定而非瞬态侥幸；var 仅为单测提速缝合（测试置 0，生产值 3s 不变）。
var diagSettleDelay = 3 * time.Second

// diagSnapshot GET 快照的断言面投影（plan §4 快照行三判据键；mbps/nat_type 为
// *string/null 双态——服务端 diagSnapshotResponse 同形，非空即 JSON 字符串）。
type diagSnapshot struct {
	Status       string  `json:"status"`
	NATType      *string `json:"nat_type"`
	UplinkMbps   *string `json:"uplink_mbps"`
	DownlinkMbps *string `json:"downlink_mbps"`
}

// runDiag -scenario diag 入口：全序列执行 + 五行输出。返回 nil=PASS（exit 0）、
// error=FAIL（exit 1）；error 本身不含凭据，详情在 stderr 逐条断言失败行。
func runDiag(api string) error {
	c := &rvClient{api: api, http: &http.Client{Timeout: 10 * time.Second}}
	dev := c.newDevice(diagDeviceName)
	diagRegister(c, dev)
	c.authToken(dev)

	fails := 0
	failf := func(format string, args ...any) {
		fails++
		prog("diag assert FAIL: "+format, args...)
	}

	// ① 发起（Start 分支）：断言 201 + est 两常量（契约 §4.2 逐字）
	var start struct {
		CheckID    string `json:"check_id"`
		EstBytes   int64  `json:"est_bytes"`
		EstSeconds int    `json:"est_seconds"`
	}
	st, err := c.diagRest(http.MethodPost, diagChecksPath, dev.token, newUUIDv4(), map[string]any{
		"profile":        "quick",
		"peer_device_id": dev.id, // 自环：peer=自身 device_id——KI-020 复现面（t9-diag 同形态）
	}, &start)
	if err != nil {
		failf("start: %v", err)
	} else {
		if st != http.StatusCreated {
			failf("start: status=%d, want 201", st)
		}
		if start.CheckID == "" {
			failf("start: empty check_id")
		}
		if start.EstBytes != 30000000 {
			failf("start: est_bytes=%d, want 30000000", start.EstBytes)
		}
		if start.EstSeconds != 10 {
			failf("start: est_seconds=%d, want 10", start.EstSeconds)
		}
	}
	checkID := start.CheckID

	// ②③ 双 GET 钉 in_progress（status 上报驱动——未上报恒 in_progress 且
	// nat_type/uplink null；间隔取样证形态恒定非竞态侥幸）
	formOK := false
	if checkID != "" {
		formOK = diagAssertInProgress(c, dev, checkID, failf)
		time.Sleep(diagSettleDelay)
		if !diagAssertInProgress(c, dev, checkID, failf) {
			formOK = false
		}
	} else {
		failf("in_progress GETs skipped: no check_id")
	}

	// ④ 上报（Submit 分支）：新 Idempotency-Key（幂等键按请求唯一，双 POST 语义
	// 不同禁复用）+ plan §4 矩阵七键逐字 → 断言 200（独立断言进 VERDICT）
	if checkID != "" {
		st, err = c.diagRest(http.MethodPost, diagChecksPath, dev.token, newUUIDv4(), map[string]any{
			"check_id":         checkID,
			"uplink_mbps":      "12.5",
			"downlink_mbps":    "98.7",
			"nat_type":         "nat2",
			"bottleneck":       "uplink",
			"recommended_path": "relay",
			"probe_bytes":      map[string]any{"up": 15000000, "down": 15000000, "via_relay": 0},
		}, nil)
		if err != nil {
			failf("submit: %v", err)
		} else if st != http.StatusOK {
			failf("submit: status=%d, want 200", st)
		}
	} else {
		failf("submit skipped: no check_id")
	}

	// ⑤ 末次 GET：SUBMIT_COMPLETED 判据 = 末次快照三断言（plan §4 输出行逐字——
	// 上报 200 已另行断言，不并入本位）；无论上报成败都取证，快照即实验证据
	submitOK := false
	if checkID != "" {
		submitOK = diagAssertCompleted(c, dev, checkID, failf)
	} else {
		failf("final GET skipped: no check_id")
	}

	verdict := "FAIL"
	if fails == 0 {
		verdict = "PASS"
	}
	// stdout 恰五行 NAME=value（eval 消费面；进度/断言失败全在 stderr）
	fmt.Printf("DIAG_DEVICE=%.8s\n", dev.id)
	fmt.Printf("CHECK_ID=%s\n", checkID)
	fmt.Printf("FORM_IN_PROGRESS=%d\n", b2i(formOK))
	fmt.Printf("SUBMIT_COMPLETED=%d\n", b2i(submitOK))
	fmt.Printf("VERDICT=%s\n", verdict)
	prog("diag done verdict=%s asserts_failed=%d", verdict, fails)
	if fails > 0 {
		return fmt.Errorf("diag verdict=FAIL (%d assertion failure(s))", fails)
	}
	return nil
}

// diagAssertInProgress 单次快照断言 in_progress 形态：status=in_progress 且
// nat_type/uplink null（KI-020 判据——未上报恒此形态，三次事故同因的复现面）。
func diagAssertInProgress(c *rvClient, d *rvDevice, checkID string, failf func(string, ...any)) bool {
	snap, err := diagGetSnapshot(c, d, checkID)
	if err != nil {
		failf("snapshot: %v", err)
		return false
	}
	ok := true
	if snap.Status != "in_progress" {
		failf("snapshot: status=%q, want in_progress", snap.Status)
		ok = false
	}
	if snap.NATType != nil {
		failf("snapshot: nat_type=%q, want null", *snap.NATType)
		ok = false
	}
	if snap.UplinkMbps != nil {
		failf("snapshot: uplink_mbps=%q, want null", *snap.UplinkMbps)
		ok = false
	}
	return ok
}

// diagAssertCompleted 末次快照断言 completed 值回显：status/nat_type 字面等值 +
// uplink 数值 ParseFloat 容差 ±0.01——NUMERIC ::text 读回形态不定（"12.5"/"12.50"），
// 字符串硬等会假阴（plan §7）。
func diagAssertCompleted(c *rvClient, d *rvDevice, checkID string, failf func(string, ...any)) bool {
	snap, err := diagGetSnapshot(c, d, checkID)
	if err != nil {
		failf("snapshot: %v", err)
		return false
	}
	ok := true
	if snap.Status != "completed" {
		failf("snapshot: status=%q, want completed", snap.Status)
		ok = false
	}
	if snap.NATType == nil {
		failf("snapshot: nat_type=null, want nat2")
		ok = false
	} else if *snap.NATType != "nat2" {
		failf("snapshot: nat_type=%q, want nat2", *snap.NATType)
		ok = false
	}
	if snap.UplinkMbps == nil {
		failf("snapshot: uplink_mbps=null, want ≈12.5")
		ok = false
	} else if v, perr := strconv.ParseFloat(*snap.UplinkMbps, 64); perr != nil || math.Abs(v-12.5) > 0.01 {
		failf("snapshot: uplink_mbps=%q, want ≈12.5 (±0.01)", *snap.UplinkMbps)
		ok = false
	}
	return ok
}

// diagGetSnapshot GET /diag/checks/{id} 快照（Bearer 设备专属 + 200 精确断言）。
func diagGetSnapshot(c *rvClient, d *rvDevice, checkID string) (diagSnapshot, error) {
	var s diagSnapshot
	st, err := c.diagRest(http.MethodGet, diagChecksPath+"/"+checkID, d.token, "", nil, &s)
	if err != nil {
		return s, err
	}
	if st != http.StatusOK {
		return s, fmt.Errorf("status=%d, want 200", st)
	}
	return s, nil
}

// diagRegister POST /api/v1/devices/register（镜像 rvClient.register，唯一差分 =
// platform/name 钉 wsprobe-diag）；硬失败沿用 fatal——五行前的骨架失败同
// rendezvous 无 stdout 半程输出。
func diagRegister(c *rvClient, d *rvDevice) {
	var out struct {
		DeviceID string `json:"device_id"`
	}
	c.rest(http.MethodPost, "/api/v1/devices/register", "", map[string]any{
		"public_key": base64.StdEncoding.EncodeToString(d.pub),
		"platform":   diagDeviceName,
		"name":       diagDeviceName,
	}, &out)
	if out.DeviceID == "" {
		fatal("register %s: empty device_id", diagDeviceName)
	}
	d.id = out.DeviceID
	prog("registered %s device_id=%s", diagDeviceName, d.id)
}

// diagRest fail-soft REST 单发（镜像 rvClient.rest 的构造，两处差分）：① 支持
// Idempotency-Key 头；② 传输/非 2xx/解码错误上交 (status, error) 而非 fatal——
// diag 断言面要求「失败也打满五行 + VERDICT=FAIL」，fatal 语义只留给注册/token
// 骨架。回传 status 供 201/200 精确断言（rvClient.rest 不回传且恒 fatal）。
func (c *rvClient) diagRest(method, path, token, idemKey string, body, out any) (int, error) {
	var rd io.Reader
	if body != nil {
		buf, err := json.Marshal(body)
		if err != nil {
			return 0, err
		}
		rd = bytes.NewReader(buf)
	}
	req, err := http.NewRequest(method, c.api+path, rd)
	if err != nil {
		return 0, err
	}
	if body != nil {
		req.Header.Set("Content-Type", "application/json")
	}
	if token != "" {
		req.Header.Set("Authorization", "Bearer "+token)
	}
	if idemKey != "" {
		req.Header.Set("Idempotency-Key", idemKey)
	}
	resp, err := c.http.Do(req)
	if err != nil {
		return 0, err
	}
	defer func() { _ = resp.Body.Close() }()
	raw, err := io.ReadAll(resp.Body)
	if err != nil {
		return resp.StatusCode, err
	}
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return resp.StatusCode, fmt.Errorf("status=%d body=%.200s", resp.StatusCode, raw)
	}
	if out != nil && json.Unmarshal(raw, out) != nil {
		return resp.StatusCode, fmt.Errorf("decode response: %.200s", raw)
	}
	return resp.StatusCode, nil
}

// newUUIDv4 crypto/rand 版 UUID v4（Idempotency-Key 用）。
func newUUIDv4() string {
	var b [16]byte
	if _, err := rand.Read(b[:]); err != nil {
		fatal("generate idempotency key: %v", err)
	}
	// RFC 4122：第 7 字节高 4 位 = 版本 4、第 9 字节高 2 位 = variant 10
	b[6] = (b[6] & 0x0f) | 0x40
	b[8] = (b[8] & 0x3f) | 0x80
	return fmt.Sprintf("%x-%x-%x-%x-%x", b[0:4], b[4:6], b[6:8], b[8:10], b[10:16])
}

// b2i 布尔→0/1（五行输出的 0|1 字面契约）。
func b2i(b bool) int {
	if b {
		return 1
	}
	return 0
}
