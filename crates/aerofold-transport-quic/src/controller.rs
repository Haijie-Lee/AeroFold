//! PathController（U-M2-05 T3；契约矩阵 controller.rs 段）——中继先行 + UDP 打洞竞速 +
//! 冻结晋升 QUIC 的路径状态机。
//!
//! 状态机六态：RelayActive → Racing → QuicVerifying → Frozen → QuicActive →（FallingBack）。
//! 读路径=active conn 读出直通；写路径=路由到 active conn（Frozen 期间写调用阻塞——backpressure，
//! litmus P15）。**计数域（R1-F5）**：controller 在自身读写端点自计数应用字节（跨路径累计、
//! 跨路径同域），stats() 返回自计值；FREEZE last_seq=自计数 bytes_out；禁用 relay 的 ConnStats
//! （密文域）作冻结计数依据。
//!
//! FPX：指纹交换帧走既有 Noise-E2E 中继字节流头部，端间各发各收恰一帧；时序=**先写本端 39B
//! （写入即缓冲不阻塞）再读对端 39B**（R3-F1：禁先读后写——双端对称先读=互等死锁）；
//! 错魔数/半帧/超时一律视同超时 RelayOnly("fpx")，punch 不启动。
//!
//! 晋升序（freeze.rs 段契约 + KI-019 对称冻结）：host 停写（Frozen）→FREEZE(last_seq)→
//! guest drain-to-count 屏障（litmus P14）+比对→ACK(echo)→guest 对称冻结（Frozen+采
//! guest_seq）→FREEZE(guest_seq) 连发→host 对称 drain-to-count 屏障+比对→
//! FREEZE_ACK(echo=guest_seq)→双方原子换 active。双向各有一组「冻结点采 bytes_out +
//! drain 对端 relay 前缀至对端 count + counts_match 校验」——中继缓冲零滞留、双方向
//! 换路点字节序连续（KI-019 closed）。ACK 超时/计数不符/冻结期 QUIC 死→弃晋升（QUIC
//! 关闭，留在中继）。host 恒为发起方（R2-F-R2A-2）；帧格式 9B 不变（双向语义复用）。
//!
//! 回退：QUIC 死亡/写错→FellBack(reason)，active 换回中继句柄。**中继句柄在 QuicActive 期间
//! 保留不路由**（R6：中继可在 QuicActive 期间判死，回退需活句柄——契约「中继 conn 关闭」的
//! 落码语义=路由摘除+controller 终止时 drop，R8 勘误②）；中继已死→应用侧 IO 报错+事件通知，
//! 由调用方按 reattach 语义重建——本单元不持有重试循环。

use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use aerofold_transport::{ConnStats, TransportConn};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::sync::watch;

use crate::conn::{accept_or_open, endpoint_from_socket, QuicConn};
use crate::freeze::{
    counts_match, decode_frame, encode_frame, FreezeFrame, FRAME_LEN, FREEZE, FREEZE_ACK,
};
use crate::identity::{Identity, SERVER_NAME};
use crate::punch::{demux_tag, race, Role, RaceOutcome};

/// 打洞短窗预算（SRS §4.1.3 阶段2；plan 裁定常量）。
pub const PUNCH_WINDOW: Duration = Duration::from_secs(3);

/// QUIC 握手+pin 验截止窗（超时→FellBack("handshake")）。
pub const HANDSHAKE_WINDOW: Duration = Duration::from_secs(5);

/// FPX 交换截止窗（未齐→RelayOnly("fpx")，punch 不启动）。时序依据（C6）：
/// host 最坏到达 = 3s race + N×1s STUN + 3s 候选窗 + RTT ≈ 8s+RTT（N=offer 下发
/// stun_servers 数），12s = 8s+RTT×1.5 裕度；host fail-hard 反馈同步拖长至 12s
/// 为显式接受（RF4）。常量被 host/guest 双端读窗共用，改值即双端同步生效。
pub const FPX_DEADLINE: Duration = Duration::from_secs(12);

/// 冻结晋升 ACK 截止窗（超时/不符→弃晋升留中继；R4：死锁上界）。
pub const FREEZE_ACK_TIMEOUT: Duration = Duration::from_secs(2);

/// QUIC keep-alive 周期（FR-8.17 双阈值模式落点；12s=stage1 借鉴值——SRS 探测周期为
/// 15s，此处非其数值，gate-F1）。须小于对端 idle 阈值才有效：12<30 构造成立。
pub const QUIC_KEEP_ALIVE: Duration = Duration::from_secs(12);

/// QUIC idle 判死阈值（FR-8.17；SRS 30s 判死窗口逐字）。
pub const QUIC_IDLE_TIMEOUT: Duration = Duration::from_secs(30);

/// FPX 帧长：magic "AFFP1"(5B) + u16BE payload_len(=32) + fp(32B)。
pub(crate) const FPX_FRAME_LEN: usize = 39;

const FPX_MAGIC: [u8; 5] = *b"AFFP1";
const FPX_PAYLOAD_LEN: u16 = 32;

/// 事件上报面（契约矩阵逐字四变体）。Reason 字串钉扎：`"fpx"`/`"punch"`/`"handshake"`/
/// `"quic_dead"`/`"relay_dead"`/`"freeze_ack"`/`"freeze_count"`/`"freeze_dead"`/`"identity"`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathEvent {
    /// 打洞双向确认（prflx 学得的对端真实源地址）。
    PunchConfirmed(SocketAddr),
    /// 冻结晋升完成（双方已原子换路，数据面走 QUIC stream 0）。
    Promoted,
    /// 直连尝试失败/劣化，回中继（reason 见模块文档钉扎清单）。
    FellBack(&'static str),
    /// 打洞能力被禁用（fpx/punch），会话保持中继直通（终态，不再重试）。
    RelayOnly(&'static str),
}

/// 决策点选中的承载路径（C-E 留痕面；与六态解耦——只关心换路去向/回落去向）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathKind {
    /// QUIC 直连（晋升去向）。
    Quic,
    /// 中继（回退去向/初始承载）。
    Relay,
}

/// 决策日志条目（C-E 留痕态）：promote/fallback 决策点处被选路径的 score 基准。
/// throughput/rtt 采样面属阶段3（U-M2-07 三网矩阵，p2p-direct-path.md 挂起表）——
/// 本单元决策点无采样输入，槽位与 score 记 None；口径先行钉扎，采样接入后 score
/// 经 [`decision_score`] 落 [`crate::score::path_score`] 实时值。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecisionScore {
    /// 决策选中的路径（Quic=晋升去向；Relay=回退去向）。
    pub path: PathKind,
    /// 路径吞吐采样（Mbps；None=本决策点无采样）。
    pub throughput_mbps: Option<f64>,
    /// 路径 rtt 采样（ms；None=本决策点无采样）。
    pub rtt_ms: Option<f64>,
    /// path_score(throughput, rtt, is_relay)——双采样齐备时产出。
    pub score: Option<f64>,
}

/// 决策点 score 计算（C-E 留痕态消费点）：双采样齐备才产出——禁以缺省值虚构输入
/// （失真分数比无分数更有害），单/双缺采样记 None。
fn decision_score(
    path: PathKind,
    throughput_mbps: Option<f64>,
    rtt_ms: Option<f64>,
) -> Option<f64> {
    match (throughput_mbps, rtt_ms) {
        (Some(t), Some(r)) => Some(crate::score::path_score(t, r, path == PathKind::Relay)),
        _ => None,
    }
}

/// controller 启动参数（契约矩阵逐字字段集；litmus P16：无 bind 字段=生产钉死 0.0.0.0:0，
/// 测试/探针经 testutil 注册表预注入）。不 derive Debug：sid 属 G4 口径敏感值。
pub struct PathControllerOpts {
    /// 会话 id（打洞 tag 派生域：tag=SHA256(b"aerofold-punch-v1" || sid)[0..16]）。
    pub sid: String,
    /// 打洞/QUIC 角色：Host=QUIC server（晋升发起方），Guest=QUIC client（只 ACK）。
    pub role: Role,
    /// 对端打洞候选（外部注入：rendezvous/STUN/测试注册表）。
    pub peers: Vec<SocketAddr>,
}

/// 时间窗注入面（pub(crate)）：生产恒走 [`Windows::contract`]（契约常量默认值不可改）；
/// 长窗超时类测试按 dispatch 纪律注入短窗。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Windows {
    pub punch: Duration,
    pub handshake: Duration,
    pub fpx: Duration,
    pub freeze_ack: Duration,
}

impl Windows {
    pub(crate) const fn contract() -> Self {
        Self {
            punch: PUNCH_WINDOW,
            handshake: HANDSHAKE_WINDOW,
            fpx: FPX_DEADLINE,
            freeze_ack: FREEZE_ACK_TIMEOUT,
        }
    }

    #[cfg(test)]
    const fn fast() -> Self {
        Self {
            punch: Duration::from_millis(400),
            handshake: Duration::from_millis(800),
            fpx: Duration::from_millis(400),
            freeze_ack: Duration::from_millis(300),
        }
    }
}

/// FPX 编码：magic "AFFP1"(5B) + u16BE payload_len(=32) + fp(32B)，恰 39B。
/// U-C-04 壳层 FPX 复用面（plan §9-0 F1：壳内禁重写 codec，唯一源在此）。
pub fn fpx_encode(fp: &[u8; 32]) -> [u8; FPX_FRAME_LEN] {
    let mut out = [0u8; FPX_FRAME_LEN];
    out[..5].copy_from_slice(&FPX_MAGIC);
    out[5..7].copy_from_slice(&FPX_PAYLOAD_LEN.to_be_bytes());
    out[7..].copy_from_slice(fp);
    out
}

/// FPX 解码：长度/魔数/payload_len 任一不符 → Err（调用方视同超时——litmus P16）。
/// U-C-04 壳层 FPX 复用面（plan §9-0 F1：壳内禁重写 codec，唯一源在此）。
// pub 化机械后果，U-C-04 §9-1 裁定：result_unit_err 仅对 pub 面触发，codec 契约
// （Err=() 调用方视同超时，无差异信息可载）不变——allow 而非改签名。
#[allow(clippy::result_unit_err)]
pub fn fpx_decode(buf: &[u8]) -> Result<[u8; 32], ()> {
    if buf.len() != FPX_FRAME_LEN || buf[..5] != FPX_MAGIC {
        return Err(());
    }
    if u16::from_be_bytes(buf[5..7].try_into().map_err(|_| ())?) != FPX_PAYLOAD_LEN {
        return Err(());
    }
    buf[7..].try_into().map_err(|_| ())
}

/// 内部 active 连接槽位（Gone=回退时中继已不可用，应用侧报错、调用方 reattach）。
/// dyn TransportConn 非 Unpin——一律 Pin<Box> 持有（tokio Box blanket 需要 Unpin）。
type RelayBox = Pin<Box<dyn TransportConn + Send>>;

enum Active {
    Relay(RelayBox),
    Quic(QuicConn),
    Gone,
}

/// 状态机内部态（FallingBack 为事件语义的瞬时态，落码在同临界区内换回 RelayActive）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    RelayActive,
    Racing,
    QuicVerifying,
    Frozen,
    QuicActive,
    FallingBack,
}

struct Inner {
    state: State,
    active: Active,
    /// 晋升后保留不路由的中继句柄（R6：回退需活句柄；controller 终止时 drop）。
    standby: Option<RelayBox>,
    /// 挂起在当前 active 上的读写 waker（Pending 即注册，与 state 同锁——防
    /// 「解锁后注册、唤醒先发生」丢唤醒）。换路（晋升/回退/弃晋升）时统一 drain+wake：
    /// 旧 conn 上的 waker 已失效，不唤醒则应用读写永远睡死在已卸下的路径上。
    path_wakers: Vec<Waker>,
}

