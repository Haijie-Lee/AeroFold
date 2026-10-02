# UI-02 plan — 危险确认与反馈（ConfirmDialog 三接入 + dropzone dragOver 真反馈）（UI-4/UI-9）

- program：.campaign/program/sec-ui-hardening.yaml UI-02（depends UI-01 已 done）
- 定级：ML ｜ 引擎：coding-forge ｜ 触碰面 client/ 前端
- 审计溯源：docs/reports/2026-10-01-deep-audit-findings.md UI-4（:56）/UI-9（:61 内）
- 侦察实录：.caliber/exec/2026-10-02-ui-02-confirm-feedback-plan/（选材证据链）
- learnings 选材：INDEX 扫描——ui-slice-frontend-stack-pitfalls 已读（本会话 UI-01 批，负断言/CRLF/变体三雷沿用）；fidelity 不适用（非视觉稿还原；danger/drag 视觉沿 token 体系增量）留查过声明

## 对齐快照

**目标重推**：两件——①危险操作零二次确认（取消传输 SessionCard onCancel/onCancelRecv、全部清空 SendScreen clearFiles、立即刷新废钥 ReceiveScreen rotate 三处单击即执行；全库无确认弹窗组件）→ Radix ConfirmDialog 组件+三接入。②dropzone dragOver 无效反馈（borderColor 覆盖同色 SendScreen:440 vs app.css:278——同色自覆盖零视觉差）→ 换背景反馈+token 另立 drag 档。

**道层条款**：危险动作（不可逆/破坏性语义）必经显式确认；拖放悬停必须有可感知反馈；视觉沿 token 体系增量禁硬编码色值。不可妥协：Radix 结构沿 AwaitingConsentDialog 先例四件套；三接入零业务逻辑变更（仅包确认层）；GUI 验收挂起同 UI-01。

**开放决策点已定**：
- D-A ConfirmDialog 形态：受控组件 `client/src/components/ui/ConfirmDialog.tsx`——props `{open, onOpenChange, title, description, confirmLabel, cancelLabel, onConfirm, busy?: boolean}`；结构沿 AwaitingConsentDialog 四件套（Root/Portal/Overlay/Content+Title）；按钮用既有 ui/Button——确认=新增 `variant="danger"`，取消=ghost。
- D-B danger 视觉链（三件增量）：Button.tsx 加 `danger` variant（class `af-btn-danger`）；app.css 新类 `.af-btn-danger`（底 `--color-state-danger`/字 `--color-text-inverse`/hover 档 `--color-state-danger-hover`/disabled opacity 沿 `.af-btn:disabled`）；design-tokens.css 新 token `--color-state-danger-hover: <由 --c-red 系派生——实读 :15 区 --c-red 定义后定变体，报告申报取值依据>`。
- D-C dropzone 反馈（审计修法「换背景或加粗」取换背景）：design-tokens.css 新 token `--color-dropzone-drag: color-mix(in srgb, var(--c-blue) 12%, transparent)`（WebView2/WebKit 现代引擎支持 color-mix——Tauri 2 前提）；app.css 新类 `.af-dropzone.is-dragover { background: var(--color-dropzone-drag); }`（border 不动——避 border-width 布局位移）；SendScreen :439 区 style 三元改 className 三元（`dragOver ? "af-dropzone is-dragover" : "af-dropzone"`，原同色 borderColor style 删）。
- D-D 三接入语义：确认后执行原 handler 零改动；取消关窗；busy 态防连点（沿各处既有 pending 形态）。SessionCard 单弹窗服务两 handler（confirmAction 态承载 onCancel/onCancelRecv 选择）。

**挂起项（带触发器）**：①GUI 真人验收（触发器=用户 GUI 窗口——弹窗观感/drag 反馈观感 GUI-only 面）。

