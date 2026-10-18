# 2026-10-18 局域网直传观测位 plan（ML 级，coding-forge 路径，v2 冻结）

> 绑定权威文档。执行者=逐字执行的 coder 席（dispatch 形态）；本文件是唯一规格来源。
> doc-graph 注记：本 plan 不引用 FR/NFR/R/D 编号（Ruling-17 承重遗留驱动的观测面任务），ripple 检查 N/A。
> 台账：`.caliber/exec/2026-10-18-lan-path-observability/progress.md`；选材：同目录 selected-material.md。
> 版本史：v1（制坯+Step1 自审 4 修）→ v1.1（方案 review 席 M1-M10）→ **v2（三席合流裁定落定，冻结执行版）**。

## 对齐快照

**目标重推**：为局域网直传补「结果可观测」观测位——本次传输走直连还是中继（pathType）、打洞耗时（punch_ms）、FPX 交换耗时（fpx_ms）、打洞超时计数（punch_timeouts）四量，UI 传输会话卡可见 + diag 日志可机器取证；双端重建（Windows bundle + Android APK）后在真机跨网段二级 NAT 拓扑验证直连生效且吞吐 ≥ 2× 中继档；顺带消化 KI-073（Confirmed 臂失败 detail 透传）。

**道层条款**：无——轻量档未澄清。执行期默认价值序：真机验证数据诚实 > 全绿好看（回退/失败也是数据，禁事后改判据）。

**开放决策点+方案选定记录**：方案=「引擎决策点单源采三量 → path-established 帧三臂统一 → UI 信息行 + 前端收帧 diag 落盘」（台账 Ruling-1）。Q1-Q6 裁定：两段计时并列 / 进程内计数 / path 二分+outcome 附注 / 双向均主判定 / ≥2× relay 过线不达如实分诊 / e2e path 字段纳入。三席合流增补裁定：Ruling-4（S1 清除点改会话发起触发位，完成卡数据保留至下次发起——缺席默认可推翻）、Ruling-5（S2 徽标按 pathMetrics 改显消同屏矛盾——缺席默认可推翻）。淘汰路线留档：纯日志方案、服务端回填 connect.established、JSONL 旁路（理由全文见台账对照表行）。

**挂起项（带触发器）**：
1. lan/srflx 候选种别细分显示——触发器=用户要求区分「局域网直连」与「打洞直连」时；
2. punch_timeouts 持久化跨重启——触发器=出现跨重启计数需求时；
3. 服务端 path_type 回填历史页——触发器=历史页显示既往会话路径需求立项时；
4. 直连尝试失败的完整 io 诊断面（超变体名级）——触发器=真机排障需要更深 detail 且 G4 复查通过时。

**前提清单**（任一破=停下报编排者）：
1. race 段与 FPX 段可分计时（strict_direct.rs 内实序=步④ race 先、步⑤ FPX 写出后，两段相邻边界清晰；controller.rs:53「FPX 交换截止窗」注释系 FPX_DEADLINE 语义出处、旧晋升流顺序与本插桩面无关，勿混——2026-10-18 实证）；
2. `fn err(` 与 `fn err_after_fpx(` 两构造器是 punch_timeout 类错误的全集出口（构造点收口覆盖全部路径）；
3. 桌面 diag 文件通道可 grep（`%LOCALAPPDATA%/com.aerofold.app/aerofold-debug.log`，commands.rs:715-724 实证）；Android 侧取证主通道=uiautomator dump 信息行文本——diagTrace 仅写应用私有目录文件，仓内无 android_logger/tauri-plugin-log，logcat 不产 [path] 行，release APK 私有目录 adb 不可直读（2026-10-18 实证）；
4. SessionCard 组件被桌面发送/接收屏与移动端屏共用（一改全端生效）；
5. `safe_payload_never_leaks_secrets` 回归测试可扩枚举守住 GC2；
6. 双端重建 runbook（docs/runbooks/bundle-ops.md、android-build-deploy.md）逐字可执行；产品操作序列 runbook（docs/runbooks/usage.md 收发节）逐字可执行（T5 传输操作锚）。

## Global Constraints

