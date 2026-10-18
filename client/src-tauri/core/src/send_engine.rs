//! 发送引擎组装核（U-C-03 T1，plan C-2/C-3/C-9）：UI 触发 → manifest/镜像缓存 →
//! relay 建连 → `aerofold_send::run_send` 全环 → SendEvent 桥回（`send-event`）。
//!
//! AN-05 T5（CTR-N8）：自壳物理迁入 aerofold-core；app 壳一件（default_cache_root：
//! 宿主 app_data_dir/env 解析）留壳侧 shim，经 glob 再出口保活既有路径。
//!
//! 壳/核边界（GC3）：本模块 = 纯组装——窗口/重传/位图逻辑全在引擎内核
//! （crates/aerofold-send session.rs），此处零协议逻辑。实现形态两处裁定（任务指令
//! 要求 doc 注明）：
//! 1. 取消表 = 全局 `Mutex<HashMap>` 静态表而非 tauri State：`send_status`/`cancel_send`
//!    必须可无宿主句柄调用（T3 触发闸幂等闸 + 单测直调），临界区全内存表操作无
//!    await，std Mutex 足矣（commands.rs presence 面同判例：进程内单例用 OnceLock 静态）。
//! 2. BridgeSink 直调安全性：`EventSink::on_event(&mut self)` 而 run_send 循环内持
//!    sink——引擎为单任务 select! 形态（session.rs 并发裁定），emit 与字节累计表都走
//!    &mut self，单线程直调成立，无需加锁。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll};
use std::time::{Duration, SystemTime};

use crate::bridge::EventBridge;
use aerofold_send::{
    build_manifest, run_send, EventSink, FileEntry, MirrorCache, SendConfig, SendError, SendEvent,
    SendReport, SessionState,
};
use aerofold_transport::ConnectOpts;
use aerofold_transport_quic::conn::QuicConn;
use aerofold_transport_quic::controller::PUNCH_WINDOW;
use aerofold_transport_quic::punch::Role;
use aerofold_transport_relay::{connect_with_params, Params, RelayConn};
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::oneshot;

// DirFn 单源 crate::commands（CTR-N2 钦定落点；T2 期壳内曾就地另定义一份，T5 同 crate
// 归位后去重——双类型并存会令壳侧 dir_of 闭包与 start_send 形参类型不兼容）
use crate::commands::{identity_or_missing, CmdError, DirFn};
use crate::strict_direct::{self, Decision, StrictOpts};

/// 事件名常量（C-3 单源）：前端 `listen("send-event")` 同名。
pub const SEND_EVENT: &str = "send-event";

/// 分片大小（FR-6.1 默认 8MiB）：manifest 构建与壳层字节累计公式必须同值（C-2）。
/// 与 `SendConfig::default().chunk_size` 的相等性由单测 `chunk_size_matches_engine_default`
/// 锁定——改任一处必同步另一处。
const CHUNK_SIZE: u32 = 8 * 1024 * 1024;

// ---- C-3 事件载荷映射（SafePayload，G4 口径） ----

/// SendEvent → 前端安全 JSON（C-3 映射表逐字；G4 脱敏口径）。
/// 变体字段集 = C-3 表全集，禁随意扩散：载荷永不含完整 session_id / ticket / 绝对路径
/// （回归面 = `safe_payload_never_leaks_secrets`）；`type` 值为小写连字符事件名。
#[derive(Serialize, Clone, Debug)]
#[serde(tag = "type")]
pub enum SafePayload {
    #[serde(rename = "session-started")]
    SessionStarted { files: usize, total_bytes: u64 },
    #[serde(rename = "chunk-confirmed")]
    ChunkConfirmed {
        file_id: u8,
        chunk_index: u32,
        acked_in_file: u64,
        total_in_file: u64,
    },
    #[serde(rename = "file-done")]
    FileDone { file_id: u8 },
    #[serde(rename = "retrying")]
    Retrying {
        file_id: u8,
        chunk_index: u32,
        attempt: u32,
        delay_ms: u64,
    },
    #[serde(rename = "resumed")]
    ResumedFromState { skipped_chunks: u64 },
    #[serde(rename = "served-from-cache")]
    ServedFromCache { file_id: u8, chunk_index: u32 },
    #[serde(rename = "protocol-note")]
    ProtocolNote { note: String },
    #[serde(rename = "terminal-cleaned")]
    TerminalCleaned { kept_state: bool },
    /// run_send Ok 终态（C-3：result:"ok" + report 六字段，字段名与 SendReport 逐字）。
    #[serde(rename = "send-report")]
    ReportOk {
        result: &'static str,
        files: usize,
        chunks_confirmed: u64,
        bytes_confirmed: u64,
        retransmits: u64,
        from_cache: u64,
        events_dropped: u64,
    },
    /// run_send Err 终态（C-3/G4：error_code 只给变体名，禁 io 错误全文——io 文案可含
    /// 绝对路径；file_id/chunk_index 等载荷细节一并不出）。
    #[serde(rename = "send-report")]
    ReportErr {
        result: &'static str,
        error_code: String,
    },
    /// path-established 观测帧（K4 逐字；GC1 七键闭集 type/path/outcome/punch_ms/
    /// fpx_ms/punch_timeouts/reason 禁增键）：direct 臂 metrics 双值必在、relay 臂双
    /// null；reason 仅 relay 臂可带变体名（G4：无 sid/无路径/无 io 全文——构造点只
    /// 有下方 K5 helper，回归面 = `safe_payload_never_leaks_secrets` 枚举同步扩）。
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

impl From<SendEvent> for SafePayload {
    fn from(ev: SendEvent) -> Self {
        match ev {
            SendEvent::SessionStarted { files, total_bytes } => {
                Self::SessionStarted { files, total_bytes }
            }
            SendEvent::ChunkConfirmed {
                file_id,
                chunk_index,
                acked_in_file,
                total_in_file,
            } => Self::ChunkConfirmed {
                file_id,
                chunk_index,
                acked_in_file,
                total_in_file,
            },
            SendEvent::FileDone { file_id } => Self::FileDone { file_id },
            SendEvent::Retrying {
                file_id,
                chunk_index,
                attempt,
                delay_ms,
            } => Self::Retrying {
                file_id,
                chunk_index,
                attempt,
                delay_ms,
            },
            SendEvent::ResumedFromState { skipped_chunks } => {
                Self::ResumedFromState { skipped_chunks }
            }
            SendEvent::ServedFromCache {
                file_id,
                chunk_index,
            } => Self::ServedFromCache {
                file_id,
                chunk_index,
            },
            // 引擎注记均为 &'static str 静态描述串（无路径/身份面），String 化仅供 serde
            SendEvent::ProtocolNote(note) => Self::ProtocolNote {
                note: note.to_string(),
            },
            SendEvent::TerminalCleaned { kept_state } => Self::TerminalCleaned { kept_state },
        }
    }
}

/// SendError → 变体名（C-3/G4 唯一出口）：只取名不取 Display——Io/CacheIo 的 Display
/// 内嵌 io 全文（可含绝对路径），此处结构性堵死泄露面。
fn send_error_code(e: &SendError) -> &'static str {
    match e {
        SendError::Io(_) => "Io",
        SendError::Protocol(_) => "Protocol",
        SendError::Timeout(_) => "Timeout",
        SendError::RetriesExhausted { .. } => "RetriesExhausted",
        SendError::VerifyFailed { .. } => "VerifyFailed",
        SendError::SourceLost { .. } => "SourceLost",
        SendError::CacheLowSpace { .. } => "CacheLowSpace",
        SendError::CacheIo(_) => "CacheIo",
        SendError::StateCorrupt(_) => "StateCorrupt",
    }
}

/// run_send 终态 → send-report 载荷（C-3 终两行）。
fn report_payload(r: Result<SendReport, SendError>) -> SafePayload {
    match r {
        Ok(rep) => SafePayload::ReportOk {
            result: "ok",
            files: rep.files,
            chunks_confirmed: rep.chunks_confirmed,
            bytes_confirmed: rep.bytes_confirmed,
            retransmits: rep.retransmits,
            from_cache: rep.from_cache,
            events_dropped: rep.events_dropped,
        },
        Err(e) => SafePayload::ReportErr {
            result: "error",
            error_code: send_error_code(&e).to_string(),
        },
    }
}

// ---- K5 path-established 构造 helper（三臂统一；punch_timeouts 由 helper 内部读
// strict_direct::punch_timeout_count 全局——GC5 单源，前端禁自行推断/伪造） ----

/// ①Direct 臂观测帧（K5 逐字签名）：path="direct"，metrics = DirectInfo 双值，
/// outcome ∈ {"confirmed","partial"}（direct 必带值——K4 契约）。
fn path_established_direct(info: &strict_direct::DirectInfo) -> SafePayload {
    SafePayload::PathEstablished {
        path: "direct",
        outcome: info.outcome,
        punch_ms: Some(info.punch_ms),
        fpx_ms: Some(info.fpx_ms),
        punch_timeouts: strict_direct::punch_timeout_count(),
        reason: None,
    }
}

