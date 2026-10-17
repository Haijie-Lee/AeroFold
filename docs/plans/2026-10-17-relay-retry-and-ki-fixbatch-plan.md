# 2026-10-17 修复批：relay 建连重试 + KI-059/060/061 收口（ML）

> 定级 ML；引擎路由 coding-forge（代码主导 + git）；开账 `.caliber/exec/2026-10-17-relay-retry-and-ki-fixbatch/progress.md`。
> 根因台账：docs/known-issues.md KI-059（陈旧副本指针）/ KI-060（选件回执 NPE）/ KI-061（冷启白屏竞态）/
> KI-063（relay 建连零重试）。KI-062 已撤案（取证路径错误，数据未丢）。

## 对齐快照

**目标重推**：腿A 蜂窝传输用户实测三连败（20:52 陈旧副本 / 00:16 relay 建连失败 / 白屏+选件回执异常）；
本批交付=①建连重试让灰度窗下的传输有机会成功 ②错误码/文案让双端失败不再误报 INTERNAL_ERROR
③源预检堵陈旧副本复发 ④选件回执自检 ⑤冷启白屏修复；双端出包+真机安装验证。

**道层条款**：价值排序=可用性（建连重试）> 错误诚实（码/文案）> 数据正确（源预检）> 启动健壮性（白屏）。
不可妥协项：G4（票证/payload/路径不入日志，错误只落类型/码/短串）；公共签名不变（start_send /
assemble_transfer / connect_first_available 入参出参形状不动）；GC-A7 红线（清理只碰 picked 副本）；
不动 server/。失败的形状=机制贯通但展示不贯通（symptom-path T2 教训：修复消费点必须含用户眼睛
前面的展示函数）。

**开放决策点 + 方案选定记录**：
- 建连重试策略：**选定** 3 轮 × relay_urls 全遍历，轮间退避 1s、2s（预算≈3×单次拨号超时 + 3s）；
  备选「指数退避 1/2/4s」弃（总时长不可控，KI-058 配对窗下用户体感差）。
- SOURCE_LOST 映射点：**选定** assemble_transfer 的 build_manifest map_err 分流（NotFound→专用码）；
  备选「build_manifest 内部改错误类型」弃（改 crates 公共错误面，波及面大）。
- KI-061 修法：**选定** RustWebViewClient 同 URL 一次重试（retriedUrls 集合）；备选「Kotlin 端延迟
  loadUrl 到 Rust ready」弃（Tauri 启动链无 ready 钩子可挂，实现代价高）。
- KI-060 NPE 归属：**未定**（MIUI ActivityThread 栈截断无法归因）→ T6 自检缓解 + KI-060 观察项。

**挂起项（带触发器）**：KI-057 域名根治（触发=用户告知域名已买好）；传输级 e2e 复测（触发=KI-057
恢复判据：receiver rest probe ok 且 relay attach 非常态 Closed×3 消失）；NPE 全栈定性（触发=下次
复现时 logcat 捕获完整栈）。

**前提清单**：gen/android 非 generated/ 部分 git 追踪；**`app/src/main/**/generated/`（含
RustWebViewClient.kt）被 app/.gitignore `/src/main/**/generated` 忽略、不在库**（2026-10-17
git check-ignore 实测；T7 需 .gitignore 例外或 git add -f，见 T7）；picked/ 拷贝生命周期
FR-11.3 不变（completed 清副本语义保留，本批只加前端回收/预检）；m2relay 会话由 host 建会创建
（hub.go `waitSessionLocked` 语义，已读）；服务器可达性随机（KI-057 灰度窗）——传输验证降级设计见 T8。

## Global Constraints

- G4：新增日志/事件只含错误码、错误类型短串、attempt 计数；禁路径/票证/token/密钥入日志。
- 公共签名不变：`start_send` / `assemble_transfer` / `connect_first_available` 的参数与返回形状
  不动；只改 `connect_first_available` 函数体与错误映射点。
- 不修改 `server/` 下任何文件。
- 文案为简体中文；错误码为大写下划线英文。
- 每任务一个 commit，commit message 见任务块（T0 为操作类无 commit，进度记 progress.md）。
- 分支策略：默认新分支 `fix/2026-10-17-ki-fixbatch` 上开发（阶段 4 入口可切 worktree 模式，
  coding-forge 交接语义）。
- 锚定纪律：本 plan 的编辑定位一律用**锚定串**（下列任务块给出的函数块名/原文片段），
  行号仅作注记；行号在本 plan 写作时点参考自实读源文件（2026-10-17）。所有路径以**仓根
  F:/workspaces/AeroFold** 为基准；含 `{e}` 等正则元字符的锚定串一律 `grep -cF`（-F 字面匹配）。

## Review Focus

1. **错误码消费点完整性**（symptom-path 三问）：RELAY_CONNECT_FAILED/SOURCE_LOST 在
   SessionCard lastReason 与 AwaitingConsentDialog offerError 两个展示面是否都接上文案映射，
   有无第三个展示面遗漏 → T2 验证锚含双展示面 grep。
2. **重试预算体感**：T1+T5 叠加最坏耗时是否可接受（发送端 3 轮拨号≈3×单次拨号超时+3s；接收端自动重试
   间隔累计 10s+拨号耗时）——超预算会把「秒失败」变「慢失败」，卡面要有进度语（T5 文案）。
