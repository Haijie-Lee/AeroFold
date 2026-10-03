# PC-02 链路体检批 — plan（2026-10-03）

> campaign 程序 prod-checkup 单元 PC-02；caliber ML 级；引擎路由 = coding-forge。
> 承 sec-ui-hardening 冻结 sketch CHK-01；FR-9.1-9.14 全量面（FR-9.15 P2 超题面不入）。
> 阶段 1 双轨裁定全录 = .caliber/exec/2026-10-03-pc02-link-checkup/progress.md + .caliber/review-logs/2026-10-03-pc02-challenger.md。

## 对齐快照

### 目标重推

传输前三层体检产品能力：Layer A 本机画像（FR-9.4）→Layer B 候选连通（FR-9.5，TODO 行 29 发起侧）→Layer C 双向带宽+中继对照（FR-9.6-9.8，TODO 行 30）；报告 UI+path profile+成本/档位/冷却（FR-9.1-9.3/9.9-9.14，UI-17 占位解封）。

### 道层条款

- 价值排序：诚实呈现（FR-9.14 是产品信任基础）> 不污染正式传输（FR-9.12）> 归因可读（FR-9.3）> 覆盖广度。
- 不可妥协项：探针回显 1:1 禁放大（GC-C）；G3/G4 maskSids；探针流量明示+蜂窝二次确认（FR-9.11）；直连/中继同卡并列不排序美化（FR-9.14）；候选交换不推高建链预算（Ta=50ms 节拍纪律，FR-8.16 同源）。
- 失败的形状：体检触发运营商限速连累正式传输；报告美化掩盖限速；探针放大被滥用为反射器；path profile 过期数据误导选路。

### 开放决策点+方案选定记录（2026-10-03 阶段 1 双轨，已裁定）

1. **会话作用域**（轨道 A 抓出、挑战者漏掉的结构缺口）：Layer B/C 骑既有配对会话（accepted/connecting/transferring/paused 皆可——candidates 门现状即收此四态，candidates.go:207-211 零改动）；接收端设置页自检=Layer A only（FR-9.4 无需对端）+文案引导。**否决**了无会话体检（需新 WS 推送+对端授权面，SRS 无此要求）。
2. **中继对照腿=solo 环回**：~~GET /sessions/{id}/relay-offer（既有，party 检查过）取票对~~【2026-10-04 重开修订（1.21.0 architect 席新证据）】：原前提被仓库实证证伪——relayoffer 投递面按角色裁剪**单票**、票对面不外露是服务不变量（relayoffer/service.go:1-8，GET handler 按请求方身份派生角色），发起侧永远取不到票对，solo 环回原契约不可实现。新证据下重开：采挑战者原案最小形=**新 POST /api/v1/checkup/relay-offer**（party 检查+每设备限流+relayquota 配额；铸 checkup 伪会话独立票对——新 UUID 经同 minter，exp 短窗，不触真实会话票面）→本机双 RelayConn（host+guest）经 m2relay 环回测纯中继路径画像。server 面改动一项变两项（probe_port+本端点），契约 v1.8；**C9 落地**。
3. **架构**：新建 `crates/aerofold-checkup`（挑战者采纳）；三层 `Outcome::{Ok, Degraded(reason), Failed(CheckupError)}` 状态机；与 PathController 零复用编排（共享仅 punch codec）。
4. **Layer B**：新写 probe_initiator 仅复用 codec（race 语义反逐候选，挑战者①）；全局 paced Ta=50ms+逐候选异步超时 2.5s（ICE 式）；N=8（PACKETS_PER_ROUND 同值）；punch_time_ms=首发→首 ACK echo，纯预测值（「体检即预热」错觉成文，挑战者②）。
5. **Layer C**：真 QUIC 短会话（复用既有 QUIC+Noise 数据面栈）禁 UDP 裸包（挑战者④）；双向=两条单向流分时；分桶=接收侧每秒字节 Vec<u64>；冷却（drop socket+新绑+5s 门禁）在引擎内。
6. **蜂窝检测**：OS 面 unknown 按 metered（挑战者⑥）；实现=Windows GetConnectionCost 经 `tauri-plugin-network` 若无则自写 windows API 薄封装（执行时首跑核实插件可用性，不可用则降级=恒按 metered 确认——诚实优先）。
7. **probe_port**（R1 裁定）：candidates schema 增可选字段（0=缺席）——本单元唯一 server 面改动，契约 v1.8。
8. NAT 分类：Rust 重写 RFC5780 序列（stunprobe 为 Go binary 不可链，挑战者③），stunobs 协议参照。

### 挂起项（带触发器）

- FR-9.15 静默预检（P2）：SRS 超题面；触发=下次触及发送页进入逻辑的批。
- SRS「40B×N」勘误为 29B 线协议（probe_responder doc 已钉）：触发=SRS 修订批。
- path profile 网络切换 OS watcher 完整性（R4 漏检窗）+**休眠唤醒失效检测**（跨 plan 复审 A-3 并入：休眠 <TTL 不触发四件任何一件）：触发=Windows 网络事件消费批。
- Layer C 时长上限校准（R2，24 候选 NAT3 对端可能破 10s）：实测后回填档位文案。
- **FR-9.10 建链选路消费面**（跨 plan 复审 A-2：FR-8.5「直接采用体检 path profile 作为先验跳过重复探测」——本批 profile 产消面=UI 徽标+推荐卡，PathController 建链消费零接线；profile 落盘即死数据风险已知）：触发=下次触及建链选路/PathController 批；C8 文档成文此裁定。
- **磁盘瓶颈归属数据源**（A-5：壳侧落盘计时信号缺）：触发=下次触及发送引擎 IO 面的批；此前 C7 磁盘行永不输出。

### 前提清单

