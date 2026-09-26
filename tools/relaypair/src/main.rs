//! relaypair — AeroFold relay 双腿配对拨号件（U-M2-08 T3；plan §4 T3 / 矩阵 C-D 逐字实现）。
//!
//! CLI（C-D 契约面 + D-26 增旗）：
//! `relaypair --url <ws(s)://host/m2relay/pair> --session <SID> --host-ticket <T>
//!  --guest-ticket <T> --bytes <N> [--report-url <http://…/api/v1>] [--token <JWT>]
//!  [--rest-session <ID>]`
//!
//! 行为：host 腿先发起 attach（Review Focus 2；配对时序由服务端 wait-peer 窗口承载），
//! 成功后 guest 腿；host→guest 发 N 字节（数据面 = `RelayConn` 既有 AsyncWrite/AsyncRead
//! 读写路径，Noise 分段/信用闸门全在框架内——零自拼帧，FPX 无涉）；guest 恰收 N 字节后
//! 回 1B 应用层 ack（conn.rs poll_shutdown 的 verify-before-close 次序指令：close 会超车
//! 写管道在途数据，ack 是「对端收齐」的确定性凭证），双腿各走 graceful close（RelayConn
//! poll_shutdown → close 1000 交换）。T4 硬约束：上报仅挂显式收尾——host 腿 poll_shutdown
//! 即 C-A 上报点；本件 `#[tokio::main]` 默认多线程 RT（C-B block_in_place 桥接合法性前提）。
//!
//! 装配台账（T4 移交；D-26 修订）：`--report-url`+`--token` 成对在场 → host 腿
//! Params.usage_reporter = Some(...)；此时 `--rest-session <ID>` 在场 → FixedSessionReporter
//! （上报钉 REST 会话 id——D-26：票 sid 契约 32-hex 是 relay 独立 id 空间，C-A 端点
//! POST /api/v1/sessions/{id}/relay-usage 只认 REST 会话 id，票据 sid 恒 404）；缺省
//! 维持 ReportClient（上报 sid=票据 sid）。guest 腿一律 None——guest 侧装配 = 本单元
//! 范围外（T9）。上报 role 单源自 ticket（conn.rs poll_shutdown，Role::as_str 映射，
//! 禁硬编码）；`--session` 仅进末行 JSON 的 session 字段（G3：`%.8s`）。
//!
//! 出口：末行单行 JSON `{"scenario":"relay-pair","host_attach":<bool>,"guest_attach":<bool>,
//! "bytes":<N 实收>,"close_code":"<名或 1000>","session":"<SID %.8s>"}`（serde_json
//! preserve_order 保字段序）。退出码：0=成功判据达成（字节恰等 + 双腿 attach 均 true）；
//! 1=运行失败；2=用法错（clap 原生 / report-url 与 token 不成对）。
//! close_code 口径：双腿 graceful close → "1000"；读侧观测到中继协议关 → 注册表名
//! （"relay closed: NAME(0x…)" 文案提取）；未发生 close 交换（拨号失败等）→ "NONE"
//! 哨兵（非线上码值，仅信息面占位——注册表无成功语义码，禁造）。
//! G3 红线：ticket/token 真值零输出；sid 只出前 8 位；stderr 只带 URL 与错误摘要。

use std::io::Write as _;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use aerofold_report::ReportClient;
use aerofold_transport::{ConnectOpts, TransportError};
use aerofold_transport_relay::{
    connect_with_params, Params, ReportAck, ReportError, RelayConn, UsageReporter,
};
use clap::{CommandFactory, Parser};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[cfg(test)]
mod fake_pair_relay;
#[cfg(test)]
mod tests;

/// 发送块 64KiB 定长（conformance 同款；Noise ≤65519 分段在 writer 任务内，对接面无感）
const CHUNK: usize = 64 * 1024;
/// guest 收齐 N 字节的应用层 ack 字节（verify-before-close 凭证，见模块头）
const ACK_BYTE: u8 = 0x01;
/// 传输阶段整体预算（防半僵链路永久挂起；connect 阶段另有 Params 内建 10s 级超时）
const TRANSFER_BUDGET: Duration = Duration::from_secs(300);

// ---------- CLI ----------