3. **SOURCE_LOST 误伤面**：NotFound 判定只对 build_manifest 的文件读失败生效，不得把目录/权限类
   IO 错误映射进来 → T2 验证含「非 NotFound 仍 INTERNAL_ERROR」反例断言。
4. **T7 codegen 双退路都有验证锚**：标记法核实结果决定分支，两分支各有可观察完成判据。
5. **真机验证的假绿/假红**：KI-057 灰度窗下网络失败≠代码失败；传输验证的成败都要留网络侧证据
   （diag/探针）再定性（forensics 叠加故障纪律）。

## 契约矩阵

| 契约 | 形状（逐字） | Produces | Consumes |
|---|---|---|---|
| C-A `CmdError::coded` | `pub fn coded(code: &'static str, message: impl Into<String>) -> Self`（并列既有 `internal`）；构造体逐字 `CmdError { code: code.to_string(), message: message.into(), retry_after_seconds: None }`（struct 已有 retry_after_seconds 字段，2026-10-17 实读） | T2 | T1（经 start_send 臂）、T2 自测 |
| C-B 新错误码字面量 | `RELAY_CONNECT_FAILED`（relay 建连全败）；`SOURCE_LOST`（发送源文件缺失）；既有 `INTERNAL_ERROR` 兜底不变 | T2 | T3、T5、前端 copy.ts 映射 |
| C-C `connect_first_available` | 签名不变 `async fn connect_first_available(relay_urls: &[String], ticket: &str, rate_hint: Option<u16>) -> Result<RelayConn, String>`；函数体改 3 轮×遍历重试，轮间 `tokio::time::sleep` 1s→2s；尾错 `Err(format!("relay connect failed on all {} endpoints: {last_err}", relay_urls.len()))` 格式**逐字保留**（已实读 send_engine.rs） | T1 | start_send relay 臂 |
| C-D `assemble_transfer` 错误分流 | `build_manifest(...).map_err(...)`：`SendError` 的文件读 NotFound → `CmdError::coded("SOURCE_LOST", "build manifest: source missing")`；其余沿 `CmdError::internal(format!("build manifest: {e}"))` | T2 | start_send、T2 自测 |
| C-E 前端文案映射 | **扩展现有单源**：`client/src/lib/copy.ts` 的 `CODE_TEXT` 表（已实读，`codeText(c)` 码中文、未命中回退原串——UI-03 单源）新增两行：`RELAY_CONNECT_FAILED`→`中继建连失败（网络受限），请稍后重试`；`SOURCE_LOST`→`源已失效，请重新选件`。不新建映射函数 | T2 | SessionCard 既有 `codeText(lastReason)` 展示点、AwaitingConsentDialog offerError 行（改过 codeText） |
| C-F 发送前源预检 | `fileStats(paths)`（既有 API；返回 `Array<{path: string, size: number \| null}>`——SendScreen 拖放臂实证 `s.path`/`s.size`）复用；缺失项从 senderStore 移除 + 经 **`setShareNotice("源已失效，请重新选件（清单已移除失效文件）")`** 送达展示面（rejectMsg 是 SendScreen 组件内 useState，App.tsx 侧无通道——既有桥=store 的 shareNotice，SendScreen `{rejectMsg ?? shareNotice}` 同行渲染，2026-10-17 实读） | T4 | SendBridge、SendScreen 清单面 |
| C-J `assemble_transfer` 签名 | `fn assemble_transfer(session_id: &str, paths: &[PathBuf], cache_root: &Path) -> Result<(Vec<FileEntry>, MirrorCache, Option<SessionState>), CmdError>`（已实读 send_engine.rs；T2 测试直接调用） | T2 测试 | T2 |
| C-K senderStore 操作面 | 既有 `addFiles`；新增 `removeFiles(absPaths: string[])`（按 abs_path 幂等过滤删除）；store 文件=client/src/state/store.ts（2026-10-17 实读） | T4 | SendBridge、SendScreen |
| C-G 选件回执自检 | openPicker 的 resolveSendFiles 回调：新增条数=0 或 <所选数 → `rejectMsg`=`选件未生效，请重新选一次` | T6 | SendScreen |
| C-H 接收端 accept 链重试 | `AwaitingConsentDialog` 的 `for (let attempt = 1; ; attempt++)` 环：自动重试触发条件=`attempt < 4 && (relayExpired \|\| code === "RELAY_CONNECT_FAILED")`（按码判；现码唯一重试路径 `attempt === 1 && relayExpired` 已勘正为不覆盖建连失败场景），共 4 发，间隔累计 0/2/5/10s；重试期文案=`等待发送端起跑…（已重试 N 次）`（N=已发次数）；终败行保持 `接收链未就绪（{offerError}）——可重试接受`，当 `code === "RELAY_CONNECT_FAILED"` 时行尾追加 `（发送端可能网络受限）` | T5 | 用户 |
| C-I diag 事件 | 发送侧失败落 `[send] start err code=<码>`（前端 diagTrace，G4 短串）；Rust 侧 `eprintln!("relay dial attempt {attempt} failed: {kind}")`（kind=错误类型短串） | T3 | 排障 |

## T0 — 锚点预验 + 测试基线（执行前夜挡门）

画像: 性质=操作; 难度=机械; 领域词=[锚定串, grep, 测试基线]
技能消费：verification-before-completion。

