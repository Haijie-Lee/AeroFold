//go:build integration

// tus 四端点 + diag 三端点集成测试（U-M1-05 Task 3 ⑦，真 PG + 真 Redis；本地无服务
// 跳过属预期，CI integration job 真跑）。复用 sessFixture 全量装配（tus/diag 两组随
// Config.Diag/Tus 注入挂载）与 candidates 集成测试助手（sessTransition/sessResetIPBucket）。
// 断言面（brief ⑦ 逐项）：七端点无 token 全 401 矩阵 + Q3 downloads 不挂载；Create→
// Patch→Head→DELETE→复创全链（复创后 HEAD offset==0——Q13 重置）；对账负例（错 offset
// 409 UPLOAD_OFFSET_MISMATCH / 超 size 413 / receiver PATCH 404）；diag 发起→上报→查询
// （in_progress→completed 两态）/ policy 四键逐字 / 配额 429（SQL seed 近限额行）/
// IP Check 429（20 次打满）。
package httpapi

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"regexp"
	"strings"
	"testing"

	"github.com/Haijie-Lee/AeroFold/server/internal/diag"
	"github.com/Haijie-Lee/AeroFold/server/internal/ratelimit"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
)

// uplIDRe upload_id 形态哨兵（R-ID-FORM：upl_ + 22 字符 base64url）。
var uplIDRe = regexp.MustCompile(`^upl_[A-Za-z0-9_-]{22}$`)

// tdRaw 自定义头 + 原始 body 的任意方法请求（PATCH 二进制体 / HEAD 头直读 /
// 缺 Content-Type 负例——sessAuthed 的 JSON 形态覆盖不了这三面）。token 空串 =
// 不带 Authorization 头（401 矩阵腿）。
func (fx *sessFixture) tdRaw(method, path, token string, headers map[string]string, body []byte) (int, http.Header, []byte) {
	t := fx.t
	var rd io.Reader
	if body != nil {
		rd = strings.NewReader(string(body))
	}
	req, err := http.NewRequest(method, fx.ts.URL+path, rd)
	if err != nil {
		t.Fatalf("NewRequest %s %s: %v", method, path, err)
	}
	if token != "" {
		req.Header.Set("Authorization", "Bearer "+token)
	}
	req.Header.Set("X-Forwarded-For", fx.ip)
	for k, v := range headers {
		req.Header.Set(k, v)
	}
	resp, err := fx.ts.Client().Do(req)
	if err != nil {
		t.Fatalf("%s %s: %v", method, path, err)
	}
	defer func() { _ = resp.Body.Close() }()
	raw, err := io.ReadAll(resp.Body)
	if err != nil {
		t.Fatalf("%s %s read body: %v", method, path, err)
	}
	return resp.StatusCode, resp.Header, raw
}

// tdJSON JSON 体便捷版（Content-Type application/json 自动带）。
func (fx *sessFixture) tdJSON(method, path, token string, body any) (int, http.Header, []byte) {
	t := fx.t
	raw, err := json.Marshal(body)
	if err != nil {
		t.Fatalf("marshal: %v", err)
	}
	return fx.tdRaw(method, path, token, map[string]string{"Content-Type": "application/json"}, raw)
}

// tdCreateUpload Create 便捷版：JSON 体 + Upload-Length 头（withHeader=false 造缺头
// 400 腿）。
func (fx *sessFixture) tdCreateUpload(token, sid, fileID, length string, withHeader bool) (int, http.Header, []byte) {
	hdrs := map[string]string{}
	if withHeader {
		hdrs["Upload-Length"] = length
	}
	body, err := json.Marshal(map[string]any{"session_id": sid, "file_id": fileID})
	if err != nil {
		fx.t.Fatalf("marshal create body: %v", err)
	}
	return fx.tdRaw(http.MethodPost, "/api/v1/uploads", token, hdrs, body)
}

// tdCleanupLinkChecks link_checks 清理注册（LIFO：先于 register 的 devices 清理跑，
// 否则 device_id FK 撞 23503——diag_integration_test itDevice 判例同因）。
func tdCleanupLinkChecks(t *testing.T, fx *sessFixture, deviceIDs ...string) {
	t.Helper()
	ctx := context.Background()
	t.Cleanup(func() {
		for _, id := range deviceIDs {
			if _, err := fx.pool.Exec(ctx,
				`DELETE FROM link_checks WHERE device_id = $1 OR peer_device_id = $1`, id); err != nil {
				t.Errorf("cleanup link_checks %s: %v", id, err)
			}
		}
	})
}

