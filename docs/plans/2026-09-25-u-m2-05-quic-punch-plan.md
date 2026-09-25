# U-M2-05 Plan — QUIC 打洞 fast-path（短窗竞速 + 中继回退）

> 单元：aerofold-m2 / U-M2-05（program.yaml:43-51；gate 锚=.campaign/evidence/m2/u05-quic-punch.md）。
> goal-drift 对照基准=.caliber/exec/2026-09-25-u-m2-05-quic-punch/stage1-alignment.md（对齐快照 v2，双轨收敛产物）。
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
| 阶段4 持续校正/热切换（FR-8.6 全量） | 传输层（offset 续传）落地单元 |
| QoS 端口轮换 30-45s | 外场实测「映射>1min」限速证据到位 |
| TCP 打洞 P3 | UDP 出站被拦网络占比数据 |
| nat_type 门控 punch | 短窗失败率实测>30% |
| IPv6 专项（候选含 v6 照发，C6 机会性） | 双端 v6 可入站实测 |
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
5. **Go 面静默回归**（新 crate 误触既有 crate 或 server）→ V6 三空 diff 断言（server/、go.mod/go.sum、既有 crates 源码），钉 T6。

## 契约矩阵（跨任务唯一真源；任务 Interfaces 块与此逐字一致）

### 新 crate `crates/aerofold-transport-quic/`（成员=crates/*，自动入 workspace）

```rust
// identity.rs —— 身份与指纹
pub const ALPN: &str = "aerofold/1";
pub struct Identity { /* cert_der: CertificateDer<'static>, key_der: PrivateKeyDer<'static>, fp: [u8; 32] */ }
impl Identity {
    pub fn generate() -> Result<Self, TransportError>;   // rcgen ephemeral 自签，ECDSA P-256
    pub fn fingerprint(&self) -> [u8; 32];               // SHA-256(end-entity cert DER)
}
// pin 校验器：实现 rustls::client::danger::ServerCertVerifier——
// 比对 SHA-256(peer cert DER) == expected，命中即通过；不验链、不验名（信任锚=FPX 信道，前提 2）。
pub fn pin_verifier(expected: [u8; 32]) -> Arc<dyn ServerCertVerifier>;

// punch.rs —— 打洞（端间 E2E，不经服务端）
pub const PUNCH_MAGIC: [u8; 4] = *b"AFP1";
pub struct PunchPacket { pub tag: [u8; 16], pub role: Role, pub nonce: u64 }        // 线格式 29B
pub struct PunchAck    { pub tag: [u8; 16], pub role: Role, pub nonce: u64, pub echo: u64 } // 37B
pub fn demux_tag(sid: &str) -> [u8; 16];   // SHA256(b"aerofold-punch-v1" || sid)[0..16]
pub fn encode_packet(p: &PunchPacket) -> [u8; 29];
pub fn encode_ack(p: &PunchAck) -> [u8; 37];
pub fn decode(buf: &[u8]) -> Result<Wire, PunchError>;  // Wire = Packet(PunchPacket)|Ack(PunchAck)|Err 长度/魔数/截断
pub struct RaceResult { pub socket: std::net::UdpSocket, pub confirmed_addr: SocketAddr }
pub async fn race(sock: tokio::net::UdpSocket, tag: [u8;16], role: Role,
                  peers: &[SocketAddr], window: Duration) -> Result<RaceResult, PunchError>;
// race 纪律：send_to/recv_from 判源（禁 connect 形态——OS 层过滤异源回包，learnings U-M2-04 §1）；
// 节奏=每轮对全部 peer 各发 8 包（100ms 间隔），轮间隔 500ms；收到 PUNCH→向**源地址**回 PUNCH_ACK（prflx 学习）；
// 收到 PUNCH_ACK→confirmed_addr=源地址，race 返回（socket 原样交出，NAT 映射不换）；window 尽→Err(Timeout)。

// controller.rs —— PathController（实现 TransportConn，见下）
pub const PUNCH_WINDOW: Duration = 3s;        // SRS §4.1.3 阶段2 预算（plan 裁定常量）
pub const HANDSHAKE_WINDOW: Duration = 5s;
pub const FPX_DEADLINE: Duration = 5s;
pub const FREEZE_ACK_TIMEOUT: Duration = 2s;
pub const QUIC_KEEP_ALIVE: Duration = 12s;    // FR-8.17 探测阈值
pub const QUIC_IDLE_TIMEOUT: Duration = 30s;  // FR-8.17 判死阈值
pub struct PathControllerOpts { pub sid: String, pub role: Role, pub peers: Vec<SocketAddr> }
pub enum PathEvent { PunchConfirmed(SocketAddr), Promoted, FellBack(&'static str), RelayOnly(&'static str) }
impl PathController {
    // relay=既有中继连接（调用方先 connect 好）；FPX 互发后启动后台 race；
    // 成功→QUIC 握手+pin 验→冻结晋升；全程经 events 通道上报，永不 panic。
    pub async fn start(relay: Box<dyn TransportConn>, opts: PathControllerOpts)
        -> (Box<PathController>, mpsc::UnboundedReceiver<PathEvent>);
    pub fn consumed_relay_prefix(&self) -> u64;   // FPX 已消费的中继流前缀字节数（R2 挂起对面）
}
// PathController 实现 TransportConn（AsyncRead+AsyncWrite+stats）：
// 写路径=路由到 active conn（中继或 QUIC 单流）；读路径=active conn 读出直通；
// stats()=当前 active conn 的 ConnStats（应用字节域，跨路径同域——冻结计数依据）。

// freeze.rs —— 冻结晋升（走 QUIC 控制流，stream 0）
pub const FREEZE: u8 = 0x01;  pub const FREEZE_ACK: u8 = 0x02;   // 线格式 9B：1B type + u64BE count
// 晋升序：发起方停写→发 FREEZE(last_seq)→对端 ACK(echo last_seq)→计数一致→双方原子换 active→
// 中继 conn 关闭；ACK 超时/计数不符→弃晋升（QUIC 关闭，留在中继）。

// wire 线格式小端/大端约定：全部大端 BE；Role 编码 0=host 1=guest（与 relay-offer role 语义一致）。
```