步骤：
1. 对本 plan 各任务块锚定串逐条 grep（在仓根下，注明文件；**期望值已于 2026-10-17 定点复审后整表
   重跑实测，R3 回证**）：
   `fn connect_first_available`（client/src-tauri/core/src/send_engine.rs）=1；`relay connect failed on all`
   （同文件）=1；`build manifest: {e}`（同文件，-F）=1；
   **`^\s*SendConn::Relay\($`**（同文件，`grep -cE` 整行裸构造形态）=1（注：字面 `SendConn::Relay(`
   全文共 6 处——4 个 poll 臂+control_writer 臂+本构造行，前 5 处均 `SendConn::Relay(c)` 形态；
   T2 编辑锚=此整行裸构造，禁用字面串做锚）；
   `pub fn internal`（client/src-tauri/core/src/commands.rs）=1；
   `接收链未就绪`（client/src/components/session/AwaitingConsentDialog.tsx）=1；
   `for (let attempt = 1; ; attempt++)`（同文件）=1；`relayExpired`（同文件）≥1（实测 2）；
   `request.url != lastInterceptedUrl`（client/src-tauri/gen/android/app/src/main/java/com/aerofold/app/generated/RustWebViewClient.kt）=1；
   `THIS FILE IS AUTO-GENERATED`（同文件）=1；
   `CODE_TEXT`（client/src/lib/copy.ts）≥1；`codeText(lastReason)`（client/src/components/session/SessionCard.tsx）≥1；
   `!lastReason.startsWith("重试中")`（同文件）=1；`startingSends.delete`（client/src/App.tsx）=1；
   `setShareNotice`（client/src/state/store.ts）≥1；`addFiles`（同文件）≥1；
   `resolveSendFiles`（client/src/screens/SendScreen.tsx）=**2**（注：import 1 行+调用 1 行；
   T6 编辑锚=调用行 `resolveSendFiles(picked)`（=1））；`setRejectMsg`（同文件）≥1（实测 12）；
   `gateMeteredSend`（client/src/App.tsx）≥1（实测 2）。任一不符 → **停**，回 plan 修锚。
2. **测试基线（时序关键：必须在 T1 动手前跑，勿拖到 T8）**：
   `cd F:/workspaces/AeroFold/client/src-tauri && cargo test -p aerofold-core 2>&1 | grep "test result"`
   记录用例数 **N0**（壳 workspace；新增测试全落此处）；`cd F:/workspaces/AeroFold && cargo test
   --workspace 2>&1 | grep "test result"` 记录根 workspace 基线 **N0r**（本批预期 +0）。
   **读数规则（T0/T8 同源）**：取各 `test result: ok. N passed` 摘要行——**unit-test 行的 N** 记入
   N0/N0r，Doc-tests 行忽略；0 failed 判据看全部行。两值写入 progress.md。
验证期望：grep 计数逐条与上表相等（grep -c 计**行数**；锚定串均单行出现）；N0/N0r 已入账
（progress.md 记账行单行格式：`[2026-10-17] T0 基线 N0=<数>/N0r=<数> → 已入账`）。
Interfaces: Consumes=本 plan；Produces=锚点核对结果+基线值（记 progress.md）。
commit：无（操作类任务，不入 git；锚点核对结果与 N0/N0r 基线记 progress.md）。

## T1 — connect_first_available 三轮重试（KI-063①）

画像: 性质=修bug; 难度=集成; 领域词=[relay, 重试退避, connect_first_available]
技能消费：rust-patterns+rust-testing（rust-testing「测试禁真实 sleep」与本块 3s 真实用例相抵，以本 plan 为准——裁定留痕）。

步骤：
1. 打开 client/src-tauri/core/src/send_engine.rs，定位锚 `fn connect_first_available`。
2. 函数体改三层：外层 `for round in 0..3u32`；中层沿现有 `for url in relay_urls` 遍历；
   内层 `connect_with_params(opts, Params::default())` 不动。轮间（round<2 时）`tokio::time::sleep`
   ——round 0→1 睡 1s，round 1→2 睡 2s。单 URL 每轮只试一次；任一成功立即 `return Ok(c)`。
3. `last_err` 语义保留（尾错为准）；最终 `Err(format!(...))` 尾错格式**逐字不变**（契约 C-C）。
4. 每次 attempt 失败 `eprintln!("relay dial attempt {attempt} failed: {kind}")`，
   kind=`e.to_string()` 取首段冒号前的错误类型短串（无冒号取前 40 字符）；不落 url/token。
   （注 1：attempt=全局递增计数，跨轮连续 1..=3×urls 数。注 2：`opts`/`Params::default()` 为
   既有体内变量名，实读不符时就地适配，语义不变。）
5. 为可测性提取纯函数（同文件）：`fn retry_delays() -> [Option<std::time::Duration>; 3]`
   返回 `[None, Some(Duration::from_secs(1)), Some(Duration::from_secs(2))]`，主循环消费它。
6. 同文件（send_engine.rs 测试模块）新增两用例：
   - `retry_delays_shape`：断言返回值 == `[None, Some(1s), Some(2s)]`（逐元组断言）。
   - `tail_error_format_unchanged`：对空 `relay_urls=[]` 调 `connect_first_available`（tokio 测试），
     断言返回 Err 且字符串 == `relay connect failed on all 0 endpoints: `（format 尾错逐字：0 端点 +
     空 last_err + 尾冒号空格；空列表不触网，但 3 轮退避仍睡 1+2s，**该用例预期耗时 ≈3s 属正常**）。
