# U-R-02 接收侧打洞应答+探针接收器+WS 信令消费 plan（caliber ML · aerofold-recv 单元 2/4）

- 日期：2026-09-26 深夜；分支 `2026-09-27-u-r-02-recv-answer`（基于 U-R-01 末笔 0e48fd4）
- brief `.campaign/program/U-R-02-brief.md`；台账 `.caliber/exec/2026-09-27-u-r-02-recv-answer/progress.md`；门证据 `.campaign/evidence/recv/r02-recv-answer.md`

## §1 对齐快照

**目标重推**：接收端产品化三件——①**打洞应答引擎**（guest 侧：pair.request/transfer.incoming→guest 弹窗 accept→invoke answer→candidates 上报+race(Role::Guest)+FPX 镜像+endpoint(is_server=false)→QuicConn 进 run_recv（U-R-01 引擎消费真文件）——U-C-04 host 侧 strict_direct 的对偶）；②**探针接收器**（C7 Layer B 对称面：UDP 收 40B 探测包回 echo+计数，只计数不落盘——FR-9.5 发送侧逐候选探测的应答侧）；③**WS 信令接收向**（U-C-03 ws.ts 消费面接收端补全：guest 票 session_offer→consent 弹窗→accept→answer 链）。不含 Layer A/C 体检（后续批/UI 按钮=CheckupScreen 接线归 U-R-03）、不含真链（U-R-04）。

**道层**：host/guest 对偶复用同一契约面（FPX/punch/race 全走既有 pub API，壳层零协议复刻）；探针自我限速纪律（C11/FR-9.12：探针后端口轮换+冷却——接收侧至少不打嗝回显放大）；每任务一 commit。失败形状 = guest 应答逻辑复制 host 而非泛化/探针回显被滥用为放大器/WS 接收向与 host 触发闸互踩。

**五维复量**：影响面 = client/src-tauri（recv_answer 模块+命令）+client/src（接收向接线）+可能 strict_direct.rs 泛化微增；维持 ML。

**前提**：①U-C-04 strict_direct host 流在案（StrictOpts.role 参数化已预留——send_engine 硬编码 Role::Host 处即泛化点）；②U-R-01 run_recv 引擎在案（55 测试）；③punch.rs PunchPacket/PunchAck/race 双角色 pub；④U-C-03 AwaitingConsentDialog guest 分支弹窗+acceptSession 在案；⑤用户夜班裁定（自助测试，人工项顺延）。

## §2 GC（沿前单元，特列）

- **GC-A 白名单**：client/（src+src-tauri）、crates/ 零触碰（**探针/应答全用既有 pub 面**——若确需 crates 增量按 U-C-04 fpx pub 化同款登记裁定）、docs 治理面、Cargo.lock（如 src-tauri 依赖无变化则零）。**禁碰**：server/、tools/、wire/、契约页。
- **GC-B 验证闸**：workspace 187/0 基线；src-tauri 三闸；前端三闸；白名单两段式（基线 0e48fd4）；回环测试必须含 **host↔guest 产品面互证**（strict host 流 ↔ 新 guest 应答流，同 prebound_punch_pair/memory_relay_pair 形态——比 U-C-04 回环（测试自扮 guest）更进一步：两侧都走产品代码路径）。
- **GC-C 探针纪律**：回显固定 1:1（禁放大）；探针 socket 用毕轮换端口语义（至少 doc 钉+TODO 登记 Layer C 批的冷却实现位）。

## §3 Review Focus

1. host/guest 泛化等价性（strict_direct 改造不破 host 回环/真网路径）；2. ~~answer 时序~~（彩排 F6 销：server 链 = accept 先行→offer 双推同达，双侧 offer 触发并行起跑，无人在环，时序成立；真链 STUN 耗时窗归 U-R-04）；3. 探针回显滥用面（tag 校验+1:1）；4. WS 接收向与 host 触发闸互斥（role 卫已隔离+answer/session 双表）；5. G4。

## §4 契约矩阵