#[derive(Debug, Parser)]
#[command(name = "relaypair", about = "AeroFold relay pair dial probe (U-M2-08 T3, plan C-D)")]
struct Args {
    /// m2relay /m2relay/pair WS 端点（公网数据面 wss://…；本地/测试 ws://…）
    #[arg(long)]
    url: String,
    /// 会话 id（仅进末行 JSON session 字段 %.8s；上报 sid 以 ticket 为准——wire 权威）
    #[arg(long)]
    session: String,
    /// host 能力票（JWT；G3 真值零输出）
    #[arg(long)]
    host_ticket: String,
    /// guest 能力票（JWT；G3 真值零输出）
    #[arg(long)]
    guest_ticket: String,
    /// host→guest 发送字节数（≥1；成功判据 = guest 实收恰等）
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    bytes: u64,
    /// relay-usage 上报基址（http:// 控制面；与 --token 成对在场才装配——C-D）
    #[arg(long)]
    report_url: Option<String>,
    /// 上报 Bearer token（G3：禁入输出/日志）
    #[arg(long)]
    token: Option<String>,
    /// REST 会话 id（D-26 上报 id 空间修正；与 --report-url/--token 同场生效）：在场时
    /// host 腿上报钉用该 id（C-A 端点只认 REST 会话 id，票 sid 属 relay 独立 id 空间）；
    /// 缺省维持现状=上报用票据 sid。仅影响上报路径，不进末行 JSON（session 字段仍
    /// 取 --session）
    #[arg(long)]
    rest_session: Option<String>,
}

fn usage_error(msg: &str) -> ! {
    eprintln!("error: {msg}");
    eprintln!("{}", Args::command().render_usage());
    std::process::exit(2);
}

// ---------- 出口面 ----------

/// 单次运行终态（stdout 末行 JSON 的字段源；close_code 口径见模块头）。
struct Outcome {
    host_attach: bool,
    guest_attach: bool,
    bytes: u64,
    close_code: String,
}

/// run 的完整结果：退出码 + 终态 + stderr 行（拨号失败须含 URL——brief 测试②判据）。
struct RunResult {
    code: i32,
    outcome: Outcome,
    err_line: Option<String>,
}

/// G3 `%.8s`：session 字段只取前 8 字符。
fn short_sid(session: &str) -> String {
    session.chars().take(8).collect()
}

/// 末行 JSON 序列化（emit 与测试③共用单一实现面，防双源漂移）。
fn json_line(out: &Outcome, session: &str) -> String {
    let line = json!({
        "scenario": "relay-pair",
        "host_attach": out.host_attach,
        "guest_attach": out.guest_attach,
        "bytes": out.bytes,
        "close_code": out.close_code,
        "session": short_sid(session),
    });
    line.to_string()
}

fn emit_json(out: &Outcome, session: &str) {
    // process::exit 不走 Drop，须先显式 flush（quicprobe 同款）
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "{}", json_line(out, session));
    let _ = stdout.flush();
}

/// io 错误文本中的注册表关码名提取（`TransportError::Closed` 的 to_io 文案
/// "relay closed: NAME(0x…)"）；非 close 终结 → None。
fn close_name_from_io(e: &std::io::Error) -> Option<String> {
    // 先落绑再剥离前缀：strip_prefix 的 &str 借自临时 String（E0716 编译器指路）
    let text = e.to_string();
    let rest = text.strip_prefix("relay closed: ")?;
    Some(rest.split('(').next()?.to_string())
}

/// D-26 上报 id 空间修正件：忽略 trait 入参 sid（票据 sid=relay 独立 id 空间），
/// 恒以 REST 会话 id 走 C-A 端点（POST /api/v1/sessions/{id}/relay-usage 只认 REST id，
/// 真链实证：票 sid→404 SESSION_NOT_FOUND）。仅包 ReportClient 改 sid 源，wire 形状零变。
struct FixedSessionReporter {
    inner: ReportClient,
    rest_session: String,
}

impl UsageReporter for FixedSessionReporter {
    fn report(
        &self,
        _session_id: &str,
        reporter: &str,
        bytes: u64,
    ) -> Result<ReportAck, ReportError> {
        // 委托 inner 的 UsageReporter 实现而非直调 post_relay_usage：C-B 的同步→async
        // 桥（block_in_place + Handle::block_on）单源复用，不在本件复制桥面
        self.inner.report(&self.rest_session, reporter, bytes)
    }
}