struct Shared {
    sid: String,
    inner: Mutex<Inner>,
    /// 自计数应用字节（跨路径累计；FPX/控制帧字节不在域内——R1-F5）。
    bytes_in: AtomicU64,
    bytes_out: AtomicU64,
    /// bytes_in 广播面：guest drain-to-count 屏障（litmus P14）据此等应用读追平 count。
    in_tx: watch::Sender<u64>,
    events: UnboundedSender<PathEvent>,
    /// FPX 阶段已收束（成败均计）：consumed_relay_prefix 报告面开关。
    fpx_done: AtomicBool,
    /// relay_dead 事件一次性护栏（应用侧持续轮询不重复发事件）。
    relay_dead_reported: AtomicBool,
    /// 决策日志（C-E 留痕态）：promote/fallback 决策点的 score 基准逐条留痕。
    /// 条数有界：晋升恰一次、回退受幂等护栏约束至多一次，无需封顶。
    decision_log: Mutex<Vec<DecisionScore>>,
}

impl Shared {
    fn emit(&self, ev: PathEvent) {
        // 接收端被 drop（controller 已弃）不构成错误——事件面尽力而为
        let _ = self.events.send(ev);
    }

    fn new(
        sid: String,
        relay: RelayBox,
        in_tx: watch::Sender<u64>,
        events: UnboundedSender<PathEvent>,
        fpx_done: bool,
    ) -> Self {
        Self {
            sid,
            inner: Mutex::new(Inner {
                state: State::RelayActive,
                active: Active::Relay(relay),
                standby: None,
                path_wakers: Vec::new(),
            }),
            bytes_in: AtomicU64::new(0),
            bytes_out: AtomicU64::new(0),
            in_tx,
            events,
            fpx_done: AtomicBool::new(fpx_done),
            relay_dead_reported: AtomicBool::new(false),
            decision_log: Mutex::new(Vec::new()),
        }
    }

    /// 读路径自计数（R1-F5：应用字节、跨路径同域）+ guest 屏障广播（litmus P14）。
    fn record_read(&self, added: u64) {
        if added == 0 {
            return;
        }
        let total = self.bytes_in.fetch_add(added, Ordering::Relaxed) + added;
        self.in_tx.send_replace(total);
    }

    /// 决策点留痕（C-E 消费态=留痕/Ruling 记台账）：实文判定点为确定性状态机切换
    /// （握手成→冻结晋升 / QUIC 死→回退），无双路径 score 直接可比场景——切换触发
    /// 条件不变，score 作为比较基准写入决策日志；采样面属阶段3（U-M2-07 三网矩阵），
    /// 本单元 inputs=None。调用点均在 inner 临界区外，此处独立短临界区。
    fn record_decision(&self, path: PathKind, throughput_mbps: Option<f64>, rtt_ms: Option<f64>) {
        let entry = DecisionScore {
            path,
            throughput_mbps,
            rtt_ms,
            score: decision_score(path, throughput_mbps, rtt_ms),
        };
        self.decision_log
            .lock()
            .expect("decision log poisoned")
            .push(entry);
    }
}

/// PathController（实现 TransportConn；`Box<PathController>` 直供应用读写面）。
pub struct PathController {
    shared: Arc<Shared>,
    /// 后台状态机任务句柄：drop 时 abort（无重试循环、无悬挂任务）。
    worker: Option<tokio::task::JoinHandle<()>>,
}

impl Drop for PathController {
    fn drop(&mut self) {
        if let Some(h) = self.worker.take() {
            h.abort();
        }
        // 唤醒 Frozen 期挂起写：waker 随应用 future drop 已失效，wake 为无害 no-op——
        // 语义上防「悬挂写」（litmus P15 的 drop 对偶面）
        let wakers = {
            let mut inner = self.shared.inner.lock().expect("controller inner poisoned");
            std::mem::take(&mut inner.path_wakers)
        };
        for w in wakers {
            w.wake();
        }
    }
}

impl PathController {
    /// 启动 PathController：FPX 互发（内联，受 FPX_DEADLINE 约束）→ 后台 race →
    /// 同 socket QUIC（host=server accept_bi / guest=client open_bi，握手裹
    /// HANDSHAKE_WINDOW）→ pin 验 → 冻结晋升；全程经 events 通道上报，永不 panic。
    ///
    /// FPX 阶段在 start 内同步收束后才返回句柄——保证中继流头部的 39B 协议前缀
    /// 先于任何应用读/写被消费（应用拿到句柄时流已对齐）。
    pub async fn start(
        relay: Box<dyn TransportConn + Send>,
        opts: PathControllerOpts,
    ) -> (Box<PathController>, UnboundedReceiver<PathEvent>) {
        Self::start_with_windows(relay, opts, Windows::contract()).await
    }

    /// 窗口可注入版（pub(crate)：测试短窗注入用；生产消费面=contract 常量）。
    pub(crate) async fn start_with_windows(
        relay: Box<dyn TransportConn + Send>,
        opts: PathControllerOpts,
        win: Windows,
    ) -> (Box<PathController>, UnboundedReceiver<PathEvent>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let (in_tx, _in_rx) = watch::channel(0u64);
        // dyn TransportConn 非 Unpin——内部一律 Pin<Box>（tokio Box blanket 需要 Unpin）
        let mut relay = Box::into_pin(relay);

        let identity = match Identity::generate() {
            Ok(id) => id,
            Err(_) => {
                // 永不 panic：身份生成失败→事件降级+中继裸通（FPX 前缀未消费，报告 0）
                let _ = tx.send(PathEvent::RelayOnly("identity"));
                let shared = Arc::new(Shared::new(opts.sid, relay, in_tx, tx, false));
                return (
                    Box::new(PathController {
                        shared,
                        worker: None,
                    }),
                    rx,
                );
            }
        };

        // FPX（契约矩阵逐字）：**先写本端 39B（写入即缓冲不阻塞）、再读对端 39B**
        // （R3-F1：禁先读后写——双端对称先读=互等死锁）。错魔数/半帧/超时一律视同超时。
        let fpx_outcome = async {
            if relay
                .write_all(&fpx_encode(&identity.fingerprint()))
                .await
                .is_err()
            {
                return Err(());
            }
            let mut frame = [0u8; FPX_FRAME_LEN];
            match tokio::time::timeout(win.fpx, relay.read_exact(&mut frame)).await {
                Ok(Ok(_)) => fpx_decode(&frame),
                _ => Err(()),
            }
        }
        .await;

        // fpx_done=阶段收束（成败均计）——consumed_relay_prefix 恒=39（协议预算，矩阵口径）
        let shared = Arc::new(Shared::new(opts.sid, relay, in_tx, tx, true));
        match fpx_outcome {
            Ok(peer_fp) => {
                // 后台状态机：race → QUIC → 冻结晋升（中继全程继续服务）
                let tag = demux_tag(&shared.sid);
                let worker = tokio::spawn(run_machine(
                    shared.clone(),
                    tag,
                    opts.role,
                    opts.peers,
                    peer_fp,
                    identity,
                    win,
                ));
                (
                    Box::new(PathController {
                        shared,
                        worker: Some(worker),
                    }),
                    rx,
                )
            }
            Err(_) => {
                // FPX 未齐 → RelayOnly("fpx")，punch 不启动，中继继续可用（终态）
                shared.emit(PathEvent::RelayOnly("fpx"));
                (
                    Box::new(PathController {
                        shared,
                        worker: None,
                    }),
                    rx,
                )
            }
        }
    }

    /// FPX 已消费的中继流前缀字节数（契约矩阵：恒=39——FPX 协议预算固定 39B。
    /// RelayOnly("fpx") 后该偏移无后续消费者（punch 终态禁用），成功路径恰消费 39B；
    /// FPX 阶段收束前置 0）。U-M2-08 数据面接入时按此偏移衔接帧序（R2）。
    pub fn consumed_relay_prefix(&self) -> u64 {
        if self.shared.fpx_done.load(Ordering::Relaxed) {
            FPX_FRAME_LEN as u64
        } else {
            0
        }
    }

    /// 决策日志只读快照（C-E 留痕观测面：测试/诊断消费；阶段3 采样接入后含实时 score）。
    pub fn decision_log(&self) -> Vec<DecisionScore> {
        self.shared
            .decision_log
            .lock()
            .expect("decision log poisoned")
            .clone()
    }
}

// ---------- 后台状态机（单任务：race → 握手 → 冻结晋升 → 死亡监视） ----------

/// std→tokio UDP 转换（from_std 前必须置非阻塞，否则 panic——钉住此序）。
fn to_tokio_udp(s: std::net::UdpSocket) -> Result<tokio::net::UdpSocket, ()> {
    s.set_nonblocking(true).map_err(|_| ())?;
    tokio::net::UdpSocket::from_std(s).map_err(|_| ())
}

fn set_state(sh: &Shared, state: State) {
    sh.inner.lock().expect("controller inner poisoned").state = state;
}

/// 打洞 socket 获取：测试/探针预注入优先（testutil 注册表，键=`<sid>:<role>`——
/// sid 须全会话共享（tag 派生域），role 区分双端条目），生产默认自绑 0.0.0.0:0
/// （litmus P16——Opts 无 bind 字段=钉死默认）。
fn acquire_punch_socket(sh: &Shared, role: Role) -> Result<tokio::net::UdpSocket, ()> {
    let key = format!(
        "{}:{}",
        sh.sid,
        if role == Role::Host { "host" } else { "guest" }
    );
    let std_sock = match crate::testutil::take_punch_socket(&key) {
        Some(s) => s,
        None => std::net::UdpSocket::bind("0.0.0.0:0").map_err(|_| ())?,
    };
    to_tokio_udp(std_sock)
}

/// 在竞速赢下的 socket 上建 QUIC（host=server accept / guest=client connect+pin 验），
/// 全程裹 HANDSHAKE_WINDOW；Endpoint 一并交还（连接存活期内保持端点驱动在场）。
async fn handshake_on_socket(
    sock: std::net::UdpSocket,
    is_server: bool,
    peer_addr: SocketAddr,
    expected_fp: [u8; 32],
    identity: &Identity,
    window: Duration,
) -> Result<(QuicConn, quinn::Endpoint), ()> {
    let ep = endpoint_from_socket(sock, is_server, expected_fp, identity).map_err(|_| ())?;
    let conn = if is_server {
        // T7 留位：本面（PathController 晋升）未做 remote_address 绑定观察源——A 落地时同步（裁定 5）
        tokio::time::timeout(window, async {
            let incoming = ep.accept().await.ok_or(())?;
            incoming.await.map_err(|_| ())
        })
        .await
        .map_err(|_| ())??
    } else {
        tokio::time::timeout(window, async {
            let connecting = ep.connect(peer_addr, SERVER_NAME).map_err(|_| ())?;
            connecting.await.map_err(|_| ())
        })
        .await
        .map_err(|_| ())??
    };
    // 流建立纳入同一截止窗：host accept_bi 依赖 guest open_bi，二者都属握手域
    let qconn = tokio::time::timeout(window, accept_or_open(conn, !is_server))
        .await
        .map_err(|_| ())?
        .map_err(|_| ())?;
    Ok((qconn, ep))
}