### 复用（零改动消费，禁修改）

- `aerofold_transport::{TransportConn, ConnStats, TransportError}`（crates/aerofold-transport/src/lib.rs:131-150——RPITIT Transport 工厂不适用本单元：QUIC 侧自建工厂，只对上交 `Box<dyn TransportConn>`）。
- `aerofold_transport_relay` reattach 语义（crates/aerofold-transport-relay/src/reattach.rs——回退重挂由调用方消费 PathEvent::FellBack 后执行，本单元 controller 只发事件不持有重试循环）。

### 依赖钉扎（T0 落根 Cargo.toml [workspace.dependencies]；版本=cargo update 解析后回填实测）

```toml
quinn = { version = "0.11", default-features = false, features = ["rustls", "ring", "runtime-tokio", "log"] }
rcgen = { version = "0.13", default-features = false, features = ["ring", "pem"] }
```

（若解析器对上述 feature 组合报错 → T0 停下按 R1 处置，禁自行换 provider。）

## §3 运行上下文

- cargo 命令 cwd=仓库根（workspace 单源）；Go 命令 cwd=server/ 且 `export GOCACHE=F:/workspaces/AeroFold/.gotmp/.gocache`。
- cargo 走既有 rsproxy 镜像（~/.cargo/config.toml，U-M2-03 实链先例）；新增依赖下载失败→检查镜像再重试，禁直连改源。
- 文档/向量路径 cwd=仓库根。gate 证据路径=.campaign/evidence/m2/u05-quic-punch.md（program.yaml:48 逐字）。
- CI 现状：server-ci.yml 为 Go-only；本单元 Rust 面以本地 cargo+实链验证为准（U-M2-02 先例），分支仍 workflow_dispatch 跑 Go CI 证零回归。

## §4 任务块

### T0 — 钉扎+契约单页+构建卫生

画像: 性质=配置; 难度=机械; 领域词=[Cargo workspace 钉版, 构建卫生, 契约单页]

步骤：
1. 根 Cargo.toml [workspace.dependencies] 追加上述 quinn/rcgen 两行（含钉版注释行：出处=本 plan §契约矩阵+附录 A.1 回填）；crates/aerofold-transport-quic/Cargo.toml 建壳（name/edition 2021/publish=false + `quinn.workspace = true`、`rcgen.workspace = true`、`rustls.workspace = true`、`ring.workspace = true`、`tokio.workspace = true`、`aerofold-transport.workspace = true`；lib.rs 仅模块声明骨架）。
2. `cargo update -p quinn -p rcgen 2>&1`（或首次 `cargo build -p aerofold-transport-quic` 触发解析）→ 把解析出的精确版本回填：Cargo.toml 注释行 + docs/architecture/wire-contract-relay.md 附录 A.1 追加两行（quinn/rcgen，格式照既有行）。
3. **R1 首跑验证**：`cargo tree | grep -c aws-lc-rs` 期望 0；`cargo tree -p aerofold-transport-quic | grep -c quinn` 期望 ≥1。前者非 0 → 停，按 R1 处置（调 feature 组合重试一次；再失败升级编排者）。
4. .gitignore 追加一行 `tools/*/target/`（U-M2-05 选材发现：tools 下 Rust 构建产物未忽略）。
5. 写 docs/architecture/p2p-direct-path.md（域真相单页 ≤80 行）：目标重推/状态机图（RelayActive→Racing→QuicVerifying→Frozen→QuicActive→FallingBack，照 stage1-alignment.md）/常量表（本 plan 契约矩阵七常量逐字）/线格式三节（PUNCH/PUNCH_ACK、FPX、FREEZE）/信任模型（票对/sid 锚+pin 验证，与 Noise_XX 等价论证一句）/范围与挂起（照 §0 挂起表）。

