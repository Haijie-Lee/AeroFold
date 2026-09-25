# U-M2-05 Plan — QUIC 打洞 fast-path（短窗竞速 + 中继回退）

> 单元：aerofold-m2 / U-M2-05（program 文件=.campaign/program/aerofold-m2.yaml——litmus P5 勘误：本 plan 初稿曾用「program.yaml」简称，全文以本路径为准；gate 锚=.campaign/evidence/m2/u05-quic-punch.md 与该文件 U-M2-05 块 gate 行逐字一致）。
> goal-drift 对照基准=.caliber/exec/2026-09-25-u-m2-05-quic-punch/stage1-alignment.md（deep-probe 对齐快照，双轨收敛产物）。
> 引擎路由=coding-forge（代码主导+git）；预分配表免产（coding-forge 自带角色分配）。

## §0 对齐快照（五段；源=stage1-alignment.md，此处为执行版浓缩）

### 目标重推

在已交付会合面（WS candidates 交换+Trickle、relay-offer 票对、stunobs、NAT 分类探针）之上，为 Rust 端交付 QUIC 打洞 fast-path：**中继先行**（数据面立即可用，零回归由构造保证），后台对候选集并行 UDP 打洞，打通则在同一 socket 上建 QUIC 连接（ALPN=aerofold/1，E2E=自签证书+SPKI 指纹钉扎），经**停顿点冻结晋升**换路；未打通或劣化则无损回落中继。一句话：**直连能通就快，通不了就和中继现在一样**。

### 道层条款（价值排序/不可妥协项/失败的形状）

- 价值排序：①中继路径零回归 ②不引入数据面挂死/重复投递 ③直连吞吐收益（C5 服务端占比≤15%）④建链时延。
- 不可妥协项：E2E 不降级（QUIC TLS1.3 或回落中继 Noise，禁发明明文模式）；Rust 依赖唯一钉版口=根 Cargo.toml [workspace.dependencies]；Go 零改动+零新增依赖（G2）；G4 脱敏（票/sid 前 8 口径）；契约变更=向量双吃——**本单元零 wire 契约变更→零向量变更**（打洞前导与指纹交换均为端间 E2E 字节，不经服务端；此为该约定在本单元的显式空集口径）。
- 失败的形状：最恶劣=打洞半通致挂死、晋升竞态致重复投递；其次=短窗超时拖慢全部会话；再次=假通（连上但身份未验证）。

### 开放决策点+方案选定记录

- 双轨收敛：主轨 B（打洞先行 wait 变体）vs 挑战案 A（中继先行+冻结晋升）→ **选定 A，两步落地**（B 形态骨架→冻结晋升层；晋升层故障注入矩阵不达标→以 B 形态出货，降级出货判据）。对照表 12 行全文见 stage1-alignment.md。
- 分歧 2 裁定：指纹/FPX 走既有 Noise-E2E 中继字节流头部（**零契约变更、Go 零改动**）；FREEZE/ACK 走已建立的 QUIC 路径。
- 技术钉扎：quinn 0.11（default-features=false + ring，防 aws-lc-rs 经 feature unification 混入）+ rcgen 0.13（ring）；身份=双端 ephemeral 自签，信任锚=票对/sid 信道（与 Noise_XX 严格等价）；host=QUIC server / guest=QUIC client；prflx 源地址学习；keep_alive=12s / idle_timeout=30s（FR-8.17 双阈值）。

### 挂起项（带触发器）

| 项 | 触发器 |
|---|---|
| 阶段3 择优评分（score=f(吞吐,RTT,relay_penalty)） | U-M2-07 三网矩阵 |
| 阶段4 持续校正（FR-8.6 动态切换；NFR-2.10 每 5s 采样，gate-P3①）与回切（FR-10.6 低占空比重探） | 传输层（offset 续传）落地单元；或直连劣化实测出现 |
| QoS 端口轮换 30-45s | QoS 限速实测命中（会话时长<限速判定窗；或「映射>1min」限速证据到位） |
| TCP 打洞 P3 | UDP 出站被拦截实测出现（企业/校园场景数据） |
| nat_type 门控 punch | 短窗失败率实测>30% |
| IPv6 专项（候选含 v6 照发，C6 机会性） | 双端 v6 可入站实测 |
| FPX 前缀消费偏移对面（应用数据面帧序衔接） | U-M2-08 数据面接入（R2 配对面） |
| 冻结晋升 guest→host 方向单向防护（终审 Minor①：晋升窗口内 guest 写经 relay 滞留面） | U-M2-08 双向流数据面接入前经勘误补 guest 侧写冻结/双向计数（契约级变更，本单元不改码） |
| QUIC 0-RTT / 多 stream | 传输层提出多流需求 |
| m2relay 实链全整合（quicprobe 走真实 rendezvous 取候选） | U-M2-08 真链路集成 |
| 公网 punch/STUN 补证 | SG 3478/3479/udp 放行（连续第三单元；已向用户提示） |
| 真实 NAT 互打（双网双机） | 第二台可协调设备/网络可用 |

### 前提清单

1. quinn 0.11+rcgen 0.13 可经钉版口引入且 provider 收敛于 ring（T0 首跑验证，R1）。
2. 指纹经 E2E 中继信道头部（FPX）交换——本单元内 controller 独占中继连接头部字节；应用数据面接入时由 PathController 暴露已消费偏移（R2 挂起）。
3. 回退=既有 reattach 语义（中继连接在 QuicActive 期间因保活判死失效属预期，重挂恢复）。
4. 打洞调度用「收到对端候选即起爆+对称节奏」，双端无需时钟同步。
5. srflx 候选来源本单元=外部注入（quicprobe CLI）；自有 stunobs 公网链路属 SG 挂起项。
6. loopback/容器矩阵可验收状态机与传输语义本体；真实 NAT 语义挂起补证（R5）。

## Global Constraints

- 本 plan 唯一权威；与 stage1-alignment.md 冲突时以本文件为准（偏差记 §8 勘误）。
- G2：Go 零改动零新增依赖——`git diff --stat main -- server/` 必须为空。
- G4：票据/sid（>8 hex）/证书私钥不入日志、不入 git、不入证据；指纹（公钥哈希）可记录。
- G7（Rust 版）：`cargo test --workspace` 全绿 + 既有 crates（transport/transport-relay/wire）零源码改动（新增 crate 不改既有）。
- 钉版纪律：quinn/rcgen 只写根 Cargo.toml [workspace.dependencies]，crate 侧 `workspace = true`；钉版出处回填 docs/architecture/wire-contract-relay.md 附录 A.1。
- 断言 FAIL 分诊协议：任一验证期望 FAIL → 先逐行复核期望值推导，再裁定改实现或改断言；改断言必须留痕并附分解（防执行者擅自改期望）。
- commit 时点：每任务验证通过后立即 commit 再进下一任务（coding-forge TDD 节奏）。
- 锚定方式：一律文本锚/代码块边界，禁绝对行号。
- 负向断言对称：「该消失的必消失」（grep→0）与「不该动的另一侧」（diff→空）成对出现。