/// ②③relay 臂观测帧（K5 逐字签名）：metrics 双 null（K4 契约）；reason = 臂形叙事
/// 变体——prefer 回退臂传 REASON_DIRECT_UNAVAILABLE_RELAY、直通中继臂传 None。
fn path_established_relay(reason: Option<&str>) -> SafePayload {
    SafePayload::PathEstablished {
        path: "relay",
        outcome: "none",
        punch_ms: None,
        fpx_ms: None,
        punch_timeouts: strict_direct::punch_timeout_count(),
        reason: reason.map(|s| s.to_string()),
    }
}

// ---- C-2 事件桥（BridgeSink） ----

/// 引擎事件 → 宿主桥 emit + 字节累计（C-2）。
/// `EventSink::on_event(&mut self)` 直调安全性见模块 doc 裁定 2。
pub struct BridgeSink {
    bridge: Arc<dyn EventBridge>,
    /// 字节累计表：(file_id, chunk_index) → 该分片字节数。同键可重复确认（VERIFY 位图
    /// 刷新会重发 ChunkConfirmed），按并集去重（accumulate_chunk insert-if-absent）——
    /// sum = 已确认分片并集字节而非事件次数累加；末帧以 send-report.bytes_confirmed
    /// 校正（C-2）。Arc<Mutex> 是 T2 C-5 的结构前提：run_send 按值收走 sink 且终局即
    /// drop，Err 终态臂只能经共享句柄读累计值。
    progress: Arc<Mutex<HashMap<(u8, u32), u64>>>,
    /// manifest 尺寸快照：file_id → file_size（字节公式的第二输入；start_send 组装期灌入）。
    sizes: HashMap<u8, u64>,
}

impl BridgeSink {
    fn new(bridge: Arc<dyn EventBridge>, manifest: &[FileEntry]) -> Self {
        BridgeSink {
            bridge,
            progress: Arc::new(Mutex::new(HashMap::new())),
            sizes: manifest.iter().map(|e| (e.file_id, e.size)).collect(),
        }
    }
}

impl EventSink for BridgeSink {
    fn on_event(&mut self, ev: SendEvent) {
        // 先累计后 emit：字段全 Copy，解构不消耗 ev，SafePayload::from(ev) 照常整取
        if let SendEvent::ChunkConfirmed {
            file_id,
            chunk_index,
            ..
        } = ev
        {
            let mut progress = self.progress.lock().unwrap();
            accumulate_chunk(&mut progress, &self.sizes, file_id, chunk_index);
        }
        // emit 失败吞（C-2：事件非关键路径，背压面直接丢弃——通知语义禁拖慢发送环）；
        // 序列化失败同吞（吞语义逐字：原 `let _ = app.emit` 双失败源合一）
        if let Ok(v) = serde_json::to_value(SafePayload::from(ev)) {
            self.bridge.emit(SEND_EVENT, v);
        }
    }
}

/// 单分片字节长（C-2 min 公式逐字）：`min(chunk_size, file_size − chunk_index×chunk_size)`。
/// 与引擎 session.rs chunk_len 同式——chunk_size 由调用方保证与 manifest 构建一致（8MiB）。
fn chunk_byte_len(file_size: u64, chunk_index: u32, chunk_size: u32) -> u64 {
    (file_size - u64::from(chunk_index) * u64::from(chunk_size)).min(u64::from(chunk_size))
}

/// ChunkConfirmed 累计入 progress（C-2）。尺寸快照缺键时静默跳过而非 panic：快照与
/// manifest 同源组装期灌入，缺键只可能是防御面，事件桥禁成为发送环故障源。
fn accumulate_chunk(
    progress: &mut HashMap<(u8, u32), u64>,
    sizes: &HashMap<u8, u64>,
    file_id: u8,
    chunk_index: u32,
) {
    if let Some(size) = sizes.get(&file_id) {
        // insert-if-absent（P2）：同键重确认（VERIFY 位图刷新）不重复累加——
        // 表值恒 = 分片真实字节，sum = 已确认分片并集字节
        progress
            .entry((file_id, chunk_index))
            .or_insert_with(|| chunk_byte_len(*size, chunk_index, CHUNK_SIZE));
    }
}

/// 壳层口径已确认字节合计（C-5 Err 终态 bytes 来源，彩排 F14；Ok 分支以
/// send-report.bytes_confirmed 为准——引擎权威口径）。形态 = P3 终审统一口径：模块级
/// 自由函数而非 BridgeSink 方法（sink 被 run_send 按值收走，Err 臂手里只有共享句柄，
/// 方法无从调用）——sum 表达式单点，Err 臂与单测同走此函数，杜绝两处 sum 漂移。
fn confirmed_bytes(progress: &Mutex<HashMap<(u8, u32), u64>>) -> u64 {
    progress.lock().unwrap().values().sum()
}

// ---- C-2 取消表 + 状态面 ----

/// 运行中发送会话的取消句柄（C-2 逐字段形态）。
pub struct SendHandle {
    cancel: oneshot::Sender<()>,
    session_short: String,
}

/// 全局取消表（C-2）：key = session_short（实现形态裁定见模块 doc 第 1 条）。
fn sends() -> &'static Mutex<HashMap<String, SendHandle>> {
    static SENDS: OnceLock<Mutex<HashMap<String, SendHandle>>> = OnceLock::new();
    SENDS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 终态记录（send_status "done" 判据）：run_send 终局或取消落地后自运行表迁入。
/// 进程内生命周期；重复 start 同键先清位，集合规模以活跃会话数为上界。
fn done_sends() -> &'static Mutex<HashSet<String>> {
    static DONE: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    DONE.get_or_init(|| Mutex::new(HashSet::new()))
}

/// G4 短号（%.8s 纪律单源）：session_id 前 8 字符。
fn short_id(session_id: &str) -> String {
    session_id.chars().take(8).collect()
}

/// 终态落账（spawn 终态臂用）：迁出运行表（连带 drop 未触发的 cancel 发送端，对端
/// select 臂感知断开）→ 记入终态集。幂等（cancel_send 可能已先迁）。
fn mark_done(session_short: &str) {
    sends().lock().unwrap().remove(session_short);
    done_sends()
        .lock()
        .unwrap()
        .insert(session_short.to_string());
}

/// 取消（C-2/C-4）：对运行中会话发 oneshot 信号——引擎 spawn 的 sig 臂胜出即 drop
/// run_send future = abandoned（镜像/state 保留，恢复语义在引擎侧）；随即迁移终态集，
/// send_status 落 "done"。返回是否确有会话被取消（幂等：无在册表项返 false）。
pub fn cancel_send(session_id: &str) -> bool {
    let short = short_id(session_id);
    let Some(handle) = sends().lock().unwrap().remove(&short) else {
        return false;
    };
    // 对端可能已随终态退出（receiver 已 drop）→ Err 属正常，吞
    let _ = handle.cancel.send(());
    done_sends().lock().unwrap().insert(handle.session_short);
    true
}

/// 状态查询（C-4）：running = 运行表在册；done = 终态集在册；否则 idle。
/// 运行表优先——重启同键会话时 done 旧位不影响新 running 判定（T3 触发闸消费）。
pub fn send_status(session_id: &str) -> &'static str {
    let short = short_id(session_id);
    if sends().lock().unwrap().contains_key(&short) {
        "running"
    } else if done_sends().lock().unwrap().contains(&short) {
        "done"
    } else {
        "idle"
    }
}

/// 活跃发送会话数（AN-06 T3/裁定 A/CTR-A4）：运行表长度纯读——FGS 停侧双计数
/// 之一（`active_send_count()==0 && active_answer_count()==0` 才许停，收发双侧
/// 会话键控）。零平台符号（GC-A2）；R-A8 单测含取消/重复启动边路。
pub fn active_send_count() -> usize {
    sends().lock().unwrap().len()
}

// ---- C-2 组装入口 + C-9 cache_root ----

/// 数据面连接二型归一（C-5）：run_send 泛型面要求单一具体类型，strict 分支的两种
/// 产物（RelayConn / QuicConn）经此枚举统一进 spawn。逐臂代理 AsyncRead/AsyncWrite，
/// 两型均 Unpin + Send（RelayConn 具体类型面已证 / QuicConn Unpin 已证——plan §9-0 F2）；
/// 枚举仅承载，零协议逻辑（GC3）。
/// T3 fix F1（Ruling-7）：Relay 槽统一为 PrefixedConn<RelayConn> 形——prefer 回退臂
/// 的探针回放载体（RelayReplay 产物）与裸回交归一装配（空前缀层逐字节透明透传，
/// GC-A 默认路径行为等价）；control_writer 经归一转发（strict_direct::PrefixedConn
/// 面内固有法，RelayConn 固有法非 trait 面不改 crates）。
enum SendConn {
    Relay(strict_direct::PrefixedConn<RelayConn>),
    Quic(QuicConn),
}

