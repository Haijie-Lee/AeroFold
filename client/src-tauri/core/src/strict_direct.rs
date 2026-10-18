//! 严格直连策略层（U-C-04，plan C-2/C-3/C-4）。
//!
//! **T2 骨架（C-4）**：WS `connect.candidates` 对端帧的壳内落点——invoke 命令
//! `punch_peer_candidates` 转发入本模块的候选缓冲双结构；T3 填充 `decide_connect`
//! 策略流（candidates 生成/STUN 最小探测/punch race/FPX/QUIC 确立/三分类码）。
//!
//! 候选缓冲**双结构 × 按 session 多路**语义（R-4 竞态免疫 + U-R-02 C-1 ③ 路由单例
//! 解除——host/guest 各持各腿通道，互不窃帧）：
//!
//! - 模块级 pending 多路表（`Mutex<HashMap<String, Vec<CandEntry>>>`，按 session_id
//!   键控）：该会话通道无存活接收端时到达的帧落此表（各会话各桶，互不可见）；
//! - mpsc 通道多路表（`Mutex<HashMap<String, Gate>>`）：消费者经 [`take_rx`]（按
//!   session_id 取腿）拿走本会话 rx 后，帧直投该会话通道由其缓冲。
//!
//! 两路必居其一、零丢失：[`push_peer_candidates`] 先试该会话 `tx.send`（rx 在场即
//! 成功，帧缓冲在通道等消费），send 失败（rx 已被弃）把退回的条目落该会话 pending
//! 桶；`decide_connect` 入场**先 drain 本会话 pending 桶再等通道增量**（plan C-2
//! 逐字）。drain/take 均按 session_id 键控——跨会话帧结构性隔离（多路表各桶互不可
//! 达，串扰不可能发生）；桶生命周期随会话 drain 收口，规模以活跃 strict 会话数为上界。

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::task::{Context, Poll};
use std::time::Duration;

use aerofold_transport::TransportConn;

use aerofold_transport_quic::conn::{accept_or_open, endpoint_from_socket, QuicConn};
use aerofold_transport_quic::controller::{fpx_decode, fpx_encode, FPX_DEADLINE, HANDSHAKE_WINDOW};
use aerofold_transport_quic::identity::{Identity, SERVER_NAME};
use aerofold_transport_quic::punch::{demux_tag, race, RaceOutcome, Role};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc::error::SendError;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use crate::portmap;

/// 单条候选（server candidates.Candidate 镜像：type/ip/port/priority 四键 + C1 可选
/// probe_port）。type 闭集 = lan|ipv4_srflx|ipv6|relay，权威校验在服务端 shape 闸——壳内不重复
/// 闭集校验（转发载荷为服务端 kept 原文，T3 peers 过滤按 allowlist 取用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cand {
    #[serde(rename = "type")]
    pub kind: String,
    pub ip: String,
    pub port: u16,
    pub priority: u32,
    /// C1/C10 公告位：对端体检探针目标口 = 本端统一应答器口（全条目同值）。序列化
    /// 缺席 = skip_serializing_if（C1 契约 0=缺席语义对齐）；反序列化缺键 → None
    /// （对端帧/回读面，punch 消费侧不读此键）。
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub probe_port: Option<u16>,
}

/// pending 表条目：帧归属会话（UUID）+ 批内候选。session_id 匹配校验的挂点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandEntry {
    pub session_id: String,
    pub cands: Vec<Cand>,
}

/// pending 多路表（按 session_id 键控，模块级单例）：该会话通道无存活接收端期间的
/// 帧缓冲，decide_connect 入场 drain（U-R-02 C-1 ③：单例 → 多路表，host/guest 各
/// 持各桶）。
fn pendings() -> &'static Mutex<HashMap<String, Vec<CandEntry>>> {
    static PENDING: OnceLock<Mutex<HashMap<String, Vec<CandEntry>>>> = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 单会话 mpsc 门：tx 恒在（push 路由面），rx 槽位 = 尚未被消费者取走的接收端。
/// 槽位结构挂在会话门下而非全局单例——各会话通道独立，互不窃帧（C-1 ③）。
struct Gate {
    tx: UnboundedSender<CandEntry>,
    // rx 槽位 = 尚未被消费者取走的接收端；生产调用点 = send_engine/answer 组装
    // decide_connect 入参时 take_rx，弃后 push 面 send-err 兜底回该会话 pending 桶
    rx: Option<UnboundedReceiver<CandEntry>>,
}

impl Gate {
    fn new() -> Gate {
        let (tx, rx) = mpsc::unbounded_channel();
        Gate { tx, rx: Some(rx) }
    }
}

/// 门多路表（按 session_id 键控，模块级单例）：取锁即短临界区（send/槽位换道均无
/// await），std Mutex 足矣；push（gates→pendings 嵌套）是唯一双表同持点，drain/
/// take 各只持一表，无锁序环。
fn gates() -> &'static Mutex<HashMap<String, Gate>> {
    static GATES: OnceLock<Mutex<HashMap<String, Gate>>> = OnceLock::new();
    GATES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// WS candidates 帧落点（invoke 命令 `punch_peer_candidates` 的壳内核）：session_id
/// 非空校验 + 批形状解析（server kept 原文四键；任一条目形状非法整批拒——服务端
/// shape 闸同口径）→ 按模块头「双结构 × 按 session 多路」路由。错误以 String 上抛
///（命令壳折 CmdError）。
pub fn push_peer_candidates(session_id: &str, cands: JsonValue) -> Result<(), String> {
    if session_id.is_empty() {
        return Err("empty session_id".to_string());
    }
    let cands: Vec<Cand> =
        serde_json::from_value(cands).map_err(|e| format!("candidates shape rejected: {e}"))?;
    let entry = CandEntry {
        session_id: session_id.to_string(),
        cands,
    };
    // 只取本会话门（无则懒建——通道+未取 rx 槽位，帧先行缓冲在通道）；rx 已弃时
    // SendError 退回条目原样落本会话 pending 桶——UnboundedSender::send 的 Err(T)
    // 携带原消息，零拷贝退回
    let gate_tx = {
        let mut gates = gates().lock().expect("gates poisoned");
        gates
            .entry(session_id.to_string())
            .or_insert_with(Gate::new)
            .tx
            .clone()
    };
    if let Err(SendError(back)) = gate_tx.send(entry) {
        pendings()
            .lock()
            .expect("pendings poisoned")
            .entry(session_id.to_string())
            .or_default()
            .push(back);
    }
    Ok(())
}

/// 取走本会话通道接收端（send_engine/answer 组装 decide_connect 入参的消费面）：
/// 首次取槽位值（含缓冲帧）；槽位空（先前消费者已取且弃）换新通道重接路由——调用方
/// 持新 rx 期间的帧直投通道。pub = 回环集成测试（src-tauri/tests）同为消费面。
pub fn take_rx(session_id: &str) -> UnboundedReceiver<CandEntry> {
    let mut gates = gates().lock().expect("gates poisoned");
    let gate = gates
        .entry(session_id.to_string())
        .or_insert_with(Gate::new);
    if let Some(rx) = gate.rx.take() {
        return rx;
    }
    // 换新通道重接路由（旧 tx 已死：死信已在退回时落 pending，零丢失）
    let mut fresh = Gate::new();
    let rx = fresh.rx.take().expect("fresh gate rx slot");
    *gate = fresh;
    rx
}

/// drain 本会话 pending 桶（decide_connect 入场「先 drain 已存帧」步，plan C-2 逐字）：
/// 取走并清空**本会话**桶的候选并集。多路表各桶按 session_id 键控结构性隔离——
/// 异会话帧不在本桶、不可达（跨会话串扰不可能；陈旧帧随本会话 drain 或进程终收口）。
pub(crate) fn drain_pending(session_id: &str) -> Vec<Cand> {
    pendings()
        .lock()
        .expect("pendings poisoned")
        .remove(session_id)
        .map(|entries| entries.into_iter().flat_map(|e| e.cands).collect())
        .unwrap_or_default()
}

// ---------- T3（C-2/C-3）：严格策略层全量 ----------

/// 三分类码（FR-10.9 字面闭集，C-3 逐字；禁发明第四码）。
pub const CODE_UDP_BLOCKED: &str = "udp_blocked";
pub const CODE_NAT_SYMMETRIC_BILATERAL: &str = "nat_symmetric_bilateral";
pub const CODE_PUNCH_TIMEOUT: &str = "punch_timeout";
/// C-3 逐字提示文案。
pub const STRICT_HINT: &str = "可关闭严格模式以启用中继兜底";
/// C8 降级叙事 reason（变体名级，G4：无 sid/无路径）——prefer 回退发生时引擎经事件
/// 桥发帧的 lastReason 载荷值；TS CODE_TEXT 映射（copy.ts）按此精确字面命中。
pub const REASON_DIRECT_UNAVAILABLE_RELAY: &str = "direct_unavailable_relay";
/// K3 punch 失败细分 reason（T3）：值域单点定义（GC5——帧桥 send_engine/recv_answer
/// 与 K8 diag 消费同串）。K4 帧七键闭集不变、只扩 reason 取值；None = 闭集外出口
/// （race Io 首错/Confirmed 臂握手败等），帧面回落 direct_unavailable_relay。
pub const REASON_NO_PEERS: &str = "no_peers";
/// race 窗尽零观测源（Timeout 出口；含 dial-known 支全程失败——该支根因同为零观测）。
pub const REASON_ZERO_OBSERVED: &str = "zero_observed";
/// Partial 观测到但 dial/handshake 败（T5 B 单向建链段全部失败出口）。
pub const REASON_PARTIAL_DIAL_FAILED: &str = "partial_dial_failed";

/// C8 降级叙事帧构造（T4 F 单源：send_engine/recv_answer 回退臂同用——载荷恒
/// type+reason 两键，GC4 键集闭；TS SendEventPayload/RecvEventPayload direct-fallback
/// 变体镜像）。K3：reason 改由错误结构细分值携入，None（闭集外出口）回落既有变体名。
pub fn direct_fallback_payload(reason: Option<&'static str>) -> JsonValue {
    serde_json::json!({
        "type": "direct-fallback",
        "reason": reason.unwrap_or(REASON_DIRECT_UNAVAILABLE_RELAY)
    })
}

/// 候选 type 闭集（server candidates/store.go 同字面）与 C-2 priority 钉值。
const KIND_LAN: &str = "lan";
const KIND_SRFLX: &str = "ipv4_srflx";
const KIND_RELAY: &str = "relay";
const PRIORITY_LAN: u32 = 100;
const PRIORITY_SRFLX: u32 = 110;
/// D-3 判据收窄载体：port-only 差异观测（IP 同）时 srflx 项降值——介于 lan=100 与
/// 满值 srflx=110 之间（C5/F-6：无可断言注记 → 钉 priority 载体）。
const PRIORITY_SRFLX_DEGRADED: u32 = 105;
/// T2 映射候选 priority 钉值（K2）：高于 srflx=110——映射腿是显式转发路径，NAT
/// 确定性优于反射观测；wire 形不变（server filter 零改动）。
const PRIORITY_PORTMAP: u32 = 120;

/// STUN 最小实现常量（RFC 5389 子集，参照 server/internal/stunobs codec.go 只读
/// 镜像——C.12 口径：Binding 请求 0x0001 / 成功响应 0x0101 / magic cookie
/// 0x2112A442 / XOR-MAPPED-ADDRESS 0x0020 / family IPv4 0x01；壳内禁引新 dep）。
const STUN_MAGIC: u32 = 0x2112A442;
const STUN_BINDING_REQUEST: u16 = 0x0001;
const STUN_BINDING_SUCCESS: u16 = 0x0101;
const STUN_ATTR_XOR_MAPPED: u16 = 0x0020;
const STUN_HEADER: usize = 20;
/// 单 server 探测读超时（stunprobe probeReadTimeout=1s 判例）。
const STUN_PROBE_TIMEOUT: Duration = Duration::from_secs(1);

/// decide_connect 入参（C-2 签名中 offer 的拆解形态：REST 上报面 + punch 编排面
/// 两组装配参数；T4 接 send_engine 时自 relay offer/identity 供给）。
#[derive(Debug, Clone)]
pub struct StrictOpts {
    /// 会话 id（UUID，REST candidates 路径用）。
    pub session_id: String,
    /// relay 会话 id（双端同值，punch tag 派生域 = demux_tag(sid)）。
    pub sid: String,
    /// QUIC 角色：Host=server（accept）/Guest=client（connect）。
    pub role: Role,
    /// REST 上报基址（server base，同 server_base 单源）。
    pub base_url: String,
    /// REST Bearer（identity.json device_token）。
    pub device_token: String,
    /// STUN 服务器表（host:port 字面/域名两形态；解析失败项记弃因后弃——探测降级为 lan-only）。
    pub stun_servers: Vec<String>,
    /// C10 公告位：本端统一应答器口（answer 侧 spawn 面捕获；None = 发起侧/绑定
    /// 失败降级——candidates 每条目不带 probe_port 键，C1 契约 0=缺席语义对齐）。
    pub probe_port: Option<u16>,
}

/// 直连观测面（K1 逐字签名；GC5 单源：四量只从引擎决策点产出）。run_strict 收束点
/// 装配，随 Decision::Direct 三参出壳——Q1 裁定「两段计时并列」（punch race 窗一段、
/// FPX 写出→读收束一段，QUIC 握手段不入任何一表）；outcome ∈ {"confirmed","partial"}。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirectInfo {
    pub punch_ms: u64,
    pub fpx_ms: u64,
    pub outcome: &'static str,
}

/// GC4 计数口径（K3）：punch 超时进程内累计——重启归零，禁持久化；观测面唯一事实源
/// （UI/日志如实读 [`punch_timeout_count`]）。
static PUNCH_TIMEOUTS: AtomicU64 = AtomicU64::new(0);

/// 进程内 punch 超时累计读数（T2 UI/T3 e2e 终报消费面）。
pub fn punch_timeout_count() -> u64 {
    PUNCH_TIMEOUTS.load(Ordering::Relaxed)
}

/// bump 收口（K3）：code 命中 punch_timeout 才累计——三分类码闭集内只此一类计数。
/// 计数器参数化 = 生产构造器传全局、测试注入局部（同一 fn 两用，并行测试防互踩）。
fn bump_if_punch_timeout(counter: &AtomicU64, code: &str) {
    if code == CODE_PUNCH_TIMEOUT {
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

/// KI-073 后缀构造（K6 逐字格式）：窗尽/失败 message 末尾追加
/// ` (dropped: <变体名> x<n>, ...)`——BTreeMap 迭代序 = 字典序升序（K6 排序裁定单源）；
/// 零 drop 返回空串（无后缀）。GC2：只拼变体名+计数，禁 io 错误全文/路径。
fn dropped_suffix(dropped: &BTreeMap<&'static str, u64>) -> String {
    if dropped.is_empty() {
        return String::new();
    }
    let list = dropped
        .iter()
        .map(|(variant, n)| format!("{variant} x{n}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(" (dropped: {list})")
}

/// 字节回放包裹器（T3 fix F1，Ruling-7）：探针消费过的字节在任何回退出口以本载体
/// 交还数据流——AsyncRead 先吐 prefix 再透传 inner（逐字节等价回放，帧第 0 字节
/// 完整可解），AsyncWrite/Flush/Shutdown 全透传。禁回退后裸读残流（prefer 互阻
/// 拓扑帧失步回归的钦定最小修复；plan K4-r1 补条款）。
pub struct PrefixedConn<C> {
    prefix: Vec<u8>,
    pos: usize,
    inner: C,
}

impl<C> PrefixedConn<C> {
    /// prefix = 探针已消费字节（按消费序原样回放）；inner = 底层流。
    pub fn new(prefix: Vec<u8>, inner: C) -> Self {
        Self {
            prefix,
            pos: 0,
            inner,
        }
    }
}

impl<C: AsyncRead + AsyncWrite + Unpin + Send> AsyncRead for PrefixedConn<C> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        // 全字段 Unpin（C: Unpin）——get_mut 后分段：prefix 未吐尽先回放，吐尽透传
        let this = self.get_mut();
        if this.pos < this.prefix.len() {
            let n = buf.remaining().min(this.prefix.len() - this.pos);
            buf.put_slice(&this.prefix[this.pos..this.pos + n]);
            this.pos += n;
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut this.inner).poll_read(cx, buf)
    }
}

impl<C: AsyncRead + AsyncWrite + Unpin + Send> AsyncWrite for PrefixedConn<C> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

impl<C: TransportConn + Unpin + Send> TransportConn for PrefixedConn<C> {
    fn stats(&self) -> aerofold_transport::ConnStats {
        self.inner.stats()
    }
}

impl PrefixedConn<aerofold_transport_relay::RelayConn> {
    /// ctrl 优先通道归一转发（SendConn::Relay 槽 F1 统一形装配面）：control_writer 为
    /// RelayConn 固有法非 trait 面——本转发即槽型归一的唯一触碰点（crates 零改动）。
    pub(crate) fn control_writer(&self) -> Option<aerofold_transport_relay::ControlWriter> {
        self.inner.control_writer()
    }
}

/// 严格直连决策产物（C-2/F2 Decision 枚举；Relay 变体携带句柄回交——所有权形态：
/// decide_connect 按值消费 relay，strict=false 与失败路径都必须交代句柄去向，
/// GC-A 零变更要求默认路径原样续用既有连接）。
pub enum Decision<C> {
    /// 非严格路径：中继句柄原样交还调用方（T4 run_send 消费，零探测/零上报）。
    /// T3 K3：二元组第二槽 = 回退触发错误的细分 reason（错误结构 reason 字段透传；
    /// strict=false 短路臂恒 None）——帧桥 prefer 回退臂装配 direct-fallback /
    /// path-established relay 帧 reason 时改读本槽（None 回落 direct_unavailable_relay）。
    Relay(C, Option<&'static str>),
    /// T3 fix F1（Ruling-7）：dial-known 探针消费过字节的回退出口专用载体——
    /// PrefixedConn 先回放探针吞掉的前缀再透传底层流（run_recv/run_send 消费面帧
    /// 同步保持，GC4 回退传输继续可用）。reason 语义同 Relay 槽。
    RelayReplay(PrefixedConn<C>, Option<&'static str>),
    /// 直连确立：QUIC 连接（Unpin 已证，T4 直接进 run_send；relay 已关闭）+ K1 观测面
    ///（punch/FPX 两段毫秒计时 + outcome）+ K5 映射租约（fix-1 随会话出壳——引擎
    /// 会话闭包持有至收尾显式 release；None = 无映射/闸关。Box = clippy
    /// large_enum_variant：租约携带 DeleteCtx（Url+String）280B 级，装箱指针化）。
    Direct(
        QuicConn,
        DirectInfo,
        Option<Box<crate::portmap::PortmapLease>>,
    ),
}

/// 严格直连失败（C-3 逐字三字段 + T4 F 可回退标记 + T3 K3 细分 reason）：code ∈
/// 三分类码闭集；detail 载机器可读源错（G4 口径：不含 token/完整身份面）；hint 恒 =
/// STRICT_HINT；fallback_eligible = GC1 回退闭集标记——**构造处携带**（裁定 1：
/// punch_timeout 在 FPX 前后段同码，禁按错误码事后判别可回退性）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrictDirectError {
    pub code: &'static str,
    pub detail: String,
    pub hint: &'static str,
    /// true = GC1 回退闭集内：FPX write 前失败（relay 流零字节消费——prefer 模式句柄
    /// 可回交续作数据面）或 T5 B Partial 建链失败（GC1 v2 第二支：FPX 已对称完成、
    /// 双端 relay 流复位同步——回退安全）；false = FPX write 起失败（闭集外：relay
    /// 流已消费 FPX 帧——prefer 亦报错不回退，句柄随栈 drop 关闭）。
    pub fallback_eligible: bool,
    /// K3 细分 reason（T3）：K3 三值闭集载体——no_peers / zero_observed /
    /// partial_dial_failed（[`REASON_NO_PEERS`] 等常量）；None = 闭集外出口（race Io
    /// 首错、Confirmed 臂握手败等）。帧发射桥 prefer 回退臂读此字段装配 direct-fallback
    /// 与 path-established relay 帧的 reason（缺省回落 REASON_DIRECT_UNAVAILABLE_RELAY）；
    /// 随 `Decision::Relay(C, reason)` 二元组出壳（回退臂在场即有错误结构，槽位即桥）。
    pub reason: Option<&'static str>,
    /// F1（Ruling-7）探针消费字节回放载荷：dial-known 支读探针在 relay 流上消费过的
    /// 字节按消费序原样随错误上浮——decide_connect_with_sock 回退臂据此以
    /// [`PrefixedConn`] 回放载体回交（Decision::RelayReplay），空 = 零消费裸回交。
    /// 字节为流原文（G4 面无 token/身份语义）。
    pub replay: Vec<u8>,
}

fn err(code: &'static str, detail: impl Into<String>) -> StrictDirectError {
    // K3 计数收口（plan 步 4）：punch_timeout 类构造即累计全局表。err_after_fpx 经
    // struct-update 复用本构造器——两构造器全集出口各路径单次计数，禁在此之外重复 bump
    bump_if_punch_timeout(&PUNCH_TIMEOUTS, code);
    StrictDirectError {
        code,
        detail: detail.into(),
        hint: STRICT_HINT,
        // 缺省可回退 = FPX write 之前的全部构造点（GC1 闭集：bind/STUN/NAT 判据/
        // candidates 上报/候选等待/race/identity）+ T5 B Partial 建链失败（GC1 v2
        // 第二支，裁定 3）；FPX 起的其余构造点走 err_after_fpx
        fallback_eligible: true,
        // 缺省无细分：闭集外出口（udp_blocked 等帧面回落 direct_unavailable_relay）；
        // K3 三出口经 err_reason 单点携带
        reason: None,
        // F1（Ruling-7）：探针消费字节回放载荷——dial-known 支失败出口单点装配
        //（见 dial_known_after_timeout），缺省空 = 零消费（裸回交）
        replay: Vec::new(),
    }
}

/// K3 三出口构造器（T3）：细分 reason 单点携带——三值闭集见 [`REASON_NO_PEERS`]
/// 等常量；fallback_eligible 语义同 [`err`]（构造处携带，禁事后判别）。
fn err_reason(
    code: &'static str,
    reason: &'static str,
    detail: impl Into<String>,
) -> StrictDirectError {
    StrictDirectError {
        reason: Some(reason),
        ..err(code, detail)
    }
}

/// FPX write（`relay.write_all(&fpx_encode(…))`）起的失败构造（GC1 闭集外）：relay
/// 控制流已消费本端 FPX 帧——句柄结构性不可回交（裁定 1：该调用起 = 不可回退）。
fn err_after_fpx(code: &'static str, detail: impl Into<String>) -> StrictDirectError {
    StrictDirectError {
        fallback_eligible: false,
        ..err(code, detail)
    }
}

impl std::fmt::Display for StrictDirectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "strict direct failed [{}]: {}", self.code, self.detail)
    }
}

impl std::error::Error for StrictDirectError {}