// tdTransferringFile 造数前置链（brief ⑦：devices→JWT→session+files 全走端点）：
// temp 密钥 → receiver 在线 → /pair（files 1 行 size 10——sessPairPending 定数）→
// accept → connecting → transferring；返回 (session_id, file_id, size)。
func tdTransferringFile(t *testing.T, fx *sessFixture, sender, receiver sessDevice) (string, string, int64) {
	t.Helper()
	plain, _ := fx.sessCreateKey(receiver)
	fx.sessConnect(receiver)
	sid := sessAcceptPair(t, fx, sender, receiver, plain)
	sessTransition(t, fx, sid, session.StateAccepted, session.StateConnecting)
	sessTransition(t, fx, sid, session.StateConnecting, session.StateTransferring)
	var fileID string
	var size int64
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT file_id, size FROM files WHERE session_id = $1 ORDER BY file_id LIMIT 1`, sid).
		Scan(&fileID, &size); err != nil {
		t.Fatalf("file row %s: %v", sid, err)
	}
	return sid, fileID, size
}

// tdSessionFileID 读会话首个文件 id。
func tdSessionFileID(t *testing.T, fx *sessFixture, sid string) string {
	t.Helper()
	var fileID string
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT file_id FROM files WHERE session_id = $1 ORDER BY file_id LIMIT 1`, sid).Scan(&fileID); err != nil {
		t.Fatalf("file row %s: %v", sid, err)
	}
	return fileID
}

// TestTusDiagSevenEndpoints401Matrix R7 全组 auth 面：七端点无 token 全 401；
// Q3 裁定 GET /downloads M1 不挂载 → 带 token 亦 chi 默认 404。
func TestTusDiagSevenEndpoints401Matrix(t *testing.T) {
	fx := newSessFixture(t)
	for _, tc := range []struct{ name, method, path string }{
		{"create", http.MethodPost, "/api/v1/uploads"},
		{"patch", http.MethodPatch, "/api/v1/uploads/upl_AAAAAAAAAAAAAAAAAAAAAA"},
		{"head", http.MethodHead, "/api/v1/uploads/upl_AAAAAAAAAAAAAAAAAAAAAA"},
		{"delete", http.MethodDelete, "/api/v1/uploads/upl_AAAAAAAAAAAAAAAAAAAAAA"},
		{"diag post", http.MethodPost, "/api/v1/diag/checks"},
		{"diag get", http.MethodGet, "/api/v1/diag/checks/00000000-0000-4000-8000-000000000000"},
		{"diag policy", http.MethodGet, "/api/v1/diag/policy"},
	} {
		code, _, raw := fx.tdRaw(tc.method, tc.path, "", nil, nil)
		if code != http.StatusUnauthorized {
			t.Fatalf("%s no-token = %d (%s), want 401", tc.name, code, raw)
		}
	}
	code, _, _ := fx.tdRaw(http.MethodGet, "/api/v1/downloads/file_x", "any-token", nil, nil)
	if code != http.StatusNotFound {
		t.Fatalf("GET /downloads = %d, want 404（Q3 不挂载）", code)
	}
}