impl AsyncRead for SendConn {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            // 全字段 Unpin——get_mut 后 Pin::new 直通（controller.rs 同判例）
            SendConn::Relay(c) => Pin::new(c).poll_read(cx, buf),
            SendConn::Quic(c) => Pin::new(c).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for SendConn {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            SendConn::Relay(c) => Pin::new(c).poll_write(cx, buf),
            SendConn::Quic(c) => Pin::new(c).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            SendConn::Relay(c) => Pin::new(c).poll_flush(cx),
            SendConn::Quic(c) => Pin::new(c).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            SendConn::Relay(c) => Pin::new(c).poll_shutdown(cx),
            SendConn::Quic(c) => Pin::new(c).poll_shutdown(cx),
        }
    }
}

/// StrictDirectError → CmdError（C-5 错误映射位）：code = FR-10.9 三分类码**原样**
/// （禁本地改写——前端 lastReason/T5 文案映射按码消费）；hint 并入 message（
/// 「可关闭严格模式…」提示面，T5 接 UI）；detail 载机器可读源错（strict_direct 侧
/// 已守 G4：不含 token/完整身份面）。
fn strict_cmd_error(e: strict_direct::StrictDirectError) -> CmdError {
    CmdError {
        code: e.code.to_string(),
        message: format!("{}：{}", e.detail, e.hint),
        retry_after_seconds: None, // C-3 批 0 T2：字面构造点补齐（strict 三分类无 429 面）
    }
}

/// 产品路径发送参数（KI-021 ②层止血，2026-09-28 用户裁定修法①）：ack_timeout 自默认
/// 10s 放宽到 90s，配方与 examples/e2e.rs `relay_send_config` 同源——window(4)×chunk
/// (8MiB) ÷ 中继 shaper 底速 750KB/s ≈ 45s worst-case 在途，×2 余量。根因链：relay 腿
/// `RelayConn::poll_write` 是「受理即返回」语义，单分片 8MiB 经 shaper+CREDIT 泵 pacing
/// 单向交付 ~12-15s > 10s——ack_timeout 在分片仍在途时到期，触发 8MiB 整片冗余重传；
/// 重传 bulk 在同一字节流里排在后续 DONE/VERIFY 控制帧之前，VERIFY 到达被推迟至撞爆
/// verify_wait_timeout(15s) → Timeout 会话双亡。strict/QUIC 腿与本函数共用同一装配点：
/// 按 U-P-0R 审查 P2 口径统一 90s（跨机低带宽 QUIC 同样会在途超 10s；localhost 场景
/// 不存在于产品路径，仅 e2e 回环）。
fn product_send_config() -> SendConfig {
    SendConfig {
        ack_timeout: Duration::from_secs(90),
        ..SendConfig::default()
    }
}

