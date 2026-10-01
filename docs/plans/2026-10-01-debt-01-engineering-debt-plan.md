# DEBT-01 工程清债 plan（ML 级 · coding-forge 路径）

- brief：.campaign/program/DEBT-01-brief.md（选材侦察 2026-10-01 实测）
- 引擎：caliber:coding-forge（代码主导 + git）；分支隔离 `2026-10-01-debt-01-engineering-debt`
- 台账：.caliber/exec/2026-10-01-debt-01-engineering-debt-plan/progress.md

## 对齐快照（ML 级=阶段 1 方案确认记录）

**目标重推**：lan-resume-b 程序 W3 末位单元——四项登记债一次性清零 + CI 段一闸恢复，
零功能新增，生产语义零变更。成功判据=验证矩阵（§V）全绿且 TODO 对应行可标 closed。

**道层条款**：
- 价值排序：flake 可靠性（三次目击升格必修）> 闸恢复（CI 常绿防线）> 存量重排（fmt/prettier）。
- 不可妥协项：①生产语义零变更（fmt/clippy/prettier 均为语义保持变换；clippy 六处手工修
  须语义等价）；②超时路径测试窗**不得**放宽（放宽=测试意图被破坏）；③闸链逐层验证
  （fmt→clippy→test 每层全跑，ui-real-core 教训 2）。
- 失败的形状：换档波及超时路径测试致其等待 2-3s 才断言（测试变慢且意图漂移）；clippy 修
  复改变 usage 上报条件语义；fmt 重排后 workspace 测试红。

**开放决策点+方案选定记录**：
- D1（flake 修法）：新增 `Windows::relaxed()` 档 vs 复用 `Windows::contract()`。**选定
  contract()**——判例：controller_promotion_happy_path（controller.rs:1462）与
  controller_stats_cross_path（:1579）两个 promote 断言测试已在 contract() 上零 flake
  运行多批，contract 窗（punch 3s/handshake 5s/fpx 5s/freeze_ack 2s，controller.rs:46-55）
  全部 < GUARD 10s（:1008）且为截止非延时（happy path 不变慢）；零新 API，对齐已验证
  稳定模式。三次目击均为 `Windows::fast()`（handshake 800ms/freeze_ack 300ms）测试。
- D2（G1 修法）：轮询最终一致（counterDelta 判例移植，cmd/server/main_test.go:288-299）
  vs 重排 handler 内计数顺序。**选定轮询**——根因是 metrics 端点立读竞速（presence 可见
  先于计数器落地），生产代码无缺陷，测试面修。
- D3（STUN 等待窗）：2s→5s（纯调度延迟量级，TODO 行既定候选）。

**挂起项（带触发器，本单元不消化）**：transport-quic punch 系 flake（第三目击即修）；
mock_http 应答器提取（下次测试基建批）；QUIC 多流并行（吞吐不达 NFR）；CI push 通道
（网络恢复后 push，row 41）。

**前提清单**：①零在途分支窗口（RB-03 已收，git 干净仅 .full-review/ 与
tools/count_loc.py 两未跟踪件）；②F: 盘构建前 ≥10G（df 预查）；③基线实测（2026-10-01）：
fmt 165 处 diff、clippy 6 error（transport-relay）、prettier 7 文件、gofmt 0；④ECS ssh
通道可用（G1 集成验证用）。

## Global Constraints

- G1 生产语义零变更：所有 diff 限于测试文件、格式重排、lint 等价重构、CI workflow 文本。
  **数据面铁律注记**：本单元按 charter（lan-resume-b.yaml DEBT-01 标题明定「整仓
  fmt/clippy 存量」）授权触碰 crates/ 重排面——gate 证据须记 diff 面清单 + 语义等价
  论证；server/internal/relay/ 与 tools/quicprobe 仍零触碰。
- G2 超时路径测试窗不动：controller.rs 中 12 处 `Windows::fast()` 保留（清单见 T1）。
- G3 闸链逐层（域=任务触碰面）：每任务按其触碰面跑 fmt→clippy→test 链（-p 级或文件
  级）、「链跑完」判据=触碰面绿；全仓 fmt 的 165 处存量红在 T3 前是已知基线，不构成
  T1/T2 阻塞——全仓绿只在 T3 判定。
- G4 commit 只显式路径 add（既有纪律）；.campaign/.caliber 不入 git。
- G5 删除/构建前 `df -h /f` + tasklist 核无构建进程（AGENTS.md 清理纪律）。

