//! quicprobe — AeroFold QUIC 打洞 fast-path 探针（U-M2-05 T4）。
//!
//! 契约源：docs/plans/2026-09-25-u-m2-05-quic-punch-plan.md §4 T4（逐字实现）+
//! docs/plans/2026-09-26-u-m2-08-real-link-integration-plan.md §3 C-C/C-E/C-F（T6 扩展）。
//! 三个场景：
//! - `selftest`：单进程内存 relay+本机 UDP 全链——FPX→race→QUIC→晋升→写读→杀 QUIC→回退，
//!   逐事件打印。host 侧=真 PathController；guest 侧=探针受控 manual 对端
//!   （FPX/打洞应答/QUIC client/FREEZE ACK 全走 crate 公共面）。relay=crate testutil 的
//!   DuplexConn 内存对（memory_relay_pair）+打洞 socket 注入注册表（T3 建）。
//! - `pair`：双进程直注候选——`--role host|guest --sid S --peers ip:port[,…] --listen ip:port`，
//!   同 sid/tag 配对，跳过 FPX 直接 race+QUIC+双向各写读 1MiB（host→guest 先、guest→host 后；
//!   JSON bytes=双场合计；guest 的 promoted=FREEZE/ACK 完成即置位，litmus P20）。
//!   FREEZE/ACK 编解码与计数比较从 aerofold-transport-quic::freeze 导入复用（litmus P18，
//!   探针内零复制实现）；晋升形态=QUIC stream 1 走与 PathController 相同冻结序
//!   （host 恒发起；无 relay 可关，跳过中继关闭步，R3-F2）。T6 起冻结序=KI-019 对称形：
//!   guest drain 后同样冻结自写并连发 ACK(echo)+FREEZE(guest_seq)，host 对称 drain 后回执
//!   （帧格式 9B 不变，双向语义复用；pair 模式无 relay 域字节，guest_seq 恒 0，
//!   drain 屏障退化为即时通过——真屏障语义在 controller 实文）。
//! - `relay-candidates`（C-F ①）：`--api <http://…> --session <SID> --token <JWT>
//!   [--role host] --listen ip:port`——调 C-C `get_candidates` 拉对端候选替换 `--peers`
//!   直注（relay 型剔除），其余按 pair 逻辑竞速；末行 JSON 增 `"source":"rendezvous"`。
//!
//! T6 pair 新旗标：`--freeze-window-guest-write`（guest 专用，host 给此旗标=用法错
//! exit 2）——冻结晋升窗口期间 guest 持续写本地流（KI-019 验证），末行 JSON 增
//! `"guest_freeze_overflow_bytes":<u64>`（=晋升完成时 guest 已写出的字节数，真系统
//! 语义=转 relay 字节数）。
//!
//! 回退触发两旗标（pair 模式可用）：
//! - `--kill-after Ns`：计时起点=Promoted 事件（R1-F10），到点杀 conn（close code 1）。
//! - `--kill-before-promote`：落 guest 侧——QUIC 握手完成后即刻杀 conn（此窗口内 host 尚未发
//!   FREEZE；若 FREEZE 恰已到该轮记 no-op 并重跑，litmus P19）。host 恒为晋升发起方不收
//!   FREEZE，该旗标落 host 侧=用法错 exit 2（R2-F-R2A-2）。
//!
//! pair 信任锚注：pair 模式跳过中继 FPX（plan 逐字），而客户端 pin 验需对端指纹——用 race
//! 确认的对端真实地址做一次直连 39B 指纹交换（帧格式与 FPX 相同：magic "AFFP1"+u16BE 32+fp32，
//! 双端对称先写后读=R3-F1 同款防互等死锁）。指纹=公钥哈希可记录（G4）。
//!
//! 出口：末行单行 JSON `{"scenario","promoted","fallback","bytes",
//! "guest_freeze_overflow_bytes","score"[,"source"],"events"}`（serde_json preserve_order
//! 保字段序；score=C-E path_score 以本轮实测吞吐/冻结交换 RTT 代入，is_relay=false——
//! 探针三模式晋升后承载恒为 QUIC 直连）。退出码：0=按场景脚本走完（含旗标注入轮）；
//! 1=运行失败；2=用法错。
//! G4：sid 不入 stdout/stderr/JSON（事件行只含地址与指纹前缀——公钥哈希可记录）。

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use aerofold_report::{Candidate, ReportClient};
use aerofold_transport::TransportConn;
use aerofold_transport_quic::conn::{accept_or_open, endpoint_from_socket};
use aerofold_transport_quic::controller::{
    PathController, PathControllerOpts, PathEvent, FREEZE_ACK_TIMEOUT, HANDSHAKE_WINDOW,
    PUNCH_WINDOW,
};
use aerofold_transport_quic::freeze::{
    counts_match, decode_frame, encode_frame, FreezeFrame, FREEZE, FREEZE_ACK, FRAME_LEN,
};
use aerofold_transport_quic::identity::{Identity, SERVER_NAME};
use aerofold_transport_quic::score::path_score;
use aerofold_transport_quic::punch::{
    decode, demux_tag, encode_ack, race, PunchAck, Role, RaceOutcome, Wire,
};
use aerofold_transport_quic::testutil::{
    inject_punch_socket, memory_relay_pair, prebound_punch_pair,
};
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use serde_json::json;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::task::JoinHandle;

// ---------- 契约常量（plan T4 逐字口径） ----------

/// 双向各写读 1MiB（pair 场景；selftest QUIC 段同量级）。
const MIB: u64 = 1024 * 1024;
/// selftest 回退段：晋升后杀 QUIC、经内存中继续走的尾段字节数。
const RELAY_TAIL_BYTES: u64 = 64 * 1024;
/// selftest relay duplex 缓冲上限（同 T3：≥128KiB 防写阻塞噪声）。
const RELAY_BUF: usize = 128 * 1024;
/// selftest 会话 id（探针内部常量、非真实票 sid——非 G4 敏感值；仍不打印）。
const SELFTEST_SID: &str = "quicprobe-selftest";
/// kill-after 关闭约定码（非 0）：对端据此区分「旗标杀」与「graceful 收束」。
const KILL_CODE: u32 = 1;
/// 非旗标方等待对端关闭的保险窗（T5 kill-after ≤5s——远超即视为异常）。
const PEER_CLOSE_GUARD: Duration = Duration::from_secs(60);
/// graceful close 后的 flush 等待（pairprobe DRAIN_WAIT 同款：防 process::exit 抢在关帧前）。
const DRAIN_WAIT: Duration = Duration::from_secs(2);
/// P19 单次非阻塞探测窗：timeout(0)=对 accept_bi 恰一次 poll（FREEZE 已到与否的判据）。
const P19_PEEK: Duration = Duration::ZERO;
/// 直连指纹交换补发节奏（recv 超时=节拍）。
const FPX_DIRECT_TICK: Duration = Duration::from_millis(150);
/// 直连指纹交换总预算。
const FPX_DIRECT_BUDGET: Duration = Duration::from_secs(8);
/// 收到对端帧后的补发帧数（≈600ms——覆盖对端 race 确认后宽限 CONFIRM_GRACE=300ms 的
/// 吞帧窗：其 drain 对非 PUNCH 包静默丢弃，本端首轮帧可能被吞，靠补发补齐）。
const FPX_DIRECT_SETTLE: u32 = 4;
/// 每事件等待保险窗（selftest host 事件面）。
const EVENT_GUARD: Duration = Duration::from_secs(30);
/// guest 杀 QUIC 前的静默窗：让 host 写侧流控 credit 收尾（防「数据已收尽、写侧恰被
/// 关闭帧打断」的假失败——loopback credit 往返亚毫秒级，100ms 余量充分）。
const KILL_SETTLE: Duration = Duration::from_millis(100);
/// 传输块大小（write/read 粒度；流控由 quinn 背压，块大小只影响 syscall 粒度）。
const CHUNK: usize = 64 * 1024;
/// 数据图案种子（host→guest / guest→host 各异——防方向混淆）。
const SEED_A: u8 = 11;
const SEED_B: u8 = 29;
/// 冻结窗口 guest 持续写上限（C-F ②）：收敛在 quinn 流控接收窗内（128KiB ≤ 默认窗），
/// 窗口写不阻塞冻结交换；真系统语义=该量级字节数转 relay。
const GUEST_WINDOW_WRITE_CAP: u64 = 128 * 1024;