async fn run_machine(
    sh: Arc<Shared>,
    tag: [u8; 16],
    role: Role,
    peers: Vec<SocketAddr>,
    peer_fp: [u8; 32],
    identity: Identity,
    win: Windows,
) {
    set_state(&sh, State::Racing);
    let sock = match acquire_punch_socket(&sh, role) {
        Ok(s) => s,
        Err(_) => {
            sh.emit(PathEvent::RelayOnly("punch"));
            set_state(&sh, State::RelayActive);
            return;
        }
    };
    // T5 B 三态（C1/裁定 4）：Confirmed→既有路径；Partial（单向观察源在场）→按
    // Timeout 同路收中继——留位注释：A 落地时在此消费 Partial（observed 单向建链）；
    // Timeout→既有超时路径；Err（候选全灭/send 错误——窗耗尽不再产 Err(Timeout)）
    // →同路。
    let (raced_sock, confirmed_addr) = match race(sock, tag, role, &peers, win.punch).await {
        Ok(RaceOutcome::Confirmed { socket, confirmed_addr }) => (socket, confirmed_addr),
        Ok(RaceOutcome::Partial { .. } | RaceOutcome::Timeout) | Err(_) => {
            // 窗尽（含单向 Partial 未消费）/候选全灭 → 打洞禁用（终态），中继继续服务
            sh.emit(PathEvent::RelayOnly("punch"));
            set_state(&sh, State::RelayActive);
            return;
        }
    };
    sh.emit(PathEvent::PunchConfirmed(confirmed_addr));

    set_state(&sh, State::QuicVerifying);
    let is_server = role == Role::Host;
    let hs = handshake_on_socket(
        raced_sock,
        is_server,
        confirmed_addr,
        peer_fp,
        &identity,
        win.handshake,
    )
    .await;
    let (qconn, ep) = match hs {
        Ok(v) => v,
        Err(_) => {
            // 握手超时/失败 → 弃 QUIC 留中继（端口随 endpoint drop 释放）
            set_state(&sh, State::RelayActive);
            sh.emit(PathEvent::FellBack("handshake"));
            return;
        }
    };
    match role {
        // host 恒为晋升发起方（R2-F-R2A-2：角色确定性=无发起竞态）
        Role::Host => host_promote(sh, qconn, ep, win).await,
        Role::Guest => guest_promote(sh, qconn, ep, win).await,
    }
}

// ---------- 冻结晋升（契约矩阵 freeze.rs 段；host 恒发起 R2-F-R2A-2） ----------
//
// KI-019 对称冻结（U-M2-08 T6）：晋升窗口双向对称化——
//   host：Frozen→FREEZE(last_seq)→收 ACK(echo=last_seq)+FREEZE(guest_seq)→
//         drain-to-count（自计 bytes_in 追平 guest_seq）→FREEZE_ACK(echo=guest_seq)→换路
//   guest：收 FREEZE(host_seq)→drain-to-count（既有屏障）→Frozen+采 guest_seq→
//         ACK(echo=host_seq)+FREEZE(guest_seq) 连发（双向语义复用，零新帧型）→
//         收 host ACK(echo=guest_seq)→换路
// 对称性：双方各在冻结点锁内采 bytes_out、各 drain 对端的 relay 前缀至对端 count、
// 各校验对端 echo（counts_match 单源）。guest 冻结点后窗口写入被 backpressure 托住、
// 晋升释放改道 QUIC；冻结点前写入走 relay 且计入 guest_seq，由 host drain 消化——
// 中继缓冲零滞留（KI-019 乱序根因消除）。

async fn host_promote(sh: Arc<Shared>, qconn: QuicConn, _ep: quinn::Endpoint, win: Windows) {
    // stream 1 控制流：host 发起 open_bi（guest accept_bi 对称，流索引 1）
    let (mut cs, mut cr) = match qconn.connection().open_bi().await {
        Ok(p) => p,
        Err(_) => {
            // 控制流建立失败=连接域故障（晋升未启动）→ 握手域回落
            set_state(&sh, State::RelayActive);
            sh.emit(PathEvent::FellBack("handshake"));
            return;
        }
    };
    // Frozen：先冻结（写阻塞即刻生效）再取计数——同一临界区保证
    // last_seq = 进入中继的恰集（litmus P15 backpressure 起点）
    let last_seq = {
        let mut inner = sh.inner.lock().expect("controller inner poisoned");
        inner.state = State::Frozen;
        sh.bytes_out.load(Ordering::Relaxed)
    };
    if cs
        .write_all(&encode_frame(&FreezeFrame {
            kind: FREEZE,
            count: last_seq,
        }))
        .await
        .is_err()
    {
        unfreeze_relay(&sh);
        sh.emit(PathEvent::FellBack("freeze_dead"));
        return;
    }
    // 帧 1：guest ACK——echo 必须与 last_seq 一致（P18 计数比对单源）；
    // 总窗受 FREEZE_ACK_TIMEOUT 约束（R4 死锁上界）
    let mut fbuf = [0u8; FRAME_LEN];
    match tokio::time::timeout(win.freeze_ack, cr.read_exact(&mut fbuf)).await {
        Err(_) => {
            unfreeze_relay(&sh);
            sh.emit(PathEvent::FellBack("freeze_ack"));
            return;
        }
        Ok(Err(_)) => {
            // 冻结期 QUIC 死（litmus P17）
            unfreeze_relay(&sh);
            sh.emit(PathEvent::FellBack("freeze_dead"));
            return;
        }
        Ok(Ok(())) => {}
    }
    let ack_ok = match decode_frame(&fbuf) {
        Ok(f) => f.kind == FREEZE_ACK && counts_match(last_seq, f.count),
        Err(_) => false,
    };
    if !ack_ok {
        unfreeze_relay(&sh);
        sh.emit(PathEvent::FellBack("freeze_count"));
        return;
    }
    // 帧 2：guest 对称 FREEZE(guest_seq)=guest 冻结点前经 relay 的窗口写入总量
    let mut sbuf = [0u8; FRAME_LEN];
    match tokio::time::timeout(win.freeze_ack, cr.read_exact(&mut sbuf)).await {
        Err(_) => {
            unfreeze_relay(&sh);
            sh.emit(PathEvent::FellBack("freeze_ack"));
            return;
        }
        Ok(Err(_)) => {
            unfreeze_relay(&sh);
            sh.emit(PathEvent::FellBack("freeze_dead"));
            return;
        }
        Ok(Ok(())) => {}
    }
    let guest_seq = match decode_frame(&sbuf) {
        Ok(f) if f.kind == FREEZE => f.count,
        _ => {
            unfreeze_relay(&sh);
            sh.emit(PathEvent::FellBack("freeze_count"));
            return;
        }
    };
    // 对称 drain 屏障（镜像 guest 侧 litmus P14）：等自计 bytes_in 追平 guest_seq——
    // guest 冻结点前经 relay 的写入全部被本端应用读消费，换路后中继零滞留；
    // 总窗受 FREEZE_ACK_TIMEOUT 约束
    let mut in_rx = sh.in_tx.subscribe();
    let deadline = tokio::time::Instant::now() + win.freeze_ack;
    let drained = loop {
        let cur = *in_rx.borrow_and_update();
        if cur >= guest_seq {
            break cur;
        }
        if tokio::time::timeout_at(deadline, in_rx.changed())
            .await
            .is_err()
        {
            unfreeze_relay(&sh);
            sh.emit(PathEvent::FellBack("freeze_ack"));
            return;
        }
    };
    if !counts_match(guest_seq, drained) {
        // 超越 count=count 域破坏（中继有序下正常不可达——防御性弃晋升）
        unfreeze_relay(&sh);
        sh.emit(PathEvent::FellBack("freeze_count"));
        return;
    }
    // 回执 guest 对称冻结（echo 原计数）；发送后立即换路——guest 收 ACK 亦换路，
    // 两侧原子序一致
    if cs
        .write_all(&encode_frame(&FreezeFrame {
            kind: FREEZE_ACK,
            count: guest_seq,
        }))
        .await
        .is_err()
    {
        unfreeze_relay(&sh);
        sh.emit(PathEvent::FellBack("freeze_dead"));
        return;
    }
    // 晋升：双方原子换 active（host 侧）
    let monitor_conn = qconn.connection().clone();
    promote_swap(&sh, qconn);
    sh.emit(PathEvent::Promoted);
    // 死亡监视内联于本任务（controller 无重试循环）：QUIC 死→回退中继句柄
    let _ = monitor_conn.closed().await;
    force_fallback(&sh, "quic_dead");
}

async fn guest_promote(sh: Arc<Shared>, qconn: QuicConn, _ep: quinn::Endpoint, win: Windows) {
    // stream 1 控制流：guest accept host 发起的控制流
    let (mut cs, mut cr) = match qconn.connection().accept_bi().await {
        Ok(p) => p,
        Err(_) => {
            set_state(&sh, State::RelayActive);
            sh.emit(PathEvent::FellBack("freeze_dead"));
            return;
        }
    };
    let mut fbuf = [0u8; FRAME_LEN];
    // 等 FREEZE——host 侧挂死由其 FREEZE_ACK_TIMEOUT 上界兜底（超时必关 conn，本读解除）
    if cr.read_exact(&mut fbuf).await.is_err() {
        set_state(&sh, State::RelayActive);
        sh.emit(PathEvent::FellBack("freeze_dead"));
        return;
    }
    let frame = match decode_frame(&fbuf) {
        Ok(f) if f.kind == FREEZE => f,
        _ => {
            set_state(&sh, State::RelayActive);
            sh.emit(PathEvent::FellBack("freeze_count"));
            return;
        }
    };
    // 跨流同步屏障（litmus P14——QUIC 跨流无顺序保证）：FREEZE(count) 先于应用读
    // 到达属常态，先等自计 bytes_in 追平 count 再比对；总窗受 FREEZE_ACK_TIMEOUT 约束
    let mut in_rx = sh.in_tx.subscribe();
    let deadline = tokio::time::Instant::now() + win.freeze_ack;
    let drained = loop {
        let cur = *in_rx.borrow_and_update();
        if cur >= frame.count {
            break cur;
        }
        if tokio::time::timeout_at(deadline, in_rx.changed())
            .await
            .is_err()
        {
            set_state(&sh, State::RelayActive);
            sh.emit(PathEvent::FellBack("freeze_ack"));
            return;
        }
    };
    if !counts_match(frame.count, drained) {
        // 超越 count=count 域破坏（中继有序下正常不可达——防御性弃晋升）
        set_state(&sh, State::RelayActive);
        sh.emit(PathEvent::FellBack("freeze_count"));
        return;
    }
    // 对称冻结点（KI-019）：冻结自写+采 guest_seq 同临界区——与 host 冻结点对偶。
    // 此刻后窗口写入被 backpressure 托住（P15 对偶面）、晋升释放改道 QUIC；
    // 此刻前写入已入 relay 且计入 guest_seq，由 host drain-to-count 消化
    let guest_seq = {
        let mut inner = sh.inner.lock().expect("controller inner poisoned");
        inner.state = State::Frozen;
        sh.bytes_out.load(Ordering::Relaxed)
    };
    // 自此点起一切退出路径必须 unfreeze_relay（唤醒挂起写改道 relay）
    // ACK（echo 原计数）+FREEZE(guest_seq) 连发——FREEZE/FREEZE_ACK 双向语义复用，
    // 零新帧型零帧长变更；host 依次读帧 1/帧 2
    if cs
        .write_all(&encode_frame(&FreezeFrame {
            kind: FREEZE_ACK,
            count: frame.count,
        }))
        .await
        .is_err()
    {
        unfreeze_relay(&sh);
        sh.emit(PathEvent::FellBack("freeze_dead"));
        return;
    }
    if cs
        .write_all(&encode_frame(&FreezeFrame {
            kind: FREEZE,
            count: guest_seq,
        }))
        .await
        .is_err()
    {
        unfreeze_relay(&sh);
        sh.emit(PathEvent::FellBack("freeze_dead"));
        return;
    }
    // 等 host 对称 ACK（echo=guest_seq）——总窗受 FREEZE_ACK_TIMEOUT 约束
    let mut abuf = [0u8; FRAME_LEN];
    match tokio::time::timeout(win.freeze_ack, cr.read_exact(&mut abuf)).await {
        Err(_) => {
            unfreeze_relay(&sh);
            sh.emit(PathEvent::FellBack("freeze_ack"));
            return;
        }
        Ok(Err(_)) => {
            unfreeze_relay(&sh);
            sh.emit(PathEvent::FellBack("freeze_dead"));
            return;
        }
        Ok(Ok(())) => {}
    }
    let ack_ok = match decode_frame(&abuf) {
        Ok(f) => f.kind == FREEZE_ACK && counts_match(guest_seq, f.count),
        Err(_) => false,
    };
    if !ack_ok {
        unfreeze_relay(&sh);
        sh.emit(PathEvent::FellBack("freeze_count"));
        return;
    }
    let monitor_conn = qconn.connection().clone();
    promote_swap(&sh, qconn);
    sh.emit(PathEvent::Promoted);
    let _ = monitor_conn.closed().await;
    force_fallback(&sh, "quic_dead");
}

