//! conformance example（U-M2-02 T7；T8 ECS 全链自环验收消费）。
//!
//! CLI（plan 逐字）：`--url <wss> --host-ticket-env <ENV名> --guest-ticket-env <ENV名> --mib <n> --json`
//! 票经环境变量传入不入 argv（R1-RA24）。流程：attach×2（同进程双端，host=Noise initiator
//! ——EG-4 由 ticket role claim 推导）→ E2E 握手 → 双向 n MiB 模式校验（发送块 64KiB 定长、
//! 尾块不足原样发——客户端消息 ≥16B 恒成立，G5 客户端侧）→ close（干净 1000）。
//! 输出单行紧凑 JSON（stdout）；退出码 0=全 PASS（skipped 视为通过），1=有 FAIL。
//!
//! 首秒爬坡断言项（口径=每腿接收 0–1s 数据字节 ≤1_600_000，t=0=RELAYED 时刻的客户端
//! 观测锚≈connect 返回）：仅当 --mib ≥8 非空洞（EG-3）——小于 8MiB 时总量首秒内跑完，
//! 任何上界恒真，该项输出 "skipped"。

use std::pin::Pin;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use aerofold_transport::{ConnectOpts, Transport, TransportConn, TransportError};
use aerofold_transport_relay::RelayTransport;

/// 契约面保持逐字（不加 Unpin 超特质）；使用侧统一 Pin<Box<dyn TransportConn>>——
/// Pin<Box<T>> 恒 Unpin 且 tokio 对其有 AsyncRead/AsyncWrite 实现，ext 方法直接可用。
type Conn = Pin<Box<dyn TransportConn>>;

/// 发送块 64KiB 定长（plan 逐字）；Noise 分段（≤65519）在 writer 任务内，对接面无感
const CHUNK: usize = 64 * 1024;
/// 每腿接收 0–1s 数据字节上界（§3.6：初始水位 750,000 + 首秒注入 812,500 ≈ 1.56MB）
const FIRST_SECOND_BOUND: u64 = 1_600_000;
/// 单向模式的整体看门狗（8MiB @ ~1.5MB/s ≈ 6s，含握手与爬坡余量取 300s）
const PATTERN_BUDGET: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Item {
    Pass,
    Fail,
    Skipped,
}

impl Item {
    fn as_str(self) -> &'static str {
        match self {
            Item::Pass => "PASS",
            Item::Fail => "FAIL",
            Item::Skipped => "skipped",
        }
    }
    fn ok(self) -> bool {
        !matches!(self, Item::Fail)
    }
}

struct Args {
    url: String,
    host_env: String,
    guest_env: String,
    mib: u64,
    json: bool,
}

fn usage() -> String {
    "--url <wss> --host-ticket-env <ENV名> --guest-ticket-env <ENV名> --mib <n> [--json]".into()
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let mut args = Args {
        url: String::new(),
        host_env: String::new(),
        guest_env: String::new(),
        mib: 0,
        json: false,
    };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => args.json = true,
            "--url" => args.url = it.next().ok_or("--url 缺值")?,
            "--host-ticket-env" => args.host_env = it.next().ok_or("--host-ticket-env 缺值")?,
            "--guest-ticket-env" => args.guest_env = it.next().ok_or("--guest-ticket-env 缺值")?,
            "--mib" => {
                args.mib = it
                    .next()
                    .ok_or("--mib 缺值")?
                    .parse()
                    .map_err(|_| "--mib 需正整数")?;
            }
            other => return Err(format!("未知参数 {other}；用法: {}", usage())),
        }
    }
    if args.url.is_empty() || args.host_env.is_empty() || args.guest_env.is_empty() || args.mib == 0
    {
        return Err(format!("缺必填项；用法: {}", usage()));
    }
    Ok(args)
}

fn json_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn pattern_byte(i: u64) -> u8 {
    (i % 251) as u8
}