## Review Focus（查过且要钉的失效模式）

1. **换档误伤超时路径**——T1 后 `grep -c "Windows::fast()" controller.rs` 必须 = 12
   （T1 验证锚钉死）。
2. **clippy 修复语义漂移**——conn.rs usage 上报的 `sent > 0` 门槛与 eprintln 内容逐字
   保留；tests.rs Params 字段值逐字搬运（T2 逐处对照锚）。
3. **fmt 波及 src-tauri**——根 workspace `cargo fmt --all` 不得触碰 client/src-tauri/
   （非 root workspace 成员；T3 验证锚：src-tauri git 零 diff）。
4. **prettier 溢出清单**——只许 --write 显式 7 文件路径（禁 `--write src` 全量，防第 8
   文件意外入 diff）。
5. **G1 helper 口径**——wsInboundMetricDelta 与 wsInboundMetric 同 baseURL/typ/result
   形参序，delta 语义 = 终值 − snap。

## 契约矩阵

| 契约 | 定义点 | 消费点 | 形态 |
|---|---|---|---|
| `Windows::contract()`（既有，pub(crate) const fn） | controller.rs:140-147 | T1 六测试实参 | 窗值 punch 3s/handshake 5s/fpx 5s/freeze_ack 2s |
| `wsInboundMetricDelta(t *testing.T, baseURL, typ, result string, snap, want float64, wait time.Duration) float64` | T5 新增（ws_inbound_integration_test.go，紧随 wsInboundMetric 定义后） | T5 G1 测试 | 轮询 10ms 间隔，达 want 即返，超时返终值 |
| counterDelta 等待窗 5s | main_test.go:360/:402/:454 三处实参 | T5 | `2*time.Second`→`5*time.Second` |
| CI 段一三闸步骤 | client-smoke.yml（T6 改写） | T6 | fmt --check --all → clippy -D warnings → test --workspace |
| 六 commit 划分 | 本 plan §C | coding-forge | 见 §C |

## 任务块

### T1 Rust flake 修：六测试窗 fast()→contract()

画像: 性质=修bug; 难度=机械; 领域词=[rust, transport-quic, controller, 测试时序, flake]

**步骤**：
1. `crates/aerofold-transport-quic/src/controller.rs` 测试模块内，六个测试函数体内的
   `Windows::fast()` 实参改为 `Windows::contract()`（按函数名边界定位，不按行号）：
   - `controller_fallback_on_quic_kill`（体内 1 处，start_against_manual 实参）
   - `controller_consumed_prefix_reported`（1 处，start_pair 实参）——升格必修主靶
   - `controller_double_switch_no_dup`（1 处，start_against_manual 实参）
   - `controller_decision_log_records_promote_and_fallback`（1 处）
   - `controller_symmetric_freeze_guest_relay_prefix_order`（**2 处**：manual_guest_symmetric
     实参与 start_with_windows 实参，必须同改——manual/host 窗一致性）
2. 在 `controller_consumed_prefix_reported` 的 start_pair 行上方加一行注释：
   `// 窗档=contract（fast 的 800/300ms 真时钟在并行负载下挤爆晋升链，三次目击 flake；对齐 promotion_happy_path 稳定判例）`
3. **保留不动**（超时/窗口语义测试，共 12 处 fast()，逐测试分布）：controller_relay_only_when_punch_never（2）、
   controller_fpx_timeout_disables（1）、controller_handshake_timeout（3，含 1 处 elapsed 对窗断言）、
   controller_no_panic_on_drop（2）、controller_freeze_abort_count_mismatch（1）、
   controller_freeze_ack_timeout（2，含 1 处 elapsed）、controller_freeze_quic_death（1）。

**Interfaces**：Consumes=Windows::contract()（既有）；Produces=六测试换档。

**验证期望**：
- `grep -c "Windows::fast()" crates/aerofold-transport-quic/src/controller.rs` → `12`
- `grep -c "Windows::contract()" crates/aerofold-transport-quic/src/controller.rs` → `10`
  （存量 4 处：:325 生产 start() 默认档、:1462/:1579/:1882 三个既有测试；加新 6）
- `cargo test -p aerofold-transport-quic` → exit 0，`test result: ok. 0 failed`
- 行宽防溢出：`fast()`→`contract()` 增 5 字符，若触碰行因此超 rustfmt max_width，
  `cargo fmt --check -p aerofold-transport-quic` 输出中**仅本次触碰行**的 Diff 按其
  期望形态手动折行（该包存量 ~60 处 Diff 属 T3 域，本任务不处理、不以其为验证判据）

