# UI-05 plan — UI 工程卫生（fmtSize/pathTypeLabel 收敛+SessionCard 订阅/节流+间距 token 化+死物清理）

- program：.campaign/program/sec-ui-hardening.yaml UI-05（末单元；depends UI-02/UI-04 均 done）
- 定级：ML ｜ 引擎：coding-forge ｜ 触碰面 client/ 前端 + src-tauri 单配置键
- 审计溯源：docs/reports/2026-10-01-deep-audit-findings.md 行 61（UI-12 minWidth/UI-13 间距 token/UI-16 af-brow）+行 64（P3 批无编号两项：fmtSize 四拷贝 MB 小数位不一致/SessionCard 全量订阅逐事件重渲）。
- **编号勘误（正名）**：program yaml title 尾注「UI-12/13/16/23/25/26」中 23/25/26 不存在于审计报告（报告 UI 编号止于 22，装配期编号漂移）；本 plan 以主题实义对账——fmtSize 收敛=行 64 第 1 项、SessionCard=行 64 第 3 项、间距=UI-13、af-brow=UI-16、minWidth=UI-12；「720」数值来自 charter title 本身（合法授权）。
- 侦察实录：.caliber/exec/2026-10-02-ui-05-hygiene-plan/
- learnings：ui-slice 三雷沿用（批量脚本禁令/注释防自伤/CRLF→实况 LF）；fidelity 不适用留声明

## 对齐快照

**目标重推**：四件——①fmtSize 四份拷贝（SessionCard/SendScreen fmtSize toFixed(1)不去尾、AwaitingConsentDialog fmtBytes **toFixed(0)** 不一致点、lib/format.ts formatBytes toFixed(1)+去尾 .0 共享层先例）+pathTypeLabel 双逐字拷贝（ReceiverHistory/SenderHistory）→ 收敛 lib/format.ts 单源 ②SessionCard :90 **全仓唯一裸 `useSessionStore()`**（其余 19 处全 selector 形态）整 store 订阅——awaiting/relayOffer/wsHealth/lastEvent 等七不消费切片任意变化触发整卡重渲；ws.ts transfer.progress 逐帧裸 set 零节流（recvProgress 无 ws 写点不在面）→ useShallow 11 字段+100ms 合帧 ③间距 token 零消费（--space-4/8/12/16/24/32/48 已定义于 design-tokens.css:67-75 但全 src 0 引用）+tsx 内联裸值间距 139 行（值分布 14px×33/10px×30/12px×24/8px×19/18px×16/20px×12/24px×11/4px×8/16px×8/6px×5/32px×5/28px×4/22px×4/3px×2/2px×2）→ 差集补 9 刻度+全量替换 ④af-brow 死 CSS（app.css :730-763 四选择器+节注释，全仓零消费实证）删+tauri.conf.json windows[0] 无 minWidth → 加 720。

**道层条款**：同值换形零视觉变化（间距 token 替换逐字等值——DTCG 禁就近取整）；格式化口径单源（formatBytes 唯一权威）；死物必删；渲染开销与事件频率解耦。不可妥协：节流不得改 progress 语义（单调性/终帧必达）；useShallow 字段集与原解构恰等。

