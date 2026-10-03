//! PC-02 C6 壳命令接线：体检命令面三件（checkup_run / checkup_profile_valid /
//! network_cost_hint）+ 取消链（前端 emit `checkup-cancel` → CancellationToken）+
//! 进度事件（emit `checkup-progress` 四态值域）+ 取票注入 + path profile 落盘。
//! plan = docs/plans/2026-10-03-pc02-link-checkup-plan.md 任务块 C6。
//!
//! 实现形态裁定（首跑核实记录，详见 task-C6-report.md）：
//! 1. **进度为壳侧派生**（plan/仓库冲突裁定「以仓库为准+记 concern」）：brief/
//!    plan A-F3 要求 CheckupOptions.progress mpsc 通道由引擎 emit ProgressEvent，
//!    但 C2 落地的引擎 CheckupOptions 无 progress 字段（crates/aerofold-checkup
//!    lib.rs:96 全字段核）——壳无法内嵌观测点，退而按 plan 钉死的派生规则从
//!    CheckupReport 合成序列：起手 emit A running（三层顺序 A→B→C 钉死），Ok 归来
//!    按派生规则发终态序（A 终态→B running/终态→C running/终态），Err 归来对当前层
//!    （壳侧唯一在册 running=A）补发 failed。代价=进度非实时（跑完即收全序），
//!    引擎侧补 progress 通道后可平替（concern 记 report）。
//! 2. **成本 API 自写薄封装**（brief 决策点 6 降级臂）：tauri-plugin-network 不在
//!    依赖树（Cargo.toml 全文核零命中），GetConnectionCost（WinRT）不可经既有面
//!    调用；取 GetNetworkConnectivityHint（iphlpapi 平面 API，netioapi.h，Win10
//!    1709+——WebView2 平台下限 1803 之上）自写 FFI，同枚举域（NLM_COST_*）。
//!    不可用降级=恒 metered 确认（brief 逐字），ifaces.rs:127 手卷 FFI 判例同款。
//! 3. **取消令牌单槽**（recv_answer 取消表同构）：全局 Mutex<Option<CancellationToken>>
//!    而非 tauri State——cancel_running_checkup 必须可无 AppHandle 调用（单测直调
//!    + setup 注册的 listener 闭包），临界区全内存零 await。

use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use aerofold_checkup::{
    load_valid, save, CancellationToken, CandProbe, CheckupError, CheckupOptions, CheckupReport,
    LayerAReport, LayerBReport, LayerCReport, NatType, PathProfile, RelayLeg, PATH_PROFILE_FILE,
    PATH_PROFILE_TTL_MS,
};
use aerofold_transport_quic::punch::demux_tag;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use tauri::Emitter;

use crate::commands::{self, CmdError};
use crate::rest::RestClient;

/// 事件名常量（单源）：前端 `listen("checkup-progress")` / `emit("checkup-cancel")`
/// 同名（recv_answer.rs:38 RECV_EVENT 判例）。
pub const CHECKUP_PROGRESS_EVENT: &str = "checkup-progress";
pub const CHECKUP_CANCEL_EVENT: &str = "checkup-cancel";

// ---- 进度事件值域（plan 契约行逐字：layer "A"|"B"|"C" × state 四态小写） ----

/// 层名（serde 形态=大写单字母，契约值域逐字）。
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressLayer {
    #[serde(rename = "A")]
    A,
    #[serde(rename = "B")]
    B,
    #[serde(rename = "C")]
    C,
}

/// 状态（serde 小写形态；**Failed=壳侧专有**——run_checkup Err 归来壳补发，引擎不产）。
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressState {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "ok")]
    Ok,
    #[serde(rename = "degraded")]
    Degraded,
    #[serde(rename = "failed")]
    Failed,
}

/// checkup-progress 载荷（值域契约行逐字 `{ layer, state }`；无 sid/无地址面——
/// G3/G4 结构性封口，安全断言见 tests::progress_surfaces_never_leak_sid）。
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckupProgress {
    pub layer: ProgressLayer,
    pub state: ProgressState,
}

pub(crate) fn prog(layer: ProgressLayer, state: ProgressState) -> CheckupProgress {
    CheckupProgress { layer, state }
}

// ---- 报告 DTO（契约行：报告结构体 serde 平铺，Option 直通；无任何 sid/ticket 面
// ——G3/G4 结构性封口，安全断言见 tests::progress_surfaces_never_leak_sid） ----

/// 体检总报告 DTO（字段=CheckupReport 逐键平铺，serde snake_case 零改写）。
#[derive(Serialize, Debug)]
pub struct CheckupReportDto {
    pub layer_a: LayerAReportDto,
    pub layer_b: LayerBReportDto,
    /// fast 档/直连两腿败 → None 直通（前端 null=诚实缺席，非错误）。
    pub layer_c: Option<LayerCReportDto>,
    pub meta: CheckupMetaDto,
}

#[derive(Serialize, Debug)]
pub struct LayerAReportDto {
    pub ipv4_private: Vec<String>,
    pub ipv6_gua: Vec<String>,
    pub mtu: Option<u32>,
    pub default_route: Option<String>,
    pub udp_outbound: bool,
    pub signaling_rtt_ms: Option<u32>,
    /// 小写 snake 字符串（TS 面映射文案；NatType 无契约 JSON 钉值，取 serde 惯例
    /// 小写形态——映射单源 nat_type_str，禁散落）。
    pub nat_type: String,
    pub cgnat: bool,
    pub multi_nat_heuristic: Option<bool>,
}

#[derive(Serialize, Debug)]
pub struct LayerBReportDto {
    pub results: Vec<CandResultDto>,
    pub budget_exhausted: bool,
}

#[derive(Serialize, Debug)]
pub struct CandResultDto {
    /// `ip:port` 形态（SocketAddr Display；报告卡路径表展示面）。
    pub addr: String,
    /// None=undetermined（未公告/预算耗尽——归因区分在展示层按 budget_exhausted）。
    pub reachable: Option<bool>,
    pub rtt_ms: Option<u32>,
    /// 纯预测值（引擎 doc 钉：禁作建链承诺）。
    pub punch_time_ms: Option<u32>,
}

#[derive(Serialize, Debug)]
pub struct LayerCReportDto {
    pub send_to_recv: BucketedDto,
    pub recv_to_send: BucketedDto,
    pub relay_loop: Option<BucketedDto>,
    pub probe_selfharm_note: bool,
}

#[derive(Serialize, Debug)]
pub struct BucketedDto {
    pub per_second: Vec<u64>,
    pub bytes_total: u64,
}

#[derive(Serialize, Debug)]
pub struct CheckupMetaDto {
    pub started_ms: u64,
    pub duration_ms: u64,
    pub tier: &'static str,
    pub bytes_up_est: u64,
    pub bytes_down_est: u64,
}

