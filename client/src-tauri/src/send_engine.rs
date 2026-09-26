//! 壳层发送引擎组装（U-C-03 T1，plan C-2/C-3/C-9）：UI 触发 → manifest/镜像缓存 →
//! relay 建连 → `aerofold_send::run_send` 全环 → SendEvent 桥回（`send-event`）。
//!
//! 壳/核边界（GC3）：本模块 = 纯组装——窗口/重传/位图逻辑全在引擎内核
//! （crates/aerofold-send session.rs），此处零协议逻辑。实现形态两处裁定（任务指令
//! 要求 doc 注明）：
//! 1. 取消表 = 全局 `Mutex<HashMap>` 静态表而非 tauri State：`send_status`/`cancel_send`
//!    必须可无 AppHandle 调用（T3 触发闸幂等闸 + 单测直调），临界区全内存表操作无
//!    await，std Mutex 足矣（commands.rs presence 面同判例：进程内单例用 OnceLock 静态）。
//! 2. BridgeSink 直调安全性：`EventSink::on_event(&mut self)` 而 run_send 循环内持
//!    sink——引擎为单任务 select! 形态（session.rs 并发裁定），emit 与字节累计表都走
//!    &mut self，单线程直调成立，无需加锁。

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use aerofold_send::{
    build_manifest, run_send, EventSink, FileEntry, MirrorCache, SendConfig, SendError, SendEvent,
    SendReport, SessionState,
};
use aerofold_transport::ConnectOpts;
use aerofold_transport_relay::{connect_with_params, Params};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;

use crate::commands::CmdError;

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

// ---- C-2 事件桥（BridgeSink） ----

/// 引擎事件 → Tauri emit + 壳层字节累计（C-2）。
/// `EventSink::on_event(&mut self)` 直调安全性见模块 doc 裁定 2。
pub struct BridgeSink {
    app: AppHandle,
    /// 字节累计表：(file_id, chunk_index) → 该分片字节数。引擎 inflight 门保证每键恰发
    /// 一次 ChunkConfirmed（session.rs apply_acks），直累安全无重复；末帧以
    /// send-report.bytes_confirmed 校正（C-2）。
    progress: HashMap<(u8, u32), u64>,
    /// manifest 尺寸快照：file_id → file_size（字节公式的第二输入；start_send 组装期灌入）。
    sizes: HashMap<u8, u64>,
}

impl BridgeSink {
    fn new(app: AppHandle, manifest: &[FileEntry]) -> Self {
        BridgeSink {
            app,
            progress: HashMap::new(),
            sizes: manifest.iter().map(|e| (e.file_id, e.size)).collect(),
        }
    }

    /// 壳层口径已确认字节合计：T2 relay-usage 上报（C-5 Err 分支取累计表当前值，彩排
    /// F14）的消费位——Ok 分支以 send-report.bytes_confirmed 为准（引擎权威口径）。
    pub fn confirmed_bytes(&self) -> u64 {
        self.progress.values().sum()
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
            accumulate_chunk(&mut self.progress, &self.sizes, file_id, chunk_index);
        }
        // emit 失败吞（C-2：事件非关键路径，背压面直接丢弃——通知语义禁拖慢发送环）
        let _ = self.app.emit(SEND_EVENT, SafePayload::from(ev));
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
        *progress.entry((file_id, chunk_index)).or_insert(0) +=
            chunk_byte_len(*size, chunk_index, CHUNK_SIZE);
    }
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

// ---- C-2 组装入口 + C-9 cache_root ----