/// 组装发送会话（C-2 逐字流程）：manifest → 镜像缓存 → 恢复态 → 建连（C-5 分支位）→
/// spawn select! 全环。纯组装（GC3）：窗口/重传/位图逻辑全在引擎内核。
#[allow(clippy::too_many_arguments)] // C-4 命令面 send_start 参数逐字 + C-5 T4 增 strict/stun_servers + T4 F 增 prefer_direct，禁为 lint 凑结构体改签名
pub async fn start_send(
    bridge: Arc<dyn EventBridge>,
    dir_of: DirFn,
    session_id: String,
    ticket: String,
    relay_urls: Vec<String>,
    sid: String,
    rate_hint: Option<u16>,
    file_paths: Vec<String>,
    cache_root: PathBuf,
    strict: bool,
    // T4 F（裁定 2 同链透传）：C2 表第二输入——strict=true 时不参与解析（FR-8.8 忽略）
    prefer_direct: bool,
    stun_servers: Vec<String>,
) -> Result<(), CmdError> {
    // 防重入（组装层自保）：同会话运行中再 start = 双引擎共写同一镜像缓存目录；T3 触发闸
    // 有 send_status 幂等闸（C-4），此处为壳层最后防线。复用既有 INTERNAL_ERROR，不发明新码
    let short = short_id(&session_id);
    if sends().lock().unwrap().contains_key(&short) {
        return Err(CmdError::internal("send already running for this session"));
    }

    let paths: Vec<PathBuf> = file_paths.iter().map(PathBuf::from).collect();
    let (manifest, cache, prior) = assemble_transfer(&session_id, &paths, &cache_root)?;

    // 建连（C-5 分支位 + T4 F C2 表解析）：strict=true（Strict 档）→ 同源 relay 连接作
    // 控制信道（裁定 D-C2a，「禁中继兜底」= 数据面语义）fail-hard；strict=false∧
    // prefer_direct=true（Prefer 档）→ 同一七步流，GC1 闭集内失败句柄回交 = 回中继腿
    // （机会式回退）；双 false（RelayOnly 档）→ 既有 relay 路径逐字（GC-A：
    // connect_first_available 调用零改动，唯一机械差异 = 产物装 SendConn::Relay 归一枚）
    // K5 映射租约（T2 fix-1）：随 Decision::Direct 出壳，与此会话 spawn 闭包同存亡
    //——收尾点显式 release（下方闭包收口行），Drop 仅异常退出兜底；Relay 腿恒 None
    //（prefer 回退时租约已随 run_strict Err 路径 Drop 兜底删除）
    let mut portmap_lease: Option<Box<crate::portmap::PortmapLease>> = None;
    let conn: SendConn = if strict || prefer_direct {
        // 控制信道 relay 连接：Strict 档建连全败恒 internal（现状不动）；Prefer 档 =
        // 非 strict 臂语义（KI-063② 契约 C-E）RELAY_CONNECT_FAILED——前端「网络受限」
        // 文案/重试判腿消费面
        let relay_conn = connect_first_available(&relay_urls, &ticket, rate_hint)
            .await
            .map_err(|e| {
                if strict {
                    CmdError::internal(e)
                } else {
                    CmdError::coded("RELAY_CONNECT_FAILED", e)
                }
            })?;
        // AN-10 T2：dir 先绑——基址与 token 同源身份目录（生效基址单源，override 感知）
        let dir = dir_of()?;
        let opts = StrictOpts {
            session_id: session_id.clone(),
            // relay 会话 id（T1 组装面零消费点 → C-5 起为 punch tag 派生域消费）
            sid: sid.clone(),
            // 发送端恒 host：触发闸 P1 角色卫（relayOffer.role !== "host" 不起跑），
            // send_start 无其他调用方（guest 侧打洞应答 = aerofold-recv，plan C-7）
            role: Role::Host,
            // 基址/token = 生效基址单源（override>env>常量，get_server_base 同链）
            base_url: crate::commands::effective_server_base_in_dir(&dir),
            // 目录解析失败原错透传（原 device_token 内 resolve_identity_dir? 同语义）
            device_token: identity_or_missing(&dir)?.token,
            stun_servers,
            // 发起侧不公告（C10：体检发起侧探测的是对端应答器口，本端无应答器）
            probe_port: None,
        };
        let http = crate::rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
        match strict_direct::decide_connect(
            true,
            // C2 表模式位：Strict 档 prefer=false（fail-hard，FR-8.8）；Prefer 档
            // prefer=true（GC1 闭集内失败回交句柄）——入臂前已保证 strict∨prefer 至少一真
            prefer_direct && !strict,
            relay_conn,
            opts,
            // 候选帧按 session 键控取腿（U-R-02 C-1 ③ 多路化：host 只消费本会话腿）
            strict_direct::take_rx(&session_id),
            // punch 预算 = 生产 PUNCH_WINDOW 3s（controller.rs pub 常量，plan F3；
            // FPX 5s/HANDSHAKE 5s 由 strict_direct 内部常量承担）
            PUNCH_WINDOW,
            &http,
        )
        .await
        {
            // 直连确立：relay 已在 decide_connect 内 drop 关闭（数据面已切 QUIC）
            Ok(Decision::Direct(qconn, info, lease)) => {
                // K5 ①：Direct 臂观测帧（每会话每方向恰一帧；序列化失败同吞——
                // RecvBridgeSink 判例，观测面禁拖垮装配路径）
                if let Ok(v) = serde_json::to_value(path_established_direct(&info)) {
                    bridge.emit(SEND_EVENT, v);
                }
                portmap_lease = lease; // K5 fix-1：租约随会话出壳（收尾显式 release）
                SendConn::Quic(qconn)
            }
            // T4 F（C3/GC9）：Prefer 档 Relay 臂 = GC1 闭集内失败句柄回交 = 回退成功——
            // 装 Relay 归一枚续用既有 run_send relay 腿（收尾语义自动=relay 腿：
            // wr.shutdown 排干+持连宽限，无需新码）；回退发生即发 C8 降级叙事帧
            //（裁定 4：lastReason 变体名级，G4 无 sid/无路径）。T3 K3：reason 改读
            // Decision::Relay 细分槽（None 闭集外出口回落既有变体名——装配单点同串）。
            // F1：裸回交出口装空前缀层（GC-A 透明等价——Slot 统一形）
            Ok(Decision::Relay(relay_conn, reason_slot)) if prefer_direct && !strict => {
                bridge.emit(
                    SEND_EVENT,
                    strict_direct::direct_fallback_payload(reason_slot),
                );
                // K5 ②：prefer 回退臂观测帧（reason = C8 同源细分值；GC3：C8 帧照旧
                // 另发——path-established 是叠加观测帧非替换）
                if let Ok(v) = serde_json::to_value(path_established_relay(Some(
                    reason_slot.unwrap_or(strict_direct::REASON_DIRECT_UNAVAILABLE_RELAY),
                ))) {
                    bridge.emit(SEND_EVENT, v);
                }
                SendConn::Relay(strict_direct::PrefixedConn::new(Vec::new(), relay_conn))
            }
            // F1（Ruling-7）：探针回放载体臂——PrefixedConn 先吐探针消费前缀再透传，
            // run_send 消费面帧同步保持（回退数据流字节序复原）。帧面同裸回交臂。
            Ok(Decision::RelayReplay(relay_conn, reason_slot)) if prefer_direct && !strict => {
                bridge.emit(
                    SEND_EVENT,
                    strict_direct::direct_fallback_payload(reason_slot),
                );
                if let Ok(v) = serde_json::to_value(path_established_relay(Some(
                    reason_slot.unwrap_or(strict_direct::REASON_DIRECT_UNAVAILABLE_RELAY),
                ))) {
                    bridge.emit(SEND_EVENT, v);
                }
                SendConn::Relay(relay_conn)
            }
            // strict=true 恒不返 Relay（类型系统未收敛此不变量——防御面 internal 收口，
            // FR-8.8 防御不撤；裁定 3 逐字）
            Ok(Decision::Relay(_, _)) | Ok(Decision::RelayReplay(_, _)) => {
                return Err(CmdError::internal("strict decide returned relay"));
            }
            // 三分类码原样出壳：send_start 命令即 Err → 触发闸 catch 落 lastReason（T5 接
            // UI）。Prefer 档闭集外失败（FPX 起）同此出口——不回退（GC1）
            Err(e) => return Err(strict_cmd_error(e)),
        }
    } else {
        let relay_conn = connect_first_available(&relay_urls, &ticket, rate_hint)
            .await
            // KI-063②（契约 C-E）：非 strict 臂专用码——全端点重试仍建连失败前端
            // 才能换「网络受限」文案；strict 臂控制信道仍 CmdError::internal 不动
            .map_err(|e| CmdError::coded("RELAY_CONNECT_FAILED", e))?;
        // K5 ③：直通中继臂观测帧（既有叙事无变体 → reason None；错误路径零帧——
        // 建连失败早退不发射，恰一性由臂形结构保证）
        if let Ok(v) = serde_json::to_value(path_established_relay(None)) {
            bridge.emit(SEND_EVENT, v);
        }
        // F1：裸中继装空前缀层（Slot 统一形——逐字节透明透传，GC-A 等价）
        SendConn::Relay(strict_direct::PrefixedConn::new(Vec::new(), relay_conn))
    };

    // T2 件③ ctrl 优先通道接线（relay 腿）：Option 直传禁 unwrap——None 时引擎兜底
    // bulk=FIFO 现行为（静默降级非 panic）；strict QUIC 腿无 ctrl 面 → None。
    // 收益边界（KI-021 修法①）：优先通道消除本地 pipe 排队分量（PIPE_CAP×帧）；服务端
    // 整形队列对密文的延迟不可优先级化（E2E），残余由 product_send_config ack_timeout=90s
    // 吸收。生命周期契约（T2a 审查裁定）：ctrl 句柄与 stream 同存亡——ctrl_writer 随 conn
    // 同一 spawn 闭包持至 run_send 终局，禁中途 drop/shutdown。
    let ctrl_writer = match &conn {
        SendConn::Relay(c) => c.control_writer(),
        SendConn::Quic(_) => None,
    };

    // 先在册后 spawn：start_send 返回即 running（T3 触发闸时序判据 R-3）
    let (cancel_tx, cancel_rx) = oneshot::channel::<()>();
    sends().lock().unwrap().insert(
        short.clone(),
        SendHandle {
            cancel: cancel_tx,
            session_short: short.clone(),
        },
    );
    let sink = BridgeSink::new(bridge.clone(), &manifest);
    // C-5 共享句柄：sink 将被 run_send 按值收走并终局 drop，Err 终态臂只能经此读累计表
    let progress = sink.progress.clone();
    // RB-02 C3 挂点 1/2（upsert）：在册 insert 之后、spawn 之前——F3：spawn 之后
    // session_id 已 move 进闭包，尾部 Ok 点挂不得；解析失败静默跳过（原 upsert 壳
    // `if let Some(dir)` 吞语义逐字），调用点不判错
    if let Ok(dir) = dir_of() {
        crate::send_sessions::upsert_from(&dir, &session_id, &file_paths);
    }
    tokio::spawn(async move {
        tokio::select! {
            // 取消臂：胜出即 drop run_send future = abandoned（镜像/state 保留——与 C-9
            // 例外三变体同款恢复语义）；终态落账幂等（cancel_send 可能已先迁）
            _ = cancel_rx => mark_done(&short),
            // 终态臂：send-report 载荷（C-3 终两行）→ relay-usage 上报（C-5，串行 await
            // 于本臂，不另 spawn）
            r = run_send(conn, ctrl_writer, &session_id, manifest, cache, prior, product_send_config(), sink) => {
                mark_done(&short);
                // C-5 bytes 分支（彩排 F14）：Ok → 引擎权威 report.bytes_confirmed；
                // Err → 壳层累计表当前值。先 emit 终态再上报：退避最长 21s，禁拖延 UI 终态
                let (payload, bytes) = match r {
                    Ok(rep) => {
                        // RB-02 C3 挂点 2/2（clear-on-ok）：真终态 completed 清档；
                        // **Err 臂不调 clear**——send-report err 保留续传候选，重启后
                        // 仍可续传（brief 锁定裁定，本设计核心）；解析失败静默跳过
                        //（原 clear 壳吞语义逐字）
                        if let Ok(dir) = dir_of() {
                            crate::send_sessions::clear_from(&dir, &session_id);
                        }
                        let bytes = rep.bytes_confirmed;
                        (report_payload(Ok(rep)), bytes)
                    }
                    Err(e) => {
                        let bytes = confirmed_bytes(&progress);
                        (report_payload(Err(e)), bytes)
                    }
                };
                if let Ok(v) = serde_json::to_value(payload) {
                    bridge.emit(SEND_EVENT, v);
                }
                // C-5 定案：bytes==0 跳过（服务端 bytes≤0 → 400，重试空转）；取消
                // （abandoned）走取消臂根本不进此处。通知语义：失败不上抛、不重连、不阻塞
                if bytes > 0 {
                    report_relay_usage(&bridge, &dir_of, &session_id, bytes).await;
                }
            }
        }
        // K5 会话收尾收口行（fix-1）：cancel/终态两臂共达此行（recv_answer checkup
        // shutdown 判例同形）——映射租约显式 release；take 置 None 后 Drop 不重复删除
        if let Some(l) = portmap_lease.take() {
            l.release().await;
        }
    });
    Ok(())
}

/// 组装前三步（C-2 顺序逐字）：manifest → 镜像缓存（mkdir -p）→ prior 恢复。独立成
/// 同步纯函数的缘由 = T7 组装层测试直接驱动：这三步在 connect 之前且零宿主句柄依赖
///（宿主件只在事件桥/上报面经注入缝消费），start_send 本体因 connect/run_send 需真连接
/// 不入单测（plan C-7/彩排 F10 口径：连接级由 T6 live_smoke 背书）。
fn assemble_transfer(
    session_id: &str,
    paths: &[PathBuf],
    cache_root: &Path,
) -> Result<(Vec<FileEntry>, MirrorCache, Option<SessionState>), CmdError> {
    let manifest = build_manifest(paths, CHUNK_SIZE).map_err(manifest_err_mapper)?;
    // T3 件②：发送前空间预清（契约矩阵壳接线行）。need = Σ FileEntry.size + 64MiB 余量；
    // 治理 = 尽力而为面：evict 自身执行错误 eprintln! 一行吞掉不阻断（壳内无 tracing
    // 门面先例）；空间不足路径不经此——空间最终判定归引擎 ensure_space 既有守门，C12
    // 「暂停并提示不降级」语义原样。self 传原始 session_id：evict 内部 san 化（与
    // MirrorCache::new 同源 sanitize_session_id，pub(crate) 复用点；过滤幂等两次同值）
    let need_bytes: u64 = manifest.iter().map(|e| e.size).sum::<u64>() + 64 * 1024 * 1024;
    if let Err(e) = aerofold_send::cache_gov::evict_for_space(
        cache_root,
        session_id,
        need_bytes,
        aerofold_send::cache_gov::MIRROR_TTL,
        SystemTime::now(),
    ) {
        eprintln!("mirror cache pre-send evict failed: {e:?}");
    }
    // C-9：MirrorCache::new 即 mkdir -p 会话目录；state.json 存在则恢复——一致性校验在
    // 引擎侧（run_send check_prior，不符 = StateCorrupt 终局），壳层不预判
    let cache = MirrorCache::new(cache_root, session_id)
        .map_err(|e| CmdError::internal(format!("mirror cache: {e}")))?;
    let prior = SessionState::load(&cache.state_path())
        .map_err(|e| CmdError::internal(format!("load state: {e}")))?;
    Ok((manifest, cache, prior))
}

