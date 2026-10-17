# plan：局域网直传优化批（F+D+B）——跨网段二级 NAT 直传落地（2026-10-17）

> 级别 ML（用户预声明）；引擎 = coding-forge（判据见其 SKILL.md §何时使用「代码主导且有 git」——skill 原文 §锚）。
> **v2**（2026-10-17）：阶段 3 三席合流修订——architect 方案 review 6 Mechanical + 彩排期望级缺口 + temporal 16 提名（双命中 2 点）逐条消化；修订要点见各节内联注记。
> 数值均实测或标注出处（规则：未测量值不进 plan）。

## 对齐快照（方案确认记录）

**目标重推**：在同物理局域网跨网段（二级 NAT）拓扑下让传输能走局域网直传——默认「优先直连、失败回中继」，严格模式（FR-8.8）语义不动；先以 T0 实验证实单向可达前提，再按 D→F→B 序落地。

**道层条款**：不可妥协 = ①FR-8.8 严格语义零变更（strict_direct=true 仍 fail-hard 三码闭集）；②数据面安全不降级（观察源必须校验）；③失败必须可见（错误码/降级叙事，禁静默吞）。失败的形状 = 「直连声称成功但数据走的中继」（假直连）不可接受；「直连失败回中继且用户可见降级叙事」可接受。

**开放决策点 + 方案选定记录**（双轨对照：分析席 B+D vs 挑战席 debugger F+D+B）：
- 选定 **F+D+B（按 T0→D→F→B 序）**，挑战席押注 70%；三处采纳修正：①B 主方向只改 host 侧（guest 本就确认）②B 必须同步修 FPX 时序死点 ③E 叠 D-1 才有收益。
- 挂起 **A（PathController 接线）**：B⊂A（controller.rs race 调用点同一函数）；触发器 = B 稳定后产品要做「传输中晋升/周期重探」时。
- 挂起 **C（IPv6 候选）**：触发器 = T0 主臂证伪且 E 不可行时，或用户 IPv6 环境就绪时。
- 挂起 **B 重开触发器**（v2 补，temporal ④-3）：若 T0 主臂证伪致 B 挂起——用户完成 E+D-1 改造后重跑 T0 主臂、或拓扑变更、或 IPv6 就绪时重开 B。
- 备选 **E+D-1（网络侧 AP 桥接）**：本户今日止血路径，用户可自行操作；不进本批代码。
- **Ruling-5（v2，User Challenge 可翻）**：`prefer_direct` 默认 **true**（能走就走为默认体验）；诚实成本数字 = 直连尝试失败时连接建立增量上界 ≈**8s+RTT**（3s race + N×1s STUN + 3s 候选窗 + RTT，N=offer 下发 stun_servers 数），回退动作本身零耗时（relay 已连接）；8s 成本待 A 落地后经晋升制消解。用户可一句话翻为默认 false。成本补行 [ADDED 2026-10-17 终审 T2-M4 账目闭合]：+≤3s GET 兜底上界（仅 peers 空触发——D-2 兜底 GET 慢响应/黑洞 3s timeout 封顶，超时臂同失败臂语义空 Vec 不拖等待窗）。

**前提清单**：①拓扑推断「手机→PC 单向可达」待 T0 实验证实/证伪（[推断]）；②FPX 交换经 relay 控制信道合法（u-c-04 裁定 D-C2a，控制面 ≠ 数据面）；③race 失败点在 FPX 之前、relay 流零字节消费（[代码] strict_direct.rs race 失败臂先于 FPX write 臂）；④quinn 收尾须持连宽限（close-race 家族，fb93a85 在位）。

**席位裁定**：方案挑战者 = debugger（用户指定，已执行）；阶段 3 review = architect 方案 review 模式（用户指定，已执行）；彩排 = fresh 零背景（已执行）；时间维透镜 = temporal-reviewer（已执行）。实现席位 = coding-forge 自定席 + 每任务 fresh 审查（v2 Ruling，temporal ①-1 消化——免产预分配表语义确认）。

## Global Constraints

