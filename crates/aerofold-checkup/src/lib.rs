//! aerofold-checkup —— 链路体检引擎 crate（PC-02 C2/C3/C4/C5）：三层状态机骨架 +
//! Layer A 本机画像（网卡/MTU/默认出口/UDP 出站+STUN RTT/RFC5780-lite NAT 分类/
//! CGNAT+多层启发）+ Layer B 逐候选探测（src/layer_b.rs）+ Layer C 双向测速+中继
//! 环回+每秒分桶+冷却门禁（src/layer_c.rs，C4）+ path profile 持久化（src/profile.rs，
//! C5：选路先验缓存，TTL 30min+失效四件，损坏静默弃）。plan =
//! docs/plans/2026-10-03-pc02-link-checkup-plan.md；错误归因枚举对齐 FR-9.3。
//!
//! 零新外部依赖（workspace 钉版纪律）：STUN 编解码 crate 内自实现（src/stun.rs，
//! 协议参照 server/internal/stunobs/）；取消令牌为 tokio::sync::Notify 自封装
//! （src/cancel.rs）——仓内无 tokio_util 依赖（grep 核实 + Cargo.lock 零命中），
//! 按 brief 预案走自封装并记 concern。

mod cancel;
mod ifaces;
mod layer_a;
mod layer_b;
mod layer_c;
mod profile;
mod responder;
mod stun;

pub use cancel::CancellationToken;
pub use layer_b::{probe_candidates, PROBE_PACKETS};
pub use layer_c::{
    bucketize, measure_direct, measure_relay_loop, Direction, QuicTarget, LAYER_C_DUR,
    LAYER_C_FAST_DUR,
};
pub use profile::{load_valid, save, PathProfile, PATH_PROFILE_FILE, PATH_PROFILE_TTL_MS};
pub use responder::{probe_counts, UnifiedResponder};

use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 无会话模式默认 STUN 面（契约：`pub const DEFAULT_STUN_SERVERS: &[&str]`）。
///
/// 同源依据（值 = 客户端内置默认 origin 经服务端 offer 组装规则展开）：
/// ① host = `TAURI_DEFAULT_SERVER`（client/src-tauri/src/commands.rs:261，
///    `https://203-0-113-10.sslip.io`，产品内置常量）剥 scheme 后的 Host——
///    组装规则 = relayoffer.AssembleURLs（server/internal/relayoffer/service.go:57-80）
///    「origin 形如 https://host → STUNServers = [URL.Host+":"+p for p in stunPorts]」；
/// ② 端口 = 服务端缺省 `defaultStunPorts = "3478,3479"`（server/cmd/server/main.go:60，
///    parseStunPorts 缺省回填同值 main.go:111）。
/// 形态 = `host:port`（非 `stun:` scheme）——offer 载荷与 strict_direct 消费侧同形
/// （client/src-tauri/src/strict_direct.rs:425 注记）。
pub const DEFAULT_STUN_SERVERS: &[&str] = &[
    "203-0-113-10.sslip.io:3478",
    "203-0-113-10.sslip.io:3479",
];

/// 归因错误枚举（FR-9.3；plan 契约矩阵行逐字落位，禁拼字符串）。
#[derive(Debug)]
pub enum CheckupError {
    Io(std::io::Error),
    UdpBlocked,
    StunTimeout,
    NoCandidates,
    PeerUnreachable,
    RelayUnreachable,
    ProbeTimeout,
    QuicFailed(quinn::ConnectionError),
    CooldownActive,
    Cancelled,
}

impl std::fmt::Display for CheckupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CheckupError::Io(e) => write!(f, "io error: {e}"),
            CheckupError::UdpBlocked => write!(f, "udp outbound blocked"),
            CheckupError::StunTimeout => write!(f, "stun server timed out"),
            CheckupError::NoCandidates => write!(f, "no candidates produced"),
            CheckupError::PeerUnreachable => write!(f, "peer unreachable"),
            CheckupError::RelayUnreachable => write!(f, "relay unreachable"),
            CheckupError::ProbeTimeout => write!(f, "probe timeout"),
            CheckupError::QuicFailed(e) => write!(f, "quic failed: {e}"),
            CheckupError::CooldownActive => write!(f, "checkup cooldown active"),
            CheckupError::Cancelled => write!(f, "checkup cancelled"),
        }
    }
}