- **GC1 帧字段闭集**：`path-established` 帧恰好 7 键（type/path/outcome/punch_ms/fpx_ms/punch_timeouts/reason），禁增键；任何扩键须同步扩 `safe_payload_never_leaks_secrets` 枚举并过 GC2 复查。
- **GC2 G4 纪律**：票证/token/session_id/绝对路径/payload 详情永不入帧、日志、UI；KI-073 的 detail 后缀只含失败变体名+计数（例 `handshake_failed x2`），禁 io 错误全文。
- **GC3 C8 契约不动**：既有 `direct-fallback` 降级叙事帧（`direct_fallback_payload()`）与其测试断言零改动；`path-established` 是叠加观测帧，不是替换。
- **GC4 计数口径**：punch_timeouts = 进程内 `AtomicU64` 累计，重启归零，UI/日志如实显示，禁持久化。
- **GC5 单源**：四量只从引擎决策点产出（DirectInfo + 计数器）；前端禁按速率/延迟推断或伪造路径。
- **GC6 判定标准先行**：真机对照判据以本文件 T5 步 0 为准，先于一切真机**传输**动作执行（T4 部署/安装不属传输动作）；如实三态记录，禁事后改判据、禁美化。
- **GC7 每任务一 commit**（fix-round 修复 commit 不计）；commit message 前缀 `T<N>: `，目标分支 `2026-10-18-lan-path-observability`（阶段 4 Setup 建）；T4/T5 操作任务不产产品代码 commit，产物=验证报告文件。
- **GC8 flake 纪律**：punch 族测试 flake（docs/TODO.md「第三次目击即修」行）——验证单红先隔离复跑 3 次再定性，如实登记，禁虚报绿；与「mock 配料自锁/挂超时」区分（后者首败预测面，非 flake，禁按 flake 空转）。
- **GC9 磁盘红线**：构建前 `df -h /f` 余量 ≥10G，不足先清三树 `debug/incremental/`（AGENTS.md 可弃清单）；`release/` 热缓存保留。

## Review Focus

1. GC2 泄漏面：新帧字段与 KI-073 后缀是否会带出 io 全文/路径——T1 有枚举回归与后缀断言，审查时复核后缀构造点只拼变体名。
2. 帧发射恰一性：一会话一方向恰好一帧 path-established——T1 有恰一断言，审查时核所有装配臂无双发路径。
3. 前端清除点对齐（S1 裁定版）：pathMetrics 清除点=会话发起触发位（发送=App.tsx sendStart 闸 invoke 前；接收=acceptSession→answerStart 触发链），**session-started/终态臂均不清**（帧序：path-established 恒先于 session-started 到达，session-started 处清除即抹新鲜值=功能全灭；完成卡需保留信息行故终态不清）——审查时对照 App.tsx 清除判例内容锚 `lastReason: null` 共 4 处（App.tsx 内，store.ts 无清除点）。
4. 对照组污染：RelayOnly 档（prefer_direct=false ∧ strict_direct=false）若设置未生效即跑，对照数据作废——T5 步 1 有 settings 断言锚，审查时核断言先于传输动作。
5. 验证锚与写入清单一一对应：验证报告/取证目录等写入类交付物均有存在性+属性实测锚——审查时逐条对照任务块验证期望（T5 取证落盘规范见 T5 步 3）。

## 契约矩阵