- **GC1** FR-8.8 语义零变更：`strict_direct=true` 路径的三码闭集（`udp_blocked`/`nat_symmetric_bilateral`/`punch_timeout`）与 fail-hard 行为不动；F 的回退只发生在 `strict_direct=false && prefer_direct=true` 模式。回退点闭集 = FPX 交换**前**的失败点 + **Partial 建链失败**（v2 补：observed serve/dial 超时亦回退——temporal ④-1）；FPX 后的 QUIC 失败（非 Partial 路径）保持报错（relay 流已消费 FPX 帧）。
- **GC2** B 的观察源必须三重校验后才可建链：tag 合法 + role 字节相反 + 源跨 ≥2 轮稳定（轮节拍=既有 race 轮间隔 500ms，2 轮≈1s 上界）；服务端 QUIC 侧须绑定观察源（`remote_address` 过滤为底线，FPX `peer_fp` pin 为增强）。
- **GC3** T0 实验 socket 形态必须 `ListenPacket/WriteTo/ReadFrom`（禁 Dial connected-UDP——u-m2-04 实证兄弟口回包被内核丢）。
- **GC4** 票证/token/密钥明文不入日志与测试输出；错误码=变体名级（G4 纪律）；失败 UI 必须显错误码/降级叙事（close-race 教训 4）。
- **GC5** 测试禁零命中假绿（绿名单解析 + 逐当事方推演）；真 UDP punch 测试注意 workspace 并行 flake（TODO:31 两次目击）——新增 punch 测试串行敏感面显式标注并避免并行共享端口。
- **GC6** 逐字锁 API 形态前实读源文件核实（u-m2-08）；grep 断言期望值预跑实测（规则 C）；验证 FAIL 先分解复核期望值再裁定改实现还是改断言（规则 E）。契约矩阵行号=冻结时坐标，任务起点按内容锚重定位（temporal ③-5）。
- **GC7** 每任务验证通过立即 commit（规则 F）；单任务一 commit，禁批量后补。
- **GC8** 新增状态一律 session_id 键控多路（u-r-02 判例）——禁模块级 OnceLock 新单例。
- **GC9** 回退进 relay 腿后的收尾语义 = relay 腿语义（wr.shutdown 排干 + 持连宽限）；B/strict 腿收尾 = quinn finish + close_grace；收尾腿型枚举义务（close-race 教训 1）随 T8 核对表闭合。

## Review Focus（spec 隐含、无任务验证直接覆盖的失效模式）

1. **假直连**：B 的 QUIC 建链宣称直连但实际流量仍经 relay——T5 断言 pathType 为闭集值 **`ipv4_punch`**（v2 修：`direct` 不在 `lan|ipv4_punch|tcp_punch|ipv6|relay` 闭集，假红）。
2. **prefer 模式行为回归**：默认开 prefer 后失败路径连接增量 ≈8s+RTT（Ruling-5 已诚实入账）——T4 具名测试 `prefer_fallback_overhead_is_instant`（断言回退动作零耗时=relay 已连接可即发）+ 降级叙事可见。
3. **观察源校验绕过**：伪造 PUNCH 源劫持 host serve——T5/T7 断言（role/稳定/remote_address）。
4. **FPX 窗数值**：12s 覆盖严格模式全序 ≈8s+RTT（裕度 ~1.5×）；host fail-hard 反馈同步拖长至 12s（常量双端共用——v2 显式接受）——T6 测试钉 12s 覆盖 + T8 真机记录 fpx 实际耗时。
5. **模式优先级混乱**：strict∧prefer 同真/存量 settings 兼容——T3 契约表 + 优先级单测。

## 契约矩阵