验证期望：
- `grep -c "^quinn" Cargo.toml` = 1（行首锚定，注释行不命中）；`cargo tree | grep -c aws-lc-rs || true` = 0（grep -c 零命中 exit 1，须 `|| true` 兜住再断言 0）。
- `test -f docs/architecture/p2p-direct-path.md` && `grep -c "aerofold/1" docs/architecture/p2p-direct-path.md` ≥ 1。
- `git diff --stat main -- server/` 输出为空。
- `cargo build -p aerofold-transport-quic` 成功（exit 0）。

### T1 — 身份与 QUIC 工厂

画像: 性质=新增; 难度=集成; 领域词=[quinn, rustls ring provider, 自签证书, 指纹钉扎, RPITIT 契约]

步骤（TDD：先红后绿）：
1. identity.rs 按 §契约矩阵实现（Identity::generate/pin_verifier/fingerprint）。
2. conn.rs：`QuicConn` 包装 `quinn::Connection` 的单条双向流（open_bi 对 client / accept_bi 对 server 各一条，本单元约定流索引 0）→ 实现 AsyncRead+AsyncWrite+stats（计数域=该流应用字节）。工厂 `endpoint_from_socket(sock: std::net::UdpSocket, is_server: bool, expected_fp: [u8;32], identity: &Identity) -> Result<quinn::Endpoint, TransportError>`：TransportConfig 设 keep_alive(12s)/idle_timeout(30s)；服务端 ServerConfig::with_single_cert；客户端 rustls ClientConfig+pin_verifier+ALPN(aerofold/1)+server_name 用 "aerofold"（SNI 不参与验证）。
3. 具名测试（≥7）：identity_generate_fingerprint_len（fp 全 32B 非全零）、pin_verifier_accepts_match、pin_verifier_rejects_mismatch（负向）、quic_conn_echo_loopback（本机 Endpoint 对拨，1KiB 回显）、quic_conn_stats_counting（echo 后 bytes_in/out==1024）、quic_idle_config_set（TransportConfig 取值断言或构造不 panic）、handshake_rejects_wrong_fp（对端用不同 Identity 服务端→客户端握手 Err）。

验证期望：`cargo test -p aerofold-transport-quic --lib 2>&1 | grep -c "test result: ok"` = 1；`cargo test -p aerofold-transport-quic --lib -- --list 2>/dev/null | grep -c "identity::"` ≥ 7、`grep -c "punch::"` ≥ 8（具名用例在场）；`cargo test --workspace` 既有三 crate 用例零红。

### T2 — punch 模块

画像: 性质=新增; 难度=集成; 领域词=[UDP 打洞, prflx 学习, 竞速窗口, 禁 connect 形态]

步骤（TDD）：
1. punch.rs 按 §契约矩阵实现 codec（encode/decode）+ race（节奏/双确认/prflx/早失败：peers 全 Err 即提前 Err(Candidates)，window 尽 Err(Timeout)）。
2. 具名测试（≥8）：codec_roundtrip_packet、codec_roundtrip_ack、codec_rejects_short（<29B 负向）、codec_rejects_bad_magic（负向）、race_loopback_success（本机双 socket 互发，断言 confirmed_addr==对端真实源地址且耗时 < window）、race_prflx_learns_source（对端从第三地址回 ACK→confirmed_addr=第三地址）、race_timeout_window（无对端→Err(Timeout) 且耗时 ≥ window-100ms）、race_early_fail_zero_peers（peers 空→立即 Err）。
3. race 实现内禁用 `connect()`：评审锚=代码中 tokio UdpSocket 仅 send_to/recv_from（grep 断言见验证期望）。