| ID | 契约 | 形态（逐字） | 生产者 | 消费者 |
|---|---|---|---|---|
| K1 | `DirectInfo` | `pub struct DirectInfo { pub punch_ms: u64, pub fpx_ms: u64, pub outcome: &'static str }`；outcome ∈ {"confirmed","partial"} | T1 | T1、T2 |
| K2 | `Decision` 形状 | `Direct(QuicConn, DirectInfo)`（双参——现状单参 `Direct(QuicConn)`，strict_direct.rs:226 实证；QuicConn=aerofold_transport_quic 具体类型）；Relay 变体不动；**Direct 变体构造点=收束点唯一**，测试 fixture 需构造 Direct 时用 `DirectInfo { punch_ms: 0, fpx_ms: 0, outcome: "confirmed" }` 零值形 | T1 | T1（send_engine.rs/recv_answer.rs 臂适配） |
| K3 | 计数器 | `static PUNCH_TIMEOUTS: AtomicU64`（strict_direct.rs 模块级）+ `pub fn punch_timeout_count() -> u64`；bump 逻辑提为 `fn bump_if_punch_timeout(counter: &AtomicU64, code: &str)`（生产构造器以全局调用，测试注入局部计数器） | T1 | T1、T2、T3 |
| K4 | `path-established` 帧 | serde tag="type"，`#[serde(rename = "path-established")] PathEstablished { path: &'static str, outcome: &'static str, punch_ms: Option<u64>, fpx_ms: Option<u64>, punch_timeouts: u64, reason: Option<String> }`；path ∈ {"direct","relay"}；outcome ∈ {"confirmed","partial","none"}（direct 必 confirmed/partial、relay 必 none）；punch_ms/fpx_ms direct 必 Some、relay 必 None；reason direct 必 None、relay 可 Some(变体名) 或 None | T1 | T2 |
| K5 | 发射规则与构造 helper | 三臂统一：①Direct 臂（path="direct"，metrics=DirectInfo）②prefer 回退臂（path="relay"，reason=Some("direct_unavailable_relay")）③直通中继臂（path="relay"，reason=沿用该臂既有叙事变体或 None）；每会话每方向恰一帧；C8 帧照旧另发。构造 helper 逐字（两文件各一对）：`fn path_established_direct(info: &DirectInfo) -> SafePayload`（recv_answer.rs 侧返回 `RecvSafePayload`，下同）与 `fn path_established_relay(reason: Option<&str>) -> SafePayload`；punch_timeouts 由 helper 内部读 `punch_timeout_count()` | T1 | T2 |
| K6 | KI-073 后缀 | 窗尽/直连失败错误 message 追加 ` (dropped: <变体名> x<n>, ...)`（仅当 drop 计数>0；零 drop 无后缀）；多变体按字典序升序、`, ` 分隔（例 ` (dropped: handshake_failed x2, remote_mismatch x1)`） | T1 | T2（lastReason/错误呈现透传） |
| K7 | `SendEventPayload`/`RecvEventPayload` 扩 | TS 联合加 `{ type: "path-established"; path: "direct" \| "relay"; outcome: "confirmed" \| "partial" \| "none"; punch_ms: number \| null; fpx_ms: number \| null; punch_timeouts: number; reason: string \| null }` | T2 | T2 |
| K8 | store `pathMetrics` | `{ path: string; outcome: string; punchMs: number \| null; fpxMs: number \| null; punchTimeouts: number; reason: string \| null } \| null`；字段加在 store 类型与初始值的末尾，默认 null；**清除点=会话发起触发位**（发送=App.tsx sendStart 闸 invoke 前；接收=acceptSession→answerStart 触发链）——session-started/终态臂均不清（S1 裁定：帧序 path-established 先于 session-started；完成卡保留信息行至上会话下次发起） | T2 | T2 |
| K9 | UI 信息行文案与徽标 | 信息行：direct+confirmed `直连 · 打洞 {punch_ms}ms · FPX {fpx_ms}ms`；direct+partial `直连（单向建链）· 打洞 {punch_ms}ms · FPX {fpx_ms}ms`；relay `中继`，reason=="direct_unavailable_relay" 时 `中继（直连不可用，已回退）`，reason 为 null 或其他变体时仅 `中继`；punch_timeouts>0 时行尾追加 ` · 打洞超时累计 {punch_timeouts}`。徽标（S2 裁定；**2026-10-19 勘误〔KI-076 修向裁定 A〕**：徽标仅 transferring 态进度块渲染，终态臂（完成/失败/过期/拒绝）只渲染信息行不渲染徽标——裁定补此限定后契约与 SessionCard.tsx:338/:416 现状一致，零代码改动）：pathMetrics 在场时 path=="direct"→徽标显 `直连`，path=="relay"→徽标显既有中继文案（PATH_LABEL.relay 语义）；pathMetrics 为 null→`选路中`（现状不变） | T2 | T2 |
| K10 | diag 行格式 | `[path] path={path} outcome={outcome} punch_ms={数值或 -} fpx_ms={数值或 -} timeouts={punch_timeouts}` + reason 非 null 时尾随 ` reason={reason}`；key=value 空格分隔，数值面禁千分位。会话锚行同批新增：`[session] started`（session-started 帧时）与 `[session] done result={ok|error}`（终态帧时，取 report 载荷 `result` 字段） | T2 | T5（grep 取证） |
| K11 | e2e 终报扩 | 终报 stdout 单行 JSON 增 `"path":"direct|relay"`、`"punch_ms":<u64或null>`、`"fpx_ms":<u64或null>`、`"punch_timeouts":<u64>` 四键（punch_timeouts 值源=K3 全局计数如实累计） | T3 | T4/T5（预验与归因） |

## 任务块

### T1 引擎观测面（DirectInfo + 计数 + path-established 帧 + KI-073）

画像: 性质=新增; 难度=集成; 领域词=[Rust, strict_direct, 事件帧, serde, GC4]
技能消费: [rust-patterns, flash-model-code-discipline, Explore, verification-before-completion]（context7/rust-build-resolver 条件启用）