| # | 契约 | 形态（锁定面=名称+语义；语法以实读/编译为准） | 生产点 | 消费点 |
|---|---|---|---|---|
| C1 | `punch::race` 返回 | 枚举 `RaceOutcome::{Confirmed{..}, Partial{socket, observed: Vec<ObservedSrc>}, Timeout}`；`ObservedSrc{ addr: SocketAddr, role_opposite: bool, stable_rounds: u8 }`；Confirmed 语义不变。**v2 补**：既有 race 测试迁移到新枚举；`controller.rs` race 调用点 match 臂同步（F-3）；T4 消费面随 Partial 落地同步扩展（Partial 在 prefer 模式走 B 尝试、失败回退；strict 模式 Partial 失败仍三码语义） | crates/aerofold-transport-quic/src/punch.rs（T5） | strict_direct.rs（T5/T4）、controller.rs（T5，F-3 补） |
| C2 | 模式语义 | settings 增 `prefer_direct: bool`（**缺字段→true**：serde `default = "<fn>"` 返回 true 的函数，**不是** `#[serde(default)]`——后者对 bool 默认 false，字面执行陷阱）；优先级表：`strict_direct=true`→仅直连（FR-8.8）｜两者皆 false→纯中继｜`strict_direct=false && prefer_direct=true`→机会式（F） | client/src-tauri/core/src/settings.rs（T3/T4） | send_engine.rs/recv_answer.rs（T4）、UI（T3） |
| C3 | F 回退出口 | `run_strict` 失败臂在 prefer 模式返 `Decision::Relay(relay)`（回退点闭集见 GC1）；两调用点接受 Relay 继续 run_send/run_recv；strict 模式不变仍报三码 | strict_direct.rs（T4） | send_engine.rs/recv_answer.rs strict 臂（T4） |
| C4 | 候选 GET 兜底 | 客户端 fn `fetch_candidates(session_id) -> Vec<Candidate>`（GET /api/v1/sessions/{id}/candidates，复用现有 rest 形态）；run_strict 候选等待窗内 peers 空时调用一次 | client/src-tauri/core/src/（T2） | strict_direct.rs（T2）；服务端零改动（GET handler 已在） |
| C5 | D-3 判据收窄 | `nat_symmetric_bilateral` 触发条件收窄为「映射 **IP** 不同」；port-only 差异**载体=Cand.priority 降值**（v2 修，F-6：无可断言注记→钉 priority 载体，不动线格式）+ 继续进 race | strict_direct.rs 判定块（T1） | 三码闭集消费面（不变） |
| C6 | FPX 时序 | `FPX_DEADLINE` 5s→**12s**（仅**改值+注释**，标识符不改名——v2 修，F-2③：改名涟漪面 3 文件不值得）。**v2 修（F-2①）**：controller.rs 钉扎断言 `assert_eq!(FPX_DEADLINE, 5s)` 同步改 12s。**v2 修（F-2②/③-1）**：常量被 host/guest 双端读窗共用，改后 host fail-hard 反馈同步拖长至 12s——显式接受（RF4）；时序分解=3s race + N×1s STUN + 3s 候选窗 + RTT ≈ **8s+RTT**（N=offer 下发 stun_servers 数），12s 裕度 ~1.5× | transport-quic/controller.rs 常量+断言（T6） | strict_direct.rs FPX 交换（消费不变） |
| C7 | UI 模式控件 | 桌面 SettingsScreen「连接与路径」与 MobileSettingsScreen 各一组三选控件（仅中继/优先直连/仅直连）↔ C2 两 bool 映射：(false,false)/(false,true)/(true,*) | client/src（T3） | settings.rs invoke（T3） |
| C8 | 降级叙事 | prefer 回退成功后 `lastReason` 变体= `direct_unavailable_relay`（变体名级），SessionCard DegradeNarrative 呈现「直连未达，已回中继」；fail-hard 三码呈现不变 | client/src（T4） | SessionCard 既有 DegradeNarrative 面 |

## 执行序（v2 补，temporal ②-1/③-4）

**T1 → T2 → T3 → W1（T3 Android 验证 + T0 实验同窗聚类）→ T4 → T6 → T5 → T7 → W2（T8）**。
- T6 先于 T5（FPX 窗先修，防 T5 回环绿而真实 B 被 5s 死点压制——temporal ③-4）。
- T1/T2 同文件同命令，可合并一次 `cargo test -p aerofold-core` 运行（temporal ①-2），commit 仍独立（GC7）。
- 设备窗 W1/W2 聚类：W1 前预检 `adb devices` + win69/macmini 各一条 echo 判活（temporal ②-2）；W1 结果文档记拓扑指纹（SSID/PC IP/手机 WAN 源/AP 隔离/防火墙状态）供 T8 复用。

