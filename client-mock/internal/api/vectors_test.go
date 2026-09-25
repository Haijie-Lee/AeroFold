// 向量吃用测试 — T4：wire/vectors/closecodes.json 消费。
// ①9 条目 code/name 与 mock 中继保留段表逐字一致（mock 不外发 4000-4008）；
// ②mock 可发值集常量恰为 {1000, 4401}（集合相等断言）。
package api

import (
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"sort"
	"testing"
)

// moduleRoot — 自 CWD 向上找 go.mod 锚定 module 根（plan T5 路径锚定规则：
// go test 的进程 CWD = 包目录，不盲信；以 go.mod 为唯一文件系锚点）。
func moduleRoot(t *testing.T) string {
	t.Helper()
	dir, err := os.Getwd()
	if err != nil {
		t.Fatalf("Getwd: %v", err)
	}
	for {
		if _, statErr := os.Stat(filepath.Join(dir, "go.mod")); statErr == nil {
			return dir
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			t.Fatalf("向上未找到 go.mod（自 %s 起）", dir)
		}
		dir = parent
	}
}

// repoRoot — 仓库根 = module 根父目录（client-mock 位于仓库根层，U-UI-02 前提②）。
func repoRoot(t *testing.T) string {
	t.Helper()
	return filepath.Dir(moduleRoot(t))
}

func TestWireClosecodesVector(t *testing.T) {
	path := filepath.Join(repoRoot(t), "wire", "vectors", "closecodes.json")
	b, err := os.ReadFile(path)
	if err != nil {
		t.Fatalf("读向量 %s: %v", path, err)
	}
	var entries []closeCode
	if err := json.Unmarshal(b, &entries); err != nil {
		t.Fatalf("向量解码: %v", err)
	}
	// 断言①：逐条 code/name 逐字一致
	if len(entries) != 9 {
		t.Fatalf("向量条目 = %d, want 9（2026-09-25 实测）", len(entries))
	}
	if len(relayReservedCloseCodes) != len(entries) {
		t.Fatalf("mock 保留段表 = %d 项, 与向量 %d 条不一致", len(relayReservedCloseCodes), len(entries))
	}
	for i, e := range entries {
		m := relayReservedCloseCodes[i]
		if e.Code != m.Code || e.Name != m.Name {
			t.Fatalf("条目 %d: 向量(%d,%s) vs mock(%d,%s) 不一致", i, e.Code, e.Name, m.Code, m.Name)
		}
	}
	// 断言②：可发值集恰为 {1000, 4401}（排序后集合相等）
	want := []int{1000, closeDeviceAuthFailed}
	got := append([]int(nil), mockSendableCloseCodes...)
	sort.Ints(got)
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("mock 可发 close 集 = %v, want %v", got, want)
	}
}