impl std::error::Error for CheckupError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            CheckupError::Io(e) => Some(e),
            CheckupError::QuicFailed(e) => Some(e),
            _ => None,
        }
    }
}

/// 体检入参（plan 契约矩阵行逐字落位）。`cands` 元素类型 CandProbe 携
/// `probe_port: Option<u16>`（None=对端未公告探针口，Layer B 不探测该候选）。
#[derive(Debug)]
pub struct CheckupOptions {
    pub session_tag: [u8; 16],
    pub cands: Vec<CandProbe>,
    pub stun_servers: Vec<String>,
    pub relay: Option<RelayLeg>,
    pub deep: bool,
    pub layer_a_only: bool,
}

/// 中继腿参数（plan 契约矩阵行逐字落位；消费面 = C3/C4）。
#[derive(Debug, Clone)]
pub struct RelayLeg {
    pub relay_urls: Vec<String>,
    pub host_ticket: String,
    pub guest_ticket: String,
    pub rate_hint: Option<u16>,
}

/// Layer B candidates 探针参数（plan 契约矩阵 Layer B 行逐字）。probe_port =
/// 对端公告的体检探针口（C1 candidates 扩列随候选交换）；None = 对端未公告探针口
/// → 该候选不发包不发计数，结果恒 reachable=None（归因「未公告」，与预算耗尽
/// undetermined 同值不同因——见 CandResult doc）。
#[derive(Debug, Clone, Copy)]
pub struct CandProbe {
    pub addr: SocketAddr,
    pub probe_port: Option<u16>,
}

/// Layer B candidate 探测结果（plan 契约矩阵 Layer B 行逐字）。
/// reachable 三值语义：Some(true)=探针 ACK echo 命中（双向可达事实）；
/// Some(false)=静默候选（逐候选 2.5s 窗内零 ACK）；None=undetermined，两种归因——
/// ①probe_port=None（对端未公告，未探测）、②Layer B 总预算（10s 硬顶）耗尽未决。
#[derive(Debug, Clone, Copy)]
pub struct CandResult {
    pub addr: SocketAddr,
    pub reachable: Option<bool>,
    /// 首发→首 ACK echo 往返时延（ms）。
    pub rtt_ms: Option<u32>,
    /// **纯预测值**（FR-9.12 doc 钉，plan C3 ④成文）：测量值同 rtt_ms，语义是
    /// 「若此刻建链」的打洞耗时预测。探测走独立探针口，探测成功≠建链成功——
    /// 正式 punch 的端口轮换会杀掉本次探测建立的 NAT 映射，「体检即预热」是错觉；
    /// 报告面只可作量级参考，禁作建链承诺。
    pub punch_time_ms: Option<u32>,
}

/// Layer A 本机画像（plan 契约矩阵行逐字落位）。
#[derive(Debug)]
pub struct LayerAReport {
    pub ipv4_private: Vec<String>,
    pub ipv6_gua: Vec<String>,
    pub mtu: Option<u32>,
    pub default_route: Option<String>,
    pub udp_outbound: bool,
    pub signaling_rtt_ms: Option<u32>,
    pub nat_type: NatType,
    pub cgnat: bool,
    pub multi_nat_heuristic: Option<bool>,
}

/// NAT 类型（plan 契约矩阵行逐字落位）。与 U-M2-04 探针 nat 编号的对应：
/// Public=nat0 / FullCone=nat1 / RestrictedCone=nat2 / PortRestricted=nat3 /
/// Symmetric=nat4（docs/plans/2026-09-25-u-m2-04-nat-classify-plan.md §3.1）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NatType {
    Public,
    FullCone,
    RestrictedCone,
    PortRestricted,
    Symmetric,
    UdpBlocked,
    Unknown,
}

/// Layer B 报告（plan 契约矩阵行逐字落位）。budget_exhausted = deadline 到点仍有
/// 未决候选（reachable=None 且 probe_port=Some——「未公告」候选不占此式）。
#[derive(Debug)]
pub struct LayerBReport {
    pub results: Vec<CandResult>,
    pub budget_exhausted: bool,
}