Interfaces: Consumes=C-C；Produces=C-C（新行为=3 轮）。
验证期望：`cd F:/workspaces/AeroFold/client/src-tauri && cargo test -p aerofold-core` 全绿（0 failed；
包名实测= aerofold-core，改动全在 core），
新增 2 用例名出现于输出。commit：`fix(relay): connect_first_available 三轮重试+退避（KI-063①）`。

## T2 — 专用错误码 + 前端文案映射（KI-063② / KI-059②）

画像: 性质=修bug; 难度=集成; 领域词=[错误码, CmdError, 文案映射]
技能消费：rust-patterns+error-handling+rust-testing。

步骤：
1. core/src/commands.rs 定位锚 `pub fn internal`，同 impl 块新增契约 C-A 的 `coded` 构造。
2. send_engine.rs start_send 的 **`SendConn::Relay(` 整行裸构造包裹臂**（锚=`^\s*SendConn::Relay\($`
   整行形态，实测唯一；注意字面 `SendConn::Relay(` 全文 6 处、`connect_first_available(&relay_urls, &ticket, rate_hint)`
   出现两次——strict 臂控制信道处也有——两者禁用做锚）：其内层 `.map_err(CmdError::internal)?` 改
   `.map_err(|e| CmdError::coded("RELAY_CONNECT_FAILED", e))?`。strict 臂不动（`strict_cmd_error` 只包
   `decide_connect` 错误，与本改无关；strict 臂的控制信道 connect 仍留 `CmdError::internal`）。
3. send_engine.rs 锚 `build manifest: {e}` 的 map_err 改为分流（契约 C-D）：
   匹配 `SendError::Io(e) if e.kind() == std::io::ErrorKind::NotFound`（SendError 变体已实读
   crates/aerofold-send/src/error.rs：`Io(std::io::Error)` 变体存在、From 直传，判据唯一）→
   `CmdError::coded("SOURCE_LOST", "build manifest: source missing")`；其余保持
   `CmdError::internal(format!("build manifest: {e}"))`。
4. client/src/lib/copy.ts：**扩展现有 `CODE_TEXT` 表**（文件头注明「中文集中映射单源（UI-03）」，
   `codeText(c)` 未命中回退原串）——表内新增两行（文案串**单行逐字**，禁硬换行；以下每条反引号
   内即一整行）：
   `RELAY_CONNECT_FAILED: "中继建连失败（网络受限），请稍后重试"`；
   `SOURCE_LOST: "源已失效，请重新选件"`。
   不新建函数、不动 codeText 语义。
5. 展示面接线（两处）：
   - SessionCard.tsx 已有 `原因：{codeText(lastReason)}` 展示点**无需再接**（映射自动生效）；
     `state === "failed"` 臂的原样直显行（**锚 = 含 `!lastReason.startsWith("重试中")` 条件的那块内
     的 `{lastReason}`**——该条件行文件内唯一；另一处 `{lastReason}` 在 `原因：{lastReason}` 行属
     rejected/expired 臂**不改**）改为 `{codeText(lastReason)}`——failed 面口径统一。
   - AwaitingConsentDialog.tsx 锚 `接收链未就绪（{offerError}）——可重试接受`：offerError 渲染改
     `codeText(offerError)`，且当 **`offerError === "RELAY_CONNECT_FAILED"`**（按码判，不按文案串判）
     时行尾追加 `（发送端可能网络受限）`。（实测现文件零 codeText——补
     `import { codeText } from "../../lib/copy"`，相对路径以文件既有 import 面为准。）
6. 新增测试（core，send_engine.rs 测试模块）：
   - `coded_constructor_sets_code`：断言 `CmdError::coded("SOURCE_LOST","x").code == "SOURCE_LOST"`。
   - 步骤 3 的 map_err 分流闭包提取为命名函数 `fn manifest_err_mapper(e: SendError) -> CmdError`
     （assemble_transfer 内调用它，签名/语义不变），两测试直接打它：
     `manifest_err_mapper_maps_not_found`：合成 `SendError::Io(std::io::Error::from(std::io::ErrorKind::NotFound))`
     → 断言 code=="SOURCE_LOST"；`manifest_err_mapper_keeps_internal_for_other_io`：合成
     `SendError::Io(std::io::Error::from(std::io::ErrorKind::PermissionDenied))` → 断言
     code=="INTERNAL_ERROR"（反例，Review Focus 3；零平台分叉——不信目录读错误的平台差异）。
   - `assemble_maps_missing_to_source_lost`（集成面）：给 assemble_transfer 一个不存在的文件路径
     （temp 目录下拼不存在文件名），断言返回 Err 的 code=="SOURCE_LOST"。
Interfaces: Consumes=C-A/C-B/C-D/C-J；Produces=C-E。
验证期望：`cd F:/workspaces/AeroFold/client/src-tauri && cargo test -p aerofold-core` 全绿（新增
**4** 用例：`coded_constructor_sets_code` + `manifest_err_mapper_maps_not_found` +
`manifest_err_mapper_keeps_internal_for_other_io` + `assemble_maps_missing_to_source_lost`）；
`cd client && npx tsc --noEmit` exit 0；`grep -c "RELAY_CONNECT_FAILED" client/src/lib/copy.ts`≥1、
`grep -c "SOURCE_LOST" client/src/lib/copy.ts`≥1、
`grep -c "RELAY_CONNECT_FAILED" client/src-tauri/core/src/send_engine.rs`=1（落点唯一=SendConn::Relay 臂）、
`grep -c "codeText(lastReason)" client/src/components/session/SessionCard.tsx`≥2（既有 paused 臂+本批
failed 臂）、`grep -c "codeText(offerError)" client/src/components/session/AwaitingConsentDialog.tsx`≥1。
commit：`fix(errors): RELAY_CONNECT_FAILED/SOURCE_LOST 专用码+CODE_TEXT 文案映射（KI-063②/KI-059②）`。

