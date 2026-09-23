# U-M1-07 Plan — 三合一重访：决策门② + 探针 B/C 标定 + 中继限速裁决

- 日期：2026-09-23；级别：ML（工序 1-2 + 阶段3 Step1 自审+声部A 单轮 + 工序4 彩排）
- 引擎：exec-forge；分支：`2026-09-23-u-m1-07-probe-calibration`（自 main @ 3a3036d 切出）
- 派生：.campaign/program/U-M1-07-brief.md（SRS 锚 D10 :2392 / D20 :2402）

## 对齐快照

### 目标重推

以真实双端（境内两不同网络）实测数据了结三个挂起裁定：**D10 决策门②**（国内多网络环境 iroh 打洞成功率——iroh 1.2.0 选型的最终确认）、**D20**（中继验收探针时长 5s vs 30s+衰减曲线，R22 前提检验）、**中继限速裁决**（当前 rx 8MiB/s 限额对单用户兜底体验是否匹配，FR-10.2 5s 验收闸门的现实性）；附带 **KI-018 定量**（本机企业宽带路径 TLS 干扰对中继长连接的实际影响）。

### 道层条款

- 价值排序：数据真实性 > 可复现 > 效率。裁决是数据驱动的（D15 同款纪律），探针造不出目标结论就如实报。
- 不可妥协项：C22 禁 n0 公共中继面（pairprobe 一律 `presets::Minimal`）；fb-* 业务容器零触碰；测试产物（NodeId/密钥对/原始数据）不入 git（.campaign/ 不入 git 已覆盖）。
- 失败的形状：打洞全败（直连率 0）→ D10 数据照样有效（如实报，触发 R15 备选评估讨论，不在本单元切换引擎）；中继被 ISP 干扰（中继曲线也衰减）→ 同样如实报（影响 D20 与限速裁决方向）。

### 开放决策点 + 方案选定记录

- Q1 **是否暴露控制面 API？裁定：不暴露。** 探针标定走 iroh 原生 rendezvous（双端连中继即完成会合，NodeId 手工交换），控制面 API（会话/配对）不在标定路径上。KI-008 触发随之再顺延至 M2 联调轮（登记表刷新）；API 公网暴露决策整建制后移 M2。收益：本单元零服务端代码改动、零公网面扩大。
- Q2 **打洞成功率样本量？裁定：每网络对 ≥10 次建连尝试**（A企业↔B家用 为主测对；A↔蜂窝+笔记本 为第二对，用户可提供则测）。iroh 每次连接内部完成候选交换+打洞尝试，conn_type 观测终态即结果。10 次对「能否打洞 + 大致成功率」够裁定方向；精确置信区间不做（M5 埋点数据接管长期统计）。
- Q3 **吞吐窗口？裁定：5/15/30/60s 四窗全测**（R22 明文要求的中继衰减曲线），直连路径若打洞成功同窗复测（R14 QoS 观察窗口）。每窗独立连接测量，避免热身污染前窗。
- Q4 **限速裁决口径？裁定：以「单用户兜底体验」为准绳**——中继实测吞吐 ≥ 5 Mbps（FR-10.4 保底速率门槛默认值）且 60s 内无明显衰减 → 现行 8MiB/s（≈67 Mbps）上限合理维持；低于 5 Mbps 或严重衰减 → 裁决降上限无意义（瓶颈在路径不在限额）转而调 FR-10.2 探针时长（联动 D20）。上限调整本身（toml 8MiB/s → 其他值）只有当实测稳定贴着 67 Mbps 顶格时才提议。
- Q5 **NodeId 交换方式？裁定：手工复制粘贴**（A 端 listen 打印 NodeId → 用户粘贴给 B 端 connect）。不引入任何 Discovery 机制（C22 相邻纪律：最小面）。
- Q6 **第二网络对（蜂窝）？裁定：可选项**。用户已确认主测对（企业↔家用）；蜂窝+笔记本若当天可凑则加测 5 次建连（补 D10 样本多样性），凑不齐不阻塞收口。
- Q7 **冒烟路径？裁定：A(Windows) ↔ ECS(linux pairprobe)** 先行——复用 U-M1-06 的 ECS 构建管线，验证工具契约后再上真实双端，避免双端同时排障。

### 挂起项（带触发器）

- API 公网暴露 + KI-008 限流补齐 → M2 联调轮（本单元收口时刷新 KI-008 触发字段）。
- R14 UDP QoS 长曲线（>60s 多点观察）→ M2 客户端实现后随真实传输埋点。
- D15 IPv6 去留 → M5（本单元双端若无 IPv6 地址则直连测自然只含 IPv4/打洞路径，如实记录）。

