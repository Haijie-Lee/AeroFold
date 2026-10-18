//! 接收应答引擎组装核（U-R-02 T1，plan C-2）：guest 侧 answer 触发 → relay 控制
//! 信道（guest 连接）→ strict 七步流（Role::Guest，U-C-04 host 流的对偶）→ QuicConn
//! 进 `aerofold_recv::run_recv` → RecvEvent 桥回（`recv-event`）；非严格 = relay 流
//! 直进 run_recv。
//!
//! AN-05 T5（CTR-N8）：自壳物理迁入 aerofold-core；app 壳一件（default_recv_root：
//! env/settings 读）留壳侧 shim，经 glob 再出口保活既有路径。
//!
//! 壳/核边界（GC3，send_engine 同判例）：本模块 = 纯组装——HELLO/BITMAP/CHUNK/ACK/
//! VERIFY 全环逻辑在引擎内核（crates/aerofold-recv session.rs），strict 打洞逻辑全在
//! strict_direct 七步流（generate_candidates/report_candidates 复用其 pub(crate) 面，
//! 经 [`crate::strict_direct::decide_connect_with_sock`] 同链消费，壳内零协议复刻）。
//! 实现形态裁定（send_engine 同款，任务指令要求 doc 注明）：
//! 1. 取消表 = 全局 `Mutex<HashMap>` 静态表而非 tauri State：`answer_status`/
//!    `cancel_answer` 必须可无宿主句柄调用（T3 触发闸幂等闸 + 单测直调），临界区
//!    全内存表操作无 await，std Mutex 足矣。
//! 2. connect_first_available / strict_cmd_error 与 send_engine 同形复制而非去重：
//!    触碰面纪律（U-R-02 T1 白名单不含 send_engine.rs），禁为去重越面改动；两份
//!    各自的单测锚定，语义漂移由测试互证暴露。

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll};

use crate::bridge::EventBridge;
use aerofold_recv::{run_recv, RecvConfig, RecvError, RecvEvent, RecvEventSink, RecvReport};
use aerofold_transport::ConnectOpts;
use aerofold_transport_quic::conn::QuicConn;
use aerofold_transport_quic::controller::PUNCH_WINDOW;
use aerofold_transport_quic::punch::{demux_tag, Role};
use aerofold_transport_relay::{connect_with_params, Params, RelayConn};
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::oneshot;

use crate::commands::{identity_or_missing, CmdError, DirFn};
use crate::strict_direct::{self, Decision, StrictOpts};

/// 事件名常量（C-2 单源）：前端 `listen("recv-event")` 同名。
pub const RECV_EVENT: &str = "recv-event";

// ---- C-2 事件载荷映射（RecvSafePayload，G4 口径） ----

/// RecvEvent → 前端安全 JSON（C-2/F8 映射表逐字；G4 脱敏口径）。变体字段集 = F8 表
/// 全集，禁随意扩散：载荷永不含完整 session_id / ticket / 绝对路径（回归面 =
/// `safe_payload_never_leaks_secrets`）；`type` 值为小写连字符事件名。
#[derive(Serialize, Clone, Debug)]
#[serde(tag = "type")]
pub enum RecvSafePayload {
    /// SessionStarted → "session-started"（F8 第一行）。
    #[serde(rename = "session-started")]
    SessionStarted { files: usize, total_bytes: u64 },
    /// FileProgress → "file-progress"（F8 第二行）。
    #[serde(rename = "file-progress")]
    FileProgress {
        file_id: u8,
        acked_in_file: u64,
        total_in_file: u64,
    },
    /// FileVerified → "file-verified"（F8 第三行）。
    #[serde(rename = "file-verified")]
    FileVerified { file_id: u8 },
    /// ProtocolNote → "protocol-note"（F8 第四行；引擎注记为 &'static str 静态描述串，
    /// 无路径/身份面）。
    #[serde(rename = "protocol-note")]
    ProtocolNote { note: String },
    /// SessionDone → "session-done"（F8 第五行）。
    #[serde(rename = "session-done")]
    SessionDone {
        files_verified: usize,
        bytes_total: u64,
    },
    /// run_recv Ok 终态（result:"ok"，字段与 RecvReport 对账面同源）。
    #[serde(rename = "recv-report")]
    ReportOk {
        result: &'static str,
        files_verified: usize,
        bytes_total: u64,
    },
    /// run_recv Err 终态（G4：error_code 只给变体名，禁 io/sqlite 错误全文——错误
    /// 文案可含绝对路径；file_id 等载荷细节一并不出）。
    #[serde(rename = "recv-report")]
    ReportErr {
        result: &'static str,
        error_code: String,
    },
    /// path-established 观测帧（K4 逐字；GC1 七键闭集，send_engine SafePayload 同形
    /// 镜像）：direct 臂 metrics 双值必在、relay 臂双 null；reason 仅 relay 臂可带
    /// 变体名（G4：无 sid/无路径/无 io 全文——构造点只有下方 K5 helper）。
    #[serde(rename = "path-established")]
    PathEstablished {
        path: &'static str,
        outcome: &'static str,
        punch_ms: Option<u64>,
        fpx_ms: Option<u64>,
        punch_timeouts: u64,
        reason: Option<String>,
    },
}