验证期望：`cargo test -p aerofold-transport-quic --lib 2>&1 | grep -c "test result: ok"` = 1 且列表断言含 punch:: 具名 ≥8（见 T1 形态）；`grep -c "\.connect(" crates/aerofold-transport-quic/src/punch.rs` = 0。

### T3 — PathController（方案 A 两步落地的主体）

画像: 性质=新增; 难度=判断; 领域词=[状态机, 冻结晋升, 字节计数连续性, 无损回落, 竞态]

步骤（TDD；两步落地：先 B 形态可验（RelayActive+Racing+回退），再 Frozen/QuicActive/FallingBack）：
1. controller.rs：状态机按 §契约矩阵；FPX（中继流头部 AFFP1+u16BE+32B fp，双向各一帧，FPX_DEADLINE 内未齐→PathEvent::RelayOnly("fpx") 且 punch 不启动，中继连接继续可用——已消费前缀记入 consumed_relay_prefix）；race 成功→同 socket 起 QUIC（host accept_bi / guest open_bi）→握手+pin 过→冻结晋升（FREEZE/ACK 经 QUIC 流，FREEZE_ACK_TIMEOUT）→Promoted；QUIC 死亡/写错→FellBack(reason)（调用方按 reattach 语义重挂；controller 内部把 active 换回 relay 句柄，若 relay 已死则事件通知后由调用方重建——本单元测试用内存双工通道模拟 relay，不引真实 WS）。
2. 具名测试（≥10）：controller_relay_only_when_punch_never（peers 不可达→3s 后仍可读写=中继直通，且写路径字节零丢失）、controller_fpx_timeout_disables（对端不发 FPX→RelayOnly+fpx 前缀计数正确）、controller_promotion_happy_path（写 K=65536B 后晋升，再写 M=65536B；对端聚合读出恰 K+M 字节逐字节相等——零重零失）、controller_freeze_abort_count_mismatch（ACK 回错计数→弃晋升，中继继续）、controller_freeze_ack_timeout（对端不应 ACK→2s 后弃晋升）、controller_fallback_on_quic_kill（晋升后杀 QUIC conn→FellBack+后续字节经中继续走）、controller_stats_cross_path（晋升前后 stats 连续累计不归零）、controller_consumed_prefix_reported、controller_double_switch_no_dup（晋升与回退背靠背×3，总字节仍恰等）、controller_no_panic_on_drop（中途 drop controller 无 panic/无悬挂写）。
3. 全部测试用 tokio::test + 内存 relay 通道（`tokio::io::duplex`）+本机 UDP，禁止真实网络依赖。

验证期望：`cargo test -p aerofold-transport-quic --lib 2>&1 | grep -c "test result: ok"` = 1（单 lib target 一行 ok）；`cargo test -p aerofold-transport-quic --lib -- --list 2>/dev/null | grep -c "controller::"` ≥ 10（具名用例在场）。

### T4 — quicprobe 探针

画像: 性质=新增; 难度=集成; 领域词=[探针工具, 独立 crate, JSONL 出口]

步骤：
1. tools/quicprobe/（独立 crate，不挂 workspace——照 tools/pairprobe/Cargo.toml 先例：`[workspace]` 空表守卫+钉版注释「版本照抄根 Cargo.toml 解析结果」）；依赖=quinn/rcgen/rustls/ring/tokio/clap(derive)/serde_json(preserve_order)/anyhow——版本逐个照抄根 Cargo.toml [workspace.dependencies] 解析后实际版本（`cargo tree -p aerofold-transport-quic | head` 查询后回填）。
2. 两个场景：`selftest`（单进程：内存 relay+本机 UDP 全链：FPX→race→QUIC→晋升→写读→杀 QUIC→回退，逐事件打印）；`pair`（双进程直注候选：`--role host|guest --sid S --peers ip:port[,…] --listen ip:port`——同 sid/tag 配对，跑 FPX 略过（pair 模式跳过 FPX，直接 race+QUIC+写读 1MiB+可选 `--kill-after Ns` 触发回退））。出口=末行单行 JSON：`{"scenario":…,"promoted":true|false,"fallback":…,"bytes":N,"events":[…]}`。
3. 复制 transport-quic 源码复用方式：`path = "../../crates/aerofold-transport-quic"` 依赖（独立 crate 可 path 引用，不破坏 workspace 排他——pairprobe 先例为 iroh 直依赖，此处 path 依赖更优且版本天然同步）。

验证期望：`cargo run -p quicprobe -- selftest` — 注意独立 crate 不在 workspace，实际命令=`cargo run --manifest-path tools/quicprobe/Cargo.toml -- selftest`，exit 0 且末行 JSON 含 `"promoted":true` 与 `"fallback":true`（先晋升后回退两段都跑到）；`cargo build --manifest-path tools/quicprobe/Cargo.toml --release` exit 0。