impl From<&CheckupReport> for CheckupReportDto {
    fn from(r: &CheckupReport) -> Self {
        CheckupReportDto {
            layer_a: LayerAReportDto {
                ipv4_private: r.layer_a.ipv4_private.clone(),
                ipv6_gua: r.layer_a.ipv6_gua.clone(),
                mtu: r.layer_a.mtu,
                default_route: r.layer_a.default_route.clone(),
                udp_outbound: r.layer_a.udp_outbound,
                signaling_rtt_ms: r.layer_a.signaling_rtt_ms,
                nat_type: nat_type_str(r.layer_a.nat_type).to_string(),
                cgnat: r.layer_a.cgnat,
                multi_nat_heuristic: r.layer_a.multi_nat_heuristic,
            },
            layer_b: LayerBReportDto {
                results: r
                    .layer_b
                    .results
                    .iter()
                    .map(|c| crate::checkup::CandResultDto {
                        addr: c.addr.to_string(),
                        reachable: c.reachable,
                        rtt_ms: c.rtt_ms,
                        punch_time_ms: c.punch_time_ms,
                    })
                    .collect(),
                budget_exhausted: r.layer_b.budget_exhausted,
            },
            layer_c: r.layer_c.as_ref().map(|c| LayerCReportDto {
                send_to_recv: BucketedDto {
                    per_second: c.send_to_recv.per_second.clone(),
                    bytes_total: c.send_to_recv.bytes_total,
                },
                recv_to_send: BucketedDto {
                    per_second: c.recv_to_send.per_second.clone(),
                    bytes_total: c.recv_to_send.bytes_total,
                },
                relay_loop: c.relay_loop.as_ref().map(|b| BucketedDto {
                    per_second: b.per_second.clone(),
                    bytes_total: b.bytes_total,
                }),
                probe_selfharm_note: c.probe_selfharm_note,
            }),
            meta: CheckupMetaDto {
                started_ms: r.meta.started_ms,
                duration_ms: r.meta.duration_ms,
                tier: r.meta.tier,
                bytes_up_est: r.meta.bytes_up_est,
                bytes_down_est: r.meta.bytes_down_est,
            },
        }
    }
}

/// NatType → 小写 snake 字符串（全变体穷尽；新增变体漏臂即编译错）。
fn nat_type_str(n: NatType) -> &'static str {
    match n {
        NatType::Public => "public",
        NatType::FullCone => "full_cone",
        NatType::RestrictedCone => "restricted_cone",
        NatType::PortRestricted => "port_restricted",
        NatType::Symmetric => "symmetric",
        NatType::UdpBlocked => "udp_blocked",
        NatType::Unknown => "unknown",
    }
}

// ---- 进度派生规则（plan 契约行钉死；引擎侧通道缺席——见模块 doc 裁定 1） ----

/// Layer A 终态：Ok = udp_outbound 且 nat_type ∉ {UdpBlocked, Unknown}，其余 Degraded。
fn layer_a_state(a: &LayerAReport) -> ProgressState {
    if a.udp_outbound && !matches!(a.nat_type, NatType::UdpBlocked | NatType::Unknown) {
        ProgressState::Ok
    } else {
        ProgressState::Degraded
    }
}

/// Layer B 终态：Ok = 任一 reachable=Some(true)；全未公告/全超时/预算耗尽 → Degraded。
fn layer_b_state(b: &LayerBReport) -> ProgressState {
    if b.results.iter().any(|r| r.reachable == Some(true)) {
        ProgressState::Ok
    } else {
        ProgressState::Degraded
    }
}

/// Layer C 终态：Ok = 直连双腿齐（layer_c=Some 结构保证）且环回腿在场；
/// relay_loop=None → Degraded（对照腿缺席，C9 取票失败亦归此）；layer_c=None
/// （直连两腿败）→ Degraded。注：fast 档引擎恒不跑环回 → C 恒 Degraded =
/// 契约字面语义（快速档即对照腿缺席的诚实呈现；C7 展示按 tier 区分文案）。
fn layer_c_state(layer_c: Option<&LayerCReport>) -> ProgressState {
    match layer_c {
        Some(c) if c.relay_loop.is_some() => ProgressState::Ok,
        _ => ProgressState::Degraded,
    }
}

/// Ok 归来进度序列：A 终态 → B running/终态 → C running/终态；layer_a_only
/// 只发 A 终态（B/C 不 emit——派生规则逐字）。起手 A running 由 run_with_token
/// 实时发（全序 = [A running] ++ 本序列）。
pub(crate) fn progress_sequence(
    report: &CheckupReport,
    layer_a_only: bool,
) -> Vec<CheckupProgress> {
    let mut seq = vec![prog(ProgressLayer::A, layer_a_state(&report.layer_a))];
    if !layer_a_only {
        seq.push(prog(ProgressLayer::B, ProgressState::Running));
        seq.push(prog(ProgressLayer::B, layer_b_state(&report.layer_b)));
        seq.push(prog(ProgressLayer::C, ProgressState::Running));
        seq.push(prog(
            ProgressLayer::C,
            layer_c_state(report.layer_c.as_ref()),
        ));
    }
    seq
}

// ---- 成本提示（network_cost_hint 契约行） ----

/// `pub struct CostHint { pub metered: bool, pub known: bool }`（契约逐字）。
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CostHint {
    pub metered: bool,
    pub known: bool,
}

/// NLM_COST_*（netioapi.h NL_NETWORK_CONNECTIVITY_COST_HINT，与 WinRT
/// NetworkCostType 同域）→ CostHint：
/// - Unknown(0)：蜂窝等无法定类 → (metered, !known)——诚实优先，不冒充确认；
/// - Unrestricted(1)：不限量 → (!metered, known)；
/// - Fixed(2)/Variable(3)：计量网 → (metered, known)；
/// - None（API 不可用/非 Windows）：降级=恒 metered 确认（brief 决策点 6 逐字）。
fn cost_hint_from_raw(raw: Option<u8>) -> CostHint {
    match raw {
        Some(0) => CostHint {
            metered: true,
            known: false,
        },
        Some(1) => CostHint {
            metered: false,
            known: true,
        },
        Some(_) => CostHint {
            metered: true,
            known: true,
        },
        None => CostHint {
            metered: true,
            known: true,
        },
    }
}

/// GetNetworkConnectivityHint（iphlpapi 平面 API）薄封装 → NLM_COST 值。
/// 手卷 FFI（ifaces.rs GetAdaptersAddresses 判例同款——仓内无 windows crate/
/// tauri-plugin-network，零新依赖）。返回 None = 调用失败（降级面）。
///
/// 布局勘误（首跑实证）：结构非位域 union——nldef.h:282 实测为
/// `{ ConnectivityLevel: enum(4B), ConnectivityCost: enum(4B), 3×BOOLEAN }`
/// 共 12B；误按 1B 槽传参 = API 越界写 12B → 栈损坏 0xc0000005（本机
/// SDK 26100 nldef.h 逐字核对后修正，windows_cost_query 首跑曾红于 AV）。
#[cfg(windows)]
fn windows_cost_hint_raw() -> Option<u8> {
    /// nldef.h:282 NL_NETWORK_CONNECTIVITY_HINT 逐字段镜像（repr(C)，C 枚举=4B）。
    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct NlConnectivityHint {
        connectivity_level: u32,
        connectivity_cost: u32,
        approaching_data_limit: u8,
        over_data_limit: u8,
        roaming: u8,
    }
    // 布局保险（C6 审查 LOW）：误按 1B/位域改声明时编译期即红，不再靠运行时 AV
    const _: () = assert!(std::mem::size_of::<NlConnectivityHint>() == 12);
    #[link(name = "iphlpapi")]
    extern "system" {
        fn GetNetworkConnectivityHint(hint: *mut NlConnectivityHint) -> u32;
    }
    let mut hint = NlConnectivityHint::default();
    // 返回 NETIO_STATUS：非 0 = 查询不可用 → None（降级=恒 metered 确认）
    if unsafe { GetNetworkConnectivityHint(&mut hint) } != 0 {
        return None;
    }
    // NL_NETWORK_CONNECTIVITY_COST_HINT：Unknown=0/Unrestricted=1/Fixed=2/Variable=3
    u8::try_from(hint.connectivity_cost).ok()
}