## Review Focus（spec 隐含但最易伤真实用户的失效模式 ≤5）

1. **半通挂死**（单侧收到 PUNCH 另一侧没通）→ 双向确认（PUNCH+PUNCH_ACK nonce 回显）+握手截止窗+任一步超时回中继，钉 T2/T3 测试。
2. **晋升重复投递**（双路径拼接）→ FREEZE 字节计数连续性测试（V4：切换前后应用字节无重无失），钉 T3。
3. **provider 污染**（aws-lc-rs 混入 Windows 构建炸）→ V1 负向断言 `cargo tree | grep -c aws-lc-rs` =0，钉 T0。
4. **FPX 头部字节消费顺序**（应用数据面未来接入时读错偏移）→ controller 暴露已消费偏移+V4 断言，钉 T3/R2。
5. **Go 面静默回归**（新 crate 误触既有 crate 或 server）→ **V7 四空 diff 断言**（server/ stat、go.mod/go.sum stat、三既有 crates name-only、tools/ status 过滤），钉 T6。

## 契约矩阵（跨任务唯一真源；任务 Interfaces 块与此逐字一致）

> 伪码声明：`Duration = 3s` 类写法为伪码，落码=`Duration::from_secs(3)`；`Wire = Packet(..)|Ack(..)` 为 enum 伪码——除注明伪码处外，签名/字段/常量名逐字照抄。

### 新 crate `crates/aerofold-transport-quic/`（成员=crates/*，自动入 workspace）

