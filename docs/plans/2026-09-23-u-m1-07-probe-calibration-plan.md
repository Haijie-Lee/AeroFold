# U-M1-07 Plan — 三合一重访：决策门② + 探针 B/C 标定 + 中继限速裁决

- 日期：2026-09-23；级别：ML（工序 1-2 + 阶段3 Step1 自审+声部A 单轮 + 工序4 彩排）
- 引擎：exec-forge；分支：`2026-09-23-u-m1-07-probe-calibration`（自 main @ 3a3036d 切出）
- 派生：.campaign/program/U-M1-07-brief.md（SRS 锚 D10 :2412 / D20 :2422；R22 :2390 邻域）
- 修订：v3.1（2026-09-23 彩排 9 混淆点落修 + 技能消费回写；v3 = 2026-09-23；v2 = 声部 A 轮1 14 findings 全落修；v3 = 用户要求的全案复审 13 findings 全落修——0P1/5P2/8P3，判据对改 30/60 为编排者 Taste 裁定；审计 .caliber/review-logs/2026-09-23-u-m1-07-probe-calibration-plan.md）

## 对齐快照

### 目标重推

以真实双端（境内两不同网络）实测数据了结三个挂起裁定：**D10 决策门②**（国内多网络环境 iroh 打洞成功率——iroh 1.2.0 选型的最终确认）、**D20**（中继验收探针时长 5s vs 30s+衰减曲线，R22 前提检验）、**中继限速裁决**（当前 rx 8MiB/s 限额对单用户兜底体验是否匹配，FR-10.2 5s 验收闸门的现实性）；附带 **KI-018 定量**（用户侧宽带路径 TLS 干扰对中继长连接的实际影响）。

### 道层条款

- 价值排序：数据真实性 > 可复现 > 效率。裁决是数据驱动的（D15 同款纪律），探针造不出目标结论就如实报。
- 不可妥协项：C22 禁 n0 公共中继面（pairprobe 一律 `presets::Minimal`）；fb-* 业务容器零触碰；测试产物（NodeId/密钥对/原始数据）不入 git（.campaign/ 不入 git 已覆盖）。
- 失败的形状：打洞全败（直连率 0）→ D10 数据照样有效（如实报，触发 R15 备选评估讨论，不在本单元切换引擎）；中继被 ISP 干扰（中继曲线也衰减）→ 同样如实报（影响 D20 与限速裁决方向）。

### 开放决策点 + 方案选定记录