## T3 — 建连失败 diag 落点（KI-063③）

画像: 性质=新增; 难度=机械; 领域词=[diag_trace, G4]
技能消费：无。

步骤：
1. App.tsx 的 **sendStart catch 块**（锚 = `startingSends.delete(sessionId)` 所在 finally 的同一
   try/catch 内——注意 `st.set({ state: "failed"` 在文件中出现于事件臂而非 catch，禁用其做锚）：
   加一行 `diagTrace(\`[send] start err code=${code}\`)`（code=catch 内既有取码变量，实读 catch 形参
   形状后取 `.code`；无路径无 message；diagTrace 未 import 则补 import）。
2. Rust 侧 eprintln 已在 T1 落（kind 短串）——本任务不重复。
Interfaces: Consumes=C-B/C-I；Produces=C-I。
验证期望：`grep -c "start err code=" client/src/App.tsx`=1；`npx tsc --noEmit` exit 0；
真机 smoke（T8）失败场景下 diag 出现 `[send] start err code=` 行（无失败场景则记
「未观测到失败注入，跳过」一行）。
commit：`feat(diag): sendStart 失败错误码落 diag（KI-063③，G4 短串）`。

## T4 — 发送前源预检 + 失效条目回收（KI-059①）

画像: 性质=修bug; 难度=集成; 领域词=[SendBridge, senderStore, 源预检]
技能消费：error-handling（轻剂量：失败文案与降级路径核对）。

步骤：
1. client/src/state/store.ts（实测路径；grep `addFiles` 可核）新增 action
   `removeFiles(absPaths: string[])`（按 abs_path 过滤删除条目；幂等）。
2. App.tsx SendBridge 在 `gateMeteredSend` 调用**之前**插预检：收集当前清单全部 abs_path，
   调既有 `fileStats(paths)`（返回 `Array<{path,size}>`，按 `s.path` 对位）；`size === null` 者并入
   缺失集。缺失集非空 → `removeFiles(缺失集)` + **`setShareNotice("源已失效，请重新选件（清单已移除失效文件）")`**
   （store 既有桥；rejectMsg 是 SendScreen 组件内 state，App.tsx 侧禁直接写）并 return（不发 pair）；
   缺失集=全部条目 → 同上 return。
   （注：本条文案为**清单预检专用串**，与 C-E 映射文案 `源已失效，请重新选件` 是两个消费点两串，
   逐字各用各的，不许互相替换。）
3. 预检失败时不触发计量弹窗（顺序：预检 → gateMeteredSend → sendStart）。
Interfaces: Consumes=C-F/C-K；Produces=C-F。
验证期望：`grep -c "源已失效，请重新选件（清单已移除失效文件）" client/src/App.tsx`=1、
`grep -c "setShareNotice" client/src/App.tsx`≥1、`grep -c "removeFiles" client/src/state/store.ts`≥1；
`npx tsc --noEmit` exit 0；真机手测（T8）：选件后 `MSYS_NO_PATHCONV=1 adb shell "run-as
com.aerofold.app ls picked"` 查出对应副本文件名（形如 `<hash8>-<名>`），删之用完整形态
`MSYS_NO_PATHCONV=1 adb shell "run-as com.aerofold.app rm picked/<该文件>"`（应用私有目录，
裸 `adb shell rm` 必失败），
再发送——卡面见该文案且清单条目消失。
commit：`fix(send): 发送前源预检+失效清单条目回收（KI-059①）`。

## T5 — 接收端 accept 链重试放宽 + 提示语（KI-059③ / KI-063③）

画像: 性质=修bug; 难度=机械; 领域词=[AwaitingConsentDialog, 重试, 文案]
技能消费：error-handling（固定间隔与重试上限以本 plan 为准——裁定留痕）。

步骤：
1. AwaitingConsentDialog.tsx 锚 `for (let attempt = 1; ; attempt++)`。**现码语义勘正（2026-10-17
   实读，R2-F1）**：环是无上限 `for`，环内唯一自动重试路径=`if (attempt === 1 && relayExpired)`
   （仅 SESSION_EXPIRED 重试一次），不存在「上限 2」的计数重试；本批目标场景（建连失败）
   不命中 relayExpired，照旧语义一次都不会自动重试。改法：自动重试条件**重写**为
   `attempt < 4 && (relayExpired || code === "RELAY_CONNECT_FAILED")`——按码判不按文案串判；
   code **一律从 catch 形参 err 取**：照既有 `const c =`（L225-228 附近，实读后照抄其三行取码语义，
   形如 `String((err as {code}).code) : "INTERNAL_ERROR"`）提出裸块或复制一份到重试判定点。
   **禁用 offerError 状态变量判码**——catch 判定点上它是陈旧值（首轮恒 null）；字面写
   `code=offerError` 则条件恒 false、自动重试静默失效且全部验证锚抓不到。