/// 严格直连决策入口（C-2 签名 + T4 F 增 prefer 模式位：strict / prefer / relay 控制信道
/// 句柄位 / offer 拆解 / peers 增量 rx / race 窗口可注入——生产传 PUNCH_WINDOW，测试毫秒
/// 短窗）。
///
/// - `strict=false`（RelayOnly 档，C2 表）→ Ok(Decision::Relay(relay))：句柄回交、零
///   副作用（GC-A：默认路径与既有 relay 链逐字等价，本函数在非严格时不做任何探测/上报/
///   race）；rx 随参弃置（非严格会话不消费候选帧，其缓冲帧一并释放；后续帧经 send-err
///   兜底回 pending 表不丢路由）。
/// - `strict=true, prefer=false`（Strict 档，C2 表 prefer 忽略）→ 七步流（C-2 逐字，
///   编排细节见 [`run_strict`]），失败恒三码 Err（FR-8.8 fail-hard 不变）；bind 失败即
///   `udp_blocked`；后续失败按 C-3 判据映射表分类（失败路径 relay 已随栈 drop 关闭）。
/// - `strict=true, prefer=true`（Prefer 档，T4 F/C3）→ 同七步流；GC1 闭集内失败
///   （fallback_eligible=true = FPX write 前零字节消费）→ Ok(Decision::Relay(relay))
///   句柄回交（裁定 3 禁静默 drop）；闭集外失败（FPX 起）三码 Err 不变。
/// - 控制信道形态：C-2「RelayConn 或其拆分句柄」落码为泛型 `C`（AsyncRead+Write+
///   Unpin+Send——RelayConn 满足；测试以 testutil DuplexConn 注入内存对端）。
///
/// 生产入口（punch socket 生产恒自绑）：等价于 [`decide_connect_with_sock`] 传
/// `sock_override: None`；签名恒定（U-C-04 回环测试/真网路径编译面闸）。
pub async fn decide_connect<C>(
    strict: bool,
    prefer: bool,
    relay: C,
    opts: StrictOpts,
    peer_cands_rx: UnboundedReceiver<CandEntry>,
    punch_window: Duration,
    http: &reqwest::Client,
) -> Result<Decision<C>, StrictDirectError>
where
    C: AsyncRead + AsyncWrite + Unpin + Send,
{
    decide_connect_with_sock(
        strict,
        prefer,
        relay,
        opts,
        peer_cands_rx,
        punch_window,
        http,
        None,
    )
    .await
}

/// seam 版决策入口（U-R-02 C-1 ②）：`sock_override: Some` 跳过自绑直接用该 socket
/// （测试注入 prebound punch socket——T4 引擎层互证 host/guest 双腿各自锚定已知
/// 端口；生产传 None，自绑路径与 [`decide_connect`] 逐字同一条代码）。pub = 注入
/// 消费面在 src-tauri/tests 集成测试（pub(crate) 对 tests/ 不可见）。
#[allow(clippy::too_many_arguments)] // 决策入口八参 = decide_connect 七参 + seam 一参，禁为 lint 凑结构体改签名
pub async fn decide_connect_with_sock<C>(
    strict: bool,
    prefer: bool,
    relay: C,
    opts: StrictOpts,
    peer_cands_rx: UnboundedReceiver<CandEntry>,
    punch_window: Duration,
    http: &reqwest::Client,
    sock_override: Option<std::net::UdpSocket>,
) -> Result<Decision<C>, StrictDirectError>
where
    C: AsyncRead + AsyncWrite + Unpin + Send,
{
    if !strict {
        return Ok(Decision::Relay(relay, None));
    }
    // 步②前臵：UDP socket bind 0.0.0.0:0（C-2 逐字）；失败 = udp_blocked 判据。
    // seam：Some 时跳过自绑（注入 socket 已绑——候选/进程/QUIC 全链用它）。
    // bind 在 FPX write 之前 = GC1 闭集内（裁定 1：fallback_eligible=true 构造携带）
    let sock = match sock_override {
        Some(s) => s,
        None => std::net::UdpSocket::bind("0.0.0.0:0")
            .map_err(|e| err(CODE_UDP_BLOCKED, format!("punch socket bind: {e}")))?,
    };
    // relay 句柄按值入本层、借用借给七步流：Err 出口才可能把句柄原样回交（Prefer
    // 模式，裁定 3）——run_strict 内任一 Err 点不再隐式 drop 所有权
    let mut relay = relay;
    match run_strict(sock, &mut relay, opts, peer_cands_rx, punch_window, http).await {
        // K2 收束点唯一：Direct 变体构造点 = 本臂（DirectInfo 随七步流产物同出）
        Ok((qconn, info, lease)) => {
            // 直连确立：relay 控制信道在此收口关闭（C-2 ⑥「数据面已直连」——原
            // run_strict 步⑥收束 drop 位，借用化后所有权留在本层，收口语义不变）
            drop(relay);
            Ok(Decision::Direct(qconn, info, lease.map(Box::new)))
        }
        // T4 F（C3/GC1）：Prefer 模式闭集内失败（fallback_eligible=true = FPX write
        // 前零字节消费）→ relay 句柄回交调用方续作数据面（裁定 3：禁静默 drop）；
        // Strict 模式 / 闭集外失败 → 三码 Err 不变（relay 随栈 drop 关闭，现状语义）。
        // T5 B 单向已落 run_strict 内（GC1 v2 第二支：Partial 建链失败构造携带
        // fallback_eligible=true）——本臂原样接管该失败类，禁重复造回退逻辑。
        // F1（Ruling-7）：探针消费过字节（e.replay 非空）→ PrefixedConn 回放载体回交
        //（Decision::RelayReplay）——回放后数据流字节序复原，run_recv/run_send 帧同
        // 步保持；零消费出口维持裸回交（GC-A 语义原样）
        Err(e) if prefer && e.fallback_eligible => {
            if e.replay.is_empty() {
                Ok(Decision::Relay(relay, e.reason))
            } else {
                Ok(Decision::RelayReplay(
                    PrefixedConn::new(e.replay, relay),
                    e.reason,
                ))
            }
        }
        Err(e) => Err(e),
    }
}

/// 七步策略流（C-2 ②③④⑤⑥⑦ 编排；步① = relay 控制信道参数本身）。控制信道句柄
/// 以 `&mut C` 借用（T4 F：Err 出口句柄所有权留在调用方 [`decide_connect_with_sock`]——
/// Prefer 模式 GC1 闭集内失败可原样回交，裁定 3）。pub(crate) = U-R-02 C-1 ①
/// （recv_answer guest 应答流复用面——同一条七步代码承载 host/guest 双角色，壳内零协议复刻）。
pub(crate) async fn run_strict<C>(
    sock: std::net::UdpSocket,
    relay: &mut C,
    opts: StrictOpts,
    mut peer_cands_rx: UnboundedReceiver<CandEntry>,
    punch_window: Duration,
    http: &reqwest::Client,
) -> Result<(QuicConn, DirectInfo, Option<portmap::PortmapLease>), StrictDirectError>
where
    C: AsyncRead + AsyncWrite + Unpin + Send,
{
    // 步②：本端 candidates 生成（lan 项 + STUN srflx 项 + REST 上报）
    let tokio_sock =
        to_tokio_udp(sock).map_err(|e| err(CODE_UDP_BLOCKED, format!("socket convert: {e}")))?;
    let stun = parse_stun_addrs(&opts.stun_servers).await;
    let mut cands = generate_candidates(&tokio_sock, &stun).await?;
    // T2 映射轨（K5）：acquire 于候选生成 async 上下文内 await（禁 block_on 嵌套）；
    // 置于生成之后 = 对称 NAT fail-fast 等早退臂不耗映射预算。local_port = punch
    // socket 本地口（race 起跑点同源）。budget 恒 2s（portmap::PORTMAP_BUDGET 设计值）。
    let portmap_lease = match tokio_sock.local_addr() {
        Ok(a) => portmap::acquire_portmap(a.port(), portmap::PORTMAP_BUDGET).await,
        Err(e) => return Err(err(CODE_UDP_BLOCKED, format!("local_addr: {e}"))),
    };
    if let Some(lease) = &portmap_lease {
        // K2：映射候选 type/priority 单点在 portmap_candidate；合入复用 merge_unique
        // 全值去重。租约生命周期（fix-1）：随 Decision::Direct 出壳交引擎会话闭包
        //（覆盖候选上报+punch 竞速+QUIC 握手至会话收尾），收尾点显式 release；本函数
        // Err 路径（含 Prefer 回退臂）租约随栈 drop = Drop 兜底删除（回退/失败会话
        // 无映射需求，删除语义正确）
        merge_unique(&mut cands, vec![portmap_candidate(lease.mapped)]);
    }
    report_candidates(http, &opts, &cands).await?;

    // 步③：peers 过滤——入场先 drain pending 表（候选先于 offer 竞态面）再并入
    // 通道存量（异 session 条目在 drain/并入两处同口径拒收）
    let mut collected = drain_pending(&opts.session_id);
    while let Ok(entry) = peer_cands_rx.try_recv() {
        if entry.session_id == opts.session_id {
            collected.extend(entry.cands);
        }
    }
    // K4：collected 保 Cand 全集至 race（dial-known 支需 kind/priority 元数据——
    // race 只吃 addr 面，clone 形与 GET 兜底 refilter 同串）
    let mut peers = filter_peers(collected.clone());
    // D-2 GET 兜底（C4）：drain+并入后 peers 仍空 → GET 对端累计候选恰一次（等待窗
    // 内不轮询——WS 增量路径不动）。回填条目 contains 全值去重并入 collected（与
    // drain 合并同缓冲同口径），refilter 非空即直进 race（等待窗让位）；失败 = warn
    // 空 Vec 机会式兜底不升级连接失败，等待窗与 punch_timeout 原语义不变（GC4）。
    if peers.is_empty() {
        // T2-M4 终审 fix（Ruling-5 账目闭合）：兜底 GET 3s 上界封顶——慢响应/黑洞
        // 不拖等待窗；超时臂同失败臂语义（GC4 类别口径 warn + 空 Vec 机会式兜底，
        // 不升级连接失败）。上界仅 peers 空触发（成本表「+≤3s GET 兜底上界」）。
        let fetched = match tokio::time::timeout(
            Duration::from_secs(3),
            fetch_candidates(http, &opts.base_url, &opts.device_token, &opts.session_id),
        )
        .await
        {
            Ok(cands) => cands,
            Err(_) => {
                eprintln!("candidates get fallback timeout (budget 3s)");
                Vec::new()
            }
        };
        merge_unique(&mut collected, fetched);
        peers = filter_peers(collected.clone());
    }
    if peers.is_empty() {
        // C-2「再等增量」：offer 先到/candidates 后到竞态补面——窗口内等首个匹配增量，
        // 全程无匹配增量才按超时判据归并（race 无从发起）。while let 语义 = 窗口耗尽
        // （Err）/通道关闭（Ok(None)）自然退出；匹配但全被滤的条目落入循环体续等
        let deadline = tokio::time::Instant::now() + punch_window;
        while let Ok(Some(entry)) = tokio::time::timeout_at(deadline, peer_cands_rx.recv()).await {
            if entry.session_id == opts.session_id {
                collected.extend(entry.cands);
                peers = filter_peers(collected.clone());
                if !peers.is_empty() {
                    break;
                }
            }
        }
        if peers.is_empty() {
            // K3 出口一：候选/兜底全空 → reason=no_peers（detail 旧串已随细分改写——
            // T3 验证锚旧串归零）
            return Err(err_reason(
                CODE_PUNCH_TIMEOUT,
                REASON_NO_PEERS,
                "no viable peer candidates (drain+wait+get-fallback empty)",
            ));
        }
    }

    // 步④：punch race（window 可注入；C-3 映射表：PunchError 变体 → punch_timeout，
    // detail 载 Display 源错）。T5 B 三态（C1/裁定 1）：Confirmed 既有路径；Partial =
    // 单向观察源在场 → FPX 后进 B 单向建链（裁定 3）；Timeout → K3 细分 zero_observed
    //（guest 且 peers 非空先进 K4 B+ dial-known 支，见 dial_known_after_timeout）。
    // K4：race 消费 socket（Timeout 支不归还）——本地口先取（dial-known 重绑同口 =
    // NAT 映射延续 + host observed-pin 兼容）
    let punch_local_port = tokio_sock.local_addr().map(|a| a.port()).unwrap_or(0);
    let tag = demux_tag(&opts.sid);
    // K1 punch 计时段（Q1 两段并列之一）：race 起跑点起表——候选生成/等待窗不入表
    //（观测口径 = 打洞竞速本身），收束（match 出结果处）停表
    let punch_started = std::time::Instant::now();
    let (raced_sock, confirmed_addr, partial_observed) =
        match race(tokio_sock, tag, opts.role, &peers, punch_window).await {
            Ok(RaceOutcome::Confirmed {
                socket,
                confirmed_addr,
            }) => (socket, Some(confirmed_addr), Vec::new()),
            Ok(RaceOutcome::Partial { socket, observed }) => (socket, None, observed),
            // 窗耗尽无合法观察源（K3 出口二）：guest 且 peers 非空 → K4 B+ dial-known
            //（对已知候选拨号，映射腿/lan/srflx 序，单窗并发上限 2）；失败/host 侧
            // 恒 err(zero_observed)，fallback_eligible=true（FPX write 前失败点口径）
            Ok(RaceOutcome::Timeout) => {
                let punch_ms = punch_started.elapsed().as_millis() as u64;
                if opts.role == Role::Guest {
                    return dial_known_after_timeout(
                        relay,
                        &collected,
                        punch_local_port,
                        punch_ms,
                        portmap_lease,
                    )
                    .await;
                }
                return Err(err_reason(
                    CODE_PUNCH_TIMEOUT,
                    REASON_ZERO_OBSERVED,
                    "punch race: window elapsed without observed source",
                ));
            }
            Err(e) => return Err(err(CODE_PUNCH_TIMEOUT, format!("punch race: {e}"))),
        };
    let punch_ms = punch_started.elapsed().as_millis() as u64;
    // K1 outcome 判定须在步⑥ match confirmed_addr（按值消费）之前落定：
    // Confirmed→"confirmed"、Partial→"partial"（K1 闭集两值）
    let outcome = if confirmed_addr.is_some() {
        "confirmed"
    } else {
        "partial"
    };

    // 步⑤：FPX 指纹交换经 relay 控制信道（codec 复用 transport-quic pub 面，壳内
    // 禁重写；先写本端 39B 再读对端 39B——R3-F1 禁先读后写，controller.rs 同序；
    // 帧长自 fpx_encode 产物锚定 = 39B 单源，不引 pub(crate) 常量）
    let identity = Identity::generate()
        .map_err(|e| err(CODE_PUNCH_TIMEOUT, format!("identity generate: {e}")))?;
    let my_fp = identity.fingerprint();
    let frame_len = fpx_encode(&my_fp).len();
    // K1 fpx 计时段（Q1 两段并列之二）：FPX 写出点起表、读收束（peer_fp 落定处）停表
    //——QUIC 握手段在两表之外（Q1 裁定）
    let fpx_started = std::time::Instant::now();
    // FPX write 起 = GC1 闭集外（裁定 1）：err_after_fpx 构造——relay 流自此消费字节，
    // 句柄不可回交（Prefer 模式亦报错不回退）
    relay
        .write_all(&fpx_encode(&my_fp))
        .await
        .map_err(|e| err_after_fpx(CODE_PUNCH_TIMEOUT, format!("fpx write: {e}")))?;
    let mut frame = vec![0u8; frame_len];
    let peer_fp: [u8; 32] =
        match tokio::time::timeout(FPX_DEADLINE, relay.read_exact(&mut frame)).await {
            Ok(Ok(_)) => fpx_decode(&frame)
                .map_err(|_| err_after_fpx(CODE_PUNCH_TIMEOUT, "fpx decode failed"))?,
            _ => return Err(err_after_fpx(CODE_PUNCH_TIMEOUT, "fpx exchange timeout")),
        };
    let fpx_ms = fpx_started.elapsed().as_millis() as u64;

    // 步⑥：race 产物 socket 上建 QUIC（is_server = role==Host），全流程裹
    // HANDSHAKE_WINDOW；endpoint 随栈 drop 不影响已确立连接（Connection 持驱动存活，
    // controller.rs 晋升后 drop ep 同判例）。T5 B 分流（裁定 3）：Confirmed 走
    // confirmed_addr 既有握手（err_after_fpx——GC1 闭集外不变）；Partial 走单向建链
    // ——host serve-without-confirm 等对端 dial-in / guest 对 observed 源并行 dial，
    // 失败 = GC1 v2 回退闭集第二支（err 构造携带 fallback_eligible=true）经既有 T4
    // 分流臂 prefer 回退 / strict 三码
    let is_server = opts.role == Role::Host;
    let qconn = match confirmed_addr {
        // —— Confirmed 既有路径（步⑥原样）——
        Some(addr) => {
            let ep = endpoint_from_socket(raced_sock, is_server, peer_fp, &identity)
                .map_err(|e| err_after_fpx(CODE_PUNCH_TIMEOUT, format!("quic endpoint: {e}")))?;
            // KI-073（K6）：drop-and-continue 循环弃因变体名计数（guest 臂无循环零
            // 计数 → 后缀恒空，两臂共用下方错误收口不改语义）
            let mut dropped: BTreeMap<&'static str, u64> = BTreeMap::new();
            let conn = if is_server {
                // T7 B 安全收紧（GC2 底线/裁定 1）：host accept 面绑定观察源——握手
                // 完成后 remote_address ∈ {confirmed_addr} 才收（quinn 0.11
                // Connection::remote_address() -> SocketAddr，GC6 实读核实）；异源
                // 连接 drop（句柄归零 → quinn implicit_close）后窗内继续 accept
                // 下一个；窗尽无合法连接 → 既有失败语义（下方 match 原样归并）
                tokio::time::timeout(HANDSHAKE_WINDOW, async {
                    loop {
                        let incoming = ep
                            .accept()
                            .await
                            .ok_or_else(|| std::io::Error::other("endpoint closed"))?;
                        match incoming.await {
                            Ok(conn) if conn.remote_address() == addr => break Ok(conn),
                            // 非观察源：drop 继续收下一个；握手失败：连接已死同路继续
                            //（KI-073：弃因变体名计数——窗尽 detail 按 K6 透传）
                            Ok(_) => {
                                *dropped.entry("remote_mismatch").or_insert(0) += 1;
                                continue;
                            }
                            Err(_) => {
                                *dropped.entry("handshake_failed").or_insert(0) += 1;
                                continue;
                            }
                        }
                    }
                })
                .await
            } else {
                tokio::time::timeout(HANDSHAKE_WINDOW, async {
                    let connecting = ep
                        .connect(addr, SERVER_NAME)
                        .map_err(std::io::Error::other)?;
                    connecting.await.map_err(std::io::Error::other)
                })
                .await
            };
            // K6 后缀在错误收口单点拼装（guest 臂零 drop → 恒空串零改写）
            let drops = dropped_suffix(&dropped);
            let conn = match conn {
                Ok(Ok(c)) => c,
                Ok(Err(e)) => {
                    return Err(err_after_fpx(
                        CODE_PUNCH_TIMEOUT,
                        format!("quic handshake: {e}{drops}"),
                    ))
                }
                Err(_) => {
                    return Err(err_after_fpx(
                        CODE_PUNCH_TIMEOUT,
                        format!("quic handshake window elapsed{drops}"),
                    ))
                }
            };
            match tokio::time::timeout(HANDSHAKE_WINDOW, accept_or_open(conn, !is_server)).await {
                Ok(Ok(q)) => q,
                Ok(Err(e)) => {
                    return Err(err_after_fpx(
                        CODE_PUNCH_TIMEOUT,
                        format!("quic stream: {e}"),
                    ))
                }
                Err(_) => {
                    return Err(err_after_fpx(
                        CODE_PUNCH_TIMEOUT,
                        "quic stream window elapsed",
                    ))
                }
            }
        }
        // —— T5 B 单向建链（裁定 3）：FPX 已完成（peer_fp/identity 步⑤在手，FPX
        // 顺序不动）；失败构造走 err（fallback_eligible=true，GC1 v2 第二支）——
        // prefer 模式经 T4 臂回交 relay 句柄，strict 模式三码 Err 不变
        None => {
            let ep =
                endpoint_from_socket(raced_sock, is_server, peer_fp, &identity).map_err(|e| {
                    // K3 出口三：Partial 观测后建链段全失败面 → partial_dial_failed
                    err_reason(
                        CODE_PUNCH_TIMEOUT,
                        REASON_PARTIAL_DIAL_FAILED,
                        format!("partial punch link: quic endpoint: {e}"),
                    )
                })?;
            // KI-073（K6）：同 Confirmed 臂——host serve 循环弃因计数，guest 臂零计数
            let mut dropped: BTreeMap<&'static str, u64> = BTreeMap::new();
            // 两臂统一产 io::Error 口径（host 超时=窗耗尽、guest 全灭/窗耗尽同域——
            // detail 单源 "partial punch link" 前缀在下方 match 收口）
            let conn = if is_server {
                // host serve-without-confirm：observed 对端主动 dial-in，本端只 accept
                //（窗 = HANDSHAKE_WINDOW 既有常量不改）。T7 B 安全收紧（GC2 底线/
                // 裁定 1）落地：握手完成后 remote_address ∈ observed 源集（GC2 三重
                // 校验全过者）才收；异源 drop（句柄归零 → quinn implicit_close）/
                // 握手失败均窗内继续 accept 下一个；窗尽无合法连接 → 既有失败语义
                let allowed: Vec<SocketAddr> = partial_observed.iter().map(|o| o.addr).collect();
                match tokio::time::timeout(HANDSHAKE_WINDOW, async {
                    loop {
                        let incoming = ep
                            .accept()
                            .await
                            .ok_or_else(|| std::io::Error::other("endpoint closed"))?;
                        match incoming.await {
                            Ok(conn) if allowed.contains(&conn.remote_address()) => break Ok(conn),
                            // 弃因计数同 Confirmed 臂（KI-073 → K6 窗尽后缀）
                            Ok(_) => {
                                *dropped.entry("remote_mismatch").or_insert(0) += 1;
                                continue;
                            }
                            Err(_) => {
                                *dropped.entry("handshake_failed").or_insert(0) += 1;
                                continue;
                            }
                        }
                    }
                })
                .await
                {
                    Ok(Ok(c)) => Ok(c),
                    Ok(Err(e)) => Err(e),
                    Err(_) => Err(std::io::Error::other("serve window elapsed")),
                }
            } else {
                // guest observed-dial：对 observed 源并行 dial（select_ok 先成先取——
                // 终审 NEW-1：join_all 全量收束语义下单个黑洞 dial 悬挂即掩蔽整窗收
                // 「observed dial window elapsed」，先成先取消除掩蔽、其余随弃；总窗
                // HANDSHAKE_WINDOW 与全灭/窗尽错误口径逐字不动）
                let dials: Vec<_> = partial_observed
                    .iter()
                    .filter_map(|o| ep.connect(o.addr, SERVER_NAME).ok())
                    .collect();
                if dials.is_empty() {
                    // 空守卫前置：select_ok 空集 panic 面 + join_all 空集同口径
                    // （全 connect 构造失败 = 无可 dial 源即时全灭，原文案不变）
                    Err(std::io::Error::other("all observed dials failed"))
                } else {
                    match tokio::time::timeout(HANDSHAKE_WINDOW, futures::future::select_ok(dials))
                        .await
                    {
                        Ok(Ok((conn, _rest))) => Ok(conn),
                        Ok(Err(_)) => Err(std::io::Error::other("all observed dials failed")),
                        Err(_) => Err(std::io::Error::other("observed dial window elapsed")),
                    }
                }
            };
            // K6 后缀单点拼装（窗尽/失败收口；零 drop 恒空串）；K3 出口三：全失败面
            // 携 partial_dial_failed（T5 B 单向建链段 = Partial 观测后 dial/handshake）
            let drops = dropped_suffix(&dropped);
            let conn = match conn {
                Ok(c) => c,
                Err(e) => {
                    return Err(err_reason(
                        CODE_PUNCH_TIMEOUT,
                        REASON_PARTIAL_DIAL_FAILED,
                        format!("partial punch link: {e}{drops}"),
                    ))
                }
            };
            match tokio::time::timeout(HANDSHAKE_WINDOW, accept_or_open(conn, !is_server)).await {
                Ok(Ok(q)) => q,
                Ok(Err(e)) => {
                    return Err(err_reason(
                        CODE_PUNCH_TIMEOUT,
                        REASON_PARTIAL_DIAL_FAILED,
                        format!("partial punch link: quic stream: {e}"),
                    ))
                }
                Err(_) => {
                    return Err(err_reason(
                        CODE_PUNCH_TIMEOUT,
                        REASON_PARTIAL_DIAL_FAILED,
                        "partial punch link: quic stream window elapsed",
                    ))
                }
            }
        }
    };
    // 步⑥收束：数据面已直连。relay 所有权在调用方 [`decide_connect_with_sock`]（借用
    // 化后本函数零 drop）——控制信道关闭随 Ok 返回后调用方收口（C-2 ⑥ 语义不变）；
    // K1 观测面随产物同出（GC5 单源：装配点 = Direct 成功收束点唯一）；映射租约随
    // Decision::Direct 出壳（fix-1：引擎会话闭包持有至收尾显式 release，Drop 仅异常
    // 兜底——K5 会话级生命周期，禁 run_strict 局部 drop 中途删针孔）
    Ok((
        qconn,
        DirectInfo {
            punch_ms,
            fpx_ms,
            outcome,
        },
        portmap_lease,
    ))
}