- Q1 **是否暴露控制面 API？裁定：不暴露。** 探针标定走 iroh 原生 rendezvous（双端连中继即完成会合，NodeId 手工交换），控制面 API（会话/配对）不在标定路径上。KI-008 触发随之再顺延至 M2 联调轮（登记表刷新）；API 公网暴露决策整建制后移 M2。收益：本单元零服务端代码改动、零公网面扩大。
- Q2 **打洞成功率样本量？裁定：每网络对 ≥10 次建连尝试**（A企业↔B家用 为主测对；A↔蜂窝+笔记本 为第二对，用户可提供则测）。iroh 每次连接内部完成候选交换+打洞尝试，连接类型观测终态即结果。10 次对「能否打洞 + 大致成功率」够裁定方向；精确置信区间不做（M5 埋点数据接管长期统计）。
- Q3 **吞吐窗口与独立性？裁定：5/15/30/60s 四窗全测**（R22 明文要求），**每窗独立建连**（同一 Endpoint，逐窗新 connection，避免热身/限速状态跨窗污染）。**D20 衰减判据只用稳态窗对 30s/60s**（15/30/60 三窗照测照记，判据对取 30/60——15s 窗 burst 残余抬升见 T3；5s 窗照测照记——保 R22 曲线完整性——但被中继自身 burst 伪影污染（顶格演算：60s/5s 比值 ≈0.74，即 5s 窗被自家 burst 抬升 ~35%），不入判据）。
- Q4 **限速裁决口径？裁定：以「单用户兜底体验」为准绳**——中继实测稳态吞吐 ≥ 5 Mbps（FR-10.4 保底速率门槛默认值）且稳态窗衰减不明显（= D20 同款 20% 判据）→ 现行 8MiB/s（≈67 Mbps）上限合理维持；低于 5 Mbps 或严重衰减 → 裁决降上限无意义（瓶颈在路径不在限额）转而调 FR-10.2 探针时长（联动 D20）。上限调整本身（toml 8MiB/s → 其他值）只有当实测稳定贴着 67 Mbps 顶格时才提议。
- Q5 **NodeId 交换方式？裁定：手工复制粘贴**（listen 侧首行打印 NodeId → 编排者取得 → 发给 connect 侧；**默认角色 = B listen / A connect**，风险表角色互换时对调）。不引入任何 Discovery 机制（C22 相邻纪律：最小面）。
- Q6 **第二网络对（蜂窝）？裁定：可选项**。用户已确认主测对（企业↔家用）；蜂窝+笔记本若当天可凑则加测 5 次建连（补 D10 样本多样性），凑不齐不阻塞收口。
- Q7 **冒烟路径？裁定：A(Windows) ↔ ECS(linux pairprobe) 对证式冒烟**——同参两遍（不带 `--relay-only` 期望 path=direct——ECS 有公网 IP 且 QAD 已实证反射公网地址；带 `--relay-only` 期望 path=relay——一次冒烟同时证伪该 flag 非 no-op）+ 反向一遍（期望放宽为 path ∈ {direct,relay}）。工具契约验证完才上真实双端。

### 挂起项（带触发器）

- API 公网暴露 + KI-008 限流补齐 → M2 联调轮（本单元收口时刷新 KI-008 触发字段）。
- R14 UDP QoS 长曲线（>60s 多点观察）→ M2 客户端实现后随真实传输埋点。
- D15 IPv6 去留 → M5（本单元双端若无 IPv6 地址则直连测自然只含 IPv4/打洞路径，如实记录）。

### 前提清单（已实测）

1. ECS 服务端+中继运行中（U-M1-06 门证据：healthz 200 / relay v1.2.0 Up / 7842+443 公网可达）。
2. relayprobe 工具链已验证（T2：ECS docker rust:1-bookworm + mingw 交叉编译 Windows gnu exe 一次成功；linux 宿主构建 1m05s；rsproxy 配置法在案；构建目录复用 u06 遗留 /opt/relayprobe-build/（含 warm cache），/opt/pairprobe-build/ 若不存在即现场 mkdir，不预设已建）。
3. 用户端 A = Win10 + 企业宽带（用户 2026-09-23 口径；本工作站。**KI-018 的干扰发现发生于本机，但发现当时未确认网络性质**——learning/KI-018 原「家宽」标注已按用户口径修正并注记不确定，最终以 T2 步 0 核实为准）。已知现象：rustls 中继长连接 2/2「放行握手、中流切断、死于 established 前」（U-M1-06 T4；该失败形态为**建连期、角色无关**——收端同样需要活的中继连接）。处置：T1 冒烟前先跑 30 秒 relayprobe 预检判现状（见 T1 步 5），复现则按风险表「A 端中继路径失败」分支行。
4. 用户端 B = Win11 + 家用宽带（用户口径；待到端核实）。
5. 本机默认 DNS 对 sslip.io 域超时（learning 在案）。**DNS 兜底两极**（v2 修正：禁止「以 IP 重写 RelayUrl」——LE 证书 SAN 只有域名，host 改 IP = rustls 名称不匹配 + Caddy 无 SNI，连接必死；正确形态 = 保留域名做 SNI、地址层钉 IP）：
   - 首选：pairprobe 对等连接 API 面若暴露地址 hint/解析钩子（T1 首步 cargo doc 实查，不预设存在），用钩子注入 223.5.5.5 查得的 IP；
   - 兜底：hosts 钉 IP「加→测→还原」（U-M1-06 偏差 #4 同款纪律）——A 端由编排者管理员执行，B 端说明页含可选管理员 PowerShell 一行命令。
