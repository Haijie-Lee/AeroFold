// 契约对账门测试 — TestContractReconcile：契约每行归桶 IMPL / EXCLUDED(理由) / 缺失；
// 缺失 > 0 即 Fatal。行数断言内置（REST=32、WS=31）防 parser 漏行假绿（Review Focus 1）。
// env MOCK_RECONCILE_OUT 非空时把 markdown 报告锚定到 module 根后写盘（T5-A2/A3/A4 锚）。
package reconcile

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

// rowVerdict — 一条契约行的归桶结果（与契约解析序一一对应）。
type rowVerdict struct {
	Kind   string // "IMPL" | "EXCLUDED"（缺失行仅入 Fatal 消息；零缺失时报告不出现该英文词，T5-A4 以 grep 判定）
	Reason string
}

func TestContractReconcile(t *testing.T) {
	wd, err := os.Getwd()
	if err != nil {
		t.Fatalf("Getwd: %v", err)
	}
	moduleRoot := FindModuleRoot(wd)
	if moduleRoot == "" {
		t.Fatalf("自 %s 向上未找到 go.mod，无法锚定 module 根", wd)
	}

	// 契约只读加载（T5-A5 锚：契约文件全程零改动）
	md, err := LoadContract(moduleRoot)
	if err != nil {
		t.Fatalf("读契约: %v", err)
	}
	idx := ParseContract(string(md))

	// 行数断言内置（plan R3 兜底）：不符即 FAIL 定位，绝不带病出对账报告
	if len(idx.REST) != wantRESTLines {
		t.Fatalf("REST 端点行 = %d, want %d —— parser 与契约表格形态偏差，先核对 §3 表格行", len(idx.REST), wantRESTLines)
	}
	if len(idx.WS) != wantWSLines {
		t.Fatalf("WS 事件行 = %d, want %d —— §4.2 prose 称 30 = 契约内部不一致，以表格 31 为准", len(idx.WS), wantWSLines)
	}

	// 注册表自检：恰 IMPL 14 + EXCLUDED 18 / IMPL 21 + EXCLUDED 10（契约矩阵「IMPL/EXCLUDED 划分」行；
	// EXCLUDED 18 = 原 16 + relay-usage 两行，U-M2-08 T1 随 main 契约 32 行对齐）
	restImpl, restExcl := countRest(restRegistry)
	wsImpl, wsExcl := countWS(wsRegistry)
	if restImpl != 14 || restExcl != 18 {
		t.Fatalf("REST 注册表 = IMPL %d + EXCLUDED %d, want 14 + 18", restImpl, restExcl)
	}
	if wsImpl != 21 || wsExcl != 10 {
		t.Fatalf("WS 注册表 = IMPL %d + EXCLUDED %d, want 21 + 10", wsImpl, wsExcl)
	}

	// 契约行逐行归桶（契约序），双向完备：注册表每行也必须恰被契约命中
	restVerdicts := make([]rowVerdict, 0, len(idx.REST))
	wsVerdicts := make([]rowVerdict, 0, len(idx.WS))
	var unclosed []string
	restHit := map[string]bool{}
	wsHit := map[string]bool{}
	for _, r := range idx.REST {
		reg, found := lookupRest(r)
		switch {
		case found && reg.Impl:
			restVerdicts = append(restVerdicts, rowVerdict{Kind: "IMPL"})
			restHit[r.Method+" "+r.Path] = true
		case found:
			restVerdicts = append(restVerdicts, rowVerdict{Kind: "EXCLUDED", Reason: reg.Reason})
			restHit[r.Method+" "+r.Path] = true
		default:
			unclosed = append(unclosed, fmt.Sprintf("契约行无注册归属: REST %s %s", r.Method, r.Path))
			restVerdicts = append(restVerdicts, rowVerdict{Kind: "IMPL"}) // 占位（随后 Fatal）
		}
	}
	for _, e := range idx.WS {
		reg, found := lookupWS(e)
		switch {
		case found && reg.Impl:
			wsVerdicts = append(wsVerdicts, rowVerdict{Kind: "IMPL"})
			wsHit[e.Name] = true
		case found:
			wsVerdicts = append(wsVerdicts, rowVerdict{Kind: "EXCLUDED", Reason: reg.Reason})
			wsHit[e.Name] = true
		default:
			unclosed = append(unclosed, fmt.Sprintf("契约行无注册归属: WS %s", e.Name))
			wsVerdicts = append(wsVerdicts, rowVerdict{Kind: "IMPL"})
		}
	}
	for _, r := range restRegistry {
		if !restHit[r.Method+" "+r.Path] {
			unclosed = append(unclosed, fmt.Sprintf("注册表行未被契约命中: REST %s %s", r.Method, r.Path))
		}
	}
	for _, e := range wsRegistry {
		if !wsHit[e.Name] {
			unclosed = append(unclosed, fmt.Sprintf("注册表行未被契约命中: WS %s", e.Name))
		}
	}
	if len(unclosed) > 0 {
		t.Fatalf("对账存在 %d 处未闭合：\n%s", len(unclosed), strings.Join(unclosed, "\n"))
	}

	// env MOCK_RECONCILE_OUT：报告锚定 module 根后写盘（T5-A2 实际落点 = 仓库根 .campaign/evidence/ui/）
	if out := os.Getenv("MOCK_RECONCILE_OUT"); out != "" {
		path := Anchor(moduleRoot, out)
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatalf("建报告目录: %v", err)
		}
		if err := os.WriteFile(path, []byte(renderReport(idx, restVerdicts, wsVerdicts)), 0o644); err != nil {
			t.Fatalf("写报告 %s: %v", path, err)
		}
		t.Logf("reconcile report → %s", path)
	}
}

