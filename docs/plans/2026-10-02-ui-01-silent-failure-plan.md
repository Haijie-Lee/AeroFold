# UI-01 plan — 静默失败清场（六件：三开关回滚+cancel 双 catch+reject 留窗+null 三分支+wsHealth 横幅+死 checkbox 移除）

- program：.campaign/program/sec-ui-hardening.yaml UI-01（depends []）
- 定级：ML ｜ 引擎：coding-forge ｜ 触碰面 client/ 前端（无数据面铁律议题）
- 审计溯源：docs/reports/2026-10-01-deep-audit-findings.md UI-2/UI-3/UI-5/UI-7/UI-8 + P3 第二项（**正名：报告无 "UI-24" 编号，单元 title 的 UI-24 即 P3 死 checkbox 条——plan 以 P3 项为准**）
- 侦察实录：.caliber/exec/2026-10-02-ui-01-silent-failure-plan/（选材证据链）
- learnings 选材：INDEX 命中一条已读全文（2026-09-25-ui-slice-frontend-stack-pitfalls——负断言自伤/CRLF 断言/批量编辑三雷）；fidelity/symptom 两条不适用（非视觉还原/非症状链修复——留查过声明）

## 对齐快照

**目标重推**：六件静默失败/伪装修正——①SettingsScreen 三开关写失败静默（`.catch(() => {})` ×3）不回滚无提示（UI-2）②SessionCard 双 cancel 无 catch 失败即 unhandled rejection（UI-3）③sessionReject 失败照常关窗丢请求（UI-8）④两处 null 态伪装业务真值（ReceiveScreen:1426「未暂停」/SettingsScreen:109「未连接」，UI-7）⑤WS 断线页头不可见无全局横幅（UI-5）⑥SendScreen 死 checkbox 无消费面（P3 项）。

**道层条款**：失败必须可见（行内短码/横幅/留窗三形态）；未知态禁伪装已知态（null≠false）；无消费面的 UI 元素移除。不可妥协：既有文案风格沿用（「（操作失败：code）」先例）；不引入测试框架（超范围）；PresenceIndicator 不改（假健康态由横幅覆盖——审计修法方向）。

**开放决策点已定**：
- D-A 验证面：前端零测试框架（侦察实证）——G2 降档为行为验收锚：每任务=正向/负向 grep 锚（带基线值）+ `npx tsc --noEmit` + `npm run lint`；单元收口=`npm run build` 全量。**禁引入 vitest 等新依赖（G4）**。
- D-B errCode 形态：各组件局部 `useState<string | null>(null)` + 失败 set（错误串截短），展示沿 PauseCardLive 先例「（操作失败：${code}）」；成功/新操作清位。
- D-C wsHealth 三态：store 加 `wsHealth: "connecting" | "up" | "down"`（**初值 "connecting"——防首连前横幅闪现**）；ws.ts open/重连成功→"up"、close/error→"down"；新组件 ConnectionBanner 仅 "down" 渲染固定横幅（文案「与服务器的连接已断开，正在重连…」），重连成功自动消失；banner 直读 store 零 props。
- D-D 死 checkbox 移除=state+JSX 块+store.ts:186 注释行三处同删。
- D-E PauseCardLive null 三分支：null→「连接中 · 状态读取中」（禁显「未暂停」）；:1345 静态前置帧由实现席实读定夺——判据=该帧渲染时 paused 是否可能未知（可能→同改读取中；确证仅数据已到后渲染→保持+一行注释说明依据）。

**挂起项（带触发器）**：①GUI 真人验收（SEC-06 同挂起——触发器=用户 GUI 窗口会话；本单元横幅/null 态属 GUI 可观测面，随窗验收）；②eslint/format 进 CI（现状 client-smoke 仅 build——非本单元范围，登记 TODO 行）。

**前提清单**（侦察背书）：React 19.3/TS 5.9.3/Vite 8.3/Tailwind 4.3/zustand 5；zustand 三 store 单文件 store.ts；ws.ts 三断线点 :212/:225/:241 已置 receiverOnline=false；PauseCardLive errCode 先例在 ReceiveScreen:1427；accept 臂 offerError 重试先例在 AwaitingConsentDialog:179-184,274-278。

## Global Constraints

