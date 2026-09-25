// 契约解析 — docs/api/contract-v1.md（只读，禁改）→ 端点/事件行清单。
//
// 行判定（U-UI-02 plan T5 逐字）：
//   REST 行 = 首格属方法白名单 {GET,POST,PUT,DELETE,PATCH,HEAD} 且次格以 `/` 开头的双反引号表行；
//   WS 行   = §4.2 节内首格反引号、含 `.` 的小写事件名行。
// §0/§1/§2 等非端点表天然不命中（其行首列为文字非 `METHOD`，plan R3 实测备注）。
// 行数断言（REST=32、WS=31）在 reconcile_test 内置——不符即 FAIL，防 parser 漏行假绿。
package reconcile

import (
	"os"
	"path/filepath"
	"strings"
)

// wantRESTLines / wantWSLines — 契约行数基准（2026-09-25 逐表实数；2026-09-26 U-M2-08 T1
// 随 main 契约 §3.6 增 relay-usage 两行（U-M2-06）再实数；§3.1–3.9 = 1+3+4+3+2+11+4+1+3；
// §4.2 表实列 31 行，prose 称 30 = 契约内部不一致，落 DRIFT-LOG）。
const (
	wantRESTLines = 32
	wantWSLines   = 31
)

// contractRelPath — 自 client-mock module 根到契约文件（包目录视角的 ../../../ ≡
// module 根视角的 ../：包目录在 module 根下两级，见 Anchor 注）。
const contractRelPath = "../docs/api/contract-v1.md"

var httpMethods = map[string]bool{
	"GET": true, "POST": true, "PUT": true, "DELETE": true, "PATCH": true, "HEAD": true,
}

// restEndpoint — 契约 REST 行（方法+路径）。
type restEndpoint struct {
	Method string
	Path   string
}

// wsEvent — 契约 WS 事件行（事件名）。
type wsEvent struct {
	Name string
}

// contractIndex — 契约解析产物。
type contractIndex struct {
	REST []restEndpoint
	WS   []wsEvent
}

// Anchor — 相对路径锚定：相对 p 以 base（module 根）为基拼接，绝对路径原样。
// plan 规则「测试内相对路径一律先向上找 go.mod 锚定 module 根，再从 module 根拼
// 相对路径」：go test 进程 CWD = 包目录，相对路径不直接吃 CWD，先锚定再用。
func Anchor(base, p string) string {
	if filepath.IsAbs(p) {
		return p
	}
	return filepath.Join(base, p)
}

// FindModuleRoot — 自 dir 向上逐级找 go.mod 锚定 module 根；找不到返回空串。
func FindModuleRoot(dir string) string {
	for {
		if _, err := os.Stat(filepath.Join(dir, "go.mod")); err == nil {
			return dir
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			return ""
		}
		dir = parent
	}
}

// LoadContract — 读契约文件全文（只读）。
func LoadContract(moduleRoot string) ([]byte, error) {
	return os.ReadFile(Anchor(moduleRoot, contractRelPath))
}

// ParseContract — 逐行解析 markdown。§4.2 节界：`### 4.2` 起、下一个 h2（`## `）止。
// 表格行按 `|` 切格（首两格不含转义管道——实测契约 §3.1–3.9 表的前两格均为
// 反引号方法/路径，`lan\|ipv4_srflx` 类转义只出现在说明列）。
func ParseContract(md string) contractIndex {
	var idx contractIndex
	in42 := false
	for _, raw := range strings.Split(md, "\n") {
		line := strings.TrimSpace(raw)
		if strings.HasPrefix(line, "### 4.2") {
			in42 = true
			continue
		}
		if in42 && strings.HasPrefix(line, "## ") {
			in42 = false
			continue
		}
		if !strings.HasPrefix(line, "|") {
			continue
		}
		cells := strings.Split(line, "|")
		if len(cells) < 4 {
			continue
		}
		first := unbacktick(strings.TrimSpace(cells[1]))
		second := unbacktick(strings.TrimSpace(cells[2]))
		if httpMethods[first] && strings.HasPrefix(second, "/") {
			idx.REST = append(idx.REST, restEndpoint{Method: first, Path: second})
			continue
		}
		if in42 && isEventName(first) {
			idx.WS = append(idx.WS, wsEvent{Name: first})
		}
	}
	return idx
}

// isEventName — WS 事件名形态：小写、含 `.`、无空格/斜杠（如 device.online、resume.state）。
func isEventName(s string) bool {
	if s == "" || strings.ContainsAny(s, " /") {
		return false
	}
	return strings.Contains(s, ".") && s == strings.ToLower(s)
}

// unbacktick — 剥首尾反引号（非成对则原样返回）。
func unbacktick(s string) string {
	if len(s) >= 2 && strings.HasPrefix(s, "`") && strings.HasSuffix(s, "`") {
		return s[1 : len(s)-1]
	}
	return s
}