### 前提清单（已实测）

1. ECS 服务端+中继运行中（U-M1-06 门证据：healthz 200 / relay v1.2.0 Up / 7842+443 公网可达）。
2. relayprobe 工具链已验证（T2：ECS docker rust:1-bookworm + mingw 交叉编译 Windows gnu exe 一次成功；linux 宿主构建 1m05s；rsproxy 配置法在案）。
3. 用户端 A = Win10 企业宽带（本工作站，KI-018 已知有 TLS 干扰：rustls 中继长连接可建但可能中流切断——pairprobe 必须把该失败形态如实记入 JSON 而非笼统 timeout）。
4. 用户端 B = Win11 家用宽带（待到货检查：未见过的网络环境，工具契约同 A）。
5. 本机默认 DNS 对 sslip.io 域超时（learning 在案）→ pairprobe 内置 DNS 兜底：启动时解析失败自动用 223.5.5.5 重查（std UDP 手写轻量 A 查询，无第三方依赖，不走 hickory 系统态）——**这是工具需求不是用户操作**。
6. 证书链受信：LE 链双端 Windows schannel/rustls webpki 根均应受信（X2/YE 双根在案），无需 custom roots。
7. main @ 3a3036d 已含全部 M1 服务端 + tools/relayprobe（pairprobe 的 Cargo 基建可直接参照）。

## Global Constraints

1. C22：pairprobe 一律 `Endpoint::builder(presets::Minimal)` + `RelayMode::Custom(RelayMap)` 只含自建中继 URL；禁 n0 面任何接触。
2. 禁改 server/ 下任何文件（本单元零服务端改动——Q1 裁定的直接推论）；CI 断言不动。
3. 测试期间 ECS 中继**不重启不停机**（U-M1-06 的 502→200 循环是 U-M1-06 的证据，不重演）；限速裁决如需改 toml，走 runbook 流程独立小步（改→up -d→复测），与本单元测试数据采集分轮进行。
4. 双端工具产物（exe/zip）落 `.caliber/exec/2026-09-23-u-m1-07-probe-calibration-plan/`（不入 git）；NodeId 是公钥可入证据；设备密钥对本就不生成（pairprobe 即用即弃内嵌随机）。
5. 证据纪律沿 U-M1-06：RAW 落 .caliber（双端输出各自成档回传），gen-u07-evidence.py 三输入+脱敏+校准，LEAKS:0。
6. 用户操作最小化：B 端全程只做「解压 + 运行一条命令 + 回传一个输出文件」。

## Review Focus（≤5）

1. **conn_type 路径归因的 API 真实性**：pairprobe 判「direct/relay」依赖 iroh 1.2.0 连接类型观测 API——plan 写的调用形态必须是 T2 research 已验证的（research-iroh-relay.md API 表），不得引入未核实的 API 名。审查时对照 research 文件逐字核。
2. **KI-018 干扰形态的计数口径**：企业宽带端「连上后被中流切断」与「从未连上」是两种失败，JSON 必须可区分（connected_at 存在但 elapsed 短 + error 类型），否则 D20 曲线会被污染。
3. **窗口测量的独立性**：四窗若共用一条连接，前一窗的拥塞/限速状态污染后窗——必须每窗独立建连（Q3 裁定），审查工具步骤是否真按此实现。
4. **交叉编译产物在 Win11 的最小依赖**：crt-static 已知可行（T2 实证），Win11 端不得要求装任何运行时。
5. **裁决不带预设结论**：D10/D20/限速三个裁定的任务块必须写「数据 → 判据 → 结论」三段式，判据在测前钉死（本 plan Q2-Q4），禁止测后拟合。

## 契约矩阵