/// Layer C 报告（plan 契约矩阵行 + 2026-10-03 编排者契约修订：relay_loop
/// Option 化——票对缺席/环回腿失败 → relay_loop=None，直连两腿照跑照产，不陪葬；
/// 仅直连两腿也失败才 layer_c=None，对照腿缺席 = 诚实呈现 FR-9.14）。
#[derive(Debug)]
pub struct LayerCReport {
    pub send_to_recv: Bucketed,
    pub recv_to_send: Bucketed,
    pub relay_loop: Option<Bucketed>,
    pub probe_selfharm_note: bool,
}

/// 分桶计量（plan 契约矩阵行逐字落位；产出面 = C4）。
#[derive(Debug)]
pub struct Bucketed {
    pub per_second: Vec<u64>,
    pub bytes_total: u64,
}

/// 体检元信息（plan 契约矩阵行落位 + 2026-10-03 修订增 fast 档）。tier 取值三种：
/// `layer_a_only` / `fast`（deep=false 单向短测）/ `full`（deep 双向+环回+冷却）；
/// layer_c=None 即降级标注面——对照腿缺席的诚实呈现。
#[derive(Debug)]
pub struct CheckupMeta {
    pub started_ms: u64,
    pub duration_ms: u64,
    pub tier: &'static str,
    pub bytes_up_est: u64,
    pub bytes_down_est: u64,
}

/// 体检总报告（plan 契约矩阵行逐字落位）。layer_c 仅 full 档产出。
#[derive(Debug)]
pub struct CheckupReport {
    pub layer_a: LayerAReport,
    pub layer_b: LayerBReport,
    pub layer_c: Option<LayerCReport>,
    pub meta: CheckupMeta,
}

// ---- 冷却门禁（C4 ④；plan 契约矩阵冷却行） ----

/// 冷却窗状态（plan 契约矩阵行逐字：`pub struct Cooldown { until: Instant }`）。
/// 引擎级单槽：深度档收尾 `until = now + 5s`；`run_checkup` 起点未到期 →
/// `CooldownActive`。
pub struct Cooldown {
    until: Instant,
}

/// 深度档冷却窗（契约 5s）。
const COOLDOWN_WINDOW: Duration = Duration::from_secs(5);

/// 引擎级冷却单槽。并发形态裁定（首跑核实记录）：`Mutex<Option<Cooldown>>`——
/// Instant 非原子不可 AtomicU64 承载，Option 承载「从未跑过深度档」初态；临界区
/// 全内存读写零 await，std Mutex 足矣（recv_answer 取消表同判例）。
static COOLDOWN: Mutex<Option<Cooldown>> = Mutex::new(None);

/// 冷却门前检（plan 契约行：run_checkup 起点未到期 → CooldownActive；Cancel 门前检
/// 先于此——已取消的体检不应再报 CooldownActive，归因唯一性）。
pub(crate) fn cooldown_gate() -> Result<(), CheckupError> {
    let slot = COOLDOWN.lock().unwrap();
    if let Some(cd) = slot.as_ref() {
        if Instant::now() < cd.until {
            return Err(CheckupError::CooldownActive);
        }
    }
    Ok(())
}

/// 深度档收尾（run_checkup deep 臂终局调用）：set until = now + 5s。探测 socket
/// 全部为调用域内绑定（各 layer 自 bind、返回即 drop）——「drop/重绑探测 socket」
/// 由函数作用域天然完成，引擎无长命探测 socket 需显式处置。
fn arm_cooldown() {
    *COOLDOWN.lock().unwrap() = Some(Cooldown {
        until: Instant::now() + COOLDOWN_WINDOW,
    });
}