步骤：
1. `client/src-tauri/core/src/strict_direct.rs`：在 `pub enum Decision<C>` 定义前加 K1 `DirectInfo` 结构（逐字签名）；加 K3 计数器、读函数与 `fn bump_if_punch_timeout(counter: &AtomicU64, code: &str)`。
2. Decision 枚举 Direct 变体改双参（K2）；全部 `Ok(Decision::Direct(` 构造点与匹配点按编译器枚举适配（send_engine.rs/recv_answer.rs 消费臂、测试 fixture 用 K2 零值形）。
3. 计时插桩：race 起跑点起 punch 计时、race 收束（`match race(...)` 出结果处）停表；FPX 写出点起 fpx 计时、FPX 读收束（peer_fp 落定处）停表——Q1 裁定「两段计时并列」，QUIC 握手段不入任何一表；在 Direct 成功收束点（构造 `Decision::Direct` 处）装配 K1，两值毫秒 u64。计时点位以内容锚定位（race 调用处与 FPX 帧写出处，函数体内部），行号注记 L441/L467 仅供参考。
4. 计数 bump：`fn err(` 与 `fn err_after_fpx(` 构造器内，`code == CODE_PUNCH_TIMEOUT` 分支各调 `bump_if_punch_timeout(&PUNCH_TIMEOUTS, code)`。
5. KI-073：Confirmed/Partial 臂的 drop-and-continue 循环收集 drop 原因变体名计数（`remote_mismatch`/`handshake_failed` 两变体，与既有注释锚一致）；窗尽/失败错误 message 末尾按 K6 追加后缀，零 drop 不加。
6. 帧契约：SafePayload（send_engine.rs `pub enum SafePayload`）与 RecvSafePayload（recv_answer.rs `pub enum RecvSafePayload`）各加 K4 变体（逐字）；`safe_payload_never_leaks_secrets` 两处回归测试枚举同步扩。
7. 三臂发射按 K5：两文件各实现 K5 两个构造 helper，在各装配臂 emit；每臂恰一帧。
8. 新增测试（红→绿；单元测试落位=strict_direct.rs 内 `#[cfg(test)]` 模块，与既有测试同文件）：
   - `direct_info_metrics_populated`：回环直连成功 → DirectInfo.punch_ms/fpx_ms ≥0、outcome=="confirmed"；
   - `punch_timeout_counter_bumps_on_err`：局部计数器自相对断言——构造 2 次 punch_timeout + 1 次 udp_blocked 后局部计数恰为 2；另加全局冒烟一行（构造一次后 `punch_timeout_count()` ≥ 构造前值，宽容断言防并行干扰）；
   - `window_exhaustion_detail_suffix_lists_drops`：两个 observed 候选源（prebound 双源配料）均握手失败 → 窗尽错误 message 含 ` (dropped: handshake_failed x2)`，零 drop 场景 message 无后缀；
   - 集成测试 `path_established_frames_all_arms`（client/src-tauri/tests/strict_direct_loop.rs）**五腿一体**：①单向建链腿（Partial，前批 B 任务形）→ 恰一帧 path="direct" outcome="partial"、metrics 数值在场；②机会式回退腿（前批 F 任务形）→ 恰一帧 path="relay" reason=="direct_unavailable_relay"；③直通中继腿（RelayOnly）→ 恰一帧 path="relay"；④strict 三分类错误场景（udp_blocked/nat_symmetric_bilateral/punch_timeout）→ **零帧负向断言**（错误路径不产 path-established）；⑤Confirmed 成功腿（仿 `confirmed_host_rejects_non_confirmed_source` 的 prebound+mock ACK 配料，confirmed 源成功 dial）→ 恰一帧 path="direct" outcome=="confirmed"。全部帧字段逐一对 K4 断言。

Interfaces：
- Consumes：K1-K4（自产）、`direct_fallback_payload()`（C8 不动）、`CODE_PUNCH_TIMEOUT` 常量。
- Produces：K1-K6 全部。

验证期望：
- `cd client/src-tauri && cargo test -p aerofold-core` → `test result: ok`，0 failed，passed ≥185（基线 182 + 新增 3，实测终值如实入报告）；
- `cd client/src-tauri && cargo test --test strict_direct_loop` → `test result: ok. 4 passed; 0 failed`（基线 3 + 新增 1 个五腿一体测试）；
- `grep -c "path-established" client/src-tauri/core/src/send_engine.rs` ≥2 且同命令对 recv_answer.rs ≥2（变体定义+发射点）；
- `cargo fmt --check -p aerofold-ui -p aerofold-core && cargo clippy --all-targets -- -D warnings` 双闸 exit 0。

### T2 前端消费面（invoke/store/App/SessionCard/diag）

