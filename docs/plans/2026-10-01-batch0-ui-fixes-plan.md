# 批 0 客户端四小修 plan（0B 回填 / 429 retry_after / 侧栏未注册 / 暂停卡接真）

> 2026-10-01 caliber ML（用户拍板）。引擎路径 = coding-forge（代码主导+git）。
> 读者 = 逐字执行的 coder：不看其他文档也能干完。所有形状已实读源文件核实（锚逐条给出）。

## §1 对齐快照（阶段 1 方案确认记录填入）

- **目标重推**：四项客户端小修合一单元出 0.2.3——发送页文件清单恒显 0 B（stat 回填）、429 错误展示 retry_after_seconds、侧栏「设备：未注册」注册后刷新、待命页「暂停接收」卡接真（GET/PATCH /me 的 receiving_paused）。
- **道层条款**：价值排序 = 正确性 > 用户可感知 > 速度。不可妥协 = ①零服务端/零契约/零 crates 改动；②CI 门全绿（本地门镜像 CI 门）；③G3/G4 脱敏。失败的形状 = 修显示引入新回归，或打包产物与用户实测不符（真人验收已声明后置到物理合并场，属已知情接受）。
- **开放决策点+选定记录**：2026-10-01 用户拍板——子档 ML；四项修法按押注全过（stat 回填 / 注册流回写 store / TS 解析展示 / get_me+me_set_receiving_paused 两命令）。
- **挂起项**（带触发器）：GUI 目测验收 → 物理验收合并场（触发器 = 用户回到物理机旁，与 UC-03/T6 同场）；本批不改浏览器 demo 线静态壳。
- **前提清单**：①me.go GET/PATCH 语义、errors.go 信封形状已实读（§3 锚）；②rest.rs 无 PATCH 方法（需新增 authed_patch_json）；③store/invoke 约定已核；④learnings 消费四件——ui-slice §4（client 源文件编辑纪律）、u-r-03 §二（server 既有语义优先，已核 /me 单端点覆盖需求不做组合）、ui-real-core 教训 2/3/6（闸链全跑/签名实读/tsc 机械闸）、bundle-first（真人验收门后置登记）。

## §2 Global Constraints