impl PathController {
    fn poll_read_inner(
        &mut self,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        loop {
            let before = buf.filled().len();
            let mut inner = self.shared.inner.lock().expect("controller inner poisoned");
            match &mut inner.active {
                Active::Quic(q) => {
                    let poll = Pin::new(q).poll_read(cx, buf);
                    match poll {
                        // QUIC 死亡→无损回落：换回中继句柄后同轮重试读（后续字节经中继）
                        Poll::Ready(Err(_)) => {
                            drop(inner);
                            force_fallback(&self.shared, "quic_dead");
                            continue;
                        }
                        other => {
                            if let Poll::Ready(Ok(())) = &other {
                                self.shared
                                    .record_read((buf.filled().len() - before) as u64);
                            }
                            if other.is_pending() {
                                // Pending=睡在当前 conn 上：换路时由 path_wakers 唤醒重路由
                                inner.path_wakers.push(cx.waker().clone());
                            }
                            return other;
                        }
                    }
                }
                Active::Relay(r) => {
                    let poll = r.as_mut().poll_read(cx, buf);
                    match poll {
                        // 中继死亡（本单元无重试循环）：一次性事件+错误上抛，调用方 reattach
                        Poll::Ready(Err(e)) => {
                            drop(inner);
                            self.report_relay_dead();
                            return Poll::Ready(Err(e));
                        }
                        other => {
                            if let Poll::Ready(Ok(())) = &other {
                                self.shared
                                    .record_read((buf.filled().len() - before) as u64);
                            }
                            if other.is_pending() {
                                inner.path_wakers.push(cx.waker().clone());
                            }
                            return other;
                        }
                    }
                }
                Active::Gone => {
                    return Poll::Ready(Err(io::Error::other(
                        "path controller: no active path (reattach required)",
                    )));
                }
            }
        }
    }

    fn poll_write_inner(&mut self, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        loop {
            let mut inner = self.shared.inner.lock().expect("controller inner poisoned");
            // Frozen 期间写调用阻塞（litmus P15 backpressure）：waker 与 state 同锁注册——
            // 换路/弃晋升在锁内 drain+唤醒，无「解锁后注册、唤醒先发生」丢唤醒窗
            if inner.state == State::Frozen {
                inner.path_wakers.push(cx.waker().clone());
                return Poll::Pending;
            }
            match &mut inner.active {
                Active::Quic(q) => {
                    let poll = tokio::io::AsyncWrite::poll_write(Pin::new(q), cx, buf);
                    match poll {
                        Poll::Ready(Err(_)) => {
                            drop(inner);
                            force_fallback(&self.shared, "quic_dead");
                            continue;
                        }
                        Poll::Ready(Ok(n)) => {
                            self.shared.bytes_out.fetch_add(n as u64, Ordering::Relaxed);
                            return Poll::Ready(Ok(n));
                        }
                        Poll::Pending => {
                            inner.path_wakers.push(cx.waker().clone());
                            return Poll::Pending;
                        }
                    }
                }
                Active::Relay(r) => {
                    let poll = r.as_mut().poll_write(cx, buf);
                    match poll {
                        Poll::Ready(Err(e)) => {
                            drop(inner);
                            self.report_relay_dead();
                            return Poll::Ready(Err(e));
                        }
                        Poll::Ready(Ok(n)) => {
                            self.shared.bytes_out.fetch_add(n as u64, Ordering::Relaxed);
                            return Poll::Ready(Ok(n));
                        }
                        Poll::Pending => {
                            inner.path_wakers.push(cx.waker().clone());
                            return Poll::Pending;
                        }
                    }
                }
                Active::Gone => {
                    return Poll::Ready(Err(io::Error::other(
                        "path controller: no active path (reattach required)",
                    )));
                }
            }
        }
    }

    fn poll_flush_inner(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let mut inner = self.shared.inner.lock().expect("controller inner poisoned");
        match &mut inner.active {
            Active::Quic(q) => Pin::new(q).poll_flush(cx),
            Active::Relay(r) => r.as_mut().poll_flush(cx),
            Active::Gone => Poll::Ready(Ok(())),
        }
    }

    fn poll_shutdown_inner(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let mut inner = self.shared.inner.lock().expect("controller inner poisoned");
        match &mut inner.active {
            // shutdown=FIN（graceful 发送侧收尾），路由到当前 active
            Active::Quic(q) => Pin::new(q).poll_shutdown(cx),
            Active::Relay(r) => r.as_mut().poll_shutdown(cx),
            Active::Gone => Poll::Ready(Ok(())),
        }
    }

    fn report_relay_dead(&self) {
        if !self
            .shared
            .relay_dead_reported
            .swap(true, Ordering::Relaxed)
        {
            self.shared.emit(PathEvent::FellBack("relay_dead"));
        }
    }
}

// ---------- 掉落/换路原语（poll 与状态机共用的同步临界区） ----------

/// 晋升原子换路：active→Quic，中继句柄降 standby（保留不路由——R6 回退需活句柄），
/// 唤醒 Frozen 期挂起写（改道 QUIC——litmus P15 backpressure 释放）。
fn promote_swap(sh: &Shared, qconn: QuicConn) {
    let wakers = {
        let mut inner = sh.inner.lock().expect("controller inner poisoned");
        let old = std::mem::replace(&mut inner.active, Active::Gone);
        if let Active::Relay(relay) = old {
            inner.standby = Some(relay);
        }
        inner.active = Active::Quic(qconn);
        inner.state = State::QuicActive;
        std::mem::take(&mut inner.path_wakers)
    };
    for w in wakers {
        w.wake();
    }
    // C-E 留痕：晋升决策点记 QUIC 条目——先入账后 emit，事件观察者见 Promoted 时日志必已落地
    sh.record_decision(PathKind::Quic, None, None);
}

/// 回退：active 换回中继句柄（standby 取用）；中继已死/已弃→Gone（应用报错、调用方
/// reattach——R6 语义，controller 只发事件不持重试循环）。幂等：仅 QuicActive 态生效。
fn force_fallback(sh: &Shared, reason: &'static str) {
    let wakers = {
        let mut inner = sh.inner.lock().expect("controller inner poisoned");
        if inner.state != State::QuicActive {
            return;
        }
        // FallingBack 为事件语义瞬时态：同临界区内完成换路并归位 RelayActive
        inner.state = State::FallingBack;
        // 旧 active（死 QUIC）随赋值 drop——quinn 自动 ApplicationClose（T1 红轮实证）
        inner.active = match inner.standby.take() {
            Some(relay) => Active::Relay(relay),
            None => Active::Gone,
        };
        inner.state = State::RelayActive;
        std::mem::take(&mut inner.path_wakers)
    };
    for w in wakers {
        w.wake();
    }
    // C-E 留痕：回退决策点记 Relay 条目（幂等护栏后=仅真实回退入账）——先入账后 emit
    sh.record_decision(PathKind::Relay, None, None);
    sh.emit(PathEvent::FellBack(reason));
}

/// 弃晋升：退 Frozen 回 RelayActive（active 本就是中继句柄，无需换路），唤醒挂起写。
fn unfreeze_relay(sh: &Shared) {
    let wakers = {
        let mut inner = sh.inner.lock().expect("controller inner poisoned");
        inner.state = State::RelayActive;
        std::mem::take(&mut inner.path_wakers)
    };
    for w in wakers {
        w.wake();
    }
}

impl AsyncRead for PathController {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        // 所有字段 Unpin——get_mut 后走内部路由（Arc 字段无自引用结构）
        self.get_mut().poll_read_inner(cx, buf)
    }
}