/// 体检状态机入口（plan 契约行逐字：三层顺序 + Failed 短路 + Cancel 传播）。
///
/// 状态（C2 骨架 + C3 Layer B + C4 Layer C）：
/// - Cancel 门前检先于冷却门——已取消的体检不应再报 CooldownActive（归因唯一性）；
/// - Layer A 软失败（UDP 不通/STUN 不可达）不短路——诊断报告自带 UdpBlocked/Unknown
///   归因位承载；硬失败仅 Cancelled（Cancelled 传播见 src/layer_a.rs 各 await 点）；
/// - Layer B = layer_b::probe_candidates 真调用（C3）；UDP 面死门（Layer A
///   udp_outbound=false）跳过探测且不计 budget_exhausted；
/// - Layer C（C4 + 契约修订）：fast 档 = SendToRecv 单向 10s；deep 档 = 双向 30s +
///   环回腿 + 收尾冷却布防。直连腿失败 → layer_c=None 降级，不整体失败（对照腿
///   缺席=诚实呈现）；环回腿缺席/失败仅 relay_loop=None（直连不陪葬，跨版本兼容）；
///   Cancelled 唯一穿透（禁降级吞取消）。
pub async fn run_checkup(
    opts: CheckupOptions,
    cancel: CancellationToken,
) -> Result<CheckupReport, CheckupError> {
    if cancel.is_cancelled() {
        return Err(CheckupError::Cancelled);
    }
    cooldown_gate()?;
    let started_ms = unix_ms();
    // 无会话模式：空 STUN 配置回退 DEFAULT_STUN_SERVERS（同源依据见常量注）
    let stun_servers = if opts.stun_servers.is_empty() {
        DEFAULT_STUN_SERVERS.iter().map(|s| s.to_string()).collect()
    } else {
        opts.stun_servers.clone()
    };
    let (layer_a, bytes_up_est, bytes_down_est) = layer_a::probe(&stun_servers, &cancel).await?;
    if !opts.layer_a_only {
        // Layer B（C3）：tag=CheckupOptions.session_tag 透传（与 probe_responder
        // expected_tag 同源——recv_answer.rs:373 demux_tag(&sid)，壳注入同值）；
        // Ta/预算 = 生产常量（契约 Ta=50ms 错峰 / 总预算 10s 硬顶）。
        // UDP 面门（C3 审查 M-2）：Layer A 已判 udp_outbound=false 时跳过探测——
        // 候选保持 undetermined 且不计预算耗尽（本端环境故障≠预算耗尽，FR-9.3
        // 归因不混淆；layer_b 内 bind 失败同为双错罕见残余，见其注释）。
        let results = if layer_a.udp_outbound {
            layer_b::probe_candidates(
                &opts.cands,
                opts.session_tag,
                layer_b::LAYER_B_TA,
                layer_b::LAYER_B_BUDGET,
                &cancel,
            )
            .await
        } else {
            opts.cands
                .iter()
                .map(|c| CandResult {
                    addr: c.addr,
                    reachable: None,
                    rtt_ms: None,
                    punch_time_ms: None,
                })
                .collect()
        };
        if cancel.is_cancelled() {
            return Err(CheckupError::Cancelled);
        }
        // budget_exhausted 派生：有探针口的候选仍未决 = 预算耗尽未决（probe_port=None
        // 的「未公告」候选同为 None 但不占此式；zip 按位对齐 probe_candidates 等长同序
        // 契约）。UDP 面死门下不计（C3 审查 M-2：环境故障不冒充预算耗尽）。
        let budget_exhausted = layer_a.udp_outbound
            && opts
                .cands
                .iter()
                .zip(results.iter())
                .any(|(c, r)| c.probe_port.is_some() && r.reachable.is_none());
        let layer_b_report = LayerBReport {
            results,
            budget_exhausted,
        };
        // Layer C（C4 + 2026-10-03 契约修订）：档位→参数派生——
        // fast 档（deep=false 且非 layer_a_only）= 仅 SendToRecv 单向 10s，无环回无冷却；
        // deep 档（deep=true）= 双向各 30s + 环回腿 + 收尾冷却 5s 布防。
        // 直连两腿任一失败 → layer_c=None；环回腿缺席/失败仅 relay_loop=None（直连
        // 不陪葬）；Cancelled 唯一穿透（禁降级吞取消）。probe_selfharm_note = 探测
        // 可能触发 QoS 的不确定标注位（R1）——测速腿在场即标 true。
        let layer_c = if opts.deep {
            let lc = match layer_c::direct_target(
                &layer_b_report.results,
                &opts.cands,
                opts.session_tag,
            ) {
                None => None, // 无可达直连候选 → 直连腿缺席
                Some(target) => {
                    let s2r = layer_c::measure_direct(
                        &target,
                        layer_c::Direction::SendToRecv,
                        layer_c::LAYER_C_DUR,
                        &cancel,
                    )
                    .await;
                    if matches!(s2r, Err(CheckupError::Cancelled)) {
                        return Err(CheckupError::Cancelled);
                    }
                    let r2s = layer_c::measure_direct(
                        &target,
                        layer_c::Direction::RecvToSend,
                        layer_c::LAYER_C_DUR,
                        &cancel,
                    )
                    .await;
                    if matches!(r2s, Err(CheckupError::Cancelled)) {
                        return Err(CheckupError::Cancelled);
                    }
                    // 环回腿：票对缺席/腿失败 → None（直连两腿照产——跨版本兼容）
                    let relay_loop = match opts.relay.as_ref() {
                        None => None,
                        Some(leg) => {
                            match layer_c::measure_relay_loop(leg, layer_c::LAYER_C_DUR, &cancel)
                                .await
                            {
                                Ok(b) => Some(b),
                                Err(CheckupError::Cancelled) => {
                                    return Err(CheckupError::Cancelled)
                                }
                                Err(_) => None,
                            }
                        }
                    };
                    match (s2r, r2s) {
                        (Ok(a), Ok(b)) => Some(LayerCReport {
                            send_to_recv: a,
                            recv_to_send: b,
                            relay_loop,
                            probe_selfharm_note: true,
                        }),
                        _ => None, // 直连腿失败 → 整层降级（诚实呈现）
                    }
                }
            };
            // 深度档收尾：冷却布防（契约——5s 内二次起跑 CooldownActive）。Cancelled
            // 已在上方穿透返回不布防——取消非「跑完一次深度档」。
            arm_cooldown();
            lc
        } else {
            // fast 档：仅 SendToRecv 单向短测；relay_loop=None + recv_to_send 空桶
            // （30 格零填充——不跑的腿诚实零值非缺测伪造）；无冷却布防
            match layer_c::direct_target(&layer_b_report.results, &opts.cands, opts.session_tag) {
                None => None,
                Some(target) => {
                    match layer_c::measure_direct(
                        &target,
                        layer_c::Direction::SendToRecv,
                        layer_c::LAYER_C_FAST_DUR,
                        &cancel,
                    )
                    .await
                    {
                        Err(CheckupError::Cancelled) => return Err(CheckupError::Cancelled),
                        Err(_) => None,
                        Ok(a) => Some(LayerCReport {
                            send_to_recv: a,
                            recv_to_send: layer_c::empty_bucketed(),
                            relay_loop: None,
                            probe_selfharm_note: true,
                        }),
                    }
                }
            }
        };
        // meta 计量：Layer C 实测字节计入估算（发送腿计 up；接收腿+环回回读计 down）
        let (up, down) = match &layer_c {
            Some(lc) => (
                bytes_up_est.saturating_add(lc.send_to_recv.bytes_total),
                bytes_down_est
                    .saturating_add(lc.recv_to_send.bytes_total)
                    .saturating_add(lc.relay_loop.as_ref().map(|b| b.bytes_total).unwrap_or(0)),
            ),
            None => (bytes_up_est, bytes_down_est),
        };
        let meta = CheckupMeta {
            started_ms,
            duration_ms: unix_ms().saturating_sub(started_ms),
            // tier 三值（C2 二值 + 2026-10-03 修订增 fast）：layer_a_only / fast / full；
            // layer_c=None 即降级标注面（对照腿缺席的诚实呈现）
            tier: if opts.deep { "full" } else { "fast" },
            bytes_up_est: up,
            bytes_down_est: down,
        };
        return Ok(CheckupReport {
            layer_a,
            layer_b: layer_b_report,
            layer_c,
            meta,
        });
    }
    let meta = CheckupMeta {
        started_ms,
        duration_ms: unix_ms().saturating_sub(started_ms),
        tier: "layer_a_only",
        bytes_up_est,
        bytes_down_est,
    };
    Ok(CheckupReport {
        layer_a,
        layer_b: LayerBReport {
            results: Vec::new(),
            budget_exhausted: false,
        },
        layer_c: None,
        meta,
    })
}

