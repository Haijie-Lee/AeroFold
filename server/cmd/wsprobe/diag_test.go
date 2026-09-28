package main

// diag 场景单测（U-P-02 T1）：httptest 假 server 走全序列（register → challenge
// → token → POST 发起 201 → GET in_progress ×2 → POST 上报 200 → GET completed
// 带值），断言 stdout 恰五行、VERDICT/exit 语义（runDiag 返回 error 形态）、
// Idempotency-Key 双 POST 请求形状与 G3（token 零入 stdout）；另置「快照恒
// in_progress」负例钉失败路径（五行照打 + VERDICT=FAIL + err 非 nil）。不涉网。

import (
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"strings"
	"sync"
	"testing"
)

// fakeToken 假 server 签发的假 JWT字面（非真凭据；用于断言工具把它带进
// Authorization 且不泄入 stdout）。
const fakeToken = "fake-jwt-header.fake-jwt-payload.fake-jwt-sig"

const fakeDeviceID = "d1a7c0de-0000-4000-8000-000000000042"

// fakeDiagServer diag 链最小假 server：register/challenge/token 骨架 + diag
// 双语义分叉（body 无 check_id = 发起→201、有 = 上报→200，镜像 httpapi
// diag.go:183-187）。snapOverride 非 nil 时快照恒回其值（负例缝合）。捕获
// Idempotency-Key 双值与双请求体供测试断言请求形状（plan §3 Review Focus）。
type fakeDiagServer struct {
	mu           sync.Mutex
	checkID      string
	submitted    bool
	snapOverride *diagSnapshot
	idemKeys     []string
	startBody    map[string]any
	submitBody   map[string]any
}

func newFakeDiagServer(t *testing.T, snapOverride *diagSnapshot) (*fakeDiagServer, *httptest.Server) {
	t.Helper()
	f := &fakeDiagServer{checkID: "3f2a1b4c-9d8e-4f01-a2b3-c4d5e6f70819", snapOverride: snapOverride}
	mux := http.NewServeMux()

	// 骨架三件（register 免鉴权 / challenge / token——端点径与真实面同形）
	mux.HandleFunc("POST /api/v1/devices/register", func(w http.ResponseWriter, r *http.Request) {
		writeFakeJSON(w, http.StatusOK, map[string]string{"device_id": fakeDeviceID})
	})
	mux.HandleFunc("POST /api/v1/devices/auth/challenge", func(w http.ResponseWriter, r *http.Request) {
		writeFakeJSON(w, http.StatusOK, map[string]string{"nonce": "fake-nonce-1"})
	})
	mux.HandleFunc("POST /api/v1/devices/auth/token", func(w http.ResponseWriter, r *http.Request) {
		writeFakeJSON(w, http.StatusOK, map[string]string{"device_token": fakeToken})
	})

	mux.HandleFunc("POST /api/v1/diag/checks", func(w http.ResponseWriter, r *http.Request) {
		if r.Header.Get("Authorization") != "Bearer "+fakeToken {
			writeFakeJSON(w, http.StatusUnauthorized, map[string]string{"code": "UNAUTHORIZED"})
			return
		}
		var body map[string]any
		if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
			writeFakeJSON(w, http.StatusBadRequest, map[string]string{"code": "VALIDATION_FAILED"})
			return
		}
		f.mu.Lock()
		f.idemKeys = append(f.idemKeys, r.Header.Get("Idempotency-Key"))
		f.mu.Unlock()
		if body["check_id"] == nil || body["check_id"] == "" {
			if body["profile"] != "quick" || body["peer_device_id"] == "" {
				writeFakeJSON(w, http.StatusBadRequest, map[string]string{"code": "VALIDATION_FAILED"})
				return
			}
			f.mu.Lock()
			f.startBody = body
			f.mu.Unlock()
			writeFakeJSON(w, http.StatusCreated, map[string]any{
				"check_id": f.checkID, "est_bytes": 30000000, "est_seconds": 10, "need_confirm": false,
			})
			return
		}
		f.mu.Lock()
		f.submitBody = body
		f.submitted = true
		f.mu.Unlock()
		writeFakeJSON(w, http.StatusOK, map[string]any{})
	})

	mux.HandleFunc("GET /api/v1/diag/checks/", func(w http.ResponseWriter, r *http.Request) {
		if r.Header.Get("Authorization") != "Bearer "+fakeToken {
			writeFakeJSON(w, http.StatusUnauthorized, map[string]string{"code": "UNAUTHORIZED"})
			return
		}
		f.mu.Lock()
		defer f.mu.Unlock()
		if f.snapOverride != nil {
			writeFakeJSON(w, http.StatusOK, f.snapOverride)
			return
		}
		if f.submitted {
			// NUMERIC ::text 读回形态取两位小数（"12.50"）——证断言走 ParseFloat
			// 容差而非字符串硬等（plan §7）
			up, down, nat := "12.50", "98.70", "nat2"
			writeFakeJSON(w, http.StatusOK, diagSnapshot{
				Status: "completed", NATType: &nat, UplinkMbps: &up, DownlinkMbps: &down,
			})
			return
		}
		writeFakeJSON(w, http.StatusOK, diagSnapshot{Status: "in_progress"})
	})

	srv := httptest.NewServer(mux)
	t.Cleanup(srv.Close)
	return f, srv
}

func writeFakeJSON(w http.ResponseWriter, status int, v any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(v)
}