/// network_cost_hint 壳（契约签名逐字：无入参无 Result——降级在值域内表达）。
#[tauri::command]
pub fn network_cost_hint() -> CostHint {
    #[cfg(windows)]
    let raw = windows_cost_hint_raw();
    #[cfg(not(windows))]
    let raw: Option<u8> = None;
    cost_hint_from_raw(raw)
}

// ---- 取消链：全局单槽令牌（recv_answer 取消表同构——临界区全内存零 await） ----

fn checkup_slot() -> &'static Mutex<Option<CancellationToken>> {
    static SLOT: OnceLock<Mutex<Option<CancellationToken>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

/// 起跑占位：签发本次 run 的取消令牌并入槽。已占位 = 上一次 run 在飞 → 拒双跑
///（防令牌换位使首跑取消链断头）。
pub(crate) fn arm_checkup_token() -> Result<CancellationToken, CmdError> {
    let mut guard = checkup_slot().lock().unwrap();
    if guard.is_some() {
        return Err(CmdError::internal("checkup already running"));
    }
    let token = CancellationToken::new();
    *guard = Some(token.clone());
    Ok(token)
}

/// 终局清槽（Ok/Err 双路同调）：下次 checkup_run 可重新占位。
pub(crate) fn clear_checkup_token() {
    *checkup_slot().lock().unwrap() = None;
}

/// checkup-cancel 事件 handler 体（setup 注册一次）：对在册 run 的令牌施放取消。
/// 返回是否确有 run 被取消（幂等：无在册返 false——recv_answer::cancel_answer 同式）。
pub(crate) fn cancel_running_checkup() -> bool {
    let token = checkup_slot().lock().unwrap().clone();
    match token {
        Some(t) => {
            t.cancel();
            true
        }
        None => false,
    }
}

/// 取消链单点注册（setup 时一次）：前端 `emit("checkup-cancel")` → 在册 run 令牌
/// cancel()。仓内事件方向先例=壳 emit/前端 listen（RECV_EVENT/SEND_EVENT 判例）；
/// 本件反向（前端 emit/壳 listen）——tauri::Listener::listen 为框架正典注册面，
/// 挂 lib.rs setup 与 keyring::start 同列（后台链启动区），一次注册无重入。
pub fn register_cancel_listener(app: tauri::AppHandle) {
    use tauri::Listener;
    let _id = app.listen(CHECKUP_CANCEL_EVENT, move |_| {
        cancel_running_checkup();
    });
}

// ---- 会话装配三腿（session 模式；各腿独立降级，主面不陪葬） ----

/// candidates GET 响应 wire 面（server candidates.go candidatesResponse 逐键；
/// 未消费键（type/priority）不落结构——serde 默认忽略未知键零噪音）。
#[derive(Deserialize)]
struct CandidatesResp {
    #[serde(default)]
    candidates: Vec<CandidateWire>,
}

#[derive(Deserialize)]
struct CandidateWire {
    ip: String,
    port: u16,
    /// 对端公告体检探针口（PC-02 C1 可选扩列）：omitted/0 = 缺席。
    #[serde(default)]
    probe_port: Option<u16>,
}

/// wire → CandProbe 纯映射（C6③）：probe_port 缺席/0 → None（C1「0=缺席」契约）；
/// 地址不可解析剔条（对端脏载荷防御，剔条不出错——Layer B 预算按在册候选计）。
fn map_cand_probe(wire: &[CandidateWire]) -> Vec<CandProbe> {
    wire.iter()
        .filter_map(|c| {
            let addr = SocketAddr::new(c.ip.parse::<IpAddr>().ok()?, c.port);
            Some(CandProbe {
                addr,
                probe_port: c.probe_port.filter(|p| *p != 0),
            })
        })
        .collect()
}

/// candidates GET（authed 统一层继承 401 自愈）→ CandProbe 组。失败降级空表
///（辅助面禁拖垮主面；G3：日志只落 code——reqwest Transport Display 内嵌完整
/// URL，candidates 路径含 session_id 全号）。
async fn fetch_candidates(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
    session_id: &str,
) -> Vec<CandProbe> {
    let rest = RestClient::with_identity(client.clone(), server, dir);
    match rest
        .authed_get_json::<CandidatesResp>(&format!("/api/v1/sessions/{session_id}/candidates"))
        .await
    {
        Ok(resp) => map_cand_probe(&resp.candidates),
        Err(e) => {
            eprintln!("checkup: candidates fetch degraded, code={}", e.code);
            Vec::new()
        }
    }
}

/// checkup/relay-offer 票对 wire 面（server checkup_relayoffer.go 响应逐字三键）。
#[derive(Deserialize)]
struct CheckupTicketPair {
    relay_urls: Vec<String>,
    host_ticket: String,
    guest_ticket: String,
}

/// 取票（C6④）：POST /api/v1/checkup/relay-offer {session_id} → RelayLeg。
/// 失败（含 404/429/网络面/身份失效）→ None 降级不整体失败（契约逐字）——
/// 引擎 relay=None 照跑照产，layer_c.relay_loop=None 即「对照腿缺席」诚实标注。
async fn fetch_relay_leg(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
    session_id: &str,
) -> Option<RelayLeg> {
    let rest = RestClient::with_identity(client.clone(), server, dir);
    match rest
        .authed_post_json::<CheckupTicketPair>(
            "/api/v1/checkup/relay-offer",
            &serde_json::json!({ "session_id": session_id }),
        )
        .await
    {
        Ok(pair) => Some(RelayLeg {
            relay_urls: pair.relay_urls,
            host_ticket: pair.host_ticket,
            guest_ticket: pair.guest_ticket,
            // 体检票对端点无 rate_hint 键（C9 响应恰三字段）——None=引擎默认窗
            rate_hint: None,
        }),
        Err(e) => {
            eprintln!("checkup: relay tickets unavailable, code={}", e.code);
            None
        }
    }
}

// ---- 命令内核（AppHandle 壳不入单测——commands.rs ⑤ 判例；核直调注入面） ----

/// epoch 毫秒（profile created_at_ms；时钟病态取 0——C5 unix_ms 同款）。
fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 当前默认出口 IP（route 变更门现取值）：UDP connect 8.8.8.8:80 锚——引擎
/// layer_a.rs:117 default_route_ip 同 idiom（crate 内 pub(crate) 不可跨面，壳侧
/// 同式 4 行；strict_direct.rs:454 lan_ip_via_connect 同判例）。不出数据包。
fn current_exit_ip() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect(SocketAddr::from(([8, 8, 8, 8], 80))).ok()?;
    Some(s.local_addr().ok()?.ip().to_string())
}

/// checkup_profile_valid 内核（C5 load_valid 现取值）：root=identity 同源目录
///（identity.rs:17-19 判例），cur_exit_ip=本端现取路由。
pub(crate) fn checkup_profile_valid_core(root: &Path) -> bool {
    load_valid(root, unix_ms(), current_exit_ip().as_deref()).is_some()
}

