//go:build integration

// files 表迁移与元数据声明端点集成测试（plan Task 1 ⑦，真 PG——本地无 Docker
// 跳过属预期，CI integration job 真跑）。复用 pairFixture 全量装配（pair 组 +
// sessions 组同挂）；IP 主体策略沿用 pair 集成测试：固定 TESTNET-3 地址分桶 +
// cleanupIP 防跨运行残留。覆盖：/pair 后 files 行数与载荷逐字（fixed 直通与
// temp pending 两路径——Q8 同 Behavior）、hash_algo 默认 blake3、FK 生效正反例
// （挂起⑭）、POST files 端点落行与 400/404/409 负断言。
package httpapi_test

import (
	"context"
	"fmt"
	"net/http"
	"regexp"
	"strings"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/session"
)

// filesIDRe file_id 形态哨兵（R-M3：file_ + 22 字符 base64url）。
var filesIDRe = regexp.MustCompile(`^file_[A-Za-z0-9_-]{22}$`)

// filesItRow files 行投影（行数与载荷断言用；mime/hash 可空指针 → NULL 判定）。
type filesItRow struct {
	fileID, relPath, hashAlgo, state string
	size, transferred                int64
	mime, hash                       *string
}

// queryFiles 读会话全部 files 行（按 file_id 排序稳定断言）。
func (fx *pairFixture) queryFiles(t *testing.T, sessionID string) []filesItRow {
	t.Helper()
	rows, err := fx.pool.Query(context.Background(),
		`SELECT file_id, rel_path, size, mime, hash_algo, hash, state, transferred_bytes
		  FROM files WHERE session_id = $1 ORDER BY file_id`, sessionID)
	if err != nil {
		t.Fatalf("query files: %v", err)
	}
	defer rows.Close()
	var out []filesItRow
	for rows.Next() {
		var r filesItRow
		if err := rows.Scan(&r.fileID, &r.relPath, &r.size, &r.mime, &r.hashAlgo, &r.hash, &r.state, &r.transferred); err != nil {
			t.Fatalf("scan files row: %v", err)
		}
		out = append(out, r)
	}
	if err := rows.Err(); err != nil {
		t.Fatalf("files rows: %v", err)
	}
	return out
}

// expectFilesDefaults files 行默认列断言（Q8 逐字段：hash_algo=blake3、
// state=pending、transferred_bytes=0、mime=NULL）。
func expectFilesDefaults(t *testing.T, relPath string, r filesItRow) {
	t.Helper()
	if r.hashAlgo != "blake3" {
		t.Errorf("file %q hash_algo = %q, want blake3 (Q8 默认)", relPath, r.hashAlgo)
	}
	if r.state != "pending" {
		t.Errorf("file %q state = %q, want pending", relPath, r.state)
	}
	if r.transferred != 0 {
		t.Errorf("file %q transferred_bytes = %d, want 0", relPath, r.transferred)
	}
	if r.mime != nil {
		t.Errorf("file %q mime = %v, want NULL (请求体无 mime)", relPath, *r.mime)
	}
	if !filesIDRe.MatchString(r.fileID) {
		t.Errorf("file_id = %q, want file_+22 base64url", r.fileID)
	}
}

// TestPairFixedDirectCreatesFilesRows brief ⑦-1：fixed 白名单直通路径（accepted）
// /pair 后 files 行数与载荷逐字 + Q8 默认列全断言（两路径同 Behavior 之直通面）。
func TestPairFixedDirectCreatesFilesRows(t *testing.T) {
	fx := newPairServer(t)
	sender := fx.registerDevice("files-direct-sender")
	receiver := fx.registerDevice("files-direct-receiver")
	created := createKey(t, fx.ts, receiver.token, `{"type":"fixed"}`)
	plain := created["plaintext"].(string)
	fx.allow(receiver, sender)
	const ip = "203.0.113.90"
	fx.cleanupIP(ip)

	conn := fx.connectWS(receiver)
	frames := collectFrames(t, conn)

	code, raw := fx.pairPost(sender, "/api/v1/pair", ip, map[string]any{
		"key": plain, "device_id": sender.id,
		"files": pairFiles([3]any{"report.pdf", 1234, "h1"}, [3]any{"v.mp4", 8, "h2"}),
	})
	if code != http.StatusOK {
		t.Fatalf("status = %d, want 200 (body: %s)", code, raw)
	}
	sid := mustDecodeJSON(t, raw)["session_id"].(string)
	if env := fx.nextFrame(frames); env.Type != "transfer.incoming" {
		t.Fatalf("type = %q, want transfer.incoming", env.Type)
	}

	rows := fx.queryFiles(t, sid)
	if len(rows) != 2 {
		t.Fatalf("files rows = %d, want 2", len(rows))
	}
	byPath := map[string]filesItRow{}
	for _, r := range rows {
		byPath[r.relPath] = r
	}
	for _, want := range []struct {
		relPath string
		size    int64
		hash    string
	}{{"report.pdf", 1234, "h1"}, {"v.mp4", 8, "h2"}} {
		r, ok := byPath[want.relPath]
		if !ok {
			t.Fatalf("files row for %q missing: %+v", want.relPath, rows)
		}
		if r.size != want.size || r.hash == nil || *r.hash != want.hash {
			t.Errorf("file %q = (size=%d hash=%v), want (%d %s)", want.relPath, r.size, r.hash, want.size, want.hash)
		}
		expectFilesDefaults(t, want.relPath, r)
	}
}