- probe_responder 挂 answer_start 存活（recv_answer 接线）——Layer B 应答侧**已存在**，本批发起侧对齐即可（probe_responder.rs:4-6 doc 钉口径）。
- 对端在线判定：store 已有 presence 面（ws.ts:281 receiverOnline；Rust presence.rs 15s 节拍）。
- 公网 STUN 服务在 ECS 3478/3479（SG 放行判例 2026-09-25）；客户端 STUN 单源=relay offer payload `stun_servers` 字段（commands.rs:2588 既有解析判例）——Layer A 有会话模式从 offer 取；设置页无会话 Layer A 模式=内置默认常量（与部署 STUN 同源标注）。
- app storage 判例：AEROFOLD_IDENTITY_DIR env 优先否则 app_data_dir/aerofold（identity.rs:17-19）——path_profile.json 同纪律独立文件。
- KI-039（sslip.io 裸路径拦截）不影响本批（体检目标=公网 STUN/中继 IP 直连或经既有域名，与传输面同通道）。

## Global Constraints

- Rust：workspace 钉版；类型化错误（CheckupError 枚举，归因进类型不进字符串拼接）；`cargo fmt --check --all`+`clippy --workspace --all-targets -- -D warnings`+`cargo test --workspace` 全绿；src-tauri 独立 workspace 同闸。
- Go：sentinel+errors.Is；表驱动；`go vet`/`gofmt`/`go test -race` 全绿；契约变更走 contract-v1.md REVISION（v1.7→v1.8）。
- G3/G4：maskSids 过 UI/diag 一切 sid；短号 %.8s 纪律（probe_responder registry 判例）。
- 判绿=绿名单用例名出现在 `... ok` 行/`--- PASS` 行（绿名单=各任务「验证期望」枚举的用例名清单；零命中=FAIL，proof-batch 纪律）；闸链逐层本地全跑。
- learnings 消费：u-m2-04（UDP 异源回包/env 陷阱）、u-m2-05（quinn 流交换）、u-m2-08（plan 计数判据）、proof-batch（零命中假绿+并行串行纪律）、u-r-02（mock 提取判例——candidates mock 面复用 testutil）、ui-real-core（闸链遮蔽+助手名实读）、integration-false-greens（交付面依赖库行为真栈测试）。

## Review Focus

1. **探针禁放大**：发起侧总量有界（候选数×N×40B 级）；回显侧 1:1 既有——锚 C3 单测（每候选恰 N 包）。
2. **冷却门禁不可跳过**：深度档后 5s 内引擎拒二次起跑——锚 C4 单测。
3. **诚实呈现**：直连受限时报告必含「受运营商限速影响」结论路径——锚 C7 组件测试（报告渲染分派）。
4. **profile 失效不误导**：TTL 过/时钟跳变后选路先验弃用——锚 C5 单测。
5. **probe_port 负面注入**：超域/非整数 400 不落库——锚 C1 integration。

## 契约矩阵

