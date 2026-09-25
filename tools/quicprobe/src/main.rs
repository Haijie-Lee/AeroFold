//! quicprobe — AeroFold QUIC 打洞 fast-path 探针（U-M2-05 T4）。
//!
//! 契约源：docs/plans/2026-09-25-u-m2-05-quic-punch-plan.md §4 T4（逐字实现）。
//! 两个场景：
//! - `selftest`：单进程内存 relay+本机 UDP 全链——FPX→race→QUIC→晋升→写读→杀 QUIC→回退，
//!   逐事件打印。host 侧=真 PathController；guest 侧=探针受控 manual 对端
//!   （FPX/打洞应答/QUIC client/FREEZE ACK 全走 crate 公共面）。relay=crate testutil 的
//!   DuplexConn 内存对（memory_relay_pair）+打洞 socket 注入注册表（T3 建）。
//! - `pair`：双进程直注候选——`--role host|guest --sid S --peers ip:port[,…] --listen ip:port`，
//!   同 sid/tag 配对，跳过 FPX 直接 race+QUIC+双向各写读 1MiB（host→guest 先、guest→host 后；
//!   JSON bytes=双场合计；guest 的 promoted=FREEZE/ACK 完成即置位，litmus P20）。
//!   FREEZE/ACK 编解码与计数比较从 aerofold-transport-quic::freeze 导入复用（litmus P18，
//!   探针内零复制实现）；晋升形态=QUIC stream 1 走与 PathController 相同冻结序
//!   （host 恒发起；无 relay 可关，跳过中继关闭步，R3-F2）。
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
//! 出口：末行单行 JSON `{"scenario","promoted","fallback","bytes","events"}`（serde_json
//! preserve_order 保字段序）。退出码：0=按场景脚本走完（含旗标注入轮）；1=运行失败；2=用法错。
//! G4：sid 不入 stdout/stderr/JSON（事件行只含地址与指纹前缀——公钥哈希可记录）。

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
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
use aerofold_transport_quic::punch::{
    decode, demux_tag, encode_ack, race, PunchAck, Role, Wire,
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
        } => run_pair(role, sid, peers, listen, kill_after, kill_before_promote).await,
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
    events: Vec<String>,
}

fn emit_event(events: &mut Vec<String>, s: String) {
    println!("event {s}");
    events.push(s);
}

fn emit_json(out: &Outcome) {
    // process::exit 不走析构，须先显式 flush（pairprobe 同款）
    use std::io::Write as _;
    let line = json!({
        "scenario": out.scenario,
        "promoted": out.promoted,
        "fallback": out.fallback,
        "bytes": out.bytes,
        "events": out.events,
    });
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "{line}");
    let _ = stdout.flush();
}

// ---------- 共用原语 ----------

/// 确定性字节图案：byte(i,seed)=(i*31+seed) mod 256——逐字节断言零重零失。
fn pattern_byte(i: u64, seed: u8) -> u8 {
    (i.wrapping_mul(31).wrapping_add(seed as u64) & 0xFF) as u8
}