**前提清单**（侦察背书）：@radix-ui/react-dialog ^1.1.23 在 dependencies；AwaitingConsentDialog 四件套先例（:209-226）；Button variant 现仅 primary/default/ghost；dragOver 状态机双线驱动完整无缺口；UI-01 T2 catch 在 onCancel/onCancelRecv（:123-126/:187-190）——接入不得伤 catch 链。

## Global Constraints

- **G1 触碰面**：client/src/components/ui/{ConfirmDialog.tsx（新）,Button.tsx} + client/src/components/session/SessionCard.tsx + client/src/screens/{SendScreen.tsx,ReceiveScreen.tsx} + client/src/tokens/design-tokens.css + client/src/app.css。此清单外零触碰。
- **G2 行为验收锚**（沿 UI-01 D-A 降档）：每任务正/负向 grep 锚带基线现跑 + `npx tsc --noEmit` + `npm run lint` exit 0；负断言防自伤。
- **G3 commit**：一任务恰一 commit，显式路径 git add。
- **G4 零新依赖**（package.json 零变更——Radix dialog 已在）。
- **G5 编辑纪律**：Edit 定点改（禁批量正则脚本）；CRLF 断言 strip() 形态。
- **G6 收口门**：`npm run build` + `npm run lint` + `npm run format:check` 全 exit 0。
- **G7 Tailwind/CSS 纪律**：新类入 app.css 语义层；token 值禁硬编码色字面量（color-mix 组合既有 --c-* 合法）。

## Review Focus（≤5）

1. **三接入 handler 链零破坏**：确认后仍走原 onCancel/onCancelRecv（UI-01 catch 链在）、clearFiles、rotate——diff 核原函数体零改动。
2. **danger 视觉链三件齐**（Button variant/app.css 类/token）——缺一即确认按钮退化为普通样式。
3. **drag 类切换无布局位移**（border-width 不动；className 三元替换 style 三元后原 style 删净）。
4. **ConfirmDialog 受控完备**：open/onOpenChange 双向；Esc/遮罩关=取消语义；busy 防连点。
5. **token 取值申报有据**（danger-hover 派生依据实读 --c-red 系；dropzone-drag 的 color-mix 引擎支持前提）。

## 契约矩阵（跨任务签名逐字）

| 契约 | 定义 | 消费 |
|---|---|---|
| `ConfirmDialog.tsx` | props `{open: boolean; onOpenChange: (o: boolean) => void; title: string; description: string; confirmLabel: string; cancelLabel: string; onConfirm: () => void; busy?: boolean}`；Radix 四件套沿 AwaitingConsentDialog :209-226 结构；Overlay/Content 样式沿其内联形态复用（样式定义上翻至 :209 前实读）；description 以普通 `<p>` 呈现（**非 Dialog.Description——沿先例 aria-describedby={undefined}，彩排裁定**）；确认=`<Button variant="danger" disabled={busy}>`、取消=`<Button variant="ghost">` | T1 产、T2 三处消费 |
| `Button` danger variant | Button.tsx variant 联合类型加 `"danger"` → class `af-btn-danger` | T1 产、ConfirmDialog 消费 |
| `.af-btn-danger` | app.css 新类：`background: var(--color-state-danger); color: var(--color-text-inverse);` + `:hover { background: var(--color-state-danger-hover); }`（尺寸/圆角/padding 沿 .af-btn 基类继承——实读基类确认无冲突） | T1 |
| `--color-state-danger-hover` | design-tokens.css 新行（值=--c-red 系派生，实读 :15 区后定——如 `var(--c-red)` 加深需 color-mix 或取既有深红变量，报告申报依据） | T1 |
| `--color-dropzone-drag` | design-tokens.css 新行 `--color-dropzone-drag: color-mix(in srgb, var(--c-blue) 12%, transparent);` | T3 |
| `.af-dropzone.is-dragover` | app.css 新类：`background: var(--color-dropzone-drag);`（border 零动） | T3 产、SendScreen 消费 |
| SessionCard 接入 | `confirmAction: "send" \| "recv" \| null` 态；**单枚双态按钮（:229 recvProgress 三元选 handler——彩排实读修正）**：onClick 改 `setConfirmAction(recvProgress ? "recv" : "send")` 开窗；ConfirmDialog `open={confirmAction !== null}`；onConfirm=`() => { const a = confirmAction; setConfirmAction(null); if (a === "send") onCancel(); else if (a === "recv") onCancelRecv(); }`；busy=cancelling | T2 |
| SendScreen 接入 | 清空按钮 onClick 改 `setClearOpen(true)`（clearOpen 态）；ConfirmDialog onConfirm=**`() => { setClearOpen(false); clearFiles(); }`（彩排④补：受控弹窗确认后须显式关窗——原函数零改以包裹层达成）** | T2 |
| ReceiveScreen 接入 | 刷新按钮 onClick 改 `setRotateOpen(true)`（rotateOpen 态）；onConfirm=`() => { setRotateOpen(false); rotate(); }`（同上包裹层）；busy=rotating | T2 |