impl From<RecvEvent> for RecvSafePayload {
    fn from(ev: RecvEvent) -> Self {
        // F8 映射表逐字：五行一一对应，字段名原样（serde snake_case 零改写）
        match ev {
            RecvEvent::SessionStarted { files, total_bytes } => {
                Self::SessionStarted { files, total_bytes }
            }
            RecvEvent::FileProgress {
                file_id,
                acked_in_file,
                total_in_file,
            } => Self::FileProgress {
                file_id,
                acked_in_file,
                total_in_file,
            },
            RecvEvent::FileVerified { file_id } => Self::FileVerified { file_id },
            RecvEvent::ProtocolNote(note) => Self::ProtocolNote {
                note: note.to_string(),
            },
            RecvEvent::SessionDone {
                files_verified,
                bytes_total,
            } => Self::SessionDone {
                files_verified,
                bytes_total,
            },
        }
    }
}

/// RecvError → 变体名（C-2/G4 唯一出口）：只取名不取 Display——Io 的 Display 内嵌
/// io 全文（可含绝对路径），结构性堵死泄露面。全变体穷尽（新增变体漏臂即编译错）。
fn recv_error_code(e: &RecvError) -> &'static str {
    match e {
        RecvError::Io(_) => "Io",
        RecvError::Protocol(_) => "Protocol",
        RecvError::Timeout(_) => "Timeout",
        RecvError::VerifyFailed { .. } => "VerifyFailed",
        RecvError::StoreError(_) => "StoreError",
        RecvError::StateCorrupt(_) => "StateCorrupt",
    }
}

/// run_recv 终态 → recv-report 载荷（Ok/Err 非取消的终态 emit，C-2）。
fn report_payload(r: Result<RecvReport, RecvError>) -> RecvSafePayload {
    match r {
        Ok(rep) => RecvSafePayload::ReportOk {
            result: "ok",
            files_verified: rep.files_verified,
            bytes_total: rep.bytes_total,
        },
        Err(e) => RecvSafePayload::ReportErr {
            result: "error",
            error_code: recv_error_code(&e).to_string(),
        },
    }
}

// ---- K5 path-established 构造 helper（send_engine 同款镜像；punch_timeouts 由
// helper 内部读 strict_direct::punch_timeout_count 全局——GC5 单源） ----

/// ①Direct 臂观测帧（K5 逐字签名，返回 RecvSafePayload）：path="direct"，
/// metrics = DirectInfo 双值。
fn path_established_direct(info: &strict_direct::DirectInfo) -> RecvSafePayload {
    RecvSafePayload::PathEstablished {
        path: "direct",
        outcome: info.outcome,
        punch_ms: Some(info.punch_ms),
        fpx_ms: Some(info.fpx_ms),
        punch_timeouts: strict_direct::punch_timeout_count(),
        reason: None,
    }
}

/// ②③relay 臂观测帧（K5 逐字签名）：metrics 双 null；reason = 臂形叙事变体。
fn path_established_relay(reason: Option<&str>) -> RecvSafePayload {
    RecvSafePayload::PathEstablished {
        path: "relay",
        outcome: "none",
        punch_ms: None,
        fpx_ms: None,
        punch_timeouts: strict_direct::punch_timeout_count(),
        reason: reason.map(|s| s.to_string()),
    }
}

// ---- C-2 事件桥（RecvBridgeSink） ----

/// 引擎事件 → 宿主桥 emit（C-2）。`RecvEventSink::on_event(&mut self)` 直调安全性：
/// run_recv 单任务 select! 形态（session.rs 并发裁定），emit 非阻塞直调成立
/// （send_engine BridgeSink 判例 2 同款）。
pub struct RecvBridgeSink {
    bridge: Arc<dyn EventBridge>,
}

impl RecvEventSink for RecvBridgeSink {
    fn on_event(&mut self, ev: RecvEvent) {
        // emit 失败吞（通知语义禁拖慢接收环，send_engine 判例同款）；序列化失败同吞
        if let Ok(v) = serde_json::to_value(RecvSafePayload::from(ev)) {
            self.bridge.emit(RECV_EVENT, v);
        }
    }
}

// ---- C-2 取消表 + 状态面（send_engine 同款对偶） ----

/// 运行中接收会话的取消句柄（send_engine SendHandle 对偶）。
pub struct RecvHandle {
    cancel: oneshot::Sender<()>,
    session_short: String,
}

/// 全局取消表：key = session_short（实现形态裁定见模块 doc 第 1 条）。
fn answers() -> &'static Mutex<HashMap<String, RecvHandle>> {
    static ANSWERS: OnceLock<Mutex<HashMap<String, RecvHandle>>> = OnceLock::new();
    ANSWERS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 终态记录（answer_status "done" 判据）：run_recv 终局或取消落地后自运行表迁入。
/// 进程内生命周期；重复 start 同键先清位，集合规模以活跃会话数为上界。
fn done_answers() -> &'static Mutex<HashSet<String>> {
    static DONE: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    DONE.get_or_init(|| Mutex::new(HashSet::new()))
}

/// G4 短号（%.8s 纪律单源）：session_id 前 8 字符（send_engine 同式）；统一应答器
/// 计数表键同源消费（PC-02 C4B——aerofold_checkup::probe_counts 对账面）。壳
/// probe_counts 命令跨 crate 消费（AN-05 T5 升 pub）。
pub fn short_id(session_id: &str) -> String {
    session_id.chars().take(8).collect()
}

/// 终态落账（spawn 终态臂用）：迁出运行表（连带 drop 未触发的 cancel 发送端，对端
/// select 臂感知断开）→ 记入终态集。幂等（cancel_answer 可能已先迁）。
fn mark_done(session_short: &str) {
    answers().lock().unwrap().remove(session_short);
    done_answers()
        .lock()
        .unwrap()
        .insert(session_short.to_string());
}