- **C-1 strict_direct 暴露面与测试 seam**（彩排 F5/F4 回填——role 已参数化+run_strict 已双角色，T0 不做无功能翻搅）：①`run_strict`/`generate_candidates`/`report_candidates` 私有→`pub(crate)`（recv_answer 复用面）；②**注入 seam**：run_strict 增 `sock_override: Option<std::net::UdpSocket>` 参数（Some 时跳过自绑直接用——测试注入 prebound socket；None 生产自绑不变）；③**路由单例解除**：pending/gate 单例改「按 session_id 键控的多路表」或 `#[cfg(test)] reset`——选前者（语义更真），host/guest 各持各腿通道。host 路径行为逐字不变（GC-B 闸）。
- **C-2 guest 应答引擎** `client/src-tauri/src/recv_answer.rs`（彩排 F2/F7/F9 回填）：
  - **前置**：src-tauri Cargo.toml += `aerofold-recv = { path = "../../crates/aerofold-recv" }`（沿判例禁版本字段；Cargo.lock 必增 recv+rusqlite 闭包）。
  - `pub async fn answer_start(app: AppHandle, session_id: String, ticket: String, relay_urls: Vec<String>, sid: String, rate_hint: Option<u16>, strict: bool, stun_servers: Vec<String>, recv_root: PathBuf) -> Result<(), CmdError>`——recv_root 三分支派生（env AEROFOLD_RECV_DIR→app_data_dir/recv→temp 兜底，U-C-03 C-9 同款）；strict=true：relay 控制信道（guest 连接）→ generate_candidates 复用+report_candidates → `run_strict(Role::Guest, sock_override=None, …)`（race 对发+FPX 镜像+endpoint is_server=false）→ QuicConn → `run_recv(quic, recv_root, Some(&session_id), RecvConfig::default(), RecvBridgeSink)`；strict=false：relay 流直接进 run_recv（RelayConn Unpin 判例）。cancel 表/状态面 = send_engine 同款对偶（running/done/idle + oneshot）。
  - `RecvBridgeSink` → emit `"recv-event"`；**事件映射表（F8）**：SessionStarted→"session-started"{files,total_bytes}/FileProgress→"file-progress"{file_id,acked_in_file,total_in_file}/FileVerified→"file-verified"{file_id}/ProtocolNote→"protocol-note"{note}/SessionDone→"session-done"{files_verified,bytes_total}；G4（sid %.8s/文件名可入）。
- **C-3 探针接收器** `probe_responder.rs`（彩排 F3 裁定回填）：**独立 socket**（自绑 0.0.0.0:0，与 answer punch socket 无关——race 的 socket 归 endpoint 无插入位）；线协议**复用 punch 帧**：收 `PunchPacket`（demux_tag 匹配本 session sid 才理）→ 回 `PunchAck`（nonce 回带）→ `AtomicU64` 计数；1:1 回显禁放大；`probe_counts()` 命令。doc 钉「FR-9.5『40B×N』为 SRS 量级描述；线协议复用 punch 29B/37B 帧——Layer B 发起侧后续批与本面对齐」。生命周期=answer 会话期间 spawn（会话终即止）。
- **C-4 命令与 WS 接收向**（彩排 F1/F10 回填）：
  - 命令：`answer_start/answer_cancel/probe_counts`+lib.rs 注册；invoke.ts 封装+RecvEventPayload 判别联合（C-2 映射表同源）。
  - **WS 真实链重钉**（F1）：①ws.ts 补 `pair.request` case（载荷 {session_id, sender…}——server 实文核对）→ store 新增 `incomingRequest` 位；②AwaitingConsentDialog 开窗条件改 `incomingRequest !== null`（不再等 offer）；③decideReal：acceptSession → **guest offer 到达后**（WS connect.session_offer（accept 后双推）或 GET relay-offer 兜底 rest.ts 既有封装）→ invoke answer_start(offer 字段+strict=getSettings)；④host 触发闸不动（role=host 卫已隔离双跑）。
  - **UI 落点（F10）**：store 增 `recvProgress` 位（file_id/acked/total 聚合）+ SessionCard 接收卡消费（transferring 进度对偶）；ReceiveScreen/InboxScreen 为 D-24 冻结静态屏**明确不动**。