/// path profile 落盘（C6⑥）：exit_ip=Layer A default_route（跨 plan 复审 F4 钉：
/// 本地路由侧出口非公网映射）；report_digest=全 DTO serde 面 sha256（opaque 透传，
/// C5 doc 钉 C6 注入）。写失败补降级 stderr（C5 审查 LOW-1 折入；save 原语契约
/// 无 Result 面，壳侧以文件在场性核验——ifaces.rs:127 降级日志判例同款）。
fn save_path_profile(root: &Path, report: &CheckupReport) {
    let json = serde_json::to_string(&CheckupReportDto::from(report)).unwrap_or_default();
    let profile = PathProfile {
        created_at_ms: unix_ms(),
        report_digest: hex_sha256(json.as_bytes()),
        exit_ip: report.layer_a.default_route.clone(),
        ttl_ms: PATH_PROFILE_TTL_MS,
    };
    save(root, &profile);
    if !root.join(PATH_PROFILE_FILE).exists() {
        eprintln!("checkup: path profile save failed, degraded (next ok run rewrites)");
    }
}

fn hex_sha256(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// CheckupError → 变体名（G4 唯一出口，recv_error_code 判例：只取名不取 Display
/// ——Io/QuicFailed 的 Display 内嵌 io 全文/连接细节，可含绝对路径）。
fn checkup_error_name(e: &CheckupError) -> &'static str {
    match e {
        CheckupError::Io(_) => "Io",
        CheckupError::UdpBlocked => "UdpBlocked",
        CheckupError::StunTimeout => "StunTimeout",
        CheckupError::NoCandidates => "NoCandidates",
        CheckupError::PeerUnreachable => "PeerUnreachable",
        CheckupError::RelayUnreachable => "RelayUnreachable",
        CheckupError::ProbeTimeout => "ProbeTimeout",
        CheckupError::QuicFailed(_) => "QuicFailed",
        CheckupError::CooldownActive => "CooldownActive",
        CheckupError::Cancelled => "Cancelled",
    }
}

/// CheckupError → CmdError：本地态码（非契约码，IDENTITY_MISSING 判例同位）——
/// 取消/冷却可辨识供前端分诊，余 INTERNAL_ERROR 收口。
fn checkup_cmd_error(e: CheckupError) -> CmdError {
    let code = match &e {
        CheckupError::Cancelled => "CHECKUP_CANCELLED",
        CheckupError::CooldownActive => "CHECKUP_COOLDOWN",
        _ => "INTERNAL_ERROR",
    };
    CmdError {
        code: code.to_string(),
        message: checkup_error_name(&e).to_string(),
        retry_after_seconds: None,
    }
}

/// 命令内核（契约签名 `checkup_run(app, session_id, deep)` 的 AppHandle 剥离面）：
/// 占位令牌 → 组装+引擎+进度/落盘。
pub(crate) async fn checkup_run_core(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
    session_id: &str,
    deep: bool,
    progress: &(dyn Fn(CheckupProgress) + Send + Sync),
) -> Result<CheckupReportDto, CmdError> {
    let token = arm_checkup_token()?;
    // 清槽单点在 core 包络（Ok/Err 双路+一切早退 `?` 全覆盖——C6 审查 HIGH：
    // 身份闸早退曾绕过深层清槽致槽泄漏恒 "already running"）
    let out = run_with_token(client, dir, server, session_id, deep, token, progress).await;
    clear_checkup_token();
    out
}

/// 组装 + spawn + 终局面（占位清槽 Ok/Err 双路必达）。layer_a_only = session_id 空
///（C6⑦：设置页腿仅 Layer A，零 HTTP 免身份——FR-9.4 无需对端，注册前可用）。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_with_token(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
    session_id: &str,
    deep: bool,
    token: CancellationToken,
    // Send+Sync 限定：tauri async 命令 future 必须 Send（&T Send ⇐ T Sync）
    progress: &(dyn Fn(CheckupProgress) + Send + Sync),
) -> Result<CheckupReportDto, CmdError> {
    let layer_a_only = session_id.is_empty();
    // 会话模式需身份（authed 三腿前置闸，IDENTITY_MISSING 可辨识显错）；Layer
    // A-only 无出站免身份。先于 A running emit——无 run 不发 running
    if !layer_a_only {
        commands::identity_or_missing(dir)?;
    }
    // 起手层 A running（三层顺序 A→B→C 引擎钉死）
    progress(prog(ProgressLayer::A, ProgressState::Running));
    let (stun_servers, cands, relay) = if layer_a_only {
        (Vec::new(), Vec::new(), None)
    } else {
        // stun_servers=relay-offer 载荷既有解析面（fetch_relay_offer_core 复用，
        // commands.rs:2588 判例同源）；失败降级空表（引擎回退 DEFAULT_STUN_SERVERS）
        let stun = match commands::fetch_relay_offer_core(client, dir, server, session_id).await {
            Ok(offer) => offer.stun_servers,
            Err(e) => {
                eprintln!("checkup: stun config fetch degraded, code={}", e.code);
                Vec::new()
            }
        };
        let cands = fetch_candidates(client, dir, server, session_id).await;
        // 取票仅 deep 档（fast 档引擎不跑环回腿——零配额无谓消耗；限流桶与
        // pair accept 共享 KindReceiver 10/60s，省一颗是一颗）
        let relay = if deep {
            fetch_relay_leg(client, dir, server, session_id).await
        } else {
            None
        };
        (stun, cands, relay)
    };
    let opts = CheckupOptions {
        // session punch tag：demux_tag(&sid)（recv_answer.rs:384 应答侧同源同值
        // ——probe tag 匹配双端对齐，零新授权零 HTTP）
        session_tag: demux_tag(session_id),
        cands,
        stun_servers,
        relay,
        deep,
        layer_a_only,
    };
    // run_checkup spawn 在 tokio 后续句柄上（tokio::spawn = Handle::current().spawn
    // ——tauri async 命令运行于其 tokio 运行时）；终局清槽归 checkup_run_core
    // 包络单点（见其注释）
    let joined = tokio::spawn(run_checkup_task(opts, token.clone())).await;
    match joined {
        Ok(Ok(report)) => {
            for p in progress_sequence(&report, layer_a_only) {
                progress(p);
            }
            save_path_profile(dir, &report);
            Ok(CheckupReportDto::from(&report))
        }
        Ok(Err(e)) => {
            // Err 归来壳对当前层补发 failed（壳侧唯一在册 running=A——引擎无进度通道）
            progress(prog(ProgressLayer::A, ProgressState::Failed));
            Err(checkup_cmd_error(e))
        }
        Err(join) => {
            // spawn 面 panic：全文本走 stderr（排障），UI 面恒泛化文案（G4）
            eprintln!("checkup: task aborted: {join}");
            progress(prog(ProgressLayer::A, ProgressState::Failed));
            Err(CmdError::internal("checkup task aborted"))
        }
    }
}

/// spawn 体（独立 fn 使 JoinError 语义清晰；cancel 令牌克隆入任务）。
async fn run_checkup_task(
    opts: CheckupOptions,
    token: CancellationToken,
) -> Result<CheckupReport, CheckupError> {
    aerofold_checkup::run_checkup(opts, token).await
}

// ---- 命令壳三件（generate_handler 注册见 lib.rs；漏注册=command not found） ----