| 契约 | 定义（逐字） |
|---|---|
| pairprobe CLI（收端） | `pairprobe -listen <secs> -relay <url>` |
| pairprobe CLI（发端） | `pairprobe -connect <node_id> -relay <url> -send-mb <mb> -windows 5,15,30,60 [-relay-only]` |
| 角色互斥 | `-listen` 与 `-connect` 恰好给一个，否则 exit 2 + 用法行 |
| 输出（末行单行 JSON，stdout） | 收端 `{"role":"listen","node_id":"…","peer":"…","path":"direct\\|relay\\|mixed\\|none","connected_at":"RFC3339","elapsed_ms":N,"recv_mb":N,"windows":[{"sec":N,"mbps":N}],"error":null\\|"…"}` |
| 输出（发端） | 同字段，`role":"connect"`，`sent_mb` 代 `recv_mb`，多 `"punch_ok":bool`（conn_type 观测曾达 direct = true） |
| 失败形态 | error ∈ `relay_connect_timeout` / `peer_connect_timeout` / `mid_stream_abort:<bytes_in>`；旁注布尔字段 `"dns_fallback":true`（用了 DNS 兜底时出现，非 error） |
| 退出码 | 成功 0；连接类失败 1；用法错 2 |
| -relay-only 实现机制 | 禁直连强制中继的 iroh 1.2.0 API 名**本 plan 不预设**（Review Focus 1 同纪律）：Task 1 执行期 cargo doc 实查后定（如 ConnectOptions/transport config 级），实名与出处记 report Ruling；目标行为 = 打洞被抑制、conn_type 稳定为 relay |
| 证据产物 | `.campaign/evidence/m1/u07-probe-calibration.md`（gen-u07-evidence.py 生成，三输入 = 双端 RAW + ECS 冒烟 RAW） |

## 任务块

### Task 1 — pairprobe 标定工具（Rust，新增 tools/pairprobe/）

画像: 性质=新增; 难度=集成; 领域词=[iroh, quic, rust, cross-compile, windows]

步骤（逐字执行）：
1. **分支核对**：`git branch --show-current` = `2026-09-23-u-m1-07-probe-calibration`，否则 BLOCKED 上报编排者。
2. `tools/pairprobe/` 新建 Cargo.toml（依赖 = iroh =1.2.0、tokio、clap、serde_json[preserve_order]、anyhow——照抄 relayprobe 的版本锁定，webpki-types 不需要）+ src/main.rs 实现契约矩阵 CLI/JSON。核心实现锚点：relayprobe src/main.rs 的 builder/Minimal/RelayMap/custom_roots 骨架照搬；收端 `endpoint.accept()` 循环收 `uni` 流计数；发端对 `connection.open_uni()` 泵 N MB；conn_type 归因用 `Endpoint::conn_type(node_id)` watcher（iroh 1.2.0 API，research-iroh-relay.md §API 表已核，若实际名不符以 cargo doc 实查为准并在 report 记 Ruling）；DNS 兜底：relay host 解析失败 → 手动向 223.5.5.5:53 发 UDP 查询 A 记录（std 网络，≤30 行）→ 以 IP 重写 RelayUrl。
3. 每窗独立连接：`-windows 5,15,30,60` 拆分后逐窗新建 connection（同一 Endpoint），逐窗输出 `{sec,mbps}`。
4. 交叉编译 ×2：ECS docker 复用 T2 配方（rust:1-bookworm + mingw-w64 + rsproxy → target/x86_64-pc-windows-gnu/release/pairprobe.exe）+ linux 宿主构建（/opt/pairprobe-build/，冒烟用）；产物回传 `.caliber/exec/…/pairprobe.exe`；`cargo check` 在 ECS docker 内对 windows-gnu 与 linux 双 target 过编译（本机无 cargo，禁依赖本机工具链）。
5. 冒烟（Q7，两阶段时序——connect 必须先拿到 listen 端打印的 node_id 才能启动）：①先 ECS 起 `pairprobe -listen 60 -relay <url>`（后台，读 stdout 首行 node_id）→ ②再本地起 `-connect <该node_id> …` → path=relay、JSON 契约全字段在、双端 exit 0。反向（本地 listen + ECS connect）复测一次。
6. report 落盘 task-1-report.md（含 Ruling：conn_type API 实名、DNS 兜底实跑证据）。

