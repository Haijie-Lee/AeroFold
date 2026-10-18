//! U-R-04 真链 e2e 件（plan docs/plans/2026-09-27-u-r-04-e2e-matrix-plan.md §4 C-1）。
//!
//! 五子命令，全链直调产品核心（register/pair/accept/relay-offer/建连/Noise/
//! run_send↔run_recv），零 mock、零 AppHandle（组装面 = live_smoke 判例 + C-1 配方，
//! 引擎协议帧全在 aerofold-send/recv 内核，本件只做编排 glue——禁复制产品逻辑）：
//!
//! - `selfloop --mode relay|strict --size-mib N --out DIR`：同机双设备经真服务器
//!   自环（boot 双身份 → temp key → pair → accept → 双 relay-offer → 建连 → 全环）。
//!   strict 档两侧均走生产面 `decide_connect_with_sock`（candidates 互推经 REST）。
//! - `sender PATH... --key KEY [--mode relay|strict] [--identity-dir DIR]`：跨机 host 腿
//!   （key 带外所得；--identity-dir=持久身份+镜像缓存随目录，与 resume 二腿同源前置）。
//! - `sender-resume PATH... --session-id ID --identity-dir DIR`：host 续传二腿（§4）。
//! - `receiver --out DIR [--key-ttl-min N] [--mode relay|strict] [--session-id ID]`：
//!   跨机 guest 腿（temp key plaintext 一次性 stderr 出示；session_id 无 REST 发现
//!   通道——服务端无 sessions 列表端点，从 --session-id 或 stdin 读入）。
//! - `loop --out DIR [--size-mib N]`：回环自测，`memory_relay_pair` 双 conn 同进程
//!   join! 全环，不涉网（T0 唯一本机可验证绿子命令，兼未来 CI 闸形态）。
//!
//! 终报 = stdout 单行 JSON：`{"result":"ok|error|blocked-env","mode":"relay|strict|
//! loop|cross","files":u32,"bytes_total":u64,"duration_millis":u64,"mbps":f64,
//! "errors":["错误码/变体名"],"path":"direct|relay|null","punch_ms":u64|null,
//! "fpx_ms":u64|null,"punch_timeouts":u64}`。punch_timeouts 值源=终报打印点统一读
//! strict_direct 全局计数（全腿含 cross 一致）；path/punch_ms/fpx_ms 仅 selfloop
//! 装配实际值，其余腿如实 null。errors 只取错误码/错误变体名（Io 的 Display 嵌绝对
//! 路径，禁全文）。blocked-env = register/auth/pair 阶段网络层失败形状（connect
//! refused/tls handshake/timeout——KI-018b 采样口径）。
//! G4：日志 sid/ticket 一律 %.8s（ticket 全程不落日志）；key plaintext 仅 receiver
//! 跨机档一次性 stderr。计时窗（吞吐口径）= run_send 起 → run_recv 终报止，
//! mbps = bytes×8/1024²/duration_s。
//! 完整性断言不引 blake3：RecvReport.files_verified/bytes_total 对账（引擎整文件
//! BLAKE3 复算已内建于 VERIFY 帧）。
//!
//! 服务器参数序：`--server` > env `AEROFOLD_SERVER_URL` > 壳层默认（commands::
//! server_base 单源）。
//!
//! 本件级错误码（非服务端契约码，为编排面自留判定标签，schema 允许变体名同形）：
//! `PRESENCE_OFFLINE`（注册成但 presence 30s 不在线 = WS 面被网络过滤）、
//! `CROSS_HANDSHAKE_TIMEOUT`（跨机带外交接/accept 轮询超时）、`INTEGRITY_MISMATCH`
//! （RecvReport 对账不符）。
//!
//! 执行（在 client/src-tauri 下）：
//!   `cargo run --example e2e loop --out <DIR>`
//!   `AEROFOLD_SERVER_URL=... cargo run --example e2e selfloop --mode relay --size-mib 8 --out <DIR>`

use std::io::Write as _;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aerofold_recv::{run_recv, RecvConfig, RecvError, RecvReport, VecSink as RecvVecSink};
use aerofold_send::{
    build_manifest, run_send, EventSink as SendEventSink, FileEntry, MirrorCache, SendConfig,
    SendError, SendEvent, SessionState, VecSink as SendVecSink,
};
use aerofold_transport::ConnectOpts;
use aerofold_transport_quic::conn::QuicConn;
use aerofold_transport_quic::punch::Role;
use aerofold_transport_relay::{connect_with_params, Params, RelayConn};
use aerofold_ui_lib::commands::register_device_core;
use aerofold_ui_lib::identity;
use aerofold_ui_lib::presence::{EventSink, PresenceCore, PresenceInfo, HEARTBEAT_PROD};
use aerofold_ui_lib::rest::{http_client, RestClient, RestError};
use aerofold_ui_lib::strict_direct::{
    decide_connect_with_sock, punch_timeout_count, push_peer_candidates, take_rx, Cand, Decision,
    DirectInfo, StrictOpts,
};
use serde::{Deserialize, Serialize};

const MIB: u64 = 1_048_576;
/// punch 竞速窗（live_smoke PUNCH_WINDOW_LIVE 同窗 8s：吸收真网 STUN 探测与 REST
/// RTT 抖动；生产壳内常量为 3s，本件走真网采样档取宽值，只影响失败路径耗时）。
const PUNCH_WINDOW: Duration = Duration::from_secs(8);
/// presence online 等待窗（live_smoke boot_device 判例同值）。
const PRESENCE_WAIT: Duration = Duration::from_secs(30);
/// 对端候选 GET 轮询间隔/上界（live_smoke CANDS_POLL 判例同值）。
const CANDS_POLL: Duration = Duration::from_millis(500);
const CANDS_POLL_MAX: Duration = Duration::from_secs(30);
/// 跨机带外交接窗（= temp key 缺省 ttl 600s 同量级：人抄 key→传 key→sender 起跑）。
const CROSS_WAIT: Duration = Duration::from_secs(600);
/// accept 后会话可见/状态轮询上界（GUARD 同 controller.rs 判例）。
const GUARD: Duration = Duration::from_secs(120);
/// memory relay duplex 缓冲（testutil 建议晋升用例 ≥128KiB；取 1MiB 降噪）。
const LOOP_BUF: usize = 1024 * 1024;

const USAGE: &str = "用法:
  e2e loop --out DIR [--size-mib N]
  e2e selfloop --out DIR [--mode relay|strict] [--size-mib N] [--server URL]
  e2e sender PATH... --key KEY [--mode relay|strict] [--identity-dir DIR] [--server URL]
  e2e sender-resume PATH... --session-id ID --identity-dir DIR [--mode relay|strict] [--server URL]
  e2e receiver --out DIR [--key-ttl-min N] [--mode relay|strict] [--session-id ID] [--server URL]";

// ---- 终报（C-1 schema 逐字段；字段序 = JSON 序） ----

#[derive(Serialize, Default)]
struct Report {
    result: &'static str,
    mode: &'static str,
    files: u32,
    bytes_total: u64,
    // 引擎 bytes_total 为「含再确认」口径（crates/aerofold-recv/src/session.rs:236-241 设计行为），差额即重传
    // 字节；恒在字段——非 assert 路径（validation/cross 腿）无 want 口径，一律 0。
    retransmit_bytes: u64,
    duration_millis: u64,
    mbps: f64,
    errors: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    skipped: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resumed: Option<bool>,
    // K11 四键（LAN 可观测终报，逐字键名）：键恒在场——path/punch_ms/fpx_ms 未知档
    // serde 出 null（T4/T5 判据=键在场），punch_timeouts 值源=strict_direct 全局计数
    // （GC5 单源，终报打印点统一读数、全腿含 cross 一致）；path/punch_ms/fpx_ms
    // 实际值装配仅在 selfloop 两模式终报（plan T3 步 2），loop/cross 腿的 path
    // 观测面在 UI K9/K10，此处如实 null。
    path: Option<&'static str>,
    punch_ms: Option<u64>,
    fpx_ms: Option<u64>,
    punch_timeouts: u64,
}

/// 吞吐口径：bytes×8 bit / 1024² = Mbit，除以秒（窗为 0 时按 1ms 计防除零）。
fn mbps_of(bytes: u64, dur_ms: u64) -> f64 {
    let s = dur_ms.max(1) as f64 / 1000.0;
    bytes as f64 * 8.0 / s / (1024.0 * 1024.0)
}

fn ok_report(mode: &'static str, files: u32, bytes: u64, retransmit: u64, dur_ms: u64) -> Report {
    Report {
        result: "ok",
        mode,
        files,
        bytes_total: bytes,
        retransmit_bytes: retransmit,
        duration_millis: dur_ms,
        mbps: mbps_of(bytes, dur_ms),
        errors: Vec::new(),
        ..Default::default()
    }
}