/// checkup_run 壳（契约签名逐字）：session_id 空 = Layer A-only（设置页腿）。
#[tauri::command]
pub async fn checkup_run(
    app: tauri::AppHandle,
    session_id: String,
    deep: bool,
) -> Result<CheckupReportDto, CmdError> {
    let dir = commands::resolve_identity_dir(&app)?;
    let client = crate::rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    let emit_app = app.clone();
    checkup_run_core(
        &client,
        &dir,
        &commands::server_base(),
        &session_id,
        deep,
        &move |p| {
            // emit 失败吞（通知语义禁拖慢体检主环，send_engine.rs:222 判例同款）
            let _ = emit_app.emit(CHECKUP_PROGRESS_EVENT, &p);
        },
    )
    .await
}

/// checkup_profile_valid 壳（契约签名逐字；C5 load_valid 现取值）。目录解析失败
/// 降级 false（无先验=诚实缺席语义，非故障上抛面）。
#[tauri::command]
pub fn checkup_profile_valid(app: tauri::AppHandle) -> bool {
    match commands::resolve_identity_dir(&app) {
        Ok(dir) => checkup_profile_valid_core(&dir),
        Err(e) => {
            eprintln!("checkup: profile valid check degraded, code={}", e.code);
            false
        }
    }
}

// ---- 测试件 ----

#[cfg(test)]
mod tests {
    use super::*;
    use aerofold_checkup::{Bucketed, CandResult, CheckupMeta};
    use std::path::PathBuf;
    use std::sync::Arc;
    use tokio::sync::Mutex as TokioMutex;
    use tokio::sync::MutexGuard as TokioMutexGuard;

