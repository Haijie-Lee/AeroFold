package tus

// tus Service 单测（plan §9，TDD 先红后绿）：NewID 形态（R-ID-FORM 判例，与
// files.NewID 同构）、§5 常量值、readPatchBody 的 LimitReader 两格（恰 64 MiB
// 合法/+1 拒——R3）、状态门矩阵 52 格全表（13 态 × 四操作，§9 逐字期望）与
// file.state 门五格。纯内存零 DB；Service SQL 路径由集成测试覆盖
//（tus_integration_test.go，需 DATABASE_URL，CI integration job 真跑）。

import (
	"errors"
	"io"
	"regexp"
	"testing"

	"github.com/Haijie-Lee/AeroFold/server/internal/session"
)

// TestNewID 形态 = upl_ + 22 字符 base64url（§5 常量表：R-ID-FORM 判例，
// files.NewID 同构），且可唯一生成（files/service_test.go TestNewID 判例同法）。
func TestNewID(t *testing.T) {
	re := regexp.MustCompile(`^upl_[A-Za-z0-9_-]{22}$`)
	seen := map[string]bool{}
	for i := 0; i < 100; i++ {
		id, err := NewID()
		if err != nil {
			t.Fatalf("NewID: %v", err)
		}
		if !re.MatchString(id) {
			t.Fatalf("NewID() = %q, 形态不符 upl_+22 base64url", id)
		}
		if seen[id] {
			t.Fatalf("NewID 重复：%s", id)
		}
		seen[id] = true
	}
}

// TestConstants §5 常量逐值钉死（唯一出处，防误改漂移）。
func TestConstants(t *testing.T) {
	if IDPrefix != "upl_" {
		t.Errorf("IDPrefix = %q, want upl_", IDPrefix)
	}
	if MaxPatchBytes != 64*1024*1024 {
		t.Errorf("MaxPatchBytes = %d, want %d（64 MiB）", MaxPatchBytes, 64*1024*1024)
	}
	if TusVersion != "1.0.0" {
		t.Errorf(`TusVersion = %q, want "1.0.0"（tus 1.0 官方版本号）`, TusVersion)
	}
}

// constReader 生成 remaining 字节且零预分配——64 MiB 两格不实际占内存
// （LimitReader 只读到界即停，界外字节永不产生）。
type constReader struct{ remaining int64 }

func (r *constReader) Read(p []byte) (int, error) {
	if r.remaining <= 0 {
		return 0, io.EOF
	}
	n := int64(len(p))
	if n > r.remaining {
		n = r.remaining
	}
	for i := int64(0); i < n; i++ {
		p[i] = 'x'
	}
	r.remaining -= n
	return int(n), nil
}

// TestReadPatchBody §9 R3 两格 + 零字节格：恰 64 MiB → (MaxPatchBytes, nil)；
// 64 MiB+1 → ErrTooLarge（LimitReader 上界多读 1 字节探测超界）；0 字节合法。
func TestReadPatchBody(t *testing.T) {
	n, err := readPatchBody(&constReader{remaining: MaxPatchBytes})
	if err != nil || n != MaxPatchBytes {
		t.Fatalf("readPatchBody(64MiB) = (%d, %v), want (%d, nil)——恰 64 MiB 合法", n, err, int64(MaxPatchBytes))
	}
	if n, err := readPatchBody(&constReader{remaining: MaxPatchBytes + 1}); !errors.Is(err, ErrTooLarge) {
		t.Fatalf("readPatchBody(64MiB+1) = (%d, %v), want ErrTooLarge", n, err)
	}
	if n, err := readPatchBody(&constReader{remaining: 0}); err != nil || n != 0 {
		t.Fatalf("readPatchBody(0) = (%d, %v), want (0, nil)", n, err)
	}
}

// TestStateGateMatrix §9 状态门矩阵 52 格全表（13 态 × Create/Patch/Head/Delete），
// 期望逐字 §9 表：Create 仅 transferring；Patch/Head/Delete 仅 transferring+paused
// （Q10 全量展开，无一例外）。true = 放行（Service nil err 面），false = ErrConflict
// （409 SESSION_STATE_CONFLICT 面）。状态字面值一律引 session 包 13 态常量
// （合法态字面值源，禁手抄字符串）。
func TestStateGateMatrix(t *testing.T) {
	states := []struct {
		name                     string
		create, patch, head, del bool
	}{
		{session.StatePending, false, false, false, false},
		{session.StateAccepted, false, false, false, false},
		{session.StateRejected, false, false, false, false},
		{session.StateExpired, false, false, false, false},
		{session.StateConnecting, false, false, false, false},
		{session.StateTransferring, true, true, true, true},
		{session.StateRelayVerifying, false, false, false, false},
		{session.StateAwaitingConsent, false, false, false, false},
		{session.StatePaused, false, true, true, true},
		{session.StateVerifying, false, false, false, false},
		{session.StateCompleted, false, false, false, false},
		{session.StateFailed, false, false, false, false},
		{session.StateAbandoned, false, false, false, false},
	}
	cells := 0
	for _, st := range states {
		if got := createGate(st.name); got != st.create {
			t.Errorf("Create gate(%s) = %v, want %v", st.name, got, st.create)
		}
		if got := signalGate(st.name); got != st.patch {
			t.Errorf("Patch gate(%s) = %v, want %v", st.name, got, st.patch)
		}
		if got := signalGate(st.name); got != st.head {
			t.Errorf("Head gate(%s) = %v, want %v", st.name, got, st.head)
		}
		if got := signalGate(st.name); got != st.del {
			t.Errorf("Delete gate(%s) = %v, want %v", st.name, got, st.del)
		}
		cells += 4
	}
	if cells != 52 {
		t.Fatalf("矩阵格数 = %d, want 52（13 态 × 四操作全表）", cells)
	}
}

// TestFileStateGate Create 的 file.state 门（§7：∈ {pending, transferring}）——
// verifying/completed/failed 禁复创，防终态文件计量被清零（plan §7 门注释逐字）。
func TestFileStateGate(t *testing.T) {
	for _, tc := range []struct {
		state string
		want  bool
	}{
		{"pending", true},
		{"transferring", true},
		{"verifying", false},
		{"completed", false},
		{"failed", false},
	} {
		if got := fileStateGate(tc.state); got != tc.want {
			t.Errorf("fileStateGate(%q) = %v, want %v", tc.state, got, tc.want)
		}
	}
}