| 契约 | 定义 | 消费 |
|---|---|---|
| candidates schema 扩列（Go） | `candidateInput` 增 `ProbePort int \`json:"probe_port,omitempty"\``（0=缺席；1-65535 合法域校验 400 VALIDATION_FAILED fields=["probe_port"]）；`candidates.Candidate`（store.go:37）同增 `ProbePort int`；转发/存储零语义变（缺席=现行为） | C1 定义；C3 发起侧读候选取 probe_port；**C10 公告侧接线**（probe_responder 端口入候选载荷——architect F2：无公告侧则生产面 Layer B 全候选「未公告」空转） |
| `crates/aerofold-checkup` 模块面 | `pub enum CheckupError { Io(std::io::Error), UdpBlocked, StunTimeout, NoCandidates, PeerUnreachable, RelayUnreachable, ProbeTimeout, QuicFailed(quinn::ConnectionError), CooldownActive, Cancelled }`（归因枚举，FR-9.3）；**类型族全定义**：`pub struct CheckupOptions { pub session_tag: [u8; 16], pub cands: Vec<CandProbe>, pub stun_servers: Vec<String>, pub relay: Option<RelayLeg>, pub deep: bool, pub layer_a_only: bool }`（**勘误 2026-10-04（C6 审查 A 项裁定）**：A-F3 的 opts.progress 通道未落引擎——进度派生归壳侧（run_checkup Ok 后按报告合成全序+Err 恒补 A failed，A running 起手先行实时），ProgressEvent 族=壳侧类型（checkup.rs），引擎零进度面）；**进度派生规则**（勘误：归壳侧 C6 单源——引擎无 emit 点，Ok 后合成全序）：Layer A 终态 Ok=udp_outbound 且 nat_type∉{UdpBlocked,Unknown}，其余 Degraded；Layer B 终态 Ok=任一 reachable=Some(true)，其余（全未公告/全超时/预算耗尽）Degraded；Layer C 终态 Ok=两腿齐且 relay_loop=Some；relay_loop=None→**Degraded**（对照腿缺席——勘误：消原行内部矛盾，实现取此款）；layer_c=None（直连两腿败）→Degraded；**Failed=壳侧专有**（run_checkup 返回 Err 时壳对当前层补发，引擎不 emit Failed）；layer_a_only 模式 B/C 不 emit；`pub struct RelayLeg { pub relay_urls: Vec<String>, pub host_ticket: String, pub guest_ticket: String, pub rate_hint: Option<u16> }`（壳取 relay-offer 后注入——取票归属=C6）；`pub struct LayerAReport { pub ipv4_private: Vec<String>, pub ipv6_gua: Vec<String>, pub mtu: Option<u32>, pub default_route: Option<String>, pub udp_outbound: bool, pub signaling_rtt_ms: Option<u32>, pub nat_type: NatType, pub cgnat: bool, pub multi_nat_heuristic: Option<bool> }`；`pub enum NatType { Public, FullCone, RestrictedCone, PortRestricted, Symmetric, UdpBlocked, Unknown }`；`pub struct LayerBReport { pub results: Vec<CandResult>, pub budget_exhausted: bool }`；`pub struct LayerCReport { pub send_to_recv: Bucketed, pub recv_to_send: Bucketed, pub relay_loop: Option<Bucketed>, pub probe_selfharm_note: bool }`（relay_loop Option 化——跨 plan 复审 C-2：取票失败/环回失败仅丢对照腿，直连两腿照产 layer_c=Some；旧 server 无 C9 端点时直连测量不陪葬）；`pub struct Bucketed { pub per_second: Vec<u64>, pub bytes_total: u64 }`（聚合口径见 Layer C 行）；`pub struct CheckupMeta { pub started_ms: u64, pub duration_ms: u64, pub tier: &'static str, pub bytes_up_est: u64, pub bytes_down_est: u64 }`；`pub struct CheckupReport { pub layer_a: LayerAReport, pub layer_b: LayerBReport, pub layer_c: Option<LayerCReport>, pub meta: CheckupMeta }`；`pub async fn run_checkup(opts: CheckupOptions, cancel: CancellationToken) -> Result<CheckupReport, CheckupError>`（三层顺序+Failed 短路；CooldownActive 门前检） | C2 定义；C6 壳命令消费 |
| Layer B 发起侧 | `pub async fn probe_candidates(cands: &[CandProbe], tag: [u8; 16], ta: Duration, deadline: Duration, cancel) -> Vec<CandResult>`；`CandProbe { addr: SocketAddr, probe_port: Option<u16> }`（None=对端未公告探针口→该候选不发包，reachable=None 归因「未公告」）；`CandResult { addr, reachable: Option<bool>, rtt_ms: Option<u32>, punch_time_ms: Option<u32> }`（reachable=None=undetermined——Layer B 总预算 10s 硬顶耗尽未决，R2 槽位；Some(false)=静默候选 2.5s 超时）；**tag 派生**=CheckupOptions.session_tag 透传，与 probe_responder expected_tag 同源（会话 punch tag，壳注入）；实现=单 UdpSocket 绑 0.0.0.0:0，全局 paced 发送（Ta=50ms 间隔逐候选逐包错峰）+异步收包匹配（punch codec Wire+tag），逐候选 2.5s 超时；N=8 常量 `pub const PROBE_PACKETS: usize = 8` | C3 定义+单测；CheckupOptions 消费 |
| Layer C 测速 | `pub async fn measure_direct(target: &QuicTarget, direction: Direction, dur: Duration, cancel) -> Result<Bucketed, CheckupError>`；`pub struct QuicTarget { pub addr: SocketAddr }`（噪声参数/ALPN 装配细节执行时首跑对齐 transport-quic 既有装配，契约只钉 addr）；`pub enum Direction { SendToRecv, RecvToSend }`（**相对发起侧流量方向，双方向均在发起侧计数**：SendToRecv=发起侧发送，per_second 按「写入 QUIC 流字节」每秒计数；RecvToSend=对端发送，per_second 按「从流读出字节」每秒计数——规避跨端取数）；`pub async fn measure_relay_loop(relay: &RelayLeg, dur, cancel) -> Result<Bucketed, CheckupError>`（solo 环回：host+guest 双 RelayConn 经中继环回，host 侧全程计数；**票对由壳注入 CheckupOptions.relay——取票归属 C6，引擎零 HTTP**）；per_second 30 格=30s 上界不足补零；**桶聚合口径**（C7 展示层）：b1=Σ per_second[0..5]÷5、b2=Σ[5..15]÷10、b3=Σ[15..30]÷15（半开区间，字节/秒均值）；Direction 分时执行 | C4 定义+单测；CheckupOptions 消费 |
| 冷却门禁 | `pub struct Cooldown { until: Instant }`；引擎内静态 `fn cooldown_guard()`——**仅深度档**结束后 set until=now+5s 且 drop/重绑探测 socket；`run_checkup` 起点检查未到期返回 `Err(CheckupError::CooldownActive)`（新变体并入枚举） | C4 定义；C6 档位命令消费 |
| **档位映射**（跨 plan 复审 A-1 钉死，FR-9.13 SRS:349） | fast 档（deep=false 且非 layer_a_only）=Layer A+B+**Layer C 仅 SendToRecv 单向 dur=10s**，无 relay loop、无冷却；deep 档（deep=true）=全三层+双向各 dur=30s+relay loop+冷却 5s。dur 派生归 run_checkup（建议 pub const：FAST_DIRECT_DUR=10s/DEEP_DIRECT_DUR=30s）。**50MB 阈值缺省**（SRS:349「待传总量低于阈值默认仅快速档」）：C7 UI 按 session 待发总量 <50MB 默认勾快速档、≥50MB 默认勾深度档（用户可改，阈值常量 50*1024*1024 归 C7） | C4 dur 派生；C7 缺省勾选消费 |
| path profile | `pub struct PathProfile { created_at_ms: u64, report_digest: String, exit_ip: Option<String>, ttl_ms: u64 }`；`pub fn save(root: &Path, p: &PathProfile)`/`pub fn load_valid(root: &Path, now_ms: u64, cur_exit_ip: Option<&str>) -> Option<PathProfile>`（TTL 30min 常量；损坏=None 静默弃；失效四件之「时钟跳变」=created_at_ms > now_ms+60s 判跳变弃用；「路由变更」=exit_ip 与当前 Layer A 出口比对不等弃，None 对 None 视为相等）；**保存时机**=run_checkup Ok 归来壳调 save（**exit_ip=Layer A default_route——本地路由侧出口，非公网映射**；变更检测语义=本地路由/NIC 切换，architect F4 钉：不为它新开探测面）——归属 C6 步骤⑥ | C5 定义+单测；C6 消费 |
| 壳命令（Tauri） | `#[tauri::command] async fn checkup_run(app, session_id: String, deep: bool) -> Result<CheckupReportDto, CmdError>`（会话+deep 模式：先 **POST /api/v1/checkup/relay-offer**（C9 端点）取票对组 RelayLeg 注入——**取票失败不整体失败**：relay=None 继续跑，layer_c=None+报告标注对照腿缺席）；**取消链**：前端 emit `checkup-cancel` → 壳 listen 转 CancellationToken.cancel()；**进度**：opts.progress 通道收 ProgressEvent 转发 emit `checkup-progress` 值域 `{ layer: "A"\|"B"\|"C", state: "running"\|"ok"\|"degraded"\|"failed" }`（派生规则见 checkup 模块面行；Err 归来壳对当前层补发 failed）；`#[tauri::command] fn checkup_profile_valid(app) -> bool`（load_valid 现取值）；`#[tauri::command] fn network_cost_hint() -> CostHint`；`pub struct CostHint { pub metered: bool, pub known: bool }`（蜂窝 unknown→(metered=true, known=false)——诚实优先）；DTO=报告结构体 serde 平铺，sid 面 maskSids 短号 | C6 定义；C7 UI invoke 消费 |
| CheckupScreen（UI） | 整文件重写（现 25 行占位）：入口=发送页「测试传输通道」按钮（对端在线才亮=store receiverOnline）+设置页 Layer A 自检；运行中取消按钮（emit `checkup-cancel`）+三层进度（消费 checkup-progress 四态值域，见壳命令行）；四区报告卡（FR-9.9①-④）+桶聚合展示（b1/b2/b3 口径见 Layer C 行）+可复制文本（JSON+人读双段）；蜂窝/深度档二次确认对话框（成本预估文案）；maskSids 全 sid 面 | C7 定义 |

