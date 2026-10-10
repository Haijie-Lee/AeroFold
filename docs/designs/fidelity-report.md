# fidelity-report — designs 域保真记录（AN-04 设计侧）

> **口径声明（防误读，先读我）**：本文件是 campaign-bridge ui-forge 条目 gate_artifacts `**/fidelity-report.md` 的承接件。
> **AN-04 是设计生产单元，无实现侧可对拍**——visual-gate.mjs 的 impl-vs-design 机器 diff（getComputedStyle 双侧提取对拍）归 **AN-08**（其 gate 契约即「ui-forge fidelity 纪律（baseline 映射表义务行+fidelity-report 门证据）」）。
> 本文件在 AN-04 阶段承载**设计侧保真记录**：设计稿与其自身契约（web-ui token 体系继承 / role 锚 / 豁免登记）的一致性证据，全数实测非推断。
> AN-08 执行时以 visual-gate 机器报告覆盖或扩展本件（`--out` 指向本件或并列件），届时本节声明随之更新。
> 落位裁定：挂 `docs/designs/` 根——mobile-ui/ 八件文件形态为 plan CTR-M1 冻结契约，不添第九件；`.campaign/` 证据归口对桥门 glob 不可见（点前缀目录盲区，见 KI-048）。

## 1. 设计侧保真证据（AN-04 T1-T7，全数实测）

| 项 | 证据 | 结果 |
|---|---|---|
| token 值出处三源闭环 | T6 差集审计七族全过（色/字号/行高/圆角/字距/间距/触控）；登记 2 行、补档回写 1 项（`--m-lh-control`）；字距 0.08em 孤值原样登记禁规整 | PASS |
| token 零重定义（GC1） | css 全族闸=0、json 顶层族=0；`$extends` 继承链在场（JSON-OK） | PASS |
| 零写死色值 | hifi.html `#[0-9A-Fa-f]{6}`=0，样式值全走 var() | PASS |
| role 锚齐（extract 消费口） | 12 组 role 锚+新增 3 件（nav-item×5/sheet/specimen×3）逐字在场 | PASS |
| 系统 UI 豁免双齐（GC3） | `data-system-ui="1"`×3 + 豁免表 GC3 三行；计量确认弹窗=WebView DOM 件不入豁免 | PASS |
| 覆盖闭合 | §9 十行勾对 10/10；两 HTML 段锚 10/10 | PASS |
| HTML 结构平衡 | html_balance.py 双文件两行 PASS | PASS |
| 诚实红线（GC4） | `GB 上限|TB|缓存上限 [0-9]` 零命中 | PASS |

## 2. 设计质量走查结论（visual-reviewer 形态三，393×851 全页双稿）

- 初判 FAIL（轻量）→ 修复批 7c58d08 → 复截验证收敛：
  - F1：设置段「打开目录」按钮窄口折行（根因 mobile `.btn` 漏 web 家族 `white-space:nowrap`）→ 已修，复截实测按钮文本行数=1；
  - F2：触控 44px 绝对表述 vs `.btn.sm` 32px → 例外登记（紧凑档设计位，web 先例），非触控违规豁免。
- 零发现域：token 结构纪律 / 十段无空壳 / 标本语义三件套 / NHSUK 家族感同源 / 线框灰阶豁免在场。
- 登记在案非缺陷：focus-visible 无静态标本（沿 web 先例，AN-08 需脚本触发捕获）；badge mobile 实心 pill=家族内变体；sticky 底导航全页截图位移伪影（AN-08 对拍勿误判实现 diff）。

## 3. 明确不声称（防误读清单）

- **未运行** visual-gate.mjs 双侧 getComputedStyle diff——无实现侧（impl 归 AN-08）。
- 视口 393×851 为推算值，待 adb 实测覆盖（R-M1）。
- 本件不构成实现保真结论；实现侧保真以 AN-08 机器报告为准。

## 4. AN-08 消费口（衔接）

- baseline 映射表义务行 = `docs/designs/mobile-ui/frontend-handoff.md` §4.4；token 差集映射表 = `docs/designs/mobile-ui/token-gap-map.md`；表内无档禁就近取整/自造值，记 FIDELITY-LOG 待清算。
- 静态服根 = `docs/designs/`（mobile-ui/ 为根时 `../web-ui/` import 404，实测 2026-10-10）。
- visual-gate 报告落位：`--out` 指向本件或 `docs/designs/mobile-ui/` 并列件；落 `.campaign/` 证据归口时须同步在非点路径留同名承接件（桥门 glob 盲区，KI-048）。