// captureStdout 置换 os.Stdout 收 runDiag 的五行输出（prog 走 stderr 不受影响）；
// 读序契约：先恢复 stdout、关写端、再 ReadAll 到 EOF。
func captureStdout(t *testing.T, fn func() error) (string, error) {
	t.Helper()
	old := os.Stdout
	r, w, err := os.Pipe()
	if err != nil {
		t.Fatalf("os.Pipe: %v", err)
	}
	os.Stdout = w
	fnErr := fn()
	os.Stdout = old
	_ = w.Close()
	out, _ := io.ReadAll(r)
	return string(out), fnErr
}

// disableSettleDelay 单测提速缝合：diagSettleDelay 置 0，defer 还原生产值（3s）。
func disableSettleDelay(t *testing.T) {
	t.Helper()
	old := diagSettleDelay
	diagSettleDelay = 0
	t.Cleanup(func() { diagSettleDelay = old })
}

// TestRunDiagSuccess 成功路径全序列：五行逐字、VERDICT=PASS、err=nil（exit 0
// 语义）、G3 token 零入 stdout、Idempotency-Key 双 POST 各持新键、请求体形状
// 逐 plan §4 矩阵。
func TestRunDiagSuccess(t *testing.T) {
	disableSettleDelay(t)
	f, srv := newFakeDiagServer(t, nil)

	out, err := captureStdout(t, func() error { return runDiag(srv.URL) })
	if err != nil {
		t.Fatalf("runDiag 应 PASS, got err=%v\nstdout:\n%s", err, out)
	}
	lines := strings.Split(strings.TrimSuffix(out, "\n"), "\n")
	if len(lines) != 5 {
		t.Fatalf("stdout 应恰五行, got %d 行:\n%s", len(lines), out)
	}
	wantLines := []string{
		"DIAG_DEVICE=d1a7c0de", // %.8s 截断自 fakeDeviceID
		"CHECK_ID=" + f.checkID,
		"FORM_IN_PROGRESS=1",
		"SUBMIT_COMPLETED=1",
		"VERDICT=PASS",
	}
	for i, want := range wantLines {
		if lines[i] != want {
			t.Fatalf("第 %d 行 = %q, want %q\nstdout:\n%s", i+1, lines[i], want, out)
		}
	}
	if strings.Contains(out, "fake-jwt") {
		t.Fatalf("stdout 泄露 token（G3）:\n%s", out)
	}

	f.mu.Lock()
	defer f.mu.Unlock()
	if len(f.idemKeys) != 2 || f.idemKeys[0] == "" || f.idemKeys[1] == "" || f.idemKeys[0] == f.idemKeys[1] {
		t.Fatalf("Idempotency-Key 双 POST 应各持非空新键, got %v", f.idemKeys)
	}
	if f.startBody["profile"] != "quick" || f.startBody["peer_device_id"] != fakeDeviceID {
		t.Fatalf("发起体形状违约: %v", f.startBody)
	}
	for _, k := range []string{"check_id", "uplink_mbps", "downlink_mbps", "nat_type", "bottleneck", "recommended_path", "probe_bytes"} {
		if _, ok := f.submitBody[k]; !ok {
			t.Fatalf("上报体缺键 %s: %v", k, f.submitBody)
		}
	}
	if f.submitBody["check_id"] != f.checkID {
		t.Fatalf("上报体 check_id = %v, want %s", f.submitBody["check_id"], f.checkID)
	}
}

// TestRunDiagStuckInProgress 负例（快照恒 in_progress）：前两次 GET 断言本就过
// （FORM_IN_PROGRESS=1），失败只落在末次——五行照打、SUBMIT_COMPLETED=0、
// VERDICT=FAIL、err 非 nil（exit 1 语义）。
func TestRunDiagStuckInProgress(t *testing.T) {
	disableSettleDelay(t)
	_, srv := newFakeDiagServer(t, &diagSnapshot{Status: "in_progress"})

	out, err := captureStdout(t, func() error { return runDiag(srv.URL) })
	if err == nil {
		t.Fatalf("快照恒 in_progress 应判 FAIL, got err=nil\nstdout:\n%s", out)
	}
	lines := strings.Split(strings.TrimSuffix(out, "\n"), "\n")
	if len(lines) != 5 {
		t.Fatalf("失败路径 stdout 仍应恰五行, got %d 行:\n%s", len(lines), out)
	}
	got := map[string]string{}
	for _, ln := range lines {
		k, v, ok := strings.Cut(ln, "=")
		if !ok {
			t.Fatalf("非 NAME=value 行: %q", ln)
		}
		got[k] = v
	}
	for k, want := range map[string]string{
		"FORM_IN_PROGRESS": "1",
		"SUBMIT_COMPLETED": "0",
		"VERDICT":          "FAIL",
	} {
		if got[k] != want {
			t.Fatalf("%s = %q, want %q\nstdout:\n%s", k, got[k], want, out)
		}
	}
}

// TestNewUUIDv4 幂等键生成：互异 + v4 位标记（版本 nibble '4'、variant 8/9/a/b）。
func TestNewUUIDv4(t *testing.T) {
	a, b := newUUIDv4(), newUUIDv4()
	if a == b {
		t.Fatalf("两次生成应互异, 同为 %s", a)
	}
	if a[14] != '4' {
		t.Fatalf("版本位 = %q, want '4'", a[14])
	}
	if a[19] != '8' && a[19] != '9' && a[19] != 'a' && a[19] != 'b' {
		t.Fatalf("variant 位 = %q, want 8/9/a/b", a[19])
	}
}