// ---------- CLI ----------

#[derive(Debug, Parser)]
#[command(name = "quicprobe", about = "AeroFold QUIC punch fast-path probe (U-M2-05 T4)")]
struct Args {
    #[command(subcommand)]
    scenario: Scenario,
}

#[derive(Debug, Subcommand)]
enum Scenario {
    /// 单进程内存 relay+本机 UDP 全链：FPX→race→QUIC→晋升→写读→杀 QUIC→回退
    Selftest,
    /// 双进程直注候选：同 sid/tag 配对，race→QUIC→冻结晋升→双向 1MiB
    Pair {
        /// 会话角色（host=QUIC server/晋升发起方，guest=QUIC client）
        #[arg(long)]
        role: RoleArg,
        /// 会话 id（打洞 tag 派生域；G4：不打印）
        #[arg(long)]
        sid: String,
        /// 对端打洞候选，逗号分隔 ip:port
        #[arg(long, value_delimiter = ',')]
        peers: Vec<SocketAddr>,
        /// 本端打洞 socket 绑定地址
        #[arg(long)]
        listen: SocketAddr,
        /// Promoted 后 Ns 杀 conn（计时起点=Promoted 事件，R1-F10；值接受 "N" 或 "Ns" 记法）
        #[arg(long, value_parser = parse_secs)]
        kill_after: Option<u64>,
        /// guest 专用：QUIC 握手完成后即刻杀 conn（P19；host 侧给此旗标=用法错）
        #[arg(long)]
        kill_before_promote: bool,
        /// guest 专用（KI-019 验证）：冻结晋升窗口期间 guest 持续写本地流，
        /// 末行 JSON guest_freeze_overflow_bytes=晋升完成时已写出字节数（转 relay 字节数）；
        /// host 侧给此旗标=用法错
        #[arg(long)]
        freeze_window_guest_write: bool,
    },
    /// 会合候选直连（C-F ①）：C-C get_candidates 拉对端候选替换 --peers，其余=pair 逻辑
    RelayCandidates {
        /// 会合 API 基址（http://host[:port][/prefix]；ReportClient 手写 HTTP 面）
        #[arg(long)]
        api: String,
        /// 会话 id（C-C 路径参数；G3：真值不入输出）
        #[arg(long)]
        session: String,
        /// Bearer JWT（G3：禁入日志/输出）
        #[arg(long)]
        token: String,
        /// 会话角色（缺省 host）
        #[arg(long, default_value = "host")]
        role: RoleArg,
        /// 本端打洞 socket 绑定地址
        #[arg(long)]
        listen: SocketAddr,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum RoleArg {
    Host,
    Guest,
}

impl From<RoleArg> for Role {
    fn from(v: RoleArg) -> Role {
        match v {
            RoleArg::Host => Role::Host,
            RoleArg::Guest => Role::Guest,
        }
    }
}

#[tokio::main]
async fn main() {
    let args = Args::parse();
    let code = match args.scenario {
        Scenario::Selftest => run_selftest().await,
        Scenario::Pair {
            role,
            sid,
            peers,
            listen,
            kill_after,
            kill_before_promote,
            freeze_window_guest_write,
        } => {
            run_pair(
                role,
                sid,
                peers,
                listen,
                kill_after,
                kill_before_promote,
                freeze_window_guest_write,
            )
            .await
        }
        Scenario::RelayCandidates {
            api,
            session,
            token,
            role,
            listen,
        } => run_relay_candidates(api, session, token, role, listen).await,
    };
    // 硬退出：跳过 Endpoint 析构与后台任务回收，保证契约 exit code 且进程不悬挂（pairprobe 同款）
    std::process::exit(code);
}

fn usage_error(msg: &str) -> ! {
    eprintln!("error: {msg}");
    eprintln!("{}", Args::command().render_usage());
    std::process::exit(2);
}

/// --kill-after 值解析：plan 记法 "Ns" 与裸秒数 "N" 都接受（T5 命令行逐字传 "1s" 不炸）。
fn parse_secs(s: &str) -> Result<u64, String> {
    let t = s.strip_suffix('s').unwrap_or(s);
    t.parse::<u64>()
        .map_err(|_| format!("invalid duration {s:?} (expected N or Ns, seconds)"))
}

// ---------- 出口与事件面 ----------

/// 单场景出口（末行 JSON 字段序=契约展示序，serde_json preserve_order 保证）。
struct Outcome {
    scenario: &'static str,
    promoted: bool,
    fallback: bool,
    bytes: u64,
    /// T6 C-F ②：晋升完成时 guest 已写出的窗口字节数（转 relay 字节数；无旗标/非 guest=0）
    guest_freeze_overflow_bytes: u64,
    /// T6 C-E：path_score(实测吞吐, 冻结交换 RTT, is_relay=false)
    score: f64,
    /// T6 C-F ①：relay-candidates 模式恒 Some("rendezvous")，其余 None（键不出现）
    source: Option<&'static str>,
    events: Vec<String>,
}

fn emit_event(events: &mut Vec<String>, s: String) {
    println!("event {s}");
    events.push(s);
}

fn emit_json(out: &Outcome) {
    // process::exit 不走析构，须先显式 flush（pairprobe 同款）
    use std::io::Write as _;
    let mut obj = json!({
        "scenario": out.scenario,
        "promoted": out.promoted,
        "fallback": out.fallback,
        "bytes": out.bytes,
        "guest_freeze_overflow_bytes": out.guest_freeze_overflow_bytes,
        "score": out.score,
    });
    if let Some(src) = out.source {
        obj["source"] = json!(src);
    }
    obj["events"] = json!(out.events);
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "{obj}");
    let _ = stdout.flush();
}

// ---------- 共用原语 ----------

/// 确定性字节图案：byte(i,seed)=(i*31+seed) mod 256——逐字节断言零重零失。
fn pattern_byte(i: u64, seed: u8) -> u8 {
    (i.wrapping_mul(31).wrapping_add(seed as u64) & 0xFF) as u8
}

/// 写 total 字节图案（自 offset 0 起；泛型：QuicConn / Box<PathController> / Pin<Box<dyn TransportConn>> 通用）。
async fn send_pattern<W: AsyncWrite + Unpin>(w: &mut W, total: u64, seed: u8) -> Result<u64> {
    send_pattern_from(w, 0, total, seed).await
}

/// 写 total 字节图案，自图案 offset=start 起（T6：方向 2 续写窗口前缀后的余段——
/// 无缝无叠，host 侧 verify_read 仍从 offset 0 校验全流）。
async fn send_pattern_from<W: AsyncWrite + Unpin>(
    w: &mut W,
    start: u64,
    total: u64,
    seed: u8,
) -> Result<u64> {
    let mut chunk = vec![0u8; CHUNK];
    let mut sent = 0u64;
    while sent < total {
        let n = chunk.len().min((total - sent) as usize);
        for (k, b) in chunk[..n].iter_mut().enumerate() {
            *b = pattern_byte(start + sent + k as u64, seed);
        }
        w.write_all(&chunk[..n]).await.context("send_pattern write")?;
        sent += n as u64;
    }
    w.flush().await.context("send_pattern flush")?;
    Ok(sent)
}

/// 读 total 字节并逐字节校验；counter=FREEZE drain-to-count 屏障的字节推进面（可选）。
async fn verify_read<R: AsyncRead + Unpin>(
    r: &mut R,
    total: u64,
    seed: u8,
    counter: Option<&AtomicU64>,
) -> Result<u64> {
    let mut chunk = vec![0u8; CHUNK];
    let mut got = 0u64;
    while got < total {
        let want = chunk.len().min((total - got) as usize);
        let n = r.read(&mut chunk[..want]).await.context("verify_read io")?;
        if n == 0 {
            bail!("verify_read: unexpected EOF at {got}/{total}");
        }
        for (k, b) in chunk[..n].iter().enumerate() {
            if *b != pattern_byte(got + k as u64, seed) {
                bail!("verify_read: pattern mismatch at offset {}", got + k as u64);
            }
        }
        got += n as u64;
        if let Some(c) = counter {
            c.store(got, Ordering::Relaxed);
        }
    }
    Ok(got)
}

/// FPX 形 39B 帧：magic "AFFP1"(5B) + u16BE payload_len(=32) + fp(32B)——与 controller
/// 中继 FPX 同格式（pair 直连交换/selftest manual 端共用；编码面 crate 内为 pub(crate)，
/// 探针按契约矩阵字节数自组，Freeze/Punch 编解码不受影响仍走导入面）。
fn fpx_frame(fp: &[u8; 32]) -> [u8; 39] {
    let mut out = [0u8; 39];
    out[..5].copy_from_slice(b"AFFP1");
    out[5..7].copy_from_slice(&32u16.to_be_bytes());
    out[7..].copy_from_slice(fp);
    out
}

fn fpx_parse(buf: &[u8]) -> Result<[u8; 32]> {
    if buf.len() != 39 || buf[..5] != *b"AFFP1" {
        bail!("fpx frame malformed");
    }
    if u16::from_be_bytes([buf[5], buf[6]]) != 32 {
        bail!("fpx payload_len malformed");
    }
    Ok(buf[7..].try_into().expect("39-7=32 bytes"))
}

/// std→tokio UDP（from_std 前必须置非阻塞，否则 panic——controller 同款纪律）。
fn to_tokio_udp(s: std::net::UdpSocket) -> Result<tokio::net::UdpSocket> {
    s.set_nonblocking(true).context("set_nonblocking")?;
    Ok(tokio::net::UdpSocket::from_std(s).context("from_std")?)
}

/// 指纹十六进制短形（8 字节前缀——公钥哈希可记录，G4 允许；非敏感）。
fn fp_short(fp: &[u8; 32]) -> String {
    fp[..8].iter().map(|b| format!("{b:02x}")).collect()
}

// ---------- T6 纯函数（C-F/C-E 消费面） ----------

/// 冻结窗口 guest 持续写（C-F ② `--freeze-window-guest-write`）：从 SEED_B 图案 offset 0
/// 起向 `cap` 连发（cap 收敛在 quinn 流控接收窗内——写不阻塞冻结交换），计数面 `written`
/// 逐块抬升；返回 (写端所有权, 实写出量)——方向 2 余段自 offset=实写出量续写。
async fn freeze_window_writer<W: AsyncWrite + Unpin>(
    mut w: W,
    cap: u64,
    written: Arc<AtomicU64>,
) -> Result<(W, u64)> {
    let mut chunk = vec![0u8; CHUNK];
    let mut total = 0u64;
    while total < cap {
        let n = chunk.len().min((cap - total) as usize);
        for (k, b) in chunk[..n].iter_mut().enumerate() {
            *b = pattern_byte(total + k as u64, SEED_B);
        }
        w.write_all(&chunk[..n]).await.context("window write")?;
        total += n as u64;
        written.store(total, Ordering::Relaxed);
    }
    w.flush().await.context("window flush")?;
    Ok((w, total))
}

/// C-C 候选 → 打洞竞速 peers：relay 型剔除（中继地址非 p2p 直连候选），其余按 store
/// 顺序转 SocketAddr。
fn filter_direct_candidates(cands: &[Candidate]) -> Vec<SocketAddr> {
    cands
        .iter()
        // relay 型=中继地址，非 p2p 直连候选；ip 不可解析的条目跳过（竞速对死 peer 容忍）
        .filter(|c| c.r#type != "relay")
        .filter_map(|c| {
            let ip: std::net::IpAddr = c.ip.parse().ok()?;
            Some(SocketAddr::new(ip, c.port))
        })
        .collect()
}

/// 末行 JSON `score`（C-E）：以本轮实测吞吐/冻结交换 RTT/是否 relay 代入——必经
/// T5 `path_score` 导入面（禁复制公式/常量）。探针三模式晋升后承载恒为 QUIC 直连，
/// is_relay 恒 false。
fn score_for(throughput_mbps: f64, rtt_ms: f64) -> f64 {
    path_score(throughput_mbps, rtt_ms, false)
}

// ---------- selftest ----------

/// T3 同款打洞应答机：见 PUNCH 即回 ACK（echo=nonce）；首个 PUNCH 后静默 500ms 再收工
/// （≥race 确认后宽限 CONFIRM_GRACE 300ms+余量——过早收工会让本端 QUIC Initial 落进
/// controller 宽限 drain 被吞，T3 实证）。返回 host 打洞 socket 真实源地址（prflx 口径）。
async fn punch_responder(
    sock: std::net::UdpSocket,
    tag: [u8; 16],
) -> Result<SocketAddr> {
    let sock = to_tokio_udp(sock)?;
    let mut buf = [0u8; 64];
    let mut last_src: Option<SocketAddr> = None;
    loop {
        let wait = match last_src {
            Some(_) => Duration::from_millis(500),
            None => Duration::from_secs(12),
        };
        match tokio::time::timeout(wait, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, src))) => {
                if let Ok(Wire::Packet(p)) = decode(&buf[..n]) {
                    if p.tag == tag {
                        // ACK echo=本端 nonce（race 确认判据=echo ∈ (base, counter]）
                        let ack = encode_ack(&PunchAck { tag, role: Role::Guest, nonce: 1, echo: p.nonce });
                        let _ = sock.send_to(&ack, src).await;
                        last_src = Some(src);
                    }
                }
            }
            _ => break,
        }
    }
    last_src.ok_or_else(|| anyhow!("punch_responder: saw no PUNCH"))
}