## 任务块

### T1 — ConfirmDialog 组件 + danger 视觉链三件

画像: 性质=新增; 难度=集成; 领域词=[ConfirmDialog, Radix, danger variant, token, Button]

1. Button.tsx：variant 联合类型加 `"danger"`（class 映射沿现有三元/映射形态——实读定形）。
2. app.css：`.af-btn-danger` 新类+`:hover`（契约逐字；实读 `.af-btn` 基类与 `.af-btn-primary:hover` :58 邻域定位插入）。
3. design-tokens.css：`--color-state-danger-hover` 新行（实读 --c-red 系定义后定值，报告申报依据）。
4. ConfirmDialog.tsx 新建（契约逐字；结构沿 AwaitingConsentDialog :209-226 四件套实读复用——Title 必需（Radix a11y）+Description 用 props 文本）。
5. 验证（独立行退出码）：tsc/lint EXIT=0；`grep -c 'af-btn-danger' src/app.css src/components/ui/Button.tsx` 各 ≥1（基线 0）；`grep -c 'color-state-danger-hover' src/tokens/design-tokens.css` =1（基线 0）；`grep -c 'ConfirmDialog' src/components/ui/ConfirmDialog.tsx` ≥2（基线 0）。
6. commit：`feat(UI-02): ConfirmDialog 组件+danger 视觉链（Button variant+af-btn-danger 类+hover token）（UI-4 前置）`，add 显式路径四文件。
技能消费: [test-driven-development(降档=锚时序), verification-before-completion, flash-model-code-discipline]（预绑定）

### T2 — 三处危险动作接入

画像: 性质=修bug; 难度=集成; 领域词=[二次确认, SessionCard, clearFiles, rotate, 受控弹窗]

1. SessionCard：confirmAction 态+两按钮 onClick 改开窗+ConfirmDialog 挂载（契约逐字；**onCancel/onCancelRecv 函数体零改动**——UI-01 catch 链保持）。
2. SendScreen：清空按钮（:422-429）onClick 改开窗；confirmOpen 态+ConfirmDialog 挂载；clearFiles 零改。
3. ReceiveScreen：刷新按钮（:1014-1016）onClick 改开窗；busy=rotating；rotate 零改。
4. 验证：tsc/lint EXIT=0（**grep 锚均自 client/ 目录跑，cwd=client**）；`grep -c 'ConfirmDialog' src/components/session/SessionCard.tsx src/screens/SendScreen.tsx src/screens/ReceiveScreen.tsx` 各 ≥1（基线 0）；**原 handler 零改锚**：`git diff <T1 的 commit hash>..HEAD -- client/src/state/store.ts` 空输出（clearFiles 在 store）+报告论证 onCancel/onCancelRecv/rotate 函数体 diff 零行。
5. commit：`fix(UI-02): 三处危险动作二次确认接入（取消传输/全部清空/立即刷新废钥——UI-4；handler 链零改动）`，add 显式路径三文件。
技能消费: [同 T1 三件]