- **G1 触碰面**：client/src/screens/{SettingsScreen.tsx,ReceiveScreen.tsx,SendScreen.tsx} + client/src/components/session/{SessionCard.tsx,AwaitingConsentDialog.tsx} + client/src/components/ui/ConnectionBanner.tsx（新） + client/src/state/store.ts + client/src/lib/api/ws.ts + client/src/App.tsx + docs/known-issues.md（仅收尾批）。此清单外零触碰。
- **G2 行为验收锚**（D-A 降档）：每任务正/负向 grep 锚带基线值现跑 + `npx tsc --noEmit` exit 0 + `npm run lint` exit 0；**负断言防自伤**（learnings §5）：锚选的禁串不得出现在本任务新增注释/文案中——注释用指针式（「回滚语义见 plan UI-01」而非复述旧码）。
- **G3 commit**：一任务恰一 commit，显式路径 git add。
- **G4 零新依赖**：package.json 零变更。
- **G5 编辑纪律**（learnings §4）：client/ 源文件用 Edit 工具定点改（禁批量正则脚本）；断言脚本必须 universal newlines 读入、锚用 strip() 不用 `$`；CRLF 环境行尾锚必失配。
- **G6 收口门**：`npm run build` exit 0 + `npm run lint` exit 0 + `npm run format:check`（若触及 prettier 管辖格式——任务内保持既有格式风格则过）。
- **G7 Tailwind 纪律**（learnings §1）：banner 状态样式禁 `hover:af-*` 形态（自定义类+变体=静默失效）；需要状态变体用 arbitrary value utility 或 CSS 内 :hover。

## Review Focus（≤5）

1. **负断言自伤**（learnings §5 同族）：三开关负锚 `grep -c '\.catch(() => {})' SettingsScreen.tsx` = 0——任务新增代码/注释不得含该串（含「修复了 .catch(()=>{})」类注释）。
2. **wsHealth 初值防闪**：横幅在首连成功前不得渲染（"connecting"≠"down"）——T5 用例锚 grep 断言初值字面。
3. **reject 留窗防重试风暴**：reject 失败留窗后重试按钮须有 pending 态防连点（仿 accept 臂 setPending 形态）。
4. **null 三分支完备**：两处 null 态改造后，「未暂停」/「未连接」文案仅在对应布尔实证 false 时可达——T1/T4 各留结构锚。
5. **ws.ts 三断线点全覆盖**：wsHealth 上报不得遗漏既有三置 receiverOnline=false 的点位（grep 对齐计数）。

## 契约矩阵（跨任务签名逐字）

| 契约 | 定义 | 消费 |
|---|---|---|
| `wsHealth: "connecting" \| "up" \| "down"` | store.ts useSessionStore 新字段（初值 "connecting"；set 形态沿 zustand 既有 `useSessionStore.setState`） | T5 产（store+ws.ts 上报）、ConnectionBanner+测试锚消费 |
| `ConnectionBanner.tsx` | client/src/components/ui/ 新组件：直读 `useSessionStore((s) => s.wsHealth)`，仅 `=== "down"` 渲染；横幅文案「与服务器的连接已断开，正在重连…」；无 props | T5 产、App.tsx 挂载消费 |
| errCode 局部态 | `const [errCode, setErrCode] = useState<string | null>(null)`（各组件局部；失败 set 错误串；成功/新操作 setErrCode(null)）；展示「（操作失败：${errCode}）」 | T1/T2/T3 各自局部，无跨文件共享 |
| 三开关回滚形态 | setX(next) 乐观置位 → invoke → `.catch((e) => { setX(!next); setErrCode(String(e).slice(0, 80)) })` | T1 |
| reject 留窗形态 | reject 失败：不清 incomingRequest、setRejectErr(错误串)、按钮回可点；仿 accept 臂 offerError 结构 | T3 |
| null 三分支形态 | `paused === null ? "连接中 · 状态读取中" : paused ? "已暂停 · 全部密钥失效" : "未暂停 · 正常待命中"`（Settings 同构：null→「连接中」） | T1（Settings 半）/T4（Receive 半） |
| 负锚清单（基线值） | `.catch(() => {})` in SettingsScreen = 3→0；`remind` in SendScreen+store.ts = 4→0 | T1/T6 |

## 任务块

### T1 — SettingsScreen：三开关回滚+errCode + online null「连接中」（UI-2+UI-7 半）

画像: 性质=修bug; 难度=机械; 领域词=[SettingsScreen, toggle, errCode, 回滚, null 态]