// ---------- T3 K4 B+：dial-known（观测拨号增强，guest Timeout 支） ----------

/// dial-known 并发上限（K4 逐字：同时 2 个 dial；单元断言见
/// dial_known_concurrency_cap）。
const DIAL_KNOWN_CONCURRENCY: usize = 2;
/// 同类型组内取前 2（K4/裁定①：同类型内按地址序去重后取前 2——三组合计上界 6）。
const DIAL_KNOWN_PER_GROUP: usize = 2;

/// guest race 窗耗尽（Timeout，含零观测）出口的 K4 B+ 支：对**已知候选** dial——
/// 顺序 portmap 候选→lan→srflx（[`dial_known_candidates`]），并发上限 2
///（[`dial_first_ok`]），dial 总窗 = HANDSHAKE_WINDOW 单窗（总窗内一次放完/截断，
/// 禁多波次拖过 host serve 窗）。先完成 QUIC 握手者即用，余者 drop。
///
/// FPX 探针序（偏离 R3-F1 先写序的推导留痕）：本支**读探针先行**——guest Timeout
/// 时对端宿命两分支：host Partial（host 在 race 出口已先写 FPX、正 12s 读待收）或
/// host Timeout（host 永不写 FPX，prefer 档已回退 relay 数据面）。读探针在两分支
/// 均不互等（Partial 帧已在管/在途；Timeout 无帧可等），R3-F1 防的「双端先读互等」
/// 死锁结构性不可达；而先写序会把 39B FPX 帧写进对端已回退的数据流（ack 通道帧头
/// 即崩，GC4 回退兜底破约）——K4「保留 GC4 回退兜底」只有读探针先行可满足，故本支
/// 读先于写（契约「FPX 读超时/对端缺席出口一律 err」的失败面恰为读探针两失败形）。
///
/// 全部失败出口一律 `err`（fallback_eligible=true，K4：禁 err_after_fpx）+ reason =
/// zero_observed（K3：该支根因 = 零观测窗尽；partial_dial_failed 按 K3 定义仅限
/// Partial 观测面）。成功产物的 outcome = "confirmed"（QUIC 握手完成即双向实通——
/// 观测面诚实口径；race 段毫秒照计入 punch_ms，Q1 两段并列口径不变）。
///
/// 拨号 socket 重绑同口（punch 本地口）：portmap 映射与对端 observed-pin 都锚原口，
/// 同口重绑保两锚（NAT 映射对内转发 + host serve 臂 remote∈observed 放行）；重绑
/// 失败降级临时口（诚实降级——dial 仍可单腿成立，仅 pin/映射兼容性让位）。
#[allow(clippy::too_many_arguments)] // 支入口六参 = run_strict 现场产物移交，禁为 lint 凑结构体改面
async fn dial_known_after_timeout<C>(
    relay: &mut C,
    peers: &[Cand],
    punch_local_port: u16,
    punch_ms: u64,
    portmap_lease: Option<portmap::PortmapLease>,
) -> Result<(QuicConn, DirectInfo, Option<portmap::PortmapLease>), StrictDirectError>
where
    C: AsyncRead + AsyncWrite + Unpin + Send,
{
    // ① FPX 读探针（读先行推导见 fn 注）：读超时/对端缺席/非 FPX 帧 = 对端缺席档
    //（K4：一律 err 禁 err_after_fpx）。读窗 = HANDSHAKE_WINDOW：host Partial 必须
    // 曾与本端并发 race（skew < punch 窗），其 FPX 帧最迟于本端窗尽后 punch 窗+ε
    // 在管——5s 窗覆盖全部可达拓扑；纯缺席档窗尽截断（单窗内不放多段）。
    // F1（Ruling-7）：手动 read 循环精确计量消费字节（read_exact 被 timeout 掐断时
    // 已读字节去向不可考——逐字节回放要求精确）；consumed 随支内全部失败出口以
    // `fail` 单点装配进 StrictDirectError.replay（含探针成功后段——39B 对端帧字节
    // 已消费，回放载体语义完整）
    let identity = Identity::generate()
        .map_err(|e| err(CODE_PUNCH_TIMEOUT, format!("identity generate: {e}")))?;
    let my_fp = identity.fingerprint();
    let frame_len = fpx_encode(&my_fp).len();
    let fpx_started = std::time::Instant::now();
    // 支内统一失败构造：探针消费字节随错误携带（F1 回放载体——decision 回退臂据
    // replay 非空走 RelayReplay/PrefixedConn）
    let fail = |detail: String, consumed: &[u8]| {
        let mut e = err_reason(CODE_PUNCH_TIMEOUT, REASON_ZERO_OBSERVED, detail);
        e.replay = consumed.to_vec();
        e
    };
    let mut consumed: Vec<u8> = Vec::new();
    let probe_deadline = tokio::time::Instant::now() + HANDSHAKE_WINDOW;
    let mut scratch = [0u8; 64];
    loop {
        if consumed.len() == frame_len {
            break;
        }
        // 读窗上界 = 帧长余量（禁过读——超出 frame_len 的字节必须留在流内由回放
        // 载体续传，read_exact 语义在此不可用即此因）
        let want = frame_len - consumed.len();
        match tokio::time::timeout_at(probe_deadline, relay.read(&mut scratch[..want])).await {
            Ok(Ok(0)) => {
                // EOF：对端 strict 掉线/连接亡——已读部分照实回放
                return Err(fail(
                    "dial-known fpx probe: peer absent (stream closed)".into(),
                    &consumed,
                ));
            }
            Ok(Ok(n)) => {
                consumed.extend_from_slice(&scratch[..n]);
                continue;
            }
            Ok(Err(e)) => {
                return Err(fail(format!("dial-known fpx probe: read: {e}"), &consumed));
            }
            // 窗尽（含部分读超时）：K4 缺席档——consumed 可能 <39（部分读），逐字节回放
            Err(_) => {
                return Err(fail(
                    "dial-known fpx probe: peer absent or read timeout".into(),
                    &consumed,
                ));
            }
        }
    }
    let peer_fp: [u8; 32] = match fpx_decode(&consumed) {
        Ok(fp) => {
            // N1（Ruling-8）语义分界：FPX 互镜完成 = 39B 已入账控制面流量（双方流位
            // 均在 post-FPX 边界）——立即清空 consumed，出口⑤-⑨自然携空 replay 走裸
            // Relay 分流（幽灵回放会使 run_recv 首读 [FPX][HELLO] → AFFP1 头
            // len≈1.09GB → FrameTooLarge 回退传输腐化）；误吞的数据面字节（decode
            // 前失败出口）照旧回放
            consumed.clear();
            fp
        }
        // not-fpx = 对端已回退且在写数据帧（F1 目标拓扑）——字节必须回放
        Err(_) => {
            return Err(fail(
                "dial-known fpx probe: peer frame not fpx (peer already fell back)".into(),
                &consumed,
            ))
        }
    };
    // ② 写己帧补全互镜（host Partial 臂正读待收——对称序在该臂成立）
    relay
        .write_all(&fpx_encode(&my_fp))
        .await
        .map_err(|e| fail(format!("dial-known fpx write: {e}"), &consumed))?;
    let fpx_ms = fpx_started.elapsed().as_millis() as u64;

    // ③ 拨号 socket 同口重绑（fn 注推导）
    let dial_sock = std::net::UdpSocket::bind(("0.0.0.0", punch_local_port))
        .or_else(|_| std::net::UdpSocket::bind("0.0.0.0:0"))
        .map_err(|e| {
            let mut e = err(CODE_UDP_BLOCKED, format!("dial-known rebind: {e}"));
            e.replay = consumed.clone();
            e
        })?;
    let ep = endpoint_from_socket(dial_sock, false, peer_fp, &identity)
        .map_err(|e| fail(format!("dial-known quic endpoint: {e}"), &consumed))?;

    // ④ 拨号池：候选序 + 并发上限 2 + 总窗单窗（一次放完/截断）；先成先取余者随弃
    //（quinn Connecting Drop 不伤胜者连接——CONNECTION_CLOSE 独立发于被弃连接）
    let known = dial_known_candidates(peers);
    let ep_ref = &ep;
    let dials: Vec<_> = known
        .iter()
        .filter_map(|c| {
            let addr = SocketAddr::new(c.ip.parse().ok()?, c.port);
            Some(async move {
                // 捕 &ep 引用（FnMut 面禁 move——ep 单实例多 dial 共用，endpoint 语义同）
                match ep_ref.connect(addr, SERVER_NAME) {
                    // 单 dial 超时 = HANDSHAKE_WINDOW 现值（K4 逐字）——总窗同值兜底截断
                    Ok(connecting) => tokio::time::timeout(HANDSHAKE_WINDOW, connecting)
                        .await
                        .ok()?
                        .ok(),
                    Err(_) => None,
                }
            })
        })
        .collect();
    let conn = match tokio::time::timeout(
        HANDSHAKE_WINDOW,
        dial_first_ok(dials, DIAL_KNOWN_CONCURRENCY, HANDSHAKE_WINDOW),
    )
    .await
    {
        Ok(Some(conn)) => conn,
        // 全灭/窗尽（K4 截断口径）：err + zero_observed + 可回退（GC4 兜底保留）
        _ => {
            return Err(fail(
                "dial-known: all known dials failed or window elapsed".into(),
                &consumed,
            ))
        }
    };
    let qconn = match tokio::time::timeout(HANDSHAKE_WINDOW, accept_or_open(conn, true)).await {
        Ok(Ok(q)) => q,
        Ok(Err(e)) => return Err(fail(format!("dial-known quic stream: {e}"), &consumed)),
        Err(_) => {
            return Err(fail(
                "dial-known quic stream window elapsed".into(),
                &consumed,
            ))
        }
    };
    // ⑤ 成功收束：DirectInfo 装配同 run_strict 收束点口径（punch_ms = race 窗段，
    // fpx_ms = 探针+补写段；outcome = confirmed——握手即双向实通证）
    Ok((
        qconn,
        DirectInfo {
            punch_ms,
            fpx_ms,
            outcome: "confirmed",
        },
        portmap_lease,
    ))
}

/// K4 dial-known 候选序（裁定①识别法）：priority==PRIORITY_PORTMAP(120) 组最先、
/// 再 type=lan 组、再 type=ipv4_srflx 组——K2 让映射候选骑 lan/srflx type，只能以
/// priority 区分；同组内按 (ip,port) 字典序去重后取前 2。合法性闸与 filter_peers
/// 同串（relay 拒/非 IPv4 拒/type 出闭集拒——两处判据禁漂移，race 面与 dial 面同源）。
fn dial_known_candidates(peers: &[Cand]) -> Vec<Cand> {
    let mut portmap_group: Vec<Cand> = Vec::new();
    let mut lan_group: Vec<Cand> = Vec::new();
    let mut srflx_group: Vec<Cand> = Vec::new();
    for c in peers {
        // 合法性闸（filter_peers 同串）：relay/非 IPv4/闭集外 kind 不可拨
        if c.kind == KIND_RELAY
            || !matches!(c.ip.parse::<IpAddr>(), Ok(IpAddr::V4(_)))
            || (c.kind != KIND_LAN && c.kind != KIND_SRFLX)
        {
            continue;
        }
        if c.priority == PRIORITY_PORTMAP {
            portmap_group.push(c.clone());
        } else if c.kind == KIND_LAN {
            lan_group.push(c.clone());
        } else {
            srflx_group.push(c.clone());
        }
    }
    let mut out = Vec::new();
    for group in [&mut portmap_group, &mut lan_group, &mut srflx_group] {
        // 地址序排序 + 相邻去重 = 同组内按地址序去重（K4 逐字）；前 2 截断
        group.sort_by(|a, b| (&a.ip, a.port).cmp(&(&b.ip, b.port)));
        group.dedup_by(|a, b| a.ip == b.ip && a.port == b.port);
        out.extend(group.iter().take(DIAL_KNOWN_PER_GROUP).cloned());
    }
    out
}

/// K4 dial-known 拨号池：cap = 并发上限（buffer_unordered——同 cap 在飞），window =
/// 总窗单窗（窗尽整体截断，禁多波次）；首个完成 QUIC 握手者即用，其余随流停转
/// drop。泛型面 = 并发上限断言可注入计数 future（dial_known_concurrency_cap），
/// 生产调用传 quinn Connecting 映射 future。
async fn dial_first_ok<Fut, T>(dials: Vec<Fut>, cap: usize, window: Duration) -> Option<T>
where
    Fut: Future<Output = Option<T>>,
{
    use futures::StreamExt;
    // Box::pin = 裸 async 块非 Unpin，Next 借用未来需钉住整流（futures pin_project 面）
    let mut pool = Box::pin(
        futures::stream::iter(dials)
            .buffer_unordered(cap)
            .filter_map(|r| async move { r }),
    );
    tokio::time::timeout(window, pool.next())
        .await
        .ok()
        .flatten()
}

/// std→tokio UDP 转换（from_std 前必须置非阻塞，controller.rs 同序——否则 panic）。
fn to_tokio_udp(s: std::net::UdpSocket) -> Result<tokio::net::UdpSocket, std::io::Error> {
    s.set_nonblocking(true)?;
    tokio::net::UdpSocket::from_std(s)
}

/// STUN 服务器表解析（host:port 字面/域名两形态）：逐项 `tokio::net::lookup_host`
/// 取首个 IPv4 地址——relayoffer AssembleURLs 产出域名条目（如
/// 203-0-113-10.sslip.io:3478），IP 字面 `parse::<SocketAddr>` 会整表静默弃
/// （srflx 恒不产 + nat 判据结构性失效）；解析失败/仅 v6 记录弃因后弃（探测降级
/// lan-only，honest degradation——坏配置不虚构 srflx 项，但不再静默）。
async fn parse_stun_addrs(servers: &[String]) -> Vec<SocketAddr> {
    let mut out = Vec::with_capacity(servers.len());
    for s in servers {
        match tokio::net::lookup_host(s.as_str()).await {
            Ok(addrs) => match addrs.into_iter().find(|a| a.is_ipv4()) {
                Some(a) => out.push(a),
                // 仅 v6 解析 = 对 0.0.0.0 v4 punch socket 不可达：记弃因
                None => eprintln!("stun entry dropped (no ipv4 resolved): {s}"),
            },
            // 单项解析失败不致命：记弃因（stderr 可观测面，live 冒烟 --nocapture 可见）
            Err(e) => eprintln!("stun entry dropped (resolve failed): {s}: {e}"),
        }
    }
    out
}

/// lan 项 IP 发现：独立 throwaway socket UDP connect 只做路由选路（不出数据包），
/// local_addr 即出口接口 IP——punch socket 保持非连接形态（punch.rs 纪律禁 connect）。
fn lan_ip_via_connect(dst: SocketAddr) -> Option<IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect(dst).ok()?;
    Some(s.local_addr().ok()?.ip())
}

/// 本端 candidates 生成（C-2 ②）：lan 项（priority=100 钉值）+ STUN 反射 ipv4_srflx
/// 项（priority=110 钉值；D-3 port-only 差异观测时降值 105）。STUN 探测内嵌 nat
/// 判据（C-3 + D-3 收窄）：观测点反射地址 **IP** 维不一致 → 对称 NAT（本端双观测点
/// 判据——对端不可观测，架构「双侧」以本端 symmetric 观测近似）→ fail fast 于
/// race 前（对称 NAT 打洞无望，不耗窗口）；IP 同仅 port 异 = 端口保持型 NAT 观测，
/// 不误报、srflx 降值继续；样本 <2 不判据，照常 race 由窗口耗尽兜底。pub(crate) =
/// U-R-02 C-1 ① 复用面（recv_answer/T4 互证经 run_strict 同链消费，另立实现即协议
/// 复刻违规）。
pub(crate) async fn generate_candidates(
    sock: &tokio::net::UdpSocket,
    stun: &[SocketAddr],
) -> Result<Vec<Cand>, StrictDirectError> {
    let local = sock
        .local_addr()
        .map_err(|e| err(CODE_UDP_BLOCKED, format!("local_addr: {e}")))?;
    // lan IP：STUN 首目标优先路由探测，回退公共路由探测，再回退本机绑定地址
    // （0.0.0.0/127 段对端剔条无害——race 不可达照常超时分类）
    let lan_ip = stun
        .first()
        .and_then(|s| lan_ip_via_connect(*s))
        .or_else(|| lan_ip_via_connect(SocketAddr::from(([8, 8, 8, 8], 80))))
        .unwrap_or(local.ip());
    let mut cands = vec![Cand {
        kind: KIND_LAN.to_string(),
        ip: lan_ip.to_string(),
        port: local.port(),
        priority: PRIORITY_LAN,
        // 公告位于上报面统一注入（report_candidates 按 opts.probe_port 覆写）——
        // 生成面不感知应答器存在（收发两侧共用本函数）
        probe_port: None,
    }];
    let mut mapped: Vec<SocketAddr> = Vec::new();
    for srv in stun {
        match stun_probe(sock, *srv).await {
            Ok(Some(m)) => {
                if !mapped.contains(&m) {
                    mapped.push(m);
                }
            }
            // 无响应/不可解析 = 无样本：不判据，探测降级
            Ok(None) => {}
            // 首包 send 失败 = udp_blocked（C-3 判据映射表逐字）
            Err(e) => return Err(err(CODE_UDP_BLOCKED, format!("stun send: {e}"))),
        }
    }
    // D-3 判据收窄（C5）：对称 NAT 判定改 IP 维——映射 IP 跨观测点不同才 fail
    // fast（GC1 三码闭集与 fail-hard 不动）；IP 同仅 port 异 = 端口保持型 NAT 的
    // 多观测点端口轮换，punch 仍有望 → 不误报，srflx 降值后继续进 race；样本 <2
    // 不判据（现状维持，窗口耗尽兜底）。
    if mapped.len() >= 2 && mapped.windows(2).any(|w| w[0].ip() != w[1].ip()) {
        return Err(err(
            CODE_NAT_SYMMETRIC_BILATERAL,
            format!(
                "reflexive mapping mismatch across {} observers",
                mapped.len()
            ),
        ));
    }
    // 去重保证 len>=2 时映射两两互异：IP 无差异即必有 port 差异 → 降值载体
    //（F-6：无可断言注记 → 钉 priority）；单样本维持满值不降。
    let srflx_priority = if mapped.len() >= 2 {
        PRIORITY_SRFLX_DEGRADED
    } else {
        PRIORITY_SRFLX
    };
    if let Some(m) = mapped.first() {
        cands.push(Cand {
            kind: KIND_SRFLX.to_string(),
            ip: m.ip().to_string(),
            port: m.port(),
            priority: srflx_priority,
            probe_port: None, // 同 lan 项：公告位于 report_candidates 统一注入
        });
    }
    Ok(cands)
}

/// portmap 映射候选（K2，T2）：mapped IP ∈ RFC1918 → lan 型（双 NAT 外层 WAN 口
/// 语义），否则 ipv4_srflx；priority=120 钉值（PRIORITY_PORTMAP）。wire 形不变
///（server filter 零改动——type 闭集 lan|ipv4_srflx 原样复用）。
fn portmap_candidate(mapped: SocketAddr) -> Cand {
    let rfc1918 = match mapped.ip() {
        IpAddr::V4(v4) => v4.is_private(),
        IpAddr::V6(_) => false,
    };
    Cand {
        kind: if rfc1918 { KIND_LAN } else { KIND_SRFLX }.to_string(),
        ip: mapped.ip().to_string(),
        port: mapped.port(),
        priority: PRIORITY_PORTMAP,
        probe_port: None, // 公告位于 report_candidates 统一注入
    }
}

/// 单 server 一轮 Binding 探测：send_to 错误上抛（udp_blocked 判据）；读超时/非本
/// 事务/不可解析 = Ok(None)（无样本）。
async fn stun_probe(
    sock: &tokio::net::UdpSocket,
    server: SocketAddr,
) -> Result<Option<SocketAddr>, std::io::Error> {
    let mut txn = [0u8; 12];
    use rand::RngCore;
    rand::thread_rng().fill_bytes(&mut txn);
    sock.send_to(&stun_binding_request(txn), server).await?;
    let mut buf = [0u8; 1500];
    match tokio::time::timeout(STUN_PROBE_TIMEOUT, sock.recv_from(&mut buf)).await {
        Ok(Ok((n, _src))) => Ok(stun_parse_xor_mapped(&buf[..n], &txn)),
        Ok(Err(e)) => Err(e),
        Err(_) => Ok(None),
    }
}

/// 构造 Binding 请求（20B 头，无属性——msg_len=0）。
fn stun_binding_request(txn: [u8; 12]) -> [u8; STUN_HEADER] {
    let mut m = [0u8; STUN_HEADER];
    m[..2].copy_from_slice(&STUN_BINDING_REQUEST.to_be_bytes());
    m[4..8].copy_from_slice(&STUN_MAGIC.to_be_bytes());
    m[8..].copy_from_slice(&txn);
    m
}

/// 解析 Binding 成功响应的 XOR-MAPPED-ADDRESS（IPv4 子集——family≠0x01 视同无样本，
/// stunprobe classify ip4 强制族同口径）：长度/类型/cookie/事务任一不符 → None。
fn stun_parse_xor_mapped(resp: &[u8], txn: &[u8; 12]) -> Option<SocketAddr> {
    if resp.len() < STUN_HEADER
        || u16::from_be_bytes([resp[0], resp[1]]) != STUN_BINDING_SUCCESS
        || u32::from_be_bytes([resp[4], resp[5], resp[6], resp[7]]) != STUN_MAGIC
        || resp[8..STUN_HEADER] != txn[..]
        || STUN_HEADER + u16::from_be_bytes([resp[2], resp[3]]) as usize != resp.len()
    {
        return None;
    }
    let mut off = STUN_HEADER;
    while off + 4 <= resp.len() {
        let attr = u16::from_be_bytes([resp[off], resp[off + 1]]);
        let attr_len = u16::from_be_bytes([resp[off + 2], resp[off + 3]]) as usize;
        let val = off + 4;
        if val + attr_len > resp.len() {
            return None;
        }
        if attr == STUN_ATTR_XOR_MAPPED && attr_len >= 8 {
            let v = &resp[val..val + attr_len];
            if v[1] != 0x01 {
                return None;
            }
            let port = u16::from_be_bytes([v[2], v[3]]) ^ (STUN_MAGIC >> 16) as u16;
            let ip = u32::from_be_bytes([v[4], v[5], v[6], v[7]]) ^ STUN_MAGIC;
            return Some(SocketAddr::from((std::net::Ipv4Addr::from(ip), port)));
        }
        off = val + ((attr_len + 3) & !3); // TLV 4B 对齐步进
    }
    None
}