```rust
// identity.rs —— 身份与指纹
pub const ALPN: &str = "aerofold/1";
pub const SERVER_NAME: &str = "aerofold";   // connect(addr, ·) 的 server_name 占位（SNI 不参与验证；quinn 0.11 端点级不可配——R8 勘误④）
pub struct Identity { /* cert_der: CertificateDer<'static>, key_der: PrivateKeyDer<'static>, fp: [u8; 32] */ }
impl Identity {
    pub fn generate() -> Result<Self, TransportError>;   // rcgen ephemeral 自签，ECDSA P-256
    pub fn fingerprint(&self) -> [u8; 32];               // SHA-256(end-entity cert DER)
}
// pin 校验器：实现 rustls::client::danger::ServerCertVerifier——
// 比对 SHA-256(peer cert DER) == expected，命中即通过；不验链、不验名（信任锚=FPX 信道，前提 2）。
pub fn pin_verifier(expected: [u8; 32]) -> Arc<dyn ServerCertVerifier>;

// punch.rs —— 打洞（端间 E2E，不经服务端）
pub enum Role { Host = 0, Guest = 1 }   // 新 crate 内定义（与 relay jwt Role 语义对齐，非复用——relay 侧 pub(crate)）
pub enum PunchError { Timeout, Candidates, Malformed }   // Timeout=window 尽；Candidates=peers 全 Err/空；Malformed=decode 长度/魔数/截断（litmus P11）
pub const PUNCH_MAGIC: [u8; 4] = *b"AFP1";
// 线字节序（litmus P12）：魔数(4B)在最前，其后 tag(16B)、role(1B u8)、nonce(8B u64BE)；ACK=同序后接 echo(8B u64BE)。
pub struct PunchPacket { pub tag: [u8; 16], pub role: Role, pub nonce: u64 }        // 线格式 29B
pub struct PunchAck    { pub tag: [u8; 16], pub role: Role, pub nonce: u64, pub echo: u64 } // 37B
pub fn demux_tag(sid: &str) -> [u8; 16];   // SHA256(b"aerofold-punch-v1" || sid)[0..16]
pub fn encode_packet(p: &PunchPacket) -> [u8; 29];
pub fn encode_ack(p: &PunchAck) -> [u8; 37];
pub fn decode(buf: &[u8]) -> Result<Wire, PunchError>;  // Wire = Packet(PunchPacket)|Ack(PunchAck)|Err 长度/魔数/截断
pub struct RaceResult { pub socket: std::net::UdpSocket, pub confirmed_addr: SocketAddr }
pub async fn race(sock: tokio::net::UdpSocket, tag: [u8;16], role: Role,
                  peers: &[SocketAddr], window: Duration) -> Result<RaceResult, PunchError>;
// race 纪律：send_to/recv_from 判源（禁 connect 形态——OS 层过滤异源回包，learnings docs/learnings/2026-09-25-u-m2-04-udp-env-traps-and-anchor-drift.md §1）；
// 节奏=每轮对全部 peer 各发 8 包（100ms 间隔），轮间隔 500ms 自**轮首包**起算（litmus P13）；
// 非本 tag/畸形包**静默丢弃**（不中断 race，litmus P13）；
// 收到 PUNCH→向**源地址**回 PUNCH_ACK（prflx 学习）；
// 收到 PUNCH_ACK→confirmed_addr=源地址，race 返回（socket 原样交出，NAT 映射不换）；window 尽→Err(Timeout)。
// 确认后宽限（T3 勘误③）：确认后继续 drain 并对 PUNCH 回 ACK 至 CONFIRM_GRACE=300ms——否则对端
// PUNCH 滞留本端 socket 缓冲无人应答=必然半通（双端背靠背起 race 实证）。

// controller.rs —— PathController（实现 TransportConn，见下）
pub const PUNCH_WINDOW: Duration = Duration::from_secs(3);        // SRS（docs/AeroFold-需求规格与技术架构方案.md）§4.1.3 阶段2 预算（plan 裁定常量）
pub const HANDSHAKE_WINDOW: Duration = Duration::from_secs(5);
pub const FPX_DEADLINE: Duration = Duration::from_secs(5);
pub const FREEZE_ACK_TIMEOUT: Duration = Duration::from_secs(2);
pub const QUIC_KEEP_ALIVE: Duration = Duration::from_secs(12);    // FR-8.17 双阈值模式落点；12s=stage1 借鉴值（SRS 探测周期为 15s，此处非其数值，gate-F1）
pub const QUIC_IDLE_TIMEOUT: Duration = Duration::from_secs(30);  // FR-8.17 判死阈值（SRS 30s 判死窗口逐字）
pub struct PathControllerOpts { pub sid: String, pub role: Role, pub peers: Vec<SocketAddr> }
pub enum PathEvent { PunchConfirmed(SocketAddr), Promoted, FellBack(&'static str), RelayOnly(&'static str) }
impl PathController {
    // relay=既有中继连接（调用方先 connect 好）；FPX 互发后启动后台 race；
    // 成功→同 socket 起 QUIC（host=server accept_bi / guest=client open_bi），握手裹 HANDSHAKE_WINDOW
    // 超时（超时→FellBack("handshake")）→pin 验→冻结晋升；全程经 events 通道上报，永不 panic。
    pub async fn start(relay: Box<dyn TransportConn + Send>, opts: PathControllerOpts)
        -> (Box<PathController>, mpsc::UnboundedReceiver<PathEvent>);   // + Send=T3 勘误①（spawn 持句柄须 Send）
    pub fn consumed_relay_prefix(&self) -> u64;   // FPX 已消费的中继流前缀字节数（恒=39，见 FPX 帧定义）
}
// PathController 实现 TransportConn（AsyncRead+AsyncWrite+stats）：
// 写路径=路由到 active conn（中继或 QUIC 单流）；读路径=active conn 读出直通。
// **计数域（R1-F5 修正）**：controller 在自身读写端点**自计数应用字节**（跨路径累计、跨路径同域）；
// stats() 返回自计数值；FREEZE last_seq=自计数 bytes_out。
// 禁用 relay 的 ConnStats 作冻结计数依据——其为**密文域**（含 Noise tag，transport lib.rs ConnStats
// 文档明文），与 QUIC 流应用字节不同域，跨路径比对必错。
// QUIC 流分配：stream 0=数据流（AsyncRead/AsyncWrite 暴露面）；stream 1=控制流（FREEZE/ACK 专用）。
// 换路（晋升/回退/弃晋升）时须唤醒挂起在旧 active 上的全部 pending 读写（path_wakers，R3 勘误②配套）。

// FPX —— 指纹交换帧（走既有 Noise-E2E 中继字节流头部；端间各发各收恰一帧）
// 线格式 39B：magic "AFFP1"(5B) + u16BE payload_len(=32) + fp(32B)。
// 时序（R3-F1：禁先读后写——双端对称先读=互等死锁）：**先写本端 39B（小帧写入即缓冲不阻塞）、
// 再读对端 39B**；FPX_DEADLINE 内未齐→RelayOnly("fpx")，punch 不启动。
// consumed_relay_prefix 落码口径（T3 勘误⑧）：FPX 阶段收束（成败均计）后恒返回 39（协议预算
// 固定 39B，RelayOnly 后无后续消费者）；FPX 阶段收束前返回 0。

// conn.rs（litmus P9 补：QuicConn 构造形态）——
pub struct QuicConn { /* conn: quinn::Connection, send: quinn::SendStream, recv: quinn::RecvStream, bytes_in/bytes_out: AtomicU64 */ }
// 注：矩阵原记 "in/out: AtomicU64"，落码改 bytes_in/bytes_out——in 为 Rust 关键字（R8 勘误⑥）。
pub async fn accept_or_open(conn: quinn::Connection, is_client: bool) -> Result<QuicConn, TransportError>;
// is_client=true→conn.open_bi()（流索引 0）；false→conn.accept_bi()；构造即完成流建立，QuicConn 的
// AsyncRead/AsyncWrite 直通 recv/send 并更新自计数（计数域=stream 0 应用字节，litmus P9）。
// 1B 流公告字节（T3 勘误④）：quinn 0.11.12 远端流仅首帧到达后对 accept 就绪（open_bi 不公告）——
// client 构造期在流上写出 1B、server 构造期消费之，实现「构造即完成流建立」；协议字节不入计数域。
// pin_verifier 辅助面（litmus P10）：verify_tls12/13_signature 走 ring 原语透传；
// supported_verify_schemes 返回 rustls ring 默认集（含 ECDSA_P256_SHA256）；ClientConfig 构建=
// rustls ring provider builder（与根表 rustls ring feature 单源，litmus P10）。

// freeze.rs —— 冻结晋升（走 QUIC 控制流 stream 1；数据流 stream 0 承载应用字节）
pub const FREEZE: u8 = 0x01;  pub const FREEZE_ACK: u8 = 0x02;   // 线格式 9B：1B type + u64BE count（count=stream 0 应用字节自计数）
// 编解码面（T3 勘误⑦，litmus P18 T4 导入复用）：pub struct FreezeFrame{kind,count}；
// pub fn encode_frame(&FreezeFrame)->[u8;9]；pub fn decode_frame(&[u8])->Result<FreezeFrame,Malformed>
// （长度恰 9B 且 type∈{FREEZE,FREEZE_ACK}）；pub const FRAME_LEN=9；pub fn counts_match(u64,u64)->bool。
// 晋升发起方选举（R2-F-R2A-2）：**host 恒为发起方，guest 只 ACK**（角色确定性=无发起竞态）；
// **跨流同步屏障（litmus P14——QUIC 跨流无顺序保证）**：guest 收 FREEZE(count) 时若自计 bytes_in < count，
// **先等 stream 0 读齐至 count（总窗受 FREEZE_ACK_TIMEOUT 约束）再比对**；读齐后一致→ACK；超时或
// 不符→弃晋升（回 ACK 错误帧可选，简化=静默不回，host FREEZE_ACK_TIMEOUT 内未收 ACK 即弃）。
// 晋升序：host 停写（Frozen 期间写调用**阻塞**——backpressure，litmus P15）→发 FREEZE(last_seq)→
// guest drain-to-count+比对→ACK(echo)→host 收 ACK 计数一致→双方原子换 active→中继 conn 关闭；
// ACK 超时/计数不符/冻结期 QUIC 死→弃晋升（QUIC 关闭，留在中继）。
// FPX/绑定补充（litmus P16）：controller punch socket 绑定 0.0.0.0:0（Opts 无 bind 字段=钉死默认）；
// FPX 错魔数/半帧**视同超时**（RelayOnly("fpx")）。

// wire 线格式小端/大端约定：全部大端 BE；Role 编码 0=host 1=guest（与 relay-offer role 语义一致）。
```

### 复用（零改动消费，禁修改）

- `aerofold_transport::{TransportConn, ConnStats, TransportError}`（crates/aerofold-transport/src/lib.rs `trait TransportConn` 定义段——RPITIT Transport 工厂不适用本单元：QUIC 侧自建工厂，只对上交 `Box<dyn TransportConn>`）。
- `aerofold_transport_relay` reattach 语义（crates/aerofold-transport-relay/src/reattach.rs——回退重挂由调用方消费 PathEvent::FellBack 后执行，本单元 controller 只发事件不持有重试循环）。

### 依赖钉扎（T0 落根 Cargo.toml [workspace.dependencies]；版本=cargo update 解析后回填实测）

```toml
quinn = { version = "0.11", default-features = false, features = ["rustls", "ring", "runtime-tokio", "log"] }
rcgen = { version = "0.13", default-features = false, features = ["ring", "pem"] }
ring  = { version = "0.17", default-features = false }   # R1-F2：T1 直用 ring SHA-256，根表须有条目（0.17=当前生态主流线，解析后回填实测）
```

（若解析器对上述 feature 组合报错 → T0 停下按 R1 处置，禁自行换 provider。）