### T3 — dropzone dragOver 真反馈

画像: 性质=修bug; 难度=机械; 领域词=[dropzone, dragOver, token, color-mix]

1. design-tokens.css：`--color-dropzone-drag` 新行（契约逐字）。
2. app.css：`.af-dropzone.is-dragover` 新类（契约逐字；`.af-dropzone` 定义 :277-288 邻域插入）。
3. SendScreen :433-456 区：style 三元（同色 borderColor）删，改 `className={dragOver ? "af-dropzone is-dragover" : "af-dropzone"}`；dragOver 状态机双线（Tauri :229-274+HTML5 :440-445）零动。
4. 验证：tsc/lint EXIT=0；`grep -c 'is-dragover' src/app.css src/screens/SendScreen.tsx` 各 ≥1（基线 0）；`grep -c 'color-dropzone-drag' src/tokens/design-tokens.css src/app.css` 各 ≥1（基线 0）；**同色自覆盖净除锚**：`grep -c 'borderColor: "var(--color-action-primary)"' src/screens/SendScreen.tsx` =0（基线 1）。
5. commit：`fix(UI-02): dropzone dragOver 换背景真反馈+drag 档 token（UI-9；border 零动避布局位移）`，add 显式路径三文件。
技能消费: [同 T1 三件]

## 执行编排

coding-forge 路径；串行 T1→T2→T3（T2/T3 依赖 T1 组件仅 T2；T3 独立可并行——仍串行）；每任务 brief+dispatch+审查门；配额满降级 inline（先例）。

## 风险登记

| 风险 | 触发 | 爆炸半径 | 可逆 | 处置 |
|---|---|---|---|---|
| color-mix 兼容 | 老 WebView 引擎 | drag 背景不显 | 可逆 | Tauri 2 现代引擎前提；GUI 验收挂起项覆盖 |
| danger-hover 取值失据 | token 派生无依据 | 视觉突兀 | 可逆 | Focus⑤ 取值申报制 |
| 接入伤原 handler | 改动超包裹层 | 取消/清空/刷新行为回归 | 可逆 | Focus① diff 零改锚 |
| 弹窗与既有状态竞态 | busy 未接 | 连点双触发 | 可逆 | busy 沿既有 pending 形态 |
| GUI 观感未验 | 无 GUI 门 | 弹窗/反馈观感未知 | 挂起 | 挂起项① |

## 技能消费裁定（工序 4 彩排回写，2026-10-02）

| 任务 | 建议 | 裁定 | 理由 |
|---|---|---|---|
| T1-T3 | verification-before-completion | 采用（预绑定，零降档） | exit 0+grep 计数=evidence-before-claims；G6 收口门同构 |
| T1-T3 | flash-model-code-discipline | 采用（预绑定，两步法注入 dispatch） | 纪律 1/4/5 全命中（JSX 属性级改/CSS 嵌套/style→className 替换） |
| T1-T3 | test-driven-development | 降档采用（RED=锚基线实跑，GREEN=改后达标；**brief 显式声明禁新建测试文件**） | 前端零测试框架（G4）；防弱执行者机械建测试基建 |
| T1-T3 | code-review | 非 skill 消费 | 审查席=caliber:code-reviewer subagent（Focus①-⑤ 输入） |
| 编排层 | executing-plans | 弃用（配额降级 inline 时整卷启用；账本仍落 .caliber/exec/ 禁建 .superpowers/ 树） | 与 coding-forge 编排互斥 |

彩排点位全处置：**④1**（T2 两屏确认后关窗拍补——包裹层达成 handler 零改）｜②6（danger-hover 取值=有意申报制（Focus⑤）/Description=普通 `<p>` 裁定/SessionCard open 表达式逐字/cwd=client/T1head=T1 hash 注明/双态按钮措辞修正）｜③0｜行号漂移 ±1-4 均在范围锚内。审计文件：本节内联。