/// candidates REST 上报（C-2 ②尾）：POST /api/v1/sessions/{id}/candidates，
/// Bearer + **Idempotency-Key**（契约 §3.5 强制头，缺头 400——rest.ts pair 判例）。
/// 失败归并 punch_timeout：三码闭集内上报失败 = 对端永无本端候选，直连必败，
/// 超时口径同归并（detail 载源错；禁发明第四码）。pub(crate) = U-R-02 C-1 ① 复用面
/// （同 generate_candidates——recv_answer/T4 经 run_strict 同链消费）。
pub(crate) async fn report_candidates(
    http: &reqwest::Client,
    opts: &StrictOpts,
    cands: &[Cand],
) -> Result<(), StrictDirectError> {
    let url = format!(
        "{}/api/v1/sessions/{}/candidates",
        opts.base_url.trim_end_matches('/'),
        opts.session_id
    );
    let resp = http
        .post(url)
        .bearer_auth(&opts.device_token)
        .header("Idempotency-Key", idem_key())
        // C10 公告位注入（POST 构造点单面收口）：每条目 probe_port = 本端统一应答器
        // 口（同值）；None = 不带键（skip_serializing_if——应答器未运行/绑定失败缺席
        // 语义，C1 契约 0=缺席）
        .json(&serde_json::json!({
            "candidates": cands
                .iter()
                .map(|c| Cand { probe_port: opts.probe_port, ..c.clone() })
                .collect::<Vec<_>>()
        }))
        .send()
        .await
        .map_err(|e| err(CODE_PUNCH_TIMEOUT, format!("candidates report: {e}")))?;
    if !resp.status().is_success() {
        return Err(err(
            CODE_PUNCH_TIMEOUT,
            format!("candidates report: http {}", resp.status().as_u16()),
        ));
    }
    Ok(())
}