## §3 运行上下文

- cargo 命令 cwd=仓库根（workspace 单源）；Go 命令 cwd=server/ 且 `export GOCACHE=F:/workspaces/AeroFold/.gotmp/.gocache`。
- cargo 依赖解析=crates.io 直连（本机无 ~/.cargo/config.toml，附录 A.1 实证「未写 rsproxy 镜像」——rsproxy 仅 ECS docker 实链形态用，R1-F9）；下载失败→查网络重试，禁改源。
- 文档/向量路径 cwd=仓库根。gate 证据路径=.campaign/evidence/m2/u05-quic-punch.md（与 .campaign/program/aerofold-m2.yaml U-M2-05 块 gate 行逐字一致）。
- CI 现状：server-ci.yml 为 Go-only；本单元 Rust 面以本地 cargo+实链验证为准（U-M2-02 先例），分支仍 workflow_dispatch 跑 Go CI 证零回归。

## §4 任务块

### T0 — 钉扎+契约单页+构建卫生

技能消费: systematic-debugging（R1 处置与断言分诊触发时）

画像: 性质=配置; 难度=机械; 领域词=[Cargo workspace 钉版, 构建卫生, 契约单页]

步骤：
1. 根 Cargo.toml [workspace.dependencies] 追加上述 quinn/rcgen/ring 三行（含钉版注释行：出处=本 plan §契约矩阵+附录 A.1 回填；**ring 是新追加——根表现无此条目**）；crates/aerofold-transport-quic/Cargo.toml 建壳（name/edition 2021/publish=false + `quinn.workspace = true`、`rcgen.workspace = true`、`rustls.workspace = true`、`ring.workspace = true`、`tokio.workspace = true`、`aerofold-transport = { path = "../aerofold-transport" }`（内部 crate 用 path 形态——照 transport-relay 先例，workspace.dependencies 表不收内部 crate））；lib.rs 仅模块声明骨架：声明 `pub mod identity; pub mod conn; pub mod punch; pub mod controller; pub mod freeze; pub mod testutil;` 并**同建六个空 .rs 文件随壳提交**（cargo build 即绿——litmus P3）。
2. 跑 `cargo build -p aerofold-transport-quic` 触发解析（单一路径，litmus P4；`cargo update -p` 仅在事后需刷新 patch 版本时用）→ 把解析出的精确版本回填：Cargo.toml 注释行 + docs/architecture/wire-contract-relay.md 附录 A.1 追加三行（quinn/rcgen/ring，格式照既有行）。
3. **R1 首跑验证**：`cargo tree | grep -c aws-lc-rs || true` 期望 0；`cargo tree -p aerofold-transport-quic | grep -c quinn` 期望 ≥1。前者非 0 → 停，按 R1 处置（调 feature 组合重试一次；再失败升级编排者）。
4. .gitignore 追加一行 `tools/*/target/`（U-M2-05 选材发现：tools 下 Rust 构建产物未忽略）。
5. 写 docs/architecture/p2p-direct-path.md（域真相单页 ≤80 行）：目标重推/状态机六态序列（RelayActive→Racing→QuicVerifying→Frozen→QuicActive→FallingBack；QuicVerifying=QUIC 握手+pin 验进行中，超时转 FallingBack）/常量表（本 plan 契约矩阵**六**个 Duration 常量逐字，**含 QUIC_KEEP_ALIVE 注释的 FR-8.17 口径同步**）/线格式四节（**PUNCH、PUNCH_ACK、FPX、FREEZE**——照契约矩阵逐字）/信任模型（票对/sid 锚+pin 验证，与 Noise_XX 等价论证一句）/范围与挂起（照 §0 挂起表，含 FPX 前缀行）。

验证期望：
- `grep -c "^quinn" Cargo.toml` = 1；`grep -c "^rcgen" Cargo.toml` = 1；`grep -c "^ring " Cargo.toml` = 1（行首锚定，注释行不命中）；`cargo tree | grep -c aws-lc-rs || true` = 0（grep -c 零命中 exit 1，须 `|| true` 兜住再断言 0）。
- 附录 A.1 回填逐名断言（litmus P8）：`sed -n "/附录 A.1/,$p" docs/architecture/wire-contract-relay.md | grep -c quinn` ≥1、同法 rcgen ≥1、ring ≥1（三行各自在场，防漏 ring 行）；`grep -c "tools/\*/target" .gitignore` = 1。
- `test -f docs/architecture/p2p-direct-path.md` && `grep -c "aerofold/1" docs/architecture/p2p-direct-path.md` ≥ 1。
- `git diff --stat main -- server/` 输出为空。
- `cargo build -p aerofold-transport-quic` 成功（exit 0）。

### T1 — 身份与 QUIC 工厂

技能消费: [test-driven-development, systematic-debugging（断言失败分诊）]

画像: 性质=新增; 难度=集成; 领域词=[quinn, rustls ring provider, 自签证书, 指纹钉扎, RPITIT 契约]

步骤（TDD：先红后绿）：
1. identity.rs 按 §契约矩阵实现（Identity::generate/pin_verifier/fingerprint）。
2. conn.rs：`QuicConn` 包装 `quinn::Connection` 的单条双向流（open_bi 对 client / accept_bi 对 server 各一条，本单元约定流索引 0）→ 实现 AsyncRead+AsyncWrite+stats（计数域=该流应用字节）。工厂 `endpoint_from_socket(sock: std::net::UdpSocket, is_server: bool, expected_fp: [u8;32], identity: &Identity) -> Result<quinn::Endpoint, TransportError>`：TransportConfig 设 keep_alive_interval(12s)/max_idle_timeout(30s)（quinn 0.11.12 实名——plan 伪码 keep_alive/idle_timeout 经 R8 勘误①②落码）；服务端 rustls::ServerConfig.with_single_cert + **alpn_protocols 声明 ALPN（服务端同须声明，漏设=握手 NoApplicationProtocol，R3-F3；quinn with_single_cert 无 ALPN 挂点，经 QuicServerConfig::try_from+with_crypto 装配——R8 勘误③）**；客户端 rustls ClientConfig+pin_verifier+ALPN(aerofold/1)+server_name 用 "aerofold"（SNI 不参与验证；server_name 在 connect(addr, SERVER_NAME) 传入——R8 勘误④）。
3. 具名测试（≥7）：identity_generate_fingerprint_len（fp 全 32B 非全零）、pin_verifier_accepts_match、pin_verifier_rejects_mismatch（负向）、quic_conn_echo_loopback（本机 Endpoint 对拨，1KiB 回显）、quic_conn_stats_counting（echo 后 bytes_in/out==1024）、quic_idle_config_set（TransportConfig 取值断言或构造不 panic）、handshake_rejects_wrong_fp（对端用不同 Identity 服务端→客户端握手 Err）。