1. **白名单零回归**：`git diff main -- server/ crates/ tools/` 必须为空——本批只动 client/**。
2. **worktree 隔离**：`.caliber/work/2026-10-01-batch0-ui-fixes` 单分支——**本条的「禁 push/merge/动 main」只约束 coder 在 worktree 内的行为**；merge（--no-ff）与打包（T6）由编排者在主仓执行（gate/CI 绿后，编排收口命令串禁并行：先 gate 后 merge）。`git add` 只显式路径；worktree 内禁 npm install（junction 复用主仓 node_modules）；release 出包只在主仓热缓存（worktree release target 11G 撑盘实证）。
3. **G3/G4**：日志/报错面 sid %.8s；token/JWT/ticket/plaintext 禁入日志与 git；文件路径可入 UI 态（既有 files 清单先例）禁入日志。
4. **Tauri 命令三面**：新命令 = commands.rs 定义 + lib.rs `generate_handler!` 注册 + invoke.ts 包装，缺一即假绿/假死。
5. **编辑纪律**：client 源文件一律 Edit 工具定点改，禁正则/脚本批处理（CRLF/缩进/insert 三雷，ui-slice §4）。
6. **逃逸词禁令**：plan 与代码注释禁「适当/视情况/必要时」类未展开判断。
7. **TDD 半剂量（彩排裁定）**：T1/T2/T4 执行序 = 先写该任务单测（函数未实现的编译红/断言红 = RED 目击）→ 实现 → 转绿；plan 步骤号按阅读序排列不打乱，执行时测试先行。
8. **命名约定**：新增测试函数名必须含验证过滤词前缀（T1=file_stats、T2=envelope/retry_after、T4=me_），否则 §7 过滤命令不命中。
9. **npm 任务级门 = 四门**：`npm run build && npm run lint && npm run check:no-mock && npm run format:check`（凡任务块写「npm 门」即此四门，与 §7-4 同形）。

## §3 Review Focus（≤5）

1. **429 fixture 必须取服务端真实信封**：`{"error":"RATE_LIMITED","message":"rate limit exceeded","details":{"retry_after_seconds":17},"request_id":"x"}`——形状锚 = errors.go errorEnvelope（`details,omitempty`）+ devices.go writeRateLimited（secs 为 int、`(retryAfter+time.Second-1)/time.Second` 向上取整）。
2. **PATCH /me 体只含出现字段**：me.go patchMeHandler——全缺→400、null 视同未出现、未知字段→400。客户端恒只发 `{"receiving_paused": <bool>}`，禁捎带 name。
3. **RestError::Status 加字段的全部触碰点**：构造点（rest.rs send() 内一处）与全部匹配点（commands.rs to_cmd_error + 测试面）——grep `RestError::Status` 全仓枚举，编译器兜底构造点，匹配点struct pattern 无 `..` 会编译错。
4. **SendScreen 双站点回填全覆盖**：Tauri dialog 线（SendScreen.tsx `open` 回调内 addFiles）与 Tauri drop 线（onDragDropEvent 的 drop 分支 addFiles）均须挂回填；浏览器 HTML5 commitFiles 线（`size: f.size` 本真）不动。
5. **暂停卡失败回滚**：乐观翻转后 PATCH 失败必须回滚旧值并呈现错误码；浏览器静态壳 JSX 一个字符不动。

## §4 契约矩阵

| ID | 契约 | 形状（逐字） | 定义点 | 消费点 |
|---|---|---|---|---|
| C-1 | FileStat | `#[derive(Serialize, Debug, PartialEq)] pub struct FileStat { pub path: String, pub size: Option<u64> }`（serde 字段名 = JSON 键 path/size；size=null 表 stat 失败） | commands.rs T1 | invoke.ts、SendScreen |
| C-2 | file_stats 命令 | 内核 `pub(crate) fn file_stats_core(paths: &[String]) -> Vec<FileStat>`（纯同步，`std::fs::metadata(p).ok().map(\|m\| m.len())`，顺序与输入一致，零出站）；壳 `#[tauri::command] pub async fn file_stats(paths: Vec<String>) -> Result<Vec<FileStat>, CmdError>` 恒 `Ok(file_stats_core(&paths))` | commands.rs T1 | lib.rs 注册、invoke.ts `fileStats` |
| C-3 | CmdError 扩字段 | `pub struct CmdError { pub code: String, pub message: String, #[serde(skip_serializing_if = "Option::is_none", default)] pub retry_after_seconds: Option<u64> }`——`CmdError::internal` 内置 None；全部结构体字面构造点 grep `CmdError {` 枚举补 `retry_after_seconds: None`（编译器兜底） | commands.rs T2 | 全命令面、invoke.ts |
| C-4 | RestError::Status 扩字段 | `Status { status: u16, code: Option<String>, message: Option<String>, retry_after_seconds: Option<u64> }`；`ErrorEnvelope` 加 `#[serde(default)] details: Option<EnvelopeDetails>`，`struct EnvelopeDetails { #[serde(default)] retry_after_seconds: Option<u64> }`；`parse_envelope(text) -> (Option<String>, Option<String>, Option<u64>)` 第三元 = details.retry_after_seconds | rest.rs T2 | commands.rs to_cmd_error |
| C-5 | senderStore.applyFileSizes | `applyFileSizes: (entries: Array<{ abs_path: string; size: number }>) => void`——实现 = `files.map` 内按 `e.abs_path === f.abs_path` 命中则 `{ ...f, size: hit.size }` 否则原样（无 abs_path 项天然跳过） | store.ts T1 | SendScreen 回填 |
| C-6 | useAppStore 扩 | `deviceId: string \| null`（初值 null）+ `setDeviceId: (id: string \| null) => void` | store.ts T3 | SideInfo、Onboarding |
| C-7 | MeInfo | Rust `#[derive(Serialize, serde::Deserialize, Debug, PartialEq)] pub struct MeInfo { pub device_id: String, pub name: String, pub platform: String, pub receiving_paused: bool, pub created_at: String }`（镜像 me.go meResponse 五键）；TS 镜像同名 snake 键 | commands.rs T4 | invoke.ts、ReceiveScreen |
| C-8 | get_me / me_set_receiving_paused | 内核 `pub(crate) async fn get_me_core(client: &reqwest::Client, dir: &Path, base: &str) -> Result<MeInfo, CmdError>`（RestClient::with_identity + authed_get_json("/api/v1/devices/me")）；`pub(crate) async fn me_set_receiving_paused_core(client: &reqwest::Client, dir: &Path, base: &str, paused: bool) -> Result<MeInfo, CmdError>`（authed_patch_json body `{"receiving_paused": paused}`）；壳两枚 `#[tauri::command]`（get_me 无参，me_set_receiving_paused(paused: bool)），server 取 server_base() 单源（resume_state 壳判例） | commands.rs T4 | lib.rs 注册、invoke.ts |
| C-9 | RestClient.authed_patch_json | `pub async fn authed_patch_json<B: serde::Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T, CmdError>`——`self.authed_send(\|token\| self.http.patch(self.url(path)).bearer_auth(token).json(body)).await`（401 刷新链经 authed_send 既有面继承） | rest.rs T4 | C-8 内核 |
| C-10 | invoke.ts 包装 | `fileStats(paths: string[]): Promise<FileStat[]>`（invoke "file_stats"）；`getMe(): Promise<MeInfo>`（invoke "get_me"）；`meSetReceivingPaused(paused: boolean): Promise<MeInfo>`（invoke "me_set_receiving_paused", { paused }） | invoke.ts T1/T4 | SendScreen、ReceiveScreen |
| C-11 | 版本三源+lock | client/package.json、client/src-tauri/Cargo.toml、client/src-tauri/tauri.conf.json 三处 version `0.2.2→0.2.3` + client/package-lock.json 根 version 同步（e18b607 判例=四处同批） | T5 | CI/打包 |
| C-12 | sessionStore 扩 | `lastRetryAfter: number \| null`（初值 null；终态清除与 lastReason 同点——ws.ts 两处逐字：`:391` `st.set({ state: "completed", lastSendPaths: null });` 与 `:394` `st.set({ state: "failed", lastReason: payloadStr(p, "reason"), lastSendPaths: null });`，各补 `lastRetryAfter: null`；另 grep `lastReason` 全 client/src 枚举其余清除点同补） | store.ts/ws.ts T2 | App.tsx catch、SessionCard |
| C-13 | TS 错误归一对象 | invoke.ts 错误归一返回形状 `CmdErrorInfo = { code: string; message: string; retry_after_seconds?: number }`（invoke 抛错经归一 helper 后的消费类型；retry_after_seconds 仅当 Rust CmdError 携带时出现） | invoke.ts T2 | App.tsx/SessionCard catch |

## §5 任务块

### T1 file_stats 命令 + SendScreen 双站点回填

画像: 性质=修bug; 难度=机械; 领域词=[tauri-command, file_stats, SendScreen, senderStore]
技能消费: [executing-plans（步骤框架）, flash-model-code-discipline（TSX 编辑）, rust-patterns（Option 组合子）, rust-testing（测试组织）, TDD（RED 半剂量）, verification-before-completion（验证门）]

步骤：
1. commands.rs：加 C-1 FileStat、C-2 file_stats_core/壳（落点 = commands.rs 命令区，沿 resume_state 段注释风格）。
2. lib.rs `generate_handler!` 注册 `commands::file_stats`（沿 commands::device_id_get 行插入）。
3. store.ts useSenderStore 加 C-5 applyFileSizes（SenderStore interface + create 实现同点改）。
4. invoke.ts 加 `FileStat` 镜像（`export interface FileStat { path: string; size: number | null; }`）+ C-10 fileStats。
5. SendScreen.tsx：顶部加 `import { fileStats, type FileStat } from "../lib/api/invoke";`（与既有 `from "../lib/api/rest"` 同目录层）；useSenderStore destructure 现 addFiles 同点加 applyFileSizes；Tauri dialog 线 `addFiles(paths.map(...))` 之后与 Tauri drop 线 `addFiles(picked.map(...))` 之后各挂同一回填调用（`paths`/`picked` 即入参）：
   ```ts
   void fileStats(paths)
     .then((stats) =>
       applyFileSizes(
         stats
           .filter((s): s is FileStat & { size: number } => s.size !== null)
           .map((s) => ({ abs_path: s.path, size: s.size })),
       ),
     )
     .catch(() => {}); // stat 失败静默：size 留 0 与现行为一致
   ```
   从 useSenderStore 取 applyFileSizes（现 destructure addFiles 同点加）。浏览器 commitFiles 线不动（`size: f.size` 本真）。
6. 单测（commands.rs tests 区）：`file_stats_core` 三测试——①temp 目录写 5 字节文件 → 返回项 size=Some(5)（temp 目录创建沿 rest.rs:345 `identity_dir(tag, token)` 判例用 `std::env::temp_dir().join(唯一名)`）；②不存在路径 → size=None；③输入两项（一存在一不存在）→ 返回长度=2 且顺序一致。

Interfaces：Consumes = C-1/C-2/C-5；Produces = C-1/C-2/C-5/C-10(fileStats)。
验证：`cd client/src-tauri && cargo test file_stats` → 3 passed；`cd client && npm run build && npm run lint && npm run check:no-mock` 全绿。
commit：`feat(batch0): file_stats 命令+发送页文件大小 stat 回填（dialog/drop 双站点+applyFileSizes）`

### T2 429 retry_after_seconds 贯通

画像: 性质=新增; 难度=集成; 领域词=[rest.rs envelope, RestError, CmdError, 429, retry_after]
技能消费: [executing-plans, error-handling（仅原则面——形状以 C-3/C-12 snake_case 为准，其 TS class/camelCase 形状禁用）, flash-model-code-discipline, rust-patterns, rust-testing, TDD（RED 半剂量）, verification-before-completion]

步骤：
1. rest.rs：C-4——EnvelopeDetails 结构、ErrorEnvelope 加 details、parse_envelope 三元返回、send() 构造 RestError::Status 补 `retry_after_seconds`（= 第三元）。
2. grep `RestError::Status` 与 `parse_envelope` 全 src-tauri/src（含 tests 区）：Status 匹配点逐一核 struct pattern 含 `..` 或新字段；parse_envelope 全部调用点改接三元返回。
3. commands.rs：C-3——CmdError 字段、internal 置 None、`CmdError {` 字面构造点全补；to_cmd_error 的 Status 臂透传 `retry_after_seconds`。
4. store.ts sessionStore：C-12 lastRetryAfter（interface+初值+ws.ts 两处终态 set 清 null 处同步加 `lastRetryAfter: null`——ws.ts 现有 `st.set({ state: "completed", lastSendPaths: null })` 与 failed 行两处）。
5. App.tsx SendBridge 组件 catch（锚 = 现 `useSessionStore.getState().set({ state: "failed", lastReason: code });` 行，App.tsx:240 实读）：同 catch 内从归一错误对象（C-13）取 `retry_after_seconds`——存在（number）则置 `lastRetryAfter` 该值，**不存在则显式置 null**（与终态清除同义，防上一次残留）；SessionCard「继续发送」handleResume 的 catch（锚 = SessionCard.tsx:124-139 区间，guard 行 `if (!sessionId || resuming || lastSendPaths === null) return;` 实读）同形。
6. invoke.ts：错误归一 helper（现 `return { code: "UNKNOWN", message: String(e) };` 所在函数）按 C-13 透传 `retry_after_seconds`（入参对象含该键且为 number 时携带，否则省略）；同文件 export C-13 `CmdErrorInfo` type。
7. SessionCard 原因行（现 `原因：{lastReason}`）：改 `原因：{lastReason}{lastRetryAfter !== null && \`（约 ${lastRetryAfter} 秒后重试）\`}`；lastRetryAfter 从 useSessionStore 取。
8. 单测：①parse_envelope 喂 §3-1 真实 fixture → `(Some("RATE_LIMITED"), Some("rate limit exceeded"), Some(17))`；②喂无 details 信封 `{"error":"X","message":"y"}` → 第三元 None；③to_cmd_error 对 `RestError::Status{status:429, code:None, message:None, retry_after_seconds:None}` → code="RATE_LIMITED"（fallback_code 既有面）、retry_after_seconds=None。

Interfaces：Consumes = C-3/C-4/C-12；Produces = C-3/C-4/C-12。
验证：`cargo test envelope` + `cargo test retry_after` → 新增 3+ 测试 passed；`cargo clippy --all-targets -- -D warnings` 绿；npm 三门绿。
commit：`feat(batch0): 429 retry_after_seconds 信封解析贯通（rest→CmdError→store→SessionCard 展示）`

### T3 侧栏「设备：未注册」注册后刷新

画像: 性质=修bug; 难度=机械; 领域词=[SideInfo, useAppStore, onboarding, deviceId]
技能消费: [executing-plans, flash-model-code-discipline, frontend-patterns（zustand selector 模式对照）, verification-before-completion]

步骤：
1. store.ts useAppStore：C-6（interface+初值+setter）。
2. Onboarding.tsx：`await registerDevice(base.origin);`（当前未接住返回值，实读 :71）改为 `const info = await registerDevice(base.origin);`，下一行（`await presenceStart(base.origin);` 之前）加 `useAppStore.getState().setDeviceId(info.device_id);`（registerDevice 返回 DeviceInfo{device_id, created}）；import useAppStore。
3. SideInfo.tsx（:14-45 实读——effect 已有 `let disposed = false` 模式）：删 `const [deviceId, setDeviceId] = useState<string | null>(null);` 行；挂载 effect 内既有 `void deviceIdGet().then((id) => { if (!disposed) setDeviceId(id); })` 的 `setDeviceId(id)` 改为 `useAppStore.getState().setDeviceId(id)`；组件内 deviceId 消费改为 `const deviceId = useAppStore((s) => s.deviceId);`；import 区删 useState（若无其他消费）加 `import { useAppStore } from "../../state/store";`（相对路径沿文件内既有 `../../lib/api/invoke` 同层）。
验证：`npm run build && npm run lint && npm run check:no-mock` 绿；`grep -n "useState" client/src/components/ui/SideInfo.tsx` 无 deviceId 相关行残留。
commit：`feat(batch0): 侧栏设备 ID 注册后即时刷新（useAppStore 回写+SideInfo 订阅）`

### T4 待命页「暂停接收」卡接真（GET/PATCH /me）

画像: 性质=新增; 难度=集成; 领域词=[ReceiveScreen, /me receiving_paused, authed_patch_json, 乐观更新]
技能消费: [executing-plans, rust-patterns（泛型签名）, rust-testing（#[tokio::test]）, TDD（RED 半剂量）, flash-model-code-discipline, frontend-patterns（键盘可达性/乐观更新模式）, error-handling（catch 处理原则）, verification-before-completion]

步骤：
1. rest.rs：C-9 authed_patch_json。
2. commands.rs：C-7 MeInfo + C-8 两内核两壳（壳取 server_base() 单源，沿 resume_state 壳 :1696-1704 判例）；lib.rs 注册两命令。
3. invoke.ts：C-10 getMe/meSetReceivingPaused + MeInfo 镜像。
4. ReceiveScreen.tsx：暂停卡 isTauri 分支实化为新组件 `PauseCardLive`（文件内新增，沿 AllowlistCardLive 同文件判例）；浏览器分支 JSX 一个字符不动：
   - state：`paused: boolean | null`（null=加载中）、`busy: boolean`、`errCode: string | null`；
   - 挂载：`void getMe().then((m) => setPaused(m.receiving_paused)).catch(() => setPaused(null))`；
   - toggle（onClick 与 onKeyDown 双挂，键盘沿既有 Enter/Space 判例）：`paused===null \|\| busy` 直接 return；否则乐观 `setPaused(!paused)` + `setBusy(true)` → `meSetReceivingPaused(!old)` → then 以响应 `m.receiving_paused` 为准收官 + `setErrCode(null)`；catch 回滚 `setPaused(old)` + `setErrCode(code)`；finally `setBusy(false)`；
   - tag 文案双态：`paused ? "已暂停 · 全部密钥失效" : "未暂停 · 正常待命中"`；errCode 非空时追加 `（操作失败：{errCode}）`；
   - 开关类名沿既有 `af-switch / af-switch-on` 三态逻辑（paused===null 时 af-switch 且禁点）。
5. 单测（mock HTTP responder 沿 commands.rs tests ㉛ resume_state 判例的本地区块应答器）：
   - `get_me_core`：mock 200 返回五键 JSON → 解析 `receiving_paused==true`、请求 method=GET、path=`/api/v1/devices/me`；
   - `me_set_receiving_paused_core(true)`：断言请求 method=PATCH、path 同上、body 逐字 `{"receiving_paused":true}`（禁含 name）；mock 200 回 `{"device_id":"dev_x","name":"n","platform":"windows","receiving_paused":true,"created_at":"2026-10-01T00:00:00Z"}` → 返回 receiving_paused==true。
   - 内核测试的 dir 注入沿用测试面 identity_dir 判例（内含有效 token 身份——authed_send 前置 identity_or_missing）。

Interfaces：Consumes = C-7/C-8/C-9/C-10；Produces = C-7/C-8/C-9/C-10。
验证：`cargo test me_` → 新增 2+ 测试 passed；clippy/fmt 绿；npm 三门绿。
commit：`feat(batch0): 待命页暂停接收卡接真（authed_patch_json+get_me/me_set_receiving_paused+PauseCardLive 乐观更新回滚）`

### T5 版本三源 0.2.3

画像: 性质=配置; 难度=机械; 领域词=[版本三源, package-lock]
技能消费: [executing-plans（最低剂量）, verification-before-completion]

步骤：C-11 四处 0.2.2→0.2.3（package-lock.json 顶层 `"version"` 与 `packages[""].version` **两处都改**）；随后 `cd client/src-tauri && cargo check` 使 Cargo.lock 内本包版本条目同步（Cargo.toml 版本变更后 lock 由 cargo 自更新，Cargo.lock 入 commit）。
验证：`grep -rn '"version": "0.2.3"' client/package.json client/src-tauri/tauri.conf.json` 各命中 1 + `grep -c '"version": "0.2.3"' client/package-lock.json` ≥2 + `grep -n '^version = "0.2.3"' client/src-tauri/Cargo.toml` 命中 + `grep -A1 '^name = "aerofold' client/src-tauri/Cargo.lock | grep -c 'version = "0.2.3"'` ≥1；`cd client && npm run build` 绿。
commit：`chore(batch0): 版本三源+lock 0.2.2→0.2.3（0.2.3 = 批 0 四小修用户包）`

### T6 打包 + 指纹登记（编排者 inline，主仓热缓存，非 coder 面）

画像: 性质=操作; 难度=集成; 领域词=[NSIS, dmg, hdiutil, bundle-ops]
技能消费: [verification-before-completion]

步骤（编排者在主仓执行，merge 后；merge 主体 = 编排者，见 §2-2 约束域注）：主仓 NSIS build（命令与产物路径以 docs/runbooks/bundle-ops.md 为准，执行时实读该文）→ macmini SSH dmg（hdiutil 路线；`export PATH=/opt/homebrew/bin:$PATH` 首行 + `git checkout -f` 防 tar 残留，docs/runbooks/bundle-ops.md §7 要领）→ 双产物指纹登记 bundle-ops §7 → docs/TODO.md 三行关账标注（2026-09-30 0B+429 同行、2026-09-29 侧栏行、2026-09-28 暂停卡行）→ 远程装机面（Win NSIS 用户 RDP 自装；macOS 归物理场）。
验证：双产物路径存在 + 指纹入档 + TODO 三行状态翻 closed。

## §6 风险登记

| 风险 | 触发 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| RestError::Status 匹配点漏改 | grep 不全 | 编译错误 | git revert | 编译器兜底构造点；匹配点 T2-2 显式枚举 + clippy 闸 |
| 回填竞态（stat 返回前用户删文件/已发送） | 慢盘/大文件 | size 显示滞后 | 无害 | applyFileSizes 按 abs_path 匹配现清单，已删项天然跳过；发送后 size 仅显示面 |
| 暂停卡 PATCH 401 | token 过期 | 单次操作失败 | 自动 | authed_send 刷新链既有面继承（rest.rs:199-225） |
| prettier format:check 红 | 新代码风格不符 | CI 红 | 可修 | coder 收尾前 `npm run format`（或 npx prettier --write 触碰文件）再跑 format:check |
| CmdError 加字段破坏既有 TS 消费 | serde skip_none 漏配 | TS 收到 undefined 键 | 编译/运行时可查 | C-3 的 skip_serializing_if 配置为硬条款；既有消费只读 code/message 不受影响 |
| macmini dmg 构建陷阱 | PATH/tar 残留 | 出包失败 | 重跑 | T6 逐字 bundle-ops §7（PATH 首行+checkout -f+--sandbox-safe） |
| 真人验收后置的残雷 | 物理场才暴露 | 单屏显示缺陷 | 下批热修 | 已声明物理合并场（用户裁定）；0.2.3 远程可验项 = CI+编译级+CLI 面 |

## §7 验证总门（本地门镜像 CI 门，逐项）

1. `cd client/src-tauri && cargo fmt --check` → 零输出
2. `cd client/src-tauri && cargo clippy --all-targets -- -D warnings` → 零 warning
3. `cd client/src-tauri && cargo test` → 全绿（含新增 file_stats×3 + envelope/retry_after×3 + me_×2）
4. `cd client && npm run build && npm run lint && npm run check:no-mock && npm run format:check` → 全绿
5. 白名单：`git diff main --stat -- server/ crates/ tools/` → 零输出
6. T5 后三源+lock grep 四锚命中 0.2.3
7. merge 后 CI（client-smoke）观察绿；server-ci/e2e-ci 纯 client 改动不触发

## §8 技能消费裁定（工序 4 彩排后回写，2026-10-01）

彩排 = fresh 零背景基线 agent 单派遣两阶段（confusion-hunt + 技能消费映射）。

| 任务 | 建议 | 裁定 | 理由 |
|---|---|---|---|
| T1 | executing-plans/flash-model-code-discipline/rust-patterns/rust-testing/TDD(RED 半剂量)/verification-before-completion/frontend-patterns | 前六采用，frontend-patterns 弃用 | C-5 实现形状已锁死，模式对照无增量 |
| T2 | +error-handling/rust-patterns/systematic-debugging(条件件) | error-handling 采用但仅原则面（TS class/camelCase 形状禁用——C-3/C-12 锁 snake_case）；systematic-debugging 降为红灯 fallback | 根因已被 plan 锚定，首线启用=重复调查 |
| T3 | executing-plans/flash-model-code-discipline/frontend-patterns/verification-before-completion | 全采用；TDD 弃用 | 前端无测试基建，本批不引入（超 plan 范围） |
| T4 | 八件（含 error-handling/frontend-patterns） | 全采用（error-handling 同 T2 限定） | — |
| T5 | executing-plans（最低剂量）/verification-before-completion | 采用 | — |
| T6 | verification-before-completion | 采用；其余全「无」 | 操作面，无代码编辑与测试 |
| 批级 | code-review（双轴，Spec 轴吃 §3） | 采用 | 阶段 5 批级 diff 审查，fixed point=main |
| T1/T2/T4 | rust-testing 工具面（mockall/proptest/criterion/coverage） | 弃用 | 零 crates 改动条款；mock 应答器沿 tests ㉛ 判例 |
| T1/T2/T4 | TDD 全剂量 Iron Law（先测后码重排） | 调整为 RED 半剂量（§2-7） | 步骤序不动，测试先行编译红即 RED |

彩排修复回写（9 项）：GC2 merge 主体矛盾（§2-2 约束域注）、C-13 TS 错误类型契约、T2 catch else 置 null、npm 门统一四门（§2-9）、测试命名约定（§2-8）、T1 import 步、T3 SideInfo 实读锚（:14-45 disposed 模式既有）、T5 package-lock 两处 version、T6 bundle-ops 全路径+merge 主体。

---

**总结行**：彩排发现 9 项（P0×2 = GC2 merge 主体矛盾/C-13 TS 类型缺口；P1×5；P2×2），全部回写；技能消费裁定 10 行（采用 8 任务组/调整 1/弃用 3）；自审 FIX 4 项（T3 Onboarding 未接返回值/T2 parse_envelope 枚举/T5 Cargo.lock/T6 TODO 三行）。收敛轮次 = ML 单轮彩排。未决项 = NO UNRESOLVED。审计指针 = .caliber/exec/2026-10-01-batch0-ui-fixes-plan/progress.md。