/// 幂等键：UUID v4 形态（rand 手卷——禁为此引 uuid dep；version/variant 位按 RFC
/// 4122 置位）。
fn idem_key() -> String {
    use rand::RngCore;
    let mut b = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex = format!("{:032x}", u128::from_be_bytes(b));
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// peers 过滤（C-2 ③）：type=relay 一律剔除（FR-10.9 不进中继候选池）→ socket 族
/// 滤 ipv6（punch socket 为 0.0.0.0 v4，v6 条目不可达）→ lan/srflx allowlist →
/// 去重。不可解析条目剔不拒批（Trickle 语义，server Filter 同口径）。
fn filter_peers(cands: Vec<Cand>) -> Vec<SocketAddr> {
    let mut out: Vec<SocketAddr> = Vec::new();
    for c in cands {
        if c.kind == KIND_RELAY {
            continue;
        }
        let Ok(IpAddr::V4(ip)) = c.ip.parse::<IpAddr>() else {
            continue;
        };
        if c.kind != KIND_LAN && c.kind != KIND_SRFLX {
            continue;
        }
        let addr = SocketAddr::from((ip, c.port));
        if !out.contains(&addr) {
            out.push(addr);
        }
    }
    out
}

/// contains 全值去重并入（D-2 合并口径，ruling-2）：与 drain 合并同 collected 缓冲
/// 同口径——Cand 派生 PartialEq 全值判等，重复条目不重复入池（race 目标唯一性由
/// filter_peers addr 维去重守，本函数守缓冲卫生）。
fn merge_unique(pool: &mut Vec<Cand>, incoming: Vec<Cand>) {
    for c in incoming {
        if !pool.contains(&c) {
            pool.push(c);
        }
    }
}

/// candidates GET 兜底（C4 / D-2，lan-direct 批 T2）：GET /api/v1/sessions/{id}/
/// candidates 拉对端累计候选——run_strict 候选等待窗入场 peers 空时单击调用（等待
/// 窗内不轮询）。机会式兜底：任何失败（网络/非 2xx/形状拒）返回空 Vec 不阻断主
/// 流程（等待窗原语义与 punch_timeout 兜底不变）；失败记一行 warn 载错误类别 +
/// HTTP 状态码（GC4：无 token——错误面经 without_url 剥 URL，本端点无 query）。
async fn fetch_candidates(
    http: &reqwest::Client,
    base_url: &str,
    device_token: &str,
    session_id: &str,
) -> Vec<Cand> {
    // 路径形态与 report_candidates 同源（同端点两动词；trim 兜 base 尾斜杠漂移）
    let url = format!(
        "{}/api/v1/sessions/{}/candidates",
        base_url.trim_end_matches('/'),
        session_id
    );
    let outcome: Result<Vec<Cand>, String> = async {
        // Bearer 复用 rest 鉴权形态（authed_get_json 同款头）；run_strict 持裸
        // http+token，401 重签层（identity 目录上下文）不在兜底面——失败即空 Vec
        let resp = http
            .get(&url)
            .bearer_auth(device_token)
            .send()
            .await
            .map_err(|e| format!("transport: {}", e.without_url()))?;
        if !resp.status().is_success() {
            // 信封不读——错误码权威在服务端，兜底面只载类别 + 状态码（GC4 可见性）
            return Err(format!("http {}", resp.status().as_u16()));
        }
        let body: CandidatesResponse = resp
            .json()
            .await
            .map_err(|e| format!("shape: {}", e.without_url()))?;
        Ok(body.candidates)
    }
    .await;
    match outcome {
        Ok(cands) => cands,
        Err(category) => {
            eprintln!("candidates get fallback skipped ({category})");
            Vec::new()
        }
    }
}

/// GET candidates 响应信封（Q9 逐字形状单键；条目 = server candidates.Candidate
/// 镜像 Cand 同形——store.go json 标签 type/ip/port/priority + probe_port
/// omitempty，Cand Deserialize 已对齐）。candidates 键缺席 = 形状拒（server 恒
/// 非 nil 序列化 []，缺席即非契约响应）。
#[derive(Deserialize)]
struct CandidatesResponse {
    candidates: Vec<Cand>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    use tokio::sync::Mutex as AsyncMutex;

    /// 全局静态（pending/gate）跨测试共享且测试默认并行——串行锁防互踩。用 tokio
    /// Mutex 而非 std：T3 异步用例（run_strict）持锁跨 await，std Mutex 会绊
    /// await_holding_lock 且阻塞调度；同步用例经 blocking_lock 复用同一把。
    static ROUTE_LOCK: AsyncMutex<()> = AsyncMutex::const_new(());

    /// 钉路由起点：清 pending 多路表 + 清门多路表（全 tx/rx 随之死亡，下一 take_rx
    /// 换新通道）。
    fn reset_routing() {
        pendings().lock().expect("pendings poisoned").clear();
        gates().lock().expect("gates poisoned").clear();
    }

    fn cand(kind: &str, ip: &str, port: u16) -> Cand {
        Cand {
            kind: kind.to_string(),
            ip: ip.to_string(),
            port,
            priority: 100,
            probe_port: None, // 本地生成面初值：公告位于 report_candidates 注入
        }
    }

    fn cands_json(v: Vec<Cand>) -> JsonValue {
        serde_json::to_value(v).expect("test cands serialize")
    }

    /// 装配 StrictOpts（REST 基址 = 测试应答器；stun_servers 按用例覆盖）。
    fn strict_opts(session_id: &str, base: &str) -> StrictOpts {
        StrictOpts {
            session_id: session_id.to_string(),
            sid: "sid-t3-test".to_string(),
            role: Role::Host,
            base_url: base.to_string(),
            device_token: "tok-t3-test".to_string(),
            stun_servers: Vec::new(),
            probe_port: None, // C10 公告位缺省；公告用例逐项覆写为 Some(实口)
        }
    }

    /// 手卷 STUN 成功响应（C.12 口径：0x0101 + cookie + 单 XOR-MAPPED-ADDRESS v4；
    /// 事务 ID 原样回带——mock 对端仅此一处构造，生产只解析不编码）。
    fn stun_success_response(txn: &[u8; 12], mapped: (Ipv4Addr, u16)) -> Vec<u8> {
        let mut m = Vec::with_capacity(32);
        m.extend_from_slice(&STUN_BINDING_SUCCESS.to_be_bytes());
        // msg_len = TLV 全长 12B（属性头 4B + 值域 8B——stunobs MappedAddress 同口径）
        m.extend_from_slice(&12u16.to_be_bytes());
        m.extend_from_slice(&STUN_MAGIC.to_be_bytes());
        m.extend_from_slice(txn);
        m.extend_from_slice(&STUN_ATTR_XOR_MAPPED.to_be_bytes());
        m.extend_from_slice(&8u16.to_be_bytes()); // attr len
        m.push(0x00); // 保留字节
        m.push(0x01); // family = IPv4
        let xport = mapped.1 ^ (STUN_MAGIC >> 16) as u16;
        m.extend_from_slice(&xport.to_be_bytes());
        let xip = u32::from(mapped.0) ^ STUN_MAGIC;
        m.extend_from_slice(&xip.to_be_bytes());
        m
    }

    /// 本地 UDP mock STUN server：收 Binding 请求回带事务 ID 的 XORMAPPED 应答。
    /// 返回监听地址（opts.stun_servers 装配用）；任务随测试 runtime drop 收敛。
    async fn spawn_stun_mock(mapped: (Ipv4Addr, u16)) -> SocketAddr {
        let sock = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("mock bind");
        let addr = sock.local_addr().expect("mock addr");
        tokio::spawn(async move {
            let mut buf = [0u8; 64];
            loop {
                let Ok((n, src)) = sock.recv_from(&mut buf).await else {
                    return;
                };
                if n < STUN_HEADER {
                    continue;
                }
                let mut txn = [0u8; 12];
                txn.copy_from_slice(&buf[8..20]);
                let _ = sock
                    .send_to(&stun_success_response(&txn, mapped), src)
                    .await;
            }
        });
        addr
    }

    // ---------- T2：候选缓冲双结构 ----------

    /// ① 路由面（按 session 多路）：rx 在场 → 帧进本会话通道缓冲（pending 空）；
    /// rx 弃后 → 帧退回本会话 pending 桶（drain 可取）。
    #[test]
    fn push_routes_channel_then_pending() {
        let _guard = ROUTE_LOCK.blocking_lock();
        reset_routing();
        let mut rx = take_rx("sess-a"); // 持有 rx：路由走 sess-a 通道

        push_peer_candidates("sess-a", cands_json(vec![cand("lan", "192.168.1.5", 5000)]))
            .expect("push must succeed");
        assert!(
            drain_pending("sess-a").is_empty(),
            "rx 在场：帧缓冲在通道，pending 必空"
        );
        // 通道缓冲帧应达（try_recv 零等待——unbounded 通道 send 即就绪）
        let got = rx.try_recv().expect("buffered frame must be in channel");
        assert_eq!(got.session_id, "sess-a");
        assert_eq!(got.cands, vec![cand("lan", "192.168.1.5", 5000)]);

        // rx 弃：tx 死 → push 退回 sess-a pending 桶
        drop(rx);
        push_peer_candidates(
            "sess-a",
            cands_json(vec![cand("ipv4_srflx", "203.0.113.9", 6000)]),
        )
        .expect("push must succeed");
        let drained = drain_pending("sess-a");
        assert_eq!(
            drained,
            vec![cand("ipv4_srflx", "203.0.113.9", 6000)],
            "rx 弃后帧必须落 pending 桶且 drain 可取"
        );
    }

    /// ② drain 按会话隔离（C-1 ③ 多路化后的防串扰形态）：两会话各落各桶，drain 只取
    /// 本会话桶——异会话桶不受扰动（结构性隔离：键控后串扰不可达），各自二次 drain
    /// 得空（桶随 drain 收口，陈旧帧不滞留）。
    #[test]
    fn drain_per_session_isolation() {
        let _guard = ROUTE_LOCK.blocking_lock();
        reset_routing();
        // 双腿各弃 rx：两帧均落各自 pending 桶（本用例考 drain 面）
        drop(take_rx("sess-keep"));
        drop(take_rx("sess-other"));

        push_peer_candidates("sess-keep", cands_json(vec![cand("lan", "10.0.0.2", 7000)]))
            .expect("push keep");
        push_peer_candidates(
            "sess-other",
            cands_json(vec![cand("lan", "10.0.0.3", 7001)]),
        )
        .expect("push other");

        let drained_keep = drain_pending("sess-keep");
        assert_eq!(
            drained_keep,
            vec![cand("lan", "10.0.0.2", 7000)],
            "sess-keep 只取本会话候选，绝无异会话帧混入"
        );
        let drained_other = drain_pending("sess-other");
        assert_eq!(
            drained_other,
            vec![cand("lan", "10.0.0.3", 7001)],
            "sess-other 桶不被他腿 drain 扰动（多路隔离）"
        );
        assert!(drain_pending("sess-keep").is_empty(), "drain 后桶净");
        assert!(drain_pending("sess-other").is_empty(), "drain 后桶净");
    }

    /// ③ push 校验（命令壳入参防线）：空 session_id / 非数组 / 条目缺字段 → Err
    /// 且零副作用（不落表不进通道）。
    #[test]
    fn push_rejects_bad_session_or_shape() {
        let _guard = ROUTE_LOCK.blocking_lock();
        reset_routing();

        assert!(
            push_peer_candidates("", cands_json(vec![cand("lan", "10.0.0.1", 1)])).is_err(),
            "空 session_id 必拒"
        );
        assert!(
            push_peer_candidates("sess-x", JsonValue::Array(vec![JsonValue::Null])).is_err(),
            "条目非对象形状必整批拒"
        );
        assert!(
            push_peer_candidates(
                "sess-x",
                serde_json::json!([{"type": "lan", "ip": "10.0.0.1"}])
            )
            .is_err(),
            "缺 port/priority 字段必拒（server kept 原文恒四键）"
        );
        assert!(drain_pending("sess-x").is_empty(), "被拒批零副作用：不落表");
    }

    /// ④ take_rx 换道重接（按会话）：rx 弃后再 take_rx 得同会话新通道，push 直投
    /// 新 rx（决策流在场期间的增量路径）。
    #[test]
    fn take_rx_rearms_fresh_channel() {
        let _guard = ROUTE_LOCK.blocking_lock();
        reset_routing();

        drop(take_rx("sess-b")); // 槽位空 + 旧 tx 死
        let mut rx2 = take_rx("sess-b"); // 换新通道
        push_peer_candidates("sess-b", cands_json(vec![cand("lan", "172.16.0.9", 8000)]))
            .expect("push must route to fresh channel");
        let got = rx2
            .try_recv()
            .expect("frame must arrive on re-armed channel");
        assert_eq!(got.session_id, "sess-b");
        assert_eq!(got.cands, vec![cand("lan", "172.16.0.9", 8000)]);
    }

    // ---------- T3：策略层（C-2/C-3） ----------

    /// ⑤ peers 过滤（C-2 ③）：relay 剔除 / v6 族滤 / allowlist / 不可解析剔条 / 去重。
    #[test]
    fn filter_peers_drops_relay_ipv6_and_noise() {
        let peers = filter_peers(vec![
            cand("lan", "192.168.1.5", 5000),
            cand("ipv4_srflx", "203.0.113.9", 6000),
            cand("relay", "10.0.0.1", 7000), // FR-10.9：relay 一律剔除
            cand("ipv6", "::1", 8000),       // type=ipv6 剔
            cand("lan", "fe80::1", 9000),    // v6 字面同滤（socket 族判据）
            cand("lan", "not-an-ip", 9100),  // 不可解析剔条不拒批
            cand("lan", "192.168.1.5", 5000), // 重复去重
            cand("weird", "10.9.9.9", 9200), // type 闭集外不进 race
        ]);
        assert_eq!(peers.len(), 2, "恰 lan+srflx 各一项存活");
        assert!(peers.contains(&SocketAddr::from(([192, 168, 1, 5], 5000))));
        assert!(peers.contains(&SocketAddr::from(([203, 0, 113, 9], 6000))));
    }

    /// ⑥ candidates 生成（本地项）：无 STUN 时恰 lan 一项，priority=100 钉值，
    /// 端口 = punch socket 实绑端口，IP 可解析。
    #[tokio::test]
    async fn generate_candidates_lan_only_without_stun() {
        let sock = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let port = sock.local_addr().expect("addr").port();
        let cands = generate_candidates(&sock, &[])
            .await
            .expect("local candidates");
        assert_eq!(cands.len(), 1, "无 STUN 时恰 lan 一项");
        assert_eq!(cands[0].kind, "lan");
        assert_eq!(cands[0].priority, 100, "priority 钉值 lan=100（C-2）");
        assert_eq!(cands[0].port, port, "lan 端口 = punch socket 实绑端口");
        assert!(cands[0].ip.parse::<IpAddr>().is_ok(), "lan IP 必可解析");
    }

    /// ⑦ STUN codec（解析面）：合法 XORMAPPED 解出映射地址；事务不匹配/截断/空拒。
    #[test]
    fn stun_parse_roundtrip_and_rejects() {
        let txn = [7u8; 12];
        let resp = stun_success_response(&txn, (Ipv4Addr::new(198, 51, 100, 4), 51000));
        assert_eq!(
            stun_parse_xor_mapped(&resp, &txn),
            Some(SocketAddr::from(([198, 51, 100, 4], 51000))),
            "XOR 解映射必须还原 mock 注入地址"
        );
        assert_eq!(
            stun_parse_xor_mapped(&resp, &[9u8; 12]),
            None,
            "事务 ID 不匹配必须拒（防异事务假样本）"
        );
        assert_eq!(stun_parse_xor_mapped(&resp[..15], &txn), None, "截断拒");
        assert_eq!(stun_parse_xor_mapped(&[], &txn), None, "空报文拒");
    }

    /// ⑧ 三码映射 nat_symmetric_bilateral：双 mock server 反射地址不一致 →
    /// fail fast（race 前），hint 逐字。
    #[tokio::test]
    async fn symmetric_nat_observation_maps_code() {
        let a = spawn_stun_mock((Ipv4Addr::new(203, 0, 113, 7), 40001)).await;
        let b = spawn_stun_mock((Ipv4Addr::new(203, 0, 113, 8), 40002)).await;
        let sock = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let e = generate_candidates(&sock, &[a, b])
            .await
            .expect_err("must flag symmetric");
        assert_eq!(e.code, CODE_NAT_SYMMETRIC_BILATERAL);
        assert_eq!(e.hint, STRICT_HINT);
    }

    /// ⑨ 双 server 反射一致 → 非 symmetric，srflx 项产出（priority=110 钉值，
    /// 地址 = 反射映射原值）。
    #[tokio::test]
    async fn consistent_reflexive_yields_srflx() {
        let mapped = (Ipv4Addr::new(198, 51, 100, 4), 51000u16);
        let a = spawn_stun_mock(mapped).await;
        let b = spawn_stun_mock(mapped).await;
        let sock = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let cands = generate_candidates(&sock, &[a, b])
            .await
            .expect("candidates");
        assert_eq!(cands.len(), 2, "lan + srflx 恰两项");
        assert_eq!(cands[1].kind, "ipv4_srflx");
        assert_eq!(cands[1].priority, 110, "priority 钉值 srflx=110（C-2）");
        assert_eq!(cands[1].ip, "198.51.100.4");
        assert_eq!(cands[1].port, 51000);
    }

    /// ⑩ 三码映射 udp_blocked（首包 send 失败判据）：0.0.0.0:1 目标在 Windows
    /// send_to 恒 WSAEADDRNOTAVAIL（punch.rs 同判例，cfg 限 Windows）。
    #[cfg(windows)]
    #[tokio::test]
    async fn stun_send_failure_maps_udp_blocked() {
        let sock = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let e = generate_candidates(&sock, &["0.0.0.0:1".parse().expect("addr")])
            .await
            .expect_err("send failure must map udp_blocked");
        assert_eq!(e.code, CODE_UDP_BLOCKED);
        assert!(e.detail.contains("stun send"), "detail 载源错");
    }

    /// ⑪ 三码映射 punch_timeout（窗口耗尽判据）：静默对端候选 + 毫秒级短窗注入 →
    /// race 超时归并 punch_timeout；REST 上报恰一次且路径逐字。
    #[tokio::test]
    async fn race_window_exhaustion_maps_punch_timeout() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        // REST 应答器 200 收口：让流程推进过上报进 race
        let (base, log) = crate::testutil::spawn_server(vec![(200, "{}".to_string())]).await;
        // 静默对端：真实绑定 socket 只吞不应（controller.rs 测试判例——排除 Candidates 误触发）
        let silent = std::net::UdpSocket::bind("127.0.0.1:0").expect("silent bind");
        let silent_addr = silent.local_addr().expect("silent addr");
        // rx 路由：持 rx 后 push → 帧缓冲在通道，run_strict 入场 try_recv 并入
        let rx = take_rx("sess-to");
        push_peer_candidates(
            "sess-to",
            cands_json(vec![cand(
                "lan",
                &silent_addr.ip().to_string(),
                silent_addr.port(),
            )]),
        )
        .expect("push must succeed");
        let (ra, _rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        let http = crate::rest::http_client_test();
        let t0 = std::time::Instant::now();
        // dyn TransportConn 非 Unpin——Pin<Box> 化满足 C 界（controller.rs 同判例）；
        // T4 F 借用化：&mut 传入（Err 出口句柄所有权留在测试侧）
        let mut ra = Box::into_pin(ra);
        let e = match run_strict(
            std::net::UdpSocket::bind("0.0.0.0:0").expect("punch bind"),
            &mut ra,
            strict_opts("sess-to", &base),
            rx,
            Duration::from_millis(200), // 窗口毫秒级注入（F13）
            &http,
        )
        .await
        {
            Err(e) => e,
            // QuicConn 无 Debug——match 而非 expect_err
            Ok(_) => panic!("silent peer must end in punch_timeout"),
        };
        assert_eq!(e.code, CODE_PUNCH_TIMEOUT);
        assert!(
            t0.elapsed() < Duration::from_secs(5),
            "短窗注入必须快速收敛，took {:?}",
            t0.elapsed()
        );
        let rec = log.lock().unwrap();
        assert_eq!(rec.len(), 1, "恰一次 candidates REST 上报");
        assert_eq!(
            rec[0].path, "/api/v1/sessions/sess-to/candidates",
            "上报路径 = 契约端点（session_id 入径）"
        );
        assert!(
            rec[0].body.contains("\"lan\""),
            "载荷含本端 lan 项：{}",
            rec[0].body
        );
    }

    /// ⑫ PunchError 映射（Io→punch_timeout，detail 载源错）：候选全部
    /// send 失败（0.0.0.0:1 Windows 判例）→ race 立即 Io 不耗窗。
    #[cfg(windows)]
    #[tokio::test]
    async fn punch_candidates_error_maps_punch_timeout() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (base, _log) = crate::testutil::spawn_server(vec![(200, "{}".to_string())]).await;
        let rx = take_rx("sess-cand");
        push_peer_candidates("sess-cand", cands_json(vec![cand("lan", "0.0.0.0", 1)]))
            .expect("push must succeed");
        let (ra, _rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        let http = crate::rest::http_client_test();
        let t0 = std::time::Instant::now();
        // dyn TransportConn 非 Unpin——Pin<Box> 化满足 C 界（⑪ 同手法，T4 F 借用化同）
        let mut ra = Box::into_pin(ra);
        let e = match run_strict(
            std::net::UdpSocket::bind("0.0.0.0:0").expect("punch bind"),
            &mut ra,
            strict_opts("sess-cand", &base),
            rx,
            Duration::from_secs(3),
            &http,
        )
        .await
        {
            Err(e) => e,
            Ok(_) => panic!("all-dead peers must map to punch_timeout"),
        };
        assert_eq!(e.code, CODE_PUNCH_TIMEOUT);
        assert!(
            e.detail.contains("punch send error"),
            "detail 必须载 PunchError 源错：{}",
            e.detail
        );
        assert!(
            t0.elapsed() < Duration::from_secs(2),
            "Io 立即失败不耗窗，took {:?}",
            t0.elapsed()
        );
    }

    /// ⑬ 幂等键 UUID v4 形态：36 位 4 连字符，version/variant 位按 RFC 4122。
    #[test]
    fn idem_key_is_uuid_v4_shape() {
        let k = idem_key();
        assert_eq!(k.len(), 36);
        assert_eq!(k.matches('-').count(), 4);
        let hex: Vec<char> = k.chars().filter(|c| *c != '-').collect();
        assert_eq!(hex[12], '4', "version nibble = 4");
        assert!(
            matches!(hex[16], '8' | '9' | 'a' | 'b'),
            "variant 10xx，got {}",
            hex[16]
        );
    }

    /// ⑭ strict=false 零副作用短路：Decision::Relay 句柄回交（GC-A——默认路径
    /// 只回交不探测/不上报/不 race），pending 表零扰动。
    #[tokio::test]
    async fn decide_connect_non_strict_returns_relay_handle() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(4096);
        // dyn TransportConn 非 Unpin——双半均 Pin<Box> 化（controller.rs 同判例）
        let ra = Box::into_pin(ra);
        let mut rb = Box::into_pin(rb);
        let rx = take_rx("sess-relay");
        let out = decide_connect(
            false,
            false, // RelayOnly 档 prefer 不消费（C2 表）； Prefer 回退面 = 新增 T4 用例
            ra,
            strict_opts("sess-relay", "http://127.0.0.1:1"),
            rx,
            Duration::from_millis(50),
            &crate::rest::http_client_test(),
        )
        .await
        .expect("non-strict must be Ok(Relay)");
        assert!(matches!(out, Decision::Relay(_, _)), "必须回交 relay 句柄");
        // 句柄回交且连接仍可用：经回交句柄写、对端半读出（duplex 双向通）
        let Decision::Relay(mut handle, reason_slot) = out else {
            unreachable!("asserted above")
        };
        // K3：非严格短路臂零错误结构 → 细分槽恒 None（帧面回落既有变体名）
        assert_eq!(reason_slot, None);
        tokio::io::AsyncWriteExt::write_all(&mut handle, b"ping")
            .await
            .expect("returned relay handle must stay usable");
        let mut buf = [0u8; 4];
        tokio::io::AsyncReadExt::read_exact(&mut rb, &mut buf)
            .await
            .expect("peer half must receive");
        assert_eq!(&buf, b"ping");
        // 零副作用面：pending 表零扰动（rx 随参弃置——非严格会话不消费候选帧，
        // 后续帧经 send-err 兜底回 pending 不丢路由）
        assert!(drain_pending("sess-relay").is_empty());
    }

    /// ⑮ STUN 表解析两形态（终审 Fix 回归）：IP 字面直认 + 域名条目经系统解析器
    /// 取首个 v4（relayoffer AssembleURLs 域名形态——IP 字面 parse 整表静默弃根因）。
    #[tokio::test]
    async fn parse_stun_addrs_resolves_literal_and_hostname() {
        let want = SocketAddr::from(([127, 0, 0, 1], 3478));
        let entries = &["127.0.0.1:3478".to_string(), "localhost:3478".to_string()];
        let addrs = parse_stun_addrs(entries).await;
        assert_eq!(
            addrs,
            vec![want, want],
            "字面与域名两形态都必须解析出 127.0.0.1:3478（localhost 走真系统解析）"
        );
    }

    /// ⑯ C10 公告位·answer 流程（recv_answer → decide_connect_with_sock → run_strict
    /// 同链，壳层零复刻）：应答器在场时 candidates POST 每条目携 probe_port = 统一
    /// 应答器实际口（lan+srflx 全条目同值；口捕获序与 recv_answer 生产同形——bind →
    /// local_addr 读口 → spawn）。
    #[tokio::test]
    async fn candidates_payload_announces_responder_probe_port() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (base, log) = crate::testutil::spawn_server(vec![(200, "{}".to_string())]).await;
        // 应答器实口：port 于 bind 钉死，spawn 前即确定（recv_answer C10 捕获序同形）
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("responder bind");
        let probe_port = sock.local_addr().expect("responder addr").port();
        let mut responder = aerofold_checkup::UnifiedResponder::spawn(
            sock,
            demux_tag("sess-c10-ann"),
            "c10ann".to_string(),
        );
        // 单 STUN mock → lan+srflx 两条目，「全条目同值」断言才有分量
        let stun = spawn_stun_mock((Ipv4Addr::new(203, 0, 113, 21), 41021)).await;
        let mut opts = strict_opts("sess-c10-ann", &base);
        opts.role = Role::Guest; // answer 侧角色（接收端公告面）
        opts.stun_servers = vec![stun.to_string()];
        opts.probe_port = Some(probe_port);
        // 本会话腿空载：上报（步②尾）后于 peers 等待窗超时收场，载荷已落账
        let rx = take_rx("sess-c10-ann");
        let (ra, _rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        // dyn TransportConn 非 Unpin——Pin<Box> 化满足 C 界（⑪ 同手法，T4 F 借用化同）
        let mut ra = Box::into_pin(ra);
        let e = match run_strict(
            std::net::UdpSocket::bind("0.0.0.0:0").expect("punch bind"),
            &mut ra,
            opts,
            rx,
            Duration::from_millis(200),
            &crate::rest::http_client_test(),
        )
        .await
        {
            Err(e) => e,
            // QuicConn 无 Debug——match 而非 expect_err（⑪ 同手法）
            Ok(_) => panic!("empty peers must end in punch_timeout"),
        };
        assert_eq!(e.code, CODE_PUNCH_TIMEOUT);
        let rec = log.lock().unwrap();
        assert_eq!(rec.len(), 1, "恰一次 candidates REST 上报");
        let body: JsonValue = serde_json::from_str(&rec[0].body).expect("payload json");
        let entries = body["candidates"].as_array().expect("candidates array");
        assert_eq!(entries.len(), 2, "lan+srflx 恰两条目");
        for entry in entries {
            assert_eq!(
                entry["probe_port"],
                serde_json::json!(probe_port),
                "每条目 probe_port = 统一应答器实际口（同值）: {entry}"
            );
        }
        responder.shutdown();
    }

    /// ⑰ C10 缺席语义：应答器未运行（probe_port=None，生产 = 绑定/读口失败降级）→
    /// 载荷不带 probe_port 键（C1 契约 0=缺席对齐，现行为零回归）。
    #[tokio::test]
    async fn candidates_payload_omits_probe_port_without_responder() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (base, log) = crate::testutil::spawn_server(vec![(200, "{}".to_string())]).await;
        let mut opts = strict_opts("sess-c10-abs", &base);
        opts.role = Role::Guest;
        opts.probe_port = None;
        let rx = take_rx("sess-c10-abs");
        let (ra, _rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        let mut ra = Box::into_pin(ra);
        let e = match run_strict(
            std::net::UdpSocket::bind("0.0.0.0:0").expect("punch bind"),
            &mut ra,
            opts,
            rx,
            Duration::from_millis(200),
            &crate::rest::http_client_test(),
        )
        .await
        {
            Err(e) => e,
            Ok(_) => panic!("empty peers must end in punch_timeout"),
        };
        assert_eq!(e.code, CODE_PUNCH_TIMEOUT);
        let rec = log.lock().unwrap();
        assert_eq!(rec.len(), 1, "恰一次 candidates REST 上报");
        let body: JsonValue = serde_json::from_str(&rec[0].body).expect("payload json");
        for entry in body["candidates"].as_array().expect("candidates array") {
            assert!(
                entry.get("probe_port").is_none(),
                "无应答器：probe_port 键必须缺席: {entry}"
            );
        }
    }

    // ---------- D-3：对称 NAT 判据收窄（C5，lan-direct 批 T1） ----------

    /// ⑱ port-only 差异继续（D-3 复现/回归钉）：两 mock 反射 IP 同、仅 port 异 →
    /// 不再误报 symmetric NAT，继续产 srflx 且降值 105（C5 载体精确值断言）。
    #[tokio::test]
    async fn port_only_mapping_differs_continues() {
        let a = spawn_stun_mock((Ipv4Addr::new(203, 0, 113, 7), 40001)).await;
        let b = spawn_stun_mock((Ipv4Addr::new(203, 0, 113, 7), 40002)).await;
        let sock = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let cands = generate_candidates(&sock, &[a, b])
            .await
            .expect("port-only 差异不得误报 symmetric NAT");
        assert_eq!(cands.len(), 2, "lan + srflx 恰两项");
        assert_eq!(cands[1].kind, "ipv4_srflx");
        assert_eq!(
            cands[1].priority, PRIORITY_SRFLX_DEGRADED,
            "port-only 差异：srflx 降值精确值 105（C5 载体）"
        );
        assert_eq!(
            cands[1].ip, "203.0.113.7",
            "srflx IP = 反射映射（首样本）原值"
        );
        assert_eq!(
            cands[1].port, 40001,
            "srflx port = 首样本映射原值（现状钉）"
        );
    }

    /// ⑲ D-3 IP 维正例（GC1 回归钉）：两 mock 反射 IP 不同（port 恒同——隔离 IP
    /// 维）→ 仍 fail fast nat_symmetric_bilateral（三码闭集不变）。
    #[tokio::test]
    async fn symmetric_nat_ip_differs_fails() {
        let a = spawn_stun_mock((Ipv4Addr::new(203, 0, 113, 7), 40001)).await;
        let b = spawn_stun_mock((Ipv4Addr::new(203, 0, 113, 8), 40001)).await;
        let sock = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let e = generate_candidates(&sock, &[a, b])
            .await
            .expect_err("IP 维差异必须仍判对称 NAT");
        assert_eq!(e.code, CODE_NAT_SYMMETRIC_BILATERAL);
        assert_eq!(e.hint, STRICT_HINT);
    }

    /// ⑳ D-3 单映射不判据（现状钉）：单 STUN mock → 零 NAT 判定，srflx 满值 110
    /// 产出（判据仅 ≥2 样本起判，窗口耗尽兜底语义零回归）。
    #[tokio::test]
    async fn single_mapping_yields_srflx_full_priority() {
        let mapped = (Ipv4Addr::new(198, 51, 100, 4), 51000u16);
        let a = spawn_stun_mock(mapped).await;
        let sock = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let cands = generate_candidates(&sock, &[a])
            .await
            .expect("单映射不得触发 NAT 判据");
        assert_eq!(cands.len(), 2, "lan + srflx 恰两项");
        assert_eq!(cands[1].kind, "ipv4_srflx");
        assert_eq!(
            cands[1].priority, 110,
            "单映射不降值：srflx 满值（PRIORITY_SRFLX）"
        );
    }

    // ---------- D-2：候选 GET 兜底（C4，lan-direct 批 T2） ----------

    /// ㉑ GET 兜底成功路径（C4 单测具名）：drain+并入后 peers 空 → GET 恰一次，
    /// 回填条目进候选池（race 起跑 = detail 载「punch race」面——无兜底时本场景
    /// 必落等待窗耗尽「drain+wait」口径）。Bearer 复用 rest 鉴权形态（head 断言）。
    #[tokio::test]
    async fn candidates_get_fallback_fills_peers() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        // 静默对端：回填候选指向它 → race 窗耗尽收场（⑪ 判例形态），detail 区分
        // 「已进 race」与「等待窗耗尽」两口径
        let silent = std::net::UdpSocket::bind("127.0.0.1:0").expect("silent bind");
        let silent_addr = silent.local_addr().expect("silent addr");
        // GET 响应 = Q9 形状（candidates.go candidatesResponse 单键 candidates，
        // 条目四键原文——store.go Candidate json 标签镜像）
        let q9 = serde_json::json!({
            "candidates": [
                {
                    "type": "lan",
                    "ip": silent_addr.ip().to_string(),
                    "port": silent_addr.port(),
                    "priority": 100
                }
            ]
        });
        // 响应序 = run_strict HTTP 序：①POST 上报 200 {} → ②GET 兜底 200 Q9
        let (base, log) =
            crate::testutil::spawn_server(vec![(200, "{}".to_string()), (200, q9.to_string())])
                .await;
        let rx = take_rx("sess-get-fb");
        let (ra, _rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        let http = crate::rest::http_client_test();
        let t0 = std::time::Instant::now();
        let mut ra = Box::into_pin(ra);
        let e = match run_strict(
            std::net::UdpSocket::bind("0.0.0.0:0").expect("punch bind"),
            &mut ra,
            strict_opts("sess-get-fb", &base),
            rx,
            Duration::from_millis(200), // 窗口毫秒级注入（F13）
            &http,
        )
        .await
        {
            Err(e) => e,
            // QuicConn 无 Debug——match 而非 expect_err（⑪ 同手法）
            Ok(_) => panic!("silent peer must end in punch_timeout"),
        };
        assert_eq!(e.code, CODE_PUNCH_TIMEOUT);
        assert!(
            e.detail.contains("punch race"),
            "GET 回填必须推进到 race（回填条目已进候选池）: {}",
            e.detail
        );
        assert!(
            !e.detail.contains("drain+wait"),
            "兜底成功不得落等待窗耗尽口径: {}",
            e.detail
        );
        assert!(
            t0.elapsed() < Duration::from_secs(5),
            "短窗注入必须快速收敛，took {:?}",
            t0.elapsed()
        );
        let rec = log.lock().unwrap();
        assert_eq!(rec.len(), 2, "恰 POST 上报 + GET 兜底两请求");
        assert_eq!(
            rec[1].path, "/api/v1/sessions/sess-get-fb/candidates",
            "GET 兜底同端点（session_id 入径）"
        );
        assert!(
            rec[1].head.starts_with("GET"),
            "兜底面 = GET 动词: {}",
            rec[1].head
        );
        assert!(
            rec[1].head.contains("Bearer tok-t3-test"),
            "Bearer 复用 rest 鉴权形态: {}",
            rec[1].head
        );
    }

    /// ㉒ GET 兜底失败路径（GC4 可见性 + 主流程零升级）：GET 500 → 空 Vec、不
    /// panic，等待窗原语义不变（窗耗尽仍报 punch_timeout detail="…drain+wait"），
    /// 兜底单击失败不重试。
    #[tokio::test]
    async fn candidates_get_fallback_failure_keeps_wait_semantics() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (base, log) = crate::testutil::spawn_server(vec![
            (200, "{}".to_string()),
            (
                500,
                r#"{"error":"INTERNAL_ERROR","message":"internal error"}"#.to_string(),
            ),
        ])
        .await;
        let rx = take_rx("sess-get-fail");
        let (ra, _rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        let t0 = std::time::Instant::now();
        let mut ra = Box::into_pin(ra);
        let e = match run_strict(
            std::net::UdpSocket::bind("0.0.0.0:0").expect("punch bind"),
            &mut ra,
            strict_opts("sess-get-fail", &base),
            rx,
            Duration::from_millis(150),
            &crate::rest::http_client_test(),
        )
        .await
        {
            Err(e) => e,
            Ok(_) => panic!("empty peers must end in punch_timeout"),
        };
        assert_eq!(e.code, CODE_PUNCH_TIMEOUT);
        assert!(
            e.detail.contains("drain+wait"),
            "GET 失败不升级连接失败：等待窗耗尽原口径收场: {}",
            e.detail
        );
        assert!(
            t0.elapsed() < Duration::from_secs(5),
            "失败兜底不拖窗，took {:?}",
            t0.elapsed()
        );
        assert_eq!(
            log.lock().unwrap().len(),
            2,
            "POST + GET 恰两请求（兜底单击，失败不重试）"
        );
    }

    /// ㉑b GET 兜底 3s 上界（T2-M4 终审 fix，Ruling-5 账目闭合）：GET 黑洞（accept
    /// 后持流不回——reqwest 停在响应等待，非早断 transport 错）→ 兜底超时臂 = 空 Vec
    /// 机会式语义 → 等待窗耗尽 drain+wait 原口径收场。client 无总超时注入（隔离
    /// http_client_test 的 2s 预算——否则 2s transport 错先触发失败臂，3s 超时臂
    /// 不可达）；旧代码无上界时 run_strict 在 GET 上悬挂 → 外层守卫超时即 RED。
    #[tokio::test]
    async fn candidates_get_fallback_timeout_bounds_hang() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        // 定制应答器：首连（POST 上报）即回 200 {}；次连起读请求后持流不回 = GET 黑洞
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("slow bind");
        let base = format!("http://{}", listener.local_addr().expect("slow addr"));
        tokio::spawn(async move {
            let mut first = true;
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                // 读一拍即弃（不解析——mock 只需吞掉请求防对端发送面阻塞）
                let mut buf = [0u8; 4096];
                let _ = tokio::io::AsyncReadExt::read(&mut stream, &mut buf).await;
                if first {
                    first = false;
                    let _ = stream
                        .write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
                        )
                        .await;
                } else {
                    // GET 臂：持流不回 > 兜底上界（10s 覆盖 3s 臂 + 等待窗全程）
                    tokio::time::sleep(Duration::from_secs(10)).await;
                }
            }
        });
        let rx = take_rx("sess-get-slow");
        let (ra, _rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        let t0 = std::time::Instant::now();
        let mut ra = Box::into_pin(ra);
        // client 无总超时（http_client_test 2s 会先于 3s 臂走 transport 失败臂）；
        // 外层 15s 守卫 = 旧代码 GET 悬挂的 RED 判据
        let http = reqwest::Client::builder()
            .build()
            .expect("bare http client");
        let e = match tokio::time::timeout(
            Duration::from_secs(15),
            run_strict(
                std::net::UdpSocket::bind("0.0.0.0:0").expect("punch bind"),
                &mut ra,
                strict_opts("sess-get-slow", &base),
                rx,
                Duration::from_millis(150),
                &http,
            ),
        )
        .await
        {
            Ok(Err(e)) => e,
            // QuicConn 无 Debug——match 而非 expect_err（⑪ 同手法）
            Ok(Ok(_)) => panic!("silent peer must end in punch_timeout"),
            Err(_) => panic!(
                "GET fallback hang must be bounded (3s cap) — 无上界悬挂即 RED, took {:?}",
                t0.elapsed()
            ),
        };
        assert_eq!(e.code, CODE_PUNCH_TIMEOUT);
        assert!(
            e.detail.contains("drain+wait"),
            "兜底超时不升级连接失败：等待窗耗尽原口径收场: {}",
            e.detail
        );
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "3s 兜底上界 + 短等待窗必须 <10s 收敛, took {:?}",
            t0.elapsed()
        );
    }

    /// ㉓ contains 全值去重并入（D-2 合并口径钉）：全值同条目不重复入池；仅
    /// priority 差异的全值异体照常并入（contains 判 Cand 全值而非 addr 维）。
    #[test]
    fn merge_unique_dedups_full_value() {
        let mut pool = vec![cand("lan", "10.0.0.2", 7000)];
        merge_unique(
            &mut pool,
            vec![
                cand("lan", "10.0.0.2", 7000), // 全值同 → 去重
                cand("lan", "10.0.0.3", 7001), // 异 addr → 并入
                Cand {
                    kind: "lan".to_string(),
                    ip: "10.0.0.2".to_string(),
                    port: 7000,
                    priority: 110, // 仅 priority 异 = 全值异体 → 并入
                    probe_port: None,
                },
            ],
        );
        assert_eq!(pool.len(), 3, "全值同去重 + 异体并入恰三");
        assert_eq!(pool[0], cand("lan", "10.0.0.2", 7000), "首条原样保留");
    }

    /// T2（K2）：portmap 映射候选分型——RFC1918（10/8、172.16/12、192.168/16）→
    /// lan 型；公网/边界外 → ipv4_srflx；priority=120 钉值。
    #[test]
    fn portmap_candidate_rfc1918_classification() {
        let lan = portmap_candidate(SocketAddr::from(([192, 168, 5, 61], 39983)));
        assert_eq!(lan.kind, "lan", "192.168/16 → lan 型");
        assert_eq!(lan.priority, PRIORITY_PORTMAP, "priority=120 钉值");
        assert_eq!(lan.ip, "192.168.5.22");
        assert_eq!(lan.port, 39983);
        assert_eq!(
            portmap_candidate(SocketAddr::from(([203, 0, 113, 9], 39983))).kind,
            "ipv4_srflx",
            "公网映射 IP → srflx 型"
        );
        // RFC1918 三段闭集含边界（172.32/12 边界外 = srflx）
        for ip in [[10u8, 0, 0, 1], [172, 16, 0, 1], [172, 31, 255, 254]] {
            assert_eq!(
                portmap_candidate(SocketAddr::from((ip, 1))).kind,
                "lan",
                "{ip:?} ∈ RFC1918 → lan 型"
            );
        }
        assert_eq!(
            portmap_candidate(SocketAddr::from(([172, 32, 0, 1], 1))).kind,
            "ipv4_srflx",
            "172.32/12 边界外 → srflx 型"
        );
    }

    // ---------- T4 F：机会式回退（C3/GC1 回退闭集，lan-direct 批 T4） ----------

    /// ㉔ Prefer 模式闭集内回退（C3 具名）：race 超时（FPX write 前失败点）→
    /// Ok(Relay) 且句柄可发首字节（裁定 3：闭集内 relay 流零字节消费，回交句柄直接
    /// 作数据面）。
    #[tokio::test]
    async fn prefer_mode_falls_back_to_relay_on_punch_timeout() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        // REST 应答器 200 收口：流程推进过上报进 race（⑪ 判例形态）
        let (base, _log) = crate::testutil::spawn_server(vec![(200, "{}".to_string())]).await;
        // 静默对端：race 窗耗尽判据（真实绑定只吞不应，排除 Candidates 误触发）
        let silent = std::net::UdpSocket::bind("127.0.0.1:0").expect("silent bind");
        let silent_addr = silent.local_addr().expect("silent addr");
        let rx = take_rx("sess-pref-fb");
        push_peer_candidates(
            "sess-pref-fb",
            cands_json(vec![cand(
                "lan",
                &silent_addr.ip().to_string(),
                silent_addr.port(),
            )]),
        )
        .expect("push must succeed");
        let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        let mut rb = Box::into_pin(rb);
        let out = decide_connect(
            true,
            true, // Prefer 档（C2 表：!strict∧prefer 解析产物）
            Box::into_pin(ra),
            strict_opts("sess-pref-fb", &base),
            rx,
            Duration::from_millis(200),
            &crate::rest::http_client_test(),
        )
        .await
        .expect("prefer mode must fall back to relay on race timeout");
        let Decision::Relay(mut handle, reason_slot) = out else {
            // QuicConn 无 Debug——let-else 而非 expect（⑪ 同手法）
            panic!("prefer mode race timeout must yield Decision::Relay");
        };
        // K3：Timeout 出口细分 reason 随 Relay 槽位出壳（zero_observed——宿 role=Host，
        // 无 K4 dial-known 支介入）
        assert_eq!(reason_slot, Some(REASON_ZERO_OBSERVED));
        // 句柄可发首字节：经回交句柄写、对端半读出（duplex 双向通——闭集内回退的
        // 句柄直接作数据面，裁定 3「禁静默 drop」的实证面）
        tokio::io::AsyncWriteExt::write_all(&mut handle, b"0")
            .await
            .expect("fallback relay handle must carry first byte");
        let mut buf = [0u8; 1];
        tokio::io::AsyncReadExt::read_exact(&mut rb, &mut buf)
            .await
            .expect("peer half must receive fallback first byte");
        assert_eq!(buf[0], b'0');
    }

    /// ㉕ Strict 模式同失败点 fail-hard（C3 具名）：同 race 超时 → Err(punch_timeout)
    /// 且 fallback_eligible=true——可回退性在构造处携带、模式分流在出口（裁定 1 语义钉：
    /// 同一错误结构，Strict 档无视标记恒 Err）。
    #[tokio::test]
    async fn strict_mode_still_fails_hard() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (base, _log) = crate::testutil::spawn_server(vec![(200, "{}".to_string())]).await;
        let silent = std::net::UdpSocket::bind("127.0.0.1:0").expect("silent bind");
        let silent_addr = silent.local_addr().expect("silent addr");
        let rx = take_rx("sess-strict-hard");
        push_peer_candidates(
            "sess-strict-hard",
            cands_json(vec![cand(
                "lan",
                &silent_addr.ip().to_string(),
                silent_addr.port(),
            )]),
        )
        .expect("push must succeed");
        let (ra, _rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        let e = match decide_connect(
            true,
            false, // Strict 档（C2 表 prefer 忽略）：三码 Err 不变（FR-8.8 fail-hard）
            Box::into_pin(ra),
            strict_opts("sess-strict-hard", &base),
            rx,
            Duration::from_millis(200),
            &crate::rest::http_client_test(),
        )
        .await
        {
            // QuicConn 无 Debug——match 而非 expect_err（⑪ 同手法）
            Err(e) => e,
            Ok(_) => panic!("strict mode must fail hard on race timeout"),
        };
        assert_eq!(e.code, CODE_PUNCH_TIMEOUT);
        assert!(
            e.fallback_eligible,
            "race 超时是 FPX write 前失败点：可回退语义必须在构造处携带（裁定 1）"
        );
    }

    /// ㉖ FPX 段失败不回退（C3 具名负向）：Prefer 模式 race 赢（1:1 回显应答器）后
    /// FPX write 落死流（对端半先行 drop = BrokenPipe）→ Err 且 fallback_eligible=
    /// false——GC1 闭集外（relay 流已消费 FPX 帧），句柄结构性不可回交（裁定 1）。
    #[tokio::test]
    async fn post_fpx_failure_does_not_fallback() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (base, _log) = crate::testutil::spawn_server(vec![(200, "{}".to_string())]).await;
        // 统一应答器（⑯ 判例形态）：race 探测帧 tag 匹配即 1:1 回显——host 收回显
        // PUNCH 回 ACK、回显 ACK 命中 echo 判据 → 确认收场进 FPX
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("responder bind");
        let addr = sock.local_addr().expect("responder addr");
        let mut opts = strict_opts("sess-post-fpx", &base);
        opts.sid = "postfpx-sid".to_string(); // 应答器 tag 同源（race = demux_tag(opts.sid)）
        let mut responder = aerofold_checkup::UnifiedResponder::spawn(
            sock,
            demux_tag("postfpx-sid"),
            "postfpx".to_string(),
        );
        let rx = take_rx("sess-post-fpx");
        push_peer_candidates(
            "sess-post-fpx",
            cands_json(vec![cand("lan", &addr.ip().to_string(), addr.port())]),
        )
        .expect("push must succeed");
        let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        // 对端半先行弃：race 赢后 FPX write 落死流——FPX 段失败判据（write/read/timeout
        // 任一，plan 取 write 路）
        drop(rb);
        let e = match decide_connect(
            true,
            true, // Prefer 档：闭集外失败必须仍 Err（不回退）
            Box::into_pin(ra),
            opts,
            rx,
            Duration::from_secs(2), // 真 UDP 回环 race 窗（⑯ 判例量级）
            &crate::rest::http_client_test(),
        )
        .await
        {
            Err(e) => e,
            Ok(_) => panic!("FPX-stage failure must not fall back"),
        };
        assert_eq!(e.code, CODE_PUNCH_TIMEOUT);
        assert!(
            !e.fallback_eligible,
            "FPX write 起失败 = 闭集外：不可回退标记必须为 false（裁定 1）: {}",
            e.detail
        );
        assert!(
            e.detail.contains("fpx"),
            "失败点必须落在 FPX 段（write）: {}",
            e.detail
        );
        responder.shutdown();
    }

    /// ㉗ 回退动作零延迟（C3 具名延迟预算/裁定 4）：tokio 虚拟时钟下 Prefer 回退全链
    /// 的虚拟增量 == punch 窗精确值——race 窗是唯一虚拟计时源，失败判定到句柄回交到
    /// 可发首字节零附加计时（无 sleep/无重连）；总增量上界 8s+RTT 由 Ruling-5 入账
    /// 非本测试断言。HTTP 用无 timeout 客户端：reqwest 内建计时器会在暂停时钟下伪触发
    /// （http_client_test 的 2s 超时不可复用——rest 判例与本用例时钟口径不同）。
    #[tokio::test]
    async fn prefer_fallback_overhead_is_instant() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (base, _log) = crate::testutil::spawn_server(vec![(200, "{}".to_string())]).await;
        let silent = std::net::UdpSocket::bind("127.0.0.1:0").expect("silent bind");
        let silent_addr = silent.local_addr().expect("silent addr");
        let rx = take_rx("sess-fb-instant");
        push_peer_candidates(
            "sess-fb-instant",
            cands_json(vec![cand(
                "lan",
                &silent_addr.ip().to_string(),
                silent_addr.port(),
            )]),
        )
        .expect("push must succeed");
        let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        let mut rb = Box::into_pin(rb);
        let http = reqwest::Client::builder()
            .build()
            .expect("no-timeout client");
        const WINDOW: Duration = Duration::from_millis(300);
        tokio::time::pause();
        let v0 = tokio::time::Instant::now();
        let out = decide_connect(
            true,
            true,
            Box::into_pin(ra),
            strict_opts("sess-fb-instant", &base),
            rx,
            WINDOW,
            &http,
        )
        .await
        .expect("prefer must fall back");
        let Decision::Relay(mut handle, reason_slot) = out else {
            panic!("prefer mode race timeout must yield Decision::Relay");
        };
        // K3：宿 role=Host Timeout 出口细分槽 = zero_observed（dial-known 支不介入）
        assert_eq!(reason_slot, Some(REASON_ZERO_OBSERVED));
        // 失败判定已在 run_strict 内发生——回退动作 = 句柄直发首字节，零虚拟耗时
        let t = tokio::time::Instant::now();
        tokio::io::AsyncWriteExt::write_all(&mut handle, b"0")
            .await
            .expect("fallback handle first byte");
        assert_eq!(
            t.elapsed(),
            Duration::ZERO,
            "失败判定到可发首字节：回退动作零虚拟耗时（句柄直接回交，无 sleep/无重连）"
        );
        let mut buf = [0u8; 1];
        tokio::io::AsyncReadExt::read_exact(&mut rb, &mut buf)
            .await
            .expect("peer half must receive");
        assert_eq!(buf[0], b'0');
        // 总虚拟增量 ≤ punch 窗 + 1 tick：candidates POST 走真 I/O 零虚拟计时，race 窗
        // 耗尽是唯一计时点；+1ms = tokio 定时器轮 tick 粒度（deadline 亚毫秒分量上取整，
        // 实证探针：wait 窗单计时器路径同现 301ms/300ms 窗——非引擎附加延迟）。任何真实
        // 回退开销（重试/退避/重连）都 ≥1 个附加计时，上界必破
        assert!(
            v0.elapsed() <= WINDOW + Duration::from_millis(1),
            "全链虚拟增量必须被 punch 窗+1 tick 吸收（回退段零附加计时），got {:?}",
            v0.elapsed()
        );
    }

    /// ㉘ C8 降级叙事帧（裁定 4）：mock bridge 捕获载荷——reason 精确值（变体名级）+
    /// G4 键集闭（恰 type+reason 两键，无 sid/无路径）。
    #[test]
    fn direct_fallback_payload_captured_by_bridge() {
        use crate::bridge::EventBridge; // emit 方法 trait 作用域（仅测试体内）
        struct CaptureBridge(std::sync::Mutex<Vec<(String, JsonValue)>>);
        impl crate::bridge::EventBridge for CaptureBridge {
            fn emit(&self, event: &str, payload: JsonValue) {
                self.0.lock().unwrap().push((event.to_string(), payload));
            }
        }
        let bridge = std::sync::Arc::new(CaptureBridge(std::sync::Mutex::new(Vec::new())));
        // K3：None = 闭集外出口回落既有变体名；Some = 细分值直穿（帧面单源核两形）
        bridge.emit("send-event", direct_fallback_payload(None));
        bridge.emit(
            "send-event",
            direct_fallback_payload(Some(REASON_ZERO_OBSERVED)),
        );
        let got = bridge.0.lock().unwrap();
        assert_eq!(got.len(), 2, "恰两帧（回落形+细分形）");
        assert_eq!(
            got[0].1["reason"], REASON_DIRECT_UNAVAILABLE_RELAY,
            "None 回落 reason 精确值 = 变体名级常量"
        );
        assert_eq!(
            got[1].1["reason"], REASON_ZERO_OBSERVED,
            "Some 细分 reason 精确值直穿（K3 值域）"
        );
        for (i, frame) in got.iter().enumerate() {
            assert_eq!(frame.0, "send-event");
            assert_eq!(frame.1["type"], "direct-fallback");
            assert_eq!(
                frame.1.as_object().expect("payload object").len(),
                2,
                "G4 键集闭（帧{i}）：恰 type+reason 两键（无 sid/无路径）"
            );
        }
    }

    // ---------- T5 B 单向建链（lan-direct 批 T5；C1/GC2 + 裁定 3·5·6） ----------

    use std::pin::Pin;

    use aerofold_transport::TransportConn;
    use aerofold_transport_quic::punch::{encode_packet, PunchPacket};

    /// 单向 mock 对端的 QUIC 收场动作（裁定 3 互镜面）。
    enum MockAction {
        /// 对端为 guest：dial 本端 punch 地址并 open_bi（host serve 臂的互镜）
        Dial(SocketAddr),
        /// 对端为 host：自身 socket 上 accept + accept_bi（guest observed-dial 臂的互镜）
        Serve,
        /// 只做 FPX、建链面不动（Partial 建链失败路径——本端 serve/dial 必超时）
        Idle,
        /// FPX **写先**（host Partial 臂 race 出口即写 FPX 的真实序——K4 dial-known
        /// 读探针的对偶互镜）+ accept（dial-known 成功腿的接受端；轰击时长传零 =
        /// 对本端方向零发送 = 单向丢包仿真，本端 race 必 Timeout）
        ServeDialKnown,
        /// FPX 写先互镜完成后建链面不动（dial-known 全灭档——本端拨号窗必整窗超时）
        IdleDialKnown,
        /// 对端彻底缺席：不写 FPX、弃 relay 半（dial-known 读探针 EOF/缺席出口）
        Absent,
    }

    /// 单向 mock 对端（裁定 6 fixture 口径）：从自身 punch socket 以相反 role 轰击
    /// PUNCH（只发不收、恒不回 ACK——「本端 ACK 不达」的单向形态模拟），轰击时长
    /// 结束后读对端 FPX 帧、回本端帧，再按 action 完成 QUIC 对端动作。返回 mock 源
    /// 地址（= 本端 race 应观察到的唯一合法源；PUNCH 与 QUIC dial 同 socket——
    /// remote ∈ observed 集的断言前提）。
    fn spawn_one_way_mock(
        tag: [u8; 16],
        mock_role: Role,
        target: SocketAddr,
        bombard: Duration,
        mut relay_half: Pin<Box<dyn TransportConn + Send>>,
        action: MockAction,
    ) -> SocketAddr {
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("mock bind");
        let addr = sock.local_addr().expect("mock addr");
        let bomb = sock.try_clone().expect("mock clone");
        bomb.set_nonblocking(true).expect("mock nonblocking");
        let bomb = tokio::net::UdpSocket::from_std(bomb).expect("mock tokio bomb");
        tokio::spawn(async move {
            // ① 单向形态：只发 PUNCH（role 相反）不收不回 ACK
            let frame = encode_packet(&PunchPacket {
                tag,
                role: mock_role,
                nonce: 1,
            });
            let t0 = std::time::Instant::now();
            while t0.elapsed() < bombard {
                let _ = bomb.send_to(&frame, target).await;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            drop(bomb);
            // ② FPX：缺省读对端帧（本端先写序——R3-F1 双端对称）→ 回本端帧；dial-known
            // 两变体写先（host Partial 臂 race 出口即写 FPX 的真实序——读探针对偶互镜，
            // 序推导见 dial_known_after_timeout fn 注）；Absent 全跳（缺席 = 零 FPX 面）
            let mock_id = Identity::generate().expect("mock identity");
            let frame_len = fpx_encode(&[0u8; 32]).len();
            let mut frame = vec![0u8; frame_len];
            let peer_fp = if matches!(action, MockAction::Absent) {
                [0u8; 32]
            } else if matches!(
                action,
                MockAction::ServeDialKnown | MockAction::IdleDialKnown
            ) {
                tokio::io::AsyncWriteExt::write_all(
                    &mut relay_half,
                    &fpx_encode(&mock_id.fingerprint()),
                )
                .await
                .expect("mock fpx write-first");
                tokio::io::AsyncReadExt::read_exact(&mut relay_half, &mut frame)
                    .await
                    .expect("mock fpx read");
                fpx_decode(&frame).expect("mock fpx decode")
            } else {
                tokio::io::AsyncReadExt::read_exact(&mut relay_half, &mut frame)
                    .await
                    .expect("mock fpx read");
                let peer_fp = fpx_decode(&frame).expect("mock fpx decode");
                tokio::io::AsyncWriteExt::write_all(
                    &mut relay_half,
                    &fpx_encode(&mock_id.fingerprint()),
                )
                .await
                .expect("mock fpx write");
                peer_fp
            };
            // ③ QUIC 对端动作（与本端步⑥臂互镜；连接在场保持至测试收尾——QuicConn
            // drop 即断，测试断言前置）
            match action {
                MockAction::Dial(peer_addr) => {
                    let ep = endpoint_from_socket(sock, false, peer_fp, &mock_id)
                        .expect("mock endpoint");
                    let conn = ep
                        .connect(peer_addr, SERVER_NAME)
                        .expect("mock connect call")
                        .await
                        .expect("mock handshake");
                    let _q = accept_or_open(conn, true).await.expect("mock open_bi");
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
                MockAction::ServeDialKnown => {
                    // dial-known 接受端 = Serve 臂同形（无 pin 面——pin 过滤是 run_strict
                    // host 臂语义，mock 为纯对端；guest 拨 known 候选直握手）
                    let ep =
                        endpoint_from_socket(sock, true, peer_fp, &mock_id).expect("mock endpoint");
                    let conn = tokio::time::timeout(Duration::from_secs(5), async {
                        ep.accept()
                            .await
                            .expect("mock incoming")
                            .await
                            .expect("mock handshake")
                    })
                    .await
                    .expect("mock accept guard");
                    let _q = accept_or_open(conn, false).await.expect("mock accept_bi");
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
                MockAction::Serve => {
                    let ep =
                        endpoint_from_socket(sock, true, peer_fp, &mock_id).expect("mock endpoint");
                    let conn = tokio::time::timeout(Duration::from_secs(5), async {
                        ep.accept()
                            .await
                            .expect("mock incoming")
                            .await
                            .expect("mock handshake")
                    })
                    .await
                    .expect("mock accept guard");
                    let _q = accept_or_open(conn, false).await.expect("mock accept_bi");
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
                MockAction::Idle => {
                    // 建链面不动：持有 relay 半防 premature close，连接永不建立
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
                MockAction::IdleDialKnown => {
                    // FPX 互镜已毕（写先）、建链面不动：socket 持活（dial 可达但永不
                    // 应答）→ 本端拨号窗整窗超时
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
                MockAction::Absent => {
                    // 对端缺席：弃 relay 半（本端读探针 EOF/缺席）+ 弃 socket（dial 不可达）
                    drop(relay_half);
                    drop(sock);
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
            }
        });
        addr
    }

    /// 装配单向场景 StrictOpts（sid 与 mock tag 同源——race demux_tag(opts.sid)）。
    fn one_way_opts(session_id: &str, base: &str, sid: &str, role: Role) -> StrictOpts {
        let mut opts = strict_opts(session_id, base);
        opts.sid = sid.to_string();
        opts.role = role;
        opts
    }

    /// T5 具名测试（plan 逐字）one_way_punch_host_serves_observed：host 侧单向形态——
    /// mock 只发 PUNCH（role 相反、跨 ≥2 轮）不回 ACK → race 窗耗尽出 Partial → FPX
    /// （顺序不动，步⑤先于步⑥）→ host serve-without-confirm 等 mock dial-in →
    /// Decision::Direct。
    /// RF1 假直连防呆（裁定 5）：①产物必 Direct（非 Relay）②QUIC remote ∈ observed
    /// 集（本场景 observed 恰 = [mock 源]，remote == mock 源即等价证据）③路径标签
    /// 闭集字面值 = `ipv4_punch`（客户端现无标签调用面——以②为等价证据，闭集值落
    /// 断言注释，禁自造闭集外值）。
    #[tokio::test]
    async fn one_way_punch_host_serves_observed() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (base, _log) = crate::testutil::spawn_server(vec![(200, "{}".to_string())]).await;
        let sid = "t5-host-serve";
        let tag = demux_tag(sid);
        // host punch socket 显式绑定（sock_override 注入——mock 需知其地址轰击/dial）
        let host_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("host punch bind");
        let host_addr = host_sock.local_addr().expect("host addr");
        let opts = one_way_opts("sess-t5-host", &base, sid, Role::Host);
        let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        let mock_addr = spawn_one_way_mock(
            tag,
            Role::Guest, // 与 host 相反（GC2 role 判据）
            host_addr,
            Duration::from_millis(2500), // 轰击 > race 窗 1.5s，必跨 ≥2 轮
            Box::into_pin(rb),
            MockAction::Dial(host_addr),
        );
        // peers 面：race 对 mock 有 PUNCH 可发（mock 只发不收——send 恒成功不触发 Candidates）
        let rx = take_rx("sess-t5-host");
        push_peer_candidates(
            "sess-t5-host",
            cands_json(vec![cand(
                "lan",
                &mock_addr.ip().to_string(),
                mock_addr.port(),
            )]),
        )
        .expect("push must succeed");
        let out = tokio::time::timeout(
            Duration::from_secs(20),
            decide_connect_with_sock(
                true,
                true, // Prefer 档（B 批主场景）
                Box::into_pin(ra),
                opts,
                rx,
                Duration::from_millis(1500), // race 窗毫秒级注入（F13 判例）
                &crate::rest::http_client_test(),
                Some(host_sock),
            ),
        )
        .await
        .expect("host one-way must not hang")
        .expect("one-way host must establish Decision::Direct");
        // RF1 ①：产物必 Direct
        let Decision::Direct(qconn, _info, _) = out else {
            panic!("one-way host must yield Decision::Direct（RF1：非 Relay）");
        };
        // RF1 ②③：QUIC remote ∈ observed 集（observed 恰 = [mock 源]）；路径标签闭集
        // 字面值 `ipv4_punch`（无标签调用面——remote∈observed 为等价证据）
        assert_eq!(
            qconn.connection().remote_address(),
            mock_addr,
            "直连对端 = observed 源（pathType 闭集字面值 ipv4_punch——客户端无标签面，等价证据=remote∈observed）"
        );
    }

    /// T5 具名测试（plan 逐字）one_way_punch_guest_dials_observed：guest 侧单向形态——
    /// Partial → FPX → observed-dial（对观察源主动 QUIC dial）→ Decision::Direct，
    /// 对端地址 ∈ observed 集（RF1 同口径）。
    #[tokio::test]
    async fn one_way_punch_guest_dials_observed() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (base, _log) = crate::testutil::spawn_server(vec![(200, "{}".to_string())]).await;
        let sid = "t5-guest-dial";
        let tag = demux_tag(sid);
        let guest_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("guest punch bind");
        let guest_addr = guest_sock.local_addr().expect("guest addr");
        let opts = one_way_opts("sess-t5-guest", &base, sid, Role::Guest);
        let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        let mock_addr = spawn_one_way_mock(
            tag,
            Role::Host, // 与 guest 相反（GC2 role 判据）
            guest_addr,
            Duration::from_millis(2500),
            Box::into_pin(rb),
            MockAction::Serve, // mock 为 QUIC server——guest dial 的互镜
        );
        let rx = take_rx("sess-t5-guest");
        push_peer_candidates(
            "sess-t5-guest",
            cands_json(vec![cand(
                "lan",
                &mock_addr.ip().to_string(),
                mock_addr.port(),
            )]),
        )
        .expect("push must succeed");
        let out = tokio::time::timeout(
            Duration::from_secs(20),
            decide_connect_with_sock(
                true,
                true,
                Box::into_pin(ra),
                opts,
                rx,
                Duration::from_millis(1500),
                &crate::rest::http_client_test(),
                Some(guest_sock),
            ),
        )
        .await
        .expect("guest one-way must not hang")
        .expect("one-way guest must establish Decision::Direct");
        let Decision::Direct(qconn, _info, _) = out else {
            panic!("one-way guest must yield Decision::Direct（RF1：非 Relay）");
        };
        // RF1 ②③：dial 的对端 ∈ observed 集（observed 恰 = [mock 源]）；闭集字面值
        // `ipv4_punch` 落注释（同 host_serves 口径）
        assert_eq!(
            qconn.connection().remote_address(),
            mock_addr,
            "observed-dial 对端 = 观察源（pathType 闭集字面值 ipv4_punch——等价证据=remote∈observed）"
        );
    }

    /// 终审 NEW-1：guest observed-dial 两源其一黑洞其一正常 → 仍在窗内拿到 Direct
    ///（先成先取）。旧 join_all 全量收束语义下黑洞 dial 悬挂拖住收束 →
    /// HANDSHAKE_WINDOW 耗尽整窗失败（掩蔽先成者）→ RED 实证；select_ok 语义下
    /// 正常源先成即取其余随弃。黑洞 mock = 轰击后 FPX read 永挂（对端半持活不写
    /// ——drop 即 read Err socket 关，黑洞假成「早错」档测试证明力尽失）→ socket
    /// 持活但永不响应 QUIC dial。
    #[tokio::test]
    async fn guest_observed_dial_takes_first_success_among_blackhole() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (base, _log) = crate::testutil::spawn_server(vec![(200, "{}".to_string())]).await;
        let sid = "t5-guest-select";
        let tag = demux_tag(sid);
        let guest_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("guest punch bind");
        let guest_addr = guest_sock.local_addr().expect("guest addr");
        let opts = one_way_opts("sess-t5-select", &base, sid, Role::Guest);
        let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        // 正常源：FPX 互镜 + Serve（guest dial 的互镜，one_way_punch_guest 同款）
        let serve_addr = spawn_one_way_mock(
            tag,
            Role::Host,
            guest_addr,
            Duration::from_millis(2500),
            Box::into_pin(rb),
            MockAction::Serve,
        );
        // 黑洞源：_bh_keep 持活（黑洞 mock 的 FPX read 永挂 → socket 持活不响应 dial）
        let (_bh_keep, bh) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        let blackhole_addr = spawn_one_way_mock(
            tag,
            Role::Host,
            guest_addr,
            Duration::from_millis(2500),
            Box::into_pin(bh),
            MockAction::Idle,
        );
        let rx = take_rx("sess-t5-select");
        push_peer_candidates(
            "sess-t5-select",
            cands_json(vec![
                cand(
                    "lan",
                    &blackhole_addr.ip().to_string(),
                    blackhole_addr.port(),
                ),
                cand("lan", &serve_addr.ip().to_string(), serve_addr.port()),
            ]),
        )
        .expect("push must succeed");
        let t0 = std::time::Instant::now();
        let out = tokio::time::timeout(
            Duration::from_secs(20),
            decide_connect_with_sock(
                true,
                true, // Prefer 档（B 批主场景，与 guest_dials_observed 同款）
                Box::into_pin(ra),
                opts,
                rx,
                Duration::from_millis(1500),
                &crate::rest::http_client_test(),
                Some(guest_sock),
            ),
        )
        .await
        .expect("guest two-source must not hang")
        .expect("observed-dial must take first success (blackhole must not mask)");
        let Decision::Direct(qconn, _info, _) = out else {
            panic!("two-source guest must yield Decision::Direct（RF1：非 Relay）");
        };
        // 直连对端 = 正常源（黑洞源不得掩蔽先成者；remote∈observed 同 RF1 口径）
        assert_eq!(
            qconn.connection().remote_address(),
            serve_addr,
            "observed-dial 先成者 = 正常源，黑洞源不得掩蔽"
        );
        assert!(
            t0.elapsed() < Duration::from_secs(15),
            "先成先取必须窗内快速收敛（非 HANDSHAKE_WINDOW 耗尽档）, took {:?}",
            t0.elapsed()
        );
    }

    /// T5 Partial 建链失败 = GC1 v2 回退闭集第二支（裁定 3）：FPX 完成后 mock 不
    /// dial → host serve HANDSHAKE_WINDOW（5s 既有常量）超时 → Err(punch_timeout)
    /// 且 fallback_eligible=true——标 true 即自动走 T4 既有分流臂（prefer 回退 /
    /// strict 三码，禁重复造回退逻辑；T4 ledger M2 覆盖面：本测试即回退路径的
    /// 自动化执行覆盖，T8 集成背书待落）。detail 前缀 "partial punch link" 钉失败
    /// 点在单向建链段（race/FPX 段失败 detail 均不含此前缀）。
    #[tokio::test]
    async fn partial_link_failure_is_fallback_eligible() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (base, _log) = crate::testutil::spawn_server(vec![(200, "{}".to_string())]).await;
        let sid = "t5-partial-fail";
        let tag = demux_tag(sid);
        let host_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("host punch bind");
        let host_addr = host_sock.local_addr().expect("host addr");
        let opts = one_way_opts("sess-t5-fail", &base, sid, Role::Host);
        let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        let mock_addr = spawn_one_way_mock(
            tag,
            Role::Guest,
            host_addr,
            Duration::from_millis(2500),
            Box::into_pin(rb),
            MockAction::Idle, // FPX 后建链面不动 → serve 窗必超时
        );
        let rx = take_rx("sess-t5-fail");
        push_peer_candidates(
            "sess-t5-fail",
            cands_json(vec![cand(
                "lan",
                &mock_addr.ip().to_string(),
                mock_addr.port(),
            )]),
        )
        .expect("push must succeed");
        let mut ra = Box::into_pin(ra);
        let e = match tokio::time::timeout(
            Duration::from_secs(20),
            run_strict(
                host_sock,
                &mut ra,
                opts,
                rx,
                Duration::from_millis(1500), // race 窗毫秒级注入
                &crate::rest::http_client_test(),
            ),
        )
        .await
        .expect("partial failure must not hang")
        {
            // QuicConn 无 Debug——match 而非 expect_err（⑪ 同手法）
            Err(e) => e,
            Ok(_) => panic!("mock never dials: partial link must fail"),
        };
        assert_eq!(e.code, CODE_PUNCH_TIMEOUT);
        assert!(
            e.fallback_eligible,
            "Partial 建链失败 = GC1 v2 闭集第二支（裁定 3）：标 true 即走 T4 分流"
        );
        assert!(
            e.detail.contains("partial punch link"),
            "失败点必须落在单向建链段: {}",
            e.detail
        );
    }

    // ---------- T3 K3/K4：reason 细分 + dial-known（B+） ----------

    /// K4 具名测试 dial_known_oneway_loss：回环单向丢包仿真（最小 in-module 版——
    /// 对端对 guest 方向零发送 = host→guest 丢包档，guest→对端方向回环实通）下 guest
    /// race 窗耗尽 Timeout（零观测）→ FPX 读探针（对端写先互镜）→ 拨 known 候选成链
    /// → Decision::Direct 且 remote ∈ known 候选。T1 归因拓扑（手机→PC 实通、PC→手机
    /// 死）的 dial-known 对冲腿：对端 Partial 在场（写先 FPX + accept）正是该拓扑 host
    /// 侧形态。对端 mock 不带 pin 面——remote∈known 即等价证据（T5 RF1 同口径）。
    #[tokio::test]
    async fn dial_known_oneway_loss() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (base, _log) = crate::testutil::spawn_server(vec![(200, "{}".to_string())]).await;
        let sid = "t3-dk-oneway";
        let tag = demux_tag(sid);
        let guest_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("guest punch bind");
        let guest_addr = guest_sock.local_addr().expect("guest addr");
        let opts = one_way_opts("sess-t3-dk", &base, sid, Role::Guest);
        let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        // 单向丢包仿真：bombard=0（对 guest 零 PUNCH）+ 写先 FPX + Serve
        let mock_addr = spawn_one_way_mock(
            tag,
            Role::Host,
            guest_addr,
            Duration::ZERO, // 对本端方向零发送（单向丢包档）——本端 race 必 Timeout
            Box::into_pin(rb),
            MockAction::ServeDialKnown,
        );
        let rx = take_rx("sess-t3-dk");
        push_peer_candidates(
            "sess-t3-dk",
            cands_json(vec![cand(
                "lan",
                &mock_addr.ip().to_string(),
                mock_addr.port(),
            )]),
        )
        .expect("push must succeed");
        let out = tokio::time::timeout(
            Duration::from_secs(20),
            decide_connect_with_sock(
                true,
                true, // Prefer 档（K4 主场景）
                Box::into_pin(ra),
                opts,
                rx,
                Duration::from_millis(1500), // race 窗毫秒级注入（T5 判例同款）
                &crate::rest::http_client_test(),
                Some(guest_sock),
            ),
        )
        .await
        .expect("dial-known must not hang")
        .expect("dial-known must establish Decision::Direct");
        let Decision::Direct(qconn, info, _) = out else {
            panic!("dial-known must yield Decision::Direct（RF1：非 Relay）");
        };
        // 成链证据：remote = known 候选（mock 源）+ outcome = confirmed（握手即双向实通）
        assert_eq!(
            qconn.connection().remote_address(),
            mock_addr,
            "dial-known 对端 = known 候选（remote∈known 为等价证据）"
        );
        assert_eq!(info.outcome, "confirmed", "握手完成 = confirmed 观测口径");
    }

    /// K4 具名测试 dial_known_concurrency_cap：拨号池 ≤2 in-flight（==2 证明真并发
    /// 非串行放大）+ 全灭档整池排干 + 先成先取（成功即返、悬挂者随弃不阻塞收束）。
    /// 泛型池注入计数 future（生产面 quinn Connecting 映射 future 同型）。
    #[tokio::test]
    async fn dial_known_concurrency_cap() {
        use std::sync::atomic::AtomicUsize;
        use std::sync::Arc as StdArc;
        // —— 全灭档：6 dial（三组各 2 的上界形）×cap2 = 3 波，max in-flight 恰 2 ——
        let inflight = StdArc::new(AtomicUsize::new(0));
        let max_seen = StdArc::new(AtomicUsize::new(0));
        let dials: Vec<_> = (0..6)
            .map(|_| {
                let (inflight, max_seen) = (inflight.clone(), max_seen.clone());
                async move {
                    let cur = inflight.fetch_add(1, Ordering::SeqCst) + 1;
                    max_seen.fetch_max(cur, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    inflight.fetch_sub(1, Ordering::SeqCst);
                    None::<u8>
                }
            })
            .collect();
        let t0 = std::time::Instant::now();
        let out = dial_first_ok(dials, DIAL_KNOWN_CONCURRENCY, Duration::from_secs(5)).await;
        assert!(out.is_none(), "全灭档必须 None");
        assert_eq!(
            max_seen.load(Ordering::SeqCst),
            DIAL_KNOWN_CONCURRENCY,
            "并发上限恰 2（≤2 契约 + 真并发证——串行实现恒 1 即红）"
        );
        assert!(
            t0.elapsed() >= Duration::from_millis(140),
            "6 dial×cap2 = 3 波×50ms 下界（窗内排干非放大）, took {:?}",
            t0.elapsed()
        );
        // —— 先成先取档：前两 dial 快败让位，第三 dial 成功即返——悬挂者随弃 ——
        let dials: Vec<_> = (0..4)
            .map(|i| async move {
                match i {
                    0 | 1 => {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                        None::<u8>
                    }
                    2 => {
                        tokio::time::sleep(Duration::from_millis(30)).await;
                        Some(7u8)
                    }
                    _ => {
                        // 悬挂档：cap 槽位在 2/3 完成前未及此——若被启动即证 cap 泄漏
                        tokio::time::sleep(Duration::from_secs(30)).await;
                        None
                    }
                }
            })
            .collect();
        let t1 = std::time::Instant::now();
        let out = dial_first_ok(dials, DIAL_KNOWN_CONCURRENCY, Duration::from_secs(5)).await;
        assert_eq!(out, Some(7), "先成先取：成功 dial 即用");
        assert!(
            t1.elapsed() < Duration::from_secs(2),
            "成功后即刻收束（悬挂者随弃不阻塞）, took {:?}",
            t1.elapsed()
        );
    }

    /// K3 具名测试 reason_no_peers：候选/兜底全空（drain 空 + GET 兜底返回空集）→
    /// 等待窗耗尽 → Err 且 reason=no_peers（punch_timeout 码 + fallback_eligible 同口径）。
    #[tokio::test]
    async fn reason_no_peers() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        // GET 兜底返回空集 {}（fetch 解析为空 Vec——drain 空与兜底空双段全过）
        let (base, _log) = crate::testutil::spawn_server(vec![(200, "{}".to_string())]).await;
        let rx = take_rx("sess-t3-np"); // 持 rx（零推送 = 通道存量空）
        let (ra, _rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        let mut ra = Box::into_pin(ra);
        let e = match tokio::time::timeout(
            Duration::from_secs(10),
            run_strict(
                std::net::UdpSocket::bind("0.0.0.0:0").expect("punch bind"),
                &mut ra,
                strict_opts("sess-t3-np", &base),
                rx,
                Duration::from_millis(200), // 等待窗毫秒级注入
                &crate::rest::http_client_test(),
            ),
        )
        .await
        .expect("no_peers must not hang")
        {
            Err(e) => e,
            Ok(_) => panic!("empty peers must end in no_peers"),
        };
        assert_eq!(e.code, CODE_PUNCH_TIMEOUT);
        assert_eq!(
            e.reason,
            Some(REASON_NO_PEERS),
            "候选/兜底全空细分 = no_peers: {}",
            e.detail
        );
        assert!(
            e.fallback_eligible,
            "no_peers = FPX write 前失败点：可回退语义不变（裁定 1）"
        );
    }

    /// K3/K4 具名测试 reason_zero_observed：guest race 窗尽零观测 → dial-known 支失败
    /// → Err 且 reason=zero_observed + **fallback_eligible=true**（K4 契约钉：dial-known
    /// 支禁 err_after_fpx——GC4 回退兜底必须保留）。双相覆盖 K4 两个具名失败出口：
    /// ①对端缺席（不写 FPX 弃半——探针 EOF 档）；②FPX 互镜过但建链缺席（写先互镜 +
    /// socket 持活永不应答——拨号窗整窗超时档）。
    #[tokio::test]
    async fn reason_zero_observed() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        // 常驻应答器（spawn_ok）：双相各自一次 candidates POST——spawn_server 单发槽
        // 位被相① 消耗后相② 报告必失联（实测判例）
        let (base, _log) = crate::testutil::spawn_ok().await;
        // —— 相①：对端缺席（探针 EOF 出口）——
        {
            let sid = "t3-dk-absent";
            let tag = demux_tag(sid);
            let guest_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("guest punch bind");
            let guest_addr = guest_sock.local_addr().expect("guest addr");
            let opts = one_way_opts("sess-t3-dk-absent", &base, sid, Role::Guest);
            let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
            let mock_addr = spawn_one_way_mock(
                tag,
                Role::Host,
                guest_addr,
                Duration::ZERO,
                Box::into_pin(rb),
                MockAction::Absent,
            );
            let rx = take_rx("sess-t3-dk-absent");
            push_peer_candidates(
                "sess-t3-dk-absent",
                cands_json(vec![cand(
                    "lan",
                    &mock_addr.ip().to_string(),
                    mock_addr.port(),
                )]),
            )
            .expect("push must succeed");
            let mut ra = Box::into_pin(ra);
            let e = match tokio::time::timeout(
                Duration::from_secs(20),
                run_strict(
                    guest_sock,
                    &mut ra,
                    opts,
                    rx,
                    Duration::from_millis(1500), // race 窗注入 → 必 Timeout（零观测）
                    &crate::rest::http_client_test(),
                ),
            )
            .await
            .expect("dial-known absence must not hang")
            {
                Err(e) => e,
                Ok(_) => panic!("absent peer must not establish dial-known"),
            };
            assert_eq!(e.code, CODE_PUNCH_TIMEOUT);
            assert_eq!(
                e.reason,
                Some(REASON_ZERO_OBSERVED),
                "dial-known 支根因 = 零观测窗尽（K3 值域——非 partial）: {}",
                e.detail
            );
            assert!(
                e.fallback_eligible,
                "K4 契约钉：dial-known 支失败出口禁 err_after_fpx——fallback_eligible=true 才有 GC4 兜底"
            );
            assert!(
                e.detail.contains("dial-known"),
                "失败点必须落在 dial-known 支: {}",
                e.detail
            );
        }
        // —— 相②：FPX 互镜过、建链缺席（拨号窗整窗超时出口，HANDSHAKE_WINDOW 实值）——
        {
            let sid = "t3-dk-idle";
            let tag = demux_tag(sid);
            let guest_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("guest punch bind");
            let guest_addr = guest_sock.local_addr().expect("guest addr");
            let opts = one_way_opts("sess-t3-dk-idle", &base, sid, Role::Guest);
            let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
            let mock_addr = spawn_one_way_mock(
                tag,
                Role::Host,
                guest_addr,
                Duration::ZERO,
                Box::into_pin(rb),
                MockAction::IdleDialKnown,
            );
            let rx = take_rx("sess-t3-dk-idle");
            push_peer_candidates(
                "sess-t3-dk-idle",
                cands_json(vec![cand(
                    "lan",
                    &mock_addr.ip().to_string(),
                    mock_addr.port(),
                )]),
            )
            .expect("push must succeed");
            let mut ra = Box::into_pin(ra);
            let e = match tokio::time::timeout(
                Duration::from_secs(20),
                run_strict(
                    guest_sock,
                    &mut ra,
                    opts,
                    rx,
                    Duration::from_millis(1500),
                    &crate::rest::http_client_test(),
                ),
            )
            .await
            .expect("dial-known idle must not hang")
            {
                Err(e) => e,
                Ok(_) => panic!("idle peer must not establish dial-known"),
            };
            assert_eq!(e.code, CODE_PUNCH_TIMEOUT);
            assert_eq!(
                e.reason,
                Some(REASON_ZERO_OBSERVED),
                "拨号窗尽档细分同 = zero_observed: {}",
                e.detail
            );
            assert!(e.fallback_eligible, "拨号窗尽档可回退语义同钉（K4）");
        }
    }

    /// K3 具名测试 reason_partial_dial_failed：Partial 观测到（对端轰击跨 ≥2 轮）但
    /// observed-dial 失败（对端 Idle 永不应答）→ Err 且 reason=partial_dial_failed
    ///（K3 定义：Partial 观测到但 dial/handshake 败）+ fallback_eligible=true 不变。
    #[tokio::test]
    async fn reason_partial_dial_failed() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (base, _log) = crate::testutil::spawn_server(vec![(200, "{}".to_string())]).await;
        let sid = "t3-partial-reason";
        let tag = demux_tag(sid);
        let guest_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("guest punch bind");
        let guest_addr = guest_sock.local_addr().expect("guest addr");
        let opts = one_way_opts("sess-t3-partial", &base, sid, Role::Guest);
        let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        // 轰击 > race 窗（guest 得 Partial 观察源）+ FPX 互镜后 Idle（dial 永不应答）
        let mock_addr = spawn_one_way_mock(
            tag,
            Role::Host,
            guest_addr,
            Duration::from_millis(2500),
            Box::into_pin(rb),
            MockAction::Idle,
        );
        let rx = take_rx("sess-t3-partial");
        push_peer_candidates(
            "sess-t3-partial",
            cands_json(vec![cand(
                "lan",
                &mock_addr.ip().to_string(),
                mock_addr.port(),
            )]),
        )
        .expect("push must succeed");
        let mut ra = Box::into_pin(ra);
        let e = match tokio::time::timeout(
            Duration::from_secs(20),
            run_strict(
                guest_sock,
                &mut ra,
                opts,
                rx,
                Duration::from_millis(1500),
                &crate::rest::http_client_test(),
            ),
        )
        .await
        .expect("partial dial failure must not hang")
        {
            Err(e) => e,
            Ok(_) => panic!("idle peer must not establish observed-dial"),
        };
        assert_eq!(e.code, CODE_PUNCH_TIMEOUT);
        assert_eq!(
            e.reason,
            Some(REASON_PARTIAL_DIAL_FAILED),
            "Partial 观测到但 dial 败细分 = partial_dial_failed: {}",
            e.detail
        );
        assert!(
            e.fallback_eligible,
            "Partial 建链失败 = GC1 v2 第二支：可回退语义不变（裁定 3）"
        );
        assert!(
            e.detail.contains("partial punch link"),
            "失败点必须落在单向建链段: {}",
            e.detail
        );
    }

    /// F1 回归判据（Ruling-7）：prefer 互阻拓扑——guest 探针吞掉对端回退后先写的
    /// 数据流前缀（39B 非 FPX 帧）→ not-fpx 出口回退 → Decision::RelayReplay 载体
    /// **字节级等式**：回放连接 read_to_end 全量 == 探针前缀 + 对端续写尾（先吐前缀
    /// 再透传）——即 host 先写的帧从第 0 字节完整可解（run_recv read_frame 5B 头
    /// 不缺位，帧失步回归被 PrefixedConn 回放消除）。
    #[tokio::test]
    async fn probe_replay_prefix_byte_equality() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (base, _log) = crate::testutil::spawn_ok().await;
        let sid = "t3f1-replay";
        let guest_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("guest punch bind");
        let opts = one_way_opts("sess-t3f1", &base, sid, Role::Guest);
        let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        // 静默候选（真实绑定只吞不应 → race Timeout 非 Io——guest 进 dial-known 探针）
        let silent = std::net::UdpSocket::bind("127.0.0.1:0").expect("silent bind");
        let silent_addr = silent.local_addr().expect("silent addr");
        let rx = take_rx("sess-t3f1");
        push_peer_candidates(
            "sess-t3f1",
            cands_json(vec![cand(
                "lan",
                &silent_addr.ip().to_string(),
                silent_addr.port(),
            )]),
        )
        .expect("push must succeed");
        // 对端回退面脚本：t0 写 39B 非 FPX 帧形前缀（帧头 [len:u32 BE][type:u8]——
        // run_recv read_frame 解析形，探针必 not-fpx）→ 800ms 后续写尾帧 → 2.5s 后
        // 弃半（EOF 收束 read_to_end）
        let prefix: Vec<u8> = {
            let mut p = vec![0u8; 39];
            p[0..5].copy_from_slice(&[0x00, 0x00, 0x00, 0x27, 0x01]); // len=39 + 帧型字节（非 FPX 魔数）
            p
        };
        let tail: Vec<u8> = b"peer-fallback-data-frames-after-guest-probe-misfire".to_vec();
        // 双克隆断后：spawn 闭包持写面副本，主断言面持原件（等式基准不受 move 影响）
        let mut rb = Box::into_pin(rb);
        let (spawn_prefix, spawn_tail) = (prefix.clone(), tail.clone());
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            rb.as_mut()
                .write_all(&spawn_prefix)
                .await
                .expect("peer prefix write");
            tokio::time::sleep(Duration::from_millis(800)).await;
            rb.as_mut()
                .write_all(&spawn_tail)
                .await
                .expect("peer tail write");
            tokio::time::sleep(Duration::from_millis(2500)).await;
        });
        let out = tokio::time::timeout(
            Duration::from_secs(15),
            decide_connect_with_sock(
                true,
                true, // Prefer 档——F1 回退主场景
                Box::into_pin(ra),
                opts,
                rx,
                Duration::from_millis(400), // race 窗毫秒级注入 → 必 Timeout（零观测）
                &crate::rest::http_client_test(),
                Some(guest_sock),
            ),
        )
        .await
        .expect("replay fallback must not hang")
        .expect("prefer fallback with replay must be Ok");
        // 回退载体必为 RelayReplay（探针消费非零）且细分 reason 同步携带
        let Decision::RelayReplay(conn, reason_slot) = out else {
            panic!("probe-consumed fallback must yield Decision::RelayReplay（F1 载体）");
        };
        assert_eq!(
            reason_slot,
            Some(REASON_ZERO_OBSERVED),
            "探针 not-fpx 出口细分 = zero_observed（K4 支语义）"
        );
        // 字节级等式断言（F1 判据本形）：回放连接全流 == 探针前缀 + 对端续写尾
        let mut got = Vec::new();
        let mut conn = conn;
        tokio::io::AsyncReadExt::read_to_end(&mut conn, &mut got)
            .await
            .expect("replay conn read_to_end");
        let mut want = prefix.clone();
        want.extend_from_slice(&tail);
        assert_eq!(
            got, want,
            "PrefixedConn 回放全流逐字节等式（先吐前缀再透传）"
        );
        // 帧同步断言：首 5B = 对端先写帧头原样（run_recv read_frame 第 0 字节起可解）
        assert_eq!(
            &got[..5],
            &prefix[..5],
            "回放流首帧头逐字节复原（帧失步消除）"
        );
    }

    /// N1 回归（Ruling-8）：probe-success 幽灵回放反语义锁——FPX 互镜成功（IdleDialKnown
    /// 写先互镜）+ 拨号全灭出口经 `decide_connect_with_sock(prefer=true)` 产物必为**裸
    /// `Decision::Relay`（replay 空）非 RelayReplay**：互镜完成的 39B 已入账控制面流量
    /// 禁回放（幽灵回放会使 run_recv 首读 [FPX][HELLO] → AFFP1 头 len≈1.09GB →
    /// FrameTooLarge）。与 `probe_replay_prefix_byte_equality`（not-fpx 出口必须回放）
    /// 构成对偶双测——两个分支各有牙。
    #[tokio::test]
    async fn probe_success_fpx_no_ghost_replay() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (base, _log) = crate::testutil::spawn_ok().await;
        let sid = "t3n1-noreplay";
        let tag = demux_tag(sid);
        let guest_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("guest punch bind");
        let guest_addr = guest_sock.local_addr().expect("guest addr");
        let opts = one_way_opts("sess-t3n1", &base, sid, Role::Guest);
        let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        // IdleDialKnown：FPX 写先互镜成功 + socket 持活永不应答（拨号窗整窗超时出口）
        let mock_addr = spawn_one_way_mock(
            tag,
            Role::Host,
            guest_addr,
            Duration::ZERO,
            Box::into_pin(rb),
            MockAction::IdleDialKnown,
        );
        let rx = take_rx("sess-t3n1");
        push_peer_candidates(
            "sess-t3n1",
            cands_json(vec![cand(
                "lan",
                &mock_addr.ip().to_string(),
                mock_addr.port(),
            )]),
        )
        .expect("push must succeed");
        let out = tokio::time::timeout(
            Duration::from_secs(20),
            decide_connect_with_sock(
                true,
                true, // Prefer 档——N1 出口在回退分流面
                Box::into_pin(ra),
                opts,
                rx,
                Duration::from_millis(1500), // race 窗注入 → 必 Timeout（零观测）
                &crate::rest::http_client_test(),
                Some(guest_sock),
            ),
        )
        .await
        .expect("probe-success fallback must not hang")
        .expect("prefer fallback must be Ok");
        // N1 断言本形：裸 Relay（replay 空）+ zero_observed 细分——模式结构性排除
        // RelayReplay（幽灵回放回归即在此 panic）
        let Decision::Relay(_handle, reason_slot) = out else {
            panic!("probe-success fallback must be bare Decision::Relay（幽灵回放回归）");
        };
        assert_eq!(
            reason_slot,
            Some(REASON_ZERO_OBSERVED),
            "拨号全灭出口细分语义不变（K4 支 zero_observed）"
        );
    }

    /// T7 具名测试（plan 逐字）accept_rejects_non_observed_source（裁定 4；测试面落
    /// aerofold-core 侧并注明——accept 过滤实施于本模块 host serve 臂，-p
    /// aerofold-transport-quic 不覆盖此层）：非观察源 rogue 经 fp 转发完成 pin 握手、
    /// 先于观察源 dial-in host → host 必拒（drop 后窗内继续 accept）——最终 Direct
    /// 产物 remote = observed 源（mock）而非 rogue 地址（裁定 4「不进 Direct 产物」
    /// 断言）；正向半边 = 观察源连接最终进 Direct（同断言面，T5 host_serves 的过滤
    /// 面变体）。构造序（实证探针校准）：mock 轰击窗缩至 800ms（跨 2 轮仍满足 GC2
    /// 稳定判据，且在 host QUIC endpoint 拉起前收束——探针实证轰击窗内 dial-in 的
    /// 握手不可收敛）；rogue→mock oneshot 门保证 rogue 先握手、mock 后 dial；
    /// rogue 报告（握手/丢弃两 flag）经 oneshot 回主断言（GC5 防假绿：mock 单独
    /// 走通正向腿不构成通过）。TDD 红实证：无过滤时 rogue 先到先收 →
    /// Direct(remote == rogue_addr) ≠ mock_addr 即红。
    #[tokio::test]
    async fn accept_rejects_non_observed_source() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (base, _log) = crate::testutil::spawn_server(vec![(200, "{}".to_string())]).await;
        let sid = "t7-accept-filter";
        let tag = demux_tag(sid);
        let host_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("host punch bind");
        let host_addr = host_sock.local_addr().expect("host addr");
        let opts = one_way_opts("sess-t7-filter", &base, sid, Role::Host);
        let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        // host_fp 转发道：mock FPX 读得 host 指纹 → 转交 rogue（rogue 无 relay 面，
        // 唯此途得知 pin 值——非观察源完成 pin 握手的构造关键）
        let (fp_tx, fp_rx) = tokio::sync::oneshot::channel::<[u8; 32]>();
        // rogue → mock 放行门：rogue 握手+丢弃检查毕才放 mock dial（到达序=rogue
        // 先进 host accept 面——过滤循环「拒异源、收观察源」两半由此都被执行）
        let (rogue_gate_tx, rogue_gate_rx) = tokio::sync::oneshot::channel::<()>();
        // rogue → 主断言面报告：handshake_done（rogue 完成过与 host 的 pin 握手）+
        // dropped（host 在 2s 界内丢弃该连接——quinn implicit_close 语义，GC6 实读
        // ConnectionRef::drop → implicit_close）
        struct RogueReport {
            handshake_done: bool,
            dropped: bool,
        }
        let (report_tx, report_rx) = tokio::sync::oneshot::channel::<RogueReport>();
        // rogue socket 先绑：地址即「非观察源」样本（与 mock 异址——测试自洽断言）
        let rogue_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("rogue bind");
        let rogue_addr = rogue_sock.local_addr().expect("rogue addr");
        // 观察源 mock：单向轰击 800ms → FPX（转发 host_fp 给 rogue）→ 等 rogue 门
        // → dial host（正向腿）。800ms 收束于 host QUIC endpoint 拉起（~1.5s race
        // 窗尽+FPX）之前，且轮 1（~700ms 起）仍有帧到达——GC2 三重校验全过。
        let mock_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("mock bind");
        let mock_addr = mock_sock.local_addr().expect("mock addr");
        let mut relay_half = Box::into_pin(rb);
        tokio::spawn(async move {
            let bomb = mock_sock.try_clone().expect("mock clone");
            bomb.set_nonblocking(true).expect("mock nonblocking");
            let bomb = tokio::net::UdpSocket::from_std(bomb).expect("mock tokio bomb");
            let frame = encode_packet(&PunchPacket {
                tag,
                role: Role::Guest,
                nonce: 1,
            });
            let t0 = std::time::Instant::now();
            while t0.elapsed() < Duration::from_millis(800) {
                let _ = bomb.send_to(&frame, host_addr).await;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            drop(bomb);
            // FPX：读 host 帧（本端先写序——R3-F1）→ 转发 host_fp 给 rogue → 回 mock 帧
            let frame_len = fpx_encode(&[0u8; 32]).len();
            let mut frame = vec![0u8; frame_len];
            tokio::io::AsyncReadExt::read_exact(&mut relay_half, &mut frame)
                .await
                .expect("mock fpx read");
            let peer_fp = fpx_decode(&frame).expect("mock fpx decode");
            let _ = fp_tx.send(peer_fp);
            let mock_id = Identity::generate().expect("mock identity");
            tokio::io::AsyncWriteExt::write_all(
                &mut relay_half,
                &fpx_encode(&mock_id.fingerprint()),
            )
            .await
            .expect("mock fpx write");
            rogue_gate_rx.await.expect("rogue gate must open");
            let ep = endpoint_from_socket(mock_sock, false, peer_fp, &mock_id).expect("mock ep");
            let conn = tokio::time::timeout(Duration::from_secs(5), async {
                ep.connect(host_addr, SERVER_NAME)
                    .expect("mock connect call")
                    .await
                    .expect("mock handshake")
            })
            .await
            .expect("mock dial guard");
            let _q = accept_or_open(conn, true).await.expect("mock open_bi");
            // 连接在场保持至测试收尾（QuicConn drop 即断，主断言前置）
            tokio::time::sleep(Duration::from_secs(30)).await;
        });
        // rogue（非观察源）：等 host_fp → pin=host_fp 完成握手 dial-in（RED 面无
        // 过滤：host 误收 → open_bi 成功、连接存活 → dropped=false 报告+remote 断言
        // 双红；GREEN 面：host 先 drop → close_reason 收敛 → dropped=true）
        tokio::spawn(async move {
            let host_fp = fp_rx.await.expect("rogue must receive host fp");
            let rogue_id = Identity::generate().expect("rogue identity");
            let ep = endpoint_from_socket(rogue_sock, false, host_fp, &rogue_id).expect("rogue ep");
            let mut report = RogueReport {
                handshake_done: false,
                dropped: false,
            };
            let connecting = ep
                .connect(host_addr, SERVER_NAME)
                .expect("rogue connect call");
            // single_match 惯用形（clippy 机械改写，语义冻结）：握手失败/超时落
            // if-let 外 = 报告 handshake_done=false 兜假绿，原 catch-all 臂等价
            if let Ok(Ok(conn)) = tokio::time::timeout(Duration::from_secs(3), connecting).await {
                report.handshake_done = true;
                // host 必拒：drop（句柄归零 → quinn implicit_close）→
                // close_reason 收敛（2s 界；host 误收异源则连接存活 → 红）
                for _ in 0..40 {
                    if conn.close_reason().is_some() {
                        report.dropped = true;
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
            // 报告先行（主断言面消费）、放行门后至（mock 随后 dial 补正向腿）——
            // 顺序不可换：GREEN 面主断言要的证据已齐，mock 只负责 Direct 产物
            let _ = report_tx.send(report);
            let _ = rogue_gate_tx.send(());
        });
        let rx = take_rx("sess-t7-filter");
        push_peer_candidates(
            "sess-t7-filter",
            cands_json(vec![cand(
                "lan",
                &mock_addr.ip().to_string(),
                mock_addr.port(),
            )]),
        )
        .expect("push must succeed");
        let out = tokio::time::timeout(
            Duration::from_secs(20),
            decide_connect_with_sock(
                true,
                true, // Prefer 档（B 批主场景，T5 判例同形）
                Box::into_pin(ra),
                opts,
                rx,
                Duration::from_millis(1500), // race 窗毫秒级注入（F13 判例）
                &crate::rest::http_client_test(),
                Some(host_sock),
            ),
        )
        .await
        .expect("filter test must not hang")
        .expect("observed source must establish Decision::Direct despite rogue dial-in");
        // GC5 防假绿：rogue 报告两 flag 必须双真——假绿形态=rogue 静默死亡、mock
        // 单独走通正向腿（host accept 面从未被异源叩过，过滤逻辑零命中）
        let report = report_rx
            .await
            .expect("rogue report must arrive (task alive)");
        assert!(
            report.handshake_done,
            "rogue 必须完成过与 host 的 pin 握手（否则异源叩门未发生，过滤零命中=假绿）"
        );
        assert!(
            report.dropped,
            "非观察源连接必须被 host 丢弃（close_reason 收敛——误收即红）"
        );
        assert_ne!(
            rogue_addr, mock_addr,
            "测试自洽：rogue 与 mock 必须异址（同址则本测试无判别力）"
        );
        // 裁定 4 断言面：非观察源不进 Direct 产物——remote 必为 observed 源
        let Decision::Direct(qconn, _info, _) = out else {
            panic!("observed source must yield Decision::Direct（rogue 被拒后正向腿成立）");
        };
        assert_eq!(
            qconn.connection().remote_address(),
            mock_addr,
            "Direct 产物 remote = observed 源；rogue（非观察源）必须被拒于 accept 面"
        );
    }

    // ---------- T1 观测面（lan-path-observability 批 T1；K1/K3/K6） ----------

    use aerofold_transport_quic::punch::{decode, encode_ack as encode_punch_ack, PunchAck, Wire};
    use aerofold_transport_quic::testutil::prebound_punch_pair;

    /// 单向轰击件（spawn_one_way_mock ①步拆出）：只发 PUNCH（role 与 host 相反）
    /// 不收不回 ACK——「本端 ACK 不达」的单向形态（race 得 Partial 的前提）。
    fn spawn_bombard(sock: std::net::UdpSocket, tag: [u8; 16], target: SocketAddr, dur: Duration) {
        let bomb = sock.try_clone().expect("bomb clone");
        bomb.set_nonblocking(true).expect("bomb nonblocking");
        let bomb = tokio::net::UdpSocket::from_std(bomb).expect("bomb tokio");
        tokio::spawn(async move {
            let frame = encode_packet(&PunchPacket {
                tag,
                role: Role::Guest,
                nonce: 1,
            });
            let t0 = std::time::Instant::now();
            while t0.elapsed() < dur {
                let _ = bomb.send_to(&frame, target).await;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
    }

    /// K1 具名测试：回环直连成功（prebound 双腿 + mock ACK 回显 → Confirmed → FPX 互镜
    /// → QUIC 确立）→ Decision::Direct 双参产物携带 DirectInfo——outcome=="confirmed"，
    /// punch_ms/fpx_ms 两值在场且不越各自窗上界（race 窗 2s 注入 / FPX 回环毫秒级）。
    #[tokio::test]
    async fn direct_info_metrics_populated() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        let (base, _log) = crate::testutil::spawn_server(vec![(200, "{}".to_string())]).await;
        let sid = "t1-direct-info";
        let tag = demux_tag(sid);
        let (host_sock, peer_sock) = prebound_punch_pair();
        let host_addr = host_sock.local_addr().expect("host addr");
        let peer_addr = peer_sock.local_addr().expect("peer addr");
        let opts = one_way_opts("sess-t1-info", &base, sid, Role::Host);
        let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        // mock 对端（confirmed_host_rejects 判例同构瘦身——无 rogue）：PUNCH → ACK 回显
        //（echo = host nonce → host race 双向确认）→ FPX 互镜 → QUIC client dial host
        tokio::spawn(async move {
            let echo = tokio::net::UdpSocket::from_std(peer_sock.try_clone().expect("echo clone"))
                .expect("echo tokio");
            let mut buf = [0u8; 64];
            let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
            loop {
                let (n, src) = tokio::time::timeout_at(deadline, echo.recv_from(&mut buf))
                    .await
                    .expect("peer echo guard")
                    .expect("peer recv");
                if let Ok(Wire::Packet(p)) = decode(&buf[..n]) {
                    if p.tag == tag {
                        let ack = encode_punch_ack(&PunchAck {
                            tag,
                            role: Role::Guest,
                            nonce: 1,
                            echo: p.nonce,
                        });
                        let _ = echo.send_to(&ack, src).await;
                        break;
                    }
                }
            }
            let mut relay_half = Box::into_pin(rb);
            let frame_len = fpx_encode(&[0u8; 32]).len();
            let mut frame = vec![0u8; frame_len];
            tokio::io::AsyncReadExt::read_exact(&mut relay_half, &mut frame)
                .await
                .expect("peer fpx read");
            let host_fp = fpx_decode(&frame).expect("peer fpx decode");
            let peer_id = Identity::generate().expect("peer identity");
            tokio::io::AsyncWriteExt::write_all(
                &mut relay_half,
                &fpx_encode(&peer_id.fingerprint()),
            )
            .await
            .expect("peer fpx write");
            let ep = endpoint_from_socket(peer_sock, false, host_fp, &peer_id).expect("peer ep");
            let conn = ep
                .connect(host_addr, SERVER_NAME)
                .expect("peer connect call")
                .await
                .expect("peer handshake");
            let _q = accept_or_open(conn, true).await.expect("peer open_bi");
            // 连接在场保持至 host 收束（QuicConn drop 即断；5s = 窗 + FPX + 握手余量）
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
        let rx = take_rx("sess-t1-info");
        push_peer_candidates(
            "sess-t1-info",
            cands_json(vec![cand(
                "lan",
                &peer_addr.ip().to_string(),
                peer_addr.port(),
            )]),
        )
        .expect("push must succeed");
        let out = tokio::time::timeout(
            Duration::from_secs(20),
            decide_connect_with_sock(
                true,
                true,
                Box::into_pin(ra),
                opts,
                rx,
                Duration::from_millis(2000),
                &crate::rest::http_client_test(),
                Some(host_sock),
            ),
        )
        .await
        .expect("loopback must not hang")
        .expect("loopback must establish Decision::Direct");
        let Decision::Direct(_qconn, info, _) = out else {
            panic!("loopback confirmed must yield Decision::Direct(qconn, DirectInfo)");
        };
        assert_eq!(info.outcome, "confirmed", "回环双向确认 → confirmed");
        // u64 无负值域：≥0 恒真，「在场」判据落为不越各自窗上界（race 窗 2s 注入）
        assert!(
            info.punch_ms <= 2000,
            "punch_ms 在场且不越 race 窗上界: {}",
            info.punch_ms
        );
        assert!(
            info.fpx_ms <= 2000,
            "fpx_ms 在场且不越回环实测余量: {}",
            info.fpx_ms
        );
    }

    /// K3 具名测试：bump 收口参数化（生产传全局 / 测试注入局部——并行防互踩）——
    /// 2 次 punch_timeout 构造 + 1 次 udp_blocked 构造 → 局部计数恰 2（udp_blocked
    /// 不入表）；全局冒烟 = 构造一次后读数 ≥ 前值+1（并行面宽容：他人 bump 只增不减）。
    #[test]
    fn punch_timeout_counter_bumps_on_err() {
        let local = AtomicU64::new(0);
        bump_if_punch_timeout(&local, CODE_PUNCH_TIMEOUT);
        bump_if_punch_timeout(&local, CODE_PUNCH_TIMEOUT);
        bump_if_punch_timeout(&local, CODE_UDP_BLOCKED);
        assert_eq!(
            local.load(Ordering::Relaxed),
            2,
            "udp_blocked 不计数：局部计数恰 2"
        );
        let before = punch_timeout_count();
        let _ = err(CODE_PUNCH_TIMEOUT, "counter smoke");
        // 宽容断言防并行干扰（>before 等价 ≥前值+1——本构造恰 +1，他人 bump 只增不减）
        assert!(
            punch_timeout_count() > before,
            "构造一次后全局读数必严格大于前值（GC4：进程内累计）"
        );
    }

    /// K6 具名测试（KI-073）：双 observed 源均 pin 握手失败（客户端 decoy pin 拒服务端
    /// 证书——服务端不做 mTLS，conn.rs handshake_rejects_wrong_fp 判例机制）→ host
    /// serve 循环 handshake_failed ×2 → 窗尽错误 detail 恰带 ` (dropped: handshake_failed
    /// x2)` 后缀（GC2：只拼变体名+计数，禁 io 全文）；零 drop 对照（mock Idle 不 dial）
    /// → 同窗尽口径 detail 无后缀。
    #[tokio::test]
    async fn window_exhaustion_detail_suffix_lists_drops() {
        let _guard = ROUTE_LOCK.lock().await;
        reset_routing();
        // 响应表两份：spawn_server 逐连接供数耗尽即停——主腿/零 drop 对照腿各恰一次
        // candidates POST（定额配料，短供 = 对照腿连接被拒）
        let (base, _log) =
            crate::testutil::spawn_server(vec![(200, "{}".to_string()), (200, "{}".to_string())])
                .await;
        let sid = "t1-drop-x2";
        let tag = demux_tag(sid);
        let host_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("host punch bind");
        let host_addr = host_sock.local_addr().expect("host addr");
        let opts = one_way_opts("sess-t1-drop", &base, sid, Role::Host);
        let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        // mock1：单向轰击 → FPX 互镜（host pin 用其声明帧）→ dial 用 decoy 期望指纹
        //（客户端拒服务端证书 → 握手中止 → 服务端 incoming.await Err）
        let m1_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("mock1 bind");
        let m1_addr = m1_sock.local_addr().expect("mock1 addr");
        let mut relay_half = Box::into_pin(rb);
        let m1 = tokio::spawn(async move {
            spawn_bombard(
                m1_sock.try_clone().expect("m1 clone"),
                tag,
                host_addr,
                Duration::from_millis(2000),
            );
            let frame_len = fpx_encode(&[0u8; 32]).len();
            let mut frame = vec![0u8; frame_len];
            tokio::io::AsyncReadExt::read_exact(&mut relay_half, &mut frame)
                .await
                .expect("m1 fpx read");
            let _host_fp = fpx_decode(&frame).expect("m1 fpx decode");
            let declared = Identity::generate().expect("declared id");
            tokio::io::AsyncWriteExt::write_all(
                &mut relay_half,
                &fpx_encode(&declared.fingerprint()),
            )
            .await
            .expect("m1 fpx write");
            // 服务端不验客户端（conn.rs 工厂契约）——拒证只由客户端 decoy pin 触发
            let decoy = Identity::generate().expect("decoy id");
            let ep = endpoint_from_socket(m1_sock, false, decoy.fingerprint(), &declared)
                .expect("m1 ep");
            let _ = ep
                .connect(host_addr, SERVER_NAME)
                .expect("m1 connect call")
                .await;
        });
        // mock2：单向轰击（observed 第二源）→ 零 FPX 面直 dial（decoy pin 同拒）
        let m2_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("mock2 bind");
        let m2_addr = m2_sock.local_addr().expect("mock2 addr");
        let m2 = tokio::spawn(async move {
            spawn_bombard(
                m2_sock.try_clone().expect("m2 clone"),
                tag,
                host_addr,
                Duration::from_millis(2000),
            );
            let rogue_id = Identity::generate().expect("rogue id");
            let decoy = Identity::generate().expect("decoy id");
            let ep = endpoint_from_socket(m2_sock, false, decoy.fingerprint(), &rogue_id)
                .expect("m2 ep");
            let _ = ep
                .connect(host_addr, SERVER_NAME)
                .expect("m2 connect call")
                .await;
        });
        let rx = take_rx("sess-t1-drop");
        push_peer_candidates(
            "sess-t1-drop",
            cands_json(vec![
                cand("lan", &m1_addr.ip().to_string(), m1_addr.port()),
                cand("lan", &m2_addr.ip().to_string(), m2_addr.port()),
            ]),
        )
        .expect("push must succeed");
        let mut ra = Box::into_pin(ra);
        let e = match tokio::time::timeout(
            Duration::from_secs(20),
            run_strict(
                host_sock,
                &mut ra,
                opts,
                rx,
                Duration::from_millis(1500), // race 窗毫秒级注入（F13 判例）
                &crate::rest::http_client_test(),
            ),
        )
        .await
        .expect("drop-suffix leg must not hang")
        {
            Err(e) => e,
            Ok(_) => panic!("both dials pin-rejected: serve window must exhaust"),
        };
        assert_eq!(e.code, CODE_PUNCH_TIMEOUT);
        assert!(
            e.detail.contains(" (dropped: handshake_failed x2)"),
            "窗尽 detail 必带 K6 后缀（变体名级）: {}",
            e.detail
        );
        assert!(
            !e.detail.contains("remote_mismatch"),
            "后缀只含实际发生变体（本场景无 mismatch 源）: {}",
            e.detail
        );
        m1.abort();
        m2.abort();

        // 零 drop 对照：同臂同窗尽口径，mock FPX 后 Idle（不 dial）→ 后缀必须缺席
        let sid0 = "t1-drop-zero";
        let tag0 = demux_tag(sid0);
        let host_sock0 = std::net::UdpSocket::bind("127.0.0.1:0").expect("host0 bind");
        let host_addr0 = host_sock0.local_addr().expect("host0 addr");
        let opts0 = one_way_opts("sess-t1-drop0", &base, sid0, Role::Host);
        let (ra0, rb0) = aerofold_transport_quic::testutil::memory_relay_pair(8192);
        let m0_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("mock0 bind");
        let m0_addr = m0_sock.local_addr().expect("mock0 addr");
        let mut relay_half0 = Box::into_pin(rb0);
        let m0 = tokio::spawn(async move {
            spawn_bombard(
                m0_sock.try_clone().expect("m0 clone"),
                tag0,
                host_addr0,
                Duration::from_millis(2000),
            );
            let frame_len = fpx_encode(&[0u8; 32]).len();
            let mut frame = vec![0u8; frame_len];
            tokio::io::AsyncReadExt::read_exact(&mut relay_half0, &mut frame)
                .await
                .expect("m0 fpx read");
            let _host_fp = fpx_decode(&frame).expect("m0 fpx decode");
            let id = Identity::generate().expect("m0 id");
            tokio::io::AsyncWriteExt::write_all(&mut relay_half0, &fpx_encode(&id.fingerprint()))
                .await
                .expect("m0 fpx write");
            // Idle：建链面不动——serve 窗耗尽且零 drop（partial_link_failure 判例同构）
            tokio::time::sleep(Duration::from_secs(10)).await;
        });
        let rx0 = take_rx("sess-t1-drop0");
        push_peer_candidates(
            "sess-t1-drop0",
            cands_json(vec![cand("lan", &m0_addr.ip().to_string(), m0_addr.port())]),
        )
        .expect("push must succeed");
        let mut ra0 = Box::into_pin(ra0);
        let e0 = match tokio::time::timeout(
            Duration::from_secs(20),
            run_strict(
                host_sock0,
                &mut ra0,
                opts0,
                rx0,
                Duration::from_millis(1500),
                &crate::rest::http_client_test(),
            ),
        )
        .await
        .expect("zero-drop leg must not hang")
        {
            Err(e) => e,
            Ok(_) => panic!("idle mock: serve window must exhaust"),
        };
        assert!(
            e0.detail.contains("serve window elapsed"),
            "对照腿同窗尽口径: {}",
            e0.detail
        );
        assert!(
            !e0.detail.contains("(dropped:"),
            "零 drop 无后缀: {}",
            e0.detail
        );
        m0.abort();
    }
}