2. 重试节奏=共 4 发、t=0/2/5/10s：失败后 sleep——attempt 1→2 睡 2s、2→3 睡 3s、3→4 睡 5s；
   第 4 发失败后跳出环落 offerError（保持既有「可重试接受」手动重试语义）。
3. 自动重试期间（环内、sleep 前）设置进行时文案 `等待发送端起跑…（已重试 N 次）`（N=attempt），
   渲染点=既有 offerError 展示行（同锚），不新增组件。
4. 终败行：既有锚文案保持；配合 T2 的映射追加逻辑（`code === "RELAY_CONNECT_FAILED"` 时行尾
   `（发送端可能网络受限）`——T2 已接线，本任务只核对不重复实现）。
Interfaces: Consumes=C-B/C-H；Produces=C-H。
验证期望：`grep -c "等待发送端起跑" client/src/components/session/AwaitingConsentDialog.tsx`=1；
`grep -c "for (let attempt = 1; ; attempt++)"`（同文件）=1；
`grep -c "RELAY_CONNECT_FAILED" client/src/components/session/AwaitingConsentDialog.tsx`≥1
（重试条件落点）；`npx tsc --noEmit` exit 0。
commit：`fix(recv): accept 链自动重试 4 发+等待提示语（KI-059③/KI-063③）`。

## T6 — 选件回执自检（KI-060②）

画像: 性质=新增; 难度=集成; 领域词=[SendScreen, resolveSendFiles, 回执自检]
技能消费：无。

步骤：
1. SendScreen.tsx 的 openPicker（锚 `resolveSendFiles` 调用点）：then 回调内对比调用前后
   清单条数（store getState 前后快照）；新增条数 < 所选 URI 数 → `setRejectMsg("选件未生效，请重新选一次")`；
   新增条数 == 所选数 → **保留既有成功臂 `setRejectMsg(null)`（清旧提示；现码成功臂有此行，禁删）**，
   其余不提示（静默成功）。
2. 新增条目批量 `fileStats` 复核（T4 同 API）：`size===null` 者移除并提示同文案。
Interfaces: Consumes=C-G；Produces=C-G。
验证期望：`grep -c "选件未生效，请重新选一次" client/src/screens/SendScreen.tsx`=1；
`grep -c "setRejectMsg(null)" client/src/screens/SendScreen.tsx`≥1（成功臂清旧提示保留）；
`npx tsc --noEmit` exit 0；真机手测 3 次选件：清单条数均增加且无提示（正常臂）；
异常臂无稳定复现手段（NPE 系统侧）→ 记「异常臂未注入，逻辑由代码审查覆盖」一行。
commit：`feat(send): 选件回执自检（KI-060②）`。

## T7 — 冷启白屏竞态（KI-061）

画像: 性质=修bug; 难度=判断; 领域词=[RustWebViewClient, codegen, 冷启]
技能消费：systematic-debugging+kotlin-patterns+android-dev。

步骤：
1. **codegen 重生成核实（先做，决定分支）**：gen/android/app/src/main/java/com/aerofold/app/generated/
   RustWebViewClient.kt 首个 `// Copyright` 行后插 `// PATCH-MARK-20261017`；跑 Android 构建
   （命令=T8 同一条）；构建后 `grep -c "PATCH-MARK-20261017"` 同文件：=1 → **分支 A**（codegen 不覆盖，
   直接补丁）；=0 → **分支 B**（每次构建重生成）：步骤 2 的补丁改写成幂等脚本
   `client/scripts/patch-webview-client.mjs`（幂等哨兵=**补丁自身特征串**：文件已含 `retriedUrls`
   则整文件跳过；PATCH-MARK 由步骤 1 探针独占、脚本不写 MARK——B 分支构建后 grep MARK 期望保持 =0），
   挂 **gradle 侧构建钩子**：`client/src-tauri/gen/android/app/build.gradle.kts` 的 `preBuild` 任务
   `doFirst { … }` 内调用该脚本（时序=codegen 生成→preBuild 补丁→编译打包，**当次 APK 即含补丁**）。
   **【勘误 2026-10-17，执行实证】**「preBuild doFirst」时点错误：tauri `BuildTask`/`android-studio-script`
   在 gradle 中段全量重写生成 Kotlin，会抹掉 preBuild 补丁。实际修法=挂 `rustBuild*` finalizedBy +
   `compile*Kotlin` dependsOn 双时序（补丁在生成之后、编译之前），三构建复证——详见 progress.md 对应
   Ruling；语义「当次 APK 即含补丁」不变。
   （npm script 前置 / 构建后重放两条路已否：前者插不进单次 `tauri android build` 调用内、后者对
   当次 APK 无效——R2-F8。）
2. **修复（两分支同内容）**：RustWebViewClient.kt 类字段区加 `private val retriedUrls = mutableSetOf<String>()`；
   `onReceivedError` 的条件（锚 `request.url != lastInterceptedUrl`）改为
   `request.url != lastInterceptedUrl || retriedUrls.add(request.url.toString())`（同 URL 首次进重试臂、
   二次不进——`Set.add` 返回是否新增）；函数头注释补两行说明（同 URL 重试一次=tauri.localhost
   冷启竞态自愈，KI-061）。
   **【勘误 2026-10-17，审查实证】**上句 replace 串照抄会绕过模板自带的 `errorCode==ERROR_CONNECT &&
   isForMainFrame` 守卫（解析成 `(X&&Y&&A)||B`——子框架错误可劫持主 WebView 导航）。正确形态=
   整条件带括号：`if (error.errorCode == ERROR_CONNECT && request.isForMainFrame &&
   (request.url != lastInterceptedUrl || retriedUrls.add(request.url.toString()))) {`——语义
   「同 URL 首次进重试臂」不变、守卫罩住 B 臂。详见 progress.md 对应 Ruling（2026-09-22「plan 逐字
   文本即审查对象」同族教训）。
