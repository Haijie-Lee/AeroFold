//! aerofold-checkup —— 链路体检引擎 crate（PC-02 C2/C3）：三层状态机骨架 + Layer A
//! 本机画像（网卡/MTU/默认出口/UDP 出站+STUN RTT/RFC5780-lite NAT 分类/CGNAT+
//! 多层启发）+ Layer B 逐候选探测（src/layer_b.rs，C3 落地）。plan =
//! docs/plans/2026-10-03-pc02-link-checkup-plan.md；错误归因枚举对齐 FR-9.3。
//! Layer C 函数面（measure_direct/measure_relay_loop）归 C4——run_checkup 的
//! Layer C 段仍为 todo!() 占位。
//!
//! 零新外部依赖（workspace 钉版纪律）：STUN 编解码 crate 内自实现（src/stun.rs，
//! 协议参照 server/internal/stunobs/）；取消令牌为 tokio::sync::Notify 自封装
//! （src/cancel.rs）——仓内无 tokio_util 依赖（grep 核实 + Cargo.lock 零命中），
//! 按 brief 预案走自封装并记 concern。

mod cancel;
mod ifaces;
mod layer_a;
mod layer_b;
mod stun;

pub use cancel::CancellationToken;
pub use layer_b::{probe_candidates, PROBE_PACKETS};

use std::net::SocketAddr;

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

/// Layer C 报告（plan 契约矩阵行逐字落位；产出面 = C4）。
#[derive(Debug)]
pub struct LayerCReport {
    pub send_to_recv: Bucketed,
    pub recv_to_send: Bucketed,
    pub relay_loop: Bucketed,
    pub probe_selfharm_note: bool,
}

/// 分桶计量（plan 契约矩阵行逐字落位；产出面 = C4）。
#[derive(Debug)]
pub struct Bucketed {
    pub per_second: Vec<u64>,
    pub bytes_total: u64,
}

/// 体检元信息（plan 契约矩阵行逐字落位）。tier 取值本任务产出两种：
/// `layer_a_only` / `full`（C3/C4 落地后 full 路径才可达）。
#[derive(Debug)]
pub struct CheckupMeta {
    pub started_ms: u64,
    pub duration_ms: u64,
    pub tier: &'static str,
    pub bytes_up_est: u64,
    pub bytes_down_est: u64,
}

/// 体检总报告（plan 契约矩阵行逐字落位）。layer_c 仅 full 档（C4）产出。
#[derive(Debug)]
pub struct CheckupReport {
    pub layer_a: LayerAReport,
    pub layer_b: LayerBReport,
    pub layer_c: Option<LayerCReport>,
    pub meta: CheckupMeta,
}

/// 冷却门前检（plan 契约行：CooldownActive 门前检——冷却实现属 C4，本任务空骨架）。
/// C4 落地时改为查上次 run_checkup 完成时戳并在冷却窗内返回 CooldownActive。
pub(crate) fn cooldown_gate() -> Result<(), CheckupError> {
    Ok(())
}

/// 体检状态机入口（plan 契约行逐字：三层顺序 + Failed 短路 + Cancel 传播）。
///
/// 状态（C2 骨架 + C3 Layer B）：
/// - Cancel 门前检先于冷却门——已取消的体检不应再报 CooldownActive（归因唯一性）；
/// - Layer A 软失败（UDP 不通/STUN 不可达）不短路——诊断报告自带 UdpBlocked/Unknown
///   归因位承载；硬失败仅 Cancelled（Cancelled 传播见 src/layer_a.rs 各 await 点）；
/// - Layer B = layer_b::probe_candidates 真调用（C3）；probe_candidates 契约返回
///   Vec 无 Err 位，Cancelled 归因经取消位在此补（禁静默吞——layer_a 同纪律）；
/// - Layer C 段 = todo!() 占位（C4 落地）；layer_a_only=true 路径本任务全通。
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
        // Layer C（双向吞吐+中继环回）= C4 落地；落地前 full 档到此硬停（禁静默降级
        // 成缺 Layer C 的「完整」报告——诚实呈现 FR-9.14）。Layer B 已决结果随 panic
        // 消息带出（诊断可用）。
        todo!("Layer C 由 C4 落地（Layer B 已决：{layer_b_report:?}）")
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