/// 取消（C-2/F9）：对运行中会话发 oneshot 信号——引擎 spawn 的 sig 臂胜出即 drop
/// run_recv future = abandoned（位图/.part 保留，恢复语义在引擎侧）；随即迁移终态集，
/// answer_status 落 "done"。返回是否确有会话被取消（幂等：无在册表项返 false）。
pub fn cancel_answer(session_id: &str) -> bool {
    let short = short_id(session_id);
    let Some(handle) = answers().lock().unwrap().remove(&short) else {
        return false;
    };
    // 对端可能已随终态退出（receiver 已 drop）→ Err 属正常，吞
    let _ = handle.cancel.send(());
    done_answers().lock().unwrap().insert(handle.session_short);
    true
}

/// 状态查询：running = 运行表在册；done = 终态集在册；否则 idle。运行表优先——
/// 重启同键会话时 done 旧位不影响新 running 判定（T3 触发闸消费）。
pub fn answer_status(session_id: &str) -> &'static str {
    let short = short_id(session_id);
    if answers().lock().unwrap().contains_key(&short) {
        "running"
    } else if done_answers().lock().unwrap().contains(&short) {
        "done"
    } else {
        "idle"
    }
}

/// 活跃接收会话数（AN-06 T3/裁定 A+B/CTR-A4）：运行表长度纯读——FGS 停侧双计数
/// 之二（**接收侧纳入键控**，B 形裁定：answer 会话同样挂 FGS 保活）。零平台符号；
/// R-A8 单测含取消/重复启动边路。
pub fn active_answer_count() -> usize {
    answers().lock().unwrap().len()
}

// ---- T4 引擎层互证测试钩子（U-R-02 T4；形态报备见 doc） ----

/// 以 [`answer_start`] 同款注册形态（先在册后可取消）置入「运行中」会话：oneshot 发送
/// 端入取消表、接收端交调用方。存在缘由 = 宿主件豁免（U-C-04 判例——answer_start
/// 壳需真事件桥 emit，tests/answer_interop.rs 不穿命令壳）下 cancel 表生命周期的
/// 引擎层等价入口；`#[doc(hidden)]` 禁生产消费（生产注册位 = answer_start 内，行为由
/// T6 live_smoke 背书）。
#[doc(hidden)]
pub fn test_register_session(session_id: &str) -> oneshot::Receiver<()> {
    let short = short_id(session_id);
    let (tx, rx) = oneshot::channel::<()>();
    answers().lock().unwrap().insert(
        short.clone(),
        RecvHandle {
            cancel: tx,
            session_short: short,
        },
    );
    rx
}

// ---- C-2 数据面连接二型归一（send_engine SendConn 对偶） ----

/// run_recv 泛型面要求单一具体类型，answer 两分支的产物（RelayConn / QuicConn）经
/// 此枚举统一进 spawn。逐臂代理 AsyncRead/AsyncWrite，两型均 Unpin + Send（RelayConn
/// 具体类型面已证 / QuicConn Unpin 已证——send_engine SendConn 同判）；枚举仅承载，
/// 零协议逻辑（GC3）。
/// T3 fix F1（Ruling-7）：Relay 槽统一为 PrefixedConn<RelayConn> 形——探针回放载体
/// （RelayReplay 产物）与裸回交归一装配（空前缀层逐字节透明透传，GC-A 等价）。
enum RecvConn {
    Relay(strict_direct::PrefixedConn<RelayConn>),
    Quic(QuicConn),
}

impl AsyncRead for RecvConn {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            // 全字段 Unpin——get_mut 后 Pin::new 直通（send_engine 同判例）
            RecvConn::Relay(c) => Pin::new(c).poll_read(cx, buf),
            RecvConn::Quic(c) => Pin::new(c).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for RecvConn {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            RecvConn::Relay(c) => Pin::new(c).poll_write(cx, buf),
            RecvConn::Quic(c) => Pin::new(c).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            RecvConn::Relay(c) => Pin::new(c).poll_flush(cx),
            RecvConn::Quic(c) => Pin::new(c).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            RecvConn::Relay(c) => Pin::new(c).poll_shutdown(cx),
            RecvConn::Quic(c) => Pin::new(c).poll_shutdown(cx),
        }
    }
}

/// StrictDirectError → CmdError（三分类码原样出壳；send_engine 同形复制，缘由见
/// 模块 doc 裁定 2）：code = FR-10.9 三分类码原样（禁本地改写），hint 并入 message，
/// detail 载机器可读源错（strict_direct 侧已守 G4）。
fn strict_cmd_error(e: strict_direct::StrictDirectError) -> CmdError {
    CmdError {
        code: e.code.to_string(),
        message: format!("{}：{}", e.detail, e.hint),
        retry_after_seconds: None, // C-3 批 0 T2：字面构造点补齐（strict 三分类无 429 面）
    }
}