画像: 性质=新增; 难度=集成; 领域词=[TypeScript, React, zustand, SessionCard, diag_trace]
技能消费: [flash-model-code-discipline, Explore, verification-before-completion]

步骤：
1. `client/src/lib/api/invoke.ts`：`SendEventPayload` 与 `RecvEventPayload` 两联合各加 K7 变体（逐字）。invoke.ts 只改类型，不加 diagTrace 调用（调用落点=App.tsx，见步 3/5）。
2. `client/src/state/store.ts`：状态类型与初始值末尾加 `pathMetrics`（K8 逐字，各 1 处共 2 处）。清除点按 K8（S1 裁定）实现在 App.tsx，store.ts 内不加清除。
3. `client/src/App.tsx`：`onSendEventPayload` 与 recv 对偶 switch 各加 `case "path-established"`：写 store.pathMetrics + 调 `diagTrace` 输出 K10 行（调用形态仿既有 completion 埋点判例）。帧字段→store 字段映射逐字：`punch_ms→punchMs`、`fpx_ms→fpxMs`、`punch_timeouts→punchTimeouts`、`path/outcome/reason` 原名直传；null 值原样传 null。并在 sendStart 闸（invoke 前）与 acceptSession→answerStart 触发链各加 `pathMetrics: null` 清除（K8）。
4. `client/src/components/session/SessionCard.tsx`：传输中与完成态两处各加一行信息行，文案模板 K9 逐字（数值直接插值，禁换算、禁伪造）；punch_timeouts==0 时无超时后缀；pathMetrics 为 null 时不渲染信息行。徽标按 K9 徽标规则改显（消「选路中」与「直连」同屏矛盾）。
5. `client/src/App.tsx` 内 session-started 与 send-report/recv-report 既有 case 各加一行 `diagTrace`（`[session] started` / `[session] done result={result}`，result 取 report 载荷 `result` 字段），供 T5 端到端耗时差分（RFC3339 时间戳由 diag 通道自带）。

Interfaces：
- Consumes：K7-K10（K7 镜像 T1 的 K4）、diagTrace（壳命令既有）。
- Produces：K8-K10。

验证期望：
- `cd client && npx tsc --noEmit` → exit 0，零错误行；
- `grep -c "path-established" client/src/lib/api/invoke.ts` = 2（两联合各一）；
- `grep -c "pathMetrics" client/src/state/store.ts` = 2（类型+初始值）；`grep -c "pathMetrics" client/src/App.tsx` ≥4（两 case 写入 + 两触发位清除）；
- 信息行文案对照 K9 逐字抽查（reviewer 点检）；徽标规则对照 K9 徽标句点检。

### T3 e2e 终报 path 字段（含服务器探针前置）

画像: 性质=新增; 难度=机械; 领域词=[Rust, e2e, JSON]
技能消费: [rust-patterns, flash-model-code-discipline, verification-before-completion]

步骤：
0. 服务器可达探针（temporal ②：T3/T4/T5 共用，进入设备/构建窗口前完成）：`C:/Windows/System32/openssl.exe s_client -connect 203-0-113-10.sslip.io:443 -brief` 3 秒超时判「握手完成」即通（禁 curl schannel 单视角，KI-039 判例）；结果记台账供 T3/T4/T5 复用；不通=R4 处置（等窗/换出口），本地观测面验收不依赖它。
1. `client/src-tauri/examples/e2e.rs`：终报 struct（`duration_millis`/`mbps` 同结构体，e2e.rs:92-107 实证）末尾加 K11 四键；终报 JSON 逐字含四键。
2. selfloop 两模式的终报装配点同步（relay 模式 path="relay"、strict 模式按实际 Decision 结果如实填）。

Interfaces：Consumes=K4/K11/K3；Produces=K11。

验证期望：
- `cd client/src-tauri && cargo test -p aerofold-core` 全绿不回归；
- `cd client/src-tauri && cargo run --example e2e selfloop --mode relay --out .gotmp/e2e-obs` → **stdout 最后一行**单行 JSON 含 `"path":"relay"` 与 `"punch_timeouts"` 两键（验证判据=stdout 管道捕获，不依赖 --out 目录内文件名）。

### T4 双端重建 + 部署（含 e2e 预验）

画像: 性质=操作; 难度=机械; 领域词=[构建, Tauri, Android, adb]
技能消费: [android-emulator, android-dev, rust-build-resolver（条件）, verification-before-completion]