1. SettingsScreen.tsx:48-63 toggleSwitch 三分支改造（契约矩阵「三开关回滚形态」逐字）：三处 `.catch(() => {})` → 回滚+setErrCode；组件头加 errCode 局部态；渲染面在开关组下方加一行 `{errCode !== null && <p>（操作失败：{errCode}）</p>}`（样式沿 PauseCardLive errCode 行的既有类——实读该行样式类名复用）。
2. :109-110 online 三元改三分支（契约矩阵逐字）：null→「连接中」（StatusDot 用 offline 态样式即可——不加新视觉态）。
3. 验证：`cd client && npx tsc --noEmit; echo EXIT=$?`（0）；`npm run lint`（0）；`grep -c '\.catch(() => {})' src/screens/SettingsScreen.tsx` = 0（基线 3 现跑）；`grep -c '读取中\|连接中' src/screens/SettingsScreen.tsx` ≥1（基线 0——若组件既有文案含此词先现跑基线并记录）。
4. commit：`fix(UI-01): 设置三开关失败回滚+行内错误短码+online null 态显连接中（UI-2/UI-7 半，审计静默失败清场）`，add 显式路径 client/src/screens/SettingsScreen.tsx。
技能消费: [test-driven-development(降档=行为验收锚), verification-before-completion, flash-model-code-discipline]（工序 4 预绑定）

### T2 — SessionCard：双 cancel 补 catch+errCode（UI-3）

画像: 性质=修bug; 难度=机械; 领域词=[SessionCard, cancel, catch, unhandled rejection]

1. SessionCard.tsx onCancel（:101-120）与 onCancelRecv（:161-178）各补 `.catch((e) => setCancelErr(String(e).slice(0, 80)))`（finally 保 cancelling 复位——链序 `.then().catch().finally()`）；组件头局部 cancelErr 态；卡片操作行下加一行错误短码（样式沿同文件 dirErr/resumeErr 既有形态——实读复用）。
2. 验证：tsc/lint 同 T1 形态；`grep -c '\.catch(' src/components/session/SessionCard.tsx` 较基线 +2（基线现跑记录）；`grep -c 'cancelErr' src/components/session/SessionCard.tsx` ≥3（基线 0）。
3. commit：`fix(UI-01): SessionCard 双 cancel 补 catch+行内错误短码（UI-3，失败不再 unhandled rejection 静默）`。
技能消费: [同 T1 三件]

### T3 — AwaitingConsentDialog：reject 臂留窗可重试（UI-8）

画像: 性质=修bug; 难度=集成; 领域词=[AwaitingConsentDialog, sessionReject, 留窗, 重试]

1. :137-148 reject 分支改造：catch 内不再只 console.error——`setRejectErr(String(e).slice(0, 80))` 且**不清 incomingRequest/setPending 复位**（留窗）；成功路径才清窗。rejectErr 局部态+渲染行（仿 accept 臂 offerError 的结构位形——实读 :179-184,274-278 对齐：错误行+「重试拒绝」按钮或复用既有拒绝按钮重试语义——**取复用既有按钮**：rejectErr 非空时按钮文案不变、pending 态防连点已有 setPending 形态沿用）。弹窗关闭前清 rejectErr（防跨请求残留）。
2. 验证：tsc/lint；`grep -c 'rejectErr' src/components/session/AwaitingConsentDialog.tsx` ≥3（基线 0）；结构锚：`grep -n 'incomingRequest: null' src/components/session/AwaitingConsentDialog.tsx` 确认 reject 失败路径不可达该行（实现席报告中给行号证据）。
3. commit：`fix(UI-01): sessionReject 失败留窗可重试（UI-8，仿 accept 臂 offerError 形态）`。
技能消费: [同 T1 三件]

### T4 — ReceiveScreen：PauseCardLive null 三分支 + 静态前置帧处置（UI-7 半）

画像: 性质=修bug; 难度=机械; 领域词=[ReceiveScreen, PauseCardLive, null 态, 三分支]

1. :1426-1427 三元改三分支（契约矩阵逐字）；:1367 toggle null 守卫保持。
2. :1345 静态分支实读定夺（D-E 判据）：paused 可能未知的渲染帧→同改「连接中 · 状态读取中」；确证数据已到才渲染→保持原文案+一行注释「数据已到位后的静态帧，paused 已实证（plan UI-01 T4 裁定）」。
3. 验证：tsc/lint；`grep -c '状态读取中' src/screens/ReceiveScreen.tsx` ≥1（基线 0）；「未暂停 · 正常待命中」可达性=仅 paused===false 分支（报告给行号证据）。
4. commit：`fix(UI-01): PauseCardLive null 态显读取中（UI-7 半，未知态不再伪装真值）`。
技能消费: [同 T1 三件]