## 任务块

### T0 单向可达性实验（gate；性质=调研; 难度=集成; 领域词=[UDP, 二级NAT, adb, 可达性]）

1. **预检**（temporal ②-2 补）：`adb devices` 在线；win69 `ssh win69 'echo OK'`、macmini 判活 echo（仅备用臂用，主臂失败才启用，不并行防证据混淆）。
2. PC 侧监听器：Python UDP echo 脚本（bind 0.0.0.0:<port> → recvfrom → 向源地址 sendto 回包）——ListenPacket 形态（GC3）。
3. 手机侧发送：`adb shell "toybox nc --help"` 探测 → 存在则 `nc -u <PC-IP> <port>` 发一包；不存在 → 备用臂 A：win69↔macmini 跨网段对；备用臂 B：请用户装 termux/UDP sender（用户协作停点，不记失败）。
4. 判定与留证：PC 收到包则记录**源地址**（期望 `192.168.1.y:随机口`=手机二级 NAT WAN 侧）+ 回包手机是否收到；五发取证（防火墙关/开、路由、AP 隔离嫌疑逐项）；**拓扑指纹节**（SSID/PC IP/手机源/AP 隔离/防火墙）；**Gate 判定节**三档（temporal ④-2 补）：主臂成立=完整放行 T5-T7；仅备用臂成立=机制证明，T5-T7 放行但 T8 标「用户拓扑未证实」；全失败=停（B/C 挂起，转 E+D-1），T1-T4 照做、T8 降级为 F-only 验证（temporal ④-3 补）。结论落 `.caliber/exec/2026-10-17-lan-direct-path-opt/t0-one-way-result.md`（四节：源地址实录/回包判定/拓扑指纹/Gate 判定）。

验证期望：结果文档存在且四节齐；`test -f` 通过。

### T1 D-3 对称 NAT 判据收窄（性质=修bug; 难度=机械; 领域词=[strict_direct, NAT, STUN]）

1. 判定块（锚：`mapped.len() >= 2`）：比较改 IP 维——IP 不同才 `Err(nat_symmetric_bilateral)`；port-only 差异 → `Cand.priority` 降值（C5 载体）后继续。
2. 单测：`symmetric_nat_ip_differs_fails` / `port_only_mapping_differs_continues`（断言 priority 降值）；单映射不判。
Interfaces：Consumes=STUN 映射元组；Produces=C5。
验证期望：`cargo test -p aerofold-core` 全绿（T1/T2 可合并一次运行）；三码闭集断言不变。

### T2 D-2 候选 GET 兜底（性质=新增; 难度=集成; 领域词=[strict_direct, REST, candidates]）

1. 客户端 `fetch_candidates`（C4；auth 复用现有 rest 形态，实读核实）。
2. `run_strict` 候选等待窗内 peers 空时 GET 一次（并入 pending 去重）。
Interfaces：Consumes=C4；Produces=候选池增量。
验证期望：单测 `candidates_get_fallback_fills_peers`（mock HTTP 复用 testutil 单源 spawn_ok/spawn_server）绿；`git diff <T2 任务起点 commit> -- server/` 空（基线=任务起点，u-m2-08 陷阱④）。

### T3 D-1 直连模式控件（性质=新增; 难度=集成; 领域词=[UI, settings, Android]）

1. settings.rs `prefer_direct`（C2 陷阱注记逐字）。
2. SettingsScreen 三选控件（C7 映射表）；MobileSettingsScreen 新增同款（原「不迁移」注释同步改写）。
3. 优先级单测：strict∧prefer→strict 赢；全 false→纯中继；缺字段→prefer=true。
Interfaces：Consumes=C2；Produces=C7。
验证期望：`cd client && npx tsc --noEmit` 0；`cargo test -p aerofold-core` settings 测试绿；Android 构建+设置页截图（android-dev 臂；Tauri 壳构建入口如 MCP 不识别则回退 tauri CLI + adb 截图——彩排缺口 1 处置）三态可见。