步骤：
0. 磁盘与进程预检：`df -h /f` 余量 ≥10G——**当前实测 9.7G<10G，本步预期动作=先清三树 `debug/incremental/`（GC9 可弃清单）再构建**；`tasklist` 无 cargo/rustc/tauri 在跑；`adb devices` 确认 2d4553bd 在列且状态 device（temporal：设备在线窗检查前置）。
1. e2e 预验（Q6 裁定）：`cd client/src-tauri && cargo run --example e2e selfloop --mode strict --out .gotmp/e2e-obs`——期望 stdout 最后一行 JSON 含 `"path"` 与 `"punch_timeouts"` 键（strict 同机打洞可能 punch_timeout，**值任意如实即可，判据=键在场；退出码非 0 可接受，禁用 `&&` 链把非零退出当阻断**；close-race 判例：同机双实例 strict 打洞环境性失败属预期）。
2. 桌面重建：按 docs/runbooks/bundle-ops.md 逐字（release 构建，不设 CARGO_TARGET_DIR）；产物锚=安装包/可执行文件存在且 mtime 为当日（`stat` 输出日期）；**桌面新包安装/启动**（bundle-ops 安装节逐字）并记录构建指纹（exe 路径+mtime）。
3. Android 重建：按 docs/runbooks/android-build-deploy.md 逐字（ndk.dir 钉 28.1.13356709、`tauri android build --apk --target aarch64 --target x86_64` 产 universal APK）；冷构建一过性 rlib 竞态（an02 判例）=同命令原样重跑即绿，归档勿当回归；记 APK SHA256。
4. 部署：`MSYS_NO_PATHCONV=1 adb -s 2d4553bd install -r <apk>`（记 `Success` 行）+ `am start` 界面正常 + `pidof <包名>` 在场；白屏=force-stop+12s 后重启自愈（android-forensics 判例），自愈后复核。包名=`com.aerofold.app`（diag 路径锚同源）。

Interfaces：Consumes=K11（预验）；Produces=双端新产物 + 构建/部署指纹记录（入 T5 报告）。

验证期望：
- e2e 预验 stdout JSON 含 `"path"` 键（grep 命中 1 行）；
- 桌面产物 `test -f` 通过 + mtime 当日 + 桌面安装启动记录在案；
- `adb -s 2d4553bd shell pm list packages | grep com.aerofold.app` 命中 1 行 + `uiautomator dump` 主界面文本正常（无「网页无法打开」错误页）+ `pidof com.aerofold.app` 非空。

### T5 真机验证剧本 + realnet (b) 关账

画像: 性质=操作; 难度=判断; 领域词=[真机, adb, uiautomator, 取证, 对照实验]
技能消费: [verification-before-completion, android-dev, android-emulator, diagnosing-bugs+debugger（异常时条件）]