/// 单向模式：tx 发 mib MiB（64KiB 定长块 + 尾块原样），rx 读齐并逐字节验证。
/// Ok = rx 侧 0–1s 接收数据字节（t0 取 rx 读循环起点 ≈ RELAYED + 握手毫秒——litmus#1
/// 客户端观测锚；窗口推导：整形首秒总量 1,562,500 + 千字节级边界效应 < 界值）。
/// 失败以 Err 上浮（FAIL 项照常出 JSON，不以 panic 吞输出）。
async fn run_pattern(tx: &mut Conn, rx: &mut Conn, mib: u64) -> Result<u64, String> {
    let total = mib * 1024 * 1024;
    let send = async {
        let mut sent = 0u64;
        while sent < total {
            // 发送块 64KiB 定长；尾块不足原样发（不补齐）
            let len = CHUNK.min((total - sent) as usize);
            let chunk: Vec<u8> = (0..len).map(|k| pattern_byte(sent + k as u64)).collect();
            tokio::time::timeout(PATTERN_BUDGET, tx.write_all(&chunk))
                .await
                .map_err(|_| "pattern write budget exceeded".to_string())?
                .map_err(|e| format!("pattern write: {e}"))?;
            sent += len as u64;
        }
        Ok::<(), String>(())
    };
    let recv = async {
        let t0 = Instant::now();
        let mut first_sec = 0u64;
        let mut got = 0u64;
        let mut buf = vec![0u8; CHUNK];
        while got < total {
            let n = tokio::time::timeout(PATTERN_BUDGET, rx.read(&mut buf))
                .await
                .map_err(|_| "pattern read budget exceeded".to_string())?
                .map_err(|e| format!("pattern read: {e}"))?;
            if n == 0 {
                return Err(format!("对端在对齐前关闭（读到 {got}/{total}）"));
            }
            for (k, b) in buf[..n].iter().enumerate() {
                if *b != pattern_byte(got + k as u64) {
                    return Err(format!("模式失配 @ {}", got + k as u64));
                }
            }
            got += n as u64;
            if t0.elapsed() <= Duration::from_secs(1) {
                first_sec = got;
            }
        }
        Ok(first_sec)
    };
    let (s, r) = tokio::join!(send, recv);
    s?;
    r
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let (host_ticket, guest_ticket) = match (
        std::env::var(&args.host_env),
        std::env::var(&args.guest_env),
    ) {
        (Ok(h), Ok(g)) => (h, g),
        (r1, r2) => {
            eprintln!(
                "票据环境变量读取失败: {}={:?} {}={:?}",
                args.host_env,
                r1.is_ok(),
                args.guest_env,
                r2.is_ok()
            );
            return ExitCode::from(2);
        }
    };

    let mk_opts = |ticket: String| ConnectOpts {
        url: args.url.clone(),
        ticket,
        hint_mbps: None,
        resolve: None,
    };

    // attach×2（同进程双端）：host=initiator / guest=responder 由 ticket role 推导（EG-4）。
    // 双腿都在 RELAYED 前等待，连接次序不敏感。
    let (host_res, guest_res) = tokio::join!(
        RelayTransport.connect(mk_opts(host_ticket)),
        RelayTransport.connect(mk_opts(guest_ticket)),
    );

    let (mut host, mut guest, upgrade, e2e, err_msg) = match (host_res, guest_res) {
        (Ok(h), Ok(g)) => (
            Some(Box::into_pin(h)),
            Some(Box::into_pin(g)),
            Item::Pass,
            Item::Pass,
            String::new(),
        ),
        (Err(e), _) | (_, Err(e)) => {
            // 阶段归因：Upgrade 变体=升级失败；其余变体发生在升级之后
            let (u, h) = match e {
                TransportError::Upgrade(_) => (Item::Fail, Item::Fail),
                _ => (Item::Pass, Item::Fail),
            };
            (None, None, u, h, e.to_string())
        }
    };

    let mut pat_h2g = Item::Fail;
    let mut pat_g2h = Item::Fail;
    let mut clean_close = Item::Fail;
    let mut ramp = if args.mib >= 8 {
        Item::Pass
    } else {
        Item::Skipped
    };
    let mut ramp_h2g: u64 = 0;
    let mut ramp_g2h: u64 = 0;
    let mut stats = None;

    if let (Some(h), Some(g)) = (&mut host, &mut guest) {
        // 双向模式校验（顺序执行：Box<dyn TransportConn> 非 Send 且不可 split，
        // 两方向各自独立计量接收爬坡，时序语义不受影响）
        let r_h2g = run_pattern(h, g, args.mib).await;
        ramp_h2g = r_h2g.as_ref().copied().unwrap_or(0);
        pat_h2g = if r_h2g.is_ok() {
            Item::Pass
        } else {
            Item::Fail
        };
        let r_g2h = run_pattern(g, h, args.mib).await;
        ramp_g2h = r_g2h.as_ref().copied().unwrap_or(0);
        pat_g2h = if r_g2h.is_ok() {
            Item::Pass
        } else {
            Item::Fail
        };

        if args.mib >= 8 {
            ramp = match (&r_h2g, &r_g2h) {
                (Ok(a), Ok(b)) if *a <= FIRST_SECOND_BOUND && *b <= FIRST_SECOND_BOUND => {
                    Item::Pass
                }
                _ => Item::Fail,
            };
        }

        // stats 在模式校验后采样（全量数据字节口径；关闭前取活跃值）
        let hs = h.stats();
        let gs = g.stats();
        stats = Some((hs.bytes_in, hs.bytes_out, gs.bytes_in, gs.bytes_out));

        // 干净关：双端 shutdown（close 1000）+ 有界 EOF 确认（对端 close 回执 → 读侧终结）
        let close = async {
            let (a, b) = tokio::join!(h.shutdown(), g.shutdown());
            a?;
            b?;
            let mut sink_a = [0u8; 64];
            let mut sink_b = [0u8; 64];
            let (ra, rb) = tokio::join!(
                tokio::time::timeout(Duration::from_secs(10), h.read(&mut sink_a)),
                tokio::time::timeout(Duration::from_secs(10), g.read(&mut sink_b)),
            );
            // 恰 Ok(0)=EOF 才算干净终结（io 错/超时都视为不干净）
            if matches!(ra, Ok(Ok(0))) && matches!(rb, Ok(Ok(0))) {
                Ok(())
            } else {
                Err(std::io::Error::other("close 后未观测到干净 EOF"))
            }
        };
        clean_close = if close.await.is_ok() {
            Item::Pass
        } else {
            Item::Fail
        };
    }

    let all_ok =
        upgrade.ok() && e2e.ok() && pat_h2g.ok() && pat_g2h.ok() && clean_close.ok() && ramp.ok();
    let all_ok = all_ok && stats.is_some();

    if args.json {
        // JSON 手工拼装（format! 的 JSON 花括号转义易错，push_str 面零转义）
        let (hi, ho, gi, go_) = stats.unwrap_or((0, 0, 0, 0));
        let mut line = String::new();
        line.push_str("{\"upgrade\":\"");
        line.push_str(upgrade.as_str());
        line.push_str("\",\"e2e\":\"");
        line.push_str(e2e.as_str());
        line.push_str("\",\"pattern_host_to_guest\":\"");
        line.push_str(pat_h2g.as_str());
        line.push_str("\",\"pattern_guest_to_host\":\"");
        line.push_str(pat_g2h.as_str());
        line.push_str("\",\"clean_close\":\"");
        line.push_str(clean_close.as_str());
        line.push_str("\",\"first_second_ramp\":\"");
        line.push_str(ramp.as_str());
        line.push_str("\",\"stats\":{\"host\":{\"bytes_in\":");
        line.push_str(&hi.to_string());
        line.push_str(",\"bytes_out\":");
        line.push_str(&ho.to_string());
        line.push_str("},\"guest\":{\"bytes_in\":");
        line.push_str(&gi.to_string());
        line.push_str(",\"bytes_out\":");
        line.push_str(&go_.to_string());
        line.push_str("}}");
        if args.mib >= 8 {
            line.push_str(",\"first_second_ramp_detail\":{\"host_to_guest\":");
            line.push_str(&ramp_h2g.to_string());
            line.push_str(",\"guest_to_host\":");
            line.push_str(&ramp_g2h.to_string());
            line.push('}');
        }
        if !err_msg.is_empty() {
            line.push_str(",\"error\":\"");
            line.push_str(&json_escape(&err_msg));
            line.push('"');
        }
        line.push('}');
        println!("{line}");
    } else {
        println!("upgrade={}", upgrade.as_str());
        println!("e2e={}", e2e.as_str());
        println!("pattern_host_to_guest={}", pat_h2g.as_str());
        println!("pattern_guest_to_host={}", pat_g2h.as_str());
        println!("clean_close={}", clean_close.as_str());
        println!("first_second_ramp={}", ramp.as_str());
        if let Some((hi, ho, gi, go_)) = stats {
            println!("stats.host.bytes_in={hi}");
            println!("stats.host.bytes_out={ho}");
            println!("stats.guest.bytes_in={gi}");
            println!("stats.guest.bytes_out={go_}");
        }
        if args.mib >= 8 {
            println!("ramp.host_to_guest.first_second={ramp_h2g}");
            println!("ramp.guest_to_host.first_second={ramp_g2h}");
        }
        if !err_msg.is_empty() {
            println!("error={err_msg}");
        }
    }

    if all_ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