6. 证书链受信：LE 链 X2/YE 双根在 Windows 受信（u06 实证），无需 custom roots。
7. main @ 3a3036d 已含全部 M1 服务端 + tools/relayprobe（pairprobe 的 Cargo 基建参照）。

## Global Constraints

1. C22：pairprobe 一律 `Endpoint::builder(presets::Minimal)` + `RelayMode::Custom(RelayMap)` 只含自建中继 URL；禁 n0 面任何接触。
2. 禁改 server/ 下任何文件（本单元零服务端改动——Q1 裁定的直接推论）；CI 断言不动。
3. 测试期间 ECS 中继**不重启不停机**；限速裁决如需改 toml，走 runbook 流程独立小步（改→up -d→复测），与本单元测试数据采集分轮进行。
4. 双端工具产物（exe/zip）落 `.caliber/exec/2026-09-23-u-m1-07-probe-calibration-plan/`（不入 git）；NodeId 是公钥可入证据；设备密钥对本就不生成（pairprobe 即用即弃内嵌随机）。
5. 证据纪律沿 U-M1-06：RAW 落 .caliber（双端输出各自成档回传 + 冒烟 RAW），gen-u07-evidence.py 程序化脱敏，LEAKS:0。
6. 用户操作最小化：B 端全程只做「解压 + 运行编排者给的一条命令 + 回传屏幕输出」。

## Review Focus（≤5）

1. **对等连接 API 面未核实**：conn_type/connect+ALPN/accept_uni 均不在 U-M1-06 research 覆盖内——T1 首步必须 ECS docker cargo doc 实查并记 Ruling，禁信任何「已核」标注。
2. **KI-018 定量的口径**：数据面 = **发端逐 connect JSON**（谁当发端都成立）；「连上后被中流切断」（connected_at 存在 + mid_stream_abort:<bytes>）与「从未连上」（peer_connect_timeout）必须可区分，否则 D20 曲线被污染。
3. **窗口测量语义**：每窗独立建连 + 每窗持续发送 sec 秒 + 单位钉死（见矩阵）——冒烟必须验证 -relay-only 非 no-op（Q7 对证），否则 D20 数据静默混入直连。
4. **交叉编译产物零运行时依赖**：crt-static（T2 实证）；Win11 端不得要求装任何东西。
5. **裁决不带预设结论**：判据测前钉死（Q2-Q4 + T3），D10 分子口径、D20 稳态三元组、单位换算式全部本 plan 内定死，禁止测后拟合。

## 契约矩阵