步骤 0（判定标准，先于一切真机传输动作，GC6）：以下判据先写入 `.caliber/exec/2026-10-18-lan-path-observability/realnet-verify.md` 开头后才开始步骤 1：
- 对照矩阵：设置档(2) × 方向(2) × 重复 3 轮 = **12 组数据行**。设置档：实验档 `prefer_direct=true ∧ strict_direct=false`；对照档 `prefer_direct=false ∧ strict_direct=false`。方向：PC 发→手机收、手机发→PC 收。**同档连跑成块**（3 轮×2 方向连续跑完再切档，切档后截设置屏图）。
- fixture：16MiB 随机文件，现场生成并记 SHA256。生成命令（Windows PowerShell）：`powershell -c "$b=New-Object byte[] 16777216;(New-Object Random).NextBytes($b);[IO.File]::WriteAllBytes('F:\workspaces\AeroFold\.gotmp\fixture-16m.bin',$b)"`；SHA256：`certutil -hashfile F:\workspaces\AeroFold\.gotmp\fixture-16m.bin SHA256`（16MiB 补偿短传输时间戳精度，temporal ③）。
- 过线判据：实验档任一方向 path="direct"（outcome=confirmed|partial）成立；该方向实验档 mbps ≥ 2× 对照档同方向 mbps。
- 记录判据：每组一行，列=`轮次|档位|方向|path|outcome|punch_ms|fpx_ms|punch_timeouts|mbps|duration|取证指针`（11 列）+ 取证指针（截图/文本文件名）；任一轮回退/失败如实记录并单列「非直连观察」节，禁改判据、禁补测替换数据。
- 双端版本断言（temporal ③）：桌面 exe 指纹（路径+mtime）与 T4 记录一致；手机 `dumpsys package com.aerofold.app | grep versionCode` + T4 的 install Success/pidof 记录在案——两端均指向 T4 产物，防旧安装版混入。
1. 设置断言（对照组污染防线，Review Focus 4）：每档跑前读设置屏（手机=uiautomator dump；桌面=设置屏截图或 `window.__TAURI_INTERNALS__.invoke` 读 settings 复核——an02 事实 10）确认双键状态与档位一致后才传输。
2. 传输执行：操作序列按 docs/runbooks/usage.md 收发节逐字（发送端选文件→发起→接收端输入会话号/密钥→接受→传输完成）；桌面=coder 席驱动+截图判读（无编程驱动通道，computer-use 不在组件清单——手工/截图通道，卡壳即停报编排者）；手机=uiautomator dump + CDP + 物理 tap（三通道分工 an02 事实 11）。轮间复位=每轮新会话（上一轮完成卡清零后再发起）。
3. 取证落盘规范：目录 `.caliber/exec/2026-10-18-lan-path-observability/realnet-evidence/`；命名 `r<轮>-<exp|ctl>-<pc2ph|ph2pc>-<desktop|phone>.png`（截图）与 `.txt`（uiautomator dump/日志摘录）。四通道：桌面 diag 文件 `grep "\[path\]"` K10 行 + 桌面截图（SessionCard 信息行+徽标可见）；手机 uiautomator dump 信息行文本 + 同名 .txt 落盘（手机 [path] 行唯一机读面=UI 文本——diagTrace 不写 logcat；logcat 仅辅查 OS/引擎噪声）。
4. 吞吐差分：**同侧取时=发送侧** `[session] started`/`[session] done` 两 diag 行 RFC3339 时间戳差 + fixture 字节数 → mbps（时间戳精度不足时在报告注明口径；fixture 16MiB 已设精度补偿）；对照 K11 e2e 终报口径核对（允许算法口径差异，报告注明）。
5. realnet (b) 关账：`.caliber/exec/2026-10-17-lan-direct-path-opt/realnet/BLOCKED.md` 卡点 1-4 逐条销项（卡点1 观测面=本批产物；卡点2 双端产物=本批重建+版本断言；卡点3 驱动通道=coder+四通道实证；卡点4 验证预算与磁盘=本批专项工位+T4 步 0 磁盘预检 GC9）；「服务器可达」系排除项非卡点（其 openssl 复核属 T3 步 0 既有证据）；结果写 realnet-verify.md 终节。

Interfaces：Consumes=K9/K10/K11 全部；Produces=realnet-verify.md（12 组数据表+取证指针+三态结论）+ realnet-evidence/ 目录。

验证期望：
- realnet-verify.md 存在（`test -f`）且含 ≥12 组数据行（`grep -c "^|"` ≥ 14——表头+分隔行+12 数据行）与过线判据结论行（`grep -c "过线判定"` ≥ 1）；
- 实验档 direct 观察若成立：`grep "path=direct" <diag>` 命中 ≥1 + 对应截图文件存在（realnet-evidence/ 内 `test -f`）；
- 任一方向未达过线：报告「非直连观察」节非空 + 分诊一行（如实，不改判据）；
- 双端版本断言行存在（`grep -c "版本断言"` ≥ 1）。

## 编织裁定

无信号命中（UI 信号 = 未命中，依据：本任务 UI 面为既有信息面板加朴素文本行，无新视觉稿交付物驱动，非视觉还原实现——见选材产物留痕行）。

## 风险登记

| # | 风险 | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|---|
| R1 | Android 冷构建一过性 rlib 竞态（an02 判例） | T4 首跑 exit 101 | 构建停顿 | 可逆 | 同命令原样重跑，绿则归档勿当回归修 |
| R2 | 真机直连方向不对称/Partial 主导 | T5 实验档 outcome=partial 或单向 | 过线判定 | 可逆 | 按 GC6 如实三态；双向都跑都记录；confirmed 或 partial 均算 direct 成立 |
| R3 | punch 族测试 flake（TODO 第三次目击即修） | T1/T3/T4 验证单红 | 验证噪声 | 可逆 | 隔离复跑 3 次再定性（GC8），如实登记；mock 配料自锁/挂超时≠flake（首败预测面） |
| R4 | 服务器可达性干扰窗（KI-039 sslip.io/KI-018b/KI-057 443 拦截窗） | T3/T4/T5 REST/WS 或 e2e 不达 | 真机验证停 | 可逆 | T3 步 0 openssl 探针前置三任务复用（禁 curl schannel 单视角）；等待窗口或换出口；本地观测面验收不依赖它 |
| R5 | 磁盘不足 10G（当前 9.7G 已触发） | T4 预检 | 构建失败 | 可逆 | T4 步 0 预期动作=清三树 debug/incremental（GC9），留 df 前后双验证 |
| R6 | T1 Decision 形状涟漪面 | 编译错误面超预期 | T1 耗时 | 可逆（git revert） | 编译器枚举适配点机械适配；不改语义；超预期即停报编排者 |
| R7 | SessionCard 四屏复用的信息行布局溢出 | 首组截图信息行超出 Block | UI 观感 | 可逆 | **首组截图即判 R7，溢出立即停矩阵**；修复=T2 fix round → T4 重建部署 → T5 整批重采（同判据，禁新旧构建数据混用）；文案缩行优先于改布局 |