## 任务块

### C1 件：candidates probe_port 扩列（Go，唯一 server 面）

画像: 性质=新增; 难度=集成; 领域词=[Go httpapi, candidates schema, 契约扩列, integration]

步骤：①RED：candidates_integration_test.go 追加 `TestCandidatesProbePort`——合法（含 probe_port 转发对端可见，GET 回读断言往返）/超域 65536→400 VALIDATION_FAILED fields=["probe_port"]/非整数（"abc"）→decodeJSON 既有 400 形（json 反序列化失败属既有通用路径，**不要求** fields 定制——期望按 decodeJSON 现输出形态断言）。②GREEN：candidateInput+Candidate 增字段+域校验（0=缺席免检，1-65535 合法）。③契约 v1.8：candidates 载荷行补 `probe_port 可选`+REVISION 行。④闸链 gofmt/vet/build/-race+integration 复跑。
验证期望：三子用例 PASS；既有 candidates 用例零回归（`-run TestCandidates` 计数不减）。
commit：`feat(server): candidates 增可选 probe_port——体检探针端口随候选交换（1-65535 校验/0 缺席=现行为；契约 v1.8）`

### C2 件：checkup crate 骨架+Layer A 本机画像

画像: 性质=新增; 难度=判断; 领域词=[RFC5780 NAT 分类, STUN, 网卡枚举, UDP 出站, tokio]

步骤：①新 crate（workspace members 追加 aerofold-checkup；Cargo.toml 依 aerofold-wire/aerofold-transport-quic）。②CheckupError/CheckupReport/CheckupOptions 类型族+run_checkup 状态机骨架（三层顺序+Failed 短路+Cancel 传播）。③Layer A 实现：网卡枚举+地址过滤（IPv4 私网/IPv6 GUA；滤 fe80::/10/ULA/2001::/32/2002::/16——过滤表常量+单测）；MTU（接口表；Windows GetIfEntry 或 std 无则 iphelper——执行时首跑核实 API 面，降级=MTU 未知字段 Option）；默认出口（connect-to-STUN 8.8.8.8:80 型 UDP connect 判例=strict_direct lan_ip_via_connect 同 idiom）；UDP 出站+信令 RTT（向既有 STUN 配置发 RFC5389 binding request 收 response）；NAT 分类（RFC5780 系列：两端口对/地址改写观测——stunobs 协议参照实现，单测=向量化的属性编解码+分类真值表）；CGNAT/多层 NAT 判定（RFC6598 100.64/10 比对+双跳 TTL hop limit 启发——诚实标注 heuristic）；**STUN 编解码=crate 内自实现**（RFC5389 binding+RFC5780 属性子集，零新依赖——workspace 钉版纪律）；`pub const DEFAULT_STUN_SERVERS: &[&str]`（无会话模式默认——值执行时从 server 侧 offer 默认源读出钉入+注释同源依据）。④单测：地址过滤表全分支/NAT 分类真值表（映射观测→类型）/MTU 缺省路径。真网面（真实 STUN）=AEROFOLD_LIVE=1 门控用例（live_smoke 判例）。
验证期望：`cargo test -p aerofold-checkup` 绿名单含过滤/分类≥8 用例；live 用例 SKIP 时显式计。
commit：`feat(checkup): 引擎 crate+三层状态机+Layer A 本机画像（网卡/MTU/出口/UDP 出站/NAT RFC5780 分类/CGNAT/多层启发）`

### C3 件：Layer B probe_initiator

画像: 性质=新增; 难度=集成; 领域词=[punch codec, UDP paced 探测, ICE 式异步超时, tokio select]

步骤：①RED：`probe_candidates_paces_and_times_out`——本地起 N 个 mock 应答端（std UdpSocket 回显 punch ACK），断言：全 reachable 的 rtt_ms 有值、静默候选 2.5s 后 reachable=Some(false)、undetermined 路径（deadline 先于逐候选超时耗尽→reachable=None）、发送侧包计数=候选数×8（禁放大锚）、Ta 节拍（首包间最小间隔≥Ta-slop）。②GREEN：按契约矩阵实现（punch codec encode/decode 复用；tag=CheckupOptions.session_tag 透传——与 probe_responder expected_tag 同源）。③与 probe_responder 互喂真环回用例（壳 crate 侧 test——probe_responder 在 src-tauri，跨 crate 互喂放 src-tauri tests，标注归属）。④punch_time_ms 纯预测值注释成文（「体检即预热」错觉）。
验证期望：单测 3+互喂 1 绿；`cargo test --workspace` 不回归。
commit：`feat(checkup): Layer B 发起侧——paced Ta50ms×N8 逐候选探测+异步超时（race 反语义新写；禁放大锚；punch_time_ms 纯预测成文）`

### C4 件：Layer C 双向测速+中继环回+冷却

画像: 性质=新增; 难度=判断; 领域词=[quinn QUIC, 单向流分时, RelayConn 环回, 分桶采样, 冷却门禁]