/// C-B/C-D 装配点：--report-url+--token 成对在场 → host 腿上报钩子（ReportClient）。
/// guest 腿不调用本函数（一律 None——T4 装配台账：guest 侧装配=本单元范围外）。
fn build_reporter(args: &Args) -> Option<Arc<dyn UsageReporter>> {
    match (&args.report_url, &args.token) {
        // 单边在场已在 main 拦为用法错；此处 match 只剩「成对在场 / 双缺」两态
        (Some(url), Some(token)) => {
            let client = ReportClient::new(url.clone(), token.clone());
            match &args.rest_session {
                // D-26：REST 会话 id 在场 → 上报钉 C-A id 空间（缺省维持票 sid 现状）
                Some(rest) => Some(Arc::new(FixedSessionReporter {
                    inner: client,
                    rest_session: rest.clone(),
                })),
                None => Some(Arc::new(client)),
            }
        }
        _ => None,
    }
}

fn pattern_byte(i: u64) -> u8 {
    (i % 251) as u8
}

// ---------- 主流程 ----------

#[tokio::main]
async fn main() -> ExitCode {
    let args = Args::parse();
    // C-D「--report-url+--token 在场时」= 成对语义；单边在场属用法错（fail fast）
    if args.report_url.is_some() != args.token.is_some() {
        usage_error("--report-url and --token must be given together");
    }
    let res = run(&args).await;
    if let Some(line) = &res.err_line {
        eprintln!("{line}");
    }
    emit_json(&res.outcome, &args.session);
    ExitCode::from(res.code as u8)
}

/// host 腿体：write_all N 字节（复用 RelayConn 写路径——Noise 分段/信用闸门全在框架内，
/// 零自拼帧）→ 等 guest 收齐凭证（1B ack，verify-before-close——conn.rs close 超车指令）→
/// graceful close 1000（poll_shutdown；--report-url 在场时此点触发 C-A 上报）。
async fn host_leg(h: &mut RelayConn, total: u64) -> std::io::Result<()> {
    let mut sent = 0u64;
    while sent < total {
        let n = CHUNK.min((total - sent) as usize) as u64;
        let chunk: Vec<u8> = (sent..sent + n).map(pattern_byte).collect();
        h.write_all(&chunk).await?;
        sent += n;
    }
    // poll_flush 受理即返回（异步投递语义）——送达确认由 ack 等待承担，flush 仅形式收口
    h.flush().await?;
    let mut ack = [0u8; 1];
    h.read_exact(&mut ack).await?;
    if ack[0] != ACK_BYTE {
        return Err(std::io::Error::other("host: bad ack byte from guest"));
    }
    h.shutdown().await
}

/// guest 腿体：恰读 N 字节并逐字节校验（成功判据=字节恰等）→ 回 1B ack → **反应式**收尾。
/// 收尾次序裁定：ack 后立即 shutdown 会复刻 conn.rs 的 close 超车（writer biased select
/// 先吃 Ctrl::Close，在途 ack 块被丢弃——首跑实证：host 侧只见 PEER_GONE 无 ack），
/// 故 guest 等 host 侧收尾（读侧 EOF/关码=ack 已离站的对偶凭证），再 best-effort 走同一
/// poll_shutdown 路径（guest 腿 None 上报面，收尾语义不受对端先退影响）。
async fn guest_leg(g: &mut RelayConn, total: u64, got: &AtomicU64) -> std::io::Result<()> {
    let mut chunk = vec![0u8; CHUNK];
    let mut recvd = 0u64;
    while recvd < total {
        let want = CHUNK.min((total - recvd) as usize);
        let n = g.read(&mut chunk[..want]).await?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                format!("guest: EOF at {recvd}/{total}"),
            ));
        }
        for (k, b) in chunk[..n].iter().enumerate() {
            if *b != pattern_byte(recvd + k as u64) {
                return Err(std::io::Error::other(format!(
                    "guest: pattern mismatch @ {}",
                    recvd + k as u64
                )));
            }
        }
        recvd += n as u64;
        // 实收计数随时外放（失败路径 JSON bytes=部分实收——信息面诚实口径）
        got.store(recvd, Ordering::Relaxed);
    }
    g.write_all(&[ACK_BYTE]).await?;
    // 反应式等待：Ok(0)=EOF、Err(关码)=良性拆除（4002 PEER_GONE 形态）均属正常终结
    let mut sink = [0u8; 64];
    let _ = g.read(&mut sink).await;
    g.shutdown().await
}