### T4 F 机会式回退（性质=修bug(语义); 难度=判断; 领域词=[strict_direct, send_engine, recv_answer, 降级]）

1. `run_strict` 失败臂按模式分流（C3）：prefer → `Decision::Relay(relay)`（GC1 闭集）；strict → 三码 Err 不变。
2. 两调用点放行 Relay 臂（锚=「strict 臂 Relay 视为 internal error」注释行）。
3. 降级叙事（C8）+ `post_fpx_failure_does_not_fallback` 负向测试。
4. **具名延迟预算测试**（v2 修，F-5/③-2）：`prefer_fallback_overhead_is_instant`——虚拟时钟断言 run_strict 失败判定到 relay 腿可发首字节的回退动作耗时 ≈0（relay 已连接）；总增量上界 8s+RTT 由 Ruling-5 入账非本测试断言。
5. 收尾腿型核对（GC9）登记回退腿=relay 收尾语义。
Interfaces：Consumes=C2/C3；Produces=C8 + 双腿贯通。
验证期望：单测 `prefer_mode_falls_back_to_relay_on_punch_timeout`/`strict_mode_still_fails_hard`/`post_fpx_failure_does_not_fallback`/`prefer_fallback_overhead_is_instant` 绿；`cargo test --workspace` 零失败。

### T6 FPX 时序窗修正（性质=修bug; 难度=机械; 领域词=[FPX, 时序]）【执行序先于 T5】

1. `FPX_DEADLINE` 值 5s→12s + 注释带时序依据（8s+RTT×1.5）；标识符不改名（C6）。
2. **controller.rs 钉扎断言同步 12s**（v2 修，F-2①）。
3. 测试 `fpx_deadline_covers_host_worst_case`：虚拟时钟 guest 读窗 12s > host 最坏到达 8s+RTT。
Interfaces：Consumes=C6；Produces=读窗行为。
验证期望：`cargo test -p aerofold-transport-quic` 全绿（含改后钉扎断言）。

### T5 B 单向建链（性质=新增; 难度=判断; 领域词=[punch, quinn, QUIC]）

1. `race` 超时且有合法观察源 → `RaceOutcome::Partial`（C1）；观察源三重校验（GC2）；状态 session_id 键控（GC8）。
2. host serve-without-confirm：observed 源上等 QUIC dial-in，**等待上限=既有 HANDSHAKE_WINDOW 5s**，超时按 C3 回退/strict 三码语义（v2 补，③-3）；guest observed-dial（反方向）。
3. **同步面**（v2 补，④-1）：punch.rs 既有 race 测试迁移新枚举；controller.rs match 臂同步；T4 消费面扩展（Partial 交互语义按 C1）。
4. 假直连防呆：建链后 pathType=`ipv4_punch` 断言（RF1）。
Interfaces：Consumes=C1；Produces=strict_direct.rs host/guest 续接臂。
验证期望：`cargo test -p aerofold-transport-quic` + `cargo test -p aerofold-core` 双包绿；具名测试 `one_way_punch_host_serves_observed`/`one_way_punch_guest_dials_observed`（v2 补名）/既有 Confirmed 回归绿。

### T7 B 安全收紧 + FPX 信任注记（性质=新增; 难度=集成; 领域词=[安全, conn.rs, pin]）

1. 服务端 QUIC accept 侧 `remote_address` 绑定观察源（底线）；layer_c tag-pin 复用评估实施与否记 Ruling。
2. TODO:24 消化：p2p-direct-path.md 信任模型节补 strict/prefer 分支注记（指针式）。
Interfaces：Consumes=FPX peer_fp/观察源；Produces=accept 过滤。
验证期望：单测 `accept_rejects_non_observed_source` 绿（`cargo test -p aerofold-transport-quic`）；TODO.md 对应行转关闭记录。

### T8 回环全环 + 全量 + 真机最小验证（性质=新增; 难度=判断; 领域词=[测试, e2e, 真机]）