Interfaces: Consumes = tools/relayprobe/src/main.rs（骨架）、research-iroh-relay.md（API）；Produces = pairprobe.exe（25MB 级，.caliber 不入 git）、tools/pairprobe/*（入 git）、task-1-report.md。

验证期望：
- `cargo check` exit 0（ECS docker 内 x86_64-pc-windows-gnu target）。
- 冒烟 JSON 含全部契约字段、path=relay、`-windows 5,15,30,60` 输出恰 4 窗。
- exit 2 路径：同时给 -listen -connect → 用法行 + exit 2。

### Task 2 — 实测战役（inline 主线程，操作+判断）

画像: 性质=操作; 难度=判断; 领域词=[测量, 编排, 双端协作]

1. 组装 B 端包裹：pairprobe.exe + 一页说明（解压→开 PowerShell→运行编排者给出的那条命令→把屏幕输出整段回传）。说明入 .caliber（不入 git）。
2. 冒烟通过后与用户对时，按顺序执行：**①D20 中继曲线**（A↔B 走中继强制：发端加 `-relay-only` 变体 flag，契约矩阵同上）四窗 ×3 遍取中位；**②D10 打洞**（不加 -relay-only，iroh 原生阶梯）≥10 次记 path 终态；**③直连吞吐**（若打洞成功）四窗 ×1；**④KI-018 定量**：A 端所有中继建连的 connected_at/error 分布已随 ①② 数据在案，无需单独测。第二对（蜂窝）可选项 Q6 同法 5 次。
3. 双端 RAW 回传归档（.caliber/exec/…/u07-raw-a.txt / u07-raw-b.txt）。
4. gen-u07-evidence.py + 证据文档 + result.md。

验证期望：主测对打洞 ≥10 样本、中继曲线 3 遍 ×4 窗齐、双端 RAW 各自完整（无截断）、证据文档 LEAKS:0。

### Task 3 — 裁决与收口（inline 主线程，判断类）

画像: 性质=调研; 难度=判断; 领域词=[裁决, SRS, 数据分析]

1. D10：主测对（+可选项第二对）打洞成功率 → 判据（测前钉死）：直连成功率 ≥30% = iroh 维持（决策门②过了，出口 = REVISION 记录）；<30% 但中继曲线健康 = iroh 维持 + 中继兜底权重上调建议（同出口）；两者皆败 = 触发 R15 备选评估（独立决策上报，不自动切引擎）。
2. D20：中继四窗中位衰减：60s 中位 ≥ 5s 中位 ×0.8（衰减 <20%）→ 维持 5s 验收探针；衰减 ≥20% → 改 30s+斜率（REVISION 提案 FR-10.2 参数）。
3. 中继限速：实测吞吐贴 67 Mbps 顶格（≥90%）→ 提议上调 toml 限额（独立小步走 runbook）；5–67 Mbps 区间 → 维持（瓶颈在路径）；<5 Mbps → 联动 D20 结论调 FR-10.4/10.2（REVISION 提案）。
4. KI-018 定量结论行 + KI-008 触发刷新（→M2）+ KI-017 若域名形态确证相关则补强注记。
5. REVISION v1.4 提案追加（D10/D20/限速裁决行）→ result.md → collect/gate → 终审。

## 执行编排预分配表

| 任务 | 性质 | 难度 | 形态 | 执行者 | 审查者 | 注入档 | 领域组件 |
|---|---|---|---|---|---|---|---|
| T1 pairprobe | 新增 | 集成 | dispatch | coder | code-reviewer | 指令化 | systematic-debugging |
| T2 实测战役 | 操作 | 判断 | inline | 主线程 | 独立审查（后置） | N/A | verification-before-completion |
| T3 裁决收口 | 调研 | 判断 | inline | 主线程 | 独立审查（后置） | N/A | — |

## 风险登记

| 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|
| Win11 端 Defender 拦未签名 exe | T2 阻塞 | 可逆 | 说明页附「更多信息→仍要运行」指引 + 提供命令行哈希自检；仍不行改走 cargo 现场编译（B 端有 rust 环境则用，无则蜂窝对顶替） |
| B 端网络对 sslip.io 也有 DNS/干扰问题（KI-018 家宽版） | 中继曲线取不到 | 可逆 | DNS 兜底内置；若仍败 → 该失败本身即 D20/KI-018 数据（如实记 error 形态），裁决按「中继在该网络不可用」口径出 |
| conn_type API 名不符（iroh 1.2.0 私有/改名） | T1 返工一轮 | 可逆 | Task 1 步 2 预置授权：cargo doc 实查为准 + report Ruling；备选归因 = 发端观测 `Connection::remote_address()`（直连=对端 IP，中继=中继地址） |
| 打洞全败（直连率 0） | D10 结论悲观 | 不可逆（事实） | 不是失败是数据：R15 备选评估上报；中继曲线独立成立，D20/限速裁决照常出 |
| 用户窗口被压缩（<1h） | 样本不足 | 可逆 | 优先级序：中继曲线 > 打洞 10 次 > 直连吞吐 > 蜂窝对；前两者保住即可收口 |

## 技能消费裁定（占位，工序 4 彩排后回写）

（待彩排 Phase 2 映射）