impl AsyncWrite for PathController {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.get_mut().poll_write_inner(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.get_mut().poll_flush_inner(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.get_mut().poll_shutdown_inner(cx)
    }
}

impl TransportConn for PathController {
    fn stats(&self) -> ConnStats {
        // 自计数应用字节（跨路径累计、跨路径同域——R1-F5；禁 relay 密文域 ConnStats）
        ConnStats {
            bytes_in: self.shared.bytes_in.load(Ordering::Relaxed),
            bytes_out: self.shared.bytes_out.load(Ordering::Relaxed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::punch::{decode, encode_ack, PunchAck, Wire};
    use crate::testutil::{inject_punch_socket, memory_relay_pair, prebound_punch_pair};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::time::{timeout, Instant as TokioInstant};

    /// duplex 缓冲上限：≥128KiB 防「写阻塞误判为冻结 backpressure」的测试噪声。
    const RELAY_BUF: usize = 128 * 1024;
    /// 每个异步断言的外层保险窗（防悬挂拖垮测试套件）。
    const GUARD: Duration = Duration::from_secs(10);

    /// 确定性字节图案（非随机——断言逐字节相等）。
    fn pattern(len: usize, seed: u8) -> Vec<u8> {
        (0..len)
            .map(|i| (i as u8).wrapping_mul(seed).wrapping_add(seed))
            .collect()
    }

    async fn next_event(rx: &mut UnboundedReceiver<PathEvent>, label: &str) -> PathEvent {
        timeout(GUARD, rx.recv())
            .await
            .unwrap_or_else(|_| panic!("{label}: event guard timeout"))
            .expect("{label}: event channel closed")
    }

    /// 断言在窗口内**不再**有事件到达（负向：禁多余事件）。
    async fn assert_no_event(rx: &mut UnboundedReceiver<PathEvent>, within: Duration, label: &str) {
        assert!(
            timeout(within, rx.recv()).await.is_err(),
            "{label}: unexpected extra event"
        );
    }

    struct PairHandles {
        host: Box<PathController>,
        host_rx: UnboundedReceiver<PathEvent>,
        guest: Box<PathController>,
        guest_rx: UnboundedReceiver<PathEvent>,
    }

    /// 真双 controller 对（注入预绑定打洞 socket——地址互知）。
    async fn start_pair(sid: &str, win: Windows) -> PairHandles {
        let (ra, rb) = memory_relay_pair(RELAY_BUF);
        let (sa, sb) = prebound_punch_pair();
        let sa_addr = sa.local_addr().expect("sa addr");
        let sb_addr = sb.local_addr().expect("sb addr");
        // sid 全会话共享（tag 派生域）；注册表键=sid:role 区分双端条目
        inject_punch_socket(&format!("{sid}:host"), sa);
        inject_punch_socket(&format!("{sid}:guest"), sb);
        let host_opts = PathControllerOpts {
            sid: sid.to_string(),
            role: Role::Host,
            peers: vec![sb_addr],
        };
        let guest_opts = PathControllerOpts {
            sid: sid.to_string(),
            role: Role::Guest,
            peers: vec![sa_addr],
        };
        // FPX 在 start 内同步收束——双端必须并发启动（生产=双进程并发；测试=join! 交错）
        let ((host, host_rx), (guest, guest_rx)) = tokio::join!(
            PathController::start_with_windows(ra, host_opts, win),
            PathController::start_with_windows(rb, guest_opts, win)
        );
        PairHandles {
            host,
            host_rx,
            guest,
            guest_rx,
        }
    }

    // ---------- manual peer（负向/半程用例的受控对端） ----------

    /// FPX 端间交换（manual 侧）：先写本端 39B 再读对端 39B（R3-F1 同序）→ 对端指纹。
    async fn manual_fpx(relay: &mut RelayBox, win: Windows) -> [u8; 32] {
        let id = Identity::generate().expect("manual identity");
        relay
            .write_all(&fpx_encode(&id.fingerprint()))
            .await
            .expect("manual fpx write");
        let mut frame = [0u8; FPX_FRAME_LEN];
        timeout(win.fpx * 4, relay.read_exact(&mut frame))
            .await
            .expect("manual fpx read guard")
            .expect("manual fpx read");
        fpx_decode(&frame).expect("manual fpx decode")
    }

    /// PUNCH 应答机：见 PUNCH 即回 ACK（echo=nonce），首个 PUNCH 后 100ms 宽限继续回
    /// （controller 首个 ACK 即确认——宽限覆盖重发轮），返回最后见到的 PUNCH 源地址
    /// （=controller 打洞 socket 地址，prflx 口径）。
    async fn punch_responder(
        sock: std::net::UdpSocket,
        tag: [u8; 16],
        expect_within: Duration,
    ) -> SocketAddr {
        sock.set_nonblocking(true).expect("nonblocking");
        let sock = tokio::net::UdpSocket::from_std(sock).expect("tokio socket");
        let mut buf = [0u8; 64];
        let mut last_src = None;
        let t0 = TokioInstant::now();
        loop {
            let wait = match last_src {
                // 首个 PUNCH 已回：静默窗须 ≥ race 确认后宽限 CONFIRM_GRACE(300ms)+余量——
                // 过早收工会让 manual 的 QUIC Initial 落进 controller 宽限 drain 被吞
                Some(_) => Duration::from_millis(500),
                None => expect_within.saturating_sub(t0.elapsed()),
            };
            if wait.is_zero() {
                break;
            }
            match timeout(wait, sock.recv_from(&mut buf)).await {
                Ok(Ok((n, src))) => {
                    if let Ok(Wire::Packet(p)) = decode(&buf[..n]) {
                        if p.tag == tag {
                            let ack = encode_ack(&PunchAck {
                                tag,
                                role: Role::Guest,
                                nonce: 1,
                                echo: p.nonce,
                            });
                            let _ = sock.send_to(&ack, src).await;
                            last_src = Some(src);
                        }
                    }
                }
                _ => break,
            }
        }
        last_src.expect("responder must see at least one PUNCH")
    }

    /// manual guest 行为档（负向测试的故障注入面）。
    #[derive(Clone, Copy)]
    enum ManualMode {
        /// 读 FREEZE 后回**错计数** ACK（弃晋升：计数不符）。
        AckWrong,
        /// 读 FREEZE 后不应答（弃晋升：ACK 超时；须存活超过 host 超时窗防 conn 早死）。
        AckNever,
        /// 读 FREEZE 后杀 QUIC conn（litmus P17：冻结窗口内 QUIC 死）。
        KillBeforeAck,
        /// 完整晋升→读 QUIC 侧 quic_len 字节→杀 conn（回退后中继读统一走 tail_len）。
        FullThenKill { quic_len: usize },
    }

    /// manual guest 全链脚本：FPX→打洞应答→QUIC client（独立 socket——loopback 无 NAT
    /// 语义，无映射复用需求）→accept stream 1→按档动作→尾部中继读 `tail_len` 字节。
    /// 返回（QUIC 侧读得字节, 回退后中继侧读得字节）。
    async fn manual_guest(
        relay: Box<dyn TransportConn + Send>,
        punch_sock: std::net::UdpSocket,
        tag: [u8; 16],
        win: Windows,
        mode: ManualMode,
        tail_len: usize,
    ) -> (Vec<u8>, Vec<u8>) {
        let mut relay = Box::into_pin(relay);
        let _host_fp = manual_fpx(&mut relay, win).await;
        let host_addr = punch_responder(punch_sock, tag, win.punch * 4).await;
        let id = Identity::generate().expect("manual quic identity");
        let client = std::net::UdpSocket::bind("127.0.0.1:0").expect("manual quic bind");
        let ep = endpoint_from_socket(client, false, _host_fp, &id).expect("manual endpoint");
        let conn = timeout(win.handshake * 2, async {
            ep.connect(host_addr, SERVER_NAME)
                .expect("manual connect call")
                .await
                .expect("manual handshake")
        })
        .await
        .expect("manual handshake guard");
        let q0 = accept_or_open(conn, true).await.expect("manual stream 0");
        let mut q0 = q0;
        let (cs, mut cr) = q0
            .connection()
            .accept_bi()
            .await
            .expect("manual ctrl stream");
        let mut cs = cs;

        let mut fbuf = [0u8; FRAME_LEN];
        timeout(win.handshake * 2, cr.read_exact(&mut fbuf))
            .await
            .expect("manual freeze guard")
            .expect("manual freeze read");
        let frame = decode_frame(&fbuf).expect("manual freeze frame");
        assert_eq!(frame.kind, FREEZE, "host must initiate (R2-F-R2A-2)");

        let mut quic_bytes = Vec::new();
        let mut relay_bytes = Vec::new();
        match mode {
            ManualMode::AckWrong => {
                // 回错计数：host 必弃晋升（freeze_count）
                let wrong = frame.count.wrapping_add(999);
                cs.write_all(&encode_frame(&FreezeFrame {
                    kind: FREEZE_ACK,
                    count: wrong,
                }))
                .await
                .expect("manual wrong ack");
            }
            ManualMode::AckNever => {
                // 不应答且保活超过 host 超时窗（conn 早死会伪装成 freeze_dead）
                tokio::time::sleep(win.freeze_ack * 3).await;
            }
            ManualMode::KillBeforeAck => {
                // 冻结窗口内杀 QUIC：host 控制流读必报错。
                // 只杀 QUIC 侧句柄——relay 须保活供弃晋升后的尾读
                drop(cs);
                drop(cr);
                drop(q0);
                drop(ep);
            }
            ManualMode::FullThenKill { quic_len } => {
                // drain-to-count（本套用例 host 晋升前零写 → count=0 即时满足）
                cs.write_all(&encode_frame(&FreezeFrame {
                    kind: FREEZE_ACK,
                    count: frame.count,
                }))
                .await
                .expect("manual ack");
                // KI-019 对称冻结序：guest 冻结点采 guest_seq=0（本套用例晋升前零写）→
                // FREEZE 连发 → 等 host 对称 ACK（echo=guest_seq）——缺此交换则 host
                // 帧 2 等待超时弃晋升
                let guest_seq = 0u64;
                cs.write_all(&encode_frame(&FreezeFrame {
                    kind: FREEZE,
                    count: guest_seq,
                }))
                .await
                .expect("manual symmetric freeze");
                let mut abuf = [0u8; FRAME_LEN];
                timeout(win.freeze_ack * 4, cr.read_exact(&mut abuf))
                    .await
                    .expect("manual host-ack guard")
                    .expect("manual host-ack read");
                let ack = decode_frame(&abuf).expect("manual host-ack decode");
                assert_eq!(ack.kind, FREEZE_ACK, "host must ack the guest freeze");
                assert!(
                    counts_match(guest_seq, ack.count),
                    "host echo must equal guest_seq"
                );
                if quic_len > 0 {
                    let mut b = vec![0u8; quic_len];
                    timeout(GUARD, q0.read_exact(&mut b))
                        .await
                        .expect("manual quic read guard")
                        .expect("manual quic read");
                    quic_bytes = b;
                }
                // 杀 conn：drop 全部句柄 → quinn 自动 ApplicationClose（T1 红轮实证）
                drop(cs);
                drop(cr);
                drop(q0);
                drop(ep);
            }
        }
        // 尾部：host 弃晋升/回退落地后从 relay 读（AckNever 需先过 host 超时窗——
        // manual 若早退会关 conn，host 的 freeze_ack 超时会被伪装成 freeze_dead）
        if matches!(mode, ManualMode::AckNever) {
            tokio::time::sleep(win.freeze_ack * 3).await;
        } else if tail_len > 0 {
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        if tail_len > 0 {
            let mut b = vec![0u8; tail_len];
            timeout(GUARD, relay.read_exact(&mut b))
                .await
                .expect("manual relay tail guard")
                .expect("manual relay tail read");
            relay_bytes = b;
        }
        (quic_bytes, relay_bytes)
    }

    // ---------- 前批（B 形态）具名测试 ----------

    /// T3 具名测试 1：peers 不可达（静默 socket 只吞不应）→ RelayOnly("punch")，
    /// 中继直通不中断且写路径字节零丢失；同时钉扎契约常量默认值（短窗注入不得改动它们）。
    #[tokio::test]
    async fn controller_relay_only_when_punch_never() {
        // 契约常量值钉扎（controller.rs 段矩阵逐字；from_secs 形态）
        assert_eq!(PUNCH_WINDOW, Duration::from_secs(3));
        assert_eq!(HANDSHAKE_WINDOW, Duration::from_secs(5));
        assert_eq!(FPX_DEADLINE, Duration::from_secs(12));
        assert_eq!(FREEZE_ACK_TIMEOUT, Duration::from_secs(2));
        assert_eq!(QUIC_KEEP_ALIVE, Duration::from_secs(12));
        assert_eq!(QUIC_IDLE_TIMEOUT, Duration::from_secs(30));

        let (ra, rb) = memory_relay_pair(RELAY_BUF);
        // 静默对端：真实绑定的 socket 只吞包不应答（T2 先例——排除 Candidates 误触发）
        let silent_a = std::net::UdpSocket::bind("127.0.0.1:0").expect("silent a");
        let silent_b = std::net::UdpSocket::bind("127.0.0.1:0").expect("silent b");
        let host_opts = PathControllerOpts {
            sid: "t3-relay-only-host".into(),
            role: Role::Host,
            peers: vec![silent_a.local_addr().expect("silent a addr")],
        };
        let guest_opts = PathControllerOpts {
            sid: "t3-relay-only-guest".into(),
            role: Role::Guest,
            peers: vec![silent_b.local_addr().expect("silent b addr")],
        };
        // FPX 双端并发收束（R3-F1 对称先写后读——顺序 await 会令先启方读超时）
        let ((mut host, mut host_rx), (mut guest, mut guest_rx)) = tokio::join!(
            PathController::start_with_windows(ra, host_opts, Windows::fast()),
            PathController::start_with_windows(rb, guest_opts, Windows::fast())
        );

        let ev_h = next_event(&mut host_rx, "host").await;
        assert_eq!(
            ev_h,
            PathEvent::RelayOnly("punch"),
            "punch 窗尽必须 RelayOnly"
        );
        let ev_g = next_event(&mut guest_rx, "guest").await;
        assert_eq!(ev_g, PathEvent::RelayOnly("punch"));
        assert_no_event(&mut host_rx, Duration::from_millis(200), "host").await;

        // 中继直通：FPX 前缀后应用字节零丢失
        let data = pattern(4096, 7);
        host.write_all(&data).await.expect("host relay write");
        let mut got = vec![0u8; data.len()];
        timeout(GUARD, guest.read_exact(&mut got))
            .await
            .expect("guest relay read guard")
            .expect("guest relay read");
        assert_eq!(got, data, "中继路径字节零丢失");
    }

    /// T3 具名测试 2（负向）：对端不发 FPX → RelayOnly("fpx")、punch 不启动、
    /// consumed_relay_prefix()=39（FPX 协议预算恒 39B）、中继继续可用。
    #[tokio::test]
    async fn controller_fpx_timeout_disables() {
        let (ra, rb) = memory_relay_pair(RELAY_BUF);
        let mut manual = Box::into_pin(rb);
        // manual 不做 FPX：只预排尾部读（先吞 host 的 39B FPX 帧=协议前缀，再收应用字节）
        let tail = tokio::spawn(async move {
            let mut discard = [0u8; FPX_FRAME_LEN];
            manual
                .read_exact(&mut discard)
                .await
                .expect("manual eats fpx frame");
            let mut got = vec![0u8; 64];
            manual.read_exact(&mut got).await.expect("manual app read");
            got
        });
        let host_opts = PathControllerOpts {
            sid: "t3-fpx-timeout-host".into(),
            role: Role::Host,
            peers: vec![], // FPX 失败后 punch 不启动——peers 不被消费
        };
        let (mut host, mut rx) =
            PathController::start_with_windows(ra, host_opts, Windows::fast()).await;

        let ev = next_event(&mut rx, "fpx").await;
        assert_eq!(
            ev,
            PathEvent::RelayOnly("fpx"),
            "FPX 未齐必须 RelayOnly(fpx)"
        );
        assert_eq!(host.consumed_relay_prefix(), 39, "前缀报告恒=39");
        assert_no_event(&mut rx, Duration::from_millis(300), "no punch").await;

        // 中继继续可用（零丢失）
        let data = pattern(64, 3);
        host.write_all(&data)
            .await
            .expect("relay write after fpx fail");
        let got = timeout(GUARD, tail)
            .await
            .expect("tail guard")
            .expect("tail task");
        assert_eq!(got, data);
    }

    /// T3 具名测试 7：race 通但对端握手不应答 → HANDSHAKE_WINDOW 内 FellBack("handshake")，
    /// 中继继续可用。
    #[tokio::test]
    async fn controller_handshake_timeout() {
        let (ra, rb) = memory_relay_pair(RELAY_BUF);
        let mut manual = Box::into_pin(rb);
        let responder_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("responder bind");
        let responder_addr = responder_sock.local_addr().expect("responder addr");
        let tag = demux_tag("t3-hs-timeout-host");
        let host_opts = PathControllerOpts {
            sid: "t3-hs-timeout-host".into(),
            role: Role::Host,
            peers: vec![responder_addr],
        };

        // manual：做 FPX（放行 punch）+ 回 ACK（放行 race）+ 停——不做 QUIC 握手；
        // 随后原地收尾中继读（FPX 帧已被 manual_fpx 消费，直接收应用字节）
        let manual_task = tokio::spawn(async move {
            manual_fpx(&mut manual, Windows::fast()).await;
            punch_responder(responder_sock, tag, Duration::from_secs(4)).await;
            let mut got = vec![0u8; 64];
            manual.read_exact(&mut got).await.expect("manual app read");
            got
        });
        let (mut host, mut rx) =
            PathController::start_with_windows(ra, host_opts, Windows::fast()).await;

        let ev1 = next_event(&mut rx, "confirmed").await;
        assert!(
            matches!(ev1, PathEvent::PunchConfirmed(_)),
            "race 必须先确认，got {ev1:?}"
        );
        let t0 = TokioInstant::now();
        let ev2 = next_event(&mut rx, "handshake").await;
        assert_eq!(
            ev2,
            PathEvent::FellBack("handshake"),
            "握手不应答必须 FellBack(handshake)"
        );
        assert!(
            t0.elapsed() >= Windows::fast().handshake - Duration::from_millis(150),
            "必须在握手窗满后回落，took {:?}",
            t0.elapsed()
        );
        assert!(t0.elapsed() < Duration::from_secs(3), "不得远超握手窗");

        // 中继继续可用
        let data = pattern(64, 5);
        host.write_all(&data)
            .await
            .expect("relay write after hs fail");
        let got = timeout(GUARD, manual_task)
            .await
            .expect("tail guard")
            .expect("manual task");
        assert_eq!(got, data);
    }

    /// T3 具名测试 12：中途 drop controller 无 panic/无悬挂写——drop 后对端中继侧收尾
    /// （duplex EOF），事件通道丢弃不炸（emit 尽力而为）。
    #[tokio::test]
    async fn controller_no_panic_on_drop() {
        let (ra, rb) = memory_relay_pair(RELAY_BUF);
        let mut manual = Box::into_pin(rb);
        let responder_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("responder bind");
        let responder_addr = responder_sock.local_addr().expect("responder addr");
        let tag = demux_tag("t3-drop-host");
        let host_opts = PathControllerOpts {
            sid: "t3-drop-host".into(),
            role: Role::Host,
            peers: vec![responder_addr],
        };
        let manual_task = tokio::spawn(async move {
            manual_fpx(&mut manual, Windows::fast()).await;
            let _ = punch_responder(responder_sock, tag, Duration::from_secs(4)).await;
            // 手动侧中继读到 EOF（host drop → duplex 对端关闭）= 无悬挂连接
            let mut eof_probe = [0u8; 16];
            loop {
                match manual.read(&mut eof_probe).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
            }
        });
        let (host, mut rx) =
            PathController::start_with_windows(ra, host_opts, Windows::fast()).await;
        let ev = next_event(&mut rx, "confirmed").await;
        assert!(matches!(ev, PathEvent::PunchConfirmed(_)));

        // 中途 drop：controller + 事件接收端一并弃（worker abort + frozen waker 唤醒路径）
        drop(host);
        drop(rx);
        timeout(GUARD, manual_task)
            .await
            .expect("manual task guard")
            .expect("manual task must end cleanly at relay EOF");
    }

    // ---------- 后批（晋升层）具名测试 ----------

    /// manual guest 全链测试的 host 侧装配（FPX+应答+QUIC 由 manual 任务承担）。
    async fn start_against_manual(
        sid: &str,
        win: Windows,
        mode: ManualMode,
        tail_len: usize,
    ) -> (
        Box<PathController>,
        UnboundedReceiver<PathEvent>,
        tokio::task::JoinHandle<(Vec<u8>, Vec<u8>)>,
    ) {
        let (ra, rb) = memory_relay_pair(RELAY_BUF);
        let responder_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("responder bind");
        let responder_addr = responder_sock.local_addr().expect("responder addr");
        let tag = demux_tag(sid);
        let manual_task = tokio::spawn(manual_guest(rb, responder_sock, tag, win, mode, tail_len));
        let opts = PathControllerOpts {
            sid: sid.to_string(),
            role: Role::Host,
            peers: vec![responder_addr],
        };
        let (host, rx) = PathController::start_with_windows(ra, opts, win).await;
        (host, rx, manual_task)
    }

    /// 应用读循环：读满 total 字节返回（驱动 drain-to-count 屏障的 bytes_in 推进）。
    /// 泛型面：T6 起读写并发用例经 tokio::io::split 拆半后以 ReadHalf 消费。
    async fn read_exactly<R: AsyncRead + Unpin>(mut conn: R, total: usize) -> (Vec<u8>, R) {
        let mut got = Vec::with_capacity(total);
        let mut chunk = vec![0u8; 8192];
        while got.len() < total {
            let n = timeout(GUARD, conn.read(&mut chunk))
                .await
                .expect("reader guard")
                .expect("reader io");
            assert!(n > 0, "unexpected EOF at {}", got.len());
            got.extend_from_slice(&chunk[..n]);
        }
        (got, conn)
    }

    /// T3 具名测试 3：晋升 happy path——K=65536B 写入后自动晋升，再写 M=65536B；
    /// 对端聚合读出恰 131072 字节逐字节相等（零重零失，冻结点落在写中途亦连续）。
    #[tokio::test]
    async fn controller_promotion_happy_path() {
        let PairHandles {
            mut host,
            mut host_rx,
            guest,
            mut guest_rx,
        } = start_pair("t3-happy", Windows::contract()).await;
        let total = 131072;
        let expected = pattern(total, 11);
        let reader = tokio::spawn(read_exactly(guest, total));

        let ev_c = next_event(&mut host_rx, "host confirmed").await;
        assert!(matches!(ev_c, PathEvent::PunchConfirmed(_)), "got {ev_c:?}");
        // 写 K（晋升自动发生——FREEZE 点可能在写中途，剩余经 QUIC 续走）
        host.write_all(&expected[..65536])
            .await
            .expect("host K write");
        let ev_h = next_event(&mut host_rx, "host promoted").await;
        assert!(
            matches!(ev_h, PathEvent::Promoted),
            "host must promote, got {ev_h:?}"
        );
        // 写 M（QuicActive 路由）
        host.write_all(&expected[65536..])
            .await
            .expect("host M write");

        let (got, _guest) = timeout(GUARD, reader)
            .await
            .expect("reader join guard")
            .expect("reader task");
        assert_eq!(got.len(), total);
        assert_eq!(got, expected, "131072 字节逐字节相等（零重零失）");
        let ev_g = next_event(&mut guest_rx, "guest promoted").await;
        assert!(
            matches!(ev_g, PathEvent::PunchConfirmed(_)),
            "guest first event, got {ev_g:?}"
        );
        let ev_g = next_event(&mut guest_rx, "guest promoted").await;
        assert!(
            matches!(ev_g, PathEvent::Promoted),
            "guest must promote, got {ev_g:?}"
        );
    }

    /// T3 具名测试 4：ACK 回错计数 → 弃晋升（freeze_count），中继继续。
    #[tokio::test]
    async fn controller_freeze_abort_count_mismatch() {
        let (mut host, mut rx, manual_task) = start_against_manual(
            "t3-count-mismatch-host",
            Windows::fast(),
            ManualMode::AckWrong,
            64,
        )
        .await;
        let ev1 = next_event(&mut rx, "confirmed").await;
        assert!(matches!(ev1, PathEvent::PunchConfirmed(_)));
        let ev2 = next_event(&mut rx, "freeze abort").await;
        assert_eq!(
            ev2,
            PathEvent::FellBack("freeze_count"),
            "计数不符必须弃晋升"
        );
        // 中继继续可用
        let data = pattern(64, 9);
        host.write_all(&data)
            .await
            .expect("relay write after abort");
        let (_, tail) = timeout(GUARD, manual_task)
            .await
            .expect("manual guard")
            .expect("manual task");
        assert_eq!(tail, data, "弃晋升后字节经中继零丢失");
    }

    /// T3 具名测试 5：对端不应 ACK → FREEZE_ACK_TIMEOUT 后弃晋升（freeze_ack）；
    /// Frozen 期间写阻塞（litmus P15 backpressure——200KiB 越过 duplex 缓冲，
    /// 晋升弃后才得以完成）。
    #[tokio::test]
    async fn controller_freeze_ack_timeout() {
        let (host, mut rx, manual_task) = start_against_manual(
            "t3-ack-timeout-host",
            Windows::fast(),
            ManualMode::AckNever,
            200 * 1024,
        )
        .await;
        let ev1 = next_event(&mut rx, "confirmed").await;
        assert!(matches!(ev1, PathEvent::PunchConfirmed(_)));

        let big = pattern(200 * 1024, 13);
        let big_expect = big.clone();
        let t0 = TokioInstant::now();
        let writer = tokio::spawn(async move {
            let mut h = host;
            h.write_all(&big).await.expect("frozen-blocked write");
            h
        });
        let ev2 = next_event(&mut rx, "ack timeout").await;
        assert_eq!(ev2, PathEvent::FellBack("freeze_ack"), "ACK 超时必须弃晋升");
        let _host = timeout(GUARD, writer)
            .await
            .expect("writer guard")
            .expect("writer task");
        assert!(
            t0.elapsed() >= Windows::fast().freeze_ack - Duration::from_millis(100),
            "写必须被冻结窗阻塞（P15），took {:?}",
            t0.elapsed()
        );
        let (_, tail) = timeout(GUARD, manual_task)
            .await
            .expect("manual guard")
            .expect("manual task");
        assert_eq!(tail, big_expect, "弃晋升后全部字节经中继零丢失");
    }

    /// T3 具名测试 6（litmus P17）：冻结窗口内杀 QUIC conn → 弃晋升回中继（freeze_dead）。
    #[tokio::test]
    async fn controller_freeze_quic_death() {
        let (mut host, mut rx, manual_task) = start_against_manual(
            "t3-freeze-death-host",
            Windows::fast(),
            ManualMode::KillBeforeAck,
            64,
        )
        .await;
        let ev1 = next_event(&mut rx, "confirmed").await;
        assert!(matches!(ev1, PathEvent::PunchConfirmed(_)));
        let ev2 = next_event(&mut rx, "freeze death").await;
        assert_eq!(
            ev2,
            PathEvent::FellBack("freeze_dead"),
            "冻结期 QUIC 死必须弃晋升"
        );
        // 不得到 Promoted
        assert_no_event(&mut rx, Duration::from_millis(200), "no promote").await;
        // 留在中继
        let data = pattern(64, 17);
        host.write_all(&data)
            .await
            .expect("relay write after freeze death");
        let (_, tail) = timeout(GUARD, manual_task)
            .await
            .expect("manual guard")
            .expect("manual task");
        assert_eq!(tail, data);
    }

    /// T3 具名测试 8：晋升后杀 QUIC conn → FellBack("quic_dead") + 后续字节经中继续走。
    #[tokio::test]
    async fn controller_fallback_on_quic_kill() {
        let (mut host, mut rx, manual_task) = start_against_manual(
            "t3-kill-host",
            Windows::contract(),
            ManualMode::FullThenKill { quic_len: 8192 },
            8192,
        )
        .await;
        let ev1 = next_event(&mut rx, "confirmed").await;
        assert!(matches!(ev1, PathEvent::PunchConfirmed(_)));
        let ev2 = next_event(&mut rx, "promoted").await;
        assert!(matches!(ev2, PathEvent::Promoted), "晋升必须完成");

        let quic_chunk = pattern(8192, 21);
        host.write_all(&quic_chunk).await.expect("quic write");
        let ev3 = next_event(&mut rx, "fallback").await;
        assert_eq!(ev3, PathEvent::FellBack("quic_dead"), "QUIC 死必须回退");
        // 回退后字节经中继续走
        let relay_chunk = pattern(8192, 22);
        host.write_all(&relay_chunk)
            .await
            .expect("relay write after kill");
        let (qb, tail) = timeout(GUARD, manual_task)
            .await
            .expect("manual guard")
            .expect("manual task");
        assert_eq!(qb, quic_chunk, "晋升期字节走 QUIC");
        assert_eq!(tail, relay_chunk, "回退后字节走中继");
    }

    /// T3 具名测试 9：自计数跨路径连续累计不归零，且与写入字节数恰等（R1-F5）。
    #[tokio::test]
    async fn controller_stats_cross_path() {
        let PairHandles {
            mut host,
            mut host_rx,
            guest,
            mut guest_rx,
        } = start_pair("t3-stats", Windows::contract()).await;
        let total = 3000;
        let expected = pattern(total, 5);
        let reader = tokio::spawn(read_exactly(guest, total));

        let ev_c = next_event(&mut host_rx, "host confirmed").await;
        assert!(matches!(ev_c, PathEvent::PunchConfirmed(_)), "got {ev_c:?}");
        host.write_all(&expected[..1000])
            .await
            .expect("pre-promote write");
        let s1 = host.stats();
        assert_eq!(s1.bytes_out, 1000, "写路径自计数与写入恰等");
        let ev = next_event(&mut host_rx, "promoted").await;
        assert!(matches!(ev, PathEvent::Promoted));
        host.write_all(&expected[1000..])
            .await
            .expect("post-promote write");
        let s2 = host.stats();
        assert_eq!(
            s2.bytes_out, 3000,
            "跨路径累计（中继段+QUIC 段）恰等、不归零"
        );
        assert!(s2.bytes_out > s1.bytes_out, "连续累计");

        let (got, guest) = timeout(GUARD, reader)
            .await
            .expect("reader join guard")
            .expect("reader task");
        assert_eq!(got, expected);
        let gs = guest.stats();
        assert_eq!(gs.bytes_in, 3000, "读路径自计数恰等（同域口径）");
        let _ = next_event(&mut guest_rx, "guest promoted").await;
    }

    /// T3 具名测试 10：consumed_relay_prefix 恒=39（晋升前后一致——FPX 协议预算）。
    #[tokio::test]
    async fn controller_consumed_prefix_reported() {
        // 窗档=contract（fast 的 800/300ms 真时钟在并行负载下挤爆晋升链，三次目击 flake；对齐 promotion_happy_path 稳定判例）
        let PairHandles {
            host,
            mut host_rx,
            guest,
            mut guest_rx,
        } = start_pair("t3-prefix", Windows::contract()).await;
        assert_eq!(host.consumed_relay_prefix(), 39, "FPX 收束后前缀=39");
        assert_eq!(guest.consumed_relay_prefix(), 39);
        let ev_c = next_event(&mut host_rx, "host confirmed").await;
        assert!(matches!(ev_c, PathEvent::PunchConfirmed(_)), "got {ev_c:?}");
        let _ = next_event(&mut guest_rx, "guest confirmed").await;
        let ev = next_event(&mut host_rx, "promoted").await;
        assert!(matches!(ev, PathEvent::Promoted));
        let _ = next_event(&mut guest_rx, "guest promoted").await;
        assert_eq!(host.consumed_relay_prefix(), 39, "晋升后仍=39");
        assert_eq!(guest.consumed_relay_prefix(), 39);
    }

    /// T3 具名测试 11：晋升回退背靠背×3（每轮独立会话——本单元无重试循环），
    /// 总字节恰等零重零失。
    #[tokio::test]
    async fn controller_double_switch_no_dup() {
        let mut grand_total = 0usize;
        for i in 0..3u8 {
            let sid = format!("t3-double-{i}-host");
            let (mut host, mut rx, manual_task) = start_against_manual(
                &sid,
                Windows::contract(),
                ManualMode::FullThenKill { quic_len: 4096 },
                4096,
            )
            .await;
            let ev1 = next_event(&mut rx, "confirmed").await;
            assert!(matches!(ev1, PathEvent::PunchConfirmed(_)));
            let ev2 = next_event(&mut rx, "promoted").await;
            assert!(matches!(ev2, PathEvent::Promoted));
            let quic_chunk = pattern(4096, 100 + i);
            host.write_all(&quic_chunk).await.expect("quic chunk");
            let ev3 = next_event(&mut rx, "fallback").await;
            assert_eq!(ev3, PathEvent::FellBack("quic_dead"));
            let relay_chunk = pattern(4096, 200 + i);
            host.write_all(&relay_chunk).await.expect("relay chunk");
            let (qb, tail) = timeout(GUARD, manual_task)
                .await
                .expect("manual guard")
                .expect("manual task");
            assert_eq!(qb, quic_chunk, "轮 {i}: QUIC 段");
            assert_eq!(tail, relay_chunk, "轮 {i}: 中继段");
            grand_total += qb.len() + tail.len();
        }
        assert_eq!(grand_total, 3 * 8192, "三轮总字节恰等（无重无失）");
    }

    // ---------- T5 择优评分消费（C-E 留痕态）具名测试 ----------

    /// T5 具名测试 1：decision_score 双采样齐备必经 path_score（on-path/relay 两态）；
    /// 采样缺失（任一 None）→ None——禁以缺省值虚构输入。两态差=relay 罚分（引常量）。
    #[test]
    fn controller_decision_score_wiring_calls_path_score() {
        let on = crate::score::path_score(5.54, 50.0, false);
        assert_eq!(
            decision_score(PathKind::Quic, Some(5.54), Some(50.0)),
            Some(on),
            "双采样必须产出 path_score 实值（on-path）"
        );
        let relay = crate::score::path_score(5.54, 50.0, true);
        assert_eq!(
            decision_score(PathKind::Relay, Some(5.54), Some(50.0)),
            Some(relay),
            "双采样必须产出 path_score 实值（relay）"
        );
        assert!((on / relay - 1.0 / (1.0 - crate::score::RELAY_PENALTY)).abs() < 1e-9);
        assert_eq!(decision_score(PathKind::Quic, Some(5.54), None), None);
        assert_eq!(decision_score(PathKind::Quic, None, Some(50.0)), None);
        assert_eq!(decision_score(PathKind::Relay, None, None), None);
    }

    /// T5 具名测试 2：晋升/回退决策点各留痕恰一条（顺序与路径归属正确；本单元无采样
    /// 面→inputs/score=None，切换触发条件不变——阶段3 采样接入后有实值）。
    #[tokio::test]
    async fn controller_decision_log_records_promote_and_fallback() {
        // FullThenKill+tail_len=0：manual 读走 QUIC 段后杀 conn 触发回退，尾部无读
        let (mut host, mut rx, manual_task) = start_against_manual(
            "t5-decision-log-host",
            Windows::contract(),
            ManualMode::FullThenKill { quic_len: 4096 },
            0,
        )
        .await;
        let ev1 = next_event(&mut rx, "confirmed").await;
        assert!(matches!(ev1, PathEvent::PunchConfirmed(_)));
        assert!(host.decision_log().is_empty(), "晋升前决策日志必须为空");
        let ev2 = next_event(&mut rx, "promoted").await;
        assert!(matches!(ev2, PathEvent::Promoted));
        assert_eq!(
            host.decision_log(),
            vec![DecisionScore {
                path: PathKind::Quic,
                throughput_mbps: None,
                rtt_ms: None,
                score: None,
            }],
            "晋升决策点必须留痕 QUIC 条目"
        );
        host.write_all(&pattern(4096, 31))
            .await
            .expect("quic write");
        let ev3 = next_event(&mut rx, "fallback").await;
        assert_eq!(ev3, PathEvent::FellBack("quic_dead"));
        assert_eq!(
            host.decision_log(),
            vec![
                DecisionScore {
                    path: PathKind::Quic,
                    throughput_mbps: None,
                    rtt_ms: None,
                    score: None
                },
                DecisionScore {
                    path: PathKind::Relay,
                    throughput_mbps: None,
                    rtt_ms: None,
                    score: None
                },
            ],
            "回退决策点必须留痕 Relay 条目（晋升在前）"
        );
        // manual 收尾（已无尾读，仅回收任务证实无悬挂）
        timeout(GUARD, manual_task)
            .await
            .expect("manual guard")
            .expect("manual task");
    }

    // ---------- T6 KI-019 guest 对称冻结具名测试 ----------

    /// T6 manual guest（对称协议确定性档）：FPX→延迟放行 punch（host 主流程先把 A 段
    /// 写完，冻结点 last_seq=|A| 确定性）→QUIC→relay drain 恰 count（读 A 段）→relay
    /// 写 B 段（guest_seq 域）→ACK(echo)+FREEZE(|B|)（双向语义复用，无新帧型）→
    /// 等 host 对称 ACK→晋升后 QUIC 读 C 段。断言内嵌：A/B/C 图案逐字节。
    /// 旧协议 host 不回第二帧——host ACK 守护超时即对称语义缺失的 RED 点。
    #[allow(clippy::too_many_arguments)]
    async fn manual_guest_symmetric(
        relay: Box<dyn TransportConn + Send>,
        punch_sock: std::net::UdpSocket,
        tag: [u8; 16],
        win: Windows,
        seg_a: Vec<u8>,
        seg_b: Vec<u8>,
        seg_c: Vec<u8>,
    ) {
        let mut relay = Box::into_pin(relay);
        let _host_fp = manual_fpx(&mut relay, win).await;
        // 延迟放行：punch 确认前 host 写侧必已落定 A 段（写完成先于 host 冻结点）
        tokio::time::sleep(Duration::from_millis(150)).await;
        let host_addr = punch_responder(punch_sock, tag, win.punch * 4).await;
        let id = Identity::generate().expect("manual identity");
        let client = std::net::UdpSocket::bind("127.0.0.1:0").expect("manual quic bind");
        let ep = endpoint_from_socket(client, false, _host_fp, &id).expect("manual endpoint");
        let conn = timeout(win.handshake * 2, async {
            ep.connect(host_addr, SERVER_NAME)
                .expect("manual connect call")
                .await
                .expect("manual handshake")
        })
        .await
        .expect("manual handshake guard");
        let mut q0 = accept_or_open(conn.clone(), true)
            .await
            .expect("manual stream 0");
        let (cs, mut cr) = conn.accept_bi().await.expect("manual ctrl stream");
        let mut cs = cs;

        let mut fbuf = [0u8; FRAME_LEN];
        timeout(win.handshake * 2, cr.read_exact(&mut fbuf))
            .await
            .expect("manual freeze guard")
            .expect("manual freeze read");
        let frame = decode_frame(&fbuf).expect("manual freeze decode");
        assert_eq!(frame.kind, FREEZE, "host must initiate (R2-F-R2A-2)");
        assert_eq!(
            frame.count,
            seg_a.len() as u64,
            "延迟放行保证 last_seq=|A|（确定性冻结点）"
        );
        // guest drain-to-count 屏障（既有形态）：从 relay 恰读 A 段并逐字节比对
        let mut got_a = vec![0u8; seg_a.len()];
        timeout(GUARD, relay.read_exact(&mut got_a))
            .await
            .expect("manual drain guard")
            .expect("manual drain read");
        assert_eq!(got_a, seg_a, "relay 前缀（A 段）逐字节");

        // 窗口写：B 段入 relay（guest_seq 域，转 relay 路径）——写毕才发对称冻结
        relay.write_all(&seg_b).await.expect("manual B relay write");
        cs.write_all(&encode_frame(&FreezeFrame {
            kind: FREEZE_ACK,
            count: frame.count,
        }))
        .await
        .expect("manual ack");
        cs.write_all(&encode_frame(&FreezeFrame {
            kind: FREEZE,
            count: seg_b.len() as u64,
        }))
        .await
        .expect("manual symmetric freeze");

        // 等 host 对称 ACK（echo=guest_seq）——单侧冻结晋升序无此帧，此读即 RED 判据
        let mut abuf = [0u8; FRAME_LEN];
        timeout(win.freeze_ack * 4, cr.read_exact(&mut abuf))
            .await
            .expect("manual host-ack guard")
            .expect("manual host-ack read");
        let ack = decode_frame(&abuf).expect("manual host-ack decode");
        assert_eq!(ack.kind, FREEZE_ACK, "host must ack the guest freeze");
        assert!(
            counts_match(seg_b.len() as u64, ack.count),
            "host echo must equal guest_seq"
        );

        // 晋升后 C 段走 QUIC——guest 读序：relay A 段 → QUIC C 段（relay 前缀后无乱序）
        let mut got_c = vec![0u8; seg_c.len()];
        timeout(GUARD, q0.read_exact(&mut got_c))
            .await
            .expect("manual quic-c guard")
            .expect("manual quic-c read");
        assert_eq!(got_c, seg_c, "晋升后 QUIC 段无乱序");
    }

    /// T6 具名测试（①确定性档）：host 写 A 段→冻结→guest 写 B 段（relay 域）→对称
    /// 晋升→host 写 C 段（QUIC 域）→断言 A|B|C 序恒成立：host 侧 B 段经 drain 屏障
    /// 无丢失读出、guest 侧 relay A 前缀后 QUIC C 段无乱序。双向 FREEZE/ACK 复用，
    /// 零新帧型零帧长变更。
    #[tokio::test]
    async fn controller_symmetric_freeze_guest_relay_prefix_order() {
        let (ra, rb) = memory_relay_pair(RELAY_BUF);
        let responder_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("responder bind");
        let responder_addr = responder_sock.local_addr().expect("responder addr");
        let tag = demux_tag("t6-sym-order-host");
        let seg_a = pattern(4096, 11);
        let seg_b = pattern(4096, 29);
        let seg_c = pattern(4096, 13);
        let manual = tokio::spawn(manual_guest_symmetric(
            rb,
            responder_sock,
            tag,
            Windows::contract(),
            seg_a.clone(),
            seg_b.clone(),
            seg_c.clone(),
        ));
        let opts = PathControllerOpts {
            sid: "t6-sym-order-host".into(),
            role: Role::Host,
            peers: vec![responder_addr],
        };
        let (mut host, mut rx) =
            PathController::start_with_windows(ra, opts, Windows::contract()).await;

        // A 段先于晋升落定（manual 延迟放行 punch——写完成先于冻结点）
        host.write_all(&seg_a).await.expect("host A write");
        let ev1 = next_event(&mut rx, "confirmed").await;
        assert!(matches!(ev1, PathEvent::PunchConfirmed(_)), "got {ev1:?}");

        // host 读侧并发：对称 drain 屏障的 bytes_in 推进面（读 B 段=guest relay 前缀）
        let b_len = seg_b.len();
        let reader = tokio::spawn(async move {
            let mut got = vec![0u8; b_len];
            timeout(GUARD, host.read_exact(&mut got))
                .await
                .expect("host reader guard")
                .expect("host reader io");
            (got, host)
        });

        let ev2 = next_event(&mut rx, "promoted").await;
        assert!(
            matches!(ev2, PathEvent::Promoted),
            "对称晋升必须完成, got {ev2:?}"
        );
        let (got_b, mut host) = timeout(GUARD, reader)
            .await
            .expect("reader join guard")
            .expect("reader task");
        assert_eq!(got_b, seg_b, "guest relay 前缀（B 段）无丢失无乱序");

        // 晋升后 C 段走 QUIC 路由，guest 侧断言 relay 前缀后无乱序
        host.write_all(&seg_c).await.expect("host C write");
        timeout(GUARD, manual)
            .await
            .expect("manual guard")
            .expect("manual task ok");
        // 收尾：manual drop quinn 句柄 → host 死亡监视必发且仅发 quic_dead——
        // 中途弃晋升类事件（freeze_ack/freeze_count/relay_dead）出现即对称语义破坏
        let ev3 = next_event(&mut rx, "teardown").await;
        assert!(
            matches!(ev3, PathEvent::FellBack("quic_dead")),
            "manual 收尾后唯一允许的回落=quic_dead, got {ev3:?}"
        );
    }

    /// T6 具名测试（①不变量档·真双 controller）：晋升窗口内 guest 写不被丢且 drain 后
    /// 字序一致。guest 写 B1→B2 与其冻结点竞速——两种落点（冻结前 relay 域/冻结后
    /// backpressure 托至晋升释放 QUIC 域）下 host 读序都必须恒 b1||b2（relay 前缀后
    /// 无乱序）。A|C 跨 relay→QUIC 的字序断言由 manual 确定性用例承担。
    /// IO 起点=双端 PunchConfirmed、仅保留必要并发（writer+reader）：UDP 阶段（race/
    /// handshake）下叠加多余 IO 会触发环境层 UDP 吞包（火绒/Windows，RED 逐 bisect 实证）。
    #[tokio::test]
    async fn controller_symmetric_freeze_pair_guest_write_no_loss() {
        let PairHandles {
            host,
            mut host_rx,
            guest,
            mut guest_rx,
        } = start_pair("t6-sym-pair", Windows::contract()).await;
        let ev_h = next_event(&mut host_rx, "host confirmed").await;
        assert!(matches!(ev_h, PathEvent::PunchConfirmed(_)), "got {ev_h:?}");
        let ev_g = next_event(&mut guest_rx, "guest confirmed").await;
        assert!(matches!(ev_g, PathEvent::PunchConfirmed(_)), "got {ev_g:?}");

        let seg_b1 = pattern(4096, 29);
        let seg_b2 = pattern(4096, 31);

        let (guest_r, guest_w) = tokio::io::split(guest);
        let (host_r, _host_w) = tokio::io::split(host);

        let b1 = seg_b1.clone();
        let b2 = seg_b2.clone();
        let guest_writer = tokio::spawn(async move {
            let mut w = guest_w;
            w.write_all(&b1).await.expect("guest b1 write");
            w.write_all(&b2).await.expect("guest b2 write");
            w // 返还写半：split 半的 drop=底层流关闭（worker.abort），禁在测试中途丢半
        });
        let host_reader = tokio::spawn(read_exactly(host_r, seg_b1.len() + seg_b2.len()));

        let (got_b, _) = timeout(GUARD, host_reader)
            .await
            .expect("host reader join guard")
            .expect("host reader task");
        let mut expect_b = seg_b1.clone();
        expect_b.extend_from_slice(&seg_b2);
        assert_eq!(
            got_b, expect_b,
            "guest 窗口写 B1|B2 序恒成立（relay 前缀后无乱序）"
        );
        let _ = timeout(GUARD, guest_writer)
            .await
            .expect("guest writer join guard")
            .expect("guest writer task");

        // 双端必须都 Promoted 且无回退（对称晋升完成，弃晋升=对称语义破坏）
        let ev_hp = next_event(&mut host_rx, "host promoted").await;
        assert!(
            matches!(ev_hp, PathEvent::Promoted),
            "host must promote, got {ev_hp:?}"
        );
        loop {
            let ev_g = next_event(&mut guest_rx, "guest events").await;
            if matches!(ev_g, PathEvent::Promoted) {
                break;
            }
            assert!(
                matches!(ev_g, PathEvent::PunchConfirmed(_)),
                "guest unexpected event, got {ev_g:?}"
            );
        }
        assert_no_event(&mut host_rx, Duration::from_millis(300), "host").await;
        assert_no_event(&mut guest_rx, Duration::from_millis(300), "guest").await;
        let _ = (guest_r, _host_w);
    }

    // ---------- T6 FPX 时序窗（C6）具名测试 ----------

    /// T6 具名测试：FPX 读窗必须覆盖 host 最坏到达时序（C6 时序分解=3s race +
    /// N×1s STUN + 3s 候选窗 + RTT ≈ 8s+RTT，N=offer 下发 stun_servers 数）。
    /// RTT 取 250ms 保守值（LAN 场景上界），12s ≈ 8s+RTT 的 ~1.5× 裕度。用常量
    /// 算术断言形态（无 IO 面，免虚拟时钟）；落点 controller.rs tests——本 crate
    /// 即 `-p aerofold-transport-quic` 验证面（strict_direct 消费点属 aerofold-core，
    /// 不在 -p 覆盖内）。
    #[test]
    fn fpx_deadline_covers_host_worst_case() {
        // guest 读窗 > host 最坏到达 8s+RTT（RTT=250ms 保守值，见上方分解）
        assert!(
            FPX_DEADLINE > Duration::from_secs(8) + Duration::from_millis(250),
            "FPX_DEADLINE={FPX_DEADLINE:?} 必须覆盖 host 最坏到达 8s+250ms（C6）"
        );
        // 分辨力锚：8s 整下界——旧值 5s 未达必红（TDD 先红实证），现值 12s 过
        assert!(FPX_DEADLINE > Duration::from_secs(8));
    }
}