1. 回环全环扩展（u-c-04 配料）：mock REST + prebound_punch_pair（单向形态）+ memory_relay_pair + fake_receiver——具名测试 `loop_ring_strict_fallback_and_oneway_legs`（v2 补名）覆盖 strict 三分片 + F 回退腿 + B 单向腿。
2. 全量：`cargo test --workspace`（N0r 口径：unit-test result 行求和，Doc-tests 忽略）+ `cd client && npx tsc --noEmit` + `go test ./...`（server 零改动亦跑基线）。
3. 真机最小验证：手机↔PC（跨网段）真实小传输——期望 pathType=`ipv4_punch`（B 成立）或降级叙事正确（F 兜底）；**证据含 fpx 实际耗时/timeout 计数**（v2 补，④-6——R3 观测信号）；落 `.caliber/exec/2026-10-17-lan-direct-path-opt/realnet/`。
4. **验收二选一口径**（v2 修，④-4）：(a) 真机证据齐；(b) 设备不可达时 `BLOCKED.md` + 回环全环绿 + 标注「真机未验」——二者都不得宣称 direct 已验证，台账留「真机未验」开放项。
5. 收尾腿型核对表（GC9）：relay/strict-QUIC/prefer 回退腿三腿收尾语义逐行留痕。
验证期望：全量三端绿 + （a|b）证据齐 + 核对表存在。

## 执行编排预分配表

coding-forge 路径（代码主导 + git）——免产，角色由 coding-forge 自定席 + 每任务 fresh 审查（Ruling，v2）；用户席位指定已入对齐快照。**T0 画像=调研不在引擎骨架菜单三档内**（彩排缺口）：组合决策时记 Ruling——T0 走调研内联/executor 形态，不套 TDD 骨架；注入降档同记。

## 编织裁定节

- 信号: UI 信号 = **未命中**（docs/designs/ 无本批视觉稿交付物；T3 为既有设置面板新增控件，非视觉还原实现）。
- 无其他信号命中件。

## 风险登记

| # | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R1 | T0 主臂证伪单向可达 | B/T5-T7 失去前提 | git revert | B/C 挂起（触发器见对齐快照，v2 补 B 重开触发器）；T1-T4 照做；**T8 降级为 F-only 回环+降级叙事验证**（v2 补）；停点上报 |
| R2 | prefer 默认开致存量用户失败路径 +≈8s 延迟（Ruling-5 诚实数字） | 全部非 strict 用户 | 可回（默认翻 false） | T4 回退零耗时测试 + 降级叙事；8s 成本待 A 晋升制消解；User Challenge 可翻 |
| R3 | FPX 12s 窗仍不够 | B 建链失败率 | 可调 | T8 真机记录 fpx_elapsed/timeout 计数（v2 补）；不够再改 host FPX 并行化（触发器=真机再现 fpx timeout） |
| R4 | 观察源伪造/劫持面 | 安全 | — | GC2 三重校验 + T7 pin；RF3 |
| R5 | 新增 punch 测试撞 workspace 并行 flake（TODO:31） | CI/测试可信度 | — | GC5 串行敏感面标注；三次目击即修（计数载体=台账 flake 计数行，v2 补） |
| R6 | strict∧prefer 语义交互误解 | UX | 可回 | T3 优先级单测 + 三选单选防歧义 |
| R7 | 真机臂不可达 | 验证完备性 | — | T8 验收口径 (b)（v2 与 T8 对齐，消 ④-4 冲突）：BLOCKED.md + 回环绿 +「真机未验」标注 |

## 技能消费裁定节

（彩排两表已回收，裁定见台账汇总裁定行；预绑定 = coding-forge 引擎通道注入 flash-model-code-discipline（编辑纪律模板，验证命令槽=T1-T8 各验证期望）、android-dev（T3/T8 Android 臂，Tauri 壳构建入口不通则回退 tauri CLI+adb——彩排缺口 1 处置）、rust-patterns/rust-testing（visible:false 注入式，实现席按需 Read）、dev-pc-ssh/macmini-cli（T0 备用臂 A）。弃用：tdd/code-review/implement/diagnosing-bugs/prototype/kotlin-patterns/gradle-build（双编排或不适用——彩排弃用表逐条采纳）。T0 走调研形态不套 TDD 骨架（Ruling）。dispatch 边界偏离须记 ledger Ruling。）