/// epoch 毫秒（meta 时间戳；系统时钟回拨等病态处取 0，只损时长统计不损主面）。
fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试串行锚（tokio Mutex 可跨 await——clippy await_holding_lock 只盯 std 锁）：
    /// 冷却单槽是引擎级静态，过 run_checkup 门的测试（layer_a loopback/midflight +
    /// 本模块冷却二次起跑）共用此锁，防并行线程互踩冷却窗。
    pub(crate) async fn checkup_seq() -> tokio::sync::MutexGuard<'static, ()> {
        static SEQ: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        SEQ.lock().await
    }

    /// 测试复位：清冷却槽（armed 残留禁污染同进程后续测试/重跑）。
    pub(crate) fn cooldown_reset_for_test() {
        *COOLDOWN.lock().unwrap() = None;
    }

    /// 仿 stunobs ServeAlt 的 mock 服务器（layer_a::tests::mock_serve 同构——跨模块
    /// 测试件无复用通道，两份各自锚定，语义漂移由测试互证暴露；recv_answer 裁定 2
    /// 同形复制判例）：普通 Binding 本口回包；CHANGE-PORT 由备口回包；change-ip 拒。
    async fn mock_serve(
        sock: std::sync::Arc<tokio::net::UdpSocket>,
        alt: Option<std::sync::Arc<tokio::net::UdpSocket>>,
    ) {
        let mut buf = [0u8; 1500];
        loop {
            let (n, src) = match sock.recv_from(&mut buf).await {
                Ok(x) => x,
                Err(_) => return,
            };
            let pkt = &buf[..n];
            let Some(txn) = stun::extract_txn_id(pkt) else {
                continue;
            };
            let resp = stun::build_success_response(src, &txn);
            match stun::change_request_flags(pkt) {
                // change-ip 参与 → decline（单 IP 观测面口径）
                Some(flags) if flags & stun::CHANGE_IP_FLAG != 0 => continue,
                Some(_) => {
                    if let Some(alt) = &alt {
                        let _ = alt.send_to(&resp, src).await; // viaAlt：内容不变仅换 socket
                    }
                }
                None => {
                    let _ = sock.send_to(&resp, src).await;
                }
            }
        }
    }

    /// 双口 mock（主/备各挂一 serve 循环）。
    async fn spawn_mock_pair() -> (SocketAddr, SocketAddr) {
        let a = std::sync::Arc::new(tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let b = std::sync::Arc::new(tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let (addr_a, addr_b) = (a.local_addr().unwrap(), b.local_addr().unwrap());
        tokio::spawn(mock_serve(a.clone(), Some(b.clone())));
        tokio::spawn(mock_serve(b, None));
        (addr_a, addr_b)
    }

    fn deep_opts(main: SocketAddr, alt: SocketAddr) -> CheckupOptions {
        CheckupOptions {
            session_tag: [0u8; 16],
            cands: Vec::new(),
            stun_servers: vec![main.to_string(), alt.to_string()],
            relay: None,
            deep: true,
            layer_a_only: false,
        }
    }

    /// C4 ④：深度档收尾布防冷却窗，门禁期内二次起跑必须 CooldownActive；复位后
    /// 门禁放行。附带断言深度档 relay=None 降级语义（layer_c=None + tier=full）。
    #[tokio::test]
    async fn cooldown_second_run_rejected_after_deep() {
        let _seq = checkup_seq().await;
        let (main, alt) = spawn_mock_pair().await;
        let report = run_checkup(deep_opts(main, alt), CancellationToken::new())
            .await
            .expect("深度档（relay=None 降级路径）必须完成");
        assert!(
            report.layer_c.is_none(),
            "relay=None → layer_c=None（对照腿缺席降级）"
        );
        assert_eq!(report.meta.tier, "full");
        // 门禁期内二次起跑：起点门禁直接拒绝（gate 先于 Layer A——不触网不建 socket）
        let started = std::time::Instant::now();
        let err = run_checkup(deep_opts(main, alt), CancellationToken::new())
            .await
            .expect_err("门禁期内二次起跑必须被拒");
        assert!(matches!(err, CheckupError::CooldownActive), "got {err:?}");
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "门前检须即时，took {:?}",
            started.elapsed()
        );
        cooldown_reset_for_test();
        assert!(cooldown_gate().is_ok(), "复位后门禁必须放行");
    }
}