// TestPairTempPendingCreatesFilesRows brief ⑦-1：temp pending 路径同 Behavior +
// hash 显式空串 → NULL（「请求未携带」与「空哈希」同语义，列可空）。
func TestPairTempPendingCreatesFilesRows(t *testing.T) {
	fx := newPairServer(t)
	sender := fx.registerDevice("files-temp-sender")
	receiver := fx.registerDevice("files-temp-receiver")
	created := createKey(t, fx.ts, receiver.token, `{"type":"temp","ttl_seconds":600}`)
	plain := created["plaintext"].(string)
	fx.setOnline(receiver.id)
	const ip = "203.0.113.91"
	fx.cleanupIP(ip)

	code, raw := fx.pairPost(sender, "/api/v1/pair", ip, map[string]any{
		"key": plain, "device_id": sender.id,
		"files": pairFiles([3]any{"a.bin", 5, ""}),
	})
	if code != http.StatusOK {
		t.Fatalf("status = %d, want 200 (body: %s)", code, raw)
	}
	resp := mustDecodeJSON(t, raw)
	if resp["state"] != "pending" {
		t.Fatalf("state = %v, want pending (%v)", resp["state"], resp)
	}
	sid := resp["session_id"].(string)

	rows := fx.queryFiles(t, sid)
	if len(rows) != 1 {
		t.Fatalf("files rows = %d, want 1", len(rows))
	}
	r := rows[0]
	if r.relPath != "a.bin" || r.size != 5 {
		t.Fatalf("file = (%q,%d), want (a.bin,5)", r.relPath, r.size)
	}
	if r.hash != nil {
		t.Fatalf("hash = %v, want NULL (空串归一)", *r.hash)
	}
	expectFilesDefaults(t, r.relPath, r)
}

// TestFilesForeignKeyEnforced brief ⑦-2（挂起⑭）：transfer_events 插合法 file_id
// 成功、野 file_id 被 FK 拒绝、删除 files 行 → 事件行 file_id 置 NULL
// （ON DELETE SET NULL 声明动作生效）。
func TestFilesForeignKeyEnforced(t *testing.T) {
	fx := newPairServer(t)
	sender := fx.registerDevice("files-fk-sender")
	receiver := fx.registerDevice("files-fk-receiver")
	created := createKey(t, fx.ts, receiver.token, `{"type":"temp","ttl_seconds":600}`)
	plain := created["plaintext"].(string)
	fx.setOnline(receiver.id)
	const ip = "203.0.113.92"
	fx.cleanupIP(ip)

	code, raw := fx.pairPost(sender, "/api/v1/pair", ip, map[string]any{
		"key": plain, "device_id": sender.id,
		"files": pairFiles([3]any{"a.bin", 5, "h"}),
	})
	if code != http.StatusOK {
		t.Fatalf("pair status = %d (%s)", code, raw)
	}
	sid := mustDecodeJSON(t, raw)["session_id"].(string)
	rows := fx.queryFiles(t, sid)
	if len(rows) != 1 {
		t.Fatalf("files rows = %d, want 1", len(rows))
	}
	fileID := rows[0].fileID

	// 正例：合法 file_id 插入 transfer_events 成功
	if _, err := fx.pool.Exec(context.Background(),
		`INSERT INTO transfer_events (session_id, file_id, type) VALUES ($1, $2, 'it.probe')`, sid, fileID); err != nil {
		t.Fatalf("insert transfer_events with legal file_id: %v", err)
	}
	// 反例：野 file_id 被 FK 拒绝（file_ 前缀合法形态但查无行）
	if _, err := fx.pool.Exec(context.Background(),
		`INSERT INTO transfer_events (session_id, file_id, type) VALUES ($1, $2, 'it.probe')`,
		sid, "file_zzzzzzzzzzzzzzzzzzzzzz"); err == nil {
		t.Fatal("wild file_id accepted, want FK violation (挂起⑭)")
	}
	// SET NULL：删除 files 行 → 事件行 file_id 置 NULL（probe 行随会话级联清理）
	if _, err := fx.pool.Exec(context.Background(), `DELETE FROM files WHERE file_id = $1`, fileID); err != nil {
		t.Fatalf("delete file row: %v", err)
	}
	var evFileID *string
	if err := fx.pool.QueryRow(context.Background(),
		`SELECT file_id FROM transfer_events WHERE session_id = $1 AND type = 'it.probe'`, sid).Scan(&evFileID); err != nil {
		t.Fatalf("event row: %v", err)
	}
	if evFileID != nil {
		t.Fatalf("event file_id = %v, want NULL after files row delete (ON DELETE SET NULL)", *evFileID)
	}
}