fn fail_report(
    mode: &'static str,
    blocked: bool,
    code: String,
    dur_ms: u64,
    files: u32,
    bytes: u64,
    retransmit: u64,
) -> Report {
    Report {
        result: if blocked { "blocked-env" } else { "error" },
        mode,
        files,
        bytes_total: bytes,
        retransmit_bytes: retransmit,
        duration_millis: dur_ms,
        mbps: mbps_of(bytes, dur_ms),
        errors: vec![code],
        ..Default::default()
    }
}

/// 单次运行进度收口（mode + 已得计数 + 计时起点），失败路径取当下计数如实出报。
struct Run {
    mode: &'static str,
    started: Instant,
    files: u32,
    bytes: u64,
}

impl Run {
    fn new(mode: &'static str) -> Run {
        Run {
            mode,
            started: Instant::now(),
            files: 0,
            bytes: 0,
        }
    }
    fn ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }
    fn fail(&self, blocked: bool, code: String) -> Report {
        // Run 只收当下计数、无 want 口径——失败路径恒走非 assert 档，retransmit 记 0
        let mut rep = fail_report(
            self.mode,
            blocked,
            code,
            self.ms(),
            self.files,
            self.bytes,
            0,
        );
        // K11 值源纪律：punch_timeouts 读全局计数如实累计（GC4 进程级、未打洞档恒 0），
        // step! 中途失败（含 strict punch_timeout）也键在场且值不归零
        rep.punch_timeouts = punch_timeout_count();
        rep
    }
}

/// 中途失败收口宏：StageErr = (blocked, code)；错误路径即出终报并退出子命令流。
macro_rules! step {
    ($run:expr, $e:expr) => {
        match $e {
            Ok(v) => v,
            Err(err) => return $run.fail(err.0, err.1),
        }
    };
}

type StageErr = (bool, String);

// ---- 错误码抽取（只取变体名/错误码；Display 全文禁入终报——Io 嵌绝对路径） ----

fn send_err_code(e: &SendError) -> &'static str {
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

fn recv_err_code(e: &RecvError) -> &'static str {
    match e {
        RecvError::Io(_) => "Io",
        RecvError::Protocol(_) => "Protocol",
        RecvError::Timeout(_) => "Timeout",
        RecvError::VerifyFailed { .. } => "VerifyFailed",
        RecvError::StoreError(_) => "StoreError",
        RecvError::StateCorrupt(_) => "StateCorrupt",
    }
}

fn rest_err_code(e: &RestError) -> String {
    match e {
        // 服务端错误信封码为权威；信封缺失按状态位本地兜底（commands.rs fallback 同口径）
        RestError::Status { status, code, .. } => code.clone().unwrap_or_else(|| match status {
            400 => "VALIDATION_FAILED".to_string(),
            401 => "DEVICE_AUTH_FAILED".to_string(),
            404 => "SESSION_NOT_FOUND".to_string(),
            429 => "RATE_LIMITED".to_string(),
            _ => "INTERNAL_ERROR".to_string(),
        }),
        RestError::Transport(_) => "Transport".to_string(),
    }
}

/// blocked-env 判定：仅传输层失败形状（Status = 服务端真实应答，非网络过滤）。
fn rest_net_blocked(e: &RestError) -> bool {
    match e {
        RestError::Status { .. } => false,
        RestError::Transport(m) => net_shape(m),
    }
}

/// 网络层失败形状（KI-018b 采样口径：connect refused/tls handshake/timeout 家族）。
fn net_shape(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    [
        "error sending request",
        "connect",
        "refused",
        "timed out",
        "timeout",
        "tls",
        "certificate",
        "handshake",
        "dns",
    ]
    .iter()
    .any(|k| m.contains(k))
}

// ---- REST 载荷形状（server 契约子集；未知字段 serde 忽略） ----

#[derive(Deserialize)]
struct KeyCreated {
    key_id: String,
    plaintext: String,
}

#[derive(Deserialize)]
struct KeyListItem {
    key_id: String,
    state: String,
}

#[derive(Deserialize)]
struct KeyListResp {
    #[serde(default)]
    keys: Vec<KeyListItem>,
}

#[derive(Deserialize)]
struct PairPrepareResp {
    online: bool,
    need_confirm: bool,
}

#[derive(Deserialize)]
struct PairCreated {
    session_id: String,
    state: String,
}

#[derive(Deserialize)]
struct SessionInfo {
    state: String,
}

/// relay-offer 载荷（live_smoke RelayOffer 同形：ticket 不落任何日志，G4）。
#[derive(Deserialize)]
struct RelayOffer {
    sid: String,
    ticket: String,
    relay_urls: Vec<String>,
    /// strict 档 decide_connect 探测输入（非 CLI 来源，C-1 钉死）。
    #[serde(default)]
    stun_servers: Vec<String>,
}

#[derive(Deserialize)]
struct PeerCands {
    #[serde(default)]
    candidates: Vec<Cand>,
}

#[derive(Deserialize)]
struct ErrorEnvelope {
    error: String,
}

// ---- CLI（手卷解析，禁为此引 clap） ----

struct Cli {
    cmd: String,
    server: Option<String>,
    mode: String,
    size_mib: u64,
    out: Option<PathBuf>,
    key_ttl_min: u64,
    files: Vec<PathBuf>,
    key: Option<String>,
    session_id: Option<String>,
    identity_dir: Option<PathBuf>,
}

fn arg_of(raw: &[String], i: usize, name: &str) -> Result<String, String> {
    raw.get(i)
        .cloned()
        .ok_or_else(|| format!("missing value for {name}\n{USAGE}"))
}

fn parse_args(raw: &[String]) -> Result<Cli, String> {
    if raw.is_empty() || raw[0].starts_with("--") {
        return Err(USAGE.to_string());
    }
    let mut cli = Cli {
        cmd: raw[0].clone(),
        server: None,
        mode: "relay".to_string(),
        size_mib: 8,
        out: None,
        key_ttl_min: 10,
        files: Vec::new(),
        key: None,
        session_id: None,
        identity_dir: None,
    };
    let mut i = 1;
    while i < raw.len() {
        match raw[i].as_str() {
            "--server" => {
                i += 1;
                cli.server = Some(arg_of(raw, i, "--server")?);
            }
            "--mode" => {
                i += 1;
                cli.mode = arg_of(raw, i, "--mode")?;
            }
            "--size-mib" => {
                i += 1;
                cli.size_mib = arg_of(raw, i, "--size-mib")?
                    .parse()
                    .map_err(|_| "--size-mib 需正整数\n{USAGE}".to_string())?;
            }
            "--out" => {
                i += 1;
                cli.out = Some(PathBuf::from(arg_of(raw, i, "--out")?));
            }
            "--key-ttl-min" => {
                i += 1;
                cli.key_ttl_min = arg_of(raw, i, "--key-ttl-min")?
                    .parse()
                    .map_err(|_| "--key-ttl-min 需正整数\n{USAGE}".to_string())?;
            }
            "--key" => {
                i += 1;
                cli.key = Some(arg_of(raw, i, "--key")?);
            }
            "--session-id" => {
                i += 1;
                cli.session_id = Some(arg_of(raw, i, "--session-id")?);
            }
            "--identity-dir" => {
                i += 1;
                cli.identity_dir = Some(PathBuf::from(arg_of(raw, i, "--identity-dir")?));
            }
            other => cli.files.push(PathBuf::from(other)),
        }
        i += 1;
    }
    Ok(cli)
}

/// 服务器参数序（C-1 + AN-10 T2）：--server > 身份目录 override > env > 壳层默认。
/// effective_server_base_in_dir = override 优先回退 env/常量（commands.rs 单源），
/// CLI 包一层即得全序；identity_dir 未传时无 override 可读，落 env/常量链。
fn resolve_server(cli: &Cli) -> String {
    if let Some(s) = &cli.server {
        if !s.is_empty() {
            return s.clone();
        }
    }
    match &cli.identity_dir {
        Some(dir) => aerofold_ui_lib::commands::effective_server_base_in_dir(dir),
        None => aerofold_ui_lib::commands::server_base(),
    }
}