### T2 clippy 六处清 lint（transport-relay，语义等价）

画像: 性质=重构; 难度=机械; 领域词=[rust, transport-relay, clippy, lint]

先跑 `cargo clippy -p aerofold-transport-relay --all-targets -- -D warnings 2>&1` 取六处
精确 span（clippy 输出行号）；可自动应用的 lint 先 `cargo clippy --fix
--allow-dirty -p aerofold-transport-relay --all-targets`，残余手工。逐处修：

1. **conn.rs collapsible_if**（usage 上报嵌套，~:352）：`if sent > 0 { if let Err(e) = ... }`
   合并为 `if sent > 0 && let Err(e) = reporter.report(&session_id, reporter_role, sent)`
   （crate edition=2024，let-chains 可用）。`sent` 的计算（`shared.sent_total()`）与
   eprintln 文本（含 `sid {:.8}` 截断面）逐字保留。
2. **reattach.rs single_match**（~:37）：按 clippy 诊断给出的建议形态改写；诊断给多形态时
   取 `--fix` 自动应用结果。退避常量 `Duration::from_millis(500)` 与重置语义逐字保留。
3. **pipe.rs items_after_test_module**（目标块 :186-192）：把 `#[cfg(test)] impl<T> PipeRx<T>`
   整块（含注释与 close_for_test 方法）移动到 `#[cfg(test)] mod tests` 声明（:153）
   **之前**，块文本零变更。（:145-151 的 `impl<T> Clone for PipeTx<T>` 本就在 mod tests
   之前，**非**本 lint 对象——lint 指认 = mod tests 声明之后仍存在 item。）
4. **tests.rs field_reassign_with_default ×3**（~:102/:329/:438）：`let mut params =
   Params::default(); params.X = V;` 改为 `let params = Params { X: V, ..Params::default() };`
   字段名与值逐字搬运（:102 credit_wait=2s；:329 credit_wait=400ms；:438 watchdog_idle=1200ms
   + watchdog_tick=200ms 两字段）；若某处后续还有再赋值，保持 mut 并只消除 lint 指认处。

**Interfaces**：Consumes=Params/RelayConn 既有类型；Produces=clippy 全绿树。

**验证期望**：
- `cargo clippy -p aerofold-transport-relay --all-targets -- -D warnings` → exit 0 零输出
- `cargo test -p aerofold-transport-relay` → exit 0，`0 failed`
- `git diff crates/aerofold-transport-relay/src/conn.rs` 人工对照：`sent > 0` 门槛在、
  eprintln 三参（sid 截断/reporter_role/sent）在

### T3 整仓 fmt 重排（165 处既往面）

画像: 性质=重构; 难度=机械; 领域词=[rust, rustfmt, 全仓重排]

**步骤**：仓库根 `cargo fmt --all`（一次成型，禁分批——分批无意义且锚漂移）。

**Interfaces**：无代码契约；Produces=fmt 零 diff 树。

**验证期望**：
- `cargo fmt --check --all` → exit 0 零输出
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0 零输出（T2 只证了
  -p transport-relay；**全 workspace clippy 在此实测**——T6 引用本结论作出证）
- `git status --short client/src-tauri/` → 空（src-tauri 非本 workspace，fmt 不得波及）
- `cargo test --workspace` → exit 0，`0 failed`（全量一轮）

### T4 prettier 七文件漂洗

画像: 性质=重构; 难度=机械; 领域词=[typescript, prettier, 前端格式]

**步骤**：`cd client && npx prettier --write src/App.tsx src/lib/autoResume.ts
src/screens/CheckupScreen.tsx src/screens/InboxScreen.tsx
src/screens/ReceiverHistoryScreen.tsx src/screens/SenderHistoryScreen.tsx
src/screens/TransferScreen.tsx`（显式清单，禁全量 src）。

**验证期望**：
- `npm run format:check` → `All matched files use Prettier code style!` exit 0
- `npm run build` → exit 0（tsc && vite build）
- `npm run lint` → exit 0
- `git status --short client/src` → 恰 7 文件 modified

### T5 Go flaky 两条

画像: 性质=修bug; 难度=集成; 领域词=[go, 测试时序, metrics, flaky, STUN]