### T5 — store wsHealth 三态 + ws.ts 上报 + ConnectionBanner 横幅（UI-5）

画像: 性质=新增; 难度=集成; 领域词=[store, wsHealth, ws.ts, 横幅, zustand]

1. store.ts useSessionStore 接口+初值加 `wsHealth: "connecting" | "up" | "down"`（初值 "connecting"，契约矩阵逐字）；setter 沿文件既有 set 形态（`setWsHealth` action 或直接 setState——实读既有 action 风格定形，报告申报）。
2. ws.ts：连接建立/重连成功点→"up"；既有三断线点（:212/:225/:241 置 receiverOnline=false 处）同步→"down"（Review Focus⑤ 全覆盖）。**receiverOnline 语义零改**（业务位与连接位分离）。
3. ConnectionBanner.tsx 新建（契约矩阵逐字；G7：静态横幅无变体需求，样式沿既有 af-* 静态类或 arbitrary utility）；App.tsx 页头下挂载（实读 App 布局定插点——PresenceIndicator 旁或其下，报告申报）。
4. 验证：tsc/lint；`grep -c 'wsHealth' src/state/store.ts src/lib/api/ws.ts src/components/ui/ConnectionBanner.tsx` 三文件各 ≥2（基线全 0）；`grep -n 'wsHealth: "connecting"' src/state/store.ts` 恰 1（初值锚）；build 见 G6 收口。
5. commit：`feat(UI-01): wsHealth 三态+全局断线横幅（UI-5，断线页头可见化；receiverOnline 业务位分离不动）`。
技能消费: [同 T1 三件]

### T6 — 死 checkbox 移除 + 收尾批（P3 项）

画像: 性质=修bug+文档; 难度=机械; 领域词=[SendScreen, checkbox, 移除, known-issues]

1. SendScreen.tsx:157 `remind` state 删；:685-692 checkbox JSX 块删（含标签文案「上线后自动提醒我」——整块删保持周边 JSX 结构完整）；store.ts:186 注释行删（「checkbox 上线提醒 = 组件 useState，不进 store」句——实读整段注释，仅删该句不伤邻句）。**负断言防自伤**：不留「已移除 remind」类注释。
2. 收尾：docs/known-issues.md 若评估 loop 产生新 KI 则登记（预期零——六件全闭合；如有 GUI 验收挂起则记 TODO 行非 KI）。
3. 验证：tsc/lint；`grep -rc 'remind' client/src/ | grep -v ':0'` 空输出（基线 SendScreen 3+store 1=现跑记录）；build 同 G6。
4. commit：`chore(UI-01): 死 checkbox 移除（审计 P3 项——state/JSX/注释三处同删）`。
技能消费: [同 T1 三件]

## 执行编排

coding-forge 路径；任务可两两并行度低（T1/T4 同屏不同文件、T2/T3/T5 独立）——仍串行 T1→T6（review 席串行占用）；每任务 brief+caliber:coder dispatch+caliber:code-reviewer 审查门；配额满降级 inline 变体（SEC-05 先例）+独立审查门补位。

## 风险登记

| 风险 | 触发 | 爆炸半径 | 可逆 | 处置 |
|---|---|---|---|---|
| 负断言自伤（锚串进注释） | 实现者写「修复了 X」注释 | 验收锚假红 | 可逆 | G2 指针式注释纪律+审查门 Focus① |
| wsHealth 上报遗漏断线点 | ws.ts 改造不全 | 横幅不出现（回退 UI-5 原状） | 可逆 | Focus⑤ grep 对齐计数 |
| 横幅首连闪现 | 初值取 "down" 或 "up" | 首屏误报断线 | 可逆 | 初值 "connecting" 锚 |
| reject 留窗卡死（清窗路径全断） | 失败后无出口 | 弹窗永久滞留 | 可逆 | 成功路径清窗保持+Focus③ pending 防连点 |
| CRLF/缩进批量改伤 JSX | 脚本化编辑 | 屏文件结构性破坏 | 可逆 | G5 Edit 定点纪律 |
| GUI 真人验收缺失 | 无测试框架+无 GUI 窗 | 行为面只有静态验证 | 挂起 | 挂起项①触发器=用户 GUI 窗口 |

## 技能消费裁定

（占位——工序 4 彩排后回写）