/// relay 档发送参数（KI-021）：ack_timeout 自默认 10s 放宽到 90s。
/// 根因链：RelayConn::poll_write 是「受理即返回」的异步投递语义（conn.rs 注释钉死），
/// 引擎的 inflight.sent_at 记的是本地入队时刻；而单分片 8MiB 在中继 shaper
/// （R0=750KB/s 爬坡）+ CREDIT 泵 pacing 下单向交付 ~12-15s > 10s——ack_timeout
/// 必然在分片仍在途时到期，触发整分片 8MiB 冗余重传。重传 bulk 在同一字节流里
/// 排在后续 DONE/VERIFY 控制帧前面，把 VERIFY 到达推迟 ~一个 pass 时长，撞爆
/// verify_wait_timeout(15s) → Timeout("verify wait") → 会话双亡（对端 Io/PEER_GONE）。
/// 90s 推导：worst case 在途 = window(4)×chunk(8MiB)=32MiB ÷ shaper 底速 750KB/s
/// ≈ 45s，×2 余量。重传通道保留（retry_max 不动）：中继是 TCP 可靠流，分片不会
/// 「在途丢失」，真停滞由连接级看门狗（45s）先行终结，90s 不放大真故障恢复时延。
/// selfloop strict（localhost QUIC 即达）与 loop（内存双工）不适用本放宽；跨机 strict
/// （真网 QUIC，档 B 蜂窝上行 <840KB/s）低带宽路径同样会在途超 10s，同本放宽。
fn relay_send_config() -> SendConfig {
    SendConfig {
        ack_timeout: Duration::from_secs(90),
        ..SendConfig::default()
    }
}

// K11 四键使 Report 过 clippy large_err 阈值（128B）——失败终报按值流转是本件既有
// 编排形状（step!/Run::fail 同型），Box<Report> 化属纯 churn，局部放行。
#[allow(clippy::result_large_err)]
fn require_out(cli: &Cli, mode: &'static str) -> Result<PathBuf, Report> {
    cli.out
        .clone()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| fail_report(mode, false, "VALIDATION_FAILED".to_string(), 0, 0, 0, 0))
}

#[allow(clippy::result_large_err)] // 同 require_out：Err=Report 按值流转既有形状
fn require_mode(cli: &Cli, mode: &'static str) -> Result<bool, Report> {
    match cli.mode.as_str() {
        "relay" => Ok(false),
        "strict" => Ok(true),
        _ => Err(fail_report(
            mode,
            false,
            "VALIDATION_FAILED".to_string(),
            0,
            0,
            0,
            0,
        )),
    }
}

// ---- 编排 glue（live_smoke 判例重写；测试辅助不可 import，直调同一批 pub 核心） ----

/// GC4 脱敏：%.8s 截断形态。
fn trunc8(s: &str) -> String {
    s.chars().take(8).collect()
}

fn unix_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock before epoch")
        .as_nanos()
}