/// KI-063②（契约 C-D）build manifest 错误分流（命名函数供直测）：NotFound 判据唯一 =
/// io kind（零平台分叉——不信目录读错误的平台差异）→ SOURCE_LOST 专用码；其余保持
/// internal 原文——权限等本地 I/O 错禁误标「源缺失」（消息前缀 build manifest 不变，
/// 既有 starts_with 断言面不破）。
fn manifest_err_mapper(e: SendError) -> CmdError {
    match e {
        SendError::Io(e) if e.kind() == std::io::ErrorKind::NotFound => {
            CmdError::coded("SOURCE_LOST", "build manifest: source missing")
        }
        e => CmdError::internal(format!("build manifest: {e}")),
    }
}

/// KI-063① 轮间退避表（纯函数提取供测试）：索引=轮次，首轮 None（首发即时），
/// 轮 1 前 1s、轮 2 前 2s——第 3 轮后不再睡。灰度窗随机掐断新 TLS 握手靠退避
/// 重试吸收；表独立成函数使节奏可单测、改动只落一处。
fn retry_delays() -> [Option<std::time::Duration>; 3] {
    [
        None,
        Some(std::time::Duration::from_secs(1)),
        Some(std::time::Duration::from_secs(2)),
    ]
}

/// relay 建连（C-2/裁定 D-C2）：具体类型 API connect_with_params——RelayConn 具体
/// 类型有 Unpin 可传 run_send，`Transport::connect` 的 Box<dyn TransportConn> 没有；
/// relay_urls 逐个尝试，全败返错（尾错为准，供排障）。独立成函数的缘由同
/// assemble_transfer：参数构造层 T7 可测，真连接面由 T6 live_smoke（AEROFOLD_LIVE）
/// 与 U-C-02 九集成场景背书。Err 用 String 而非 TransportError：终错已并入计数控文案，
/// 调用方（start_send）只透传无分支消费点。KI-063① 起 3 轮重试（轮间退避节奏见
/// retry_delays），任一成功即返。
async fn connect_first_available(
    relay_urls: &[String],
    ticket: &str,
    rate_hint: Option<u16>,
) -> Result<RelayConn, String> {
    let delays = retry_delays();
    let mut last_err = String::new();
    // attempt=全局递增计数（跨轮连续 1..=3×端点数），日志定位到具体第几次拨号
    let mut attempt = 0u32;
    // 3 轮重试（KI-063①）：灰度窗下单次握手被掐即全败 → 轮间退避再扫全表
    for round in 0..3u32 {
        // 轮间退避消费点：delays[0]=None 首轮不睡，1/2 号位即 0→1、1→2 间隔
        if let Some(d) = delays[round as usize] {
            tokio::time::sleep(d).await;
        }
        for url in relay_urls {
            attempt += 1;
            let opts = ConnectOpts {
                url: url.clone(),
                ticket: ticket.to_string(),
                hint_mbps: rate_hint,
                resolve: None,
            };
            match connect_with_params(opts, Params::default()).await {
                Ok(c) => return Ok(c),
                Err(e) => {
                    // 日志只落错误类型短串（首段冒号前；无冒号取前 40 字符，
                    // char 边界截断防 panic）——url/token 不落日志面
                    let full = e.to_string();
                    let kind = match full.split_once(':') {
                        Some((k, _)) => k,
                        None => {
                            let cut = full
                                .char_indices()
                                .nth(40)
                                .map(|(i, _)| i)
                                .unwrap_or(full.len());
                            &full[..cut]
                        }
                    };
                    eprintln!("relay dial attempt {attempt} failed: {kind}");
                    // 尾错为准语义不变：最后一次失败独占终错
                    last_err = full;
                }
            }
        }
    }
    Err(format!(
        "relay connect failed on all {} endpoints: {last_err}",
        relay_urls.len()
    ))
}

/// env/输入分离纯函数（commands.rs server_base_from 同判例：std::env 全进程态，
/// 并行测试下 set_var 互踩——只测纯函数，薄壳不测）。三分支 = C-9 resolve 序：
/// env 非空 > app_data_dir > temp 兜底。壳 default_cache_root 跨 crate 消费
/// （AN-05 T5 升 pub；app_data_dir/env 解析留壳侧 shim）。
pub fn cache_root_from(env_value: Option<String>, app_data_dir: Option<PathBuf>) -> PathBuf {
    if let Some(dir) = env_value {
        if !dir.is_empty() {
            return PathBuf::from(dir).join("mirror-cache");
        }
    }
    let base = app_data_dir.unwrap_or_else(|| std::env::temp_dir().join("aerofold-mirror-base"));
    base.join("mirror-cache")
}

// ---- C-5 relay-usage 上报（T2 定案实现；TODO 2026-09-26 行关闭口径） ----

/// 退避表（C-5 定案「轻退避 ≤3 次」）：首发失败后按 1s/4s/16s 重试至多 3 次（幂等
/// 重放由服务端 Idempotency-Key 面吸收）。数组注入式设计——测试换毫秒级表，禁在
/// 单测里真等 21s。
const USAGE_BACKOFF_MS: [u64; 3] = [1_000, 4_000, 16_000];

/// 上报终局失败载荷（C-5 逐字段 type+session_short；G4：完整 session_id/token/错误
/// 全文不出壳——短号是 C-3 载荷纪律明确放行的形态）。
#[derive(Serialize, Clone, Debug)]
struct UsageReportFailed<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    session_short: &'a str,
}

/// 终态 relay-usage 上报（C-5 通知语义）：串行 await 于终态臂；依赖件（token/
/// client）不可得与「重试耗尽」同语义——emit `usage-report-failed` 收口，不上抛。
async fn report_relay_usage(
    bridge: &Arc<dyn EventBridge>,
    dir_of: &DirFn,
    session_id: &str,
    bytes: u64,
) {
    let attempt = async {
        // ok_or(())：失败形态与重试耗尽同型（通知面无差异化错误消费点）；目录解析
        // 与身份缺失双失败同吞（原 device_token(app).ok() 双源吞语义逐字）
        let dir = dir_of().ok().ok_or(())?;
        let token = identity_or_missing(&dir).ok().ok_or(())?.token;
        let client = crate::rest::http_client().ok().ok_or(())?;
        // AN-10 T2：生效基址单源（override>env>常量）——上报与前端同基址源不破
        report_usage_retry(
            &client,
            &crate::commands::effective_server_base_in_dir(&dir),
            &token,
            session_id,
            bytes,
            &USAGE_BACKOFF_MS,
        )
        .await
    }
    .await;
    if attempt.is_err() {
        // G4：载荷仅 type+短号；错误细节（含可逼近 token/URL 的串）禁入事件与日志
        if let Ok(v) = serde_json::to_value(UsageReportFailed {
            kind: "usage-report-failed",
            session_short: &short_id(session_id),
        }) {
            bridge.emit(SEND_EVENT, v);
        }
    }
}

/// 单次 POST（C-5 契约逐字）：`POST {base}/api/v1/sessions/{id}/relay-usage`，body
/// `{"reporter":"host","bytes":N}`，Bearer = identity token（reporter=host 已核实：
/// sender 只能报 host，彩排 F14）。Err = 非 2xx/网络错——细节吞：无消费点，且错误
/// 串可能携带 URL/token 邻近信息（G4 收敛面）。
async fn post_usage_once(
    client: &reqwest::Client,
    base: &str,
    token: &str,
    session_id: &str,
    bytes: u64,
) -> Result<(), ()> {
    #[derive(Serialize)]
    struct UsageBody {
        reporter: &'static str,
        bytes: u64,
    }
    let url = format!(
        "{}/api/v1/sessions/{session_id}/relay-usage",
        base.trim_end_matches('/')
    );
    let resp = client
        .post(url)
        .bearer_auth(token)
        .json(&UsageBody {
            reporter: "host",
            bytes,
        })
        .send()
        .await
        .map_err(|_| ())?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(())
    }
}