/// selftest 受控 guest（manual 对端，T3 manual_guest 的探针版）：
/// FPX→打洞应答→QUIC client→stream0/1→对称冻结交换→读 1MiB→杀 QUIC→读中继尾段。
/// 返回（数据段事件串, 尾段事件串, 冻结交换 RTT 采样 ms）。
async fn manual_guest(
    relay: Box<dyn TransportConn + Send>,
    responder: std::net::UdpSocket,
    tag: [u8; 16],
) -> Result<(Vec<String>, String, f64)> {
    let mut events = Vec::new();
    let mut relay = Box::into_pin(relay);

    // FPX：先写本端 39B 再读对端 39B（R3-F1：禁先读后写——双端对称先读=互等死锁）
    let my_id = Identity::generate().context("guest identity")?;
    relay
        .write_all(&fpx_frame(&my_id.fingerprint()))
        .await
        .context("guest fpx write")?;
    let mut frame = [0u8; 39];
    tokio::time::timeout(Duration::from_secs(10), relay.read_exact(&mut frame))
        .await
        .map_err(|_| anyhow!("guest fpx read timeout"))??;
    let host_fp = fpx_parse(&frame).context("guest fpx parse")?;

    let host_addr = punch_responder(responder, tag).await.context("punch responder")?;

    // QUIC client（独立 socket——loopback 无 NAT 语义，无映射复用需求，T3 同款）
    let qsock = std::net::UdpSocket::bind("127.0.0.1:0").context("guest quic bind")?;
    let ep = endpoint_from_socket(qsock, false, host_fp, &my_id).context("guest endpoint")?;
    let conn = tokio::time::timeout(Duration::from_secs(10), async {
        let connecting = ep
            .connect(host_addr, SERVER_NAME)
            .context("guest connect call")?;
        connecting.await.context("guest handshake")
    })
    .await
    .map_err(|_| anyhow!("guest handshake guard"))??;

    // stream 0=数据流（client=open_bi；1B 流公告字节由 accept_or_open 透明处理）
    let mut q0 = accept_or_open(conn.clone(), true)
        .await
        .context("guest stream 0")?;
    // stream 1=控制流（FREEZE/ACK 专用；host 恒发起）
    let (mut cs, mut cr) = conn
        .accept_bi()
        .await
        .context("guest accept control stream")?;

    let mut fbuf = [0u8; FRAME_LEN];
    cr.read_exact(&mut fbuf).await.context("guest freeze read")?;
    // decode_frame 的 Malformed 未实现 StdError（crate 冻结面零改动消费）——map_err 具名
    let frame = decode_frame(&fbuf).map_err(|e| anyhow!("guest freeze decode: {e:?}"))?;
    anyhow::ensure!(frame.kind == FREEZE, "guest: non-FREEZE control frame");

    // 跨流同步屏障（litmus P14 同款）：等 stream 0 应用读追平 count 再比对。
    // 本探针数据段在晋升后，FREEZE count 恒 0——屏障即时通过（通用路径仍按序实现）。
    let read_counter = AtomicU64::new(0);
    let deadline = tokio::time::Instant::now() + FREEZE_ACK_TIMEOUT;
    loop {
        let cur = read_counter.load(Ordering::Relaxed);
        if cur >= frame.count {
            break;
        }
        if tokio::time::Instant::now() >= deadline {
            bail!("guest freeze drain timeout ({} < {})", cur, frame.count);
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    anyhow::ensure!(
        counts_match(frame.count, read_counter.load(Ordering::Relaxed)),
        "guest freeze count mismatch"
    );
    // T6 KI-019 对称交换：ACK(echo)+FREEZE(guest_seq=0) 连发 → 等 host 对称 ACK；
    // RTT 采样=冻结交换窗（自本端应答起至 host 回执到达，≈1 RTT+对端处理）
    let guest_seq = 0u64;
    let t0 = Instant::now();
    cs.write_all(&encode_frame(&FreezeFrame { kind: FREEZE_ACK, count: frame.count }))
        .await
        .context("guest freeze ack write")?;
    cs.write_all(&encode_frame(&FreezeFrame { kind: FREEZE, count: guest_seq }))
        .await
        .context("guest symmetric freeze write")?;
    let mut abuf = [0u8; FRAME_LEN];
    tokio::time::timeout(FREEZE_ACK_TIMEOUT, cr.read_exact(&mut abuf))
        .await
        .map_err(|_| anyhow!("guest symmetric ack timeout"))??;
    let a = decode_frame(&abuf).map_err(|e| anyhow!("guest symmetric ack decode: {e:?}"))?;
    anyhow::ensure!(
        a.kind == FREEZE_ACK && counts_match(guest_seq, a.count),
        "guest symmetric ack mismatch (kind={}, echo={})",
        a.kind,
        a.count
    );
    let rtt_ms = t0.elapsed().as_secs_f64() * 1000.0;
    emit_event(&mut events, "promoted".into());

    // 读 QUIC 段 1MiB 并逐字节校验
    let n = verify_read(&mut q0, MIB, SEED_A, Some(&read_counter))
        .await
        .context("guest quic verify")?;
    emit_event(&mut events, format!("quic_data_ok bytes={n}"));

    // 静默窗后杀 QUIC：drop 全部句柄 → quinn 自动 ApplicationClose（T3 红轮实证形态）
    tokio::time::sleep(KILL_SETTLE).await;
    drop(cs);
    drop(cr);
    drop(q0);
    drop(conn);
    drop(ep);
    emit_event(&mut events, "quic_killed".into());

    // 回退段：host 掉落 QUIC 后经中继续走，读尾段校验
    let tail = verify_read(&mut relay, RELAY_TAIL_BYTES, SEED_B, None)
        .await
        .context("guest relay tail verify")?;
    let tail_event = format!("relay_tail_ok bytes={tail}");
    println!("event {tail_event}");
    Ok((events, tail_event, rtt_ms))
}

async fn run_selftest() -> i32 {
    let mut promoted = false;
    let mut fallback = false;
    let mut events: Vec<String> = Vec::new();

    let verdict = run_selftest_inner(&mut promoted, &mut fallback, &mut events).await;
    match verdict {
        Ok((bytes, score)) => {
            emit_json(&Outcome {
                scenario: "selftest",
                promoted,
                fallback,
                bytes,
                guest_freeze_overflow_bytes: 0,
                score,
                source: None,
                events,
            });
            0
        }
        Err(e) => {
            eprintln!("quicprobe: selftest failed: {e:#}");
            emit_json(&Outcome {
                scenario: "selftest",
                promoted,
                fallback,
                bytes: 0,
                guest_freeze_overflow_bytes: 0,
                score: 0.0,
                source: None,
                events,
            });
            1
        }
    }
}

async fn run_selftest_inner(
    promoted: &mut bool,
    fallback: &mut bool,
    events: &mut Vec<String>,
) -> Result<(u64, f64)> {
    // relay=testutil DuplexConn 内存对；打洞 socket 注入注册表（键=<sid>:<role>）
    let (relay_host, relay_guest) = memory_relay_pair(RELAY_BUF);
    let (sa, sb) = prebound_punch_pair();
    let responder_addr = sb.local_addr().context("responder local addr")?;
    inject_punch_socket(&format!("{SELFTEST_SID}:host"), sa);

    let tag = demux_tag(SELFTEST_SID);
    let guest = tokio::spawn(manual_guest(relay_guest, sb, tag));

    // host=真 PathController（契约窗口；FPX 在 start 内同步收束——双端须并发起）
    let opts = PathControllerOpts {
        sid: SELFTEST_SID.to_string(),
        role: Role::Host,
        peers: vec![responder_addr],
    };
    let (mut host, mut rx) = PathController::start(relay_host, opts).await;

    // 事件 1：PunchConfirmed
    let ev = tokio::time::timeout(EVENT_GUARD, rx.recv())
        .await
        .map_err(|_| anyhow!("host punch event guard"))?
        .ok_or_else(|| anyhow!("host event channel closed"))?;
    let confirmed = match ev {
        PathEvent::PunchConfirmed(a) => a,
        other => bail!("host expected PunchConfirmed, got {other:?}"),
    };
    let ev_punch = format!("punch_confirmed {confirmed}");
    emit_event(events, ev_punch);

    // 事件 2：Promoted（FREEZE count=0——host 晋升前零写）
    let ev = tokio::time::timeout(EVENT_GUARD, rx.recv())
        .await
        .map_err(|_| anyhow!("host promote event guard"))?
        .ok_or_else(|| anyhow!("host event channel closed"))?;
    match ev {
        PathEvent::Promoted => {
            *promoted = true;
        }
        other => bail!("host expected Promoted, got {other:?}"),
    }
    let ev_promoted = "promoted".to_string();
    emit_event(events, ev_promoted);

    // QUIC 段写读：写任务并发（guest 读驱动 quinn 流控），guest 读毕杀 QUIC；
    // 数据相计时起点（score 吞吐分母域）
    let t_data = Instant::now();
    let writer = tokio::spawn(async move {
        let r = send_pattern(&mut host, MIB, SEED_A).await;
        (r, host)
    });

    // 事件 3：FellBack（guest 杀 QUIC → controller quic_dead 回退）
    let ev = tokio::time::timeout(EVENT_GUARD, rx.recv())
        .await
        .map_err(|_| anyhow!("host fallback event guard"))?
        .ok_or_else(|| anyhow!("host event channel closed"))?;
    match ev {
        PathEvent::FellBack(reason) => {
            *fallback = true;
            anyhow::ensure!(
                reason == "quic_dead",
                "host fell back with unexpected reason {reason:?}"
            );
        }
        other => bail!("host expected FellBack, got {other:?}"),
    }
    // 逐事件打印（guest 任务已在并发打印其事件——stdout 行序=时间序）
    let ev_fell_back = "fell_back quic_dead".to_string();
    println!("event {ev_fell_back}");

    // 写任务收尾：全量写入应已完成；若被关闭帧抢先报错而 guest 校验通过则属假失败（容忍）
    let (wres, mut host) = writer
        .await
        .map_err(|_| anyhow!("writer task join"))?;
    if let Err(e) = &wres {
        eprintln!("quicprobe: writer error (tolerated if guest verified): {e:#}");
    }

    // 回退段：经中继写尾段（controller active 已换回 relay 句柄）
    send_pattern(&mut host, RELAY_TAIL_BYTES, SEED_B)
        .await
        .context("host relay tail write")?;
    let data_secs = t_data.elapsed().as_secs_f64().max(1e-9);
    drop(host);
    drop(rx);

    let (guest_events, tail_event, rtt_ms) = guest
        .await
        .map_err(|_| anyhow!("guest task join"))?
        .context("guest task")?;

    // events 数组序（时间序）：host punch/promoted 已在头部 → guest 数据段 → host 回退 → 尾段
    events.extend(guest_events);
    events.push(ev_fell_back);
    events.push(tail_event);

    // score（C-E）：本轮实测吞吐（全部数据字节/数据相时长）+ guest 侧冻结交换 RTT 采样
    let throughput_mbps = (MIB + RELAY_TAIL_BYTES) as f64 * 8.0 / data_secs / 1_000_000.0;
    Ok((MIB + RELAY_TAIL_BYTES, score_for(throughput_mbps, rtt_ms)))
}

// ---------- pair ----------

/// 直连指纹交换（pair 信任锚，见模块文档）：双端对称，150ms 补发节奏，按源地址+帧校验过滤。
/// 收到对端帧后再补发 FPX_DIRECT_SETTLE 帧——对端可能仍在 race 宽限 drain 中吞掉了首轮帧
/// （首次实链实证：host 帧被 guest 宽限 drain 吞掉，guest 侧 deadline 超时，握手级联失败）。
fn fpx_direct(
    sock: &std::net::UdpSocket,
    peer: SocketAddr,
    my_fp: [u8; 32],
) -> Result<[u8; 32]> {
    sock.set_read_timeout(Some(FPX_DIRECT_TICK))
        .context("fpx read timeout")?;
    let mut got: Option<[u8; 32]> = None;
    let mut settle = 0u32;
    let deadline = Instant::now() + FPX_DIRECT_BUDGET;
    while got.is_none() || settle > 0 {
        if Instant::now() >= deadline {
            bail!("fpx_direct: no peer fingerprint frame");
        }
        sock.send_to(&fpx_frame(&my_fp), peer)
            .context("fpx send")?;
        if got.is_some() {
            settle -= 1;
        }
        let mut buf = [0u8; 64];
        match sock.recv_from(&mut buf) {
            Ok((n, src)) if src == peer && n == 39 => {
                if let Ok(fp) = fpx_parse(&buf[..39]) {
                    if got.is_none() {
                        got = Some(fp);
                        settle = FPX_DIRECT_SETTLE;
                    }
                }
            }
            // 超时/ICMP ConnectionReset（Windows 异源噪声）——下一轮补发继续（race 同款容忍）
            _ => {}
        }
    }
    // 收束：还原阻塞语义交还 endpoint_from_socket
    sock.set_read_timeout(None).ok();
    Ok(got.expect("loop exit implies received"))
}

/// host 侧冻结晋升（R3-F2：与 PathController 相同冻结序；stream 1 open_bi 发起）。
/// last_seq=stream 0 应用字节自计数（本探针数据段在晋升后，恒 0）。
/// T6 KI-019 对称形：帧 1=guest ACK(echo=last_seq)，帧 2=guest 对称 FREEZE(guest_seq)，
/// host 回执 FREEZE_ACK(echo=guest_seq)。pair 模式无 relay 域字节→guest_seq 恒 0，
/// 对称 drain 屏障退化为即时通过（真屏障语义在 controller 实文）。
async fn host_freeze_promote(conn: &quinn::Connection, last_seq: u64) -> Result<()> {
    let (mut cs, mut cr) = conn
        .open_bi()
        .await
        .context("host open control stream")?;
    cs.write_all(&encode_frame(&FreezeFrame { kind: FREEZE, count: last_seq }))
        .await
        .context("host freeze write")?;
    // 帧 1：guest ACK——echo 必须与 last_seq 一致（P18 计数比对单源——导入面）
    let mut fbuf = [0u8; FRAME_LEN];
    tokio::time::timeout(FREEZE_ACK_TIMEOUT, cr.read_exact(&mut fbuf))
        .await
        .map_err(|_| anyhow!("host freeze ack timeout"))??;
    let f = decode_frame(&fbuf).map_err(|e| anyhow!("host ack decode: {e:?}"))?;
    anyhow::ensure!(
        f.kind == FREEZE_ACK && counts_match(last_seq, f.count),
        "host freeze ack mismatch (kind={}, echo={})",
        f.kind,
        f.count
    );
    // 帧 2：guest 对称 FREEZE(guest_seq)
    let mut sbuf = [0u8; FRAME_LEN];
    tokio::time::timeout(FREEZE_ACK_TIMEOUT, cr.read_exact(&mut sbuf))
        .await
        .map_err(|_| anyhow!("host symmetric freeze timeout"))??;
    let g = decode_frame(&sbuf).map_err(|e| anyhow!("host symmetric freeze decode: {e:?}"))?;
    anyhow::ensure!(g.kind == FREEZE, "host: non-FREEZE symmetric frame (kind={})", g.kind);
    // 回执 guest 对称冻结（echo 原计数）
    cs.write_all(&encode_frame(&FreezeFrame { kind: FREEZE_ACK, count: g.count }))
        .await
        .context("host symmetric ack write")?;
    Ok(())
}

/// guest 侧冻结应答（accept_bi→读 FREEZE→drain-to-count 屏障→counts_match→ACK）。
/// T6 KI-019 对称形：ACK(echo) 后连发自身 FREEZE(guest_seq)——pair 模式无 relay 域
/// 字节，guest_seq 恒 0；随后等 host 对称 ACK（echo=guest_seq，counts_match 校验）。
/// host 对称 ACK 读完即 promotion 完成（litmus P20 置位点在调用方）。
async fn guest_freeze_ack(conn: &quinn::Connection) -> Result<()> {
    let (mut cs, mut cr) = conn
        .accept_bi()
        .await
        .context("guest accept control stream")?;
    let mut fbuf = [0u8; FRAME_LEN];
    cr.read_exact(&mut fbuf)
        .await
        .context("guest freeze read")?;
    let frame = decode_frame(&fbuf).map_err(|e| anyhow!("guest freeze decode: {e:?}"))?;
    anyhow::ensure!(frame.kind == FREEZE, "guest: non-FREEZE control frame");

    // 跨流同步屏障（litmus P14）：等 stream 0 应用读追平 count 再比对（总窗=FREEZE_ACK_TIMEOUT）
    let read_counter = AtomicU64::new(0);
    let deadline = tokio::time::Instant::now() + FREEZE_ACK_TIMEOUT;
    loop {
        let cur = read_counter.load(Ordering::Relaxed);
        if cur >= frame.count {
            break;
        }
        if tokio::time::Instant::now() >= deadline {
            bail!("guest freeze drain timeout ({} < {})", cur, frame.count);
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    anyhow::ensure!(
        counts_match(frame.count, read_counter.load(Ordering::Relaxed)),
        "guest freeze count mismatch"
    );
    // 对称冻结点：ACK(echo) + FREEZE(guest_seq=0) 连发（双向语义复用，零新帧型）
    let guest_seq = 0u64;
    cs.write_all(&encode_frame(&FreezeFrame { kind: FREEZE_ACK, count: frame.count }))
        .await
        .context("guest freeze ack write")?;
    cs.write_all(&encode_frame(&FreezeFrame { kind: FREEZE, count: guest_seq }))
        .await
        .context("guest symmetric freeze write")?;
    // 等 host 对称 ACK（echo=guest_seq）
    let mut abuf = [0u8; FRAME_LEN];
    tokio::time::timeout(FREEZE_ACK_TIMEOUT, cr.read_exact(&mut abuf))
        .await
        .map_err(|_| anyhow!("guest symmetric ack timeout"))??;
    let a = decode_frame(&abuf).map_err(|e| anyhow!("guest symmetric ack decode: {e:?}"))?;
    anyhow::ensure!(
        a.kind == FREEZE_ACK && counts_match(guest_seq, a.count),
        "guest symmetric ack mismatch (kind={}, echo={})",
        a.kind,
        a.count
    );
    Ok(())
}

/// 收束分类（角色不对称，防「非旗标方抢先 graceful 关闭吞掉 kill 轮」——kill-after 实测教训）：
/// - 旗标方（任意角色）：等 killer 触发（计时起点=Promoted，R1-F10）→ fallback=true。
/// - host 非旗标方=收束 leader：零时窗探测对端先关（guest 侧旗标先到形态），
///   否则本端 graceful 收束并限时 drain（pairprobe 同款防丢关帧）。
/// - guest 非旗标方=跟随者：等 host 关闭并按关码分类（code 1=kill-after→fallback=true；
///   code 0=graceful→正常）。抢先关闭会让 host 的 kill 永远无法被对端观测。
async fn conclude_pair(
    conn: &quinn::Connection,
    is_server: bool,
    killer: Option<JoinHandle<()>>,
    events: &mut Vec<String>,
) -> (bool, i32) {
    if let Some(killer) = killer {
        // 旗标方：kill 触发即直连拆除（code 1）
        let _ = tokio::time::timeout(PEER_CLOSE_GUARD, killer).await;
        emit_event(events, "killed_after_promote".into());
        // 限时 drain：等关帧握手完成再退出（防 process::exit 抢在关帧 flush 前——pairprobe 同款）
        let _ = tokio::time::timeout(DRAIN_WAIT, conn.closed()).await;
        emit_event(events, "fell_back quic_dead".into());
        return (true, 0);
    }
    if is_server {
        // host leader：零时窗探测对端是否已先关
        if let Ok(err) = tokio::time::timeout(P19_PEEK, conn.closed()).await {
            if let quinn::ConnectionError::ApplicationClosed(ac) = &err {
                if ac.error_code == quinn::VarInt::from_u32(KILL_CODE) {
                    emit_event(events, "fell_back quic_dead".into());
                    return (true, 0);
                }
            }
            emit_event(events, format!("fell_back {err}"));
            return (true, 1);
        }
        // 本端 graceful 收束（close 后限时 drain：等关帧握手完成，防 process::exit 抢在帧前）
        conn.close(quinn::VarInt::from_u32(0), b"quicprobe done");
        let _ = tokio::time::timeout(DRAIN_WAIT, conn.closed()).await;
        emit_event(events, "peer_closed_graceful".into());
        return (false, 0);
    }
    // guest 跟随者：等 host 关闭（base=graceful code0；kill 轮=code1）
    match tokio::time::timeout(PEER_CLOSE_GUARD, conn.closed()).await {
        Ok(quinn::ConnectionError::ApplicationClosed(ac))
            if ac.error_code == quinn::VarInt::from_u32(KILL_CODE) =>
        {
            emit_event(events, "fell_back quic_dead".into());
            (true, 0)
        }
        Ok(_) => {
            emit_event(events, "peer_closed_graceful".into());
            (false, 0)
        }
        Err(_) => {
            emit_event(events, "close_guard_timeout".into());
            (false, 1)
        }
    }
}

/// pair 类会话度量（末行 JSON bytes/guest_freeze_overflow_bytes/score 的输入面）。
struct PairMetrics {
    bytes: u64,
    guest_freeze_overflow_bytes: u64,
    /// 冻结交换 RTT 采样（本端视角，ms）
    rtt_ms: f64,
    /// 数据相时长（自冻结交换始至方向 2 止；吞吐分母域）
    data_secs: f64,
}

/// score（C-E）输入合成：实测吞吐 = bytes*8/时长（Mbps），RTT=冻结交换采样。
fn metrics_score(m: &PairMetrics) -> f64 {
    let throughput_mbps = m.bytes as f64 * 8.0 / m.data_secs.max(1e-9) / 1_000_000.0;
    score_for(throughput_mbps, m.rtt_ms)
}

#[allow(clippy::too_many_arguments)]
fn pair_outcome(
    scenario: &'static str,
    promoted: bool,
    fallback: bool,
    metrics: &PairMetrics,
    source: Option<&'static str>,
    events: Vec<String>,
    code: i32,
) -> i32 {
    emit_json(&Outcome {
        scenario,
        promoted,
        fallback,
        bytes: metrics.bytes,
        guest_freeze_overflow_bytes: metrics.guest_freeze_overflow_bytes,
        score: metrics_score(metrics),
        source,
        events,
    });
    code
}

async fn run_pair(
    role_arg: RoleArg,
    sid: String,
    peers: Vec<SocketAddr>,
    listen: SocketAddr,
    kill_after: Option<u64>,
    kill_before_promote: bool,
    freeze_window_guest_write: bool,
) -> i32 {
    let role = Role::from(role_arg);
    // kill-before-promote / freeze-window-guest-write 仅 guest（host 恒为晋升发起方
    // 不收 FREEZE——R2-F-R2A-2；窗口写=guest 行为，host 无此语义）
    if kill_before_promote && role == Role::Host {
        usage_error("--kill-before-promote is guest-only (host always initiates promotion)");
    }
    if freeze_window_guest_write && role == Role::Host {
        usage_error("--freeze-window-guest-write is guest-only (host always initiates promotion)");
    }
    if peers.is_empty() {
        usage_error("--peers must list at least one candidate ip:port");
    }

    let mut promoted = false;
    let mut fallback = false;
    let mut events: Vec<String> = Vec::new();

    let run = pair_session(
        &sid,
        role,
        &peers,
        listen,
        kill_after,
        kill_before_promote,
        freeze_window_guest_write,
        &mut promoted,
        &mut fallback,
        &mut events,
    )
    .await;
    match run {
        Ok(metrics) => pair_outcome("pair", promoted, fallback, &metrics, None, events, 0),
        Err(e) => {
            eprintln!("quicprobe: pair failed: {e:#}");
            let empty = PairMetrics { bytes: 0, guest_freeze_overflow_bytes: 0, rtt_ms: 0.0, data_secs: 1.0 };
            pair_outcome("pair", promoted, fallback, &empty, None, events, 1)
        }
    }
}

/// relay-candidates 模式（C-F ①）：C-C get_candidates 拉对端候选替换 --peers 直注，
/// 其余=pair 逻辑；末行 JSON 增 "source":"rendezvous"。
async fn run_relay_candidates(
    api: String,
    session: String,
    token: String,
    role_arg: RoleArg,
    listen: SocketAddr,
) -> i32 {
    let role = Role::from(role_arg);
    let mut promoted = false;
    let mut fallback = false;
    let mut events: Vec<String> = Vec::new();

    let run = async {
        let client = ReportClient::new(api, token);
        let cands = client
            .get_candidates(&session)
            .await
            // G3：错误面不含 sid/token 真值（ReportError 无 anyhow Context，map_err 具名）
            .map_err(|e| anyhow!("get_candidates failed: {e:?}"))?;
        let peers = filter_direct_candidates(&cands);
        anyhow::ensure!(
            !peers.is_empty(),
            "no usable direct candidates from rendezvous (relay-type excluded)"
        );
        emit_event(&mut events, format!("rendezvous_candidates count={}", peers.len()));
        pair_session(
            &session,
            role,
            &peers,
            listen,
            None,
            false,
            false,
            &mut promoted,
            &mut fallback,
            &mut events,
        )
        .await
    }
    .await;
    match run {
        Ok(metrics) => pair_outcome("relay-candidates", promoted, fallback, &metrics, Some("rendezvous"), events, 0),
        Err(e) => {
            eprintln!("quicprobe: relay-candidates failed: {e:#}");
            let empty = PairMetrics { bytes: 0, guest_freeze_overflow_bytes: 0, rtt_ms: 0.0, data_secs: 1.0 };
            pair_outcome("relay-candidates", promoted, fallback, &empty, Some("rendezvous"), events, 1)
        }
    }
}

/// pair 会话主体（pair 与 relay-candidates 共用）。返回会话度量；promoted/fallback
/// 经 &mut 回填（失败路径也产 JSON）。
#[allow(clippy::too_many_arguments)]
async fn pair_session(
    sid: &str,
    role: Role,
    peers: &[SocketAddr],
    listen: SocketAddr,
    kill_after: Option<u64>,
    kill_before_promote: bool,
    freeze_window_guest_write: bool,
    promoted: &mut bool,
    fallback: &mut bool,
    events: &mut Vec<String>,
) -> Result<PairMetrics> {
    let tag = demux_tag(sid);
    let identity = Identity::generate().context("identity")?;

    // 打洞 socket 绑定 --listen；竞速窗口=契约 PUNCH_WINDOW
    let sock = std::net::UdpSocket::bind(listen).context("bind listen")?;
    let raced = race(to_tokio_udp(sock)?, tag, role, peers, PUNCH_WINDOW)
        .await
        .context("race")?;
    // T5 B 三态迁移（C1）：probe 只走确认路径——Partial（单向观察源在场）/Timeout
    // 未确认即按 race 失败收场（公开面同步，裁定 1）
    let RaceOutcome::Confirmed { socket: raced_sock, confirmed_addr } = raced else {
        bail!("race did not confirm (timeout or partial-only)");
    };
    emit_event(events, format!("punch_confirmed {}", confirmed_addr));
    // 竞速确认=直连路径已尝试；此后任何拆除（旗标/对端杀/异常）都计 fallback=true。
    // 正常 graceful 收束路径由 conclude_pair 以分类结果覆写回 false。
    *fallback = true;

    // 直连指纹交换（双端对称先写后读；race 交出的 socket 原样复用）
    let peer_fp = fpx_direct(&raced_sock, confirmed_addr, identity.fingerprint())
        .context("fpx_direct")?;
    emit_event(events, format!("fpx_direct_ok fp={}", fp_short(&peer_fp)));

    // 同 socket 建 QUIC 端点（NAT 映射不换——R3 构造约束）
    let is_server = role == Role::Host;
    let ep = endpoint_from_socket(raced_sock, is_server, peer_fp, &identity)
        .context("endpoint")?;
    let conn = tokio::time::timeout(HANDSHAKE_WINDOW, async {
        if is_server {
            let incoming = ep.accept().await.ok_or_else(|| anyhow!("endpoint closed"))?;
            incoming.await.context("handshake")
        } else {
            let connecting = ep
                .connect(confirmed_addr, SERVER_NAME)
                .context("connect call")?;
            connecting.await.context("handshake")
        }
    })
    .await
    .map_err(|_| anyhow!("handshake window elapsed"))??;
    emit_event(events, "handshake_ok".into());

    // --kill-before-promote（guest）：握手完成即杀（P19：单次探测 FREEZE 是否已到；
    // 已到=no-op 轮记录后照杀，T5 侧重跑）
    if kill_before_promote {
        let already = tokio::time::timeout(P19_PEEK, conn.accept_bi()).await;
        if matches!(already, Ok(Ok(_))) {
            emit_event(events, "noop_freeze_already_arrived".into());
        }
        drop(conn);
        drop(ep);
        emit_event(events, "killed_before_promote".into());
        // 静默窗：让 drop 触发的自动 ApplicationClose 有时间出帧（driver 生存期由连接内部保活，
        // 但 process::exit 会终止运行时——出帧需先于退出）
        tokio::time::sleep(Duration::from_millis(200)).await;
        *fallback = true;
        return Ok(PairMetrics { bytes: 0, guest_freeze_overflow_bytes: 0, rtt_ms: 0.0, data_secs: 1.0 });
    }

    // stream 0=数据流（公告字节由 accept_or_open 透明处理；host=accept_bi / guest=open_bi）
    let mut q0 = accept_or_open(conn.clone(), !is_server)
        .await
        .context("stream 0 setup")?;

    // 冻结晋升（R3-F2：与 PathController 相同冻结序——T6 KI-019 对称形；无 relay 可关，
    // 跳过中继关闭步）；数据相计时起点=冻结交换始（含 guest 窗口写）
    let t_data = Instant::now();
    let mut guest_freeze_overflow_bytes = 0u64;
    let mut dir2_start = 0u64;
    let rtt: Duration;
    if is_server {
        let t0 = Instant::now();
        host_freeze_promote(&conn, 0).await.context("freeze promote")?;
        rtt = t0.elapsed();
    } else if freeze_window_guest_write {
        // KI-019 验证：窗口写与冻结交换并发（#[tokio::main] 默认多线程 RT——真并发）；
        // 计数面=晋升完成时已写出字节数（真系统语义=转 relay 字节数）
        let written = Arc::new(AtomicU64::new(0));
        let wcount = written.clone();
        let writer = tokio::spawn(freeze_window_writer(q0, GUEST_WINDOW_WRITE_CAP, wcount));
        let t0 = Instant::now();
        guest_freeze_ack(&conn).await.context("freeze ack")?;
        rtt = t0.elapsed();
        guest_freeze_overflow_bytes = written.load(Ordering::Relaxed);
        let (q0b, total_written) = writer.await.context("window writer join")??;
        q0 = q0b;
        dir2_start = total_written;
        emit_event(
            events,
            format!(
                "freeze_window_written bytes={total_written} overflow={guest_freeze_overflow_bytes}"
            ),
        );
    } else {
        let t0 = Instant::now();
        guest_freeze_ack(&conn).await.context("freeze ack")?;
        rtt = t0.elapsed();
    }
    *promoted = true;
    emit_event(events, "promoted".into());

    // --kill-after：计时起点=Promoted 事件（本端）
    let killer = kill_after.map(|secs| {
        let c = conn.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(secs)).await;
            c.close(quinn::VarInt::from_u32(KILL_CODE), b"kill-after");
        })
    });

    // 双向各写读 1MiB：host→guest 先、guest→host 后；传输被杀中断=记录部分量后走收束
    let mut bytes = 0u64;
    let mut died = false;
    // 方向 1：host 发 / guest 收
    if !died {
        let r = if is_server {
            send_pattern(&mut q0, MIB, SEED_A).await
        } else {
            verify_read(&mut q0, MIB, SEED_A, None).await
        };
        match r {
            Ok(n) => {
                bytes += n;
                emit_event(events, format!("data_ok dir=host_to_guest bytes={n}"));
            }
            Err(e) => {
                died = true;
                emit_event(events, format!("transfer_error dir=host_to_guest {e:#}"));
            }
        }
    }
    // 方向 2：guest 发 / host 收（T6：guest 侧自 dir2_start 续写窗口前缀后的余段）
    if !died {
        let r = if is_server {
            verify_read(&mut q0, MIB, SEED_B, None).await
        } else {
            send_pattern_from(&mut q0, dir2_start, MIB - dir2_start, SEED_B).await
        };
        match r {
            Ok(n) => {
                // bytes 口径含窗口前缀（dir2_start）：guest 全流恒 MIB，与 host 对称
                bytes += n + dir2_start;
                emit_event(events, format!("data_ok dir=guest_to_host bytes={}", n + dir2_start));
            }
            // 末段无需 died 标记（其后直接收束分类）
            Err(e) => {
                emit_event(events, format!("transfer_error dir=guest_to_host {e:#}"));
            }
        }
    }
    drop(q0);

    // 收束分类：旗标方等 killer；host 非旗标方 graceful 收束；guest 非旗标方等 host 关闭
    let (fell_back, code) = conclude_pair(&conn, is_server, killer, events).await;
    *fallback = fell_back;
    if code != 0 {
        bail!("pair concluded abnormally");
    }
    let data_secs = t_data.elapsed().as_secs_f64().max(1e-9);
    Ok(PairMetrics {
        bytes,
        guest_freeze_overflow_bytes,
        rtt_ms: rtt.as_secs_f64() * 1000.0,
        data_secs,
    })
}

// ---------- T6 单元测试 ----------

#[cfg(test)]
mod tests {
    use super::*;

    /// T6 具名测试（③构造性·内存对）：`--freeze-window-guest-write` 窗口写计数——
    /// tokio duplex 内存对上 cap 写满、overflow 计数面 >0、字节=SEED_B 图案；
    /// 方向 2 余段自 offset=实写出量经 send_pattern_from 续写，图案连续无重叠无缝隙
    /// （与 pair 方向 2 的集成点同型）。
    #[tokio::test]
    async fn freeze_window_writer_overflow_constructive() {
        let cap: u64 = GUEST_WINDOW_WRITE_CAP;
        let rem: u64 = 3 * CHUNK as u64;
        let (tx, mut rx) = tokio::io::duplex(CHUNK * 2);
        let written = Arc::new(AtomicU64::new(0));
        let wcount = written.clone();
        // stage2：窗口写 → 拿回写端 → 方向 2 余段续写（pair 模式同构）
        let stage2 = tokio::spawn(async move {
            let (mut w, total) = freeze_window_writer(tx, cap, wcount)
                .await
                .expect("window writer io");
            assert_eq!(total, cap, "窗口写必须写满 cap");
            send_pattern_from(&mut w, total, rem, SEED_B)
                .await
                .expect("continuation write");
        });
        // 读端并发消费（内存对对侧）：恰收 cap+rem 且全流图案连续
        let reader = tokio::spawn(async move {
            let mut got = Vec::with_capacity((cap + rem) as usize);
            let mut chunk = vec![0u8; CHUNK];
            while (got.len() as u64) < cap + rem {
                let n = rx.read(&mut chunk).await.expect("reader io");
                assert!(n > 0, "unexpected EOF at {}", got.len());
                got.extend_from_slice(&chunk[..n]);
            }
            got
        });
        let (s2, got) = tokio::join!(stage2, reader);
        s2.expect("stage2 join");
        let got = got.expect("reader join");
        assert_eq!(got.len(), (cap + rem) as usize);
        for (i, b) in got.iter().enumerate() {
            assert_eq!(*b, pattern_byte(i as u64, SEED_B), "pattern offset {i}");
        }
        let overflow = written.load(Ordering::Relaxed);
        assert!(overflow > 0, "构造性：guest_freeze_overflow_bytes 必 >0");
    }

    /// T6 具名测试：C-C 候选过滤——relay 型剔除（非 p2p 直连候选），lan/ipv4_srflx/ipv6
    /// 保留且按 store 顺序；ip/port 解析逐字段正确。
    #[test]
    fn filter_direct_candidates_excludes_relay() {
        let cands = vec![
            Candidate { r#type: "lan".into(), ip: "192.168.1.10".into(), port: 5000, priority: 100 },
            Candidate { r#type: "relay".into(), ip: "203.0.113.31".into(), port: 443, priority: 1 },
            Candidate { r#type: "ipv4_srflx".into(), ip: "1.2.3.4".into(), port: 6000, priority: 50 },
            Candidate { r#type: "ipv6".into(), ip: "::1".into(), port: 7000, priority: 40 },
        ];
        let peers = filter_direct_candidates(&cands);
        let expect: Vec<SocketAddr> = vec![
            SocketAddr::from(([192, 168, 1, 10], 5000)),
            SocketAddr::from(([1, 2, 3, 4], 6000)),
            SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], 7000)),
        ];
        assert_eq!(peers, expect, "relay 剔除、其余保序");
    }

    /// T6 具名测试：score 字段接线（C-E）——必经 crate path_score 导入面（禁复制公式/
    /// 常量）；is_relay=false（探针三模式晋升后承载恒为 QUIC 直连）。
    #[test]
    fn score_field_wiring_calls_path_score() {
        let (t, r) = (5.54, 42.0);
        assert_eq!(
            score_for(t, r),
            aerofold_transport_quic::score::path_score(t, r, false),
            "score 必须等于 path_score(实测吞吐, 实测 rtt, false)"
        );
    }
}