    /// 测试串行锚（引擎 crate lib.rs checkup_seq 判例）：取消链/会话级用例共用
    /// 全局取消槽与引擎冷却槽——并行线程互踩防串。
    pub(crate) async fn test_seq() -> TokioMutexGuard<'static, ()> {
        static SEQ: TokioMutex<()> = TokioMutex::const_new(());
        SEQ.lock().await
    }

    /// 隔离临时目录（identity.rs temp_dir 判例：手卷唯一后缀，无 tempfile 依赖）。
    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "aerofold-checkup-test-{tag}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn test_client() -> reqwest::Client {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(2))
            .build()
            .unwrap()
    }

    /// 已注册身份（会话模式 authed 三腿前置闸要求）。
    fn seed_identity(dir: &Path) {
        let mut id = crate::identity::generate();
        id.device_id = "dev_checkup0000000000000".to_string();
        id.token = "tok-checkup".to_string();
        id.save(dir).unwrap();
    }

    // ---- 合成报告构造（进度派生规则的真值表输入） ----

    fn synth_layer_a(udp: bool, nat: NatType) -> LayerAReport {
        LayerAReport {
            ipv4_private: vec!["192.168.1.10".to_string()],
            ipv6_gua: vec![],
            mtu: Some(1500),
            default_route: Some("203.0.113.7".to_string()),
            udp_outbound: udp,
            signaling_rtt_ms: Some(23),
            nat_type: nat,
            cgnat: false,
            multi_nat_heuristic: None,
        }
    }

    fn synth_layer_b(reachable: Option<bool>) -> LayerBReport {
        LayerBReport {
            results: vec![CandResult {
                addr: "203.0.113.9:50001".parse().unwrap(),
                reachable,
                rtt_ms: reachable.map(|_| 42),
                punch_time_ms: reachable.map(|_| 88),
            }],
            budget_exhausted: false,
        }
    }

    fn synth_layer_c(relay_loop: bool) -> LayerCReport {
        LayerCReport {
            send_to_recv: Bucketed {
                per_second: vec![1; 30],
                bytes_total: 30,
            },
            recv_to_send: Bucketed {
                per_second: vec![2; 30],
                bytes_total: 60,
            },
            relay_loop: relay_loop.then(|| Bucketed {
                per_second: vec![3; 30],
                bytes_total: 90,
            }),
            probe_selfharm_note: true,
        }
    }

    fn synth_report(a: LayerAReport, b: LayerBReport, c: Option<LayerCReport>) -> CheckupReport {
        CheckupReport {
            layer_a: a,
            layer_b: b,
            layer_c: c,
            meta: CheckupMeta {
                started_ms: 1,
                duration_ms: 2,
                tier: "fast",
                bytes_up_est: 3,
                bytes_down_est: 4,
            },
        }
    }

    fn full_green_report() -> CheckupReport {
        synth_report(
            synth_layer_a(true, NatType::FullCone),
            synth_layer_b(Some(true)),
            Some(synth_layer_c(true)),
        )
    }

    /// 进度事件收集 sink（emit 面 AppHandle 壳不入单测——闭包收集判例）。
    type EventLog = Arc<Mutex<Vec<CheckupProgress>>>;

    fn event_sink(log: &EventLog) -> impl Fn(CheckupProgress) {
        let log = log.clone();
        move |p| log.lock().unwrap().push(p)
    }

    /// RED→GREEN 腿①：取消链端到端——前端 emit `checkup-cancel` → handler 体
    /// cancel_running_checkup() → 本次 run 的令牌置位 → run_with_token 引擎
    /// cancel 门前检（先于冷却门/先于 Layer A 零出站）→ Err(CHECKUP_CANCELLED)；
    /// 进度面 = A running 起手 + Err 补发当前层 failed。
    #[tokio::test]
    async fn cancel_chain_end_to_end() {
        let _seq = test_seq().await;
        let token = arm_checkup_token().expect("idle slot must arm");
        assert!(cancel_running_checkup(), "handler 必须命中在册 run");
        assert!(token.is_cancelled(), "令牌必须已置取消位");

        let log: EventLog = Arc::new(Mutex::new(Vec::new()));
        let dir = temp_dir("cancel");
        let client = test_client();
        let err = run_with_token(
            &client,
            &dir,
            "http://127.0.0.1:1",
            "",
            false,
            token.clone(),
            &event_sink(&log),
        )
        .await
        .expect_err("已取消的体检必须 Err");
        assert_eq!(err.code, "CHECKUP_CANCELLED", "取消必须可辨识: {err:?}");
        let ev = log.lock().unwrap().clone();
        assert_eq!(
            ev,
            vec![
                prog(ProgressLayer::A, ProgressState::Running),
                prog(ProgressLayer::A, ProgressState::Failed),
            ],
            "A running 起手 + Err 补发当前层 failed: {ev:?}"
        );
        clear_checkup_token();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// C6 审查 HIGH：身份闸 `?` 早退不得泄漏取消槽——IDENTITY_MISSING 后再次
    /// checkup_run_core 必须仍可起跑（同错重现），不得恒 "checkup already
    /// running"（清槽单点移 checkup_run_core 包络后，一切早退路径全覆盖）。
    #[tokio::test]
    async fn identity_gate_failure_does_not_leak_slot() {
        let _seq = test_seq().await;
        let dir = temp_dir("idgate");
        let client = test_client();
        let log: EventLog = Arc::new(Mutex::new(Vec::new()));
        for i in 0..2 {
            let err = checkup_run_core(
                &client,
                &dir,
                "http://127.0.0.1:1",
                "sess_probe_leak",
                false,
                &event_sink(&log),
            )
            .await
            .expect_err("无身份会话模式必须显错");
            assert_eq!(err.code, "IDENTITY_MISSING", "第{}次: {err:?}", i + 1);
        }
        clear_checkup_token();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// RED→GREEN 腿②：进度序列全序断言（plan 契约行派生规则逐字）——
    /// 全绿报告：A ok → B running → B ok → C running → C ok；
    /// layer_a_only：仅 A 终态（B/C 不 emit）；
    /// 退化三线：A udp 停 / B 全未达 / C 对照腿缺席（relay_loop=None）→ degraded；
    /// layer_c=None（直连两腿败）→ C degraded。
    #[test]
    fn progress_sequence_full_order() {
        let seq = progress_sequence(&full_green_report(), false);
        assert_eq!(
            seq,
            vec![
                prog(ProgressLayer::A, ProgressState::Ok),
                prog(ProgressLayer::B, ProgressState::Running),
                prog(ProgressLayer::B, ProgressState::Ok),
                prog(ProgressLayer::C, ProgressState::Running),
                prog(ProgressLayer::C, ProgressState::Ok),
            ],
            "会话档全绿全序: {seq:?}"
        );
        // layer_a_only：B/C 不 emit（设置页腿）
        let a_only = synth_report(
            synth_layer_a(true, NatType::FullCone),
            synth_layer_b(None),
            None,
        );
        assert_eq!(
            progress_sequence(&a_only, true),
            vec![prog(ProgressLayer::A, ProgressState::Ok)],
            "layer_a_only 仅 A 终态"
        );
        // A 退化：udp 出站停 → degraded（契约派生行）
        let a_dead = synth_report(
            synth_layer_a(false, NatType::UdpBlocked),
            synth_layer_b(None),
            None,
        );
        assert_eq!(
            progress_sequence(&a_dead, true)[0],
            prog(ProgressLayer::A, ProgressState::Degraded)
        );
        // A 退化第二因：nat Unknown（udp 通但分类未知）
        let a_unknown = synth_report(
            synth_layer_a(true, NatType::Unknown),
            synth_layer_b(None),
            None,
        );
        assert_eq!(
            progress_sequence(&a_unknown, true)[0],
            prog(ProgressLayer::A, ProgressState::Degraded)
        );
        // B 退化：全部候选未达/未公告 → degraded
        let b_dead = synth_report(
            synth_layer_a(true, NatType::FullCone),
            synth_layer_b(None),
            None,
        );
        assert_eq!(
            progress_sequence(&b_dead, false)[1..3],
            [
                prog(ProgressLayer::B, ProgressState::Running),
                prog(ProgressLayer::B, ProgressState::Degraded),
            ]
        );
        // C 退化两因：relay_loop=None（对照腿缺席）与 layer_c=None（直连两腿败）
        let c_no_relay = synth_report(
            synth_layer_a(true, NatType::FullCone),
            synth_layer_b(Some(true)),
            Some(synth_layer_c(false)),
        );
        assert_eq!(
            progress_sequence(&c_no_relay, false)[3..5],
            [
                prog(ProgressLayer::C, ProgressState::Running),
                prog(ProgressLayer::C, ProgressState::Degraded),
            ],
            "relay_loop=None → 对照腿缺席 degraded"
        );
        let c_none = synth_report(
            synth_layer_a(true, NatType::FullCone),
            synth_layer_b(Some(true)),
            None,
        );
        assert_eq!(
            progress_sequence(&c_none, false)[3..5],
            [
                prog(ProgressLayer::C, ProgressState::Running),
                prog(ProgressLayer::C, ProgressState::Degraded),
            ],
            "layer_c=None → degraded"
        );
    }

    /// 双跑闸：在飞期间二次占位必拒（防令牌换位断首跑取消链），清槽后可再占。
    #[tokio::test]
    async fn double_run_guard_rejects_second_arm() {
        let _seq = test_seq().await;
        let t1 = arm_checkup_token().expect("首次占位必须成功");
        assert!(arm_checkup_token().is_err(), "在飞期间二次起跑必须被拒");
        assert!(!t1.is_cancelled());
        clear_checkup_token();
        assert!(arm_checkup_token().is_ok(), "清槽后必须可再占位");
        clear_checkup_token();
    }

    /// DTO serde 平铺（契约行逐字）：报告结构逐键平铺、Option 直通（None→null）、
    /// nat_type 小写 snake、meta 原样。
    #[test]
    fn dto_serde_flattens_report() {
        let dto = CheckupReportDto::from(&full_green_report());
        let j = serde_json::to_value(&dto).unwrap();
        assert_eq!(j["layer_a"]["default_route"], "203.0.113.7");
        assert_eq!(j["layer_a"]["nat_type"], "full_cone");
        assert_eq!(
            j["layer_a"]["multi_nat_heuristic"],
            serde_json::Value::Null,
            "Option None → null 直通"
        );
        assert_eq!(j["layer_a"]["udp_outbound"], true);
        assert_eq!(j["layer_b"]["results"][0]["addr"], "203.0.113.9:50001");
        assert_eq!(j["layer_b"]["results"][0]["reachable"], true);
        assert_eq!(j["layer_b"]["budget_exhausted"], false);
        assert_eq!(j["layer_c"]["relay_loop"]["bytes_total"], 90);
        assert_eq!(j["meta"]["tier"], "fast");
        // layer_c=None 直通 null（fast/直连败=诚实缺席非伪造零值）
        let no_c = CheckupReportDto::from(&synth_report(
            synth_layer_a(true, NatType::FullCone),
            synth_layer_b(None),
            None,
        ));
        assert_eq!(
            serde_json::to_value(&no_c).unwrap()["layer_c"],
            serde_json::Value::Null
        );
    }

    /// G3/G4 安全面（recv_answer safe_payload_never_leaks_secrets 判例镜像）：
    /// 进度载荷值域逐字形态 + 全 12 态零 sid/零路径；错误面只出变体名
    ///（Io Display 内嵌路径——结构性封口）。
    #[test]
    fn progress_surfaces_never_leak_sid() {
        const FULL_SID: &str = "sess-9f8e7d6c5b4a3210feedface-deadbeef";
        // 值域契约逐字形态（layer 大写单字母 × state 小写）
        assert_eq!(
            serde_json::to_string(&prog(ProgressLayer::A, ProgressState::Running)).unwrap(),
            r#"{"layer":"A","state":"running"}"#
        );
        for layer in [ProgressLayer::A, ProgressLayer::B, ProgressLayer::C] {
            for state in [
                ProgressState::Running,
                ProgressState::Ok,
                ProgressState::Degraded,
                ProgressState::Failed,
            ] {
                let j = serde_json::to_string(&prog(layer, state)).unwrap();
                assert!(!j.contains(FULL_SID), "完整 sid 泄露: {j}");
                assert!(!j.contains("9f8e7d6c"), "短号泄露: {j}");
                assert!(!j.contains("deadbeef"), "sid 片段泄露: {j}");
            }
        }
        // 错误面：变体名消息（不取 Display——路径/连接细节不出）
        let io = checkup_cmd_error(CheckupError::Io(std::io::Error::other(
            "C:\\Users\\alice\\secret",
        )));
        assert!(!io.message.contains("alice"), "错误面路径泄露: {io:?}");
        assert!(
            !io.message.contains(':'),
            "错误面只出变体名: {}",
            io.message
        );
        assert_eq!(io.code, "INTERNAL_ERROR");
        assert_eq!(
            checkup_cmd_error(CheckupError::Cancelled).code,
            "CHECKUP_CANCELLED"
        );
        assert_eq!(
            checkup_cmd_error(CheckupError::CooldownActive).code,
            "CHECKUP_COOLDOWN"
        );
    }

    /// 成本映射（契约值域）：unknown=诚实 (metered,!known)；unrestricted 放行；
    /// fixed/variable 计量；API 不可用降级=恒 metered 确认。
    #[test]
    fn cost_hint_unknown_is_metered_unconfirmed() {
        assert_eq!(
            cost_hint_from_raw(Some(0)),
            CostHint {
                metered: true,
                known: false
            },
            "NLM_COST_UNKNOWN → 诚实未知"
        );
        assert_eq!(
            cost_hint_from_raw(Some(1)),
            CostHint {
                metered: false,
                known: true
            }
        );
        assert_eq!(
            cost_hint_from_raw(Some(2)),
            CostHint {
                metered: true,
                known: true
            }
        );
        assert_eq!(
            cost_hint_from_raw(Some(3)),
            CostHint {
                metered: true,
                known: true
            }
        );
        // API 不可用降级=恒 metered 确认（brief 决策点 6 逐字）
        assert_eq!(
            cost_hint_from_raw(None),
            CostHint {
                metered: true,
                known: true
            }
        );
    }

    /// Windows 真实 API 首跑钉：查询不 panic 且值在枚举域内（失败=None 降级面）。
    #[cfg(windows)]
    #[test]
    fn windows_cost_query_returns_domain_value() {
        if let Some(v) = windows_cost_hint_raw() {
            assert!(v <= 3, "NLM_COST 值域 0-3, got {v}");
        }
    }

    /// candidates wire → CandProbe 纯映射：probe_port 缺席/0 → None（C1「0=缺席」）；
    /// IPv6 地址形态；坏地址剔条不出错。
    #[test]
    fn candidates_parse_probe_port_absent_maps_none() {
        let resp: CandidatesResp = serde_json::from_str(
            r#"{"candidates":[
                {"type":"lan","ip":"192.168.1.5","port":50000,"priority":100,"probe_port":51000},
                {"type":"srflx","ip":"203.0.113.9","port":50001,"priority":110},
                {"type":"ipv6","ip":"2001:db8::1","port":50002,"priority":120,"probe_port":0},
                {"type":"lan","ip":"not-an-ip","port":50003,"priority":100,"probe_port":51003}
            ]}"#,
        )
        .unwrap();
        let got = map_cand_probe(&resp.candidates);
        assert_eq!(got.len(), 3, "坏地址剔条");
        assert_eq!(got[0].probe_port, Some(51000));
        assert_eq!(
            got[0].addr,
            "192.168.1.5:50000".parse::<SocketAddr>().unwrap()
        );
        assert_eq!(
            got[1].probe_port, None,
            "omitted probe_port → None（Layer B 不探测）"
        );
        assert_eq!(got[2].probe_port, None, "probe_port=0 缺席语义（C1 契约）");
        assert_eq!(
            got[2].addr,
            "[2001:db8::1]:50002".parse::<SocketAddr>().unwrap()
        );
    }

    /// 取票成功面：POST 路径/体逐字 + RelayLeg 组装（rate_hint=None——C9 响应恰三键）。
    #[tokio::test]
    async fn relay_ticket_success_builds_leg() {
        let (base, log) = crate::testutil::spawn_server(vec![(
            200,
            r#"{"relay_urls":["wss://relay.example/m2relay"],"host_ticket":"h-tok","guest_ticket":"g-tok"}"#
                .to_string(),
        )])
        .await;
        let dir = temp_dir("ticket-ok");
        seed_identity(&dir);
        let leg = fetch_relay_leg(&test_client(), &dir, &base, "sess_ticket00000000001")
            .await
            .expect("取票成功必须 Some");
        assert_eq!(
            leg.relay_urls,
            vec!["wss://relay.example/m2relay".to_string()]
        );
        assert_eq!(leg.host_ticket, "h-tok");
        assert_eq!(leg.guest_ticket, "g-tok");
        assert_eq!(leg.rate_hint, None);
        let rec = log.lock().unwrap();
        assert_eq!(rec.len(), 1);
        assert_eq!(rec[0].path, "/api/v1/checkup/relay-offer");
        assert!(rec[0].head.contains("Bearer tok-checkup"));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&rec[0].body).unwrap()["session_id"],
            "sess_ticket00000000001"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 取票失败降级（C6④ 逐字）：500/网络面 → None 不上抛——「不整体失败」在
    /// 装配层成立（relay=None 注入 × 引擎 relay=None deep Ok 判例=引擎 crate
    /// cooldown 用例——组合证明链，报告记）。
    #[tokio::test]
    async fn relay_ticket_failure_degrades_to_none() {
        let (base, log) = crate::testutil::spawn_server(vec![(
            500,
            r#"{"error":"INTERNAL_ERROR","message":"boom"}"#.to_string(),
        )])
        .await;
        let dir = temp_dir("ticket-fail");
        seed_identity(&dir);
        let leg = fetch_relay_leg(&test_client(), &dir, &base, "sess_ticket00000000002").await;
        assert!(leg.is_none(), "取票失败必须 None 降级，禁上抛");
        assert_eq!(log.lock().unwrap()[0].path, "/api/v1/checkup/relay-offer");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// save 降级面（C5 审查 LOW-1）：root 不可用（既有文件占位）→ 无 panic、
    /// 无半态、文件不在场。
    #[test]
    fn save_degrades_when_root_unusable() {
        let dir = temp_dir("root-occupied");
        let occupied = dir.join("occupied");
        std::fs::write(&occupied, b"x").unwrap();
        save_path_profile(&occupied, &full_green_report()); // create_dir_all(occupied) 必败
        assert!(
            !occupied.join(PATH_PROFILE_FILE).exists(),
            "root 不可用必须无半态落盘"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// profile valid 内核（C5 load_valid 现取值）：同出口+有效期内=true；
    /// 出口变更=false；损坏=false（静默弃）。
    #[test]
    fn profile_valid_core_route_gate_and_corrupt() {
        let dir = temp_dir("pvalid");
        let cur = current_exit_ip();
        save(
            &dir,
            &PathProfile {
                created_at_ms: unix_ms(),
                report_digest: "d1".to_string(),
                exit_ip: cur.clone(),
                ttl_ms: PATH_PROFILE_TTL_MS,
            },
        );
        assert!(
            checkup_profile_valid_core(&dir),
            "同出口+有效期内必须判有效（cur={cur:?}）"
        );
        // 出口变更臂（None 对 None 视为相等——仅 cur=Some 时可构造不等）
        if cur.is_some() {
            save(
                &dir,
                &PathProfile {
                    created_at_ms: unix_ms(),
                    report_digest: "d2".to_string(),
                    exit_ip: Some("198.51.100.9".to_string()),
                    ttl_ms: PATH_PROFILE_TTL_MS,
                },
            );
            assert!(!checkup_profile_valid_core(&dir), "出口 IP 变更必须判失效");
        }
        // 损坏静默弃 → false
        std::fs::write(dir.join(PATH_PROFILE_FILE), b"{{{not-json").unwrap();
        assert!(!checkup_profile_valid_core(&dir), "损坏 profile 必须静默弃");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- 会话级集成（fast 档真引擎 + loopback mock STUN + mock HTTP） ----

    /// RFC5389 头 20B 事务号抽取（[8..20]）。
    fn mock_extract_txn(pkt: &[u8]) -> Option<[u8; 12]> {
        if pkt.len() < 20 {
            return None;
        }
        let mut txn = [0u8; 12];
        txn.copy_from_slice(&pkt[8..20]);
        Some(txn)
    }

    /// CHANGE-REQUEST 属性（0x0003）flags 读取。
    fn mock_change_flags(pkt: &[u8]) -> Option<u32> {
        let mut i = 20;
        while i + 4 <= pkt.len() {
            let attr = u16::from_be_bytes([pkt[i], pkt[i + 1]]);
            let len = u16::from_be_bytes([pkt[i + 2], pkt[i + 3]]) as usize;
            if attr == 0x0003 && i + 8 <= pkt.len() {
                return Some(u32::from_be_bytes([
                    pkt[i + 4],
                    pkt[i + 5],
                    pkt[i + 6],
                    pkt[i + 7],
                ]));
            }
            i += 4 + len.div_ceil(4) * 4;
        }
        None
    }

    /// 手卷 STUN 成功响应（strict_direct.rs:713 stun_success_response 同形：
    /// 0x0101 + cookie + 单 XOR-MAPPED-ADDRESS v4）。
    fn mock_success_response(src: SocketAddr, txn: &[u8; 12]) -> Vec<u8> {
        const MAGIC: u32 = 0x2112_A442;
        let mut m = Vec::with_capacity(32);
        m.extend_from_slice(&0x0101u16.to_be_bytes());
        m.extend_from_slice(&12u16.to_be_bytes());
        m.extend_from_slice(&MAGIC.to_be_bytes());
        m.extend_from_slice(txn);
        m.extend_from_slice(&0x0020u16.to_be_bytes());
        m.extend_from_slice(&8u16.to_be_bytes());
        m.push(0);
        m.push(0x01);
        let (ip, port) = match src {
            SocketAddr::V4(v4) => (u32::from(*v4.ip()), v4.port()),
            SocketAddr::V6(_) => (0, 0),
        };
        m.extend_from_slice(&(port ^ (MAGIC >> 16) as u16).to_be_bytes());
        m.extend_from_slice(&(ip ^ MAGIC).to_be_bytes());
        m
    }

    /// loopback mock STUN（引擎 lib.rs tests::mock_serve 同构复制——recv_answer
    /// 裁定 2 判例：跨面测试件无复用通道；引擎 stun 模块 pub(crate) 不可跨 crate，
    /// 编解码手卷最小面）。普通 Binding 本口回包；CHANGE-PORT 备口回包；change-ip 拒。
    async fn mock_stun_serve(
        sock: Arc<tokio::net::UdpSocket>,
        alt: Option<Arc<tokio::net::UdpSocket>>,
    ) {
        let mut buf = [0u8; 1500];
        loop {
            let (n, src) = match sock.recv_from(&mut buf).await {
                Ok(x) => x,
                Err(_) => return,
            };
            let pkt = &buf[..n];
            let Some(txn) = mock_extract_txn(pkt) else {
                continue;
            };
            let resp = mock_success_response(src, &txn);
            match mock_change_flags(pkt) {
                // change-ip 参与 → decline（引擎 mock 单 IP 观测面同款）
                Some(flags) if flags & 0x04 != 0 => continue,
                Some(_) => {
                    if let Some(alt) = &alt {
                        let _ = alt.send_to(&resp, src).await;
                    }
                }
                None => {
                    let _ = sock.send_to(&resp, src).await;
                }
            }
        }
    }

    /// 双口 mock（主/备各挂一 serve 循环——引擎 spawn_mock_pair 同构）。
    async fn spawn_mock_stun() -> String {
        let main = Arc::new(tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let alt = Arc::new(tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let addr = main.local_addr().unwrap().to_string();
        tokio::spawn(mock_stun_serve(main, Some(alt.clone())));
        tokio::spawn(mock_stun_serve(alt, None));
        addr
    }

    /// 会话级 fast 跑全链（save 落盘锚 + 进度全序锚 + fast 无取票锚）：
    /// relay-offer GET（带 loopback mock STUN）→ candidates GET（空批）→ 引擎
    /// fast 档（空候选 → Layer B 零探、Layer C 无目标跳过）→ Ok → profile 落盘。
    #[tokio::test]
    async fn session_fast_run_saves_profile_and_emits_sequence() {
        let _seq = test_seq().await;
        let stun = spawn_mock_stun().await;
        let (base, log) = crate::testutil::spawn_server(vec![
            (
                200,
                format!(
                    r#"{{"session_id":"sess_save00000000001","sid":"0123456789abcdef0123456789abcdef","role":"host","ticket":"tok-save","relay_urls":[],"stun_servers":["{stun}"],"expires_at":"2026-10-03T12:00:00Z","rate_hint":0}}"#
                ),
            ),
            (200, r#"{"candidates":[]}"#.to_string()),
        ])
        .await;
        let dir = temp_dir("save");
        seed_identity(&dir);
        let log_events: EventLog = Arc::new(Mutex::new(Vec::new()));
        let dto = checkup_run_core(
            &test_client(),
            &dir,
            &base,
            "sess_save00000000001",
            false,
            &event_sink(&log_events),
        )
        .await
        .expect("fast 档会话跑必须 Ok（空候选零 Layer C 出站）");
        // G3/G4 纵深（C6 审查 LOW）：DTO 序列化本体不得携带会话标识面
        let dto_json = serde_json::to_string(&dto).expect("DTO serde");
        assert!(
            !dto_json.contains("sess_save00000000001"),
            "DTO 不得泄 sid: {dto_json}"
        );
        // save 落盘锚（C6⑥）：文件在场 + exit_ip=default_route 直通 + digest 非空
        assert!(dir.join(PATH_PROFILE_FILE).exists(), "profile 必须落盘");
        let prof = load_valid(&dir, unix_ms(), dto.layer_a.default_route.as_deref())
            .expect("刚落的 profile 必须有效");
        assert_eq!(prof.exit_ip, dto.layer_a.default_route);
        assert_eq!(prof.report_digest.len(), 64, "sha256 hex 摘要");
        assert!(dto.layer_a.udp_outbound, "loopback mock 应答 → UDP 通");
        assert_eq!(dto.meta.tier, "fast");
        // 进度全序锚：A running 起手 → [A 终态, B running, B degraded(空批),
        // C running, C degraded(fast 无环回腿=对照缺席)]
        let ev = log_events.lock().unwrap().clone();
        assert_eq!(ev.len(), 6, "全序恰六拍: {ev:?}");
        assert_eq!(ev[0], prog(ProgressLayer::A, ProgressState::Running));
        assert_eq!(ev[1].layer, ProgressLayer::A);
        assert!(
            matches!(ev[1].state, ProgressState::Ok | ProgressState::Degraded),
            "A 终态随环境 NAT 分类（环回观测不定）: {ev:?}"
        );
        assert_eq!(
            &ev[2..],
            &[
                prog(ProgressLayer::B, ProgressState::Running),
                prog(ProgressLayer::B, ProgressState::Degraded),
                prog(ProgressLayer::C, ProgressState::Running),
                prog(ProgressLayer::C, ProgressState::Degraded),
            ],
            "空候选 B 恒 degraded；fast 档 C 无环回腿恒 degraded: {ev:?}"
        );
        // fast 档零取票（限流桶与 pair accept 共享——无谓消耗禁），恰两请求
        let rec = log.lock().unwrap();
        assert_eq!(rec.len(), 2, "fast 档恰 relay-offer+candidates 两请求");
        assert_eq!(
            rec[0].path,
            "/api/v1/sessions/sess_save00000000001/relay-offer"
        );
        assert_eq!(
            rec[1].path,
            "/api/v1/sessions/sess_save00000000001/candidates"
        );
        drop(rec);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