验证期望：`cargo test -p aerofold-transport-quic --lib 2>&1 | grep -c "test result: ok"` = 1（单 lib target 一行 ok）；`cargo test -p aerofold-transport-quic --lib -- --list 2>/dev/null | grep -c "identity::"` ≥ 3 且 `grep -c "conn::"` ≥ 4（具名测试按模块天然分布：identity 3 + conn 4）；`cargo test --workspace` 既有三 crate 用例零红。

### T2 — punch 模块

技能消费: [test-driven-development, systematic-debugging（断言失败分诊）]

画像: 性质=新增; 难度=集成; 领域词=[UDP 打洞, prflx 学习, 竞速窗口, 禁 connect 形态]

步骤（TDD）：
1. punch.rs 按 §契约矩阵实现 codec（encode/decode）+ race（节奏/双确认/prflx/早失败：peers 全 Err 即提前 Err(Candidates)，window 尽 Err(Timeout)）。
2. 具名测试（≥8）：codec_roundtrip_packet、codec_roundtrip_ack、codec_rejects_short（<29B 负向）、codec_rejects_bad_magic（负向）、race_loopback_success（本机双 socket 互发，断言 confirmed_addr==对端真实源地址且耗时 < window）、race_prflx_learns_source（对端从第三地址回 ACK→confirmed_addr=第三地址）、race_timeout_window（无对端→Err(Timeout) 且耗时 ≥ window-100ms）、race_early_fail_zero_peers（peers 空→立即 Err）。
3. race 实现内禁用 `connect()`：评审锚=代码中 tokio UdpSocket 仅 send_to/recv_from（grep 断言见验证期望）。

验证期望：`cargo test -p aerofold-transport-quic --lib 2>&1 | grep -c "test result: ok"` = 1 且 `--list | grep -c "punch::"` ≥ 8（具名用例在场）；`grep -c "\.connect(" crates/aerofold-transport-quic/src/punch.rs || true` = 0（同 T0 兜底口径）。

### T3 — PathController（方案 A 两步落地的主体）

技能消费: [test-driven-development, systematic-debugging（竞态类缺陷 ≥3 次修复失败即质疑架构升级）]

画像: 性质=新增; 难度=判断; 领域词=[状态机, 冻结晋升, 字节计数连续性, 无损回落, 竞态]

步骤（TDD；两步落地：先 B 形态可验（RelayActive+Racing+回退），再 Frozen/QuicActive/FallingBack）：
1. controller.rs：状态机按 §契约矩阵；FPX（中继流头部，帧格式=契约矩阵 FPX 节逐字 39B；FPX_DEADLINE 内未齐→PathEvent::RelayOnly("fpx") 且 punch 不启动，中继连接继续可用——consumed_relay_prefix() 断言恒=39）；race 成功→同 socket 起 QUIC（host accept_bi / guest open_bi，**握手裹 HANDSHAKE_WINDOW 超时，超时→FellBack("handshake")**）→冻结晋升（FREEZE/ACK 经 QUIC stream 1 控制流，FREEZE_ACK_TIMEOUT，count=stream 0 应用字节自计数）→Promoted；QUIC 死亡/写错→FellBack(reason)（调用方按 reattach 语义重挂；controller 内部把 active 换回 relay 句柄，若 relay 已死则事件通知后由调用方重建——本单元测试用内存双工通道模拟 relay，不引真实 WS）。
2. 具名测试（≥12）：controller_relay_only_when_punch_never（peers 不可达→3s 后仍可读写=中继直通，且写路径字节零丢失）、controller_fpx_timeout_disables（对端不发 FPX→RelayOnly+consumed_relay_prefix()=39）、controller_promotion_happy_path（写 K=65536B 后晋升，再写 M=65536B；对端聚合读出恰 K+M=131072 字节逐字节相等——零重零失）、controller_freeze_abort_count_mismatch（ACK 回错计数→弃晋升，中继继续）、controller_freeze_ack_timeout（对端不应 ACK→2s 后弃晋升）、controller_freeze_quic_death（**冻结窗口内**杀 QUIC conn→弃晋升回中继，litmus P17）、controller_handshake_timeout（race 通但对端握手不应答→HANDSHAKE_WINDOW 内 FellBack("handshake")，中继继续）、controller_fallback_on_quic_kill（晋升后杀 QUIC conn→FellBack+后续字节经中继续走）、controller_stats_cross_path（晋升前后自计数连续累计不归零，且与写入字节数恰等）、controller_consumed_prefix_reported、controller_double_switch_no_dup（晋升与回退背靠背×3，总字节仍恰等）、controller_no_panic_on_drop（中途 drop controller 无 panic/无悬挂写）。
3. 全部测试用 tokio::test + 内存 relay 通道（`tokio::io::duplex`）+本机 UDP，禁止真实网络依赖。**duplex 适配器=crate 内 `pub mod testutil`（litmus P21）**：DuplexStream→TransportConn 适配器（stats() 自计数应用字节，与 controller 计数域口径一致——R1-F5/F17）放库内 pub 模块（供 T4 selftest 跨 crate 消费，模块文档注记「测试/探针专用」）。

验证期望：`cargo test -p aerofold-transport-quic --lib 2>&1 | grep -c "test result: ok"` = 1（单 lib target 一行 ok）；`cargo test -p aerofold-transport-quic --lib -- --list 2>/dev/null | grep -c "controller::"` ≥ 12（具名用例在场）。

### T4 — quicprobe 探针

技能消费: systematic-debugging（build/JSON 断言失败分诊）

画像: 性质=新增; 难度=集成; 领域词=[探针工具, 独立 crate, JSONL 出口]