| 契约 | 定义（逐字） |
|---|---|
| `<url>` 占位 | `https://203-0-113-10.sslip.io`（全文命令模板共用此值） |
| pairprobe CLI（收端） | `pairprobe --listen <secs> --relay <url>` |
| pairprobe CLI（发端） | `pairprobe --connect <node_id> --relay <url> --send-mb <mib> --windows 5,15,30,60 [--relay-only]` |
| 角色互斥 | `--listen` 与 `--connect` 恰好给一个，否则 exit 2 + 用法行 |
| 单位（钉死） | `*_mib` = MiB（2^20 字节）；`mbps` = 10^6 bit/s；换算锚：8 MiB/s = 67.1 Mbps |
| 窗口语义 | 每窗独立建连；每窗持续发送该窗秒数（不按字节提前收束）；`--send-mb` = 全案总上限 MiB，触顶即停该窗实发并在 JSON 记 `capped:true`；**触顶后停止发送但连接保持打开至窗末名义秒；剩余 capped 窗照建连照挂满（连接保持至该窗名义秒末），行于窗末输出（sent_mib:0, mbps:0, capped:true）——恒保证窗行数 = --windows 窗数**；`mbps = 窗内实发字节 ×8 ÷ sec`（分母 = 名义窗长） |
| 收端首行 | `--listen` bind 成功后 stdout 首行打印裸 node_id 字符串（非 JSON；JSON 契约仍是末行） |
| 收端输出（JSONL） | 每连接关闭即输出一行完整 JSON：`{"role":"listen","node_id":"…","peer":"…","path":"direct\|relay\|mixed\|none","connected_at":"RFC3339"|null,"elapsed_ms":N,"recv_mib":N,"error":null\|"…"}`（**peer = 对端 NodeId 字符串；未建连行 connected_at:null**）；listen 到期后末行汇总 `{"role":"summary","connections":N,"ok":N,"err":N}` |
| 发端输出（JSONL） | 每窗一行：同收端字段 + `"window_sec":N,"sent_mib":N,"mbps":N,"capped":bool,"punch_ok":bool,"dns_fallback":bool`；末行汇总 `{"role":"summary","windows":[{"window_sec":N,"mbps":N,"path":"…"}],"path_final":"…"}`。收端行无 windows 字段（无输入来源），但补 `"dns_fallback":bool`——**定义：true ⟺ 工具内部走了 223.5.5.5 查询+钩子注入路径；hosts 钉 IP 时系统解析直接成功，该字段为 false，hosts 兜底留痕由 RAW/说明页承担** |
| 失败形态 | error ∈ `relay_connect_timeout` / `peer_connect_timeout` / `mid_stream_abort:<bytes_in>`；`dns_fallback:true` 为旁注布尔（非 error）；DNS 解析失败（钩子不存在时）输出单行 `{"role":"error","dns_fallback":true,"error":"relay_dns_failed"}` + exit 1 |
| ALPN | 双端常量 `b"aerofold-pairprobe/0"`（connect/accept 两侧一致） |
| `-relay-only` 实现机制 | 禁直连强制中继的 iroh 1.2.0 API 名**本 plan 不预设**：Task 1 首步 cargo doc 实查后定（如 ConnectOptions/transport config 级），实名与出处记 report Ruling；目标行为 = 打洞被抑制、连接类型稳定为 relay；冒烟对证检验 |
| 退出码 | 成功 0；连接类失败 1；用法错 2 |
| 证据产物 | `.campaign/evidence/m1/u07-probe-calibration.md`（gen-u07-evidence.py 生成，输入 = 双端 RAW + 冒烟 RAW） |

## 任务块

### Task 1 — pairprobe 标定工具（Rust，新增 tools/pairprobe/）

画像: 性质=新增; 难度=集成; 领域词=[iroh, quic, rust, cross-compile, windows]

