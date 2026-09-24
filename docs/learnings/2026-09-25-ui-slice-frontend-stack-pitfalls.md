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