步骤：
1. tools/quicprobe/（独立 crate，不挂 workspace——照 tools/pairprobe/Cargo.toml 先例：`[workspace]` 空表守卫+钉版注释）。依赖与来源分工：quinn/rcgen/rustls/ring/tokio 版本**照抄根 Cargo.toml [workspace.dependencies] 解析后实际版本**；**quinn/rcgen/rustls/ring 四件必须整行照抄（含 default-features=false 与 features 集，rcgen 根表 default-features=false+["ring","pem"] 照抄后无歧义；tokio 仅 version 照抄），仅把 version 换成解析后精确值——禁只抄版本号**（独立 workspace 不跨 feature unification，defaults 会拉 aws-lc-rs 撞 R1 同款炸点，R2-F-R2A-1）；clap(derive)/serde_json(preserve_order)/anyhow **照抄 tools/pairprobe/Cargo.toml 的钉版**（此三件不在根表，R1-F15）；另加 `aerofold-transport-quic = { path = "../../crates/aerofold-transport-quic" }`（path 依赖，版本天然同步）。
2. 两个场景：`selftest`（单进程：内存 relay+本机 UDP 全链：FPX→race→QUIC→晋升→写读→杀 QUIC→回退，逐事件打印）；`pair`（双进程直注候选：`--role host|guest --sid S --peers ip:port[,…] --listen ip:port`——同 sid/tag 配对，跳过 FPX 直接 race+QUIC+**双向各写读 1MiB（host→guest 先、guest→host 后；JSON bytes=双场合计；guest 的 promoted=FREEZE/ACK 完成即置位，litmus P20）**；FREEZE/ACK 编解码与计数比较逻辑**从 aerofold-transport-quic::freeze 导入复用，探针内零复制实现（litmus P18）**；**pair 模式的晋升形态唯一定义（R3-F2）：QUIC stream 1 走与 PathController 相同的 FREEZE/ACK 冻结序（host 恒发起；无 relay 可关，跳过中继关闭步），ACK 完成即记 Promoted（JSON promoted=true）——--kill-after/--kill-before-promote 两旗标在 pair 模式同样可用**）。回退触发两旗标：`--kill-after Ns`（**计时起点=Promoted 事件**，R1-F10）与 `--kill-before-promote`（事件旗标：**落在 guest 侧——实现语义=QUIC 握手完成后即刻杀 conn**（此窗口内 host 尚未发 FREEZE；若 FREEZE 恰已到则该轮记 no-op 并重跑，litmus P19）；host 恒为发起方不收 FREEZE，该旗标落 host 侧永不触发，R2-F-R2A-2）。出口=末行单行 JSON：`{"scenario":…,"promoted":true|false,"fallback":…,"bytes":N,"events":[…]}`。

验证期望：`cargo run --manifest-path tools/quicprobe/Cargo.toml -- selftest`，exit 0 且末行 JSON 含 `"promoted":true` 与 `"fallback":true`（先晋升后回退两段都跑到）；`cargo build --manifest-path tools/quicprobe/Cargo.toml --release` exit 0；`cargo tree --manifest-path tools/quicprobe/Cargo.toml | grep -c aws-lc-rs || true` = 0（**tools 侧独立 workspace 不被 V1 根表断言覆盖，此处为独立负向锚，R2-F-R2A-1**）。

### T5 — 实链验证矩阵

技能消费: systematic-debugging（故障注入归因「同形重复=确定性缺陷」）

画像: 性质=操作; 难度=集成; 领域词=[本机/容器矩阵（不部署 ECS）, 降级口径, 回滚先行, 强度验收]

步骤（操作类：先侦察→保留件→逐步验证→回滚路径）：
1. 场景 A（本机 loopback 双进程）：build release 后两终端跑 pair（role host/guest，peers 互指 127.0.0.1 端口），双向 1MiB + kill-after 回退。实录行脱敏（规程见 T6/V7）入证据。
2. 场景 B（本机跨地址双进程）：两进程分别绑 127.0.0.2 与 127.0.0.1（Windows loopback 整段 /8 可绑，R1-F4——不依赖 docker/跨平台二进制），peers 互指对侧地址；跑基础 pair+`--kill-after 1s` 一档×3 轮（litmus P24），实录同上。docker 双容器为**可选加分项**（本机 docker 可用时 rust:1-bookworm 容器内构建 linux 产物再跑；不可用不阻塞，零降级声明的义务——loopback 已覆盖地址形态差异）。
3. 场景 C（真实 NAT）与公网 STUN：挂起补证（§0 挂起表）；证据里以降级口径声明「loopback 矩阵验收状态机与传输语义本体；NAT 穿越语义未实测」。
4. 故障注入（场景 A 基础上）：`--kill-after 1s`（晋升后 1s，**恒落 host 终端**）/`--kill-after 5s`（晋升后 5s，**恒落 host 终端**）/`--kill-before-promote`（晋升前一瞬，**恒落 guest 侧终端**——落侧钉死不轮换，litmus P22；见 T4 旗标定义，R2-F-R2A-2）三档各 3 轮——**每档 3 轮全 PASS 才算过（强度验收纪律：单轮 PASS 无证据力——docs/learnings/2026-09-24-relay-integration-false-greens.md §二）**；失败形态归因（同形重复=确定性缺陷）。
5. **降级出货判据承接（R1-B4）**：任一档 3 轮出现同形 FAIL → 停：归因实录入证据 → 若根因在晋升层且当日不可修 → 按 §0 选定记录以 B 形态出货（**V4 中冻结相关用例子集转挂起**——子集枚举由编排者裁定记录在降级出货裁定时给出，R2-B6；V6 两分支核销以裁定记录为准，不得以降级出货规避可修复缺陷）→ **升级编排者裁定后方可继续**；执行者不得自行裁断改断言或跳档。

验证期望：场景 A/B 末行 JSON `"promoted":true` 且 kill 档 `"fallback":true`；9 轮故障注入零挂死零重复（对端字节计数恰等）；证据文件 §实链 含全部实录行。

### T6 — gate 证据与收尾核验

技能消费: code-review（可选——main..HEAD 全单元 diff 双轴走查，fixed point=main、spec 源=本 plan）

画像: 性质=文档; 难度=机械; 领域词=[gate 证据, 负向断言, 收尾]

步骤：
1. 写 .campaign/evidence/m2/u05-quic-punch.md：交付面表/实链实录（T5）/V1-V8 核销表/G4/差异与待办（挂起表逐行含 FPX 行+降级口径+降级出货判据执行记录如有）/结论提请 gate。**脱敏规程（G4，R1-F16）**：实录中 sid/票值一律截前 8 字符+`…`（完整 sid 值清单=T5 实跑所用全部 `--sid` 参数值，随跑随记入脱敏前工作稿，litmus P27）；落盘前跑 `grep -c "<完整sid字面>" .campaign/evidence/m2/u05-quic-punch.md || true` = 0 自验。**向量声明行（gate-F2）**：证据交付面表须含一行「本单元新线格式（PUNCH/PUNCH_ACK/FPX/FREEZE）均为端间 E2E 字节、不经服务端、不入 wire/vectors、Rust-only 消费（nat_discovery.json 先例同构）——零向量变更」。
2. 收尾核验四空断言：`git diff --stat main -- server/`=空；`git diff --stat main -- server/go.mod server/go.sum`=空；`git diff --name-only main -- crates/aerofold-transport crates/aerofold-transport-relay crates/aerofold-wire`=空；`git status --porcelain tools/ | grep -v count_loc` = 空。
3. `cd server && go test -race -count=1 ./... 2>&1 | grep -c "^ok"` = 23（litmus P25：23 包计数口径=以 ^ok 行数计；U-M2-04 口径；零改动证明）。`cargo test --workspace` 全绿。
4. 推当前单元分支（2026-09-25-u-m2-05-quic-punch）+`gh workflow run server-ci.yml --ref 2026-09-25-u-m2-05-quic-punch` 触发+`gh run list --branch 2026-09-25-u-m2-05-quic-punch` 观测（learnings docs/learnings/2026-09-25-u-m2-03-rendezvous-lessons.md §1 纪律：合并前分支 CI 必须真跑；litmus P26）。

