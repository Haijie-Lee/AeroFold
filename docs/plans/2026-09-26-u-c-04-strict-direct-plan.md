# U-C-04 严格直连引擎 plan（caliber ML · campaign aerofold-client 单元 4/4，可裁尾①）

- 日期：2026-09-26；分支 `2026-09-26-u-c-04-strict-direct`（基于 U-C-03 末笔 75b9bb1）
- brief `.campaign/program/U-C-04-brief.md`；台账 `.caliber/exec/2026-09-26-u-c-04-strict-direct/progress.md`；门证据 `.campaign/evidence/client/c04-strict-direct.md`

## §1 对齐快照

**目标重推**：FR-8.8/FR-10.9 严格直连模式——开关开启时发送端禁中继兜底：candidates 交换 → QUIC 打洞（transport-quic punch race）→ QuicConn 进 run_send；失败即明确报错（`nat_symmetric_bilateral`/`udp_blocked`/`punch_timeout` 三码+「可关闭严格模式启用中继兜底」提示），链路在①后截断不进中继候选池。默认（非严格）路径 = U-C-03 relay 链**逐字零变更**。真网双端 e2e 属 U-R-04；本单元门 = 策略层/分类/回环测试面。

**道层**：不可妥协 = ①默认路径零回归（GC6 白名单外零 diff + relay connect 位非 strict 分支不动）；②三分类码字面 = FR-10.9 逐字；③裁尾安全阀——若 punch 数据面接入超预算，允许收缩交付为「策略面+开关+分类报错+回环证」（QUIC 真确立留给 U-R-04 前置批），收缩须用户停止点裁定。失败形状 = strict 逻辑渗入默认路径/分类码发明/开关不持久化/candidates 契约漂移。

**五维复量**：影响面 = client/src-tauri（策略层新模块+send_engine connect 位分支+命令）+ client/src（Settings/SessionCard 接线）+ src-tauri 依赖增 transport-quic；模糊 = 中（punch 编排在壳内的角色边界）；风险 = 中高（QUIC 数据面首次进产品链——回环测试兜底）；维持 ML。

**前提**：①U-C-03 gate PASS（send_engine 六命令/触发闸/角色卫在案）；②transport-quic punch/race/testutil 公共面在（demux_tag/encode/decode/race/prebound_punch_pair/memory_relay_pair）；③quicprobe 1307 行=打洞编排参考实现（tools/ 禁改只读参照）；④candidates REST/WS 契约 §3.6/§4.2 在（server candidates.go）；⑤STUN 观测/NAT2 classify 实证已有（stunprobe，U-M2-04）；⑥cargo 直调路径/pnpm 形态同 U-C-03。

## §2 Global Constraints

