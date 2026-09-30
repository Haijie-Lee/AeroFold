# 症状类修复 plan 的选材锚定纪律：429 修错了链（2026-10-01）

## 事件

批0（2026-10-01-batch0-ui-fixes）T2 任务修 TODO 挂账「429 错误展示 retry_after_seconds（rate limit exceeded 用户无重试窗口指引）」。plan 选材把症状面锚到 **Rust CmdError 链**（rest.rs parse_envelope → CmdError 扩字段 → sessionStore.lastRetryAfter → SessionCard 后缀），T2 按契约落地（commit `8f20929`），四门全绿、7 测试 RED→GREEN——**但修的不是用户撞 429 的那条链**。

编排者复核发现：用户事故现场是发送屏 pair 流（SendScreen → `pairPrepare`/`pair`），走 **client/src/lib/api/rest.ts 的 TS fetch 层**，其全部 14 处 `if (!res.ok) throw new Error(\`<prefix> failed: HTTP ${res.status}\`)` **从不读响应体**，服务端 429 信封里的 `details.retry_after_seconds` 从未到达用户。T2 修的 invoke/CmdError 面是「同名机制的另一条路径」，覆盖的是 sendStart 等 Rust 命令链——用户那条原样漏着。

处置：执行中复量立 T2b 补充任务（commit `bbef867`）：rest.ts 新增 `httpFail` helper 解析错误信封（message + retry_after_seconds → 错误文案追加「（约 N 秒后重试）」），14 站点全扫替换，SendScreen 零改动（errText 直接呈现新文案）。

## 根因

**点修不扫面类失误的 plan 选材变体**。选材从「症状关键词」（429/rate limit）出发找「机制所在层」（错误信封解析 = Rust rest.rs parse_envelope），而未从「用户操作序列」（点发送 → pairPrepare → pair 的 TS fetch）端到端追到症状实际显现处。本客户端 REST 调用存在**双链**：TS fetch 面（rest.ts，pair/allowlist 等）+ Rust invoke 面（rest.rs/commands.rs，sendStart/resume 等）。修一条 = 用户那条可能原样留着。

与 bundle-first 共性根因 #2（点修不扫面）同族，但发生在 **plan 选材相位**而非热修相位。值得记录的新事实：**工序 4 彩排（confusion-hunt）抓不到这类漏锚**——彩排 agent 只读 plan 不读代码，plan 内部自洽（契约/测试/门齐全且全绿），漏的是 plan 外的事实层对应关系。盲区在工序 1 选材，不在工序 4。

## 纪律（症状类修复 plan 选材三问）

凡「用户看到 X 没有 Y」类症状修复任务，选材第一步不是找机制层，而是：

1. **用户撞这个症状时执行的是哪个函数？**——从用户操作序列端到端追到症状实际产生的那一行代码（本案 = rest.ts 的 throw 行），锚定它。
2. **该机制有几条链/几种形态？**（TS fetch + Rust invoke；浏览器态 + 壳内态；demo 线 + 真线）——逐链核对症状是否同形显现，plan 契约矩阵必须覆盖用户走的那条，其余链同扫或显式豁免留痕。
3. **修完后用户那条链上症状文案长什么样？**——写到契约矩阵消费点，防「机制修了、展示面没接上」。

## 副件：format:check 潜伏债的任务级收窄判例

T1 执行中发现 main 上 7 文件 `npm run format:check` 红、但与 main 逐字节一致（无 diff 的潜伏债，prettier 3.9.9 口径漂移）。裁定：**任务级 format:check 收窄为本任务触碰文件**（`npx prettier --check <files>`），存量债登 TODO 归批3 集中漂洗。收窄的两层理由：① 防本批任务被无关存量红阻塞/交叉污染；② 7 文件内含本批 T2/T4 的逐字锚点（如 App.tsx:240），现在漂洗会漂走锚点。判例约束：收窄只对「与 main 逐字节一致的存量红」合法，本任务新增红必须修。

## 平台级回写注册（待批级收尾执行）

「选材三问」对 plan-forge 工序 1（选材）清单平台级可复用 → 批级收尾时向 `F:\workspaces\caliber-suite` 的 plan-forge/checklists.md 回写一条（带本实证出处）；改源后须卸载+重装插件生效，批执行中不动插件安装态。彩排盲区事实（confusion-hunt 抓不到 plan 外事实层漏锚）同步供 ritual Step 1 清单评估。

## 实证

- T2 commit `8f20929`（CmdError 链，门全绿但非事故路径）；T2b commit `bbef867`（rest.ts +39/-14，httpFail + 14 站点全扫，grep 双计数 0/15）
- 漏锚现场（修前）：client/src/lib/api/rest.ts `:150`/`:173` `throw new Error(\`...HTTP ${res.status}\`)` 不读响应体
- 复量登记：.caliber/exec/2026-10-01-batch0-ui-fixes-plan/progress.md「执行中复量」行
- 同族前科：2026-09-28-bundle-first-real-acceptance-lessons.md 共性根因 #2（热修相位实例）