- **C-5 非目标**：Layer A 本机画像/Layer C 带宽实测/体检报告 UI/档位/冷却实现（TODO 登记 Layer C 批）；接收端白名单/密钥管理（U-R-03）；真链（U-R-04）。
- **C-6 测试**（彩排 F4 回填——**引擎层互证**，命令壳豁免 AppHandle U-C-04 判例）：①host↔guest 引擎层全环（decide_connect(Role::Host, sock=prebound_a) ↔ answer 引擎核（Role::Guest, sock=prebound_b，经 C-1 seam 注入）；memory_relay_pair 双腿承载 FPX；QUIC 确立后 **run_send↔run_recv 真互喂**（U-R-01 互喂形态复用）——四 crate 活体链）；②probe responder（独立 socket：发 PunchPacket→收 PunchAck→计数；tag 不匹配丢弃；1:1）；③strict=false guest relay 路径（memory_relay_pair 双腿 relay 流直进 run_recv）；④answer_cancel 生命周期；⑤host 路径零回归（U-C-04 strict_direct_loop 原样——C-1 seam 侵入后该测试编译面保持）。

## §5 任务序列

- T0：C-1 暴露面+seam+路由多路化（host 回环原样绿=闸）。
- T1：C-2 recv_answer.rs（含 aerofold-recv path dep）+命令注册+invoke.ts+事件映射表。
- T2：C-3 probe_responder 独立 socket+计数。
- T3：C-4 WS 真实链（pair.request case→弹窗改源→accept→offer 到达→answer_start）+store recvProgress+SessionCard 消费。
- T4：C-6 测试①-⑤。
- T5：登记批（TODO：Layer A/C+冷却+Layer B 发起侧对齐挂起；KI/learnings）。
- T6：门证据+§6 全量（零 commit）。

## §6 验证总纲

workspace 187/0 不降+新增；src-tauri 三闸；前端三闸；白名单两段式（0e48fd4）；U-C-04 strict_direct_loop 原样绿（host 零回归）；产品面互馈全环绿。

## §7 风险

R-1 泛化破 host 路径（T0 闸拦）；R-2 ~~answer 时序窗口~~（彩排销——见 §3-2）；R-3 探针滥用（tag 校验+1:1）；R-4 ~~ReceiveScreen 形态不匹配~~（彩排 F10 销：落点=store recvProgress+SessionCard，静态屏不动）；R-5 引擎层互测组装（C-1 seam+U-R-01 互喂形态组合）。

## §8 skill 映射

T0（重构纪律）/T1-T4（TDD+verification-before-completion 全环场景）/T5-T6（落盘）。

## §9 勘误

| # | 位置 | 原文 | 修正 | 来源 |
|---|---|---|---|---|
| §9-0 | 全文 10 处 | 彩排 10 发现（P1×4：F1 guest 同意链对 server accept 门为环（offer 只在 accept 后推/弹窗只开在 offer/accept 只发自弹窗——生产链死链）；F2 src-tauri 缺 aerofold-recv path dep；F3 探针 40B 格式全仓不存在+socket 无插入位；F4 互证测试三处不可执行（路由单例互斥/无注入通道/AppHandle）；P2×2：F5 T0 前提错（role 已参数化）；F6 时序矛盾自消；P3×4：F7 签名歧义/F8 事件映射无定义点/F9 cancel 语义缺/F10 UI 落点组件不存在） | 10/10 回写：真实链重钉（pair.request case→弹窗改源→accept→offer 到达→answer_start）/path dep 补/探针裁定=独立 socket 复用 punch 29B/37B 帧（40B=SRS 量级描述，Layer B 发起侧后续对齐）/互证降引擎层+sock_override seam+路由按 session 多路化/事件映射表/cancel 对偶/落点=store+SessionCard；时序与 UI 风险条注销 | caliber:plan-reviewer 彩排（2026-09-26，agent_f0c11771；verdict FIX-FIRST→修复后放行） |