// TestSessionFilesUpsertEndpoint brief ⑦-3：POST /sessions/{id}/files 落行 +
// 200 {}；越界与字段违规 400 VALIDATION_FAILED details.fields=["files"] 且不落行；
// 非当事方 404；门槛外（pending）409；门槛内 transferring 仍 200。
func TestSessionFilesUpsertEndpoint(t *testing.T) {
	fx := newPairServer(t)
	sender := fx.registerDevice("files-up-sender")
	receiver := fx.registerDevice("files-up-receiver")
	stranger := fx.registerDevice("files-up-stranger")
	created := createKey(t, fx.ts, receiver.token, `{"type":"fixed"}`)
	plain := created["plaintext"].(string)
	fx.allow(receiver, sender)
	const ip = "203.0.113.93"
	fx.cleanupIP(ip)

	conn := fx.connectWS(receiver)
	frames := collectFrames(t, conn)
	code, raw := fx.pairPost(sender, "/api/v1/pair", ip, map[string]any{
		"key": plain, "device_id": sender.id,
		"files": pairFiles([3]any{"seed.bin", 3, "seed"}),
	})
	if code != http.StatusOK {
		t.Fatalf("pair status = %d (%s)", code, raw)
	}
	sid := mustDecodeJSON(t, raw)["session_id"].(string)
	if env := fx.nextFrame(frames); env.Type != "transfer.incoming" {
		t.Fatalf("type = %q, want transfer.incoming", env.Type)
	}

	path := "/api/v1/sessions/" + sid + "/files"
	before := len(fx.queryFiles(t, sid))

	// 正例：accepted 门槛内声明 1 条 → 200 恰 {}（REVISION A7 响应形状）+ 载荷逐字
	code, raw = fx.pairPost(sender, path, ip, map[string]any{
		"files": []map[string]any{{"rel_path": "declared.txt", "size": 42, "hash": "dh"}},
	})
	if code != http.StatusOK {
		t.Fatalf("post files = %d (%s)", code, raw)
	}
	if body := mustDecodeJSON(t, raw); len(body) != 0 {
		t.Fatalf("post files body = %v, want {}", body)
	}
	rows := fx.queryFiles(t, sid)
	if len(rows) != before+1 {
		t.Fatalf("files rows %d -> %d, want +1", before, len(rows))
	}
	var declared *filesItRow
	for i := range rows {
		if rows[i].relPath == "declared.txt" {
			declared = &rows[i]
		}
	}
	if declared == nil {
		t.Fatalf("declared.txt row missing: %+v", rows)
	}
	if declared.size != 42 || declared.hash == nil || *declared.hash != "dh" {
		t.Fatalf("declared row = (size=%d hash=%v), want (42 dh)", declared.size, declared.hash)
	}
	expectFilesDefaults(t, declared.relPath, *declared)

	// 重复 rel_path 允许（REVISION A7 plain INSERT 语义）
	code, raw = fx.pairPost(sender, path, ip, map[string]any{
		"files": []map[string]any{{"rel_path": "declared.txt", "size": 7}},
	})
	if code != http.StatusOK {
		t.Fatalf("duplicate rel_path post = %d (%s), want 200", code, raw)
	}
	if got := len(fx.queryFiles(t, sid)); got != before+2 {
		t.Fatalf("files rows after duplicate = %d, want %d (重复 rel_path 允许)", got, before+2)
	}

	// 越界负断言：0 条与 10 条 → 400 VALIDATION_FAILED + details.fields 含 files
	ten := make([]map[string]any, 0, 10)
	for i := 0; i < 10; i++ {
		ten = append(ten, map[string]any{"rel_path": fmt.Sprintf("f%d", i), "size": 1})
	}
	for name, files := range map[string][]map[string]any{"zero files": {}, "ten files": ten} {
		code, raw = fx.pairPost(sender, path, ip, map[string]any{"files": files})
		if code != http.StatusBadRequest {
			t.Fatalf("%s = %d, want 400 (%s)", name, code, raw)
		}
		b := mustDecodeJSON(t, raw)
		if b["error"] != "VALIDATION_FAILED" {
			t.Fatalf("%s error = %v, want VALIDATION_FAILED", name, b["error"])
		}
		details, _ := b["details"].(map[string]any)
		fields, _ := details["fields"].([]any)
		found := false
		for _, f := range fields {
			if f == "files" {
				found = true
			}
		}
		if !found {
			t.Fatalf("%s details.fields = %v, want contain files", name, details["fields"])
		}
	}
	// 字段校验对齐 validatePairFiles 口径：空 rel_path / 1025 字符 / size=0 → 400
	for name, files := range map[string][]map[string]any{
		"empty rel_path": {{"rel_path": "", "size": 1}},
		"long rel_path":  {{"rel_path": strings.Repeat("x", 1025), "size": 1}},
		"zero size":      {{"rel_path": "a", "size": 0}},
	} {
		code, raw = fx.pairPost(sender, path, ip, map[string]any{"files": files})
		if code != http.StatusBadRequest || mustDecodeJSON(t, raw)["error"] != "VALIDATION_FAILED" {
			t.Fatalf("%s = %d %v, want 400 VALIDATION_FAILED (%s)", name, code, mustDecodeJSON(t, raw)["error"], raw)
		}
	}
	// 成对断言：400 族不落行（校验先于 INSERT，R-I3 同判）
	if got := len(fx.queryFiles(t, sid)); got != before+2 {
		t.Fatalf("files rows after 400s = %d, want %d (400 不得落行)", got, before+2)
	}

	// 非当事方 → 404 SESSION_NOT_FOUND（不泄露存在性）
	code, raw = fx.pairPost(stranger, path, ip, map[string]any{
		"files": []map[string]any{{"rel_path": "a", "size": 1}},
	})
	if code != http.StatusNotFound {
		t.Fatalf("stranger post = %d, want 404 (%s)", code, raw)
	}
	if got := mustDecodeJSON(t, raw)["error"]; got != "SESSION_NOT_FOUND" {
		t.Fatalf("error = %v, want SESSION_NOT_FOUND", got)
	}

	// 门槛内 transferring：直调边表 accepted→connecting→transferring（POST path
	// 属 Task 3 交付面）后声明仍 200
	svc := &session.Service{DB: fx.pool}
	now := time.Now().UTC()
	if _, err := svc.Transition(context.Background(), sid, session.StateAccepted, session.StateConnecting, "", "", now); err != nil {
		t.Fatalf("accepted->connecting: %v", err)
	}
	if _, err := svc.Transition(context.Background(), sid, session.StateConnecting, session.StateTransferring, "", "", now); err != nil {
		t.Fatalf("connecting->transferring: %v", err)
	}
	code, raw = fx.pairPost(sender, path, ip, map[string]any{
		"files": []map[string]any{{"rel_path": "transferring.txt", "size": 9}},
	})
	if code != http.StatusOK {
		t.Fatalf("transferring post = %d (%s), want 200 (门槛内)", code, raw)
	}

	// 门槛外 pending：temp 密钥新会话 → 409 SESSION_STATE_CONFLICT
	temp := createKey(t, fx.ts, receiver.token, `{"type":"temp","ttl_seconds":600}`)
	fx.setOnline(receiver.id)
	code, raw = fx.pairPost(sender, "/api/v1/pair", ip, map[string]any{
		"key": temp["plaintext"].(string), "device_id": sender.id,
		"files": pairFiles([3]any{"p.txt", 1, "h"}),
	})
	if code != http.StatusOK {
		t.Fatalf("pending pair = %d (%s)", code, raw)
	}
	pendingSID := mustDecodeJSON(t, raw)["session_id"].(string)
	code, raw = fx.pairPost(sender, "/api/v1/sessions/"+pendingSID+"/files", ip, map[string]any{
		"files": []map[string]any{{"rel_path": "a", "size": 1}},
	})
	if code != http.StatusConflict {
		t.Fatalf("pending post = %d, want 409 (%s)", code, raw)
	}
	if got := mustDecodeJSON(t, raw)["error"]; got != "SESSION_STATE_CONFLICT" {
		t.Fatalf("error = %v, want SESSION_STATE_CONFLICT", got)
	}
}