验证期望：四空断言逐条输出空；`test -f .campaign/evidence/m2/u05-quic-punch.md`；workflow_dispatch run 三 job success。

## §5 验收判据 V1-V8

| # | 判据 | 锚 |
|---|---|---|
| V1 | 钉扎落位+provider 收敛：quinn/rcgen/ring 行首锚各恰 1 处；`cargo tree \| grep -c aws-lc-rs \|\| true`=0；附录 A.1 三行回填（≥2 命中断言）+.gitignore 行断言 | T0 步 1-4 |
| V2 | 身份与 pin：identity:: ≥3 + conn:: ≥4 具名测试 PASS 含 reject 负向；指纹 32B；ALPN=aerofold/1 | T1 |
| V3 | punch：punch:: ≥8 具名测试 PASS；punch.rs `.connect( \|\| true`=0；loopback race 实测 <window | T2 |
| V4 | 状态机：controller:: ≥12 具名测试 PASS（**含 controller_handshake_timeout、controller_freeze_quic_death（冻结期 QUIC 死）与 controller_consumed_prefix_reported**）；晋升字节连续性（65536+65536=131072 恰等零重零失）；freeze 失败路径（计数不符/ACK 超时/冻结期 QUIC 死）+握手超时+晋升后 QUIC 死各有独立用例 | T3 |
| V5 | 探针：selftest 末行 JSON promoted=true 且 fallback=true（**B 形态出货时 promoted 相关断言随 T5 步 5 一并转挂起，与 V4 同口径，R2-F-R2A-3**）；release build 成功；tools 侧 aws-lc-rs=0 | T4 |
| V6 | 实链：场景 A/B 实录在证据；故障注入 3 档×3 轮全 PASS（或 T5 步 5 降级出货判据已走完+编排者裁定记录——**B 形态出货时本行 promoted 相关子句一并转挂起，R2-F-R2A-3**）；降级口径声明在场 | T5 |
| V7 | G4+G2：证据落盘前完整 sid 字面 grep=0 自验记录（规程见 T6 步 1）；四空 diff 断言全过（T6 步 2） | T6 步 1-2 |
| V8 | 回归：cargo test --workspace 全绿（既有三 crate 零红）；go test -race 23 包 ok（U-M2-04 口径）；分支 workflow_dispatch 三 job 绿 | T6 步 3-4 |

## §6 风险登记

| # | 风险 | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|---|
| R1 | aws-lc-rs 经 feature unification 混入（quinn 依赖 rustls default features）→ Windows 构建失败 | T0 首跑 cargo tree 非 0 | 构建面（不可交付） | 可逆（调 feature） | quinn default-features=false+ring feature 已预置；仍混入→改用 `aws-lc-rs` 统一（需 NASM 评估）升级编排者裁定；禁静默换 provider |
| R2 | FPX 头部消费与未来应用数据面帧序冲突 | U-M2-08 数据面接入 | API 兼容 | 可逆 | consumed_relay_prefix() 暴露偏移+挂起表触发器（已钉） |
| R3 | race→QUIC 交接丢 NAT 映射（socket 重绑） | 实链 | 打洞白打 | 可逆 | 同 socket 交出为构造约束（RaceResult.socket 原样）；T2 测试断言 confirmed_addr 来源不变 |
| R4 | FREEZE 死锁（对端半死不回） | 晋升期 | 单会话挂 2s | 可逆 | FREEZE_ACK_TIMEOUT=2s 弃晋升路径+独立用例（V4） |
| R5 | 真实 NAT 语义本单元未实测（矩阵降级） | 一直成立 | 结论外推受限 | — | 诚实降级口径入证据+挂起表双行（真 NAT/SG）；打洞代码路径 loopback 同构覆盖 |
| R6 | 中继连接在 QuicActive 期间保活判死（30s）→ 回退时已死 | 运行期 | 回退延迟一跳 | 可逆 | FallingBack 走调用方 reattach（前提 3）；controller 事件化不隐藏失败 |
| R7 | KI-018 行为级中继过滤波及 FPX/信令 | 本机网络 | punch 禁用（RelayOnly） | 可逆 | FPX 超时→RelayOnly 优雅降级（构造保证中继可用性不受影响）；证据注记 |
| R8 | quinn API 与 plan 签名偏差（0.11 小版本 API 漂移） | T1 编码时 | 任务级返工 | 可逆 | 偏差=T6 前在 §8 勘误留痕+契约矩阵更新行；禁无痕改契约 |

## 技能消费裁定（litmus 工序 4 回写；预绑定=默认消费，dispatch 边界偏离须记 ledger Ruling）

| 任务 | 建议 | 裁定 | 理由 |
|---|---|---|---|
| T1/T2/T3 | test-driven-development | **采用** | 三任务 plan 已明标 TDD 先红后绿，Iron Law 同构 |
| T0 R1 处置+T1-T4 断言分诊+T5 归因 | systematic-debugging | **采用** | 失败路径真实工序缺口；「≥3 次修复失败质疑架构」并入 T3 |
| T6 | code-review（可选） | **采用（可选档）** | 四空断言外的语义级双轴走查；工具不可用时人工走查兜底 |
| T0 文档/T4 场景/T5 实录/T6 证据 | 无 | 显式空 | 机械步骤 plan 已逐字钉死；强推 TDD 属加戏 |
| api-design | 弃用 | **弃用** | 组件不在会话清单+本单元 REST 面零触碰 |
| golang-patterns/golang-testing | 弃用 | **弃用** | G2 禁改 Go，语言域假阳性 |
| contract-first | 弃用 | **弃用** | 零契约变更+无独立消费者，组件自设排除条款命中 |
| error-handling | 弃用 | **弃用** | 语言面 TS/Python/Go 不含 Rust |

## §8 执行期勘误（预留）

（T0⑤ 同域登记表检查结果与收尾期勘误回写落点。同域登记表=docs/known-issues.md 与 docs/TODO.md 的 open 项，域=diag/NAT/QUIC 直连/传输层——litmus P1 勘误补定义。）

> 标记图例（R3-B）：正文括注中 R⟨轮⟩-F⟨n⟩ / R⟨轮⟩-B⟨n⟩ / R2-F-R2A-n = 双声部审查第 n 轮 finding 编号（溯源注记用，定义见 .caliber/review-logs/2026-09-25-u-m2-05-quic-punch-plan.md）；与 §6 风险登记 Rn（本 plan 内编号）无关。