3. **入库收编（分支 A 必做；分支 B 跳过——补丁源=脚本+gradle 钩子已入库，生成物继续不追踪）**：
   app/.gitignore（client/src-tauri/gen/android/app/.gitignore，现规则 `/src/main/**/generated`）
   该行后追加三行（目录解禁→内容全禁→单文件放行）：
   `!/src/main/**/generated/`
   `/src/main/**/generated/*`
   `!/src/main/**/generated/RustWebViewClient.kt`
   验证 `git check-ignore client/src-tauri/gen/android/app/src/main/java/com/aerofold/app/generated/RustWebViewClient.kt`
   无输出（=不再被忽略）。若否定规则不生效（父目录规则吞掉）→ 兜底 `git add -f` 同文件，验证
   `git ls-files --error-unmatch <同文件路径>` exit 0。两段任一达成即收编完成，补丁随本任务 commit
   入库（R2-F3）。
Interfaces: Produces=白屏自愈行为（分支 A 另产 .gitignore 例外/收编）。
验证期望：APK 构建 exit 0；`grep -c "PATCH-MARK-20261017"`（构建后）按分支 A=1/分支 B=0（B 时
`grep -c "patch-webview-client" client/src-tauri/gen/android/app/build.gradle.kts`≥1）；分支 A 时
`git ls-files --error-unmatch` 同文件 exit 0（收编生效）；真机（T8）`adb shell am force-stop
com.aerofold.app`+`am start` 循环 5 次，每次 uiautomator dump 出现 `发送文件`（正常界面），
0 次出现 `网页无法打开`。commit：`fix(android): 冷启 tauri.localhost 同 URL 一次重试（KI-061）`。

## T8 — 验证批 + 双端出包

画像: 性质=操作; 难度=机械; 领域词=[构建, 真机, 出包]
技能消费：verification-before-completion+android-dev+systematic-debugging；gradle-build 仅当 T7 分支 B 命中时触发（android-dev 不用其 android_build_and_run，构建走 tauri CLI——裁定留痕）。

