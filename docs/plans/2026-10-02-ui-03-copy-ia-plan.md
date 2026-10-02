# UI-03 plan — 文案与 IA 收口（集中映射+FR 撤侧栏+Onboarding 修正+密钥框 label）（UI-10/11/18/20+P3-FR）

- program：.campaign/program/sec-ui-hardening.yaml UI-03（depends UI-01 已 done）
- 定级：ML ｜ 引擎：coding-forge ｜ 触碰面 client/ 前端
- 审计溯源：docs/reports/2026-10-01-deep-audit-findings.md UI-10/11/18/20（:61）+ P3「FR 编号上侧栏」条（:64；**正名：报告无 UI-27 编号，title 的 UI-27 即 P3 该条**）
- 侦察实录：.caliber/exec/2026-10-02-ui-03-copy-ia-plan/
- learnings：ui-slice 三雷沿用（本会话已读全文）；fidelity 不适用留声明

## 对齐快照

**目标重推**：四件——①状态枚举英文直渲 ×4（InboxScreen:325/:425、ReceiverHistory:187、SenderHistory:243）+错误码裸奔 ×12（`${code}：${maskSids(msg)}` 形态中文缺位）→ 集中中文映射（PHASE_TEXT 模式扩展：11 相位+历史态+码闭集；未命中回退原码）②FR 编号撤出侧栏（App.tsx nav cap 两处 :69/:78）③Onboarding：每次启动必弹（App.tsx:555 零持久化）+陈旧文案两处（:138 镜像备份缓存已删/:182「允许发送」开关不存在）→ 仅首启持久化+文案修正 ④密钥输入框补 label（SendScreen:555-563 placeholder-only）。

**道层条款**：用户可见面中文化且未命中回退原码（禁吞错）；**message 面不得以映射绕开 maskSids（G4 脱敏纪律——映射只及 code 不及 message）**；IA 面禁内部编号外露；引导仅首启。不可妥协：STRICT_CODE_TEXT 局部表零动（Rust 单源镜像注释自洽）；12 码点转换形态机械不变（仅 code 段换 `codeText(code)`）。

**开放决策点已定**：
- D-A 集中位置：新建 `client/src/lib/copy.ts`（无 i18n 框架——组件局部映射表先例的集中化落点）；导出 `PHASE_TEXT: Record<string,string>`（11 相位全量+服务端历史态并集）、`CODE_TEXT: Record<string,string>`（客户端可见码闭集**25 码=commands/rest 10 distinct（commands.rs 字面量 6+fallback_code 4 于 :235-243）+send_error 9（send_engine.rs:150-163）+recv_error 6（recv_answer.rs:121-131）**——彩排现跑枚举修正，逐码列清单进 copy.ts 注释各带来源锚；TS 侧 UNKNOWN 兜底不入表（fallback 语义已盖））、`phaseText(s: string): string`（未命中返原串）、`codeText(c: string): string`（未命中返原串）。
- D-B SessionCard 私有 PHASE_TEXT/STRICT_CODE_TEXT 零动（本单元不重构既有局部表——只服务新消费点；避免 :248 条件渲染语义变化）。
- D-C Onboarding 首启键：`aerofold.onboarding.v1`（沿 `aerofold.*.v1` 先例）；App.tsx 初值 `useState(() => !localStorage.getItem("aerofold.onboarding.v1"))`；关闭时（setObOpen(false) 全部路径或 Onboarding 关闭回调）setItem("1")。
- D-E 文案修正：:138 删「· 镜像备份缓存」段（镜像缓存卡 D6 已移除）；:182 句改写为实况（实读上下文与 SettingsScreen 三开关实况定稿文案，报告申报）。
- D-F 密钥框 label：`aria-label="接收密钥或分享链接"` + 卡内加可见 label 行（沿「目标接收端」卡既有标题形态——实读定形，最简=复用卡头标题语义不加新行则申报理由）。

**挂起项（带触发器）**：GUI 真人验收（映射文案观感/Onboarding 首启实效——触发器=用户 GUI 窗口）。

**前提清单**（侦察背书）：PHASE_TEXT 私有形态 SessionCard:34-39；SessionPhase 11 值 store.ts:45-55；12 码点清单（SessionCard :129/161/193/207/366/383-384、ReceiveScreen:1405、InboxScreen:193/206、SenderHistory:72/94/155、SettingsScreen:66/77/88——15 行实数以现跑为准）；localStorage 键仅 rest.ts 两键；FR- 用户可见仅 App.tsx:69/78。

## Global Constraints