1. **main_test.go 三处等待窗**：`counterDelta(t, ..., 2*time.Second)` → `5*time.Second`
   （:360 TestStartSTUNDegradedBinding / :402 TestStartSTUNDegradedChangePort /
   :454 respond_alt 断言；只改 duration 实参）。
2. **ws_inbound_integration_test.go G1**：
   - 在 `wsInboundMetric` 函数定义之后新增（逐字）：
     ```go
     // wsInboundMetricDelta 轮询至指标增量达 want 或超时返终值（counterDelta 判例
     // 移植：presence 可见先于计数器落地，立读竞速 = G1 flake 根因）。
     func wsInboundMetricDelta(t *testing.T, baseURL, typ, result string, snap, want float64, wait time.Duration) float64 {
     	t.Helper()
     	deadline := time.Now().Add(wait)
     	for {
     		if got := wsInboundMetric(t, baseURL, typ, result) - snap; got == want {
     			return got
     		} else if time.Now().After(deadline) {
     			return got
     		}
     		time.Sleep(10 * time.Millisecond)
     	}
     }
     ```
   - G1 测试断言改：`if got := wsInboundMetricDelta(t, fx.ts.URL, deviceOnlineEvent, "ok", okBefore, 1, 2*time.Second); got != 1 {`（Fatalf 文本保留原句）。

**验证期望**：
- 本机 `cd server && go test ./cmd/server/ -run 'TestStartSTUN' -count=3` → `ok` ×3 轮
- `go vet ./...` → 零输出；`gofmt -l .` → 零输出
- `go test ./...`（非 tag 面）→ exit 0
- **ECS 一次性容器**（配方**逐字按**
  `.campaign/evidence/lan-resume-b/r01-s1-gate-deploy.md`「## 卡 2｜验证矩阵」环境判例节
  （:29-33）：独立 network + postgres:16-alpine + redis:7-alpine + golang:1.27 挂载 /tmp
  仓根布局（server/+wire/，含 GOMODCACHE 卷）+ GOPROXY=https://goproxy.cn,direct +
  容器内注入 DATABASE_URL/REDIS_ADDR；用后容器/network/卷全清）：
  `go test -tags=integration ./internal/httpapi/ -run 'TestWSInboundDeviceOnlineTouchG1' -count=5`
  → `--- PASS` ×5，0 FAIL；用后容器/network/卷全清
- ECS 不可用降级出口：gh CLI `workflow_dispatch` 触发 server CI 集成位取证（重访触发器：
  下一 server 批 ECS 通道恢复时补真跑）

### T6 CI 段一闸恢复

画像: 性质=配置; 难度=机械; 领域词=[ci, github-actions, 闸门]

**步骤**：`.github/workflows/client-smoke.yml`：
1. 步骤 `workspace test`（:52-53）改写为（缩进与既有步骤逐列一致：`- name:` 前导
   6 空格、`run:` 8、命令 10；原 `# 段一 workspace：单闸=方案 B+…` 注释行删除，由
   新注释替代）：
   ```yaml
         # 段一 workspace：三闸恢复（DEBT-01 清债完成动作——存量 fmt 165/clippy 6 已清；
         # 收窄史见上方头注与 docs/TODO.md 2026-09-28 行关账记录）
         - name: workspace fmt/clippy/test
           run: |
             cargo fmt --check --all
             cargo clippy --workspace --all-targets -- -D warnings
             cargo test --workspace
   ```
   （若与文件实况缩进不符，以文件内既有 `- name: build dist` 步骤的缩进列为准逐列
   对齐，块内相对层级不变。）
2. 文件头注块**末尾**追加一行（:11 之后、`name: client-smoke` 之前）：
   `# 【2026-10-01 DEBT-01】存量债已清，段一恢复三闸。`

**验证期望**：
- `python -c "import yaml; yaml.safe_load(open('.github/workflows/client-smoke.yml'))"` →
  零异常（YAML 合法；PyYAML 非标准库，本环境 campaign 工具链依赖它=已在位，缺席时以
  `git diff` 目测缩进 + actionlint 替代出证）
- 本机三命令（fmt --check --all / clippy --workspace / test --workspace）全绿出证=T3
  验证节实测结论（T3 已含全 workspace clippy 项），T6 引用不另跑

## §C commit 划分（六提交，均显式路径 add）