**开放决策点已定**：
- D-A fmtSize/pathTypeLabel 收敛：**lib/format.ts formatBytes 现形态为唯一权威**（toFixed(1)+去尾 .0）。SessionCard fmtSize（:53-58，调 :269/:337/:338）删改 import formatBytes（:22 已 import maskSids 同源扩展）；SendScreen fmtSize（:37-41，调 :506/:538/:699）同；AwaitingConsentDialog fmtBytes（:351-356 **toFixed(0)**，调 :237/:252/:289）删改 import+调用改名——视觉变化「123 MB→123.4 MB」=审计正修；前两处变化「1.0 MB→1 MB」=统一去尾预期。pathTypeLabel 逐字同体入 format.ts（`export function pathTypeLabel(s: string | null): string`，switch 体取两拷贝现文），两屏（ReceiverHistory :16-32 调 :190/SenderHistory :22-38 调 :246）删本地定义+import，**调用零改**（同名）。**SessionCard PATH_LABEL（:29-34）不并入**——值集异构（含 udp_punch、缺 ipv4_punch/ipv6、relay 富文案「中继兜底 · 占服务端带宽」）=有意的展示变体非拷贝，语义契约不同。
- D-B SessionCard 订阅拆分：:78-90 解构改 `useSessionStore(useShallow((s) => ({ sessionId: s.sessionId, state: s.state, progress: s.progress, prev: s.prev, pathType: s.pathType, lastReason: s.lastReason, lastRetryAfter: s.lastRetryAfter, lastLocalNetHint: s.lastLocalNetHint, resumeHint: s.resumeHint, recvProgress: s.recvProgress, lastSendPaths: s.lastSendPaths })))`——zustand ^5.0.15 `import { useShallow } from "zustand/react/shallow"`（G4 零新依赖）；隔离面=store 18 数据字段中本卡不消费的恰 7 切片：awaiting/relayOffer/incomingRequest/narrative/receiverOnline/wsHealth/lastEvent（彩排账目核实）。
- D-C progress 节流（ws.ts :370-382 重写）：pending 覆写+100ms setTimeout 单飞；flush 点做三件事——`prev = lastFrame`、`lastFrame = { bytes_sent: pending, ts: Date.now() }`、`st.set({ progress, prev })`（lastFrame 语义随迁=上一**渲染**帧基点，mbps 窗口≥100ms 更稳）；清 timer 双点=disconnectWS（ws.ts :92 teardown 实名函数）与 onclose 断链路径（沿 :206 heartbeatTimer 清理先例 clearTimeout；**不新增 lastFrame 重置**——基点跨连接保持现行为，防锚误伤）。值裁定 100ms：400ms width transition 视觉平滑覆盖；25k 事件→set ≤10/s。
- D-E 间距 token：design-tokens.css 补差集 9 刻度 `--space-2/3/6/10/14/18/20/22/28`（现 4/8/12/16/24/32/48 不动；48 tsx 未消费仍保留）；139 行中**纯 0 值 9 行逐字不动**（Onboarding :214/ReceiverSettings :164/:217/Settings :127/:150/ReceiveScreen :74/:697/:921/:1198——彩排逐行实证），其余 130 行内联替换 `var(--space-N)`（auto 同 0 豁免；**非间距 px——宽高/字号/边框/圆角——零触碰**；var(--space 现 tsx 消费基线 0=审计「零消费」正身）。**app.css 88 处声明不入本单元**（审计条款=内联样式；后续候选登记 result doc）。
- D-F 死物清理：app.css `.af-brow` 四块+节注释（:730-763 连续段）整删；tauri.conf.json windows[0] 加 `"minWidth": 720`（charter 数值；minHeight 不加——无授权面，审计未提）。

**挂起项（带触发器）**：GUI 真人验收（720 窄窗布局/节流后进度观感/格式化口径观感——触发器=用户 GUI 窗口）；app.css 间距 token 化（触发器=下次 app.css 大改批）。

**前提清单**（侦察背书 2026-10-02 现跑）：lib/format.ts 已存在（formatBytes/formatTime/shortId/maskSids 四导出）；zustand ^5.0.15；SessionCard 499 行 :77-90 解构；store.ts:168 十九字段；ws.ts:46 lastFrame/:370-382 progress case/:92 disconnectWS/:206 heartbeatTimer 先例/:277 lastEvent 仅 connect.progress；design-tokens.css:67-75；tauri.conf.json windows 单条目 :14。**行号注**：行号为制坯快照，Edit 按内容定位（已知尾差：SendScreen fmtSize :37-42/RH pathTypeLabel :16-33/SH :22-39/af-brow 块尾 :760）。

## Global Constraints

- **G1 触碰面（20 文件）**：client/src/lib/format.ts、lib/api/ws.ts、tokens/design-tokens.css、app.css、src-tauri/tauri.conf.json、components/session/{SessionCard,AwaitingConsentDialog,DegradeNarrative}.tsx、components/ui/{Onboarding,ConfirmDialog,ConnectionBanner}.tsx、screens/{ReceiveScreen,SendScreen,InboxScreen,ReceiverSettingsScreen,ReceiverHistoryScreen,SenderHistoryScreen,SettingsScreen,TransferScreen,CheckupScreen}.tsx。
- **G2 行为验收锚**（沿 UI-01 降档；cwd=client/）；增量锚基线=任务开工现跑记底（本表 2026-10-02 值为制坯现跑）；负断言防自伤（注释禁含锚串）。
- **G3** 一任务恰一 commit 显式路径。**G4** 零新依赖（zustand/useShallow 为已装包内导出）。**G5** Edit 定点（139 行替换批允许带逐行断言的脚本辅助，须沿 learnings §4 纪律：universal newlines+strip 锚+改后 tsc/prettier 全验）。**G6** 收口=build+lint+format:check 全 0——T4 审查门后由**编排席**跑，gate 证据 `.campaign/evidence/sec-ui-hardening/u05-hygiene.md` 编排席产出（coder 不产证据文件）。**G7** 新 token 入 design-tokens.css 刻度区；色值零新硬编码。

## Review Focus（≤5）

1. **收敛零残留**：fmtSize/fmtBytes 定义与调用全仓 0；pathTypeLabel 定义恰 1（format.ts）+两屏 import 消费；PATH_LABEL 不并理由面成立（值集异构未动）。
2. **useShallow 恰等**：11 字段与 :78-90 原解构逐一对齐零漏；裸 useSessionStore() 全仓归零。
3. **节流语义保真**：prev=上一渲染帧（flush 点更新 lastFrame）；终帧必达（pending 非空必有 timer 在飞）；清 timer 无泄漏（disconnectWS+onclose 双点沿 heartbeat 先例；**不新增 lastFrame 重置**）；单调性不破（bytes 覆写不改序）。
4. **间距逐字等值**：var(--space-N) 数字与原 px 一致（无就近取整）；0/auto 存活；非间距属性零触碰；139→0。
5. **死物删净+单键**：af-brow 全仓 0；minWidth 恰 720 单键无 minHeight。

## 契约矩阵

| 契约 | 定义 | 消费 |
|---|---|---|
| formatBytes 单源 | D-A：三本地定义删+import 改名（AwaitingConsentDialog fmtBytes→formatBytes 视觉=审计正修）；pathTypeLabel 入 format.ts 两屏 import 调用零改 | T1 |
| useShallow 订阅 | D-B：SessionCard :78-90 改 useShallow 11 字段恰等 | T2 |
| progress 100ms 合帧 | D-C：ws.ts pending+timer 单飞+flush 三件事+dispose 清理 | T2 |
| 间距 token 化 | D-E：+9 刻度；139 行裸值→var(--space-N) 逐字等值 | T3 |
| 死物清理 | D-F：af-brow 块删净；minWidth 720 单键 | T4 |

## 任务块

### T1 — fmtSize/pathTypeLabel 收敛 lib/format.ts

画像: 性质=重构; 难度=机械; 领域词=[formatBytes, 收敛, import, pathTypeLabel]

1. format.ts 增 pathTypeLabel（两拷贝 switch 逐字）；SessionCard/SendScreen 删 fmtSize 改 import+调用改名；AwaitingConsentDialog 删 fmtBytes 改 import+调用改名；两历史屏删本地 pathTypeLabel 改 import。
2. 验证：tsc/lint EXIT=0；`grep -rn 'fmtSize\|fmtBytes' src/` =0（基线 **12 行**=定义 3+调用 9，2026-10-02 现跑）；`grep -rn 'function pathTypeLabel' src/` 恰 1（基线 2）；`grep -c 'toFixed(0)' src/components/session/AwaitingConsentDialog.tsx` =0（基线 1 :353——小数位不一致点；该文件 mbps/etaSec 面其余 toFixed **存活勿动**）；`grep -c 'PATH_LABEL' src/components/session/SessionCard.tsx` 基线现跑零增减。
3. commit：`refactor(UI-05): fmtSize 四拷贝收敛 formatBytes 单源（MB 小数位统一一位+去尾）+pathTypeLabel 双拷贝入 lib/format.ts（UI-12 前置/审计行 64）`。

### T2 — SessionCard useShallow+transfer.progress 100ms 合帧

画像: 性质=重构; 难度=集成; 领域词=[useShallow, selector, 节流, setTimeout, lastFrame]

1. SessionCard :78-90 改 useShallow 11 字段（import 行加 `import { useShallow } from "zustand/react/shallow"`）；ws.ts :370-382 按 D-C 重写（模块级 pendingProg/timer 句柄；flush 三件事；dispose 路径 clearTimeout）。
2. 验证：tsc/lint EXIT=0；`grep -rn 'useSessionStore()' src/` =0（基线 1 :90）；`grep -c 'useShallow' src/components/session/SessionCard.tsx` =**2**（import 行+调用行；基线 0）；`grep -c 'setTimeout' src/lib/api/ws.ts` 基线 3 现跑→+1（节流 timer，在 transfer.progress 路径）；`grep -n 'lastFrame = ' src/lib/api/ws.ts` 更新点恰 1（flush 内；基线 1 处 :373）。
3. commit：`perf(UI-05): SessionCard useShallow 拆订阅（全仓末位裸订阅归零）+transfer.progress 100ms 合帧节流（lastFrame 语义随迁渲染帧基点）（UI-13 前置/审计行 64）`。

### T3 — 间距 token 化（差集 9 刻度+139 行替换）

画像: 性质=重构; 难度=机械大面积; 领域词=[token, spacing, var, 差集]

1. design-tokens.css 刻度区补 9 行（--space-2/3/6/10/14/18/20/22/28: Npx 形态沿现刻度文风）；15 文件 139 行内联间距值替换 var(--space-N)（0/auto 不动；非间距 px 零触碰；已 var 15 行不动）。
2. 验证：tsc/lint EXIT=0；`grep -rnE '(padding|margin|gap)(Top|Bottom|Left|Right|Block|Inline)?:' src --include='*.tsx' | grep -v 'var(' | wc -l` =**11**（基线 139；余 11=纯 0 值豁免 9 行+`marginLeft: "auto"` 类 auto 行 2 行——**T3 实测口径修正**：原期望 9，prettier 拆行后 auto 独行入余量，D-E「auto 逐字保留」语义下 11 为真值）；`grep -rn 'var(--space' src --include='*.tsx' | wc -l` =**134**（基线 0；130 替换行经 prettier 拆行后 134 var 行——V6/G6 格式硬闸优先于行数锚）；`grep -c '\-\-space' src/tokens/design-tokens.css` =基线+9（现跑记底）；prettier --check 16 文件净。
3. commit：`refactor(UI-05): 间距 token 化——差集 9 刻度入 design-tokens+139 行内联裸值全量替换 var(--space-N) 逐字等值（UI-13）`。

### T4 — af-brow 死 CSS 删+tauri minWidth 720

画像: 性质=清理; 难度=机械; 领域词=[死 CSS, 删除, minWidth, tauri.conf]

1. app.css :730-763 af-brow 四块+节注释整删；tauri.conf.json windows[0] 加 `"minWidth": 720`。
2. 验证：`grep -c 'af-brow' src/app.css` =0（基线 4）；全仓防回归（**仓根 cwd 执行**——brace glob 在 grep --include 不展开，须显式四枚）：`grep -rn 'af-brow' --include='*.css' --include='*.tsx' --include='*.ts' --include='*.rs' client/ tools/` =0（彩排实证现基线仅 app.css 4 处）；`grep -c 'minWidth' src-tauri/tauri.conf.json` =1（基线 0）；tsc/lint EXIT=0（惯性）+prettier --check app.css 净。
3. commit：`chore(UI-05): af-brow 死 CSS 四块删净（全仓零消费实证）+tauri 窗口 minWidth 720 下限（UI-16/UI-12）`。

## 执行编排

coding-forge；串行 T1→T2→T3→T4；brief+dispatch+审查门；配额满降级 inline 先例（executing-plans 降级位见技能消费裁定；降级时 ledger 落点=.caliber/exec/2026-10-02-ui-05-hygiene-plan/progress.md 与主路同账本）。**G6 收口与 gate 证据落点**：T4 审查门后由**编排席**跑收口四闸——`npm run build`+`npm run lint`+`npm run format:check` 全 0+`git diff --name-only <T1^>..HEAD` ⊆G1 20 文件；gate 证据编排席产出。

## 风险登记

| 风险 | 触发 | 爆炸半径 | 可逆 | 处置 |
|---|---|---|---|---|
| 去尾口径被误判回归（1.0 MB→1 MB） | GUI 观感比对旧截图 | 视觉口径变化 | 可逆 | D-A 裁定预期内+Focus① 审查申报 |
| 节流 timer 泄漏/终帧丢失 | dispose 竞态/pending 清空时机 | 进度条停摆最后一帧 | 可逆 | Focus③ 终帧必达推演+dispose 清理 |
| useShallow 漏字段 | 11 字段清单手误 | undefined 渲染崩溃 | 可逆 | Focus② 恰等核对+tsc |
| 139 行替换手误 | 大面积批量 | 布局漂移 | 可逆 | G5 脚本纪律/逐字等值锚+build 兜底 |
| 720 窄窗布局破相 | 小窗实测缺失 | 局部溢出 | 可维 | 审计「断点链完整」肯定项+GUI 挂起兜底 |

## 技能消费裁定

（2026-10-02 工序 4 彩排回写；routing.yaml task 行已换 UI-05 域，routes 五条引擎级可沿）

- **test-driven-development（降档语义逐字）**：RED=任务开工现跑 grep 锚记基线；GREEN=改后复跑达标；字面测试文件豁免（前端零测试框架实证，brief 显式禁建）。**死锁警示（本单元彩排实证）**：锚自身算术缺陷会把降档 TDD 放大为死锁（GREEN 永红且 TDD 禁改测试）——本 plan 四组锚缺陷已回写修正（toFixed(0) 口径/useShallow 恰 2/T3 终值 9 与 130/显式 --include），执行者遇锚红先复核锚口径再疑代码。
- **特征测试豁免**：flash 纪律 9（重构前补特征测试）与 G4 零新依赖冲突 → 豁免；行为风险（节流观感/720 窄窗布局/去尾口径观感）由 GUI 真人验收挂起项承接——豁免代价已声明。
- **verification-before-completion**：逐锚现跑贴输出；只验「跑了命令」不验「锚有效」——锚有效性由彩排+回写兜底；收口四闸编排席执行（执行编排节）。
- **flash-model-code-discipline**：dispatch 注入保留；纪律 4（禁批量脚本）对 T3 139 行的豁免通道=G5（learnings §4 带逐行断言的脚本+改后 tsc/prettier 全验）；验证命令槽位字面=`npx tsc --noEmit`+`npm run lint`（cwd=client/）。
- **executing-plans**：仅配额满 inline 降级路径消费（先例 SEC-06/UI-01 T6）；caliber 编排优先，worktree/禁主分支条款降级场景豁免；ledger 落点同主路账本。
- **code-review**：审查门 Standards+Spec 双轴，Review Focus 1-5 即 Spec 轴输入；diff 审查对 plan 字面契约错误结构性失明——彩排已兜。