### T5 — 实链验证矩阵

画像: 性质=操作; 难度=集成; 领域词=[ECS 实链, 容器矩阵, 降级口径, 回滚先行]

步骤（操作类：先侦察→保留件→逐步验证→回滚路径）：
1. 场景 A（本机 loopback 双进程）：build release 后两终端跑 pair（role host/guest，peers 互指 127.0.0.1 端口），双向 1MiB + kill-after 回退。实录五行（stdout JSON+事件行）脱敏入证据。
2. 场景 B（docker 双容器模拟跨主机）：`docker run --rm -v <bin>:/q alpine /q pair …` 两容器 bridge 网络（容器 IP 互指），同上实录。**不部署 ECS、不动 compose**（Go 零改动，无部署面）。
3. 场景 C（真实 NAT）与公网 STUN：挂起补证（§0 挂起表）；证据里以降级口径声明「loopback/容器矩阵验收状态机与传输语义本体；NAT 穿越语义未实测」。
4. 故障注入（场景 A 基础上）：kill-after 0.5s/2s/晋升前一瞬三档各 3 轮——**每档 3 轮全 PASS 才算过（U-M2-02 强度验收纪律：单轮 PASS 无证据力）**；失败形态归因（同形重复=确定性缺陷）。

验证期望：场景 A/B 末行 JSON `"promoted":true` 且 kill 档 `"fallback":true`；9 轮故障注入零挂死零重复（对端字节计数恰等）；证据文件 §实链 含全部实录行。

### T6 — gate 证据与收尾核验

画像: 性质=文档; 难度=机械; 领域词=[gate 证据, 负向断言, 收尾]

步骤：
1. 写 .campaign/evidence/m2/u05-quic-punch.md：交付面表/实链实录（T5）/V1-V8 核销表/G4/差异与待办（挂起表逐行+降级口径）/结论提请 gate。
2. 收尾核验四空断言：`git diff --stat main -- server/`=空；`git diff --stat main -- server/go.mod server/go.sum`=空；`git diff --name-only main -- crates/aerofold-transport crates/aerofold-transport-relay crates/aerofold-wire`=空；`git status --porcelain tools/ | grep -v count_loc` = 空。
3. `cd server && go test -race -count=1 ./...` → 23 包 ok（U-M2-04 口径；零改动证明）。`cargo test --workspace` 全绿。
4. 推分支+workflow_dispatch 触发 server-ci（learnings U-M2-03 §1 纪律：合并前分支 CI 必须真跑）。

验证期望：四空断言逐条输出空；`test -f .campaign/evidence/m2/u05-quic-punch.md`；workflow_dispatch run 三 job success。

## §5 验收判据 V1-V8

| # | 判据 | 锚 |
|---|---|---|
| V1 | 钉扎落位+provider 收敛：quinn/rcgen 在根 [workspace.dependencies] 各恰 1 处；`cargo tree \| grep -c aws-lc-rs`=0；附录 A.1 两行回填 | T0 步 1-3 |
| V2 | 身份与 pin：7 具名测试 PASS 含 reject 负向；指纹 32B；ALPN=aerofold/1 | T1 |
| V3 | punch：8 具名测试 PASS；punch.rs `.connect(` =0；loopback race 实测 <window | T2 |
| V4 | 状态机：10 具名测试 PASS；晋升字节连续性（65536+65536 恰等零重零失）；freeze 三失败路径（计数不符/ACK 超时/QUIC 死）各有独立用例 | T3 |
| V5 | 探针：selftest 末行 JSON promoted=true 且 fallback=true；release build 成功 | T4 |
| V6 | 实链：场景 A/B 实录在证据；故障注入 3 档×3 轮全 PASS；降级口径声明在场 | T5 |
| V7 | G4+G2：证书私钥/票值/sid 全文 grep 零命中（代码+日志+证据）；四空 diff 断言全过 | T6 步 2 |
| V8 | 回归：cargo test --workspace 全绿（既有三 crate 零红）；go test -race 23 包 ok；分支 workflow_dispatch 三 job 绿 | T6 步 3-4 |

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

## 技能消费裁定

（占位——litmus 彩排后回写预绑定；当前行均为候选非绑定。）

## §8 执行期勘误（预留）

（T0⑤ 同域登记表检查结果与收尾期勘误回写落点。）

---
*审查总结：（工序 3/3.5/4 完成后回填：发现数/分类分布/收敛轮次/技能消费裁定数/未决项。）*