/// 组装发送会话（C-2 逐字流程）：manifest → 镜像缓存 → 恢复态 → relay 建连 →
/// spawn select! 全环。纯组装（GC3）：窗口/重传/位图逻辑全在引擎内核。
#[allow(clippy::too_many_arguments)] // C-4 命令面 send_start 八参逐字，禁为 lint 凑结构体改签名
pub async fn start_send(
    app: AppHandle,
    session_id: String,
    ticket: String,
    relay_urls: Vec<String>,
    sid: String,
    rate_hint: Option<u16>,
    file_paths: Vec<String>,
    cache_root: PathBuf,
) -> Result<(), CmdError> {
    // 防重入（组装层自保）：同会话运行中再 start = 双引擎共写同一镜像缓存目录；T3 触发闸
    // 有 send_status 幂等闸（C-4），此处为壳层最后防线。复用既有 INTERNAL_ERROR，不发明新码
    let short = short_id(&session_id);
    if sends().lock().unwrap().contains_key(&short) {
        return Err(CmdError::internal("send already running for this session"));
    }
    // sid（relay offer 的 relay 会话 id）：T1 组装面零消费点——ticket JWT 已绑定 sid
    //（transport-relay jwt::parse_ticket），ConnectOpts 无该字段；按 plan C-2 钉定签名保留参数位
    let _ = sid;

    let paths: Vec<PathBuf> = file_paths.iter().map(PathBuf::from).collect();
    let manifest = build_manifest(&paths, CHUNK_SIZE)
        .map_err(|e| CmdError::internal(format!("build manifest: {e}")))?;
    // C-9：MirrorCache::new 即 mkdir -p 会话目录；state.json 存在则恢复——一致性校验在
    // 引擎侧（run_send check_prior，不符 = StateCorrupt 终局），壳层不预判
    let cache = MirrorCache::new(&cache_root, &session_id)
        .map_err(|e| CmdError::internal(format!("mirror cache: {e}")))?;
    let prior = SessionState::load(&cache.state_path())
        .map_err(|e| CmdError::internal(format!("load state: {e}")))?;

    // 建连（裁定 D-C2/彩排 F2）：具体类型 API connect_with_params——RelayConn 具体
    // 类型有 Unpin 可传 run_send，`Transport::connect` 的 Box<dyn TransportConn> 没有；
    // relay_urls 逐个尝试，全败返错（尾错为准，供排障）
    let mut conn = None;
    let mut last_err = String::new();
    for url in &relay_urls {
        let opts = ConnectOpts {
            url: url.clone(),
            ticket: ticket.clone(),
            hint_mbps: rate_hint,
            resolve: None,
        };
        match connect_with_params(opts, Params::default()).await {
            Ok(c) => {
                conn = Some(c);
                break;
            }
            Err(e) => last_err = e.to_string(),
        }
    }
    let conn = conn.ok_or_else(|| {
        CmdError::internal(format!(
            "relay connect failed on all {} endpoints: {last_err}",
            relay_urls.len()
        ))
    })?;

    // 先在册后 spawn：start_send 返回即 running（T3 触发闸时序判据 R-3）
    let (cancel_tx, cancel_rx) = oneshot::channel::<()>();
    sends().lock().unwrap().insert(
        short.clone(),
        SendHandle {
            cancel: cancel_tx,
            session_short: short.clone(),
        },
    );
    let sink = BridgeSink::new(app.clone(), &manifest);
    tokio::spawn(async move {
        tokio::select! {
            // 取消臂：胜出即 drop run_send future = abandoned（镜像/state 保留——与 C-9
            // 例外三变体同款恢复语义）；终态落账幂等（cancel_send 可能已先迁）
            _ = cancel_rx => mark_done(&short),
            // 终态臂：send-report 载荷（C-3 终两行）+ relay-usage 上报钩子位（C-5，T2 填）
            r = run_send(conn, &session_id, manifest, cache, prior, SendConfig::default(), sink) => {
                mark_done(&short);
                // TODO(U-C-03 T2): relay-usage 上报（C-5 定案：通知语义轻退避 1s/4s/16s ≤3 次；
                // bytes = Ok→report.bytes_confirmed / Err→BridgeSink 累计表当前值（届时把表
                // 提为 Arc<Mutex> 跨终态共享）；bytes==0 跳过不上报；取消（abandoned）不上报）
                let _ = app.emit(SEND_EVENT, report_payload(r));
            }
        }
    });
    Ok(())
}

/// cache_root 派生（C-9）：与 commands.rs::resolve_identity_dir 同源三分支形态——
/// `AEROFOLD_IDENTITY_DIR` env 非空优先（单测/注入通道），否则 `{app_data_dir}`；
/// 身份目录 = base/aerofold，本缓存根 = base/mirror-cache（同 base 异子目录；FR-6.17
/// 缓存不与接收路径共用——本端无接收路径，天然满足）。app_data_dir 解析失败（沙盒/
/// 配置异常）降级 temp 目录：助手返回 PathBuf 不上抛，禁 panic 拖垮命令壳。
pub fn default_cache_root(app: &AppHandle) -> PathBuf {
    if let Ok(dir) = std::env::var("AEROFOLD_IDENTITY_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir).join("mirror-cache");
        }
    }
    let base = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("aerofold-mirror-base"));
    base.join("mirror-cache")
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

    /// 累计表（C-2）：逐 ChunkConfirmed 累加，合计 = 文件全量；快照缺键静默跳过。
    #[test]
    fn accumulate_reconstructs_file_bytes() {
        let mut sizes = HashMap::new();
        sizes.insert(0u8, 8 * MIB + 100);
        let mut progress = HashMap::new();
        accumulate_chunk(&mut progress, &sizes, 0, 0);
        accumulate_chunk(&mut progress, &sizes, 0, 1);
        let total: u64 = progress.values().sum();
        assert_eq!(total, 8 * MIB + 100);
        // 未知 file_id（快照缺失，防御面）不 panic 不入表
        accumulate_chunk(&mut progress, &sizes, 9, 0);
        assert_eq!(progress.len(), 2);
    }

    /// 取消+状态组装层（C-2/C-4）：running → cancel 信号送达 → done；幂等取消 false；
    /// 未知会话 idle；G4 短号 = 前 8 字符。不经 start_send（那需真建连，连接级由 T6
    /// live_smoke + U-C-02 九集成场景背书，plan C-7/彩排 F10 口径）。
    #[test]
    fn cancel_and_status_lifecycle() {
        // 纳秒后缀防并行测试互踩（全局静态表；模式同 commands.rs temp_dir）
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
}