// lookupRest — 按 方法+路径 查注册表。
func lookupRest(r restEndpoint) (restEntry, bool) {
	for _, e := range restRegistry {
		if e.Method == r.Method && e.Path == r.Path {
			return e, true
		}
	}
	return restEntry{}, false
}

// lookupWS — 按事件名查注册表。
func lookupWS(e wsEvent) (wsEntry, bool) {
	for _, reg := range wsRegistry {
		if reg.Name == e.Name {
			return reg, true
		}
	}
	return wsEntry{}, false
}

func countRest(reg []restEntry) (impl, excl int) {
	for _, e := range reg {
		if e.Impl {
			impl++
		} else {
			excl++
		}
	}
	return
}

func countWS(reg []wsEntry) (impl, excl int) {
	for _, e := range reg {
		if e.Impl {
			impl++
		} else {
			excl++
		}
	}
	return
}

// renderReport — 对账报告（T5 规定六段结构；行序 = 契约解析序）。
// 零缺失时全文不出现「MISSING」英文词：T5-A4 以 grep -c "MISSING" 输出 0 判定，
// 缺失计数用中文表述，杜绝计数污染。
func renderReport(idx contractIndex, rest, ws []rowVerdict) string {
	var b strings.Builder
	b.WriteString("# U-UI-02 Mock 服务端 × 契约 v1.1 行级对账\n\n")
	b.WriteString("> 生成时间：" + time.Now().UTC().Format(time.RFC3339) + "（证据件；.campaign/ 已 gitignore 不入 git）\n")
	b.WriteString("> 契约权威：docs/api/contract-v1.md v1.1（只读；漂移登记见 docs/api/DRIFT-LOG.md）\n")
	b.WriteString("> mock 实现：client-mock/（U-UI-02 T1–T4；module `github.com/Haijie-Lee/AeroFold/client-mock`）\n")
	b.WriteString("> 统计：REST IMPL 14 + EXCLUDED 18；WS IMPL 21 + EXCLUDED 10；缺失 0\n\n")

	b.WriteString(fmt.Sprintf("## ① REST 行级对账（契约 %d 行 = IMPL 14 + EXCLUDED 18）\n\n", wantRESTLines))
	for i, r := range idx.REST {
		b.WriteString(fmt.Sprintf("| `%s` | `%s` | %s |\n", r.Method, r.Path, verdictCell(rest[i])))
	}

	b.WriteString(fmt.Sprintf("\n## ② WS 事件行级对账（契约 %d 行 = IMPL 21 + EXCLUDED 10）\n\n", wantWSLines))
	for i, e := range idx.WS {
		b.WriteString(fmt.Sprintf("| `%s` | %s |\n", e.Name, verdictCell(ws[i])))
	}

	b.WriteString("\n## ③ MOCK-ONLY 清单（非契约面，dev 控制机制）\n\n")
	for _, m := range mockOnlyRegistry {
		b.WriteString("- " + m + "\n")
	}

	b.WriteString("\n## ④ mock 简化注记\n\n")
	b.WriteString("- 不透明 token（`mocktok-` 前缀）永不过期（无 JWT）——对齐快照挂起①，汇合时 U-M2-08 对账\n")
	b.WriteString("- WS 心跳 15s 双向 / 45s 静默离线判定不执法（dev 工具简化；信封 seq 每连接自 1 单调递增已实现）\n")
	b.WriteString("- 未知设备 presence 回 200 `{device_id:<回显>, online:false, last_seen_at:null}`（mock 从宽，不回 404）\n")
	b.WriteString("- 临时密钥 `/pair` 两形态字段并给（`{session_id}` ∪ `{state,expires_at,confirm_timeout_seconds}`，契约 §0 字段超集原则）\n")
	b.WriteString("- register 不校验公钥形态（dev 简化，smoke 用伪 key 直通）；WS 验签失败统一 Close 4401\n")
	b.WriteString("- `/diag/checks` mock 不实现（EXCLUDED：发送屏 MVP 消费 WS 事件面）\n")

	b.WriteString("\n## ⑤ 契约内部一致性备注\n\n")
	b.WriteString("- §4.2 叙述称「全量 30 事件」但事件表实列 31 行（多出 key.rotated 或叙述漏计）；以表格为准，mock 按 31 行对账（已录 DRIFT-LOG 2026-09-25 行）\n")
	b.WriteString("- §3.6 / §4.2【在途扩展】标注已随 U-M2-08 解除（契约 v1.1，DRIFT 两条 resolved）；本 mock 表行集合与 v1.1 对账一致（对齐快照挂起②已清算）\n")

	b.WriteString("\n## ⑥ 复跑命令\n\n")
	b.WriteString("```sh\ncd client-mock && MOCK_RECONCILE_OUT=../.campaign/evidence/ui/u02-mock-contract-reconcile.md go test ./internal/reconcile -run TestContractReconcile -v\n```\n")
	return b.String()
}

// verdictCell — 判定格文本：IMPL 或 EXCLUDED(理由)。
func verdictCell(v rowVerdict) string {
	if v.Kind == "EXCLUDED" {
		return "EXCLUDED(" + v.Reason + ")"
	}
	return v.Kind
}
