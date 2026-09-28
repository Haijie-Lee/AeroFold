//go:build integration

// 历史会话端点集成测试（UR-01，契约 §3.8）：需真实 PG（本地无 PG，CI integration
// job 真跑；DATABASE_URL 未设时 skip）。数据准备 = 直接 SQL 插 sessions 测试行
// （diag/tus integration 同形态）；覆盖：sender/receiver 双视角可见性与 role/peer
// 派生、非当事方行隔离、keyset 翻页不重不漏、limit 钳制 200、畸形 cursor 400、
// 未鉴权 401。复用 me_integration_test.go 的 registerAndGetToken/authedJSON。
package httpapi_test

import (
	"context"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"strings"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

var histSeq int

// histSessionID 全局唯一测试 session_id（共享 DATABASE_URL 的并行包二进制防撞——
// devices_integration_test.go nextTestIP 同源纪律）。
func histSessionID(kind string) string {
	histSeq++
	return fmt.Sprintf("sess_it_hist_%s_%d_%d", kind, time.Now().UnixNano(), histSeq)
}

// seedHistSession 直插一行 sessions 测试行（FK 依赖 devices 行——调用方先注册；
// pathType 传 nil = 列 NULL）。清理随 t.Cleanup 即时注册：在 cleanupDevice 之后
// 注册即 LIFO 先于 devices 删除执行，不撞 sessions→devices 外键。
func seedHistSession(t *testing.T, pool *store.Pool, id, sender, receiver, state string, pathType any, created time.Time, accepted, ended *time.Time) {
	t.Helper()
	ctx := context.Background()
	if _, err := pool.Exec(ctx,
		`INSERT INTO sessions (session_id, sender_device_id, receiver_device_id, key_type, state, path_type,
		                       total_bytes, transferred_bytes, created_at, accepted_at, ended_at, last_activity_at)
		 VALUES ($1, $2, $3, 'temp', $4, $5, 1000, 500, $6, $7, $8, $6)`,
		id, sender, receiver, state, pathType, created, accepted, ended); err != nil {
		t.Fatalf("seed session %s: %v", id, err)
	}
	t.Cleanup(func() {
		if _, err := pool.Exec(ctx, `DELETE FROM sessions WHERE session_id = $1`, id); err != nil {
			t.Errorf("cleanup session %s: %v", id, err)
		}
	})
}

// expectHistoryRow 单行形状与值逐字断言：恰 11 字段（plan §4 契约矩阵，多一字段
// 即失败——me_integration_test expectMeShape 同纪律）+ role/peer 派生 + 可空面。
func expectHistoryRow(t *testing.T, row map[string]any, sessionID, role, peer, state string, pathType any, acceptedNonNull, endedNonNull bool) {
	t.Helper()
	if len(row) != 11 {
		t.Errorf("row has %d fields, want exactly 11: %v", len(row), row)
	}
	if row["session_id"] != sessionID {
		t.Errorf("session_id = %v, want %v", row["session_id"], sessionID)
	}
	if row["role"] != role {
		t.Errorf("role = %v, want %v", row["role"], role)
	}
	if row["peer_device_id"] != peer {
		t.Errorf("peer_device_id = %v, want %v", row["peer_device_id"], peer)
	}
	if row["state"] != state {
		t.Errorf("state = %v, want %v", row["state"], state)
	}
	if row["path_type"] != pathType {
		t.Errorf("path_type = %v, want %v", row["path_type"], pathType)
	}
	if (row["accepted_at"] != nil) != acceptedNonNull {
		t.Errorf("accepted_at = %v, wantNonNull=%v", row["accepted_at"], acceptedNonNull)
	}
	if (row["ended_at"] != nil) != endedNonNull {
		t.Errorf("ended_at = %v, wantNonNull=%v", row["ended_at"], endedNonNull)
	}
	if _, ok := row["created_at"].(string); !ok || !strings.HasSuffix(row["created_at"].(string), "Z") {
		t.Errorf("created_at = %v, want UTC Z suffix string", row["created_at"])
	}
}

// TestHistoryPartyViewsRolesAndPagination 场景①②③⑤ + limit 非整数 400 面：
// 三设备四会话（A↔B 三行覆盖双方 sender/receiver 双角色 + B→C 一行作 A 隔离/
// B C 当事方探针）。
func TestHistoryPartyViewsRolesAndPagination(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	keyA, keyB, keyC := newDeviceKey(t), newDeviceKey(t), newDeviceKey(t)
	devA, tokA := registerAndGetToken(t, ts, keyA, "hist-a")
	t.Cleanup(func() { cleanupDevice(t, pool, devA) })
	devB, tokB := registerAndGetToken(t, ts, keyB, "hist-b")
	t.Cleanup(func() { cleanupDevice(t, pool, devB) })
	devC, tokC := registerAndGetToken(t, ts, keyC, "hist-c")
	t.Cleanup(func() { cleanupDevice(t, pool, devC) })

	// 时间序（created_at 互异，断言 DESC 序）：s1(pending, A→B) < s2(accepted,
	// B→A——A 作 receiver) < s3(completed+relay+双时间戳, A→B) < s4(pending,
	// B→C——A 非当事方不可见；B/C 仍是当事方，双视角探针)
	acc := nowAdd(-2 * time.Hour)
	ended := nowAdd(-30 * time.Minute)
	s1 := histSessionID("s1")
	seedHistSession(t, pool, s1, devA, devB, "pending", nil, nowAdd(-3*time.Hour), nil, nil)
	s2 := histSessionID("s2")
	seedHistSession(t, pool, s2, devB, devA, "accepted", nil, nowAdd(-2*time.Hour), &acc, nil)
	s3 := histSessionID("s3")
	seedHistSession(t, pool, s3, devA, devB, "completed", "relay", nowAdd(-1*time.Hour), &acc, &ended)
	s4 := histSessionID("s4")
	seedHistSession(t, pool, s4, devB, devC, "pending", nil, nowAdd(-10*time.Minute), nil, nil)

	// ① sender/receiver 双角色混合视角：A 恰见 3 行（s4 不出——谓词禁全表），
	// 序 = created_at DESC（s3,s2,s1）
	code, body := authedJSON(t, ts, http.MethodGet, "/api/v1/history", tokA, "")
	expectCode(t, code, http.StatusOK, body)
	// 信封形状：恰 items/next_cursor 双键（本端点新契约字段名）
	if _, ok := body["items"]; !ok {
		t.Fatalf("envelope missing items: %v", body)
	}
	if nc, ok := body["next_cursor"]; !ok || nc != nil {
		t.Fatalf("next_cursor = %v (present=%v), want null key (single page)", nc, ok)
	}
	items, _ := body["items"].([]any)
	if len(items) != 3 {
		t.Fatalf("A items = %d (%v), want exactly 3 (s4 must be invisible to A)", len(items), body["items"])
	}
	expectHistoryRow(t, items[0].(map[string]any), s3, "sender", devB, "completed", "relay", true, true)
	expectHistoryRow(t, items[1].(map[string]any), s2, "receiver", devB, "accepted", nil, true, false)
	expectHistoryRow(t, items[2].(map[string]any), s1, "sender", devB, "pending", nil, false, false)

	// ② 当事方全量视角：B 恰见 4 行——s4 是 B→C，B 为 sender，party 谓词双向
	// 命中（B 也是 s4 当事方）；role/peer 逐行派生，序 created_at DESC（s4 最新）
	code, body = authedJSON(t, ts, http.MethodGet, "/api/v1/history", tokB, "")
	expectCode(t, code, http.StatusOK, body)
	items, _ = body["items"].([]any)
	if len(items) != 4 {
		t.Fatalf("B items = %d, want exactly 4 (B is party to s4 as sender)", len(items))
	}
	expectHistoryRow(t, items[0].(map[string]any), s4, "sender", devC, "pending", nil, false, false)
	expectHistoryRow(t, items[1].(map[string]any), s3, "receiver", devA, "completed", "relay", true, true)
	expectHistoryRow(t, items[2].(map[string]any), s2, "sender", devA, "accepted", nil, true, false)
	expectHistoryRow(t, items[3].(map[string]any), s1, "receiver", devA, "pending", nil, false, false)

	// ② 补充：C 只见自己参与的一行（peer 派生指向 B）
	code, body = authedJSON(t, ts, http.MethodGet, "/api/v1/history", tokC, "")
	expectCode(t, code, http.StatusOK, body)
	items, _ = body["items"].([]any)
	if len(items) != 1 {
		t.Fatalf("C items = %d, want exactly 1", len(items))
	}
	expectHistoryRow(t, items[0].(map[string]any), s4, "receiver", devB, "pending", nil, false, false)

	// ③ 分页 limit=1 走 cursor 翻页：不重不漏、序 DESC、末页 next_cursor=null
	var walked []string
	cursor := ""
	for page := 0; page < 4; page++ {
		q := "?limit=1"
		if cursor != "" {
			q += "&cursor=" + url.QueryEscape(cursor)
		}
		code, body = authedJSON(t, ts, http.MethodGet, "/api/v1/history"+q, tokA, "")
		expectCode(t, code, http.StatusOK, body)
		pageItems, _ := body["items"].([]any)
		if len(pageItems) != 1 {
			t.Fatalf("page %d items = %d, want 1", page, len(pageItems))
		}
		walked = append(walked, pageItems[0].(map[string]any)["session_id"].(string))
		nc, _ := body["next_cursor"].(string)
		if nc == "" {
			break
		}
		cursor = nc
	}
	wantOrder := []string{s3, s2, s1}
	if len(walked) != len(wantOrder) {
		t.Fatalf("pagination walked %v, want exactly %v", walked, wantOrder)
	}
	for i := range wantOrder {
		if walked[i] != wantOrder[i] {
			t.Fatalf("pagination order = %v, want %v", walked, wantOrder)
		}
	}

	// ⑤ 畸形 cursor → 400 VALIDATION_FAILED "malformed cursor"（缺逗号 / 坏时间戳）
	for _, bad := range []string{"garbage", "2026-13-45T00:00:00Z," + s1, s1 + ",extra"} {
		code, body = authedJSON(t, ts, http.MethodGet, "/api/v1/history?cursor="+url.QueryEscape(bad), tokA, "")
		expectCode(t, code, http.StatusBadRequest, body)
		if body["error"] != "VALIDATION_FAILED" {
			t.Errorf("cursor %q error = %v, want VALIDATION_FAILED", bad, body["error"])
		}
		if !strings.Contains(body["message"].(string), "malformed cursor") {
			t.Errorf("cursor %q message = %v, want containing malformed cursor", bad, body["message"])
		}
	}

	// limit 非整数 → 400（allowlist 同面，plan §4）
	code, body = authedJSON(t, ts, http.MethodGet, "/api/v1/history?limit=abc", tokA, "")
	expectCode(t, code, http.StatusBadRequest, body)
	if body["message"] != "limit must be an integer" {
		t.Errorf("limit=abc message = %v, want limit must be an integer", body["message"])
	}
}

// TestHistoryLimitClampAt200 场景④：limit=999 钳制 200——generate_series 一次直插
// 201 行，首页恰 200 且 next_cursor 非空，翻页收尾 1 行无遗漏。
func TestHistoryLimitClampAt200(t *testing.T) {
	ts, pool := newIntegrationServer(t)
	keyA, keyB := newDeviceKey(t), newDeviceKey(t)
	devA, tokA := registerAndGetToken(t, ts, keyA, "hist-clamp-a")
	t.Cleanup(func() { cleanupDevice(t, pool, devA) })
	devB, _ := registerAndGetToken(t, ts, keyB, "hist-clamp-b")
	t.Cleanup(func() { cleanupDevice(t, pool, devB) })

	ctx := context.Background()
	tag := fmt.Sprintf("%d", time.Now().UnixNano())
	// 清理在 cleanupDevice 之后注册（LIFO 先跑）：按当事方清 201 行，先于 devices 删除
	t.Cleanup(func() {
		if _, err := pool.Exec(ctx,
			`DELETE FROM sessions WHERE sender_device_id = $1 OR receiver_device_id = $1`, devA); err != nil {
			t.Errorf("cleanup clamp sessions: %v", err)
		}
	})
	if _, err := pool.Exec(ctx,
		`INSERT INTO sessions (session_id, sender_device_id, receiver_device_id, key_type, state, total_bytes, created_at, last_activity_at)
		 SELECT 'sess_it_hist_clamp_' || g || '_' || $3, $1, $2, 'temp', 'pending', 0,
		        now() - (g || ' seconds')::interval, now() - (g || ' seconds')::interval
		 FROM generate_series(1, 201) g`, devA, devB, tag); err != nil {
		t.Fatalf("seed 201 sessions: %v", err)
	}

	// limit=999 → 钳制 200（超出钳制不报错，allowlist 同口径）；next_cursor 非空
	code, body := authedJSON(t, ts, http.MethodGet, "/api/v1/history?limit=999", tokA, "")
	expectCode(t, code, http.StatusOK, body)
	items, _ := body["items"].([]any)
	if len(items) != 200 {
		t.Fatalf("clamped items = %d, want exactly 200", len(items))
	}
	cursor, _ := body["next_cursor"].(string)
	if cursor == "" {
		t.Fatalf("next_cursor empty after clamped page, want non-null (1 row remains)")
	}
	code, body = authedJSON(t, ts, http.MethodGet, "/api/v1/history?limit=999&cursor="+url.QueryEscape(cursor), tokA, "")
	expectCode(t, code, http.StatusOK, body)
	items, _ = body["items"].([]any)
	if len(items) != 1 {
		t.Fatalf("tail items = %d, want exactly 1", len(items))
	}
	if body["next_cursor"] != nil {
		t.Errorf("tail next_cursor = %v, want null", body["next_cursor"])
	}
}

// TestHistoryUnauthenticated 场景⑥：无 Bearer 访问 → 401 DEVICE_AUTH_FAILED
// （路由装配 auth.Middleware 兜底，keys 判例同法）。
func TestHistoryUnauthenticated(t *testing.T) {
	ts, _ := newIntegrationServer(t)
	resp, err := ts.Client().Get(ts.URL + "/api/v1/history")
	if err != nil {
		t.Fatalf("GET: %v", err)
	}
	defer func() { _ = resp.Body.Close() }()
	if resp.StatusCode != http.StatusUnauthorized {
		t.Fatalf("status = %d, want 401", resp.StatusCode)
	}
	raw, _ := io.ReadAll(resp.Body)
	body := mustDecodeJSON(t, raw)
	if body["error"] != "DEVICE_AUTH_FAILED" {
		t.Errorf("error = %v, want DEVICE_AUTH_FAILED", body["error"])
	}
}

// nowAdd 便捷：time.Now().Add 的测试内短名（保持种子行时间序一目了然）。
func nowAdd(d time.Duration) time.Time { return time.Now().Add(d) }