/// 写 total 字节图案（泛型：QuicConn / Box<PathController> / Pin<Box<dyn TransportConn>> 通用）。
async fn send_pattern<W: AsyncWrite + Unpin>(w: &mut W, total: u64, seed: u8) -> Result<u64> {
    let mut chunk = vec![0u8; CHUNK];
    let mut sent = 0u64;
    while sent < total {
        let n = chunk.len().min((total - sent) as usize);
        for (k, b) in chunk[..n].iter_mut().enumerate() {
            *b = pattern_byte(sent + k as u64, seed);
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
/// FPX→打洞应答→QUIC client→stream0/1→FREEZE ACK→读 1MiB→杀 QUIC→读中继尾段。
/// 返回（数据段事件串, 尾段事件串）。
async fn manual_guest(
    relay: Box<dyn TransportConn + Send>,
    responder: std::net::UdpSocket,
    tag: [u8; 16],
) -> Result<(Vec<String>, String)> {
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
    // ACK（echo 原计数）——计数比较走 crate freeze 导入面（litmus P18）
    cs.write_all(&encode_frame(&FreezeFrame { kind: FREEZE_ACK, count: frame.count }))
        .await
        .context("guest freeze ack write")?;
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
    Ok((events, tail_event))
}

async fn run_selftest() -> i32 {
    let mut promoted = false;
    let mut fallback = false;
    let mut events: Vec<String> = Vec::new();

    let verdict = run_selftest_inner(&mut promoted, &mut fallback, &mut events).await;
    match verdict {
        Ok(bytes) => {
            emit_json(&Outcome { scenario: "selftest", promoted, fallback, bytes, events });
            0
        }
        Err(e) => {
            eprintln!("quicprobe: selftest failed: {e:#}");
            emit_json(&Outcome { scenario: "selftest", promoted, fallback, bytes: 0, events });
            1
        }
    }
}

async fn run_selftest_inner(
    promoted: &mut bool,
    fallback: &mut bool,
    events: &mut Vec<String>,
) -> Result<u64> {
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

    // QUIC 段写读：写任务并发（guest 读驱动 quinn 流控），guest 读毕杀 QUIC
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
    drop(host);
    drop(rx);

    let (guest_events, tail_event) = guest
        .await
        .map_err(|_| anyhow!("guest task join"))?
        .context("guest task")?;

    // events 数组序（时间序）：host punch/promoted 已在头部 → guest 数据段 → host 回退 → 尾段
    events.extend(guest_events);
    events.push(ev_fell_back);
    events.push(tail_event);

    Ok(MIB + RELAY_TAIL_BYTES)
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
async fn host_freeze_promote(conn: &quinn::Connection, last_seq: u64) -> Result<()> {
    let (mut cs, mut cr) = conn
        .open_bi()
        .await
        .context("host open control stream")?;
    cs.write_all(&encode_frame(&FreezeFrame { kind: FREEZE, count: last_seq }))
        .await
        .context("host freeze write")?;
    let mut fbuf = [0u8; FRAME_LEN];
    tokio::time::timeout(FREEZE_ACK_TIMEOUT, cr.read_exact(&mut fbuf))
        .await
        .map_err(|_| anyhow!("host freeze ack timeout"))??;
    let f = decode_frame(&fbuf).map_err(|e| anyhow!("host ack decode: {e:?}"))?;
    // echo 必须与 last_seq 一致（P18 计数比对单源——导入面）
    anyhow::ensure!(
        f.kind == FREEZE_ACK && counts_match(last_seq, f.count),
        "host freeze ack mismatch (kind={}, echo={})",
        f.kind,
        f.count
    );
    Ok(())
}

/// guest 侧冻结应答（accept_bi→读 FREEZE→drain-to-count 屏障→counts_match→ACK）。
/// ACK 写毕即置位 promoted（litmus P20）。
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
    cs.write_all(&encode_frame(&FreezeFrame { kind: FREEZE_ACK, count: frame.count }))
        .await
        .context("guest freeze ack write")?;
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

#[allow(clippy::too_many_arguments)]
fn pair_outcome(
    scenario: &'static str,
    promoted: bool,
    fallback: bool,
    bytes: u64,
    events: Vec<String>,
    code: i32,
) -> i32 {
    emit_json(&Outcome { scenario, promoted, fallback, bytes, events });
    code
}

async fn run_pair(
    role_arg: RoleArg,
    sid: String,
    peers: Vec<SocketAddr>,
    listen: SocketAddr,
    kill_after: Option<u64>,
    kill_before_promote: bool,
) -> i32 {
    let role = Role::from(role_arg);
    // kill-before-promote 仅 guest（host 恒为晋升发起方不收 FREEZE——R2-F-R2A-2）
    if kill_before_promote && role == Role::Host {
        usage_error("--kill-before-promote is guest-only (host always initiates promotion)");
    }
    if peers.is_empty() {
        usage_error("--peers must list at least one candidate ip:port");
    }

    let mut promoted = false;
    let mut fallback = false;
    let mut events: Vec<String> = Vec::new();

    match pair_session(&sid, role, &peers, listen, kill_after, kill_before_promote, &mut promoted, &mut fallback, &mut events).await {
        Ok(bytes) => pair_outcome("pair", promoted, fallback, bytes, events, 0),
        Err(e) => {
            eprintln!("quicprobe: pair failed: {e:#}");
            pair_outcome("pair", promoted, fallback, 0, events, 1)
        }
    }
}

/// pair 会话主体。返回双场合计字节数；promoted/fallback 经 &mut 回填（失败路径也产 JSON）。
#[allow(clippy::too_many_arguments)]
async fn pair_session(
    sid: &str,
    role: Role,
    peers: &[SocketAddr],
    listen: SocketAddr,
    kill_after: Option<u64>,
    kill_before_promote: bool,
    promoted: &mut bool,
    fallback: &mut bool,
    events: &mut Vec<String>,
) -> Result<u64> {
    let tag = demux_tag(sid);
    let identity = Identity::generate().context("identity")?;

    // 打洞 socket 绑定 --listen；竞速窗口=契约 PUNCH_WINDOW
    let sock = std::net::UdpSocket::bind(listen).context("bind listen")?;
    let raced = race(to_tokio_udp(sock)?, tag, role, peers, PUNCH_WINDOW)
        .await
        .context("race")?;
    emit_event(events, format!("punch_confirmed {}", raced.confirmed_addr));
    // 竞速确认=直连路径已尝试；此后任何拆除（旗标/对端杀/异常）都计 fallback=true。
    // 正常 graceful 收束路径由 conclude_pair 以分类结果覆写回 false。
    *fallback = true;

    // 直连指纹交换（双端对称先写后读；race 交出的 socket 原样复用）
    let peer_fp = fpx_direct(&raced.socket, raced.confirmed_addr, identity.fingerprint())
        .context("fpx_direct")?;
    emit_event(events, format!("fpx_direct_ok fp={}", fp_short(&peer_fp)));

    // 同 socket 建 QUIC 端点（NAT 映射不换——R3 构造约束）
    let is_server = role == Role::Host;
    let ep = endpoint_from_socket(raced.socket, is_server, peer_fp, &identity)
        .context("endpoint")?;
    let conn = tokio::time::timeout(HANDSHAKE_WINDOW, async {
        if is_server {
            let incoming = ep.accept().await.ok_or_else(|| anyhow!("endpoint closed"))?;
            incoming.await.context("handshake")
        } else {
            let connecting = ep
                .connect(raced.confirmed_addr, SERVER_NAME)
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
        return Ok(0);
    }

    // stream 0=数据流（公告字节由 accept_or_open 透明处理；host=accept_bi / guest=open_bi）
    let mut q0 = accept_or_open(conn.clone(), !is_server)
        .await
        .context("stream 0 setup")?;

    // 冻结晋升（R3-F2：与 PathController 相同冻结序；无 relay 可关，跳过中继关闭步）
    if is_server {
        host_freeze_promote(&conn, 0).await.context("freeze promote")?;
    } else {
        guest_freeze_ack(&conn).await.context("freeze ack")?;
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
    // 方向 2：guest 发 / host 收
    if !died {
        let r = if is_server {
            verify_read(&mut q0, MIB, SEED_B, None).await
        } else {
            send_pattern(&mut q0, MIB, SEED_B).await
        };
        match r {
            Ok(n) => {
                bytes += n;
                emit_event(events, format!("data_ok dir=guest_to_host bytes={n}"));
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
    Ok(bytes)
}