- 2026-09-25 R1 双声部预记（R1-B4/R1-B6）：①降级出货判据已承接至 T5 步 5（本 v2 落修，非遗留）；②§0 挂起表阶段4/QoS/TCP 三行触发器为 stage1-alignment.md 原文的**有意超集扩写**（阶段4 行补 FR-8.6+FR-10.6 双锚与传输层依赖触发；QoS/TCP 行补充分支与场景注记），非逐字统一（R2-B4/F-R2A-4 双轮校正）——以本 plan 三行现文为准。
- 2026-09-25 终审 Minor① 登记：冻结晋升协议为单向防护（仅 host 停写+FREEZE count+guest drain-to-count）——晋升窗口内 guest 侧应用写入走 relay、host 换路后该批字节滞留 relay 缓冲直至回退（届时乱序）。实现忠实本 plan 锁定协议（终审判定非实现缺陷）；真实触发面=双向流数据面（本单元测试面 host 单写+pair 串行不触发）。处置=挂起表新行承接，U-M2-08 前经勘误补 guest 对称冻结或双向计数。
- 2026-09-25 闸口（gate）三项偏差登记（gate-F3，保守方向，编排者裁定接受）：①验证矩阵较 stage1 前提 6 收窄——LAN/双家宽互打从基线降为挂起（触发器=第二台可协调设备/网络可用），容器矩阵降为可选加分项；本机 loopback 双地址承担状态机与传输语义验收；②前提 5 的 SG 降级菜单未选「公共 STUN/udppunch 对端回告」，本单元 srflx=外部注入（quicprobe CLI），两菜单项留 SG 放行后补证时择用；③G4 指纹口径放宽——SPKI 指纹（公钥哈希）可记录（stage1「指纹前 8 口径」过严，公钥哈希非机密；票/sid 前 8 口径不变）。
- 2026-09-25 T1 执行期勘误（R8：quinn 0.11.12 / quinn-proto 0.11.18 / rustls 0.23.45 API 实证，T1 验证全过后落痕；契约矩阵 conn.rs/identity.rs 段与 T1 任务块已同步修订）：①伪码 keep_alive(12s)→落码 `TransportConfig::keep_alive_interval(Some(QUIC_KEEP_ALIVE))`；②伪码 idle_timeout(30s)→落码 `TransportConfig::max_idle_timeout(Some(IdleTimeout))`（`IdleTimeout::try_from(Duration)`）；③服务端 ALPN：quinn `ServerConfig::with_single_cert` 无 ALPN 挂点→自建 `rustls::ServerConfig` 设 `alpn_protocols` 后经 `quinn::crypto::rustls::QuicServerConfig::try_from`+`ServerConfig::with_crypto` 装配；④server_name 非端点级配置（quinn 在 `endpoint.connect(addr, name)` 传入）→调用方用新增 `identity::SERVER_NAME: &str = "aerofold"`（additive 常量）；⑤客户端形态装配=`Endpoint::new(cfg, None, sock, runtime)` 后 `set_default_client_config(ClientConfig)`（plan 伪码原意为构造期传入客户端配置）；⑥QuicConn 计数字段矩阵注释 "in/out"→落码 `bytes_in/bytes_out`（`in` 为 Rust 关键字）；⑦additive：`QuicConn::connection() -> &quinn::Connection` 访问器（T3 controller 开 stream 1 控制流所需）。
- 2026-09-25 T3 执行期勘误（R8 + 语义钉扎落码裁定，T3 验证全过后落痕；契约矩阵 controller.rs/conn.rs/punch.rs/freeze.rs 段与 T3 任务块已同步修订）：①`start(relay: Box<dyn TransportConn>)`→`Box<dyn TransportConn + Send>`——后台状态机任务经 tokio::spawn 持有 Shared（含中继句柄）须 Send，而 `aerofold_transport::TransportConn` trait 无 Send 上界且 G7 禁改既有 crate；②契约「中继 conn 关闭」落码=晋升后中继句柄**保留不路由**（Inner.standby），QUIC 死亡回退时换回；关闭=路由摘除+controller 终止时 drop——依据 R6（QuicActive 期间中继可判死→回退需活句柄）与 V4 用例 controller_fallback_on_quic_kill「后续字节经中继续走」的可实现性（若晋升即 drop 中继，回退无路可走）；③race() 增加**确认后宽限 drain**（`CONFIRM_GRACE=300ms`）：确认方收到 ACK 即刻退出会让对端 PUNCH 滞留本端 socket 缓冲无人应答→对端永不确认=必然半通（实证：双端背靠背起 race，先读者确认退出、后起者 Timeout，3/3 复现）——确认后继续 drain 并对 PUNCH 回 ACK 至宽限窗尽再交出 socket，race 纪律补此行；④`accept_or_open` 内嵌 **1B 流公告字节**：quinn 0.11.12 远端流仅在首个 STREAM/RESET 帧到达后对 accept 就绪（open_bi 不公告、`write(&[])` 为 no-op——实证探针挂死定案），契约「构造即完成流建立」落码=client 构造期写出 1B、server 构造期消费；公告字节为协议字节，经原始 quinn 流收发、不入 QuicConn/controller 两侧应用字节计数域；⑤controller 时间窗走 `Windows{punch,handshake,fpx,freeze_ack}` 内部结构（生产恒=契约常量；长窗超时类测试按 dispatch 纪律注入短窗，契约常量默认值钉扎断言在 controller_relay_only_when_punch_never）；⑥testutil 增打洞 socket **注入注册表**（键=`<sid>:<role>`，sid 须全会话共享=tag 派生域一致）——litmus P16 Opts 无 bind 字段不动，生产默认自绑 0.0.0.0:0 不变；⑦freeze.rs 落地最小编解码面 `encode_frame/decode_frame/FreezeFrame/counts_match/FRAME_LEN/Malformed`（litmus P18 T4 导入复用所需；矩阵原仅钉两常量与 9B 格式）；⑧consumed_relay_prefix 口径=FPX 阶段收束（成败均计）后恒返回 39（FPX 协议预算固定 39B——矩阵「恒=39」逐字；RelayOnly("fpx") 后该偏移无后续消费者，成功路径恰消费 39B），FPX 阶段收束前返回 0。

---
*审查总结：R1 24 项（A17+B12，去重）→R2 11 项（A5+B6）→R3 5 项（A3+B2）→fresh 复验 0 FAIL→闸口 3P2+3P3 放行落修 4→litmus 27 点位（硬伤 3：P5 命名漂移/P11 PunchError/P21 testutil；协议级 1：P14 跨流屏障；V4 缝隙 1：P17；轻注记 22）——全部落修，User Challenge 0；收敛轮次 R3+阶梯①复验；技能消费裁定 8 行（采用 3/显式空 1/弃用 4）；P2 处置=闸口三项偏差 §8 登记。routing.yaml 过期（U-M2-03 产物）裁定不重装——技能面已由彩排三建议覆盖（ledger Ruling）。审计全文=.caliber/review-logs/2026-09-25-u-m2-05-quic-punch-plan.md。NO UNRESOLVED。*