步骤（逐字执行）：
1. **分支核对**：`git branch --show-current` = `2026-09-23-u-m1-07-probe-calibration`，否则 BLOCKED 上报编排者。
2. **API 实查（首步，先于写码）**：ECS docker 内实查 iroh 1.2.0 对等连接 API 五项——`connect` 签名与 ALPN 参数、accept 侧 uni 流接收、连接类型观测（conn_type 类 watcher）、禁直连强制中继的可用机制、地址 hint/解析钩子有无——逐个记实名+出处 → report Ruling。**任一项实查结论为「不存在」→ 记缺失证据（扫描面：cargo doc + 源码 grep 范围）+ BLOCKED 上报编排者裁定；不存在 ≠ 可静默换语义。对等连接 API 面不在 U-M1-06 research 覆盖内，禁止凭记忆写码。**
3. `tools/pairprobe/` 新建 Cargo.toml（依赖 = iroh =1.2.0、tokio、clap、serde_json[preserve_order]、anyhow——照抄 relayprobe 的版本锁定）+ src/main.rs 实现契约矩阵 CLI/JSON。骨架照搬 relayprobe 的 builder/Minimal/RelayMap/emit 段（**不含 custom_roots**）；DNS 兜底：relay host 解析失败 → 223.5.5.5 查 A 记录（std UDP 手写轻量查询）→ **保留域名 SNI、地址层钉 IP**（首选钩子注入；钩子不存在则工具输出 `dns_fallback:true` + 退出码 1 + stderr 指引 hosts 钉 IP，由编排者/说明页执行兜底）。
4. 交叉编译 ×2：ECS docker 复用 T2 配方（rust:1-bookworm + mingw-w64 + rsproxy → target/x86_64-pc-windows-gnu/release/pairprobe.exe）+ linux 版同在 docker rust:1-bookworm 内构建（ECS 宿主无 cargo——实测；u06 已证宿主 Ubuntu 22.04 可直接执行 docker 内产物 target/release/pairprobe），构建目录 /opt/pairprobe-build/（冒烟用）；`cargo check` 在 ECS docker 内对 windows-gnu 与 linux 双 target 过编译（本机无 cargo，禁依赖本机工具链）。产物回传 `.caliber/exec/…/pairprobe.exe`。
5. **A 端中继预检（先于冒烟，30 秒）**：本地跑 u06 遗留 relayprobe.exe（`--relay-url https://203-0-113-10.sslip.io --timeout-secs 30`）→ 结果与形态（成功 / established 前死）记入 u07-smoke-raw.txt 头部 + report Ruling；「established 前死」复现 → 按风险表「A 端中继路径失败」分支②上报停止点，不强行冒烟；成功或「能连上」→ 继续。**归因方法：ok:false 输出串本身无法区分形态 → 同步查 ECS relay 容器日志（ssh ecs-prod docker logs server-iroh-relay-1）：见 `did not reach established` = 分支②形态；日志无对应记录 = DNS/出口层问题，按前提 5 兜底后重跑再判**。
6. **对证冒烟（两阶段时序——connect 必须先拿到 listen 端首行 node_id）**：
   - ①先 ECS 起 `pairprobe --listen 600 --relay <url>`（后台，读 stdout 首行 node_id；600 需承载②③两跑，公式 ≥Σ窗 + 建连开销 ×2）→ ②本地 `pairprobe --connect <node_id> --relay <url> --send-mb 200 --windows 5,15,30,60` → 期望 **path=direct**（ECS 公网 IP + QAD 反射）；**若② 恒 relay：先归因 A 端 UDP 出口封锁（对 ECS 7842/UDP 做外发探测）——属网络事实则上报编排者裁定降级判据（direct 期望改 relay + 注记），禁自行改工具**；
   - ③同参加 `--relay-only` 重跑 → 期望 **path=relay**（证伪 no-op）；
   - ④反向（本地 `--listen 300` + ECS connect 同参）→ 期望放宽为 path ∈ {direct,relay}；
   - 通过判据：四跑 JSON 契约字段全在、判据 path 各自命中、exit 0、发端恰 4 窗行（--windows 拆分）、listen 600 全程未被超时打断（时长公式 ≥ Σ窗 + 建连开销 ×2）。
   - 全程输出落 `.caliber/exec/…/u07-smoke-raw.txt`。
7. report 落盘 task-1-report.md（Ruling：五项 API 实名、-relay-only 机制、DNS 兜底路线、预检形态）。