/// UUID v4 形态手卷（strict_direct idem_key 同 idiom——禁为此引 uuid dep）。
fn new_uuid() -> String {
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

/// 自环/跨机一次性身份目录（live_smoke loopback_dir 同 idiom：temp + nanos 唯一）。
/// Err = "Io"：目录建不出按错误码 fail 终报（Result 传播，禁 expect panic 无终报退出）。
fn temp_id_dir(tag: &str) -> Result<PathBuf, StageErr> {
    let d = std::env::temp_dir().join(format!("aerofold-e2e-id-{tag}-{}", unix_nanos()));
    std::fs::create_dir_all(&d).map_err(|_| (false, "Io".to_string()))?;
    Ok(d)
}

/// 镜像缓存根（send_engine cache_root_from 同序：env 非空 > temp 兜底；
/// AppHandle 分支在无头件结构性缺席）。
fn cache_root() -> PathBuf {
    match std::env::var("AEROFOLD_IDENTITY_DIR") {
        Ok(d) if !d.is_empty() => PathBuf::from(d).join("mirror-cache"),
        _ => std::env::temp_dir().join("aerofold-e2e-mirror-cache"),
    }
}

/// N MiB 测试文件（--size-mib 个 1 MiB 伪随机块单文件；块级重填压去重/压缩面）。
fn gen_test_file(path: &Path, size_mib: u64) -> std::io::Result<()> {
    use rand::RngCore;
    let mut f = std::fs::File::create(path)?;
    let mut block = vec![0u8; MIB as usize];
    let mut rng = rand::thread_rng();
    for _ in 0..size_mib {
        rng.fill_bytes(&mut block);
        f.write_all(&block)?;
    }
    f.flush()
}

struct Device {
    dir: PathBuf,
    #[allow(dead_code)] // device_id 仅日志/排障消费，链路用 token
    device_id: String,
    token: String,
}

#[derive(Default)]
struct StateSink(Mutex<bool>);

impl EventSink for StateSink {
    fn emit_status(&self, p: PresenceInfo) {
        *self.0.lock().expect("sink poisoned") = p.online;
    }
}

impl StateSink {
    fn online(&self) -> bool {
        *self.0.lock().expect("sink poisoned")
    }
}

/// 单设备引导（live_smoke boot_device 判例：独立 temp dir 注册链 + presence 在线）。
/// identity_dir 在则复用持久目录（identity.json 在则注册幂等短路 → device_id/token 稳定）。
/// Err = (blocked, code)：register 网络层失败形状 / presence 30s 不在线（WS 面被滤）
/// 均归 blocked-env（KI-018b 采样口径）。
async fn boot_device(
    tag: &str,
    client: &reqwest::Client,
    server: &str,
    identity_dir: Option<PathBuf>,
) -> Result<Device, StageErr> {
    let dir = match identity_dir {
        Some(d) => d,
        None => temp_id_dir(tag)?,
    };
    let info = register_device_core(client, &dir, server)
        .await
        .map_err(|e| (net_shape(&format!("{} {}", e.code, e.message)), e.code))?;
    let sink = Arc::new(StateSink::default());
    let core = PresenceCore::new(sink.clone(), HEARTBEAT_PROD);
    let (d, c, s) = (dir.clone(), client.clone(), server.to_string());
    tokio::spawn(async move { core.run(&c, &d, &s).await });
    let deadline = Instant::now() + PRESENCE_WAIT;
    while !sink.online() {
        if Instant::now() >= deadline {
            return Err((true, "PRESENCE_OFFLINE".to_string()));
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let token = identity::load_or_none(&dir)
        .ok()
        .flatten()
        .map(|i| i.token)
        .ok_or((false, "IDENTITY_MISSING".to_string()))?;
    eprintln!("[e2e] {tag} online device_id={}", trunc8(&info.device_id));
    Ok(Device {
        dir,
        device_id: info.device_id,
        token,
    })
}

/// 接收端临时密钥（temp；ttl 秒范围对齐服务端 60–3600）。
async fn create_temp_key(
    rest: &RestClient,
    token: &str,
    ttl_seconds: u64,
) -> Result<KeyCreated, StageErr> {
    rest.post_json(
        "/api/v1/receive/keys",
        &serde_json::json!({ "type": "temp", "ttl_seconds": ttl_seconds }),
        Some(token),
    )
    .await
    .map_err(|e| (rest_net_blocked(&e), rest_err_code(&e)))
}

/// pair/prepare → pair（强制 Idempotency-Key 头，缺头 400——idempotency.go 出口①）。
/// key 由调用方提供：selfloop = guest temp key；sender = --key（receiver 带外所得，
/// C-1 交接契约——sender 不建新 key、不代 accept）。文件清单 = 发送清单
/// （rel_path+size，server 落 files 行，单批上限 = 服务端 MaxBatchFiles）。
/// Err = (blocked, code)：prepare/pair 属 pair 阶段，传输层失败形状归 blocked-env。
async fn pair_with_key(
    client: &reqwest::Client,
    server: &str,
    host_token: &str,
    key_plaintext: &str,
    manifest: &[FileEntry],
) -> Result<String, StageErr> {
    let rest = RestClient::new(client.clone(), server);

    // pairPrepare 预检（guest 在线 + temp need_confirm）
    let prep: PairPrepareResp = rest
        .post_json(
            "/api/v1/pair/prepare",
            &serde_json::json!({ "key": key_plaintext }),
            Some(host_token),
        )
        .await
        .map_err(|e| (rest_net_blocked(&e), rest_err_code(&e)))?;
    if !prep.online {
        return Err((false, "RECEIVER_OFFLINE".to_string()));
    }
    if !prep.need_confirm {
        return Err((false, "VALIDATION_FAILED".to_string()));
    }

    // pair（Idempotency-Key 强制头，缺头 400——idempotency.go 出口①）
    let files_json: Vec<serde_json::Value> = manifest
        .iter()
        .map(|f| serde_json::json!({ "rel_path": f.name, "size": f.size }))
        .collect();
    let resp = client
        .post(format!("{server}/api/v1/pair"))
        .bearer_auth(host_token)
        .header("Idempotency-Key", new_uuid())
        .json(
            &serde_json::json!({ "key": key_plaintext, "files": files_json, "ipv6_enabled": true }),
        )
        .send()
        .await
        .map_err(|e| (net_shape(&e.to_string()), "Transport".to_string()))?;
    let status = resp.status();
    // errors 纪律：只收错误码，Display 全文禁入终报
    let body = resp
        .text()
        .await
        .map_err(|_| (false, "Transport".to_string()))?;
    if !status.is_success() {
        let code = serde_json::from_str::<ErrorEnvelope>(&body)
            .ok()
            .map(|e| e.error)
            .unwrap_or_else(|| format!("HTTP_{}", status.as_u16()));
        return Err((false, code));
    }
    let created: PairCreated =
        serde_json::from_str(&body).map_err(|_| (false, "VALIDATION_FAILED".to_string()))?;
    if created.state != "pending" {
        return Err((false, "SESSION_STATE_CONFLICT".to_string()));
    }
    let session_id = created.session_id;
    eprintln!("[e2e] pair pending session_id={}", trunc8(&session_id));
    Ok(session_id)
}

/// receiver 专属 accept（同步点 = 自身 200；key 由此 consumed，G4：无敏感值落日志）。
async fn accept_session(
    rest: &RestClient,
    guest_token: &str,
    session_id: &str,
) -> Result<(), StageErr> {
    let _: serde_json::Value = rest
        .post_json(
            &format!("/api/v1/sessions/{session_id}/accept"),
            &serde_json::json!({}),
            Some(guest_token),
        )
        .await
        .map_err(|e| (rest_net_blocked(&e), rest_err_code(&e)))?;
    eprintln!("[e2e] acceptSession → accepted sid={}", trunc8(session_id));
    Ok(())
}

/// 本侧 relay-offer（GET 幂等兜底：重铸同 sid 新 jti/exp；ticket 不落日志）。
async fn fetch_offer(
    rest: &RestClient,
    token: &str,
    session_id: &str,
) -> Result<RelayOffer, StageErr> {
    let path = format!("/api/v1/sessions/{session_id}/relay-offer");
    rest.get_json(&path, token)
        .await
        .map_err(|e| (rest_net_blocked(&e), rest_err_code(&e)))
}

/// relay 建连（重试吸收跨进程 attach 时序：responder 先挂等 M1，10s 握手窗/次）。
/// url/ticket 持所有权：guest 腿恒经 tokio::spawn 先挂（responder 时序），future 须
/// 'static，禁借 offer 局部。
async fn connect_relay(url: String, ticket: String, attempts: u32) -> Result<RelayConn, StageErr> {
    let mut last: Option<StageErr> = None;
    for i in 0..attempts {
        if i > 0 {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        // 循环内 clone：仅重试路径付出拷贝代价（attempts ≤5，参数均为短串）
        match connect_with_params(
            ConnectOpts {
                url: url.clone(),
                ticket: ticket.clone(),
                hint_mbps: None,
                resolve: None,
            },
            Params::default(),
        )
        .await
        {
            Ok(c) => return Ok(c),
            Err(e) => {
                let code = transport_err_code(&e);
                eprintln!("[e2e] relay connect attempt {} failed: {code}", i + 1);
                last = Some((false, code.to_string()));
            }
        }
    }
    Err(last.expect("attempts >= 1"))
}

fn transport_err_code(e: &aerofold_transport::TransportError) -> &'static str {
    use aerofold_transport::TransportError;
    match e {
        TransportError::Upgrade(_) => "Upgrade",
        TransportError::Handshake(_) => "Handshake",
        TransportError::Credit => "Credit",
        TransportError::Closed(_) => "Closed",
        TransportError::Io(_) => "Io",
        TransportError::Timeout => "Timeout",
    }
}

/// 对端候选发现通道（live_smoke poll_peer_cands + 喂面合并）：GET /candidates 恒
/// 200 返回对端累计表；仅取 lan/ipv4_srflx 且 IPv4 可解析项喂 push_peer_candidates。
/// 轮询至对端候选可见即返回（超时静默退出——decide 侧以 punch_timeout 如实分类）。
/// 参数持所有权：本函数恒经 tokio::spawn 挂后台，future 须 'static。
async fn feed_peer_candidates(rest: RestClient, token: String, session_id: String, leg: &str) {
    let path = format!("/api/v1/sessions/{session_id}/candidates");
    let deadline = Instant::now() + CANDS_POLL_MAX;
    loop {
        if let Ok(resp) = rest.get_json::<PeerCands>(&path, &token).await {
            let v4: Vec<Cand> = resp
                .candidates
                .into_iter()
                .filter(|c| {
                    (c.kind == "lan" || c.kind == "ipv4_srflx") && c.ip.parse::<Ipv4Addr>().is_ok()
                })
                .collect();
            if !v4.is_empty() {
                // push 失败仅空 session_id 一种形状（本链路 id 恒非空），静默收口同上
                if push_peer_candidates(
                    &session_id,
                    serde_json::to_value(&v4).expect("cands serialize"),
                )
                .is_ok()
                {
                    eprintln!("[e2e] {leg} fed {} peer candidates", v4.len());
                    return;
                }
                return;
            }
        }
        if Instant::now() >= deadline {
            return;
        }
        tokio::time::sleep(CANDS_POLL).await;
    }
}

/// strict 腿（生产面直调，recv_answer/send_engine 同一条七步流：候选生成/REST 上报/
/// punch race/FPX/QUIC 确立全在 decide_connect_with_sock 内，sock_override=None =
/// 生产自绑路径逐字）。Err.code ∈ 三分类码闭集，直接入终报 errors。
/// client 持所有权：guest 腿恒经 tokio::spawn 挂后台，future 须 'static。
async fn strict_leg(
    relay: RelayConn,
    opts: StrictOpts,
    client: reqwest::Client,
) -> Result<(QuicConn, DirectInfo), StageErr> {
    // 本会话候选腿先取（帧走通道缓冲/pending 桶双面，入场顺序无关）
    let rx = take_rx(&opts.session_id);
    match decide_connect_with_sock(
        true,
        false, // Strict 档（e2e 回环考确立路径；Prefer 回退面在 core 单测覆盖）
        relay,
        opts,
        rx,
        PUNCH_WINDOW,
        &client,
        None,
    )
    .await
    {
        // K1 观测面随产物出壳（T1 双参产物）：DirectInfo 供 selfloop 终报 K11 装配
        Ok(Decision::Direct(q, info, _)) => Ok((q, info)),
        // strict=true 恒返 Direct（decide_connect_with_sock 契约；防御臂不产出错误码）
        Ok(Decision::Relay(_, _)) | Ok(Decision::RelayReplay(_, _)) => {
            Err((false, "STRICT_DECIDE_RELAY".to_string()))
        }
        Err(e) => Err((false, e.code.to_string())),
    }
}

/// 发送面组装前半（C-1 配方：build_manifest 直调；产出即 pair 文件清单同源）。
/// 壳内私有组装件不在此调用——本件只做编排 glue，引擎协议帧全在 crate 内核。
fn manifest_of(paths: &[PathBuf]) -> Result<Vec<FileEntry>, StageErr> {
    // chunk 取 SendConfig::default().chunk_size 单源（C-1 配方逐字）
    let chunk = SendConfig::default().chunk_size;
    build_manifest(paths, chunk).map_err(|e| (false, send_err_code(&e).to_string()))
}

/// 发送面组装后半（C-1 配方：MirrorCache::new → SessionState::load 镜像恢复）。
/// session_id 由 pair 产出——cache 开门必然晚于清单，故两段拆分是会话生命周期使然。
/// identity_dir 在则镜像缓存随身份目录（resume 两腿 cache/prior 同源）；否则现状 env 面。
fn open_cache(
    identity_dir: Option<&Path>,
    session_id: &str,
) -> Result<(MirrorCache, Option<SessionState>), StageErr> {
    let root = identity_dir
        .map(|d| d.join("mirror-cache"))
        .unwrap_or_else(cache_root);
    let cache =
        MirrorCache::new(&root, session_id).map_err(|e| (false, send_err_code(&e).to_string()))?;
    // state.json 在则恢复（一致性校验在引擎 check_prior；壳层不预判——send_engine 同判）
    let prior = SessionState::load(&cache.state_path())
        .map_err(|e| (false, send_err_code(&e).to_string()))?;
    Ok((cache, prior))
}

/// 完整性断言（C-1：RecvReport 对账，不引 blake3——VERIFY 帧内建整文件复算）。
/// files 维度恒等不分档（失守记 FILES_UNVERIFIED——整文件校验未全过，查文件面）；
/// bytes 维度按 strict_bytes 分档：loop 内存对传无重传必须恒等（多计型缺陷不得被
/// loop 档放过），涉网档按引擎「含再确认」口径取下界（crates/aerofold-recv/src/session.rs:236-241 设计
/// 行为，差额=重传非失败）。INTEGRITY_MISMATCH 语义收窄=files 已过但字节不达
/// （防御位，不应出现）。返回 retransmit_bytes=saturating(bytes_total−want) 供
/// 终报恒在字段；不符记码入 errors（计数收口在调用方）。
fn assert_integrity(
    recv: &RecvReport,
    want_files: usize,
    want_bytes: u64,
    strict_bytes: bool,
    extra: &mut Vec<String>,
) -> u64 {
    let retransmit = recv.bytes_total.saturating_sub(want_bytes);
    if recv.files_verified != want_files {
        eprintln!(
            "[e2e] files unverified: {}/{}",
            recv.files_verified, want_files
        );
        extra.push("FILES_UNVERIFIED".to_string());
    }
    let bytes_ok = if strict_bytes {
        recv.bytes_total == want_bytes
    } else {
        recv.bytes_total >= want_bytes
    };
    // files 已失守时不再叠加字节码——FILES_UNVERIFIED 已指明查文件面
    if recv.files_verified == want_files && !bytes_ok {
        eprintln!(
            "[e2e] integrity mismatch: bytes {}/{} (strict={})",
            recv.bytes_total, want_bytes, strict_bytes
        );
        extra.push("INTEGRITY_MISMATCH".to_string());
    }
    retransmit
}

// ---- 子命令 ----

/// `loop`：memory_relay_pair 双 conn 同进程 join! 全环（不涉网；T0 判绿形态）。
async fn cmd_loop(cli: Cli) -> Report {
    let mut run = Run::new("loop");
    let out = match require_out(&cli, "loop") {
        Ok(p) => p,
        Err(rep) => return rep,
    };
    if cli.size_mib == 0 {
        return run.fail(false, "VALIDATION_FAILED".to_string());
    }
    // loop 不涉网：无 HTTP/REST 面（C-1：memory_relay_pair 双 conn 同进程全环）

    // 测试文件 + 清单（C-1 配方；产物落 temp，接收文件落 --out）
    let src = std::env::temp_dir().join(format!("aerofold-e2e-loop-src-{}.bin", unix_nanos()));
    step!(
        run,
        gen_test_file(&src, cli.size_mib).map_err(|_| (false, "Io".to_string()))
    );
    let session_id = new_uuid();
    let manifest = step!(run, manifest_of(std::slice::from_ref(&src)));
    let want_files = manifest.len();
    let want_bytes: u64 = manifest.iter().map(|f| f.size).sum();
    let (cache, prior) = step!(run, open_cache(None, &session_id));
    eprintln!(
        "[e2e] loop session_id={} size={want_bytes}B",
        trunc8(&session_id)
    );

    let (ra, rb) = aerofold_transport_quic::testutil::memory_relay_pair(LOOP_BUF);
    std::fs::create_dir_all(&out).ok();
    // 计时窗 = run_send 起 → run_recv 终报止（C-1 钉死；join! 双臂同起即窗起）
    let t0 = Instant::now();
    let (send_res, recv_res) = tokio::join!(
        run_send(
            Box::into_pin(ra),
            None::<tokio::io::DuplexStream>,
            &session_id,
            manifest,
            cache,
            prior,
            SendConfig::default(),
            SendVecSink::new(),
        ),
        run_recv(
            Box::into_pin(rb),
            out,
            Some(&session_id),
            RecvConfig::default(),
            RecvVecSink::new(),
        ),
    );
    let dur = t0.elapsed().as_millis() as u64;

    let mut errors: Vec<String> = Vec::new();
    // retransmit 仅 assert 路径赋值；send 先败等非 assert 收口自然保持 0
    let mut retransmit: u64 = 0;
    match send_res {
        Ok(rep) => {
            run.files = rep.files as u32;
            run.bytes = rep.bytes_confirmed;
        }
        Err(e) => errors.push(send_err_code(&e).to_string()),
    }
    match recv_res {
        Ok(rep) => {
            run.files = rep.files_verified as u32;
            run.bytes = rep.bytes_total;
            // loop=内存对传无重传，字节恒等档（多计型缺陷在此抓）
            retransmit = assert_integrity(&rep, want_files, want_bytes, true, &mut errors);
        }
        Err(e) => errors.push(recv_err_code(&e).to_string()),
    }
    let _ = std::fs::remove_file(&src);
    if errors.is_empty() {
        ok_report("loop", run.files, run.bytes, retransmit, dur)
    } else {
        Report {
            result: "error",
            mode: "loop",
            files: run.files,
            bytes_total: run.bytes,
            retransmit_bytes: retransmit,
            duration_millis: dur,
            mbps: mbps_of(run.bytes, dur),
            errors,
            ..Default::default()
        }
    }
}

/// `selfloop`：同机双设备真服务器自环（relay 直走 connect_with_params；strict 两侧
/// 均生产面 decide_connect_with_sock，candidates 互推经 REST）。
async fn cmd_selfloop(cli: Cli) -> Report {
    let mode: &'static str = if cli.mode == "strict" {
        "strict"
    } else {
        "relay"
    };
    let mut run = Run::new(mode);
    let out = match require_out(&cli, mode) {
        Ok(p) => p,
        Err(rep) => return rep,
    };
    let strict = match require_mode(&cli, mode) {
        Ok(s) => s,
        Err(rep) => return rep,
    };
    if cli.size_mib == 0 {
        return run.fail(false, "VALIDATION_FAILED".to_string());
    }
    let server = resolve_server(&cli);
    let client = step!(
        run,
        http_client().map_err(|_| (false, "HttpClient".to_string()))
    );
    eprintln!("[e2e] server={server} mode={mode}");

    // ①② 双设备引导（register/presence 阶段：网络层失败形状 → blocked-env）
    let host = step!(
        run,
        boot_device("host", &client, &server, cli.identity_dir.clone()).await
    );
    let guest = step!(run, boot_device("guest", &client, &server, None).await);

    // ③④⑤ 测试文件 → 清单 → key/pair/accept（与跨机 receiver/sender 三步同构，
    // pair 阶段失败形状同口径）
    let src = std::env::temp_dir().join(format!("aerofold-e2e-selfloop-{}.bin", unix_nanos()));
    step!(
        run,
        gen_test_file(&src, cli.size_mib).map_err(|_| (false, "Io".to_string()))
    );
    let manifest = step!(run, manifest_of(std::slice::from_ref(&src)));
    let want_files = manifest.len();
    let want_bytes: u64 = manifest.iter().map(|f| f.size).sum();
    let rest = RestClient::new(client.clone(), &server);
    let key = step!(run, create_temp_key(&rest, &guest.token, 600).await);
    let session_id = step!(
        run,
        pair_with_key(&client, &server, &host.token, &key.plaintext, &manifest).await
    );
    step!(run, accept_session(&rest, &guest.token, &session_id).await);
    let (cache, prior) = step!(run, open_cache(None, &session_id));
    std::fs::create_dir_all(&out).ok();

    // ⑥ 建连 + 全环
    let host_offer = step!(run, fetch_offer(&rest, &host.token, &session_id).await);
    let guest_offer = step!(run, fetch_offer(&rest, &guest.token, &session_id).await);
    // relay_urls 空 = 服务端未给出任何中继面：fail 终报而非裸索引 panic（无终报退出）
    if host_offer.relay_urls.is_empty() || guest_offer.relay_urls.is_empty() {
        return run.fail(false, "VALIDATION_FAILED".to_string());
    }
    eprintln!(
        "[e2e] offers sid={} host_urls={} guest_urls={}",
        trunc8(&host_offer.sid),
        host_offer.relay_urls.len(),
        guest_offer.relay_urls.len()
    );

    let t0;
    // K11 strict 腿观测槽：Direct 臂产出 (punch_ms, fpx_ms)；relay 档恒 None
    let mut direct_obs: Option<(u64, u64)> = None;
    let (send_res, recv_res) = if strict {
        // strict：候选互喂先挂（对端 decide 步②上报后 GET 即可见）→ 双腿 relay 控制
        // 信道（guest 先 attach=responder，host 后连=initiator，live_smoke 判例同序）
        // → 两侧各走生产面 decide_connect_with_sock → QuicConn 全环
        let rest_h = RestClient::new(client.clone(), &server);
        let rest_g = RestClient::new(client.clone(), &server);
        let sid = host_offer.sid.clone();
        let feed_h = tokio::spawn(feed_peer_candidates(
            rest_h,
            host.token.clone(),
            session_id.clone(),
            "host",
        ));
        let feed_g = tokio::spawn(feed_peer_candidates(
            rest_g,
            guest.token.clone(),
            session_id.clone(),
            "guest",
        ));
        let guest_ctrl = tokio::spawn(connect_relay(
            guest_offer.relay_urls[0].clone(),
            guest_offer.ticket.clone(),
            1,
        ));
        tokio::time::sleep(Duration::from_secs(1)).await;
        let host_ctrl = step!(
            run,
            connect_relay(
                host_offer.relay_urls[0].clone(),
                host_offer.ticket.clone(),
                1
            )
            .await
        );
        let guest_ctrl = step!(run, guest_ctrl.await.expect("guest ctrl join"));
        let host_opts = StrictOpts {
            session_id: session_id.clone(),
            sid: sid.clone(),
            role: Role::Host,
            base_url: server.clone(),
            device_token: host.token.clone(),
            stun_servers: host_offer.stun_servers.clone(),
            probe_port: None, // 回环腿无产品应答器（C10 公告位缺席）
        };
        let guest_opts = StrictOpts {
            session_id: session_id.clone(),
            sid,
            role: Role::Guest,
            base_url: server.clone(),
            device_token: guest.token.clone(),
            stun_servers: guest_offer.stun_servers.clone(),
            probe_port: None,
        };
        let guest_leg = tokio::spawn(strict_leg(guest_ctrl, guest_opts, client.clone()));
        // host 腿 DirectInfo 入 direct_obs（K11 装配源；观测口径同发送侧，T5 取时同侧）。
        // guest 腿与 host 同连接对镜像，终报不重复出账。
        let (host_q, host_info) =
            step!(run, strict_leg(host_ctrl, host_opts, client.clone()).await);
        direct_obs = Some((host_info.punch_ms, host_info.fpx_ms));
        let (guest_q, _guest_info) = step!(run, guest_leg.await.expect("guest leg join"));
        drop(feed_h);
        drop(feed_g);
        t0 = Instant::now();
        tokio::join!(
            run_send(
                host_q,
                None::<tokio::io::DuplexStream>,
                &session_id,
                manifest,
                cache,
                prior,
                SendConfig::default(),
                SendVecSink::new(),
            ),
            run_recv(
                guest_q,
                out,
                Some(&session_id),
                RecvConfig::default(),
                RecvVecSink::new(),
            ),
        )
    } else {
        // relay：guest 先 attach（responder 等 M1），host 1s 后连（initiator）
        let guest_conn = tokio::spawn(connect_relay(
            guest_offer.relay_urls[0].clone(),
            guest_offer.ticket.clone(),
            1,
        ));
        tokio::time::sleep(Duration::from_secs(1)).await;
        let host_conn = step!(
            run,
            connect_relay(
                host_offer.relay_urls[0].clone(),
                host_offer.ticket.clone(),
                1
            )
            .await
        );
        let guest_conn = step!(run, guest_conn.await.expect("guest conn join"));
        t0 = Instant::now();
        tokio::join!(
            run_send(
                host_conn,
                None::<tokio::io::DuplexStream>,
                &session_id,
                manifest,
                cache,
                prior,
                relay_send_config(),
                SendVecSink::new(),
            ),
            run_recv(
                guest_conn,
                out,
                Some(&session_id),
                RecvConfig::default(),
                RecvVecSink::new(),
            ),
        )
    };
    let dur = t0.elapsed().as_millis() as u64;

    let mut errors: Vec<String> = Vec::new();
    // retransmit 仅 assert 路径赋值；send 先败等非 assert 收口自然保持 0
    let mut retransmit: u64 = 0;
    match send_res {
        Ok(rep) => {
            run.files = rep.files as u32;
            run.bytes = rep.bytes_confirmed;
        }
        Err(e) => errors.push(send_err_code(&e).to_string()),
    }
    match recv_res {
        Ok(rep) => {
            run.files = rep.files_verified as u32;
            run.bytes = rep.bytes_total;
            // 涉网档（relay/strict）走下界：bytes_total 为引擎含再确认口径，差额=重传
            retransmit = assert_integrity(&rep, want_files, want_bytes, false, &mut errors);
        }
        Err(e) => errors.push(recv_err_code(&e).to_string()),
    }
    let _ = std::fs::remove_file(&src);
    // temp 身份自清；--identity-dir 持久目录禁删
    if cli.identity_dir.is_none() {
        let _ = std::fs::remove_dir_all(&host.dir);
    }
    let _ = std::fs::remove_dir_all(&guest.dir);
    // K11 两模式终报装配（plan T3 步 2）：strict 按 Decision 实际结果如实填（Direct 臂
    // →"direct"+双 metrics；strict 腿败走 step! 早退不经此处）；relay 档 direct_obs 恒
    // None→path="relay"、metrics null（K4 语义 relay 必 None）。punch_timeouts=全局计数。
    let mut report = if errors.is_empty() {
        ok_report(mode, run.files, run.bytes, retransmit, dur)
    } else {
        Report {
            result: "error",
            mode,
            files: run.files,
            bytes_total: run.bytes,
            retransmit_bytes: retransmit,
            duration_millis: dur,
            mbps: mbps_of(run.bytes, dur),
            errors,
            ..Default::default()
        }
    };
    report.path = Some(if direct_obs.is_some() {
        "direct"
    } else {
        "relay"
    });
    if let Some((p, f)) = direct_obs {
        report.punch_ms = Some(p);
        report.fpx_ms = Some(f);
    }
    report.punch_timeouts = punch_timeout_count();
    report
}

/// `sender`：跨机 host 腿（key = receiver 侧带外所得 plaintext，C-1 交接契约：pair
/// 直用 --key，不建新 key、不代 accept；打印全值 session_id 供人工配对——plan 明令
/// 放行全值出示，G4 的 %.8s 纪律约束的是过程日志）。
async fn cmd_sender(cli: Cli) -> Report {
    let run = Run::new("cross");
    let strict = match require_mode(&cli, "cross") {
        Ok(s) => s,
        Err(rep) => return rep,
    };
    let key = match cli.key.clone() {
        Some(k) if !k.trim().is_empty() => k,
        _ => return run.fail(false, "VALIDATION_FAILED".to_string()),
    };
    // 单批文件数上限随服务端 MaxBatchFiles = 9（pair.go 常量，FR-4.3）
    if cli.files.is_empty() || cli.files.len() > 9 {
        return run.fail(false, "VALIDATION_FAILED".to_string());
    }
    let server = resolve_server(&cli);
    let client = step!(
        run,
        http_client().map_err(|_| (false, "HttpClient".to_string()))
    );
    eprintln!(
        "[e2e] server={server} files={} mode={}",
        cli.files.len(),
        cli.mode
    );

    let host = step!(
        run,
        boot_device("sender", &client, &server, cli.identity_dir.clone()).await
    );

    // 清单先行（pair 文件行 + 总字节同源；C-1 配方 build_manifest 直调）
    let paths: Vec<PathBuf> = cli.files.clone();
    let manifest = step!(run, manifest_of(&paths));
    let total: u64 = manifest.iter().map(|f| f.size).sum();

    // C-1 交接链：pair/prepare → pair（用带外 key）→ 打印全值 session_id
    let session_id = step!(
        run,
        pair_with_key(&client, &server, &host.token, &key, &manifest).await
    );
    eprintln!("[e2e] SESSION_ID={session_id}（全值，粘贴给 receiver——人工配对交接面）");
    eprintln!("[e2e] files={} bytes_total={total}", manifest.len());

    let rest = RestClient::new(client.clone(), &server);
    // 等 receiver accept（对账通道 = GET /sessions/{id} 状态面；超时如实分类）
    let sess_path = format!("/api/v1/sessions/{session_id}");
    let deadline = Instant::now() + GUARD;
    loop {
        match rest.get_json::<SessionInfo>(&sess_path, &host.token).await {
            Ok(info) if info.state == "accepted" => break,
            Ok(_) => {
                if Instant::now() >= deadline {
                    return run.fail(false, "CROSS_HANDSHAKE_TIMEOUT".to_string());
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            Err(e) => {
                let code = if Instant::now() >= deadline {
                    "CROSS_HANDSHAKE_TIMEOUT".to_string()
                } else {
                    rest_err_code(&e)
                };
                return run.fail(rest_net_blocked(&e), code);
            }
        }
    }
    let host_offer = step!(run, fetch_offer(&rest, &host.token, &session_id).await);
    // relay_urls 空 = 服务端未给出任何中继面：fail 终报而非裸索引 panic（无终报退出）
    if host_offer.relay_urls.is_empty() {
        return run.fail(false, "VALIDATION_FAILED".to_string());
    }
    let (cache, prior) = step!(run, open_cache(cli.identity_dir.as_deref(), &session_id));
    // 计时窗 = run_send 起 → 终报止（与 loop/selfloop 同口径）：connect_relay 重试窗
    // 与 strict 确立窗不计入，t0 落在 connect_relay/strict_leg 返回 QuicConn 之后
    let t0;
    let send_res = if strict {
        let feed = tokio::spawn(feed_peer_candidates(
            RestClient::new(client.clone(), &server),
            host.token.clone(),
            session_id.clone(),
            "sender",
        ));
        let ctrl = step!(
            run,
            connect_relay(
                host_offer.relay_urls[0].clone(),
                host_offer.ticket.clone(),
                3
            )
            .await
        );
        let opts = StrictOpts {
            session_id: session_id.clone(),
            sid: host_offer.sid.clone(),
            role: Role::Host,
            base_url: server.clone(),
            device_token: host.token.clone(),
            stun_servers: host_offer.stun_servers.clone(),
            probe_port: None, // 回环腿无产品应答器（C10 公告位缺席）
        };
        // cross 腿 K11 不装配（plan T3 步 2 仅 selfloop；path 观测面在 UI K9/K10）
        let (q, _info) = step!(run, strict_leg(ctrl, opts, client.clone()).await);
        drop(feed);
        t0 = Instant::now();
        run_send(
            q,
            None::<tokio::io::DuplexStream>,
            &session_id,
            manifest,
            cache,
            prior,
            // 跨机 strict 同用 90s（审查 P2）：档 B 蜂窝上行 <840KB/s 时分片在途同超 10s，
            // default 会触发在途重传；selfloop strict=localhost 即达，仍保持 default。
            relay_send_config(),
            SendVecSink::new(),
        )
        .await
    } else {
        let conn = step!(
            run,
            connect_relay(
                host_offer.relay_urls[0].clone(),
                host_offer.ticket.clone(),
                3
            )
            .await
        );
        t0 = Instant::now();
        run_send(
            conn,
            None::<tokio::io::DuplexStream>,
            &session_id,
            manifest,
            cache,
            prior,
            relay_send_config(),
            SendVecSink::new(),
        )
        .await
    };
    let dur = t0.elapsed().as_millis() as u64;

    match send_res {
        // cross 腿不跑 assert_integrity（无 want 口径）——retransmit 恒 0（非 assert 档）
        Ok(rep) => ok_report("cross", rep.files as u32, rep.bytes_confirmed, 0, dur),
        Err(e) => run.fail(false, send_err_code(&e).to_string()),
    }
}

/// resume 对账 sink：只捕 ResumedFromState（C-12 事件面）入共享槽供终报透出，余丢弃。
struct ResumeSink(Arc<Mutex<(u64, bool)>>);

impl SendEventSink for ResumeSink {
    fn on_event(&mut self, ev: SendEvent) {
        if let SendEvent::ResumedFromState { skipped_chunks } = ev {
            *self.0.lock().expect("sink poisoned") = (skipped_chunks, true);
        }
    }
}

/// `sender-resume`：跨机 host 腿续传二腿（RB-03 §4）。持久身份引导（device_id/token 与
/// 首腿同源）→ 轮询至 transferring（paused 打印等待行）→ 建连/strict 腿与 cmd_sender
/// 同构 → 镜像 cache 取 prior → 引擎 BITMAP 对账跳片。终报同 cross 形另透 skipped/resumed。
async fn cmd_sender_resume(cli: Cli) -> Report {
    let run = Run::new("cross");
    let strict = match require_mode(&cli, "cross") {
        Ok(s) => s,
        Err(rep) => return rep,
    };
    // 续传二腿不建新会话不留一次性身份：--session-id/--identity-dir 必带，清单沿首腿（≤9）
    let (session_id, id_dir) = match (cli.session_id.clone(), cli.identity_dir.clone()) {
        (Some(s), Some(d)) if !s.trim().is_empty() && !d.as_os_str().is_empty() => (s, d),
        _ => return run.fail(false, "VALIDATION_FAILED".to_string()),
    };
    if cli.files.is_empty() || cli.files.len() > 9 {
        return run.fail(false, "VALIDATION_FAILED".to_string());
    }
    let server = resolve_server(&cli);
    let client = step!(
        run,
        http_client().map_err(|_| (false, "HttpClient".to_string()))
    );
    let host = step!(
        run,
        boot_device("resume", &client, &server, Some(id_dir.clone())).await
    );
    let manifest = step!(run, manifest_of(&cli.files));
    let rest = RestClient::new(client.clone(), &server);
    let sess_path = format!("/api/v1/sessions/{session_id}");
    let deadline = Instant::now() + GUARD;
    loop {
        let state = match rest.get_json::<SessionInfo>(&sess_path, &host.token).await {
            Ok(i) => i.state,
            Err(e) => return run.fail(rest_net_blocked(&e), rest_err_code(&e)),
        };
        if state == "transferring" {
            break;
        }
        if state == "paused" {
            eprintln!(
                "[e2e] sid={} paused，等待收端 resume-state…",
                trunc8(&session_id)
            );
        }
        if Instant::now() >= deadline {
            return run.fail(false, "CROSS_HANDSHAKE_TIMEOUT".to_string());
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let offer = step!(run, fetch_offer(&rest, &host.token, &session_id).await);
    if offer.relay_urls.is_empty() {
        return run.fail(false, "VALIDATION_FAILED".to_string());
    }
    let (cache, prior) = step!(run, open_cache(Some(&id_dir), &session_id));
    let slot = Arc::new(Mutex::new((0u64, false)));
    let sink = ResumeSink(slot.clone());
    let (url, ticket) = (offer.relay_urls[0].clone(), offer.ticket.clone());
    let t0;
    let send_res = if strict {
        // handle 落出作用域即 detach（JoinHandle drop 不 abort），任务自终
        let _feed = tokio::spawn(feed_peer_candidates(
            RestClient::new(client.clone(), &server),
            host.token.clone(),
            session_id.clone(),
            "sender-resume",
        ));
        let ctrl = step!(run, connect_relay(url, ticket, 3).await);
        let opts = StrictOpts {
            session_id: session_id.clone(),
            sid: offer.sid.clone(),
            role: Role::Host,
            base_url: server.clone(),
            device_token: host.token.clone(),
            stun_servers: offer.stun_servers.clone(),
            probe_port: None, // 回环腿无产品应答器（C10 公告位缺席）
        };
        // cross 腿 K11 不装配（plan T3 步 2 仅 selfloop；path 观测面在 UI K9/K10）
        let (q, _info) = step!(run, strict_leg(ctrl, opts, client.clone()).await);
        t0 = Instant::now();
        run_send(
            q,
            None::<tokio::io::DuplexStream>,
            &session_id,
            manifest,
            cache,
            prior,
            relay_send_config(),
            sink,
        )
        .await
    } else {
        let conn = step!(run, connect_relay(url, ticket, 3).await);
        t0 = Instant::now();
        run_send(
            conn,
            None::<tokio::io::DuplexStream>,
            &session_id,
            manifest,
            cache,
            prior,
            relay_send_config(),
            sink,
        )
        .await
    };
    let dur = t0.elapsed().as_millis() as u64;
    let (skipped, resumed) = *slot.lock().expect("sink poisoned");
    let mut report = match send_res {
        Ok(rep) => ok_report("cross", rep.files as u32, rep.bytes_confirmed, 0, dur),
        // 败情也带跳片证据（ResumedFromState 早于中途失败）——S-B 排障取数面
        Err(e) => {
            let mut fail_rep = run.fail(false, send_err_code(&e).to_string());
            fail_rep.skipped = Some(skipped);
            fail_rep.resumed = Some(resumed);
            return fail_rep;
        }
    };
    report.skipped = Some(skipped);
    report.resumed = Some(resumed);
    report
}

/// `receiver`：跨机 guest 腿。temp key plaintext 一次性 stderr 出示（G4 明令放行的
/// 唯一 full-value 出口）→ session_id 无 REST 发现通道（服务端无 sessions 列表端点），
/// 从 --session-id 或 stdin 读入 → 等 pair（GET 会话可见）→ accept（key 随之 consumed）
/// → GET /receive/keys 复核 state=used（C-1 消费检查；服务端词表 = used）→ relay/
/// strict 建连 → run_recv。
async fn cmd_receiver(cli: Cli) -> Report {
    let run = Run::new("cross");
    let out = match require_out(&cli, "cross") {
        Ok(p) => p,
        Err(rep) => return rep,
    };
    let strict = match require_mode(&cli, "cross") {
        Ok(s) => s,
        Err(rep) => return rep,
    };
    let ttl_seconds = (cli.key_ttl_min * 60).clamp(60, 3600);
    let server = resolve_server(&cli);
    let client = step!(
        run,
        http_client().map_err(|_| (false, "HttpClient".to_string()))
    );
    eprintln!("[e2e] server={server} mode={}", cli.mode);

    let guest = step!(
        run,
        boot_device("receiver", &client, &server, cli.identity_dir.clone()).await
    );

    // temp key + plaintext 一次性 stderr（带外交给 sender；之后任何日志仅 4 字符 prefix）
    let rest = RestClient::new(client.clone(), &server);
    let key = step!(run, create_temp_key(&rest, &guest.token, ttl_seconds).await);
    eprintln!(
        "[e2e] RECEIVE_KEY（一次性出示，请带外交给 sender）: {}",
        key.plaintext
    );

    // session_id：flag 优先，否则 stdin（人工粘贴 sender 打印的全值）
    let session_id = match cli.session_id.clone() {
        Some(id) if !id.trim().is_empty() => id.trim().to_string(),
        _ => {
            eprintln!("[e2e] 等待输入 sender 打印的 SESSION_ID（粘贴后回车）...");
            let line = tokio::task::spawn_blocking(|| {
                let mut s = String::new();
                match std::io::stdin().read_line(&mut s) {
                    Ok(0) | Err(_) => None,
                    Ok(_) => Some(s),
                }
            })
            .await
            .expect("stdin task join");
            match line.map(|l| l.trim().to_string()) {
                Some(id) if !id.is_empty() => id,
                _ => return run.fail(false, "VALIDATION_FAILED".to_string()),
            }
        }
    };
    eprintln!("[e2e] session_id={}", trunc8(&session_id));

    // 等 pair 成立（GET 会话对 receiver 可见即 sender 已 pair；404 = 尚未，轮询吸收）
    let sess_path = format!("/api/v1/sessions/{session_id}");
    let deadline = Instant::now() + CROSS_WAIT;
    loop {
        match rest.get_json::<SessionInfo>(&sess_path, &guest.token).await {
            Ok(_) => break,
            // 404 = pair 未发生，继续等带外交接；其余错误如实分类
            Err(RestError::Status { status: 404, .. }) => {
                if Instant::now() >= deadline {
                    return run.fail(false, "CROSS_HANDSHAKE_TIMEOUT".to_string());
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            Err(e) => return run.fail(rest_net_blocked(&e), rest_err_code(&e)),
        }
    }
    // accept（receiver 专属；key 由此 consumed）
    let _: serde_json::Value = step!(
        run,
        rest.post_json(
            &format!("/api/v1/sessions/{session_id}/accept"),
            &serde_json::json!({}),
            Some(&guest.token),
        )
        .await
        .map_err(|e| (rest_net_blocked(&e), rest_err_code(&e)))
    );
    // C-1 消费复核：GET /receive/keys 至本 key state=used（服务端词表 used = plan 的 consumed）
    let deadline = Instant::now() + GUARD;
    loop {
        let list: KeyListResp = step!(
            run,
            rest.get_json("/api/v1/receive/keys", &guest.token)
                .await
                .map_err(|e| (rest_net_blocked(&e), rest_err_code(&e)))
        );
        if list
            .keys
            .iter()
            .any(|k| k.key_id == key.key_id && k.state == "used")
        {
            break;
        }
        if Instant::now() >= deadline {
            return run.fail(false, "CROSS_HANDSHAKE_TIMEOUT".to_string());
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }

    let guest_offer = step!(run, fetch_offer(&rest, &guest.token, &session_id).await);
    // relay_urls 空 = 服务端未给出任何中继面：fail 终报而非裸索引 panic（无终报退出）
    if guest_offer.relay_urls.is_empty() {
        return run.fail(false, "VALIDATION_FAILED".to_string());
    }
    std::fs::create_dir_all(&out).ok();

    // 建连（guest=responder 先 attach；重试吸收 sender 起跑时序）。计时窗 = run_recv
    // 起 → 终报止（与 loop/selfloop 同口径）：connect_relay 重试窗/strict 确立窗不计入
    let t0;
    let recv_res = if strict {
        let feed = tokio::spawn(feed_peer_candidates(
            RestClient::new(client.clone(), &server),
            guest.token.clone(),
            session_id.clone(),
            "receiver",
        ));
        let ctrl = step!(
            run,
            connect_relay(
                guest_offer.relay_urls[0].clone(),
                guest_offer.ticket.clone(),
                5
            )
            .await
        );
        let opts = StrictOpts {
            session_id: session_id.clone(),
            sid: guest_offer.sid.clone(),
            role: Role::Guest,
            base_url: server.clone(),
            device_token: guest.token.clone(),
            stun_servers: guest_offer.stun_servers.clone(),
            probe_port: None, // 回环腿无产品应答器（C10 公告位缺席）
        };
        // cross 腿 K11 不装配（plan T3 步 2 仅 selfloop；path 观测面在 UI K9/K10）
        let (q, _info) = step!(run, strict_leg(ctrl, opts, client.clone()).await);
        drop(feed);
        t0 = Instant::now();
        run_recv(
            q,
            out,
            Some(&session_id),
            RecvConfig::default(),
            RecvVecSink::new(),
        )
        .await
    } else {
        let conn = step!(
            run,
            connect_relay(
                guest_offer.relay_urls[0].clone(),
                guest_offer.ticket.clone(),
                5
            )
            .await
        );
        t0 = Instant::now();
        run_recv(
            conn,
            out,
            Some(&session_id),
            RecvConfig::default(),
            RecvVecSink::new(),
        )
        .await
    };
    let dur = t0.elapsed().as_millis() as u64;

    match recv_res {
        // cross 腿不跑 assert_integrity（无 want 口径）——retransmit 恒 0（非 assert 档）
        Ok(rep) => {
            // UR-05 D6：完成上报（收端权威终态账本）；失败仅警告不污染终报
            if let Err(e) = rest
                .post_json::<serde_json::Value>(
                    &format!("/api/v1/sessions/{session_id}/completion"),
                    &serde_json::json!({ "transferred_bytes": rep.bytes_total }),
                    Some(&guest.token),
                )
                .await
            {
                eprintln!("[e2e] completion report failed: {}", rest_err_code(&e));
            }
            ok_report("cross", rep.files_verified as u32, rep.bytes_total, 0, dur)
        }
        Err(e) => run.fail(false, recv_err_code(&e).to_string()),
    }
}

#[tokio::main]
async fn main() {
    // U-P-00 C-2（spike 8a2072a 收编）：装配段改引产品共享模块 tls_pq——进程默认 provider
    // 换 aws-lc-rs + X25519MLKEM768 置顶（KI-018b 对策，why 详见 src/tls_pq.rs 注释）；
    // reqwest 0.12.28（client.rs get_default() 优先）与 tokio-tungstenite 0.30.0（tls.rs
    // builder() 进程默认）都吃本次安装，必须先于一切 TLS 面调用。
    aerofold_ui_lib::tls_pq::install_pq_provider();
    eprintln!("e2e(PQ): crypto provider = aws-lc-rs (kx incl X25519MLKEM768)");
    // 证据链①：TLS 失败分层（connect/handshake 谁先死）——reqwest Error Debug 会带完整
    // source 链；RUST_LOG=rustls=trace 时 env_logger 放行 hs.rs 的 ClientHello 倾倒
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn"))
        .try_init()
        .ok();
    // 探针须带连接超时：无超时 client 在入口静默吞包（KI-018b 型过滤）形态下挂死
    // main，10s 与内核各握手窗同量级（rest.rs http_client 15s 总超时同判例）
    match reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .build()
        .expect("rest probe client build")
        .get(format!("{}/", aerofold_ui_lib::commands::server_base()))
        .send()
        .await
    {
        Ok(r) => eprintln!("e2e(PQ): rest probe ok status={}", r.status()),
        Err(e) => eprintln!("e2e(PQ): rest probe FAILED: {e:?}"),
    }
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let cli = match parse_args(&raw) {
        Ok(c) => c,
        Err(usage) => {
            eprintln!("{usage}");
            std::process::exit(2);
        }
    };
    let mut report = match cli.cmd.as_str() {
        "loop" => cmd_loop(cli).await,
        "selfloop" => cmd_selfloop(cli).await,
        "sender" => cmd_sender(cli).await,
        "sender-resume" => cmd_sender_resume(cli).await,
        "receiver" => cmd_receiver(cli).await,
        other => {
            eprintln!("unknown subcommand: {other}\n{USAGE}");
            std::process::exit(2);
        }
    };
    // punch_timeouts 终值在唯一打印点统一读 K3 全局计数（final-review deferred③）：
    // ok_report 路径（cross 成功腿）此前为 Default 恒 0，未来加重试/双腿流即静默少报；
    // 与 Run::fail/selfloop 既有读数同源幂等（cmd 返回后至打印前无新增打洞活动）
    report.punch_timeouts = punch_timeout_count();
    // 终报唯一 stdout 出口：单行 JSON（schema 见 C-1）
    println!(
        "{}",
        serde_json::to_string(&report).expect("report serialize")
    );
    std::process::exit(match report.result {
        "ok" => 0,
        "blocked-env" => 2,
        _ => 1,
    });
}