/// 重试循环（C-5 定案）：首发 → 逐项 backoff 等待后重试；Ok = 任一次 2xx；
/// Err = 全耗尽（失败面收口在 report_relay_usage）。backoffs 注入便于测试。
async fn report_usage_retry(
    client: &reqwest::Client,
    base: &str,
    token: &str,
    session_id: &str,
    bytes: u64,
    backoffs: &[u64],
) -> Result<(), ()> {
    if post_usage_once(client, base, token, session_id, bytes)
        .await
        .is_ok()
    {
        return Ok(());
    }
    for &ms in backoffs {
        tokio::time::sleep(Duration::from_millis(ms)).await;
        if post_usage_once(client, base, token, session_id, bytes)
            .await
            .is_ok()
        {
            return Ok(());
        }
    }
    Err(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1_048_576;
    const FAKE_TICKET: &str = "tok-ticket-abcdef0123456789-SECRETJWTPART.sig";
    const FAKE_SESSION: &str = "sess-9f8e7d6c5b4a3210feedface-deadbeef";
    const FAKE_PATH: &str = "C:\\Users\\alice\\private\\report.docx";

    /// C-3 全表 + 终态两行的序列化脱敏断言：敏感值（ticket/完整 session_id/绝对路径）
    /// 虽从不进入 SafePayload（变体字段集 = C-3 表逐字），本断言锁「未来加字段不越 G4 线」。
    #[test]
    fn safe_payload_never_leaks_secrets() {
        let events = vec![
            SendEvent::SessionStarted {
                files: 2,
                total_bytes: 9 * MIB,
            },
            SendEvent::ChunkConfirmed {
                file_id: 0,
                chunk_index: 1,
                acked_in_file: 2,
                total_in_file: 9,
            },
            SendEvent::FileDone { file_id: 0 },
            SendEvent::Retrying {
                file_id: 1,
                chunk_index: 3,
                attempt: 2,
                delay_ms: 4000,
            },
            SendEvent::ResumedFromState { skipped_chunks: 5 },
            SendEvent::ServedFromCache {
                file_id: 0,
                chunk_index: 2,
            },
            SendEvent::ProtocolNote("non-bitmap frame during bitmap wait"),
            SendEvent::TerminalCleaned { kept_state: true },
        ];
        let mut payloads: Vec<SafePayload> = events.into_iter().map(SafePayload::from).collect();
        payloads.push(report_payload(Ok(SendReport {
            files: 2,
            chunks_confirmed: 9,
            bytes_confirmed: 9 * MIB,
            retransmits: 1,
            from_cache: 0,
            events_dropped: 0,
        })));
        payloads.push(report_payload(Err(SendError::RetriesExhausted {
            file_id: 0,
            chunk_index: 4,
        })));
        // K4 观测帧两形入枚举回归面（T1 步 6）：字段全为闭集字面/数值/变体名——
        // 构造点只有 K5 helper，此处同形直构样本锁「未来加字段不越 G4 线」
        payloads.push(path_established_direct(&strict_direct::DirectInfo {
            punch_ms: 12,
            fpx_ms: 3,
            outcome: "confirmed",
        }));
        payloads.push(path_established_relay(Some(
            strict_direct::REASON_DIRECT_UNAVAILABLE_RELAY,
        )));
        for p in &payloads {
            let j = serde_json::to_string(p).unwrap();
            assert!(!j.contains(FAKE_TICKET), "ticket 泄露: {j}");
            assert!(!j.contains("SECRETJWTPART"), "ticket 片段泄露: {j}");
            assert!(!j.contains(FAKE_SESSION), "完整 session_id 泄露: {j}");
            // 短号也不出：C-3 表无任何 id 字段（表即全集）
            assert!(!j.contains("9f8e7d6c"), "短号泄露: {j}");
            assert!(!j.contains(FAKE_PATH), "路径泄露: {j}");
            assert!(!j.contains("alice"), "路径片段泄露: {j}");
        }
    }

    /// C-3 映射表逐字：type 小写连字符名全表核对 + send-report 两形态关键字段。
    #[test]
    fn safe_payload_type_names_match_c3() {
        let cases: Vec<(SendEvent, &str)> = vec![
            (
                SendEvent::SessionStarted {
                    files: 1,
                    total_bytes: 1,
                },
                "session-started",
            ),
            (
                SendEvent::ChunkConfirmed {
                    file_id: 0,
                    chunk_index: 0,
                    acked_in_file: 1,
                    total_in_file: 1,
                },
                "chunk-confirmed",
            ),
            (SendEvent::FileDone { file_id: 0 }, "file-done"),
            (
                SendEvent::Retrying {
                    file_id: 0,
                    chunk_index: 0,
                    attempt: 1,
                    delay_ms: 1000,
                },
                "retrying",
            ),
            (SendEvent::ResumedFromState { skipped_chunks: 0 }, "resumed"),
            (
                SendEvent::ServedFromCache {
                    file_id: 0,
                    chunk_index: 0,
                },
                "served-from-cache",
            ),
            (SendEvent::ProtocolNote("x"), "protocol-note"),
            (
                SendEvent::TerminalCleaned { kept_state: true },
                "terminal-cleaned",
            ),
        ];
        for (ev, want) in cases {
            let j = serde_json::to_string(&SafePayload::from(ev)).unwrap();
            assert!(j.contains(&format!("\"type\":\"{want}\"")), "{want}: {j}");
        }
        let ok = serde_json::to_string(&report_payload(Ok(SendReport {
            files: 1,
            chunks_confirmed: 2,
            bytes_confirmed: 3,
            retransmits: 4,
            from_cache: 5,
            events_dropped: 6,
        })))
        .unwrap();
        assert!(
            ok.contains("\"type\":\"send-report\"") && ok.contains("\"result\":\"ok\""),
            "{ok}"
        );
        // report 六字段逐字在场（C-3：report 六字段）
        for key in [
            "\"files\":1",
            "\"chunks_confirmed\":2",
            "\"bytes_confirmed\":3",
            "\"retransmits\":4",
            "\"from_cache\":5",
            "\"events_dropped\":6",
        ] {
            assert!(ok.contains(key), "{key} missing: {ok}");
        }
    }

    /// 错误面 G4：error_code 只给变体名——全变体名表核对；io 全文（含路径）与
    /// file_id/chunk_index 等载荷细节一概不出（C-3：禁 io 错误全文含路径）。
    #[test]
    fn error_code_is_variant_name_only() {
        let cases: Vec<(SendError, &str)> = vec![
            (
                SendError::Io(std::io::Error::other(format!("open {FAKE_PATH} failed"))),
                "Io",
            ),
            (SendError::Protocol("BadManifest: test"), "Protocol"),
            (SendError::Timeout("bitmap wait"), "Timeout"),
            (
                SendError::RetriesExhausted {
                    file_id: 7,
                    chunk_index: 9,
                },
                "RetriesExhausted",
            ),
            (SendError::VerifyFailed { file_id: 1 }, "VerifyFailed"),
            (
                SendError::SourceLost {
                    file_id: 1,
                    chunk_index: 7,
                },
                "SourceLost",
            ),
            (
                SendError::CacheLowSpace { need: 10, avail: 5 },
                "CacheLowSpace",
            ),
            (SendError::CacheIo(std::io::Error::other("y")), "CacheIo"),
            (SendError::StateCorrupt("bad json"), "StateCorrupt"),
        ];
        for (e, want) in cases {
            let j = serde_json::to_string(&report_payload(Err(e))).unwrap();
            assert!(
                j.contains(&format!("\"error_code\":\"{want}\"")),
                "{want}: {j}"
            );
            assert!(!j.contains("private"), "io 全文/路径泄露: {j}");
            assert!(!j.contains("file_id"), "载荷细节泄露: {j}");
        }
    }

    /// CHUNK_SIZE 与引擎 SendConfig 默认分片一致（C-2：壳层公式与 manifest 构建同值）。
    #[test]
    fn chunk_size_matches_engine_default() {
        assert_eq!(CHUNK_SIZE, SendConfig::default().chunk_size);
    }

    /// 字节公式（C-2 min）边界：尾分片取余 / 小文件单分片 / 整除满片。
    #[test]
    fn chunk_byte_len_boundaries() {
        // 尾分片：8MiB+100 → 首片满 8MiB、尾片 100
        assert_eq!(chunk_byte_len(8 * MIB + 100, 0, CHUNK_SIZE), 8 * MIB);
        assert_eq!(chunk_byte_len(8 * MIB + 100, 1, CHUNK_SIZE), 100);
        // 小文件：5B 单分片即尾片
        assert_eq!(chunk_byte_len(5, 0, CHUNK_SIZE), 5);
        // 整除：16MiB 两片皆满
        assert_eq!(chunk_byte_len(16 * MIB, 0, CHUNK_SIZE), 8 * MIB);
        assert_eq!(chunk_byte_len(16 * MIB, 1, CHUNK_SIZE), 8 * MIB);
    }

    /// 累计表（C-2）：逐 ChunkConfirmed 入表，合计 = 文件全量；快照缺键静默跳过；
    /// P2 去重：同键重确认（VERIFY 位图刷新）不累加——sum 恒 = 已确认分片并集字节。
    /// sum 读数走 confirmed_bytes 单点（与 Err 终态臂同口径）。
    #[test]
    fn accumulate_reconstructs_file_bytes() {
        let mut sizes = HashMap::new();
        sizes.insert(0u8, 8 * MIB + 100);
        let progress = Mutex::new(HashMap::new());
        {
            let mut map = progress.lock().unwrap();
            accumulate_chunk(&mut map, &sizes, 0, 0);
            accumulate_chunk(&mut map, &sizes, 0, 1);
        }
        assert_eq!(confirmed_bytes(&progress), 8 * MIB + 100);
        // 未知 file_id（快照缺失，防御面）不 panic 不入表
        accumulate_chunk(&mut progress.lock().unwrap(), &sizes, 9, 0);
        assert_eq!(progress.lock().unwrap().len(), 2);
        // 同键重确认：首片位图刷新重发 ChunkConfirmed → sum 不变（insert-if-absent）
        accumulate_chunk(&mut progress.lock().unwrap(), &sizes, 0, 0);
        assert_eq!(
            confirmed_bytes(&progress),
            8 * MIB + 100,
            "重确认不得重复累加（P2 并集语义）"
        );
    }

    /// C8 降级叙事帧经 mock bridge 捕获（T4 F/裁定 4 引擎侧单测）：Prefer 回退臂发射
    /// 面的载荷单源核——reason 精确值（变体名级常量）+ G4 键集闭（恰 type+reason 两键，
    /// 无 sid/无路径）；事件名 = SEND_EVENT（回退臂 bridge.emit 同名实参）。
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
        bridge.emit(SEND_EVENT, strict_direct::direct_fallback_payload(None));
        let got = bridge.0.lock().unwrap();
        assert_eq!(got.len(), 1, "恰一帧");
        assert_eq!(got[0].0, SEND_EVENT);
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

    /// 取消+状态组装层（C-2/C-4）：running → cancel 信号送达 → done；幂等取消 false；
    /// 未知会话 idle；G4 短号 = 前 8 字符。不经 start_send（那需真建连，连接级由 T6
    /// live_smoke + U-C-02 九集成场景背书，plan C-7/彩排 F10 口径）。
    #[test]
    fn cancel_and_status_lifecycle() {
        // 纳秒后缀防并行测试互踩（全局静态表；模式同 commands.rs temp_dir）；
        // RUN_TABLE_SERIAL 串行（AN-06 T3 计数断言独占窗口，R-A8）
        let _g = crate::testutil::RUN_TABLE_SERIAL
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let session = format!(
            "sess-lifecycle-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let short = short_id(&session);
        assert_eq!(short.len(), 8, "G4 短号 = session_id 前 8 字符");

        let (tx, mut rx) = oneshot::channel::<()>();
        sends().lock().unwrap().insert(
            short.clone(),
            SendHandle {
                cancel: tx,
                session_short: short.clone(),
            },
        );
        assert_eq!(send_status(&session), "running");

        assert!(cancel_send(&session), "取消在册会话必须成功");
        assert!(rx.try_recv().is_ok(), "oneshot 取消信号必须送达");
        assert_eq!(send_status(&session), "done", "取消即终态");
        assert!(!cancel_send(&session), "重复取消幂等 false");
        assert_eq!(send_status(&session), "done");
        assert_eq!(send_status("no-such-session"), "idle", "未知会话 idle");

        done_sends().lock().unwrap().remove(&short);
    }

    /// AN-06 T3（R-A8）：active_send_count 双计数面边路——注册 +1 / 同键重复启动
    /// 计数不漂移（insert 覆盖同键）/ 取消 -1 / 重复取消不动。delta 断言 +
    /// RUN_TABLE_SERIAL 独占（全局静态表并行共表防护）。
    #[test]
    fn active_send_count_register_cancel_reregister() {
        let _g = crate::testutil::RUN_TABLE_SERIAL
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let session = format!(
            "sess-count-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let short = short_id(&session);
        let base = active_send_count();

        let (tx, _rx) = oneshot::channel::<()>();
        sends().lock().unwrap().insert(
            short.clone(),
            SendHandle {
                cancel: tx,
                session_short: short.clone(),
            },
        );
        assert_eq!(active_send_count(), base + 1, "注册即 +1");

        // 同键重复启动（R-A8 边路）：insert 覆盖同键——计数不得漂移
        let (tx2, _rx2) = oneshot::channel::<()>();
        sends().lock().unwrap().insert(
            short.clone(),
            SendHandle {
                cancel: tx2,
                session_short: short.clone(),
            },
        );
        assert_eq!(active_send_count(), base + 1, "同键重启动计数不漂移");

        assert!(cancel_send(&session), "取消在册会话");
        assert_eq!(active_send_count(), base, "取消即 -1");
        assert!(!cancel_send(&session), "重复取消幂等 false");
        assert_eq!(active_send_count(), base, "重复取消计数不动");

        done_sends().lock().unwrap().remove(&short);
    }

    /// C-5 单请求形态（契约逐字）：路径含完整 session_id（REST 端点表口径，出站
    /// 请求不受 G4 载荷纪律约束）；body reporter=host + bytes；Bearer 头由 reqwest
    /// 挂载（应答器只验路径与 body）。应答 200 → Ok 恰一次 POST。
    #[tokio::test]
    async fn usage_post_single_success() {
        let (base, log) = crate::testutil::spawn_server(vec![(
            200,
            r#"{"quota_bytes":0,"used":9,"left":0,"unlimited":true}"#.to_string(),
        )])
        .await;
        let client = crate::rest::http_client_test();
        report_usage_retry(&client, &base, "tok-secret", "sess-abcdef12-rest", 999, &[])
            .await
            .expect("首发 200 必 Ok");
        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 1, "无退避表 = 恰一次 POST");
        assert_eq!(
            rec[0].path,
            "/api/v1/sessions/sess-abcdef12-rest/relay-usage"
        );
        let body: serde_json::Value = serde_json::from_str(&rec[0].body).unwrap();
        assert_eq!(
            body["reporter"], "host",
            "C-5：reporter=host（sender 只能报 host）"
        );
        assert_eq!(body["bytes"], 999);
    }

    /// C-5 重试：两次 500 后第三次 200（backoffs 毫秒级注入）→ Ok 恰 3 次连接。
    #[tokio::test]
    async fn usage_retry_succeeds_within_budget() {
        let (base, log) = crate::testutil::spawn_server(vec![
            (500, "boom".to_string()),
            (500, "boom".to_string()),
            (200, "{}".to_string()),
        ])
        .await;
        let client = crate::rest::http_client_test();
        report_usage_retry(&client, &base, "t", "sess-x", 5, &[1, 1])
            .await
            .expect("第三次 200 必 Ok");
        assert_eq!(log.lock().unwrap().len(), 3, "首发+2 重试=3 次连接");
    }

    /// C-5 耗尽：首发+3 重试（≤3 次定案）全 500 → Err；恰 4 次 POST。emit
    /// usage-report-failed 的收口在 report_relay_usage（需宿主注入件，不入单测）。
    #[tokio::test]
    async fn usage_retry_exhausted_returns_err() {
        let (base, log) = crate::testutil::spawn_server(vec![
            (500, "e".to_string()),
            (500, "e".to_string()),
            (500, "e".to_string()),
            (500, "e".to_string()),
        ])
        .await;
        let client = crate::rest::http_client_test();
        report_usage_retry(&client, &base, "t", "sess-x", 5, &[1, 1, 1])
            .await
            .expect_err("全耗尽必 Err");
        assert_eq!(
            log.lock().unwrap().len(),
            4,
            "首发+3 重试=4 次 POST（≤3 次退避）"
        );
    }

    /// usage-report-failed 载荷 G4 形态锁：恰 type+session_short 两字段，短号即终。
    #[test]
    fn usage_failed_payload_shape() {
        let j = serde_json::to_string(&UsageReportFailed {
            kind: "usage-report-failed",
            session_short: "abcd1234",
        })
        .unwrap();
        assert_eq!(
            j,
            r#"{"type":"usage-report-failed","session_short":"abcd1234"}"#
        );
    }

    // ---- T7 组装层补测（plan C-2/C-3 盘点缺口；下列三测经组装函数直接驱动，
    // ---- 不经 start_send——那需真建连，连接级由 T6 live_smoke 背书） ----

    /// 隔离临时根（模式同 commands.rs temp_dir：纳秒后缀防并行互踩 + best-effort 清理）。
    fn temp_root(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "aerofold-engine-test-{tag}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// C-9 cache_root 派生三分支：env 非空优先（AEROFOLD_IDENTITY_DIR 注入通道，与
    /// 身份目录同 base）/ env 空串与缺失同型回落 app_data_dir / 解析失败 temp 兜底
    /// （禁 panic 语义）。default_cache_root 壳不入单测（需宿主句柄，薄壳不测）。
    #[test]
    fn cache_root_derivation_branches() {
        assert_eq!(
            cache_root_from(
                Some("C:\\af-base".to_string()),
                Some(PathBuf::from("/elsewhere"))
            ),
            PathBuf::from("C:\\af-base").join("mirror-cache"),
            "env 非空必压过 app_data_dir（C-9 resolve 序首位）"
        );
        assert_eq!(
            cache_root_from(Some(String::new()), Some(PathBuf::from("/data"))),
            PathBuf::from("/data").join("mirror-cache"),
            "env 空串 = 未注入同型"
        );
        assert_eq!(
            cache_root_from(None, Some(PathBuf::from("/data"))),
            PathBuf::from("/data").join("mirror-cache")
        );
        assert_eq!(
            cache_root_from(None, None),
            std::env::temp_dir()
                .join("aerofold-mirror-base")
                .join("mirror-cache"),
            "app_data_dir 解析失败 → temp 兜底"
        );
    }

    /// C-2 组装前三步（manifest/缓存 mkdir -p/prior 载入路径）：
    /// ① 源文件缺席 → 首个错误出口 build manifest（connect 之前，零网络依赖）；
    /// ② 真文件 → manifest 单条 + 缓存会话目录已落位（mkdir -p 证据）+ prior None；
    /// ③ 预置 state.json（引擎侧 store_atomic 同款写面）→ 再组装 prior Some 且
    ///    session_id/size 回读——载入源 = cache.state_path() 的直接证据。
    #[test]
    fn assemble_transfer_manifest_cache_prior() {
        let root = temp_root("assemble");
        let src = root.join("src.bin");
        std::fs::write(&src, b"loopback-bytes").unwrap();

        let err = assemble_transfer(
            "sess-assemble-a",
            &[PathBuf::from("Z:\\no\\such\\file.bin")],
            &root,
        )
        .unwrap_err();
        assert!(err.message.starts_with("build manifest"), "{err:?}");

        let (manifest, cache, prior) =
            assemble_transfer("sess-assemble-b", std::slice::from_ref(&src), &root).unwrap();
        assert_eq!(manifest.len(), 1);
        assert!(
            cache.state_path().parent().unwrap().exists(),
            "MirrorCache::new 即 mkdir -p（C-9 证据）"
        );
        assert!(prior.is_none(), "无 state.json → 全新会话");

        let mut state = SessionState::new(
            "sess-assemble-b",
            CHUNK_SIZE,
            vec![aerofold_send::FileState::from_entry(&manifest[0])],
        );
        state.store_atomic(&cache.state_path()).unwrap();
        let (_, _, prior) =
            assemble_transfer("sess-assemble-b", std::slice::from_ref(&src), &root).unwrap();
        let prior = prior.expect("预置 state 必被载入");
        assert_eq!(prior.session_id, "sess-assemble-b");
        assert_eq!(
            prior.files[0].size, manifest[0].size,
            "prior 与 manifest 同源"
        );

        std::fs::remove_dir_all(&root).ok();
    }

    /// C-2 connect 参数构造层（逐试序/尾错获胜）：票用语法合法可解析的 host 形态
    /// （payload 只需 sid 32hex+role——客户端不验签，transport-relay jwt.rs R1-RA13）；
    /// 两端点各含可辨错误——URL1 本机环回拨号拒连（Io，即时返回零外网依赖），URL2
    /// 非 ws/wss scheme（connect.rs 先验拒绝 Upgrade）。尾错必为 URL2 的 scheme 错：
    /// 若循环止步 URL1，尾错应为拨号错——本断言即「逐试走完 + 尾错为准」的双重证据。
    /// 真连接面由 T6 live_smoke 背书（plan C-7/F10 口径）。
    #[tokio::test]
    async fn connect_loop_tries_all_tail_error_wins() {
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;
        use base64::Engine as _;
        let payload = br#"{"v":1,"sid":"0123456789abcdef0123456789abcdef","role":"host"}"#;
        let ticket = format!("h.{}.s", URL_SAFE_NO_PAD.encode(payload));
        let err = connect_first_available(
            &[
                "ws://127.0.0.1:9".to_string(), // 环回拒连：拨号层 Io（10s 超时兜底仍 Err）
                "ftp://127.0.0.1:9".to_string(), // scheme 先验：Upgrade
            ],
            &ticket,
            Some(50),
        )
        .await
        // RelayConn 无 Debug 派生——unwrap_err 前折叠 Ok 侧（同 T6 live_smoke 手法）
        .map(|_| ())
        .unwrap_err();
        assert!(err.contains("all 2 endpoints"), "全端点尝试计数: {err}");
        assert!(
            err.contains("unsupported scheme"),
            "尾错 = 末位端点错误（逐试序证据）: {err}"
        );
    }

    /// KI-063① 退避表形状（逐元组断言）：首轮不睡，轮间 1s/2s——表与主循环
    /// 消费解耦，改退避节奏只动 retry_delays 一处。
    #[test]
    fn retry_delays_shape() {
        let delays = retry_delays();
        assert_eq!(delays[0], None, "首轮即时，无前置退避");
        assert_eq!(
            delays[1],
            Some(std::time::Duration::from_secs(1)),
            "轮 0→1 间睡 1s"
        );
        assert_eq!(
            delays[2],
            Some(std::time::Duration::from_secs(2)),
            "轮 1→2 间睡 2s"
        );
    }

    /// KI-063① 尾错格式契约（C-C 逐字）：空端点表不触网，但外层 3 轮照跑，
    /// 轮间退避仍睡 1+2s——该用例预期耗时 ≈3s 属正常（裁定留痕：brief 优先于
    /// rust-testing「测试禁真实 sleep」）。逐字断言 = 0 端点 + 空 last_err +
    /// 尾冒号空格，任何格式漂移在此现形。
    #[tokio::test]
    async fn tail_error_format_unchanged() {
        let err = connect_first_available(&[], "h.x.s", None)
            .await
            .map(|_| ()) // RelayConn 无 Debug 派生——unwrap_err 前折叠 Ok 侧（同上判例）
            .unwrap_err();
        assert_eq!(
            err, "relay connect failed on all 0 endpoints: ",
            "尾错格式逐字不变（契约 C-C）"
        );
    }

    // ---- KI-063②（契约 C-A/C-D）：专用错误码面——coded 构造器 + build manifest 分流 ----

    /// 契约 C-A：coded 构造器把码面原样落 CmdError.code——专用码（SOURCE_LOST 等）
    /// 与 INTERNAL_ERROR 兜底码的构造分叉在此锁死。
    #[test]
    fn coded_constructor_sets_code() {
        assert_eq!(CmdError::coded("SOURCE_LOST", "x").code, "SOURCE_LOST");
    }

    /// 契约 C-D：NotFound 判据唯一 = io kind（合成错误直打 mapper，零平台分叉——
    /// 不信目录读错误的平台差异）→ SOURCE_LOST 专用码。
    #[test]
    fn manifest_err_mapper_maps_not_found() {
        let e = manifest_err_mapper(SendError::Io(std::io::Error::from(
            std::io::ErrorKind::NotFound,
        )));
        assert_eq!(e.code, "SOURCE_LOST");
    }

    /// C-D 反例（Review Focus 3）：非 NotFound 的 Io 错保持 INTERNAL_ERROR——
    /// 权限等本地 I/O 错不许误标 SOURCE_LOST（专用码只收编「源缺失」）。
    #[test]
    fn manifest_err_mapper_keeps_internal_for_other_io() {
        let e = manifest_err_mapper(SendError::Io(std::io::Error::from(
            std::io::ErrorKind::PermissionDenied,
        )));
        assert_eq!(e.code, "INTERNAL_ERROR");
    }

    /// 集成面：assemble_transfer 对不存在源文件返回 SOURCE_LOST——mapper 真实接线
    ///（assemble_transfer 的 build manifest map_err 落点）证据，非仅合成面单测。
    #[test]
    fn assemble_maps_missing_to_source_lost() {
        let root = temp_root("assemble-src-lost");
        let missing = root.join("no-such-source.bin");
        let err = assemble_transfer(
            "sess-assemble-src-lost",
            std::slice::from_ref(&missing),
            &root,
        )
        .unwrap_err();
        assert_eq!(err.code, "SOURCE_LOST");
        std::fs::remove_dir_all(&root).ok();
    }
}