/// 会话主体：host-first attach → N 字节小流（ack 凭证）→ 双腿 graceful close。
async fn run(args: &Args) -> RunResult {
    let mut outcome = Outcome {
        host_attach: false,
        guest_attach: false,
        bytes: 0,
        // 未发生 close 交换的哨兵（注册表无成功语义码，禁造——口径见模块头）
        close_code: "NONE".to_string(),
    };
    let mut err_line: Option<String> = None;
    let mut code = 1;

    // C-B：host 腿装配上报钩子；guest 腿恒 None（本单元范围外——T9 消费）
    let mut host_params = Params::default();
    host_params.usage_reporter = build_reporter(args);
    let guest_params = Params::default();
    let opts = |ticket: String| ConnectOpts {
        url: args.url.clone(),
        ticket,
        hint_mbps: None,
        resolve: None,
    };

    // host-first attach（Review Focus 2）：host 腿 future 先起跑、guest 腿后起跑；
    // 配对时序（WAIT_PEER/RELAYED）由服务端窗口承载，双腿都在 RELAYED 前等待
    // （conformance 同注），故发起次序即契约次序。
    let host_task = tokio::spawn(connect_with_params(
        opts(args.host_ticket.clone()),
        host_params,
    ));
    let guest_task = tokio::spawn(connect_with_params(
        opts(args.guest_ticket.clone()),
        guest_params,
    ));

    let join_err = |stage: &str, e: tokio::task::JoinError| {
        TransportError::Io(std::io::Error::other(format!("{stage} task: {e}")))
    };
    let host_res = host_task
        .await
        .unwrap_or_else(|e| Err(join_err("host", e)));
    if host_res.is_err() {
        // host-first 失败即止损：无 host 腿的 guest attach 无配对语义
        guest_task.abort();
    }
    let guest_res = guest_task
        .await
        .unwrap_or_else(|e| Err(join_err("guest", e)));

    let (mut host_conn, mut guest_conn) = (None, None);
    match host_res {
        Ok(conn) => {
            outcome.host_attach = true;
            host_conn = Some(conn);
        }
        Err(e) => {
            // 测试②判据：stderr 行必须携带 --url（attach 失败域=拨号/升级/握手统一收口）
            err_line =
                Some(format!("relaypair: host leg attach failed for {}: {e}", args.url));
        }
    }
    match guest_res {
        Ok(conn) => {
            outcome.guest_attach = true;
            guest_conn = Some(conn);
        }
        Err(e) => {
            let line = format!("relaypair: guest leg attach failed for {}: {e}", args.url);
            match &mut err_line {
                Some(prev) => prev.push_str(&format!("; {line}")),
                None => err_line = Some(line),
            }
        }
    }

    // N 字节小流：双腿体并发跑（guest 读驱动信用/管道排泄；ack 完成 verify-before-close）
    let mut close_observed: Option<String> = None;
    if let (Some(h), Some(g)) = (host_conn.as_mut(), guest_conn.as_mut()) {
        let got = AtomicU64::new(0);
        let body = async {
            tokio::join!(host_leg(h, args.bytes), guest_leg(g, args.bytes, &got))
        };
        match tokio::time::timeout(TRANSFER_BUDGET, body).await {
            Err(_) => {
                err_line = Some(format!(
                    "relaypair: transfer budget exceeded ({}s) for {}",
                    TRANSFER_BUDGET.as_secs(),
                    args.url
                ));
            }
            Ok((hr, gr)) => {
                // 双方错误都归集（单侧失败也须可见）；读侧观测过中继协议关 →
                // io 文案带注册表名（to_io "relay closed: NAME(0x…)"），直取自真错误面
                for (leg, r) in [("host", hr), ("guest", gr)] {
                    if let Err(e) = r {
                        if close_observed.is_none() {
                            close_observed = close_name_from_io(&e);
                        }
                        let line =
                            format!("relaypair: {leg} leg failed for {}: {e}", args.url);
                        match &mut err_line {
                            Some(prev) => prev.push_str(&format!("; {line}")),
                            None => err_line = Some(line),
                        }
                    }
                }
            }
        }
        outcome.bytes = got.load(Ordering::Relaxed);
    }

    // 终态归集：成功判据 = 双腿 attach 均 true + 字节恰等 + 无错误行
    if outcome.host_attach && outcome.guest_attach && err_line.is_none() {
        code = 0;
        // 双腿 graceful close（poll_shutdown → close 1000 交换）完成 → 记 1000
        outcome.close_code = "1000".to_string();
    } else if let Some(name) = close_observed {
        outcome.close_code = name;
    }

    RunResult { code, outcome, err_line }
}