| # | 消息 | 路径 |
|---|---|---|
| c1 | `fix(quic): 六 happy-path 测试窗 fast()→contract()——并行负载晋升链 flake 三次目击升格必修` | crates/aerofold-transport-quic/src/controller.rs |
| c2 | `refactor(relay): clippy 六处清 lint（collapsible_if/single_match/items_after_test_module/field_reassign×3，语义逐字保留）` | crates/aerofold-transport-relay/src/ |
| c3 | `style: 整仓 cargo fmt 重排 165 处既往面（rustfmt 1.9.0 方法链换行族，语义零变更）` | crates/ 全部 fmt 触碰文件 |
| c4 | `style(client): prettier 七文件漂洗（批 0 锚位保护到期，批 3 既定动作）` | client/src 七文件 |
| c5 | `fix(server): 两条计数断言最终一致化——G1 metrics 轮询 helper + STUN 等待窗 2s→5s` | server/cmd/server/main_test.go, server/internal/httpapi/ws_inbound_integration_test.go |
| c6 | `ci(client-smoke): 段一恢复 fmt/clippy/test 三闸（DEBT-01 清债完成动作）` | .github/workflows/client-smoke.yml |

执行编排预分配表：coding-forge 路径免产（引擎自带角色分配）；dispatch 边界按画像
（T1/T2/T4/T6 机械→裸 dispatch coder；T3 机械（单命令）→dispatch coder；T5 集成→
dispatch+注入（ECS 配方注入）；全任务审查=fresh code-reviewer）。

## 风险登记

| # | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R1 | fmt 重排触碰 proc-macro/字符串敏感面（理论低） | workspace 测试红 | c3 单提交 revert | T3 后全量测试一轮即拦 |
| R2 | clippy let-chains 改写与编译器版本交互（edition 2024 已核） | conn.rs 编译红 | c2 revert | 编译期即拦，无运行风险 |
| R3 | ECS 通道不可用（G1 集成验证阻塞） | G1 修法无真证 | 无状态改动 | 降级 workflow_dispatch CI 取证 + 重访触发器（见 T5） |
| R4 | contract() 换档后 FullThenKill 系测试实测显著变慢 | CI 时长劣化 | c1 revert | GUARD 10s 内可接受；实测超 30s 才复议 |
| R5 | CI push 通道仍断（row 41） | c6 闸恢复无 CI 实证 | workflow 本地 YAML 校验 + gh dispatch | 网络恢复后 push 补证 |
| R6 | prettier 重排致 evidence 卡历史行号引用漂移 | 溯源成本 | 可接受 | 证据卡引用以 commit sha 锚定，行号漂移不阻断 |

## 技能消费裁定节（工序 4 Phase 2 映射 + 编排者裁定回写）

彩排判定：现行 routing.yaml（2026-10-01 RB-01 服务端域装配）三条 route 关键词与
本 plan 六任务零交集（T5 两次字面相邻均判望文生义）。

| 任务 | 建议 | 裁定 | 理由 |
|---|---|---|---|
| T1 | 无 | 弃用（无可用组件） | Rust 测试窗换档，机械改写，无 route 覆盖 |
| T2 | 无 | 弃用（无可用组件） | clippy 清 lint，机械改写 |
| T3 | 无 | 弃用（无可用组件） | 单命令全仓 fmt |
| T4 | 无 | 弃用（无可用组件） | prettier 显式清单漂洗 |
| T5 | 无 | 弃用（无可用组件） | 修 flaky 非先红后绿开发；ECS 一次性测试容器≠部署冒烟 route |
| T6 | 无 | 弃用（无可用组件） | workflow 文本改写 |

→ 各任务 `技能消费: 无`；执行组合=纯过程骨架（coding-forge 任务环），无领域组件注入。

<!-- REVIEW DECISION LOG -->
## 审查决策审计（plan-review-ritual Step 1 自审 + 工序 4 彩排 · ML 级 · 2026-10-01）