步骤：①measure_direct：QUIC 短会话（复用既有 QUIC+Noise 数据面装配——执行时首跑核实 transport-quic 连接 API 具体形态）发/收单向流 dur 计时+每秒计数（计数侧=契约 Layer C 行）；对端=checkup responder 模式（见③）。②measure_relay_loop：双 RelayConn 环回互发 dur（票对=CheckupOptions.relay 由壳注入——取票归属 C6，引擎零 HTTP）。③对端应答半侧：`checkup_responder`（quic accept+sink/echo 计数）挂 answer 会话（probe_responder 同挂点判例——recv_answer.rs spawn 区）；spawn 面=既有 answer_start 生命周期零新授权。④冷却门禁（契约矩阵）+RED 单测（门禁期内二次起跑=CooldownActive）。⑤RED：分桶聚合单测（30 格→b1/b2/b3 半开区间口径）+环回用例（本地 m2relay 容器或 fake relay 大帧率——执行时首跑选定，优先 fake_relay 扩展）。
验证期望：冷却/分桶/环回 3 用例绿；真 QUIC 面=AEROFOLD_LIVE 门控。
commit：`feat(checkup): Layer C——QUIC 短会话分时双向+solo 中继环回对照+每秒分桶+冷却门禁（对端 checkup_responder 挂 answer 会话）`

### C5 件：path profile

画像: 性质=新增; 难度=机械; 领域词=[JSON 持久化, TTL, 时钟跳变, app storage]

步骤：①RED 五用例：round-trip/TTL 过期弃/损坏静默弃/时钟跳变（created_at>now+60s）弃/出口 IP 变更弃。②GREEN 按契约矩阵（path_profile.json 独立文件）。③壳接线面留 C6。
commit：`feat(checkup): path profile 持久化——TTL 30min+四失效触发（损坏独立域不碰身份）`

### C6 件：壳命令接线

画像: 性质=新增; 难度=集成; 领域词=[tauri command, emit 进度, CancellationToken, CostHint]