GC1-GC10 沿 U-C-03 plan 同名条（编排零动手/CONVENTIONS/G4（sid %.8s、ticket/密钥零日志）/FAIL 分诊/锚纪律/skip≠evidence）；本单元特列：
- **GC-A 默认路径零回归**：send_engine 的 relay connect 分支在 `strict=false` 时行为与 75b9bb1 逐字等价（diff 审查面）；`git diff 75b9bb1 -- crates/` 仍必须空。
- **GC-B 白名单**：client/（src+src-tauri+Cargo.toml/lock）、docs/{TODO,known-issues,learnings,plans/本 plan}；**禁碰** crates/*（含 transport-quic——只 path 引用不改文件）、server/、tools/、wire/、契约页。
- **GC-C 验证闸**：workspace `cargo test --workspace` 132/0 基线；src-tauri test+clippy+fmt 三闸；前端 build+prettier+check:no-mock；白名单两段式；aws-lc 零（cargo tree 扩到 transport-quic 链）；契约页零 diff。
- **GC-D commit**：T0-T7 每任务一 commit（feat/fix/test/docs(U-C-04) 前缀）；T8 证据零 commit；不 push。

## §3 Review Focus

1. 默认路径零回归（strict=false 分支等价性）；2. 三分类码判据链（race 超时/STUN NAT 判/UDP 不可用——判据可证伪，非拍脑袋映射）；3. candidates 契约对账（REST+WS 事件名/字段 vs contract-v1 §3.6/§4.2 与 server 实文）；4. QuicConn 进 run_send 的 Unpin/所有权形态；5. 开关持久化与并发（get/set 命令竞争/文件原子写）。

## §4 契约矩阵

- **C-1 开关持久化**：Rust 侧 `settings.json`（app_data_dir；{strict_direct:bool}；tmp+rename 原子写）+ `get_settings`/`set_settings` 命令；SettingsScreen 开关接 set_settings（isTauri），浏览器形态保留本地 useState。
- **C-2 严格策略层** `strict_direct.rs`：`pub enum Decision { Relay, Direct(QuicConn) }`；`pub async fn decide_connect(strict, relay_ctrl: RelayConn 或其拆分句柄, offer, peer_cands_rx, stun_servers) -> Result<Decision, StrictDirectError>`。**strict=true 流（裁定 D-C2a，彩排 F1）**：①复用既有 relay 连接作**控制信道**（U-C-03 已建——「禁中继兜底」= 数据面语义，FR-8.8 不静默消耗服务器带宽指数据传输）；②本端 candidates 生成：UDP socket bind 0.0.0.0:0 → 本地地址 `lan` 项 + STUN 反射 `ipv4_srflx` 项（priority 钉值 lan=100/srflx=110）→ REST POST /sessions/{id}/candidates（**reqwest 必带 Idempotency-Key: UUID**，rest.ts pair 判例；缺头 400）③WS connect.candidates 对端帧经 invoke punch_peer_candidates 入 pending 表 → **peers 过滤：type=relay 一律剔除**（FR-10.9 不进中继候选池）、按 socket 族滤 ipv6；④`punch::race`（window 可注入参数，生产 PUNCH_WINDOW=3s——controller.rs pub 常量）；⑤race 成功→**FPX 证书指纹交换经 relay 控制信道**（39B 帧，架构页线格式；codec 复用 controller.rs fpx_encode/fpx_decode——**crates 适配两行 pub(crate)→pub，§9 登记**，禁壳内重写）；⑥`endpoint_from_socket(sock, is_server=role==Host, expected_fp, identity)`（identity=transport-quic identity.rs 临时证书+指纹）→ Ok(Direct(QuicConn))，**同时关闭 relay 连接**（数据面已直连）；⑦失败→关 relay+Err(StrictDirectError)。strict=false → Ok(Decision::Relay)（连接仍走既有位，零变更）。punch_peer_candidates pending 表+mpsc rx 归 strict_direct.rs（T2 先建骨架持表）；decide_connect 入场先 drain 已存帧再等增量（offer/candidates 先后竞态免疫）。
- **C-3 分类码**：`StrictDirectError{code:&'static str, detail}`，code ∈ {"nat_symmetric_bilateral","udp_blocked","punch_timeout"}+`hint`（「可关闭严格模式以启用中继兜底」）。**判据映射表（彩排 F11/F8 回填）**：UDP socket bind/首包 send 失败 = `udp_blocked`；STUN 探测（**参照 server/cmd/stunprobe + internal/stunobs 只读**——Binding 帧+XOR-MAPPED-ADDRESS 最小实现壳内写，quicprobe 无此面）两 server 反射地址映射不一致（**本端双观测点判据**——对端 NAT 类型不可观测，架构语义里的「双侧」以本端 symmetric 观测近似）= `nat_symmetric_bilateral`；race window 耗尽无上述判据 = `punch_timeout`；`PunchError::Candidates/Malformed`（punch.rs 三变体）→ 映射 `punch_timeout`（detail 载源错）。
- **C-4 candidates 交换**：**REST 上报与 FPX 全在 Rust 侧**（reqwest+Idempotency-Key）；TS 侧仅消费 WS `connect.candidates` 事件（载荷 {session_id, candidates}，契约 §4.2/server connectCandidatesEvent 实文）→ invoke `punch_peer_candidates(sessionId, cands)` 转发 strict_direct pending 表；**不建 TS postCandidates**（彩排 F10——禁双上报通道）。ws.ts dispatch 增该 case。
- **C-5 send_engine 接线**：start_send 增 `strict: bool` 参数；**SendBridge 触发时 `await getSettings()` 取 strict_direct**（彩排 F9；浏览器形态恒 false）；strict=true 时 connect 位走 decide_connect（punch 预算 = race 3s + FPX_DEADLINE 5s + HANDSHAKE_WINDOW 5s 组合——controller.rs pub 常量，彩排 F3，非 30s）；Decision::Direct(QuicConn) → QuicConn（Unpin 已证）直接进 run_send + 关 relay；Decision::Relay → 既有路径逐字。触发闸不变（host 票即起跑；strict 不改 pair/accept/offer 事件链）。
- **C-6 UI**：SettingsScreen 持久化接线；SessionCard 错误呈现 lastReason=分类码中文映射+提示；非 Tauri 零影响。
- **C-7 非目标**：FR-8.6/10.6 动态路径切换与回切不做；guest 侧打洞应答=aerofold-recv；非严格模式 relay 保底不动；真网 e2e=U-R-04。

## §5 任务序列

- T0：src-tauri path deps += aerofold-transport-quic（testutil 无门控 lib.rs:10 pub——生产/测试均可引）；**crates 适配两行**：controller.rs fpx_encode/fpx_decode `pub(crate)`→`pub`（§9 登记，FPX codec 唯一源禁壳内重写）；cargo check/tree aws-lc 零。
- T1：C-1 settings.json+两命令+SettingsScreen 接线+SendBridge getSettings 读取位；单测（round-trip/原子写/默认 false）。
- T2：C-4——strict_direct.rs 骨架（pending 表+mpsc）+ invoke punch_peer_candidates + ws.ts connect.candidates case；单测（pending 表 drain 语义）。
- T3：C-2/C-3 策略层全量（candidates 生成/STUN 最小探测/分类映射）；单测（三码映射/PunchError 映射/udp_blocked 注入/punch_timeout 短窗注入——window 可注入参数）。
- T4：C-5 send_engine 接线；回环冒烟：prebound_punch_pair 双 socket race→FPX（memory_relay_pair 承载控制信道）→QUIC 确立→**对端协议扮演 = 只读参照 aerofold-send/tests/push_ack_loop.rs fake_receiver 在壳内移植**（aerofold-wire 公共面已足，~160 行）；run_send 三分片全环收发断言。
- T5：C-6 UI 错误呈现+文案；前端三闸。
- T6：live_smoke strict 剧本（AEROFOLD_LIVE 门控）：双设备自环延 U-C-03 判例——第二设备腿自扮 guest（同测试内直调 transport-quic race+FPX），成功侧断言 Direct 确立+relay 关闭；本机实跑留痕（预期 register 阶段 KI-018b 断——采样#4，处置档；**若 REST 面通则 UDP 面大概率通**，剧本设计两态都可判）。
- T7：登记批（TODO/KI/learnings；FPX 信道裁定+信任模型注记进 architecture 页或 KI 挂起登记）。
- T8：门证据+§6 全量（零 commit）。

## §6 验证总纲

同 U-C-03 §6 七闸（基线锚 75b9bb1）+ 附加：默认路径零回归审查（strict=false 等价性 diff 说明进证据）；`git diff 75b9bb1 -- crates/` 空输出。

## §7 风险

R-1 quinn/transport-quic feature 链拉 aws-lc（T0 tree 闸）；R-2 ~~testutil cfg 门控~~（彩排销：pub 无门控）；R-3 punch 编排壳内复杂度→fpx codec 复用 pub 化+controller/freeze 不进壳；R-4 WS candidates 帧先到竞态→pending 表 drain 语义（C-2）；R-5 STUN 探测本机被滤（UDP 面与 TLS ClientHello 过滤不同面——实测为证）；R-6 开关并发写→settings 原子写+serde 容错；R-7 T4 壳内移植 fake_receiver 体量（~160 行，参照只读——超支则降级 QuicConn 字节回显断言+登记 skip）。

## §8 skill 映射

T1/T3（TDD）/T2/T5（契约对账+轻任务）/T4（verification-before-completion 回环场景）/T6-T8（落盘纪律）。

## §9 勘误

| # | 位置 | 原文 | 修正 | 来源 |
|---|---|---|---|---|
| §9-0 | 全文 13 处 | 彩排 13 发现：F1 FPX/expected_fp 信道缺失（P1，信任模型：架构页钉 FPX 走 Noise-E2E relay 信道而 strict 不建 relay 的字面矛盾）；F2 decide_connect 返回类型表达不了 Relay 指示；F3 预算 30s 无出处（PUNCH_WINDOW=3s 等架构常量）；F4 candidates POST 缺 Idempotency-Key 判例；F5 本端 candidates 生成步骤缺失；F6 pending 表/rx 无定义点+T2/T3 序倒置；F7 T4 对端协议扮演者缺失（fake_receiver 不可 import）；F8 STUN 参照指错（quicprobe 无 classify，真源=server/cmd/stunprobe）；F9 SendBridge 触发时 strict 值无来源；F10 TS postCandidates 与裁定矛盾（双通道）；F11 PunchError→码映射缺失+「双侧」不可观测；F12 T6 期望二义；F13 race window 不可注入拖测试 | 13/13 回写：F1 裁定 D-C2a=strict 复用 relay 控制信道承载 FPX（「禁中继兜底」数据面语义；成功关 relay 切 QuicConn、失败关 relay 报码）+fpx codec 复用 pub 化两行；F2 Decision 枚举；F3 预算=3s+5s+5s 组合；F4/F5/F6/F7/F8/F9/F10/F11/F12/F13 各就位；testutil 可见性/QuicConn Unpin/aws-lc 链/candidates 契约/触发链不变五面实测成立 | caliber:plan-reviewer 彩排（2026-09-26，agent_6968debd；verdict FIX-FIRST→本轮修复后放行） |