| ID | 来源 | 发现 | 分类 | 裁定 | 理由 | 修复位置 | 涟漪 |
|---|---|---|---|---|---|---|---|
| R1-F1 | 自审·心算断言 | T1 保留清单逐测试分布计错（fpx_timeout 写 2+1、handshake 写 2；实为 1 与 3——grep 18 处按函数边界重分） | Mechanical | 已修 | 合计 12 恰等但分布错会误导执行者核对 | T1 步骤 3 | 否 |
| R1-F2 | 自审·模块级语句 | T6 验证用 PyYAML 非标准库，缺席即假红 | Mechanical | 已修（注记 + 替代出证路径） | 环境事实：campaign 工具链依赖=在位，仍留降级出口 | T6 验证期望 | 否 |
| R4-F1 | 彩排·引用与实况不符 | T1 验证 contract() 期望 8 错——存量实为 4（:325 生产默认档/:1462/:1579/:1882），换档后 grep=10 | Mechanical | 已修（10 + 存量 4 处逐列） | 自审 R1-F1 只重核 fast() 面，contract() 基线漏数 | T1 验证期望 | 否 |
| R4-F2 | 彩排·引用与实况不符 | T1 验证 `fmt --check -p` exit 0 时点错位——该包存量 ~60 处 fmt 红，T1 时点必红 | Mechanical | 已修（删该验证项，改「触碰行 Diff 手动折行」防 token 变长溢出） | 存量红属 T3 域；另补 fast→contract 增 5 字符的行宽防溢出口 | T1 验证期望 | 否 |
| R4-F3 | 彩排·指认对象矛盾 | T2 pipe.rs 移动对象写错——Clone impl(:145-151) 本就在 mod tests 前；lint 真实对象=#[cfg(test)] impl PipeRx(:186-192) | Mechanical | 已修（目标块+注记澄清） | 彩排实读 pipe.rs 证实 | T2 步骤 3 | 否 |
| R4-F4 | 彩排·步骤缺失 | workspace clippy 全程零执行，T6「已全绿」引用不存在的运行 | Mechanical | 已修（T3 验证补全 workspace clippy 项，T6 改引用 T3 实测） | 闸链完整性质 | T3/T6 验证期望 | 否 |
| R4-F5 | 彩排·需要猜 | G3「链全跑完」在 T3 前与 165 存量红死锁；链域未定义 | Mechanical | 已修（G3 域=触碰面，全仓绿只在 T3 判定） | 字面执行者会在 T1 卡死 | Global Constraints G3 | 否 |
| R4-F6 | 彩排·看不懂 | T5「r01 卡 2」无路径（三个 r01 候选件须内容猜）；配方摘要丢挂载点/GOMODCACHE | Mechanical | 已修（全路径+「逐字按卡 2」+配方要素补全） | 零背景执行者无法从 plan 独立定位 | T5 ECS 步骤 | 否 |
| R4-F7 | 彩排·需要猜 | T6 YAML 块缩进与文件实况断裂（两条注释自身 0 列） | Mechanical | 已修（6/8/10 逐列规格 + build dist 步骤为锚 + 相对层级兜底句） | 逐字粘贴会产出风格断裂的合法 YAML | T6 步骤 1 | 否 |
| R4-F8 | 彩排·需要猜 | T2 single_match 给两种改法未裁决 | Mechanical | 已修（--fix 优先，残余手工） | 消除双字面做法 | T2 步骤 2 / 引言 | 否 |

Step 1 五项零发现项的「查了什么」：
1. 心算断言——18 处 fast() 逐行归属六个测试函数（合计 12/8 换档前后核对恰等；contract() 基线后经 R4-F1 纠正为 4→10）；G1 helper 的 time 包导入经既有用例 :321/:337 实用证实；counterDelta/wsInboundMetricDelta 实参序与签名矩阵对照。
2. 模块级语句——plan 内 Go helper 无模块级副作用；python -c 单发命令无残留态（见 F2）。
3. 跨任务签名——wsInboundMetricDelta 矩阵↔T5 代码块↔G1 调用点三处逐字一致；§C commit 路径与各任务路径面一致。
4. 自约束对照——G1 铁律交叉：根 Cargo.toml `members=["crates/*"]` + 头注「tools/ 不收编」实证 `cargo fmt --all` 波及面=crates/ 仅，quicprobe/src-tauri 均在授权面外且不被触碰；G2 保留 12 处与 T1 换档 6 处互斥完备。
5. 平台事实——let-chains 需 Rust ≥1.88（edition 2024 + 工具链 1.98.1 实证满足）；rustfmt 默认不折行注释；cargo fmt --all 的 workspace 发现边界与 src-tauri 隔离经 CI workflow :60-62 头注判例反证。

工序 4 彩排两表与逐任务叙述全文见会话派遣记录（agent general-purpose，零背景基线）；
技能消费裁定表已回写上方本节。

**总结**：自审 2 + 彩排 8，共 10 发现（Mechanical×10，均已修）；未决项 NO UNRESOLVED。