步骤（顺序执行）：
1. 全量单测对照（**勿在此重录基线**——此刻代码已是变更后态，重录即假绿；基线 N0/N0r 已于 T0 录入；
   命令与读数规则与 T0 **完全同源**）：
   `cd F:/workspaces/AeroFold/client/src-tauri && cargo test -p aerofold-core 2>&1 | grep "test result"`
   （壳 workspace）期望 0 failed 且 unit-test 行计数 = **N0 + 6**（T1 两条 + T2 四条，全落
   aerofold-core 包）；`cd F:/workspaces/AeroFold && cargo test --workspace 2>&1 | grep "test result"`
   （根 workspace）期望 0 failed 且 unit-test 行计数 = **N0r + 0**（根 members=crates/*，本批无根侧
   新测试——归属注记 R2-F13）。读数规则同 T0（unit-test 摘要行 N；Doc-tests 行忽略）。
2. 前端：`cd client && npm run build`（含 tsc）exit 0。
3. Android 出包：`cd client && npm run tauri android build -- --apk --debug --target aarch64`（若
   package.json 无此 script，用 `npx tauri android build --apk --debug --target aarch64`；`--apk` 必带
   ——an02 事实 1：缺省出 AAB 不出 APK；单 target aarch64 出 arm64 APK 足够真机）；产物=
   client/src-tauri/gen/android/app/build/outputs/apk/ 下 .apk；`MSYS_NO_PATHCONV=1 adb install -r <apk>`
   （源路径用 Windows 形）。注意 an02 事实 4：冷构建一过性 exit 101（rlib 竞态）判据=原样重跑即绿。
4. 真机验证矩阵（**logcat 全程常开留证**（R2-F12）：另开终端
   `MSYS_NO_PATHCONV=1 adb logcat -v time > F:/workspaces/AeroFold/.gotmp/t8-logcat.txt` 后台持续，
   矩阵结束再停；任一子步异常即截取对应时段片段入 progress.md）：
   a. T7 白屏循环（T7 验证期望同款，5 次）；
   b. T4 源预检手测（删副本→发送→见文案）+ **多文件部分缺失臂**（选 a+b、删 a 副本后发送——
      见文案且 **b 不自动发出**，需用户再动作才发；2026-10-17 T4 审查裁定「预检失败灭弧一次」
      语义的手测面，单文件全缺失与部分缺失两臂都跑）；
   c. T6 选件 3 次正常臂；
   d. 传输冒烟：配对后发 1 个小文件一次——**成败都留证**：成功=完成卡+diag 无 `[send] start err
      code=`；失败=diag 若有 `[send] start err code=RELAY_CONNECT_FAILED` 即 T1/T2/T3 链路按预期
      工作（灰度窗网络失败不算代码失败，KI-057），记一行「传输冒烟结果 + 网络侧证据」；
   e. KI-057 恢复判据顺带观测（稀缺窗聚类，一次真机窗消解挂起项）：冒烟同时跑 receiver rest
      probe（既有探针命令，docs/runbooks/ 内 grep `rest probe` 定位）并观察 relay attach 行为；
      两判据「rest probe ok」+「relay attach 非常态 Closed×3 消失」全中 → 记 progress.md 并更新
      known-issues.md KI-057 状态；未中 → 记「KI-057 未恢复（观测值：<两项各实测值>）」一行。
5. Windows 出包：`cd client && npm run tauri build`；产物=client/src-tauri/target/release/bundle/nsis/
   AeroFold_*_x64-setup.exe 存在且大小 >10MB（实测记录具体值）；安装留待用户（不自动覆盖安装，
   进度停点=报路径给用户）。
Interfaces: Consumes=全部；Produces=出包产物+验证记录（progress.md 追加）。
commit：无（构建产物不入库）；验证记录进 progress.md。

## 执行编排预分配表

**免产**（coding-forge 路径：代码主导 + git，coding-forge 自带角色分配；阶段 4 入口确认的
是任务序列 T0→T8 与实现/审查分席安排）。

## 编织裁定

无信号命中（UI 信号判定=未命中：本批改动为文案/行为/错误面，无视觉还原实现动词，docs/designs/
视觉稿不构成对拍需求；信号扫描留痕见 progress.md 开账行）。

## 风险登记

| 风险 | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R1 KI-057 灰度窗让传输验证不可判 | 服务器 443 新握手被随机掐断 | T8-4d 传输冒烟假红 | 可逆（重测） | 成败双留网络侧证据再定性；传输级验收显式挂「待 KI-057 恢复窗」 |
| R2 gen/ codegen 每构建覆盖（T7 分支 B） | T7 步骤 1 标记消失 | 补丁丢失→白屏回归 | 可逆 | 分支 B 的幂等补丁脚本 + 构建后 grep 标记断言 |
| R3 重试拉长失败体感 | 弱网下 3 轮拨号全败 | 「秒失败」变「慢失败」 | 可逆 | 总预算≈3×拨号超时+3s 上限写死；T5 进行时文案告知重试中 |
| R4 SOURCE_LOST 判定误伤 | 非 NotFound 的 IO 错误被映射 | 用户看到误导文案 | 可逆 | T2 反例断言（非 NotFound 仍 INTERNAL_ERROR） |
| R5 NPE 无法定性（KI-060 根因） | MIUI 系统侧栈截断 | 选件回执偶发丢失仍可能 | 不可逆（系统） | T6 自检为缓解；重访触发=下次复现抓全栈（挂起项已记） |

注记（R2 备案裁定，2026-10-17）：
1. SOURCE_LOST 落点=build_manifest 的 `Io(NotFound)` 匹配，**不给 SendError 新增 SourceLost 变体**
   （命名邻接风险不存在；执行者误加变体=越权改 crates 公共错误面，禁）。
2. T7 步骤 1 标记法构建 + T8 出包 = 同批多次 Android 构建，**接受**（incremental 缓解；构建前按
   磁盘纪律 `df -h /f` 核余量）。
3. Windows 出包前移案**弃**（反方成立：真机验证若发现新问题，前移的 exe 即陈旧产物；保持 T8 末位）。

## 技能消费裁定

（工序 4 彩排 Phase 2 回收 + 编排者逐条裁定，2026-10-17；任务块 `技能消费:` 行与本节同源。）

| 任务 | 适用步骤 | 采用组件 | 裁定 |
|---|---|---|---|
| T0 | 锚点预验+基线 | verification-before-completion | 采用 |
| T1 | 重试环+测试 | rust-patterns+rust-testing | 采用（rust-testing「测试禁真实 sleep」与 3s 真实用例相抵，**以 plan 为准**——裁定留痕） |
| T2 | 错误码/映射/测试 | rust-patterns+error-handling+rust-testing | 采用 |
| T3 | diag 一行 | 无 | 采用（显式「无」） |
| T4 | 源预检文案 | error-handling（轻剂量：失败文案与降级路径核对） | 采用 |
| T5 | 重试放宽+文案 | error-handling | 采用（固定间隔与上限**以 plan 为准**——裁定留痕） |
| T6 | 回执自检 | 无 | 采用（显式「无」） |
| T7 | 白屏竞态 | systematic-debugging+kotlin-patterns+android-dev | 采用 |
| T8 | 验证+出包 | verification-before-completion+android-dev+systematic-debugging；gradle-build **条件触发**（仅 T7 分支 B） | 采用（android-dev 不用其 android_build_and_run，构建走 tauri CLI——裁定留痕） |
| 全批 | 引擎 | coding-forge | 采用 |

弃用建议全部**采用弃用**：code-review/full-review/investigate、computer-use、tdd、
ui-forge/product-design、react-testing（理由照录彩排 exclusions 与 UI 信号未命中）。
why-not 行全部收悉采纳：error-handling×T1（TS/Rust 域差）、kotlin-patterns×延迟 loadUrl 方案
（已弃案）、gradle-build 降条件触发、systematic-debugging 不映射实施步、android-dev×T3（并入 T8）。

---
审计指针：`.caliber/review-logs/2026-10-17-relay-retry-and-ki-fixbatch.md`（阶段 3 起建）。