/// relay 建连（send_engine 同形复制，缘由见模块 doc 裁定 2）：relay_urls 逐个尝试，
/// 全败返错（尾错为准，供排障）。Err 用 String 而非 TransportError：调用方
/// （answer_start）只透传无分支消费点。
async fn connect_first_available(
    relay_urls: &[String],
    ticket: &str,
    rate_hint: Option<u16>,
) -> Result<RelayConn, String> {
    let mut last_err = String::new();
    for url in relay_urls {
        let opts = ConnectOpts {
            url: url.clone(),
            ticket: ticket.to_string(),
            hint_mbps: rate_hint,
            resolve: None,
        };
        match connect_with_params(opts, Params::default()).await {
            Ok(c) => return Ok(c),
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(format!(
        "relay connect failed on all {} endpoints: {last_err}",
        relay_urls.len()
    ))
}

/// F-I1（终审收口 2026-10-17）：relay 建连全败 → 发送端同码专用映射（send_engine.rs:494
/// 同码同语义，契约 C-B「relay 建连失败」面）——前端 AwaitingConsentDialog 按此码判
/// 自动重试，恒 internal 使重试判腿死路（T5 判腿不可达根因）。命名函数供直测
///（manifest_err_mapper 判例同款）；strict 臂内其余错误映射一律不动。
fn relay_connect_err(e: String) -> CmdError {
    CmdError::coded("RELAY_CONNECT_FAILED", e)
}

// ---- C-2 组装入口 + recv_root 三分支派生 ----

/// 组装接收应答会话（C-2 逐字流程）：建连（strict 分支位）→ spawn select! 全环。
/// 纯组装（GC3）：协议环全在 run_recv 内核 + strict 七步流全在 strict_direct。
/// strict=true 链：relay 控制信道（guest 连接）→ [`strict_direct::decide_connect_with_sock`]
/// （七步流内复用 generate_candidates+report_candidates 的 pub(crate) 面——候选生成/
/// 上报/本会话候选 drain/punch race/FPX 镜像/endpoint is_server=false 全在七步流内，
/// sock_override=None = 生产自绑路径逐字）→ QuicConn；strict=false：relay 流直接进
/// run_recv（RelayConn Unpin 判例）。
#[allow(clippy::too_many_arguments)] // C-2 命令面 answer_start 参数逐字 + T4 F 增 prefer_direct，禁为 lint 凑结构体改签名
pub async fn answer_start(
    bridge: Arc<dyn EventBridge>,
    dir_of: DirFn,
    session_id: String,
    ticket: String,
    relay_urls: Vec<String>,
    sid: String,
    rate_hint: Option<u16>,
    strict: bool,
    // T4 F（裁定 2 同链透传）：C2 表第二输入——strict=true 时不参与解析（FR-8.8 忽略）
    prefer_direct: bool,
    stun_servers: Vec<String>,
    recv_root: PathBuf,
) -> Result<(), CmdError> {
    // 防重入（send_engine 同款）：同会话运行中再 answer = 双引擎共写同一接收根目录
    let short = short_id(&session_id);
    if answers().lock().unwrap().contains_key(&short) {
        return Err(CmdError::internal(
            "answer already running for this session",
        ));
    }

    // 统一应答器（PC-02 C4B 裁定一）：单 socket 自绑 0.0.0.0:0 同口分诊——punch
    // 29B/37B 探测帧（tag 匹配）→ 1:1 回显（Layer B 面，原 probe_responder 职责
    // 收编退役）；QUIC 包 → quinn endpoint（Layer C 面）。probe_port 公告位即此口
    // （C1 schema 零变）。身份由会话 tag 派生（demux_tag(&sid)——与发起侧
    // CheckupOptions.session_tag 同源同值，零新授权零 HTTP）。strict 链前起跑；
    // 绑定/派生失败降级 None——辅助面禁拖垮 answer 会话；终局由下方 spawn 任务
    // shutdown + Drop 兜底
    let bound = std::net::UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, 0)).ok();
    // C10 公告口捕获：port 于 bind 时钉死，spawn 前 local_addr 读出即应答口——
    // spawn 按值消费 socket 不回传口，brief 锚定调用侧捕获而非重新 bind 探测。
    // 时序安全 = candidates POST（run_strict 步②尾）恒后于本捕获（spawn 在 strict
    // 链前）。None = 候选载荷不带 probe_port 键（缺席语义，C1 契约 0=缺席）
    let probe_port = bound
        .as_ref()
        .and_then(|s| s.local_addr().ok())
        .map(|a| a.port());
    let checkup = bound.map(|sock| {
        aerofold_checkup::UnifiedResponder::spawn(sock, demux_tag(&sid), short.clone())
    });

    // K5 映射租约（T2 fix-1）：随 Decision::Direct 出壳，与此会话 spawn 闭包同存亡
    //——收尾点显式 release（下方闭包收口行），Drop 仅异常退出兜底；Relay 腿恒 None
    //（prefer 回退时租约已随 run_strict Err 路径 Drop 兜底删除）
    let mut portmap_lease: Option<Box<crate::portmap::PortmapLease>> = None;
    let conn: RecvConn = if strict || prefer_direct {
        // relay 控制信道（guest 连接——七步流经 &mut 借用消费，直连确立后调用方 drop
        // 关闭；Prefer 档闭集内失败句柄原样回交）。建连全败走 relay_connect_err 专用码
        //（F-I1：strict/非 strict 两臂同语义，前端按码判自动重试）
        let relay_conn = connect_first_available(&relay_urls, &ticket, rate_hint)
            .await
            .map_err(relay_connect_err)?;
        // AN-10 T2：dir 先绑——基址与 token 同源身份目录（生效基址单源，override 感知）
        let dir = dir_of()?;
        let opts = StrictOpts {
            session_id: session_id.clone(),
            // relay 会话 id（punch tag 派生域 = demux_tag(sid)，双端同值）
            sid: sid.clone(),
            // 应答端恒 guest：accept 弹窗 acceptSession 后起跑（C-4 接收向，
            // plan §3-2 时序），answer_start 无其他调用方
            role: Role::Guest,
            // 基址/token = 生效基址单源（override>env>常量，get_server_base 同链）
            base_url: crate::commands::effective_server_base_in_dir(&dir),
            // 目录解析失败原错透传（原 device_token 内 resolve_identity_dir? 同语义）
            device_token: identity_or_missing(&dir)?.token,
            stun_servers,
            // C10 公告位：应答器口随候选上报（None = 绑定/读口失败降级，缺席语义）
            probe_port,
        };
        let http = crate::rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
        match strict_direct::decide_connect_with_sock(
            true,
            // C2 表模式位（send_engine 同判）：Strict 档 prefer=false fail-hard；
            // Prefer 档 prefer=true = GC1 闭集内失败回交句柄（机会式回退）
            prefer_direct && !strict,
            relay_conn,
            opts,
            // 本会话候选腿（C-1 ③ 多路化：guest 只消费本会话帧）
            strict_direct::take_rx(&session_id),
            // punch 预算 = 生产 PUNCH_WINDOW 3s（send_engine 同判）
            PUNCH_WINDOW,
            &http,
            // 生产自绑（sock_override=None）——T4 引擎层互证才经 seam 注入 prebound
            None,
        )
        .await
        {
            // 直连确立：relay 已在七步流内 drop 关闭（数据面已切 QUIC）
            Ok(Decision::Direct(qconn, info, lease)) => {
                // K5 ①：Direct 臂观测帧（每会话每方向恰一帧；序列化失败同吞——
                // RecvBridgeSink 判例，观测面禁拖垮装配路径）
                if let Ok(v) = serde_json::to_value(path_established_direct(&info)) {
                    bridge.emit(RECV_EVENT, v);
                }
                portmap_lease = lease; // K5 fix-1：租约随会话出壳（收尾显式 release）
                RecvConn::Quic(qconn)
            }
            // T4 F（C3/GC9）：Prefer 档 Relay 臂 = GC1 闭集内失败句柄回交 = 回退成功——
            // 装 Relay 归一枚续用既有 run_recv relay 腿（收尾语义自动=relay 腿）；回退
            // 发生即发 C8 降级叙事帧（裁定 4：lastReason 变体名级，G4 无 sid/无路径）。
            // T3 K3：reason 改读 Decision::Relay 细分槽（None 闭集外出口回落既有变体名）。
            // F1：裸回交出口装空前缀层（GC-A 透明等价——Slot 统一形）
            Ok(Decision::Relay(relay_conn, reason_slot)) if prefer_direct && !strict => {
                bridge.emit(
                    RECV_EVENT,
                    strict_direct::direct_fallback_payload(reason_slot),
                );
                // K5 ②：prefer 回退臂观测帧（reason = C8 同源细分值；GC3：C8 帧照旧另发）
                if let Ok(v) = serde_json::to_value(path_established_relay(Some(
                    reason_slot.unwrap_or(strict_direct::REASON_DIRECT_UNAVAILABLE_RELAY),
                ))) {
                    bridge.emit(RECV_EVENT, v);
                }
                RecvConn::Relay(strict_direct::PrefixedConn::new(Vec::new(), relay_conn))
            }
            // F1（Ruling-7）：探针回放载体臂——PrefixedConn 先吐探针消费前缀再透传，
            // run_recv 消费面帧同步保持（回退数据流字节序复原——F1 回归判据面）。帧面同裸臂。
            Ok(Decision::RelayReplay(relay_conn, reason_slot)) if prefer_direct && !strict => {
                bridge.emit(
                    RECV_EVENT,
                    strict_direct::direct_fallback_payload(reason_slot),
                );
                if let Ok(v) = serde_json::to_value(path_established_relay(Some(
                    reason_slot.unwrap_or(strict_direct::REASON_DIRECT_UNAVAILABLE_RELAY),
                ))) {
                    bridge.emit(RECV_EVENT, v);
                }
                RecvConn::Relay(relay_conn)
            }
            // strict=true 恒不返 Relay（类型系统未收敛此不变量——防御面 internal 收口，
            // FR-8.8 防御不撤；裁定 3 逐字）
            Ok(Decision::Relay(_, _)) | Ok(Decision::RelayReplay(_, _)) => {
                return Err(CmdError::internal("strict decide returned relay"));
            }
            // 三分类码原样出壳：answer_start 命令即 Err（前端弹窗面 catch 消费）。
            // Prefer 档闭集外失败（FPX 起）同此出口——不回退（GC1）
            Err(e) => return Err(strict_cmd_error(e)),
        }
    } else {
        // 非 strict 臂同 F-I1：建连全败同样专用码出壳（两臂同语义，前端按码重试）
        let relay_conn = connect_first_available(&relay_urls, &ticket, rate_hint)
            .await
            .map_err(relay_connect_err)?;
        // K5 ③：直通中继臂观测帧（既有叙事无变体 → reason None；错误路径零帧）
        if let Ok(v) = serde_json::to_value(path_established_relay(None)) {
            bridge.emit(RECV_EVENT, v);
        }
        // F1：裸中继装空前缀层（Slot 统一形——逐字节透明透传，GC-A 等价）
        RecvConn::Relay(strict_direct::PrefixedConn::new(Vec::new(), relay_conn))
    };

    // 先在册后 spawn：answer_start 返回即 running（send_engine R-3 时序判据同款）
    let (cancel_tx, cancel_rx) = oneshot::channel::<()>();
    answers().lock().unwrap().insert(
        short.clone(),
        RecvHandle {
            cancel: cancel_tx,
            session_short: short.clone(),
        },
    );
    // sink 按值进 run_recv（impl RecvEventSink 值语义——send_engine BridgeSink 同判）；
    // 取消臂胜出时 future 连带 sink 一并 drop
    let sink = RecvBridgeSink {
        bridge: bridge.clone(),
    };
    // run_recv session_hint：HELLO 自带 session_id 与本会话期望不符 = Protocol 终局
    //（不建库不碰状态面——引擎侧对账，壳层零预判）
    let hint = session_id.clone();
    tokio::spawn(async move {
        tokio::select! {
            // 取消臂：胜出即 drop run_recv future = abandoned（位图/.part 保留——
            // FR-5.9/6.10 恢复语义在引擎侧）；终态落账幂等
            _ = cancel_rx => mark_done(&short),
            // 终态臂：recv-report 载荷（Ok/Err 非取消才 emit——取消走取消臂不进此处）
            r = run_recv(conn, recv_root, Some(&hint), RecvConfig::default(), sink) => {
                mark_done(&short);
                if let Ok(v) = serde_json::to_value(report_payload(r)) {
                    bridge.emit(RECV_EVENT, v);
                }
            }
        }
        // K5 会话收尾收口行（fix-1）：cancel/终态两臂共达此行——映射租约显式 release；
        // take 置 None 后 Drop 不重复删除
        if let Some(l) = portmap_lease.take() {
            l.release().await;
        }
        // 统一应答器随会话终局（punch 回显+QUIC 面同 socket 同生灭；cancel/终态
        // 两臂共达此行；shutdown 清 abort 句柄，Drop 双保险）
        if let Some(mut c) = checkup {
            c.shutdown();
        }
    });
    Ok(())
}