// TestTusFullChainCreatePatchHeadDeleteRecreate brief ⑦ 全链：201 三头 → 204 推进
// （DB 计量同步）→ HEAD 四头 → DELETE 解绑 → 复创（201 新 id + HEAD offset==0——
// Q13 复创重置语义自洽）。
func TestTusFullChainCreatePatchHeadDeleteRecreate(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("tus-chain-sender")
	receiver := fx.register("tus-chain-receiver")
	sid, fileID, size := tdTransferringFile(t, fx, sender, receiver)

	// Create：201 + Location/Upload-Offset: 0/Tus-Resumable 三头逐字
	code, hdr, raw := fx.tdCreateUpload(sender.token, sid, fileID, fmt.Sprintf("%d", size), true)
	if code != http.StatusCreated {
		t.Fatalf("create = %d (%s), want 201", code, raw)
	}
	uploadID := strings.TrimPrefix(hdr.Get("Location"), "/api/v1/uploads/")
	if !uplIDRe.MatchString(uploadID) {
		t.Fatalf("upload_id = %q, want upl_+22 base64url", uploadID)
	}
	if got := hdr.Get("Upload-Offset"); got != "0" {
		t.Errorf("create Upload-Offset = %q, want 0", got)
	}
	if got := hdr.Get("Tus-Resumable"); got != "1.0.0" {
		t.Errorf("create Tus-Resumable = %q, want 1.0.0", got)
	}

	// Patch 首片 4B：204 + Upload-Offset: 4；DB 计量推进 + file.state pending→transferring 触发
	code, hdr, raw = fx.tdRaw(http.MethodPatch, "/api/v1/uploads/"+uploadID, sender.token,
		map[string]string{"Upload-Offset": "0", "Content-Type": "application/offset+octet-stream"},
		[]byte("abcd"))
	if code != http.StatusNoContent {
		t.Fatalf("patch = %d (%s), want 204", code, raw)
	}
	if got := hdr.Get("Upload-Offset"); got != "4" {
		t.Fatalf("patch Upload-Offset = %q, want 4", got)
	}
	if got := hdr.Get("Tus-Resumable"); got != "1.0.0" {
		t.Fatalf("patch Tus-Resumable = %q, want 1.0.0", got)
	}
	var tb int64
	var fstate string
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT transferred_bytes, state FROM files WHERE file_id = $1`, fileID).Scan(&tb, &fstate); err != nil {
		t.Fatalf("file row: %v", err)
	}
	if tb != 4 || fstate != "transferring" {
		t.Fatalf("file = (transferred %d, state %s), want (4, transferring——Q13 触发点)", tb, fstate)
	}

	// Head 四头逐字（http.Header 直读——Go 对 HEAD 剥 body 不剥头，§9 断言纪律）
	code, hdr, raw = fx.tdRaw(http.MethodHead, "/api/v1/uploads/"+uploadID, sender.token, nil, nil)
	if code != http.StatusOK {
		t.Fatalf("head = %d, want 200", code)
	}
	if len(raw) != 0 {
		t.Errorf("head body = %q, want empty", raw)
	}
	for k, want := range map[string]string{
		"Upload-Offset":           "4",
		"Upload-Length":           fmt.Sprintf("%d", size),
		"Upload-Offset-Authority": "receiver-reported",
		"Tus-Resumable":           "1.0.0",
	} {
		if got := hdr.Get(k); got != want {
			t.Errorf("head %s = %q, want %q", k, got, want)
		}
	}

	// Delete：204 + Tus-Resumable；DB upload_id 置 NULL、transferred_bytes 不清（Q13）
	code, hdr, raw = fx.tdRaw(http.MethodDelete, "/api/v1/uploads/"+uploadID, sender.token, nil, nil)
	if code != http.StatusNoContent {
		t.Fatalf("delete = %d (%s), want 204", code, raw)
	}
	if got := hdr.Get("Tus-Resumable"); got != "1.0.0" {
		t.Errorf("delete Tus-Resumable = %q, want 1.0.0", got)
	}
	var unbound bool
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT upload_id IS NULL, transferred_bytes FROM files WHERE file_id = $1`, fileID).
		Scan(&unbound, &tb); err != nil {
		t.Fatalf("file row after delete: %v", err)
	}
	if !unbound || tb != 4 {
		t.Fatalf("after delete = (unbound %v, transferred %d), want (true, 4——Q13 计量不清)", unbound, tb)
	}
	// 已 DELETE 的 upload → 404 SESSION_NOT_FOUND
	code, _, raw = fx.tdRaw(http.MethodHead, "/api/v1/uploads/"+uploadID, sender.token, nil, nil)
	if code != http.StatusNotFound {
		t.Fatalf("head after delete = %d, want 404", code)
	}

	// 复创：201 新 id；HEAD offset==0（Create 重置计量——201 Upload-Offset: 0 与库内一致）
	code, hdr, raw = fx.tdCreateUpload(sender.token, sid, fileID, fmt.Sprintf("%d", size), true)
	if code != http.StatusCreated {
		t.Fatalf("recreate = %d (%s), want 201", code, raw)
	}
	uploadID2 := strings.TrimPrefix(hdr.Get("Location"), "/api/v1/uploads/")
	if uploadID2 == uploadID {
		t.Fatalf("recreate id = %q, want fresh id", uploadID2)
	}
	code, hdr, _ = fx.tdRaw(http.MethodHead, "/api/v1/uploads/"+uploadID2, sender.token, nil, nil)
	if code != http.StatusOK || hdr.Get("Upload-Offset") != "0" {
		t.Fatalf("head after recreate = (%d, offset %q), want (200, 0——Q13 重置)", code, hdr.Get("Upload-Offset"))
	}
}