## 技能消费裁定（彩排 Phase 2 合流回写）

| 任务 | 建议（彩排席） | 裁定 | 理由 |
|---|---|---|---|
| T1 | rust-patterns+Explore+flash-model-code-discipline+context7（条件）+rust-build-resolver（条件）+verification-before-completion | 采用（预绑定=前四件；后两件条件启用） | 枚举改造/AtomicU64/内容锚定位逐项命中；serde 存疑即查；R6 超预期才启用 resolver |
| T2 | flash-model-code-discipline+Explore+verification-before-completion+context7（条件） | 采用（预绑定=前三件） | JSX 嵌套编辑其真实案例同型；清除点/判例定位需侦察 |
| T3 | rust-patterns+Explore+flash-model-code-discipline+verification-before-completion | 采用 | 终报 struct 扩键+实测背书 |
| T4 | android-emulator+android-dev+rust-build-resolver（条件）+verification-before-completion | 采用（预绑定=android 两件+verification） | 部署/读屏/截图对口；构建步 runbook 权威（弃 android_build_and_run，见下） |
| T5 | verification-before-completion+android-dev+android-emulator+diagnosing-bugs+debugger（条件） | 采用（预绑定=前三件；诊断两件异常时条件启用） | GC6 机制化最强命中点；异常先建反馈回路 |
| T1-T3 review | code-review 双轴框架 + code-reviewer 执行席 | 采用（审查席=caliber:code-reviewer，per 2b 映射） | 双轴框架喂 plan 判据；执行席按全局专业化偏好 |
| T4 步3 | （弃）android_build_and_run | 弃用采纳 | runbook 钉 tauri android build 逐字，构建入口不匹配 |
| T5 步1 | （弃）CDP 桌面设置读 | 弃用采纳 | 桌面 devtools 默认关；主通道改 invoke settings 复核 |
| T5 步2 | （弃）computer-use | 弃用采纳 | 不在组件清单；手工/截图通道，卡壳停报 |
| T5 步5 | （弃）debugger（R4 场景） | 弃用采纳 | 环境可达性非代码缺陷，按 R4 处置 |

## 复审留痕（2026-10-18 三席合流，v1 → v2）

审查链：Step 1 自审 4 修（计数测试竞态/K6 排序/K7-K8 映射/帧测试场景）→ 三席并行（方案 review 席 M1-M10 已修+S1/S2 冻结；彩排席 Phase1 困惑点位+Phase2 技能两表；temporal 席 8 建议+8 备案）→ 编排者引用式汇总裁定落本版。

### S 组裁定

- **S1（方案 review 标 User Challenge；编排者重分类=设计缺陷级 Mechanical+契约涟漪，修复方向被帧序事实强制——session-started 处清除即抹新鲜值=功能全灭，无第二可行方向）**：清除点改=会话发起触发位（已落 K8/RF3/T2 步 2/3）；「完成卡数据保留至下次发起」产品语义微决策记 Ruling-4（缺席默认可推翻）。
- **S2（Taste）**：缺席默认裁定选项 (a)——徽标按 pathMetrics 改显（已落 K9 徽标句/T2 步 4）；记 Ruling-5（可推翻）。

### 合流采纳清单（彩排/temporal）

矩阵算术 12 组（双席命中）；八字段→11 列钉死；diagTrace 落点=App.tsx 统一；T5 操作序列锚=usage.md、轮间复位、取证落盘规范；T1 测试落位/五腿一体/零值 fixture；T4 补 adb devices/桌面安装启动/strict 预验非零退出码；T3 stdout 判据+探针前置；fixture 16MiB+SHA256；同侧取时；版本断言；BLOCKED 卡点 1-4 销项；R7 首组截图即判+整批重采回环；R4 扩 T3/T4/T5 挂 KI-057；GC6 措辞统一「传输动作」；GC7 commit 规范；K5 helper 签名逐字；K9 relay 其他变体文案。temporal ①「T3 不并 T1」：维持独立任务（独立审查门）采纳。
