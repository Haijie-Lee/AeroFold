# 2026-09-25 UI 线开工首日的三个坑（Tailwind 静默变体 / TS7 peer 墙 / 重启暂停纪律）

> 类型：坑档案 + 流程纪律（aerofold-ui 程序 U-UI-01 plan 制坯期，plan 自审与选材实测）
> 触发场景：写 `client/` 前端脚手架；Tailwind v4 变体 + 自定义类组合；升级 TypeScript/ESLint；ZCode 中途重启暂停

## 1. Tailwind v4 的 `hover:` 变体不能作用于自定义类——静默无效

U-UI-01 plan 初稿在导航按钮写了 `hover:af-panel`（af-panel 是 app.css `@layer components` 里的自定义类）。**不报错、不生效**：Tailwind 的 variant 前缀只对 utility（含 arbitrary value 如 `bg-[var(--x)]`）生成，对自定义类名静默跳过。

- 修法：`hover:bg-[var(--color-bg-muted)]`（arbitrary value 走 utility 通道，合法）。
- 危险等级：静默失败类——构建全绿但交互态丢失，code review 不易看破。
- 推论：凡自定义组件类要配状态变体，要么在 CSS 里手写 `:hover`（本工程语义类层做法），要么把属性换成 arbitrary value utility。

## 2. TypeScript 7.0.2 已发布但被 typescript-eslint peer 墙挡住——前端栈钉版先查 peer

2026-09-25 实测：`npm view typescript version` = **7.0.2**（Go 化新编译器），但 `typescript-eslint@8.70.1` 的 peer 声明 = `typescript >=4.8.4 <6.1.0` → 装 TS7 + typescript-eslint 8 会在 eslint 启动期炸。同理 Vite 8 / ESLint 10 均为最新 major。

- 修法（已进 U-UI-01 plan 契约矩阵）：typescript 钉 `~5.9.3`（5.x 尾巴）、eslint 钉 `^9.39.5`；react 19.3 / vite 8.3 / tailwind 4.3 取最新稳定对。
- 通用纪律：**前端钉版前先 `npm view <pkg> peerDependencies`，不以「npm latest」为钉版依据**——生态兼容面比版本号新旧更硬。

## 3. ZCode 中途重启的暂停纪律（campaign 双线编排场景）

用户在 U-UI-01 in_progress 时要求重启 ZCode。安全暂停三步（本次实测顺序）：

1. 确认**零后台进程**（npm/tauri/cargo 均未启动）、**零在途子代理**、**零未收口状态写**——都有则先收口或等其结束；
2. 落**续跑指针**到 `.campaign/program/<program>-resume-note.md`：program 状态机（program.py status）只记得单元级状态，编排会话的微观在途态（plan 成稿未彩排、分支未切、裁定备案）必须显式落盘，否则重启后凭会话记忆必丢；
3. 回复用户暂停点状态摘要（哪些是持久态/哪些丢得起）。

重启后：先读 resume-note 与 `program.py status` 对账，再恢复循环——**不凭重启前的会话记忆直接动手**。

## 4. 批量脚本改 client/ 源文件：CRLF、缩进不整齐、insert 索引三雷

2026-09-25 晚给 11 处表格批量包滚动容器，脚本路线连败三轮才收敛，证据链：

1. **CRLF**：本仓 win checkout 为 CRLF。`read_text(newline="")` 保留 `\r` 后，
   正则行尾锚 `[ \t]*$` 全失配——而 `strip()` 系断言同时通过，两种行为交错
   出现，极易误诊成「锚写错了」反复改正则；
2. **缩进不整齐**：个别屏文件表格开闭标签缩进自身不匹配（开 14 空格闭 30
   空格一类），「闭标签与开标签同缩进」锚会跨块匹配，把两张表连同结构闭标签
   包进一个 wrapper，JSX 直接破；
3. **insert 索引语义**：`list.insert(i, x)` 落在位置 i、原 i 号元素后移——
   「插到表格前」写成 `insert(table_idx)` 就插到了表格**后**，本次中招两次
   （wrap 开标签落进 `<table>` 之后）。

改走「定点行号 + 行内容断言 + 每步 tsc/浏览器复验」后一次收敛。**纪律：批量
结构编辑源文件优先 Edit 工具或定点行号断言脚本；必须用正则时先按 universal
newlines 读入、锚用 `strip()` 不用 `$`；已被脚本改坏的文件不做「逆变换考古」
（本次多轮 forward/inverse 推演全败），直接 dump 现状定点修。**

## 5. CSS 注释内嵌 token 字面量双雷：`*/` 提前闭合 + 负断言自伤（2026-09-26）

onboarding 移植的节注释把旧 token 名逐字写进注释：
`/* …移植；--seed-*/--font-disp/--radius 按语义… */`。两处炸：

1. `--seed-*/` 里的 `*/` **提前终止 CSS 注释**，剩余注释文本变裸 CSS：prettier
   把垃圾文本重排成选择器串，`.af-onboarding-mask {` 被并入垃圾选择器列表——
   浏览器整条规则判无效丢弃（mask 失样式）。tsc/eslint/prettier --check **全绿**，
   唯浏览器实测可见；
2. 同轮 V9 负断言（禁串残留扫描期望 0）变红——命中行正是注释本身：**断言自伤**
   （与 2026-09-22 plan-dictated-text「规则定义自嵌」同族，CSS 形态下自伤是双份的：
   断言与样式表同时中招）。

修复 = 注释改指针式（不嵌 token 字面量、只写族名；注释内禁 `*/` 序列）。**纪律：
CSS 注释内禁止枚举含 `*`/`/` 的 token 字面量（尤其 `--x-*/` 形态）；「禁串残留」
类负断言的解释注释不得含该禁串——指针式注释或白名单行号二选一。**