- **G1 触碰面**：client/src/lib/copy.ts（新） + client/src/screens/{InboxScreen.tsx,ReceiverHistoryScreen.tsx,SenderHistoryScreen.tsx,SendScreen.tsx,ReceiveScreen.tsx,SettingsScreen.tsx} + client/src/components/session/SessionCard.tsx（仅 12 码点中的 6 处转换，PHASE_TEXT/STRICT_CODE_TEXT 定义零动） + client/src/App.tsx + client/src/components/ui/Onboarding.tsx。此清单外零触碰。
- **G2 行为验收锚**（沿 UI-01 降档）：锚带基线现跑+tsc/lint exit 0；负断言防自伤；**所有 grep 验证命令 cwd=client/**（T2 的 client/src 全仓口径除外——自仓根跑）。
- **G3 commit**：一任务恰一 commit 显式路径。
- **G4' 脱敏不绕开**：codeText 只替换 code 段；`maskSids(err.message)` 段零动（diff 逐点核）。
- **G5/G6/G7**：沿 UI-01/UI-02（Edit 定点/build+lint+format:check 收口/token 纪律本单元无新 token）。

## Review Focus（≤5）

1. **G4' 面逐点核**：15 码点（以现跑实数为准）每处仅 code 段换 codeText——maskSids 段字节零动。
2. **fallback 语义**：未命中返原串（禁吞/禁空串）；映射键与 Rust/Go 现文码逐字核对（闭集失配=静默失效）。
3. **状态直渲 4 点**：换 phaseText 后 chip 样式/布局零变（仅文本内容）；服务端历史态值域覆盖（HistoryItem.state 裸 string——映射未命中回退保底）。
4. **Onboarding 首启实效**：setItem 覆盖全部关闭路径（**彩排实枚举=2 条：Onboarding「稍后再说」onClose+连接成功 onPick，无遮罩关闭路径**）；demo（浏览器）形态 localStorage 可用；App:619 重开按钮再关幂等无害。
5. **SessionCard 私有两表零动**（D-B）——diff 核定义区零行。

## 契约矩阵

| 契约 | 定义 | 消费 |
|---|---|---|
| `lib/copy.ts` | `PHASE_TEXT: Record<string,string>`（11 相位+历史态并集中文）+`CODE_TEXT: Record<string,string>`（码闭集中文）+`export function phaseText(s: string): string { return PHASE_TEXT[s] ?? s }`+`codeText` 同形 | T1 产、T2 消费 |
| 码点转换形态 | `${err.code}：${maskSids(err.message)}` → `${codeText(err.code)}：${maskSids(err.message)}`（**仅 code 段替换**） | T2 十五处（现跑实数） |
| `aerofold.onboarding.v1` | 首启判据键；App.tsx 初值惰性读；关闭全路径 setItem("1") | T3 |
| App.tsx cap 两处 | `cap: "FR-7.2 · 失败重试"`→`cap: "失败可重试"`；`cap: "FR-5.7 · 残留清理"`→`cap: "残留可清理"`（数据行纯文案） | T3 |

## 任务块

### T1 — copy.ts 集中映射（新建）

画像: 性质=新增; 难度=机械; 领域词=[文案映射, PHASE_TEXT, CODE_TEXT, fallback]

1. 新建 client/src/lib/copy.ts（契约逐字；PHASE_TEXT 11 相位中文=沿 SessionCard:34-39 既有 4 条+补 7；历史态并集补齐；CODE_TEXT 按侦察码清单逐码中文——每码一行注释标注来源文件行号锚）。
2. 验证：tsc/lint EXIT=0；`grep -c 'PHASE_TEXT\|CODE_TEXT' src/lib/copy.ts` ≥6（基线 0）；`grep -c 'phaseText\|codeText' src/lib/copy.ts` ≥4（基线 0）。
3. commit：`feat(UI-03): lib/copy.ts 集中中文映射——PHASE_TEXT 全相位+CODE_TEXT 码闭集+未命中回退原串（UI-10 前置）`。
技能消费: [test-driven-development(降档), verification-before-completion, flash-model-code-discipline]（预绑定）

### T2 — 消费面接线（4 态点+15 码点）

画像: 性质=修bug; 难度=机械; 领域词=[状态直渲, 错误码, 接线, 脱敏]

1. 四态点换 `{phaseText(row.state)}`（InboxScreen :325/:425 行内 `row.state`、ReceiverHistory/SenderHistory :187/:243 为 `s.state`——**变量名按各文件实文**）；码点转换（**彩排修正**：SenderHistory 编辑点在渲染行 :113/:189/:285——:72/:94/:155 是存储点非转换点；SessionCard **仅 import codeText 禁连带 phaseText**（:219 局部变量同名遮罩）；SC:368 strict_mode_blocked 与 SC:383-384 段**预期 no-op 申报**（前者属 STRICT_CODE_TEXT 域无键命中/后者纯中文无码）；其余 10-12 处 `${err.code}` 段换 `codeText(err.code)`，**maskSids 段字节零动——G4'**）。
2. 验证：tsc/lint EXIT=0；`grep -c 'phaseText(' src/screens/InboxScreen.tsx src/screens/ReceiverHistoryScreen.tsx src/screens/SenderHistoryScreen.tsx` 各 ≥1（基线 0）；`grep -rc 'codeText(' client/src | grep -v ':0'` ≥6 文件（基线 0）；**G4' 锚（彩排修复：-r+全形态）**：`grep -rc 'maskSids(' src/ | awk -F: '{n+=$2} END {print n}'` 较基线（现值 7——err.message 3+e.message 4）**零减**；另注：SenderHistory :113/:189 渲染处 message 段存量未过 maskSids（**存量缺口非本批引入，申报不动**）；SessionCard 私有两表定义区 diff 零行（报告论证）。
3. commit：`fix(UI-03): 状态枚举 4 点+错误码 15 点中文接线（codeText/phaseText 未命中回退；maskSids 面零动）（UI-10）`。
技能消费: [同 T1]

### T3 — FR 撤侧栏 + Onboarding 首启与文案 + 密钥框 label + 收尾

画像: 性质=修bug; 难度=集成; 领域词=[侧栏, onboarding, localStorage, label, aria]

1. App.tsx cap 两处（契约逐字）。
2. App.tsx:555 区初值惰性读+关闭全路径 setItem；Onboarding.tsx :138 删镜像段+:182 改写实况文案（D-E；申报定稿）。
3. SendScreen:555-563 input 补 `aria-label="接收密钥或分享链接"`+可见 label（D-F 实读定形申报）。
4. 验证：tsc/lint EXIT=0；`grep -c 'cap: "FR-' src/App.tsx` =0（**彩排修复：原 `FR-` 全文锚含注释 7 行不可满足**；cap 前缀口径基线恰 2——负断言防自伤：新注释禁含 FR- 串）；`grep -c 'aerofold.onboarding.v1' src/App.tsx` ≥2（基线 0；**setItem 钉在 App.tsx 关闭路径**——初值惰性读+关闭写入同文件，锚才成立）；`grep -c 'aria-label="接收密钥' src/screens/SendScreen.tsx` =1（基线 0）。
5. commit：`fix(UI-03): FR 编号撤出侧栏+Onboarding 仅首启持久化与陈旧文案修正+密钥框 label（P3/UI-11/UI-18/UI-20）`。
技能消费: [同 T1]

## 执行编排

coding-forge；串行 T1→T2→T3（T2 依赖 T1 导出；T3 独立后置收尾）；brief+dispatch+审查门；配额满降级 inline 先例。

## 风险登记

| 风险 | 触发 | 爆炸半径 | 可逆 | 处置 |
|---|---|---|---|---|
| 码闭集失配（Rust 码漂移） | 现文核对缺漏 | 该码回退英文原码 | 可逆（降级即设计） | fallback 语义保底+Focus② |
| G4' 绕开（误动 message 段） | 批改失手 | 脱敏面破坏 | 可逆 | Focus① maskSids 计数零减锚 |
| Onboarding 关闭路径漏 setItem | 路径枚举不全 | 次启复弹 | 可逆 | Focus④ 全路径论证 |
| chip 文案变长溢出 | 中文长于英文 | 布局轻微挤压 | 可逆 | 文案取短语；GUI 挂起 |
| localStorage 不可用（极端） | 隐私模式 | 引导每次弹=回退现状 | 可逆 | 裸用同 rest.ts 先例（仓库无 try/catch 包裹先例——彩排核）；异常由浏览器默认行为兜底 |

## 技能消费裁定（工序 4 彩排回写，2026-10-02）

| 任务 | 建议 | 裁定 | 理由 |
|---|---|---|---|
| T1-T3 | test-driven-development | 降档采用（RED=锚基线现跑/GREEN=改后达标；brief 注入降档条款禁建测试文件） | G2 降档裁定 |
| T1-T3 | verification-before-completion | 采用（预绑定；两破损锚已修——取证命令可跑） | evidence-before-claims |
| T1-T3 | flash-model-code-discipline | 采用（预绑定，两步法注入；纪律 5 直命中同串多点风险——SettingsScreen :66/77/88 三行同串） | 读验改/唯一上下文 |
| 收尾 | executing-plans | 条件弃用（仅配额降级 inline 分支启用；Ruling 机制承接 T2 裁定点） | dispatch 主路径互斥 |
| T1-T3 | code-review | 非 skill 消费（审查席 subagent） | — |

彩排点位全处置：**硬伤 1**（FR- 锚不可满足→cap 前缀口径）｜锚破损 1（G4' 缺 -r+单形态→全形态计数现值 7）｜计数错位 1（码闭集 8→25 逐码三锚）｜②5（SH 渲染行锚/SC 特形 no-op 预期/import 遮罩/遮罩路径不存在/try-catch 先例落空→风险表改「实读先例，无则裸用同 rest.ts」）｜引用错位 1（invoke.ts→三 Rust 锚）｜cwd 声明。审计文件：本节内联。