步骤：①checkup_run/checkup_profile_valid/network_cost_hint 三命令+CostHint（契约矩阵）。②取消链：listen `checkup-cancel` 事件→CancellationToken.cancel()。③candidates GET 读 probe_port 组 CandProbe（缺席→CandProbe.probe_port=None）。④会话+deep 取票：POST /api/v1/checkup/relay-offer（C9 端点）组 RelayLeg 注入（失败→relay=None 继续跑，报告标注对照腿缺席——不整体失败）。⑤进度：opts.progress 通道收 ProgressEvent→emit checkup-progress（值域契约行；Err 归来壳对当前层补发 failed）。⑥run_checkup Ok 归来 save path_profile（exit_ip=Layer A default_route；C5 原语）。⑦Layer A-only 模式（设置页腿：session_id 空=仅 Layer A）。⑧单测：DTO serde 平铺/短号 maskSids/cost hint unknown=metered/取票失败降级不整体失败/**取消链端到端（emit checkup-cancel→Err(Cancelled)）/进度序列（A running→ok→B running→…全序断言）/save 后 profile 文件落盘**（architect F5 三线锚）。
commit：`feat(shell): 体检命令面——run/profile/cost 三命令+进度事件+取消传播`

### C7 件：CheckupScreen UI

画像: 性质=新增; 难度=集成; 领域词=[React, zustand presence, 报告卡片, 二次确认, 可复制文本]

步骤：①整文件重写：入口按钮（发送页挂点+对端在线置灰 FR-9.2，**且会话 transferring 态置灰**——跨 plan 复审 F-1：30s 全速探针与在途传输争带宽，污染正式传输+测量自失真双害；主防线=UI 置灰）/运行中取消按钮（emit `checkup-cancel`）/三层进度（消费 checkup-progress 四态值域）/四区报告卡（FR-9.9①-④：路径表/瓶颈归属/预计耗时=待发总量÷推荐路径吞吐/推荐+理由）/桶聚合展示（b1/b2/b3 半开区间口径）+衰减曲线文本化/可复制（JSON+人读）/直连中继同卡并列（FR-9.14 钉）/蜂窝深度档二次确认（CostHint+流量预估文案）/**快速档前置成本文案一行**（NFR-2.9 无条件执行前预估——按档常量静态文案，跨 plan 复审 A-4）/**档位缺省勾选**（待发总量<50MB 默认快速档、≥50MB 默认深度档，用户可改——FR-9.13 阈值，映射表见契约矩阵档位行）/**瓶颈归属磁盘行本批永不出**（无磁盘侧测量信号，双向+中继三角不可证伪——A-5 钉口径：规则表保留该行定义但不触发出件，comment 注明数据源挂起）/设置页 Layer A 自检入口。②瓶颈归属映射（上行受限/QoS/下行/磁盘——按 Layer C 双向+中继三角推断规则，规则表常量+组件测试；磁盘行按上钉口径永不输出）。③组件测试（@testing-library 判例核——执行时首跑核实仓内测试框架面，前端零框架则=tsc+手工 DOM 断言脚本，按 UI-01..05 先例口径）。
commit：`feat(ui): CheckupScreen 解封——三层进度+四区报告+诚实并列+蜂窝确认+可复制（UI-17 关账）`

### C8 件：文档收口

画像: 性质=文档; 难度=机械; 领域词=[契约 REVISION, SRS 注记, TODO 关账]

步骤：契约 v1.8 行（C1 probe_port+C9 checkup/relay-offer 端点节核对）；TODO 行 29/30 关闭（**文件=docs/TODO.md**，行 29=Layer B 发起侧 2026-09-27 登记、行 30=Layer C）+UI-17 关账（**登记源=docs/reports/2026-10-01-deep-audit-findings.md P2 面**——该报告为 ingested 原物不回改，关闭记录落 TODO 行+PC-02 result 文档双锚）；**AC-16 翻案**（跨 plan 复审 E-1：跑 acceptance/ac-16-link-visibility.py 探针+翻 acceptance/ac-registry.yaml:113 status=blocked-impl→passed，KI-020 关闭行锚）；**版本三源 bump 0.2.3→0.3.0+发布说明**（跨 plan 复审 C-3：CheckupScreen 解封=0.2.3 以来最大用户可见面，判例 7efb049 大功能面跳 minor；**用户已裁定 0.3.0（2026-10-04）**——三源=client package.json/tauri.conf/Cargo 版本同步，发布说明记体检新面）；**架构页补体检节**（docs/architecture/relay-limits.md 记 checkup 环回流量经 shaper/计量口径——C-5，联动 C9B）；**部署顺序注记成文**（C-2/KI-040 前科：server 先部署（probe_port+C9 端点+计量 migration）→双端升版，旧 server 配伍下 relay_loop=None/probe_port 未公告=诚实降级不炸）；SRS 不动（挂起项已记）；architecture 页若需（p2p-direct-path.md 体检节——执行时 grep 既有提及核）。
commit：`docs(pc02): 体检批收口——TODO 29/30+UI-17 关账+架构页注记`

### C9 件：checkup relay-offer 端点（Go，server 第二面——决策点 2 重开修订产物）

画像: 性质=新增; 难度=集成; 领域词=[Go httpapi, relayoffer mint, party 检查, 限流配额, integration]

步骤：①POST /api/v1/checkup/relay-offer（载荷 {session_id}）：party 检查（请求方=该配对会话已注册双端之一，判例对齐 GET relay-offer handler——**非 party 落 404**（存在性隐藏，与 GET 判例同；C9 实现席裁定））+每设备限流（既有 rate 面判例）+relayquota 配额扣减；铸 **checkup 伪会话票对**（新 UUID 经 relayoffer 同 minter 派生 sid/fp——非真实会话凭证，票对双露合法；exp 短窗≤120s 体检量级，jti 唯一）；响应 {relay_urls, host_ticket, guest_ticket}（relay_urls 同 GET relay-offer 源）。②RED integration 四用例：非 party 404/限流 429/正常往返票对双方可解析/旧 GET relay-offer 行为零变（回归锚）。③契约 v1.8 补端点节。④闸链 gofmt/vet/build/-race+integration 复跑。
验证期望：四用例 PASS；GET relay-offer 既有用例零回归（计数不减）。
commit：`feat(server): checkup/relay-offer 端点——体检伪会话票对 mint（party+限流+配额；真实会话票面不外露不变量保持；契约 v1.8）`

### C10 件：probe_port 公告侧接线（客户端——architect F2 补全，FR-9.5 生产闭环）

画像: 性质=新增; 难度=集成; 领域词=[recv_answer 接线, probe_responder 端口捕获, candidates 载荷]

步骤：①**统一应答器**（C4B 裁定：单 socket 同口分诊 punch 回显+QUIC）spawn 后捕获 local_addr().port()（ephemeral 保持——确定性口冲突面更大）；接线面=接收端 candidates POST 载荷每候选条目带 probe_port（同一应答口，全条目同值）；应答器未运行/端口未知→字段缺席（现行为）。②RED：answer 流程测试断言候选载荷含 probe_port=应答口实际值；无 responder 场景缺省不携带。③闸链 src-tauri fmt/clippy/test+crates 不回归。④**依赖序：C4B 之后**（统一应答器落地后公告其口）。
验证期望：公告往返用例 PASS；既有 candidates/answer 用例零回归。
commit：`feat(client): probe_port 公告侧接线——probe_responder 端口随候选载荷上报（Layer B 生产数据源；FR-9.5 闭环）`

### C9B 件：checkup 伪会话中继计量闭合（Go，server 第三面——跨 plan 复审 C-1 High）

画像: 性质=新增; 难度=判断; 领域词=[migration, sid_map, relay_usage_events, 月账归属, internal relayusage]

设计钉死（编制者裁定，禁 coder 自由发挥）：
- **新表**（migration，仓库次序号接续）：`checkup_relay_offers(id UUID PK=伪会话 id, parent_session_id UUID, requester_device_id, created_at, expires_at)`——C9 mint 时插入（与铸币同请求路径）。
- **sid_map 落行**：伪 sid→伪会话 id（LookupSIDMap 命中——m2relay 上报第一跳不再 404）；checkup 判定走新表（LookupSIDMap 命中后查 checkup_relay_offers 存在性）。
- **internal relayusage 解析链改**：LookupSIDMap 命中且新表命中→`relay_usage_events` 写 `(session_id=伪会话 id, kind='checkup')`（与真实 `(real_session,'relay')` PK 幂等槽独立——**禁令：sid_map 禁指真实 session_id**，占槽毁权威计量，service.go:85-86 ON CONFLICT DO NOTHING）；device 归属=requester_device_id（跳过 GetParties）；device_relay_usage 月账归 requester（kind 维度单列=看板可分，FR-9.11/C10）。未命中新表=原 GetParties 路径零变。
- **relayquota 口径**：checkup 字节入 requester 月账同配额池（防旁路）；铸币预扣改事件入账制或预扣+对账双轨——实现席首跑核实既有配额面择一，report 记裁定。
- **过期清理**：expires_at 过期行——若既有后台清扫判例则接，无则查询时 TTL 过滤（首跑核实）。

步骤：①RED：mint 后 sid_map 命中+表行在/伪会话 relay-usage POST→events 出 kind='checkup' 行归 requester 设备/真实会话 (session_id,'relay') 幂等槽零占（权威计量无损锚）/非 checkup sid 原路径零变。②GREEN：migration+表+C9 mint 插行+sid_map 落行+解析链改。③relayquota 口径接线。④闸链 gofmt/vet/build/-race+integration 全量。
验证期望：四用例 PASS；既有 relay-usage/relayoffer 用例零回归。
commit：`feat(server): checkup 伪会话计量闭合——sid_map+独立幂等槽+月账归请求设备（FR-9.11 单列计量/配额防旁路；权威计量槽零触碰）`

## 执行编排预分配表

coding-forge 路径免产；画像已标，预绑定归彩排回写。

## 风险登记

| # | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R1 | Layer C QUIC 短会话测速触发 QoS（测的是探针自伤） | 报告偏悲观 | 可逆 | 报告标注不确定性（诚实呈现延伸，FR-9.14 同族）；深度档分桶本为跨压速窗设计 |
| R2 | NAT3 对端 paced 探测烧满 2.5s×候选墙钟破 10s 预算 | 快速档超时文案失准 | 可逆 | 层超时上限独立于候选数（Layer B 总预算 10s 硬顶，到点未决候选=undetermined 归因）；实测回填档位文案（挂起项） |
| R3 | RFC5780 NAT 分类对非标 STUN 服务行为不全 | 分类=Unknown 档 | 可逆 | Unknown 是合法输出（诚实）；真值表单测锁分类面 |
| R4 | profile 网络切换漏检 | 过期先验误导选路 | 可逆 | TTL 30min 硬上限+出口 IP 比对+手动刷新；OS watcher 挂起项 |
| R5 | m2relay solo 环回被 per-IP 闸/shaper 语义误伤 | 中继对照腿失真 | 可逆 | 环回双 conn 同 IP=32 闸内；shaper 语义执行时核实（SEC-05 面），失真则报告标注环回口径 |
| R6 | 对端 answer 会话未起（仅 paired 未 accept）时发起体检 | Layer B/C 无应答超时归因 | 可逆 | FR-9.2 在线判定=receiverOnline（accept 后才在线）——入口置灰已挡；误达则超时归因文案如实 |
| R7 | probe_port 扩列与旧客户端互操作 | 旧客户端 omitempty 兼容 | 可逆 | 缺席=现行为（C1 负例锚） |

## 技能消费裁定节（工序 4 彩排回写，2026-10-03）

| 技能 | 裁定 | 消费点（brief 注入面） |
|---|---|---|
| codebase-design | **采纳** | C2 crate 结构与类型族设计——彩排最大发现即定义缺口，「类型先行」纪律正对此；C4 接口切分（measure_* 边界+取消传播） |
| tdd | **采纳** | C1/C3/C4/C5 全任务 RED→GREEN（各任务「验证期望」列=RED 断言面）；C6 ⑧单测同纪律 |
| code-review | **采纳** | C1 Go 面自检清单注入 brief；review gate 主体=caliber:code-reviewer 双判据（skill 作注入源不作替代） |
| superpowers:verification-before-completion | **采纳** | 完成闸——绿名单零命中即未完成；闸链逐层全跑 |
| diagnosing-bugs / domain-modeling | **废弃** | 无匹配组件：本批无 bug 排查面；状态机/归因枚举已裁定，无新领域建模决策 |
| go-test / rust-test / postgres-patterns 类 | **废弃** | 无匹配组件：C1 无 PG 面新增（integration 沿用既有 WSL PG16 判例环境）；语言测试惯例已内化在 Global Constraints |

无匹配面的任务口径：C7 渲染实现无对应技能——按仓内 UI-01..05 先例（tsc+DOM 断言脚本）；C8 文档——按契约 REVISION 模板+TODO 关账判例。注入方式=coding-forge brief 抽取对应 skill 要点段（弱模型指令化档），非全文贴。

<!-- REVIEW DECISION LOG -->
## 审查决策审计（plan-review-ritual v2.5；ML 级 Step 1 自审，2026-10-03）

| ID | 来源 | 发现 | 分类 | 裁定 | 理由 | 修复位置 | 涟漪 |
|---|---|---|---|---|---|---|---|
| 自审-F1 | Step1-1 心算断言 | C1 非整数 probe_port 期望写成「400 fields=["probe_port"]」——json 反序列化失败走 decodeJSON 既有通用路径，非字段级定制 | Mechanical | 已修 | 期望按 decodeJSON 现输出形态断言 | C1 步骤① | 否 |
| 自审-F2 | Step1-3 签名一致 | CooldownActive 在冷却门禁行称「新变体并入枚举」但基枚举（C2 行）未列——跨任务契约漂移 | Mechanical | 已修 | 基枚举补列 | 契约矩阵 checkup 模块面行 | 否 |
| 自审-F3 | Step1-5 平台事实 | 「客户端既有 STUN 配置单源」前提未证——实文核得单源=relay offer payload stun_servers（commands.rs:2588）；无会话 Layer A 模式需默认常量 | Mechanical | 已修 | 前提清单补双模式 STUN 源 | 前提清单 | 否 |
| 自审-F4 | Step1-2/4 | 模块级语句（类型族编译面）与自约束（maskSids/禁放大/clippy 闸）逐条核 | Mechanical | 零发现（类型族签名自洽；G3/GC-C 锚在 C3/C6/C7 落位） | — | — | 否 |

总结：发现 3（均 Mechanical 已修）/ 零发现 1 / 未决项 NO UNRESOLVED。

<!-- REHEARSAL DECISION LOG -->
## 审查决策审计（工序 4 彩排，零背景困惑猎手，2026-10-03）

| ID | 发现 | 分类 | 裁定 | 修复位置 |
|---|---|---|---|---|
| 彩排-F1 | 类型族未定义：CheckupOptions/Layer*Report/CheckupMeta/RelayLeg/Bucketed/NatType 只在任务文里点名，「见各任务 Interfaces」指针悬空（无该节） | High | 已修 | 契约矩阵 checkup 模块面行全定义 |
| 彩排-F2 | QuicTarget/CostHint/Direction 三类型未定义即被签名引用 | High | 已修 | Layer C 行/壳命令行 |
| 彩排-F3 | PathProfile 缺 exit_ip 字段，与自身测试 #5「出口 IP 变更弃」矛盾（不可实现） | High | 已修 | path profile 行+C5 |
| 彩排-F4 | relay-offer 取票步骤无归属：C4 环回需票对但全 plan 无人执行取票 | High | 已修 | 壳命令行+C6④（壳取票注入 RelayLeg；C4 引擎零 HTTP） |
| 彩排-F5 | 取消链断头：无取消事件名、C7 无取消按钮、CancellationToken 无来源 | High | 已修 | 壳命令行+C6②+C7①（checkup-cancel） |
| 彩排-F6 | path profile 保存动作无归属（C5 只定义原语无人调） | Medium | 已修 | path profile 行+C6⑥ |
| 彩排-F7 | TODO/UI-17 登记文件未定位（「TODO 行 29/30」「UI-17」无文件路径，弱执行者不可解析） | Medium | 已修 | C8 步骤（docs/TODO.md+findings 报告双锚） |
| 彩排-F8 | 词义六未钉：绿名单形态/bucket 边界聚合口径/undetermined 归因槽位/probe_port 缺席回退/tag 派生公式/Direction 计数侧 | Medium | 已修 | 判绿约束行+Layer B 行+Layer C 行（reachable=Option<bool>；probe_port=None 不发包；tag=session_tag 透传；双方向发起侧计数；b1/b2/b3 半开区间） |
| 彩排-F9 | checkup-progress 事件值域未定义（{layer,state} 字段类型/取值域无锚） | Medium | 已修 | 壳命令行（四态值域） |
| 彩排-F10 | STUN 编解码自实现 vs 引入 crate 未裁定；无会话模式默认 STUN 常量无值源 | Medium | 已修 | C2③（自实现零新依赖+DEFAULT_STUN_SERVERS 同源钉值） |

总结：彩排发现 10（High 5/Medium 5，全已修）；技能消费裁定表已回写（采纳 4/废弃 2 组）；plan 达弱执行者逐字可执行口径。

<!-- ARCHITECT SEAT DECISION LOG（caliber 1.21.0 ML 阶段 3 第二双眼，增量补课） -->
## 审查决策审计（architect 席方案 review，2026-10-04，1.21.0 流程增量补课）

| ID | 发现 | 裁定 | 处置 |
|---|---|---|---|
| A-F1 | 「GET relay-offer 取票对」无数据源：relayoffer 投递面按角色裁剪单票、票对面不外露是服务不变量（service.go:1-8）——Layer C solo 环回原契约不可实现 | Mechanical（事实性错误）；修复方向重开决策点 2，新证据=服务不变量实证（plan-drafting 铁律 5 合法重开类） | 决策点 2 重开修订+新任务 C9（POST /api/v1/checkup/relay-offer 伪会话票对）+壳命令行/C6④ 改 POST；编制者 Ruling 已记 ledger |
| A-F2 | probe_port 公告侧无任务归属：客户端零接线，probe_responder 临时口无上报面——生产面 Layer B 全候选「未公告」空转 | 编制者裁定=**单元内补全而非 scope change**（FR-9.5 在目标重推题面内，缺公告侧=plan 缺口非产品方向问题；用户 blanket 授权覆盖） | 新任务 C10（probe_responder 端口捕获→candidates 载荷 probe_port）+candidates 行消费面补 C10 |
| A-F3 | checkup-progress 生产面断头：run_checkup 无进度通道、无 ProgressEvent、degraded 无派生规则——C6⑤/C7 不可实现 | Mechanical | 契约 checkup 模块面补 ProgressEvent 族+CheckupOptions.progress 通道（签名不变）+派生规则表钉死；C6⑤⑧ 同步 |
| A-F4 | PathProfile.exit_ip 数据源两解（LayerAReport 无公网出口字段） | Mechanical | 钉 exit_ip=default_route（本地路由侧出口，变更检测语义=NIC/路由切换；不开新探测面） |
| A-F5 | C6⑧ 缺取消链/进度序列/save 落盘三线验证锚 | Mechanical | C6⑧ 补三线锚 |
| A-F6 | 按钮名实不符（文案级） | Mechanical | C7 brief 执行时对齐（不入 plan 正文） |
| A-O1 | 树内 C4 未落（lib.rs:279 todo!()） | 观察项 | C4 in flight 属实，非缺陷 |

仓库实证对照 Q4-a/c/d/e/f 各锚 PASS（identity 判例/relay-offer 路由/C7 占位与挂点/TODO 行 29·30 与 UI-17/CI 门镜像核）。修复分级：全部结构级改动落在未执行任务面（C5-C8 契约微调+新 C9/C10），已执行任务零返工；C4 in-flight 工作不受影响（measure_relay_loop 收 RelayLeg 注入形状未变，取票步属 C6 域）。

总结：architect 席发现 6+1 观察（Mechanical 4/重开裁定 1/单元内补全 1/文案 1）；汇总裁定全落 plan；plan 版本再冻结。

<!-- CROSS-PLAN REVIEW DECISION LOG（用户指令：跨 plan+现状复审，2026-10-04） -->
## 审查决策审计（跨 plan architect 复审汇总裁定）

| ID | 严重度 | 裁定 | 处置 |
|---|---|---|---|
| C-1 | High | 采纳——计量断头实证链完整（LookupSIDMap→GetParties 双跳 404+朴素修法占幂等槽陷阱） | 新任务 C9B（计量设计钉死：新表+sid_map+独立 'checkup' 幂等槽+月账归 requester）；C9 审查门 B 项与本结论合流 |
| C-2 | Medium | 采纳 | LayerCReport.relay_loop Option 化（契约行+进度派行改）；C4 in-flight 已 SendMessage 修订；C8 补部署顺序注记 |
| C-3 | Medium | User Challenge 折叠处理（blanket 授权+可逆一行改）：默认 **0.2.3→0.3.0**（CheckupScreen 解封=大功能面，判例 7efb049 跳 minor），C8 执行 bump+发布说明；**用户一句话可改**——终局汇报置顶项 | C8 步骤 |
| A-1 | Medium | 采纳 | 契约矩阵新增「档位映射」行（fast=单向 10s 无环回无冷却/deep=双向 30s+环回+冷却；50MB 阈值归 C7 缺省勾选）；C4 SendMessage 同步 |
| A-2 | Medium | 采纳 | 挂起项补 FR-9.10 建链消费面（触发=PathController 批）+C8 成文裁定 |
| E-1 | Medium | 采纳 | C8 补 AC-16 翻案步（ac-16 探针+registry status 翻转） |
| F-1 | Medium | 采纳 | C7 增 transferring 态置灰（主防线 UI；引擎侧不加新变体） |
| A-3/A-4/A-5/C-5/D-1/D-2 | Low | 全采纳 | A-3 并入 R4 挂起项；A-4/A-5 钉 C7 步骤；C-5 归 C8（relay-limits.md）；D-1 resume-note 即时更新；D-2 收口清单补三行 |
| B 主面/C④/D wave/E 主面 | — | 零发现核实（testutil/cframe/cache_gov 三交互逐项过；CI glob 自动收编新 crate；wave 触发器有主；KI/TODO 主面净） | — |

总结：跨 plan 复审 14 发现（H1/M6/L7）全裁定落地：新任务 C9B、契约三处修订、C7/C8 步骤扩、挂起项 +3、resume-note 更新；C-3 版本裁定待用户终局一句话确认（默认 0.3.0 不阻塞）。