// TestTusReconciliationNegatives 对账负例（brief ⑦）：错 offset 409 UPLOAD_OFFSET_
// MISMATCH；超 size 413 PAYLOAD_TOO_LARGE（累计上界，偏移不被脏推进）；receiver
// PATCH 404（sender 专属不泄露）；stranger HEAD 404；receiver Create 404；size 不
// 一致 409；pending 会话 Create 409（state 门）；缺 Upload-Length 400；Content-Type
// 不符 400。
func TestTusReconciliationNegatives(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("tus-neg-sender")
	receiver := fx.register("tus-neg-receiver")
	stranger := fx.register("tus-neg-stranger")
	sid, fileID, size := tdTransferringFile(t, fx, sender, receiver)

	create := func(dev sessDevice, s, f, length string, withHeader bool) (int, http.Header, []byte) {
		return fx.tdCreateUpload(dev.token, s, f, length, withHeader)
	}
	patch := func(dev sessDevice, up, off, ctype string, body []byte) (int, []byte) {
		code, _, raw := fx.tdRaw(http.MethodPatch, "/api/v1/uploads/"+up, dev.token,
			map[string]string{"Upload-Offset": off, "Content-Type": ctype}, body)
		return code, raw
	}

	// 缺 Upload-Length 头 → 400 VALIDATION_FAILED
	code, _, raw := create(sender, sid, fileID, "", false)
	if code != http.StatusBadRequest || sessDecode(t, raw)["error"] != "VALIDATION_FAILED" {
		t.Fatalf("create(no length) = %d (%s), want 400 VALIDATION_FAILED", code, raw)
	}
	// Create 缺 file_id → 400 VALIDATION_FAILED（§4.1 缺字段在场校验——终审修复）
	code, _, raw = create(sender, sid, "", fmt.Sprintf("%d", size), true)
	if code != http.StatusBadRequest || sessDecode(t, raw)["error"] != "VALIDATION_FAILED" {
		t.Fatalf("create(no file_id) = %d (%s), want 400 VALIDATION_FAILED", code, raw)
	}
	// 正常创建推进到 4
	code, hdr, raw := create(sender, sid, fileID, fmt.Sprintf("%d", size), true)
	if code != http.StatusCreated {
		t.Fatalf("create = %d (%s), want 201", code, raw)
	}
	up := strings.TrimPrefix(hdr.Get("Location"), "/api/v1/uploads/")
	if code, raw = patch(sender, up, "0", "application/offset+octet-stream", []byte("abcd")); code != http.StatusNoContent {
		t.Fatalf("patch1 = %d (%s), want 204", code, raw)
	}

	// 错 offset（0 ≠ 当前 4）→ 409 UPLOAD_OFFSET_MISMATCH
	code, raw = patch(sender, up, "0", "application/offset+octet-stream", []byte("abcd"))
	if code != http.StatusConflict || sessDecode(t, raw)["error"] != "UPLOAD_OFFSET_MISMATCH" {
		t.Fatalf("patch(wrong offset) = %d (%s), want 409 UPLOAD_OFFSET_MISMATCH", code, raw)
	}
	// 超 size（4+11 > 10）→ 413 PAYLOAD_TOO_LARGE；偏移不被脏推进
	code, raw = patch(sender, up, "4", "application/offset+octet-stream", make([]byte, size+1))
	if code != http.StatusRequestEntityTooLarge || sessDecode(t, raw)["error"] != "PAYLOAD_TOO_LARGE" {
		t.Fatalf("patch(over size) = %d (%s), want 413 PAYLOAD_TOO_LARGE", code, raw)
	}
	code, hdr, _ = fx.tdRaw(http.MethodHead, "/api/v1/uploads/"+up, sender.token, nil, nil)
	if code != http.StatusOK || hdr.Get("Upload-Offset") != "4" {
		t.Fatalf("head after 413 = (%d, %q), want (200, 4——413 零脏推进)", code, hdr.Get("Upload-Offset"))
	}
	// Content-Type 不符 → 400
	code, raw = patch(sender, up, "4", "application/json", []byte("x"))
	if code != http.StatusBadRequest || sessDecode(t, raw)["error"] != "VALIDATION_FAILED" {
		t.Fatalf("patch(bad ctype) = %d (%s), want 400", code, raw)
	}

	// receiver PATCH → 404（sender 专属不泄露）；stranger HEAD → 404；receiver Create → 404
	code, raw = patch(receiver, up, "4", "application/offset+octet-stream", []byte("xx"))
	if code != http.StatusNotFound || sessDecode(t, raw)["error"] != "SESSION_NOT_FOUND" {
		t.Fatalf("receiver patch = %d (%s), want 404 SESSION_NOT_FOUND", code, raw)
	}
	code, _, raw = fx.tdRaw(http.MethodHead, "/api/v1/uploads/"+up, stranger.token, nil, nil)
	if code != http.StatusNotFound {
		t.Fatalf("stranger head = %d, want 404", code)
	}
	code, _, raw = create(receiver, sid, fileID, fmt.Sprintf("%d", size), true)
	if code != http.StatusNotFound || sessDecode(t, raw)["error"] != "SESSION_NOT_FOUND" {
		t.Fatalf("receiver create = %d (%s), want 404 SESSION_NOT_FOUND", code, raw)
	}

	// size 不一致 → 409：补登 size 7 的新文件后按 length 8 创建
	if code, _, raw = fx.tdJSON(http.MethodPost, "/api/v1/sessions/"+sid+"/files", sender.token,
		map[string]any{"files": []map[string]any{{"rel_path": "b.bin", "size": 7, "hash": "h2"}}}); code != http.StatusOK {
		t.Fatalf("post files = %d (%s), want 200", code, raw)
	}
	var file2 string
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT file_id FROM files WHERE session_id = $1 AND rel_path = 'b.bin'`, sid).Scan(&file2); err != nil {
		t.Fatalf("file2 row: %v", err)
	}
	code, _, raw = create(sender, sid, file2, "8", true)
	if code != http.StatusConflict || sessDecode(t, raw)["error"] != "SESSION_STATE_CONFLICT" {
		t.Fatalf("create(size mismatch) = %d (%s), want 409 SESSION_STATE_CONFLICT", code, raw)
	}

	// pending 会话 Create → 409（Create 仅 transferring——Q10 门）
	plain2, _ := fx.sessCreateKey(receiver)
	fx.sessResetIPBucket()
	sid2 := fx.sessPairPending(sender, plain2)
	code, _, raw = create(sender, sid2, tdSessionFileID(t, fx, sid2), "10", true)
	if code != http.StatusConflict || sessDecode(t, raw)["error"] != "SESSION_STATE_CONFLICT" {
		t.Fatalf("create(pending) = %d (%s), want 409 SESSION_STATE_CONFLICT", code, raw)
	}
}

// TestDiagStartSubmitSnapshotPolicyChain brief ⑦ diag 链 + policy 四键 + 负例：
// 发起（UUIDv4 位断言 + est/need_confirm 按档）→ GET in_progress 态（可空键 null）→
// 上报 200 {} → GET completed 态（"3.50" 十进制串读回）→ 再上报 409；deep+relay
// est 翻倍 seconds 恒定；负例 fields 单点报告。
func TestDiagStartSubmitSnapshotPolicyChain(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("diag-chain-sender")
	receiver := fx.register("diag-chain-receiver")
	tdCleanupLinkChecks(t, fx, sender.id, receiver.id)

	start := func(body map[string]any) (int, []byte) {
		code, _, raw := fx.tdJSON(http.MethodPost, "/api/v1/diag/checks", sender.token, body)
		return code, raw
	}
	// 发起 quick：恰四键 + UUIDv4 位断言（0 基 s[14]=='4'、s[19] ∈ "89ab"——§9）
	code, raw := start(map[string]any{"profile": "quick", "include_relay_baseline": false,
		"peer_device_id": receiver.id})
	if code != http.StatusCreated {
		t.Fatalf("start(quick) = %d (%s), want 201", code, raw)
	}
	m := sessDecode(t, raw)
	if len(m) != 4 {
		t.Fatalf("start body = %v, want exactly 4 keys", m)
	}
	cid, _ := m["check_id"].(string)
	if len(cid) != 36 || cid[14] != '4' || !strings.ContainsRune("89ab", rune(cid[19])) {
		t.Fatalf("check_id = %q, want UUIDv4（位断言 14/19）", cid)
	}
	if m["est_bytes"] != float64(30_000_000) || m["est_seconds"] != float64(10) || m["need_confirm"] != false {
		t.Fatalf("start quick = %v, want (30000000, 10, false)", m)
	}

	// GET in_progress 态：恰九键，可空键 null（含 U-M2-04 补的 nat_type），probe 恒 0/0/0
	code, _, raw = fx.tdJSON(http.MethodGet, "/api/v1/diag/checks/"+cid, sender.token, nil)
	if code != http.StatusOK {
		t.Fatalf("get(in_progress) = %d (%s), want 200", code, raw)
	}
	m = sessDecode(t, raw)
	if len(m) != 9 || m["status"] != "in_progress" || m["uplink_mbps"] != nil ||
		m["downlink_mbps"] != nil || m["bottleneck"] != nil || m["recommended_path"] != nil ||
		m["nat_type"] != nil {
		t.Fatalf("get in_progress = %v, want 9 keys + null 可空键（含 nat_type）", m)
	}
	if m["est_seconds"] != float64(10) {
		t.Fatalf("est_seconds = %v, want 10", m["est_seconds"])
	}

	// 上报：200 恰 {}；部分字段可省（nat/cgnat 带上、path_results 带、其余省略）
	code, _, raw = fx.tdJSON(http.MethodPost, "/api/v1/diag/checks", sender.token, map[string]any{
		"check_id": cid, "nat_type": "nat2", "cgnat": true,
		"uplink_mbps": "3.5", "downlink_mbps": "12",
		"probe_bytes":  map[string]any{"up": 100, "down": 200, "via_relay": 0},
		"path_results": []any{map[string]any{"type": "lan", "priority": 1}},
		"bottleneck":   "uplink", "recommended_path": "ipv4_punch",
	})
	if code != http.StatusOK {
		t.Fatalf("submit = %d (%s), want 200", code, raw)
	}
	if got := sessDecode(t, raw); len(got) != 0 {
		t.Fatalf("submit body = %v, want {}", got)
	}

	// GET completed 态：status completed + nat_type 读回（上报带 nat2 → 快照 nat2，
	// U-M2-04 T5 第三例——GET 快照含 nat_type 断言）+ mbps 十进制串读回 + 计量落表
	code, _, raw = fx.tdJSON(http.MethodGet, "/api/v1/diag/checks/"+cid, sender.token, nil)
	if code != http.StatusOK {
		t.Fatalf("get(completed) = %d (%s), want 200", code, raw)
	}
	m = sessDecode(t, raw)
	if m["status"] != "completed" || m["nat_type"] != "nat2" || m["uplink_mbps"] != "3.50" ||
		m["downlink_mbps"] != "12.00" || m["bottleneck"] != "uplink" || m["recommended_path"] != "ipv4_punch" {
		t.Fatalf("get completed = %v, want completed/nat2/3.50/12.00/uplink/ipv4_punch", m)
	}
	pb, _ := m["probe_bytes"].(map[string]any)
	if pb == nil || pb["up"] != float64(100) || pb["down"] != float64(200) || pb["via_relay"] != float64(0) {
		t.Fatalf("probe_bytes = %v, want 100/200/0", pb)
	}

	// 已 completed 再上报 → 409 SESSION_STATE_CONFLICT
	code, raw = start(map[string]any{"check_id": cid, "bottleneck": "disk"})
	if code != http.StatusConflict || sessDecode(t, raw)["error"] != "SESSION_STATE_CONFLICT" {
		t.Fatalf("resubmit = %d (%s), want 409 SESSION_STATE_CONFLICT", code, raw)
	}

	// deep + relay 基线：est_bytes 翻倍 450000000、est_seconds 恒 30、need_confirm true（Q14）。
	// 该单不上报保持 in_progress——F2 裁定序下作字段校验 400 腿的承载行（cid 已 completed，
	// 400 类字段腿若用它必先撞 409）
	code, raw = start(map[string]any{"profile": "deep", "include_relay_baseline": true,
		"peer_device_id": receiver.id})
	if code != http.StatusCreated {
		t.Fatalf("start(deep+relay) = %d (%s), want 201", code, raw)
	}
	m = sessDecode(t, raw)
	if m["est_bytes"] != float64(450_000_000) || m["est_seconds"] != float64(30) || m["need_confirm"] != true {
		t.Fatalf("start deep+relay = %v, want (450000000, 30, true)", m)
	}
	deepCID, _ := m["check_id"].(string)

	// policy 四键逐字（§4.2 逐字四键——含 A6 补的 relay_baseline_default）
	code, _, raw = fx.tdJSON(http.MethodGet, "/api/v1/diag/policy", sender.token, nil)
	if code != http.StatusOK {
		t.Fatalf("policy = %d (%s), want 200", code, raw)
	}
	m = sessDecode(t, raw)
	if len(m) != 4 || m["default_profile"] != "quick" || m["relay_baseline_default"] != false ||
		m["relay_quota_bytes"] != float64(2_147_483_648) || m["cellular_confirm_required"] != true {
		t.Fatalf("policy = %v, want 四键逐字 (quick/false/2147483648/true)", m)
	}

	// ---- 上报/发起负例（重置 IP 桶防跨腿贴线；fields 单点报告——pathHandler 判例）。
	// 字段腿全部承载于 in_progress 的 deepCID——F2 裁定序：completed 行的字段错误
	// 先撞 409（见循环后排序腿），in_progress 行才到达 400 字段校验 ----
	fx.sessResetIPBucket()
	for _, tc := range []struct {
		name, field, wantErr string
		body                 map[string]any
	}{
		{"profile 越界", "profile", "VALIDATION_FAILED", map[string]any{"profile": "banana", "peer_device_id": receiver.id}},
		{"peer 缺失", "peer_device_id", "VALIDATION_FAILED", map[string]any{"profile": "quick"}},
		{"peer 不存在（Q16）", "peer_device_id", "VALIDATION_FAILED", map[string]any{"profile": "quick", "peer_device_id": "dev_nonexistent0000000000"}},
		{"check_id 畸形（① 恒最前）", "check_id", "VALIDATION_FAILED", map[string]any{"check_id": "not-a-uuid", "bottleneck": "disk"}},
		{"nat_type 越界", "nat_type", "VALIDATION_FAILED", map[string]any{"check_id": deepCID, "nat_type": "nat9"}},
		{"mbps 超列精度（Q15/KI-015）", "uplink_mbps", "VALIDATION_FAILED", map[string]any{"check_id": deepCID, "uplink_mbps": "999999.995"}},
		{"mbps 超上界", "uplink_mbps", "VALIDATION_FAILED", map[string]any{"check_id": deepCID, "uplink_mbps": "1000000"}},
		{"probe_bytes 负值", "probe_bytes", "VALIDATION_FAILED", map[string]any{"check_id": deepCID, "probe_bytes": map[string]any{"up": -1}}},
		{"bottleneck 越界", "bottleneck", "VALIDATION_FAILED", map[string]any{"check_id": deepCID, "bottleneck": "warp"}},
		{"recommended_path 越界", "recommended_path", "VALIDATION_FAILED", map[string]any{"check_id": deepCID, "recommended_path": "teleport"}},
	} {
		code, _, raw = fx.tdJSON(http.MethodPost, "/api/v1/diag/checks", sender.token, tc.body)
		if code != http.StatusBadRequest {
			t.Fatalf("%s = %d (%s), want 400", tc.name, code, raw)
		}
		mm := sessDecode(t, raw)
		fields, _ := mm["details"].(map[string]any)["fields"].([]any)
		if mm["error"] != tc.wantErr || len(fields) != 1 || fields[0] != tc.field {
			t.Fatalf("%s error/details = %v / %v, want %s fields=[%s]", tc.name, mm["error"], mm["details"], tc.wantErr, tc.field)
		}
	}
	// F2 排序腿：404 优先于字段 400——无主行 + 越界 nat_type → 404（不泄露校验行为）
	ghost := "00000000-0000-4000-8000-0000000000ff"
	code, raw = start(map[string]any{"check_id": ghost, "nat_type": "nat9"})
	if code != http.StatusNotFound || sessDecode(t, raw)["error"] != "SESSION_NOT_FOUND" {
		t.Fatalf("submit(ghost+bad field) = %d (%s), want 404 SESSION_NOT_FOUND（404 先于字段 400——F2）", code, raw)
	}
	// F2 排序腿：409 优先于字段 400——completed 行 + 越界 nat_type → 409
	code, raw = start(map[string]any{"check_id": cid, "nat_type": "nat9"})
	if code != http.StatusConflict || sessDecode(t, raw)["error"] != "SESSION_STATE_CONFLICT" {
		t.Fatalf("submit(completed+bad field) = %d (%s), want 409 SESSION_STATE_CONFLICT（409 先于字段 400——F2）", code, raw)
	}
	// 404 面：合法 v4 UUID 无行 → Submit 与 GET 双腿同 SESSION_NOT_FOUND（响应照写，
	// 404 不计 = 不 Record 限流——审查门 F1）
	code, raw = start(map[string]any{"check_id": ghost, "bottleneck": "disk"})
	if code != http.StatusNotFound || sessDecode(t, raw)["error"] != "SESSION_NOT_FOUND" {
		t.Fatalf("submit(ghost) = %d (%s), want 404 SESSION_NOT_FOUND", code, raw)
	}
	code, _, raw = fx.tdJSON(http.MethodGet, "/api/v1/diag/checks/"+ghost, sender.token, nil)
	if code != http.StatusNotFound || sessDecode(t, raw)["error"] != "SESSION_NOT_FOUND" {
		t.Fatalf("get(ghost) = %d (%s), want 404 SESSION_NOT_FOUND", code, raw)
	}
}

// TestDiagRelayQuota429Seeded 配额 429（brief ⑦ SQL seed 近限额行）：直插
// via_relay = quota-10 行 → 上报 10 恰边界不拒（谓词严格大于）→ 再报 1 → 429
// QUOTA_EXCEEDED 且不落表（GET 仍 in_progress）→ 不带 probe_bytes 的上报合法
// （incoming 按 0 计）。
func TestDiagRelayQuota429Seeded(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("diag-quota-sender")
	receiver := fx.register("diag-quota-receiver")
	tdCleanupLinkChecks(t, fx, sender.id, receiver.id)

	// 造数：seed 行（check_id 用合法 v4 形态常量；started_at=NOW() 落 24h 窗内）
	seedID := "00000000-0000-4000-8000-0000000000a1"
	if _, err := fx.pool.Exec(context.Background(),
		`INSERT INTO link_checks (check_id, device_id, peer_device_id, started_at, profile, probe_bytes_via_relay, path_results)
		 VALUES ($1, $2, $3, NOW(), 'quick', $4, '{}')`,
		seedID, sender.id, receiver.id, diag.RelayQuotaBytes-10); err != nil {
		t.Fatalf("seed link_checks: %v", err)
	}
	start := func() string {
		code, _, raw := fx.tdJSON(http.MethodPost, "/api/v1/diag/checks", sender.token,
			map[string]any{"profile": "quick", "peer_device_id": receiver.id})
		if code != http.StatusCreated {
			t.Fatalf("start = %d (%s), want 201", code, raw)
		}
		return sessDecode(t, raw)["check_id"].(string)
	}

	// 恰边界：sum = (quota-10) + 10 = quota → 谓词严格大于不拒 → 200
	cidA := start()
	code, _, raw := fx.tdJSON(http.MethodPost, "/api/v1/diag/checks", sender.token,
		map[string]any{"check_id": cidA, "probe_bytes": map[string]any{"via_relay": 10}})
	if code != http.StatusOK {
		t.Fatalf("submit(boundary) = %d (%s), want 200", code, raw)
	}

	// 超 1 字节：sum = quota+1 > quota → 429 QUOTA_EXCEEDED 不落表
	cidB := start()
	code, _, raw = fx.tdJSON(http.MethodPost, "/api/v1/diag/checks", sender.token,
		map[string]any{"check_id": cidB, "probe_bytes": map[string]any{"via_relay": 1}})
	if code != http.StatusTooManyRequests || sessDecode(t, raw)["error"] != "QUOTA_EXCEEDED" {
		t.Fatalf("submit(over quota) = %d (%s), want 429 QUOTA_EXCEEDED", code, raw)
	}
	code, _, raw = fx.tdJSON(http.MethodGet, "/api/v1/diag/checks/"+cidB, sender.token, nil)
	if code != http.StatusOK {
		t.Fatalf("get after 429 = %d", code)
	}
	m := sessDecode(t, raw)
	pb := m["probe_bytes"].(map[string]any)
	if m["status"] != "in_progress" || pb["via_relay"] != float64(0) {
		t.Fatalf("B after reject = (%v, via_relay %v), want (in_progress, 0——429 不落表)", m["status"], pb["via_relay"])
	}

	// 不携带 probe_bytes（incoming 0）→ 合法 200（nil 按 0 计，Q9）
	code, _, raw = fx.tdJSON(http.MethodPost, "/api/v1/diag/checks", sender.token,
		map[string]any{"check_id": cidB, "bottleneck": "disk"})
	if code != http.StatusOK {
		t.Fatalf("submit(no probe) = %d (%s), want 200", code, raw)
	}
}

// TestDiagIPCheck429AfterTwenty IP Check 429（brief ⑦ 20 次打满；ratelimit IP 维
// 全计数——400/成功同计入桶）：重置桶后 20 次 400 腿 → 第 21 次 Check 拒 → 429
// RATE_LIMITED（与 QUOTA_EXCEEDED 同码面不同 code 字面值）。
func TestDiagIPCheck429AfterTwenty(t *testing.T) {
	fx := newSessFixture(t)
	sender := fx.register("diag-ip-sender")
	receiver := fx.register("diag-ip-receiver")
	tdCleanupLinkChecks(t, fx, sender.id, receiver.id)
	fx.sessResetIPBucket()

	bad := map[string]any{"profile": "banana", "peer_device_id": receiver.id}
	for i := 0; i < ratelimit.IPLimit; i++ {
		code, _, raw := fx.tdJSON(http.MethodPost, "/api/v1/diag/checks", sender.token, bad)
		if code != http.StatusBadRequest {
			t.Fatalf("leg %d = %d (%s), want 400（全计数口径逐次入桶）", i+1, code, raw)
		}
	}
	code, _, raw := fx.tdJSON(http.MethodPost, "/api/v1/diag/checks", sender.token,
		map[string]any{"profile": "quick", "peer_device_id": receiver.id})
	if code != http.StatusTooManyRequests {
		t.Fatalf("leg 21 = %d (%s), want 429", code, raw)
	}
	m := sessDecode(t, raw)
	if m["error"] != "RATE_LIMITED" {
		t.Fatalf("error = %v, want RATE_LIMITED", m["error"])
	}
	if _, ok := m["details"].(map[string]any)["retry_after_seconds"]; !ok {
		t.Fatalf("details = %v, want retry_after_seconds", m["details"])
	}
}
