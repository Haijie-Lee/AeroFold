// 契约对账门测试 — TestContractReconcile：契约每行归桶 IMPL / EXCLUDED(理由) / 缺失；
// 缺失 > 0 即 Fatal。行数断言内置（REST=30、WS=31）防 parser 漏行假绿（Review Focus 1）。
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

// rowVerdict — 一条契约行的归桶结果。
type rowVerdict struct {
	Kind   string // "IMPL" | "EXCLUDED"（缺失行仅在 Fatal 消息呈现，报告零缺失时不出现该词）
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

	// 契约只读加载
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

	// 注册表自检：恰 IMPL 14 + EXCLUDED 16 / IMPL 21 + EXCLUDED 10（契约矩阵「IMPL/EXCLUDED 划分」行）
	restImpl, restExcl := countRest(restRegistry)
	wsImpl, wsExcl := countWS(wsRegistry)
	if restImpl != 14 || restExcl != 16 {
		t.Fatalf("REST 注册表 = IMPL %d + EXCLUDED %d, want 14 + 16", restImpl, restExcl)
	}
	if wsImpl != 21 || wsExcl != 10 {
		t.Fatalf("WS 注册表 = IMPL %d + EXCLUDED %d, want 21 + 10", wsImpl, wsExcl)
	}

	// 契约行 → 桶（逐行必须命中注册表，否则缺失）
	restVerdicts := make([]rowVerdict, 0, len(idx.REST))
	wsVerdicts := make([]rowVerdict, 0, len(idx.WS))
	var missing []string
	restHit := map[string]bool{}
	wsHit := map[string]bool{}
	for _, r := range idx.REST {
		key := r.Method + " " + r.Path
		switch e, found := lookupRest(r); {
		case found && e.Impl:
			restVerdicts = append(restVerdicts, rowVerdict{Kind: "IMPL"})
			restHit[key] = true
		case found:
			restVerdicts = append(restVerdicts, rowVerdict{Kind: "EXCLUDED", Reason: e.Reason})
			restHit[key] = true
		default:
			missing = append(missing, "REST "+key)
			restVerdicts = append(restVerdicts, rowVerdict{Kind: "IMPL"}) // 占位，随后 Fatal
		}
	}
	for _, e := range idx.WS {
		switch reg, found := lookupWS(e); {
		case found && reg.Impl:
			wsVerdicts = append(wsVerdicts, rowVerdict{Kind: "IMPL"})
			wsHit[e.Name] = true
		case found:
			wsVerdicts = append(wsVerdicts, rowVerdict{Kind: "EXCLUDED", Reason: reg.Reason})
			wsHit[e.Name] = true
		default:
			missing = append(missing, "WS "+e.Name)
			wsVerdicts = append(wsVerdicts, rowVerdict{Kind: "IMPL"})
		}
	}
	// 双向完备：注册表每行也应恰被契约命中（注册表路径笔误防线）
	for _, r := range restRegistry {
		if !restHit[r.Method+" "+r.Path] {
			missing = append(missing, fmt.Sprintf("注册表多余行 REST %s %s", r.Method, r.Path))
		}
	}
	for _, e := range wsRegistry {
		if !wsHit[e.Name] {
			missing = append(missing, "注册表多余行 WS "+e.Name)
		}
	}
	if len(missing) > 0 {
		t.Fatalf("对账存在 %d 处未闭合：\n%s", len(missing), strings.Join(missing, "\n"))
	}

	// env MOCK_RECONCILE_OUT：写 markdown 报告（路径锚定 module 根，T5-A2 实际落点 = 仓库根 .campaign/evidence/ui/）
	if out := os.Getenv("MOCK_RECONCILE_OUT"); out != "" {
		path := Anchor(moduleRoot, out)
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatalf("建报告目录: %v", err)
		}
		report := renderReport(restVerdicts, wsVerdicts)
		if err := os.WriteFile(path, []byte(report), 0o644); err != nil {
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

// renderReport — 对账报告（T5 规定六段结构）。注意：零缺失时全文不得出现
// “MISSING”字样（T5-A4 以 grep -c "MISSING" = 0 判定），缺失计数用中文「缺失」。
func renderReport(rest, ws []rowVerdict) string {
	var b strings.Builder
	b.WriteString("# U-UI-02 Mock 服务端 × 契约 v1.0 行级对账\n\n")
	b.WriteString("> 生成时间：" + time.Now().UTC().Format(time.RFC3339) + "（证据件，.campaign/ 已 gitignore 不入 git）\n")
	b.WriteString("> 契约权威：docs/api/contract-v1.md v1.0（只读；漂移登记见 docs/api/DRIFT-LOG.md）\n")
	b.WriteString("> mock 实现：client-mock/（U-UI-02 T1–T4；module github.com/Haijie-Lee/AeroFold/client-mock）\n\n")

	b.WriteString(fmt.Sprintf("## ① REST 行级对账（契约 %d 行 = IMPL %d + EXCLUDED %d）\n\n",
		wantRESTLines, restImplCount, restExclCount))
	for i, r := range contractRestOrder {
		_ = i
		_ = r
	}
	// 行序 = 契约解析序，逐行输出
	b.WriteString(renderRestRows(rest))
	b.WriteString(renderWSRows(ws))

	b.WriteString("\n## ③ MOCK-ONLY 清单（非契约面，dev 控制机制）\n\n")
	for _, m := range mockOnlyRegistry {
		b.WriteString("- " + m + "\n")
	}

	b.WriteString("\n## ④ mock 简化注记\n\n")
	b.WriteString("- 不透明 token（`mocktok-` 前缀）永不过期（无 JWT）——对齐快照挂起①，汇合时 U-M2-08 对账\n")
	b.WriteString("- WS 心跳 15s 双向 / 45s 静默离线判定不执法（dev 工具简化；seq 每连接自 1 单调递增已实现）\n")
	b.WriteString("- 未知设备 presence 回 200 `{device_id:<回显>, online:false, last_seen_at:null}`（mock 从宽，不回 404）\n")
	b.WriteString("- 临时密钥 `/pair` 两形态字段并给（`{session_id}` ∪ `{state,expires_at,confirm_timeout_seconds}`，契约 §0 字段超集原则）\n")
	b.WriteString("- register 不校验公钥形态（dev 简化，T6 smoke 用伪 key 直通）；WS 验签失败统一 Close 4401\n")
	b.WriteString("- `/diag/checks` mock 不实现（EXCLUDED：发送屏 MVP 消费 WS 事件面）\n")

	b.WriteString("\n## ⑤ 契约内部一致性备注\n\n")
	b.WriteString("- §4.2 叙述称「全量 30 事件」但事件表实列 31 行（多出 key.rotated 或叙述漏计）；以表格为准，mock 按 31 行对账（已录 DRIFT-LOG 2026-09-25 行）\n")
	b.WriteString("- §3.6 / §4.2 带【在途扩展】标注（U-M2-03 会合面在途）；本 mock 按 v1.0 快照原样实现（对齐快照挂起②）\n")

	b.WriteString("\n## ⑥ 复跑命令\n\n```sh\ncd client-mock && MOCK_RECONCILE_OUT=../.campaign/evidence/ui/u02-mock-contract-reconcile.md go test ./internal/reconcile -run TestContractReconcile -v\n```\n")
	return b.String()
}