Interfaces: Consumes = tools/relayprobe/（Cargo 锁定与骨架）、research-iroh-relay.md（relay 配置面）、.caliber/exec/2026-09-23-u-m1-06-relay-stun-deploy-plan/task-2-report.md（交叉编译配方含 R4 apt 陷阱）、同目录 task-2-brief.md（配方四件事逐字命令）、docs/runbooks/ecs-environment.md（**ssh 别名 = ecs-prod**）、ECS 侧 /opt/relayprobe-build/.four-things.sh（配方脚本真身，cat 后改造即用）；Produces = tools/pairprobe/*（入 git）、pairprobe.exe + linux 版（.caliber）、u07-smoke-raw.txt、task-1-report.md。

验证期望：
- `cargo check` 双 target exit 0（ECS docker 内）。
- 冒烟四跑：②path=direct ③path=relay ④字段齐 exit 0；发端恰 4 窗行；exit 2 路径（同时给 --listen --connect）命中。
- u07-smoke-raw.txt 完整在档。

### Task 2 — 实测战役（inline 主线程，操作+判断）

画像: 性质=操作; 难度=判断; 领域词=[测量, 编排, 双端协作]

0. **网络性质核实（步 0，先于一切）**：与用户逐端确认（A 企业宽带？B 家用宽带+能否管理员 PowerShell？），冲突时以用户口径为准并更正前提 3/learning/KI-018 标注 + 注记。
1. 组装 B 端包裹：pairprobe.exe + 一页说明（解压→开 PowerShell→运行编排者给出的那条命令→把屏幕输出整段回传；附可选管理员 hosts 钉 IP 一行 + 「更多信息→仍要运行」Defender 指引 + 发端命令变体）。说明入 .caliber（不入 git）。**listen 时长公式：≥ Σ窗时长 + 建连开销 ×2**（战役取 900）。
2. **战役分三段（①②③），每段 B 端重跑同一条 listen 命令（`--listen 900`），编排者重取首行 NodeId 更新 A 端命令**（listen 重跑 = 新 NodeId，旧 A 命令作废——node_id 必须重交换）。中断恢复口径：B 重跑当前段的 listen + 编排者更新 A 命令即续，A 端 RAW 逐 connect 天然可续，已完成阶段数据有效：
   - **①D20 中继曲线**：A 发端 + `--relay-only`，`--send-mb 1000`（顶格预算：4 窗触顶总量 ~944 MiB 上限内），四窗 ×3 遍取中位；
   - **②D10 打洞**：不加 `--relay-only`，命令钉死 `--connect <node_id> --relay <url> --send-mb 4 --windows 30` 跑 **10 runs**；样本 = 每 run 末行 `path_final`，分母 = run 数（`--windows 30` 单窗 30s：iroh 建连后 relay→direct 升级需要时间，短窗会把可打洞对记成 relay 压低 D10 成功率）；
   - **③直连吞吐**（若打洞成功）：不加 `--relay-only`，`--send-mb 1000`，四窗 ×1；
   - **④KI-018 定量**：发端逐 connect JSON 的 connected_at/error 分布已随 ①② 在案，无需单独测；
   - **⑤观测前提记录**：A 端上行参考值（任一测速工具一次）随 RAW 记录——发端上行 < 中继限速时曲线测的是上行，入 report 注记。
   - 第二对（蜂窝）可选项 Q6 同法 5 次。
3. 双端 RAW 回传归档（.caliber/exec/…/u07-raw-a.txt / u07-raw-b.txt）。
4. gen-u07-evidence.py + 证据文档 + result.md。

验证期望：主测对打洞 ≥10 样本、中继曲线 3 遍 ×4 窗齐、双端 RAW 各自完整（无截断）、证据文档 LEAKS:0。

### Task 3 — 裁决与收口（inline 主线程，判断类）

画像: 性质=调研; 难度=判断; 领域词=[裁决, SRS, 数据分析]

1. D10：主测对（+可选项第二对）打洞成功率 → **分子 = 发端 JSON `path=="direct"` 的次数（终态口径）**；`punch_ok`（曾达 direct 后退化）另列参考不入判据。判据：≥30% = iroh 维持（决策门②过，出口 = REVISION 记录）；<30% 但中继曲线健康 = iroh 维持 + 中继兜底权重上调建议（同出口）；两者皆败 = 触发 R15 备选评估（独立决策上报，不自动切引擎）。
2. D20：**判据对 = 30s/60s——60s 窗中位 ≥ 30s 窗中位 ×0.8（衰减 <20%）→ 维持 5s 验收探针**；衰减 ≥20% → 改 30s+斜率（REVISION 提案 FR-10.2 参数）。选 30/60 而非 15/60 的理由：15s 窗仍含 +13.3% burst 抬升（16/(8×15)），顶格时制造 ~9pp 假性衰减、偏向「维持」结论；30/60 对伪影仅 3.4%。15s 窗照测照记（曲线完整性），不入判据。5s 窗数据照记入档（R22 曲线完整性），但**不入判据**（16MiB burst 满桶对短窗的伪影经数值演算证实：顶格下 60s/5s 比值 ≈0.74 属配置伪影而非运营商行为）；顶格观测前提 = 发端上行 ≥ 中继限速（⑤ 参考值入注记）。
3. 中继限速：实测稳态吞吐 ≥60.4 Mbps（=67.1 的 90% 顶格线）→ 提议上调 toml 限额（独立小步走 runbook）；5–60.4 Mbps 区间 → 维持（瓶颈在路径）；<5 Mbps → 联动 D20 结论调 FR-10.4/10.2（REVISION 提案）。
4. KI-018 定量结论行（口径 = 发端逐 connect）+ KI-008 触发刷新（→M2 联调轮）+ KI-017 若域名形态确证相关则补强注记。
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
| B 端网络对 sslip.io 也有 DNS/干扰问题 | 中继曲线取不到 | 可逆 | DNS 兜底两极内置（前提 5）；若仍败 → 该失败本身即 D20/KI-018 数据（如实记 error 形态），裁决按「中继在该网络不可用」口径出 |
| **A 端中继路径失败**（u06 实证形态：established 前死，角色无关；或大流量中流切断型） | 冒烟/阶段①②③全部从 A 端烂掉 | 可逆 | **预检分支**（T1 步 5，30 秒 relayprobe 判形态）：①「大流量中流切断型」（能 established、传中大流量才断）→ 角色互换有效：B 发端 A 收，KI-018 定量口径=发端逐 connect 不受影响；②「established 前死型」（u06 实证 2/2）→ 互换无效（收端同样需要中继连接），**显式停止点上报用户**，候选：换 A 端出口网络（如蜂窝）/ 整体发端移 B 且主测对口径降级注明 / 顺延窗口。两分支皆记 KI-018 数据，禁静默降级硬跑 |
| 对等连接 API 面与预期不符（conn_type/accept/relay-only/钩子） | T1 返工一轮 | 可逆 | 步 2 首步实查 + report Ruling 预授权；备选归因 = 发端观测连接对端地址（直连=对端 IP，中继=中继地址） |
| 打洞全败（直连率 0） | D10 结论悲观 | 不可逆（事实） | 不是失败是数据：R15 备选评估上报；中继曲线独立成立，D20/限速裁决照常出 |
| 用户窗口被压缩（<1h） | 样本不足 | 可逆 | 优先级序：中继曲线 > 打洞 10 次 > 直连吞吐 > 蜂窝对；前两者保住即可收口 |
| DNS 解析失败且钩子不存在 | A 端起不来 | 可逆 | 工具明确报 `dns_fallback:true` + stderr 指引；编排者 A 端 hosts 钉 IP（加→测→还原）/ B 端说明页可选管理员行 |

## 技能消费裁定（工序 4 彩排 Phase 2 回写，2026-09-23）

- Task 1: 组合=[systematic-debugging × verification-before-completion]——预填同意 + 追加 vbc（验证期望为多项证据清单，逐项对账才宣 SUCCESS）
- Task 2: 组合=[verification-before-completion × executing-plans]——预填同意 + 追加 executing-plans（三段战役中断恢复与用户协作时序，段段核账再进下一段）
- Task 3: 组合=[verification-before-completion]——**不同意预填「—」**：裁决最大风险是 RAW→判据表抄错数（中位数/×0.8/60.4 线），执行时逐数字代回公式复算