/// 默认接收根（FR-5.3 逐字）：`%USERPROFILE%\Downloads\AeroFold`；USERPROFILE 缺失
/// （非 windows 测试环境等）降级 temp——返回 PathBuf 不上抛，禁 panic 拖垮命令壳。
fn os_default_recv_root() -> PathBuf {
    match std::env::var("USERPROFILE") {
        Ok(home) if !home.is_empty() => PathBuf::from(home).join("Downloads").join("AeroFold"),
        _ => std::env::temp_dir().join("aerofold-recv"),
    }
}

/// 优先级链纯函数（std::env 是全进程态，并行测试下 set_var 互踩——只测纯函数，
/// 薄壳不测，send_engine cache_root_from 同判例）：env 非空 > settings 非空 > OS 默认；
/// 空串 = 未设值同型回落（历史脏档防御），双缺省落 FR-5.3 默认目录。壳
/// default_recv_root 跨 crate 消费（AN-05 T5 升 pub；env/settings 读留壳侧 shim）。
pub fn recv_root_from(env_value: Option<String>, settings_dir: Option<String>) -> PathBuf {
    if let Some(dir) = env_value {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    if let Some(dir) = settings_dir {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    os_default_recv_root()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAKE_TICKET: &str = "tok-ticket-abcdef0123456789-SECRETJWTPART.sig";
    const FAKE_SESSION: &str = "sess-9f8e7d6c5b4a3210feedface-deadbeef";
    const FAKE_PATH: &str = "C:\\Users\\alice\\private\\incoming.bin";

    /// C-2/F8 全表 + 终态两行的序列化脱敏断言（镜像 send_engine T1 判例）：敏感值
    /// （ticket/完整 session_id/绝对路径）虽从不进入 RecvSafePayload（变体字段集 =
    /// F8 表逐字），本断言锁「未来加字段不越 G4 线」。
    #[test]
    fn safe_payload_never_leaks_secrets() {
        let events = vec![
            RecvEvent::SessionStarted {
                files: 2,
                total_bytes: 9 * 1024 * 1024,
            },
            RecvEvent::FileProgress {
                file_id: 0,
                acked_in_file: 2,
                total_in_file: 9,
            },
            RecvEvent::FileVerified { file_id: 0 },
            RecvEvent::ProtocolNote("crc mismatch chunk dropped"),
            RecvEvent::SessionDone {
                files_verified: 2,
                bytes_total: 9 * 1024 * 1024,
            },
        ];
        let mut payloads: Vec<RecvSafePayload> =
            events.into_iter().map(RecvSafePayload::from).collect();
        payloads.push(report_payload(Ok(RecvReport {
            files_verified: 2,
            bytes_total: 9 * 1024 * 1024,
            chunks_acked: 9,
            retransmits_seen: 1,
        })));
        payloads.push(report_payload(Err(RecvError::VerifyFailed { file_id: 1 })));
        // K4 观测帧两形入枚举回归面（T1 步 6，send_engine 同款镜像）：构造点只有
        // K5 helper，此处同形直构样本锁「未来加字段不越 G4 线」
        payloads.push(path_established_direct(&strict_direct::DirectInfo {
            punch_ms: 12,
            fpx_ms: 3,
            outcome: "partial",
        }));
        payloads.push(path_established_relay(Some(
            strict_direct::REASON_DIRECT_UNAVAILABLE_RELAY,
        )));
        for p in &payloads {
            let j = serde_json::to_string(p).unwrap();
            assert!(!j.contains(FAKE_TICKET), "ticket 泄露: {j}");
            assert!(!j.contains("SECRETJWTPART"), "ticket 片段泄露: {j}");
            assert!(!j.contains(FAKE_SESSION), "完整 session_id 泄露: {j}");
            // 短号也不出：F8 表无任何 id 字段（表即全集）
            assert!(!j.contains("9f8e7d6c"), "短号泄露: {j}");
            assert!(!j.contains(FAKE_PATH), "路径泄露: {j}");
            assert!(!j.contains("alice"), "路径片段泄露: {j}");
        }
    }

    /// F8 映射表逐字：type 小写连字符名全变体核对 + recv-report 两形态关键字段。
    #[test]
    fn payload_type_names_match_f8() {
        let cases: Vec<(RecvEvent, &str)> = vec![
            (
                RecvEvent::SessionStarted {
                    files: 1,
                    total_bytes: 1,
                },
                "session-started",
            ),
            (
                RecvEvent::FileProgress {
                    file_id: 0,
                    acked_in_file: 1,
                    total_in_file: 1,
                },
                "file-progress",
            ),
            (RecvEvent::FileVerified { file_id: 0 }, "file-verified"),
            (RecvEvent::ProtocolNote("x"), "protocol-note"),
            (
                RecvEvent::SessionDone {
                    files_verified: 1,
                    bytes_total: 1,
                },
                "session-done",
            ),
        ];
        for (ev, want) in cases {
            let j = serde_json::to_string(&RecvSafePayload::from(ev)).unwrap();
            assert!(j.contains(&format!("\"type\":\"{want}\"")), "{want}: {j}");
        }
        let ok = serde_json::to_string(&report_payload(Ok(RecvReport {
            files_verified: 1,
            bytes_total: 2,
            chunks_acked: 3,
            retransmits_seen: 4,
        })))
        .unwrap();
        assert!(
            ok.contains("\"type\":\"recv-report\"") && ok.contains("\"result\":\"ok\""),
            "{ok}"
        );
        for key in ["\"files_verified\":1", "\"bytes_total\":2"] {
            assert!(ok.contains(key), "{key} missing: {ok}");
        }
        let err =
            serde_json::to_string(&report_payload(Err(RecvError::Timeout("bitmap wait")))).unwrap();
        assert!(
            err.contains("\"type\":\"recv-report\"") && err.contains("\"result\":\"error\""),
            "{err}"
        );
    }

    /// 错误面 G4：error_code 只给变体名——可构造变体全核对；io 全文（含路径）与
    /// file_id 等载荷细节一概不出。StoreError 不入构造面（rusqlite 非 src-tauri
    /// 直接依赖，禁越白名单引 dep），其臂由 recv_error_code match 穷尽性兜底。
    /// RecvError 无 Clone——表按值逐项消费。
    #[test]
    fn error_code_is_variant_name_only() {
        let cases: Vec<(RecvError, &str)> = vec![
            (
                RecvError::Io(std::io::Error::other(format!("open {FAKE_PATH} failed"))),
                "Io",
            ),
            (RecvError::Protocol("bad hello"), "Protocol"),
            (RecvError::Timeout("bitmap wait"), "Timeout"),
            (RecvError::VerifyFailed { file_id: 1 }, "VerifyFailed"),
            (RecvError::StateCorrupt("meta mismatch"), "StateCorrupt"),
        ];
        for (e, code) in cases {
            let j = serde_json::to_string(&report_payload(Err(e))).unwrap();
            assert!(
                j.contains(&format!("\"error_code\":\"{code}\"")),
                "{code}: {j}"
            );
            assert!(!j.contains("private"), "io 全文/路径泄露: {j}");
            assert!(!j.contains("file_id"), "载荷细节泄露: {j}");
        }
    }

    /// C-5/T4 recv_root 优先级链（**钉序：env > settings > 默认**）：env 非空压过
    /// settings 与默认（注入通道语义不变）；env 空串/缺失回落 settings 非空档；
    /// 双缺省落 FR-5.3 默认目录（USERPROFILE 在档时 Downloads\AeroFold，否则 temp
    /// 降级——os_default_recv_root 随进程 env 分派，两侧都断言）。default_recv_root
    /// 壳不入单测（需宿主句柄，薄壳不测）。
    #[test]
    fn recv_root_priority_chain() {
        // env 非空 > settings（注入通道最高，钉序第 1）
        assert_eq!(
            recv_root_from(
                Some("C:\\af-recv".to_string()),
                Some("D:\\user-pick".to_string())
            ),
            PathBuf::from("C:\\af-recv"),
            "env 非空必压过 settings.recv_dir（钉序 env 第 1）"
        );
        // env 空串 = 未注入同型 → settings 档生效（钉序第 2）
        assert_eq!(
            recv_root_from(Some(String::new()), Some("D:\\user-pick".to_string())),
            PathBuf::from("D:\\user-pick"),
            "env 空串回落 settings.recv_dir"
        );
        assert_eq!(
            recv_root_from(None, Some("D:\\user-pick".to_string())),
            PathBuf::from("D:\\user-pick")
        );
        // settings 空串 = 脏档防御 → 默认（钉序第 3）
        assert_eq!(
            recv_root_from(None, Some(String::new())),
            os_default_recv_root(),
            "settings 空串回落默认"
        );
        // 双缺省 = FR-5.3 默认目录：USERPROFILE 在档 → Downloads\AeroFold；缺失 → temp 降级
        let fallback = recv_root_from(None, None);
        let has_profile = std::env::var("USERPROFILE")
            .map(|h| !h.is_empty())
            .unwrap_or(false);
        if has_profile {
            assert_eq!(
                fallback,
                PathBuf::from(std::env::var("USERPROFILE").unwrap())
                    .join("Downloads")
                    .join("AeroFold"),
                "双缺省 = %USERPROFILE%\\Downloads\\AeroFold（FR-5.3）"
            );
        } else {
            assert_eq!(fallback, std::env::temp_dir().join("aerofold-recv"));
        }
        assert_eq!(fallback, os_default_recv_root(), "默认面单源");
    }

    /// C8 降级叙事帧经 mock bridge 捕获（T4 F/裁定 4 引擎侧单测，send_engine 对偶）：
    /// Prefer 回退臂发射面的载荷单源核——reason 精确值（变体名级常量）+ G4 键集闭
    ///（恰 type+reason 两键，无 sid/无路径）；事件名 = RECV_EVENT（回退臂 bridge.emit
    /// 同名实参）。
    #[test]
    fn direct_fallback_payload_captured_by_bridge() {
        use crate::bridge::EventBridge; // emit 方法 trait 作用域（仅测试体内）
        struct CaptureBridge(std::sync::Mutex<Vec<(String, serde_json::Value)>>);
        impl EventBridge for CaptureBridge {
            fn emit(&self, event: &str, payload: serde_json::Value) {
                self.0.lock().unwrap().push((event.to_string(), payload));
            }
        }
        let bridge = Arc::new(CaptureBridge(std::sync::Mutex::new(Vec::new())));
        // K3：None 入参 = 闭集外出口回落既有变体名（载荷单源核默认值不回归）
        bridge.emit(RECV_EVENT, strict_direct::direct_fallback_payload(None));
        let got = bridge.0.lock().unwrap();
        assert_eq!(got.len(), 1, "恰一帧");
        assert_eq!(got[0].0, RECV_EVENT);
        assert_eq!(
            got[0].1["reason"],
            strict_direct::REASON_DIRECT_UNAVAILABLE_RELAY,
            "reason 精确值 = 变体名级常量"
        );
        assert_eq!(got[0].1["type"], "direct-fallback");
        assert_eq!(
            got[0].1.as_object().expect("payload object").len(),
            2,
            "G4 键集闭：恰 type+reason 两键（无 sid/无路径）"
        );
    }

    /// 取消+状态组装层（C-2/F9）：running → cancel 信号送达 → done；幂等取消 false；
    /// 未知会话 idle；G4 短号 = 前 8 字符。不经 answer_start（那需真建连，连接级由
    /// T4 引擎层互证 + T6 live_smoke 背书，plan C-7 口径）。
    #[test]
    fn cancel_and_status_lifecycle() {
        // 纳秒后缀防并行测试互踩（全局静态表；模式同 commands.rs temp_dir）；
        // RUN_TABLE_SERIAL 串行（AN-06 T3 计数断言独占窗口，R-A8）
        let _g = crate::testutil::RUN_TABLE_SERIAL
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let session = format!(
            "sess-answer-lifecycle-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let short = short_id(&session);
        assert_eq!(short.len(), 8, "G4 短号 = session_id 前 8 字符");

        let (tx, mut rx) = oneshot::channel::<()>();
        answers().lock().unwrap().insert(
            short.clone(),
            RecvHandle {
                cancel: tx,
                session_short: short.clone(),
            },
        );
        assert_eq!(answer_status(&session), "running");

        assert!(cancel_answer(&session), "取消在册会话必须成功");
        assert!(rx.try_recv().is_ok(), "oneshot 取消信号必须送达");
        assert_eq!(answer_status(&session), "done", "取消即终态");
        assert!(!cancel_answer(&session), "重复取消幂等 false");
        assert_eq!(answer_status(&session), "done");
        assert_eq!(answer_status("no-such-session"), "idle", "未知会话 idle");

        done_answers().lock().unwrap().remove(&short);
    }

    /// AN-06 T3（R-A8）：active_answer_count 双计数面边路（接收侧纳入键控，裁定 B）——
    /// 注册 +1 / 同键重复启动计数不漂移 / 取消 -1 / 重复取消不动。delta 断言 +
    /// RUN_TABLE_SERIAL 独占（全局静态表并行共表防护）。
    #[test]
    fn active_answer_count_register_cancel_reregister() {
        let _g = crate::testutil::RUN_TABLE_SERIAL
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let session = format!(
            "sess-acount-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let short = short_id(&session);
        let base = active_answer_count();

        let _rx = test_register_session(&session);
        assert_eq!(active_answer_count(), base + 1, "注册即 +1");

        // 同键重复启动（R-A8 边路）：insert 覆盖同键——计数不得漂移
        let _rx2 = test_register_session(&session);
        assert_eq!(active_answer_count(), base + 1, "同键重启动计数不漂移");

        assert!(cancel_answer(&session), "取消在册会话");
        assert_eq!(active_answer_count(), base, "取消即 -1");
        assert!(!cancel_answer(&session), "重复取消幂等 false");
        assert_eq!(active_answer_count(), base, "重复取消计数不动");

        done_answers().lock().unwrap().remove(&short);
    }

    /// relay 建连参数构造层（逐试序/尾错获胜——send_engine connect_loop 判例同款
    /// 互证）：URL1 本机环回拨号拒连（即时），URL2 非 ws/wss scheme（先验拒绝）；
    /// 尾错必为 URL2 的 scheme 错。真连接面由 T4/T6 背书。
    #[tokio::test]
    async fn connect_loop_tries_all_tail_error_wins() {
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;
        use base64::Engine as _;
        let payload = br#"{"v":1,"sid":"0123456789abcdef0123456789abcdef","role":"guest"}"#;
        let ticket = format!("g.{}.s", URL_SAFE_NO_PAD.encode(payload));
        let err = connect_first_available(
            &[
                "ws://127.0.0.1:9".to_string(),  // 环回拒连：拨号层 Io
                "ftp://127.0.0.1:9".to_string(), // scheme 先验：Upgrade
            ],
            &ticket,
            Some(50),
        )
        .await
        // RelayConn 无 Debug 派生——unwrap_err 前折叠 Ok 侧（T6 live_smoke 手法）
        .map(|_| ())
        .unwrap_err();
        assert!(err.contains("all 2 endpoints"), "全端点尝试计数: {err}");
        assert!(
            err.contains("unsupported scheme"),
            "尾错 = 末位端点错误（逐试序证据）: {err}"
        );
    }

    /// F-I1（终审收口）：relay 建连全败映射发送端同码——AwaitingConsentDialog 按码判
    /// 自动重试的前提；恒 internal 使重试判腿死路（T5）。合成串直打 mapper
    ///（manifest_err_mapper 测试判例同款，真连接面由 T4/T6 背书）。
    #[test]
    fn relay_connect_err_maps_coded_code() {
        let e = relay_connect_err("relay connect failed on all 2 endpoints: x".to_string());
        assert_eq!(e.code, "RELAY_CONNECT_FAILED");
    }
}
