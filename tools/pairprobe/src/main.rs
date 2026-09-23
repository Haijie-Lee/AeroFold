//! pairprobe — 双端 iroh 建连 + 路径归因（direct/relay/mixed/none）+ 吞吐窗口测量。
//!
//! 契约源：docs/plans/2026-09-23-u-m1-07-probe-calibration-plan.md §契约矩阵（逐字实现）。
//! 输出 JSONL：收端首行裸 node_id，每连接关闭一行 JSON，末行 summary；
//! 发端每窗一行 + 末行 summary。退出码：成功 0 / 连接失败 1 / 用法错 2。

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs},
    process,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{bail, Context, Result};
use clap::{CommandFactory, Parser};
use iroh::{
    dns::{DnsResolver, NameserverConfig},
    endpoint::{presets, Connection, PathList},
    Endpoint, EndpointAddr, EndpointId, RelayMap, RelayMode, RelayUrl, TransportAddr,
};
use serde_json::{json, Value};

/// 契约：双端常量 ALPN
const ALPN: &[u8] = b"aerofold-pairprobe/0";
/// relay 建连（bind+online）预算：relayprobe 默认 20s 同量级，跨境 DNS+TLS 放宽到 30s
const RELAY_ONLINE_TIMEOUT: Duration = Duration::from_secs(30);
/// 对端连接预算；建连段不计入窗口名义时长
const PEER_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// DNS 兜底查询的备用 nameserver（阿里公共 DNS）
const DNS_FALLBACK_SERVER: IpAddr = IpAddr::V4(Ipv4Addr::new(223, 5, 5, 5));
/// 系统解析预检与 223.5.5.5 探针的超时
const DNS_PROBE_TIMEOUT: Duration = Duration::from_secs(5);
/// 路径观测轮询间隔：PathList 是快照面（connection.rs:1154），无推送 watcher 可用
const PUNCH_POLL: Duration = Duration::from_millis(250);
/// 窗末优雅关闭的 drain 等待上限（conn.close 后等对端 ack，防 drop 丢尾包）
const DRAIN_WAIT: Duration = Duration::from_secs(2);
/// 发送块大小：write_all 每次调用受 QUIC 流控背压，块大小只影响 syscall 粒度
const CHUNK: usize = 64 * 1024;

#[derive(Debug, Parser)]
#[command(
    name = "pairprobe",
    about = "iroh pair connect + path attribution + throughput window probe"
)]
struct Args {
    /// (receiver) listen for N seconds
    #[arg(long)]
    listen: Option<u64>,

    /// (sender) peer node id (EndpointId) to connect to
    #[arg(long)]
    connect: Option<String>,

    /// Relay URL, e.g. https://203-0-113-10.sslip.io
    #[arg(long)]
    relay: RelayUrl,

    /// (sender) total send budget in MiB (2^20) across all windows
    #[arg(long)]
    send_mb: Option<u64>,

    /// (sender) comma separated window seconds, e.g. 5,15,30,60
    #[arg(long, value_delimiter = ',')]
    windows: Vec<u64>,

    /// (sender) suppress holepunching: drop IP transports so paths stay on relay
    #[arg(long)]
    relay_only: bool,
}

#[tokio::main]
async fn main() {
    let args = Args::parse();
    let code = run(args).await;
    // 硬退出：跳过 Endpoint 析构与后台任务回收，保证契约 exit code 且进程不悬挂（relayprobe 同款）
    process::exit(code);
}

fn usage_exit() -> ! {
    usage_error("exactly one of --listen or --connect must be given")
}

/// 用法错误：exit 2 + 具体原因 + 用法行（契约：用法错 2）
fn usage_error(msg: &str) -> ! {
    eprintln!("error: {msg}");
    eprintln!("{}", Args::command().render_usage());
    process::exit(2);
}

async fn run(args: Args) -> i32 {
    match (args.listen, args.connect.as_deref()) {
        (Some(_), None) => run_listen(&args).await,
        (None, Some(_)) => run_connect(&args).await,
        // 契约：--listen 与 --connect 恰好给一个，否则 exit 2 + 用法行
        _ => usage_exit(),
    }
}

// ---------- 共用段 ----------

/// 路径观测快照的滚动状态：last 只记非空快照（连接关闭后 paths() 归空，须保终态）
#[derive(Default)]
struct PathProbe {
    last: Option<&'static str>,
    ever_ip: bool,
}

impl PathProbe {
    fn poll(&mut self, conn: &Connection) {
        let paths = conn.paths();
        if paths.iter().any(|p| p.is_ip()) {
            self.ever_ip = true;
        }
        if !paths.is_empty() {
            self.last = Some(classify(&paths));
        }
    }
}

/// 契约 path 枚举映射（Ruling）：以 selected 路径优先——selected=ip → direct；
/// selected=relay 且另有 ip 路径已开（打洞已成、迁移未定）→ mixed；无 selected 按开集：
/// 双开 mixed / 仅 ip direct / 仅 relay relay / 全无 none。
fn classify(paths: &PathList) -> &'static str {
    let (mut sel_ip, mut sel_relay, mut any_ip, mut any_relay) = (false, false, false, false);
    for p in paths.iter() {
        let sel = p.is_selected();
        if p.is_ip() {
            any_ip = true;
            sel_ip |= sel;
        }
        if p.is_relay() {
            any_relay = true;
            sel_relay |= sel;
        }
    }
    if sel_ip {
        return "direct";
    }
    if sel_relay {
        return if any_ip { "mixed" } else { "relay" };
    }
    match (any_ip, any_relay) {
        (true, true) => "mixed",
        (true, false) => "direct",
        (false, true) => "relay",
        (false, false) => "none",
    }
}

/// 单侧 relay 连接 DNS 兜底：系统解析预检 → 失败则 223.5.5.5 手写 UDP A 查询探针 →
/// 可解析 = 注入仅含 223.5.5.5 上游的 DnsResolver（域名保留做 SNI，地址层换源）；不可解析 = 报错退出。
/// 返回 (注入的 resolver, dns_fallback)。
async fn resolve_relay_dns(relay: &RelayUrl) -> Result<(Option<DnsResolver>, bool)> {
    let host = relay.host_str().unwrap_or_default().to_string();
    // IP 直书或无 host：无解析环节，不触发兜底
    if host.is_empty() || host.parse::<IpAddr>().is_ok() {
        return Ok((None, false));
    }
    let probe = format!("{host}:443");
    let sys_ok = tokio::time::timeout(DNS_PROBE_TIMEOUT, tokio::task::spawn_blocking(move || {
        probe.to_socket_addrs().map(|_| ())
    }))
    .await
    .ok()
    .and_then(|joined| joined.ok())
    .map(|r| r.is_ok())
    .unwrap_or(false);
    if sys_ok {
        return Ok((None, false));
    }
    // 手写 std UDP A 查询（契约钉死的 223.5.5.5 路径；探针成功才注入，否则按契约单行 error + exit 1）
    match dns_query_a(&host, DNS_FALLBACK_SERVER, DNS_PROBE_TIMEOUT) {
        Ok(ips) if !ips.is_empty() => {
            eprintln!(
                "pairprobe: system DNS failed for {host}; falling back to {DNS_FALLBACK_SERVER} (A: {ips:?})"
            );
            // disable_fallback：兜底解析必须严格只走 223.5.5.5，不得静默扩散到公共解析器
            let resolver = DnsResolver::builder()
                .add_nameserver_config(
                    NameserverConfig::udp(DNS_FALLBACK_SERVER).with_port(53),
                )
                .disable_fallback()
                .build();
            Ok((Some(resolver), true))
        }
        _ => {
            let line = json!({"role": "error", "dns_fallback": true, "error": "relay_dns_failed"});
            emit(&line);
            eprintln!("pairprobe: cannot resolve relay host {host} (system DNS and {DNS_FALLBACK_SERVER} both failed)");
            eprintln!("pairprobe: fix by pinning the host in the hosts file, e.g. add '203.0.113.10 {host}'");
            bail!("relay dns failed");
        }
    }
}

/// C22：presets::Minimal + RelayMode::Custom 只含自建中继；--relay-only 时移除全部 IP transport
/// （endpoint.rs:510，relay actor 独立拨号面不受影响 → 打洞被抑制、路径稳定 relay）
async fn build_endpoint(
    relay: &RelayUrl,
    relay_only: bool,
    dns: Option<DnsResolver>,
) -> Result<Endpoint> {
    let mut builder = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Custom(RelayMap::from_iter([relay.clone()])))
        // ALPN 契约常量；connect 侧显式指定同值，accept 侧必须经 builder 声明才收得到
        .alpns(vec![ALPN.to_vec()]);
    if relay_only {
        builder = builder.clear_ip_transports();
    }
    if let Some(resolver) = dns {
        builder = builder.dns_resolver(resolver);
    }
    let endpoint = tokio::time::timeout(RELAY_ONLINE_TIMEOUT, builder.bind())
        .await
        .map_err(|_| anyhow::anyhow!("timeout after {}s: endpoint bind", RELAY_ONLINE_TIMEOUT.as_secs()))?
        .context("endpoint bind")?;
    // online() 等 home relay 连接就绪（endpoint.rs:1366），无外网时永不返回 → 外层 timeout 必要
    tokio::time::timeout(RELAY_ONLINE_TIMEOUT, endpoint.online())
        .await
        .map_err(|_| anyhow::anyhow!("timeout after {}s: relay not connected", RELAY_ONLINE_TIMEOUT.as_secs()))?;
    Ok(endpoint)
}

fn emit(value: &Value) {
    // process::exit 不走析构，须先显式 flush（relayprobe 同款）
    use std::io::Write as _;
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{value}");
    let _ = out.flush();
}

fn fatal_error(dns_fallback: bool, error: &str) -> i32 {
    emit(&json!({"role": "error", "dns_fallback": dns_fallback, "error": error}));
    1
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// 手写 RFC3339（UTC，毫秒）：依赖清单锁死无 chrono/time，SystemTime 裸转
fn rfc3339(t: SystemTime) -> String {
    let dur = t.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = dur.as_secs() as i64;
    let millis = dur.subsec_millis();
    let days = secs.div_euclid(86400);
    let sod = secs.rem_euclid(86400);
    let (h, m, s) = ((sod / 3600) as u32, ((sod % 3600) / 60) as u32, (sod % 60) as u32);
    let (y, mo, d) = civil_from_days(days);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}.{millis:03}Z")
}

/// Howard Hinnant civil_from_days：epoch 天数 → (y, m, d)
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

// ---------- 收端 ----------

async fn run_listen(args: &Args) -> i32 {
    let dns_fallback;
    let endpoint = match resolve_relay_dns(&args.relay).await {
        Ok((resolver, used)) => {
            dns_fallback = used;
            match build_endpoint(&args.relay, false, resolver).await {
                Ok(ep) => ep,
                Err(err) => {
                    eprintln!("pairprobe: {err:#}");
                    return fatal_error(used, "relay_connect_timeout");
                }
            }
        }
        Err(_) => return 1, // error 行已在 resolve_relay_dns 内输出
    };
    let my_id = endpoint.id().to_string();

    // 契约：bind 成功后 stdout 首行裸 node_id（非 JSON）；在 online() 后输出以保证可路由
    {
        use std::io::Write as _;
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{my_id}");
        let _ = out.flush();
    }

    let stats = ListenStats::default();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(args.listen.unwrap_or(0));
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => break,
            incoming = endpoint.accept() => {
                match incoming {
                    Some(inc) => {
                        let stats = stats.clone();
                        let my_id = my_id.clone();
                        let dns_fallback = dns_fallback;
                        tokio::spawn(async move {
                            handle_incoming(inc, my_id, dns_fallback, stats).await;
                        });
                    }
                    // endpoint 已关闭（本工具不会主动 close，防御性退出）
                    None => break,
                }
            }
        }
    }
    // 给在途连接的收尾行 1s 冲刷窗口，避免 exit 抢在行输出前
    tokio::time::sleep(Duration::from_secs(1)).await;
    let s = stats.snapshot();
    emit(&json!({"role": "summary", "connections": s.0, "ok": s.1, "err": s.2}));
    0
}

#[derive(Clone, Default)]
struct ListenStats(Arc<Mutex<(u64, u64, u64)>>);

impl ListenStats {
    fn snapshot(&self) -> (u64, u64, u64) {
        *self.0.lock().unwrap()
    }
}

/// 未建连行（connected_at:null）+ 计 err 的共用收尾；error 值对齐契约枚举（peer_connect_timeout）
fn record_incoming_failed(my_id: String, dns_fallback: bool, stats: ListenStats, error: &str) {
    emit(&json!({
        "role": "listen", "node_id": my_id, "peer": Value::Null, "path": "none",
        "connected_at": Value::Null, "elapsed_ms": 0, "recv_mib": 0,
        "error": error, "dns_fallback": dns_fallback,
    }));
    let mut s = stats.0.lock().unwrap();
    s.0 += 1;
    s.2 += 1;
}

async fn handle_incoming(
    incoming: iroh::endpoint::Incoming,
    my_id: String,
    dns_fallback: bool,
    stats: ListenStats,
) {
    // Incoming::accept 是同步签名（connection.rs:147，返回 Accepting），建连完成在 Accepting: Future 上 await
    let accepting = match incoming.accept() {
        Ok(accepting) => accepting,
        // 对端从未连上 → 契约枚举 peer_connect_timeout（KI-018 口径），细节留 stderr
        Err(err) => {
            eprintln!("pairprobe: incoming accept failed: {err}");
            record_incoming_failed(my_id, dns_fallback, stats, "peer_connect_timeout");
            return;
        }
    };
    let conn = match accepting.await {
        Ok(conn) => conn,
        Err(err) => {
            eprintln!("pairprobe: incoming handshake failed: {err}");
            record_incoming_failed(my_id, dns_fallback, stats, "peer_connect_timeout");
            return;
        }
    };
    let peer = conn.remote_id().to_string();
    let connected_at = SystemTime::now();
    let started = Instant::now();
    let probe = Arc::new(Mutex::new(PathProbe::default()));

    // 路径观测任务：读流阻塞期间靠独立任务轮询快照，保住 last 终态与 ever_ip
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
    {
        let probe = probe.clone();
        let conn = conn.clone();
        tokio::spawn(async move {
            // done_rx 以 &mut 复用（ Receiver Unpin ），避免 loop 内 move；重绑 mut 才能取 &mut
            let mut done_rx = done_rx;
            let mut done = false;
            while !done {
                tokio::select! {
                    _ = tokio::time::sleep(PUNCH_POLL) => {
                        probe.lock().unwrap().poll(&conn);
                    }
                    _ = &mut done_rx => { done = true; }
                }
            }
        });
    }

    let (recv_bytes, error) = read_all_uni(&conn).await;
    probe.lock().unwrap().poll(&conn);
    let path = probe.lock().unwrap().last.unwrap_or("none");
    let _ = done_tx.send(());
    // 连接已关闭（对端 window 末 close）；行于关闭时输出
    let _ = conn.closed().await;

    let ok = error.is_none();
    emit(&json!({
        "role": "listen", "node_id": my_id, "peer": peer, "path": path,
        "connected_at": rfc3339(connected_at),
        "elapsed_ms": started.elapsed().as_millis() as u64,
        "recv_mib": round3(recv_bytes as f64 / (1024.0 * 1024.0)),
        "error": error, "dns_fallback": dns_fallback,
    }));
    let mut s = stats.0.lock().unwrap();
    s.0 += 1;
    if ok {
        s.1 += 1;
    } else {
        s.2 += 1;
    }
}

/// 逐 uni 流读到 fin 累计字节；accept_uni 返回 Err = 连接关闭（正常收尾，非错误）
async fn read_all_uni(conn: &Connection) -> (u64, Option<String>) {
    let mut total = 0u64;
    loop {
        let mut stream = match conn.accept_uni().await {
            Ok(stream) => stream,
            Err(_) => return (total, None),
        };
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            match stream.read(&mut buf).await {
                Ok(Some(n)) => total += n as u64,
                Ok(None) => break, // fin
                Err(err) => {
                    // 中流死亡对齐契约枚举：mid_stream_abort:<bytes_in>，收端 bytes_in = 该连接已收字节数
                    // （KI-018 定量口径直接消费），原始错误细节留 stderr
                    eprintln!("pairprobe: recv stream failed after {total} bytes: {err}");
                    return (total, Some(format!("mid_stream_abort:{total}")));
                }
            }
        }
    }
}

// ---------- 发端 ----------

async fn run_connect(args: &Args) -> i32 {
    let send_mb = match args.send_mb {
        Some(mb) if mb > 0 => mb,
        _ => usage_error("--send-mb required and must be > 0"),
    };
    if args.windows.is_empty() || args.windows.iter().any(|&w| w == 0) {
        usage_error("--windows required and must be a comma separated list of non-zero seconds");
    }
    let peer: EndpointId = match args.connect.as_deref().unwrap_or_default().parse() {
        Ok(id) => id,
        Err(err) => {
            eprintln!("error: --connect is not a valid node id: {err}");
            eprintln!("{}", Args::command().render_usage());
            return 2;
        }
    };

    let dns_fallback;
    let endpoint = match resolve_relay_dns(&args.relay).await {
        Ok((resolver, used)) => {
            dns_fallback = used;
            match build_endpoint(&args.relay, args.relay_only, resolver).await {
                Ok(ep) => ep,
                Err(err) => {
                    eprintln!("pairprobe: {err:#}");
                    return fatal_error(used, "relay_connect_timeout");
                }
            }
        }
        Err(_) => return 1,
    };
    let my_id = endpoint.id().to_string();

    // 拨号地址只给 relay URL：NodeId+relay 即完成会合（plan Q1 原生 rendezvous，无 Discovery）
    let addr = EndpointAddr::from_parts(peer, [TransportAddr::Relay(args.relay.clone())]);

    // 全案总预算（字节，2^20 MiB 钉死）
    let mut budget: u64 = send_mb * 1024 * 1024;
    let mut summary_windows: Vec<Value> = Vec::new();
    let mut path_final = "none";

    for &sec in &args.windows {
        let conn = match tokio::time::timeout(
            PEER_CONNECT_TIMEOUT,
            endpoint.connect(addr.clone(), ALPN),
        )
        .await
        {
            Ok(Ok(conn)) => conn,
            // 连接期失败统一入 peer_connect_timeout 桶（契约 error 枚举无其他连接类形态），细节留 stderr
            Ok(Err(err)) => {
                eprintln!("pairprobe: window {sec}s connect failed: {err:#}");
                return fatal_error(dns_fallback, "peer_connect_timeout");
            }
            Err(_) => {
                eprintln!("pairprobe: window {sec}s connect timed out after {}s", PEER_CONNECT_TIMEOUT.as_secs());
                return fatal_error(dns_fallback, "peer_connect_timeout");
            }
        };
        let connected_at = SystemTime::now();
        let started = Instant::now();
        let deadline = started + Duration::from_secs(sec);
        let probe = Arc::new(Mutex::new(PathProbe::default()));

        let mut stream = match conn.open_uni().await {
            Ok(stream) => stream,
            Err(err) => {
                eprintln!("pairprobe: window {sec}s open_uni failed: {err:#}");
                return fatal_error(dns_fallback, "peer_connect_timeout");
            }
        };

        let mut sent: u64 = 0;
        let mut capped = false;
        let chunk = vec![0u8; CHUNK];
        let mut aborted: Option<String> = None;
        while Instant::now() < deadline {
            if budget == 0 {
                // 契约：触顶后停止发送但连接保持打开至窗末名义秒
                capped = true;
                probe.lock().unwrap().poll(&conn);
                let left = deadline.saturating_duration_since(Instant::now());
                tokio::time::sleep(left.min(PUNCH_POLL)).await;
                continue;
            }
            let n = chunk.len().min(budget as usize);
            match stream.write_all(&chunk[..n]).await {
                Ok(()) => {
                    sent += n as u64;
                    budget -= n as u64;
                }
                Err(err) => {
                    // KI-018 口径：连上后被中流切断 = connected_at 存在 + mid_stream_abort:<bytes_in>
                    aborted = Some(format!("mid_stream_abort:{sent}"));
                    eprintln!("pairprobe: window {sec}s write failed after {sent} bytes: {err}");
                    break;
                }
            }
            probe.lock().unwrap().poll(&conn);
        }
        probe.lock().unwrap().poll(&conn);
        // elapsed 计时点 = 窗末名义秒（不含 drain 等待，避免污染窗口时长口径）
        let elapsed_ms = started.elapsed().as_millis() as u64;
        {
            let st = probe.lock().unwrap();
            let path = st.last.unwrap_or("none");
            let punch_ok = st.ever_ip;

            if aborted.is_none() {
                // 窗末优雅收束：先给 fin 随末包出网的时间窗（紧贴 close() 会以连接关闭帧掐断 fin，
                // 收端把已收完数据的窗口误记 recv_failed，污染 ok/err 统计），再发关闭帧并限时 drain
                let _ = stream.finish();
                tokio::time::sleep(DRAIN_WAIT).await;
                conn.close(0u32.into(), b"pairprobe window done");
                let _ = tokio::time::timeout(DRAIN_WAIT, conn.closed()).await;
            }
            let error = aborted.clone();
            emit(&json!({
                "role": "connect", "node_id": my_id, "peer": peer.to_string(), "path": path,
                "connected_at": rfc3339(connected_at), "elapsed_ms": elapsed_ms,
                "recv_mib": 0, "error": error,
                "window_sec": sec,
                "sent_mib": round3(sent as f64 / (1024.0 * 1024.0)),
                // 契约：mbps = 窗内实发字节 ×8 ÷ 名义秒
                "mbps": round3(sent as f64 * 8.0 / (sec as f64 * 1_000_000.0)),
                "capped": capped, "punch_ok": punch_ok, "dns_fallback": dns_fallback,
            }));
            // 汇总口径：path_final = 末窗终态 path
            path_final = path;
            summary_windows.push(json!({"window_sec": sec, "mbps": round3(sent as f64 * 8.0 / (sec as f64 * 1_000_000.0)), "path": path}));
        }
        drop(stream);
        drop(conn);
        if aborted.is_some() {
            // 中流切断：窗行已带 connected_at/bytes，连接类失败 exit 1，不产 summary
            return 1;
        }
    }

    emit(&json!({"role": "summary", "windows": summary_windows, "path_final": path_final}));
    0
}

// ---------- 手写 std UDP DNS A 查询（契约钉死的兜底探针） ----------

fn dns_query_a(name: &str, server: IpAddr, timeout: Duration) -> Result<Vec<IpAddr>> {
    use std::net::UdpSocket;
    // 事务 ID 从时钟纳秒取材即可：单次查询无碰撞窗口
    let id = (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos() & 0xffff) as u16;
    let mut q = Vec::with_capacity(17 + name.len());
    q.extend_from_slice(&[(id >> 8) as u8, id as u8, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0]);
    for label in name.split('.') {
        if label.is_empty() {
            continue;
        }
        let bytes = label.as_bytes();
        if bytes.len() > 63 {
            bail!("dns label too long");
        }
        q.push(bytes.len() as u8);
        q.extend_from_slice(bytes);
    }
    q.extend_from_slice(&[0, 0, 0, 1, 0, 1]); // QTYPE=A, QCLASS=IN

    let local = if server.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
    let sock = UdpSocket::bind(local).context("dns probe bind")?;
    sock.set_read_timeout(Some(timeout)).context("dns read timeout")?;
    sock.set_write_timeout(Some(timeout)).context("dns write timeout")?;
    sock.send_to(&q, SocketAddr::new(server, 53)).context("dns send")?;
    let mut buf = vec![0u8; 512];
    let (n, _) = sock.recv_from(&mut buf).context("dns recv")?;
    parse_dns_a(&buf[..n], id)
}

fn parse_dns_a(msg: &[u8], want_id: u16) -> Result<Vec<IpAddr>> {
    if msg.len() < 12 {
        bail!("dns reply truncated");
    }
    let id = u16::from_be_bytes([msg[0], msg[1]]);
    if id != want_id {
        bail!("dns reply id mismatch");
    }
    let rcode = msg[3] & 0x0f;
    if rcode != 0 {
        bail!("dns rcode {rcode}");
    }
    let qd = u16::from_be_bytes([msg[4], msg[5]]) as usize;
    let an = u16::from_be_bytes([msg[6], msg[7]]) as usize;
    let mut i = 12usize;
    for _ in 0..qd {
        i = skip_dns_name(msg, i)?;
        i += 4; // QTYPE+QCLASS
    }
    let mut out = Vec::new();
    for _ in 0..an {
        i = skip_dns_name(msg, i)?;
        if i + 10 > msg.len() {
            bail!("dns rr truncated");
        }
        let typ = u16::from_be_bytes([msg[i], msg[i + 1]]);
        let rdlen = u16::from_be_bytes([msg[i + 8], msg[i + 9]]) as usize;
        let rd = i + 10;
        if typ == 1 && rdlen == 4 && rd + 4 <= msg.len() {
            out.push(IpAddr::V4(Ipv4Addr::new(msg[rd], msg[rd + 1], msg[rd + 2], msg[rd + 3])));
        }
        i = rd + rdlen;
    }
    Ok(out)
}

fn skip_dns_name(msg: &[u8], mut i: usize) -> Result<usize> {
    loop {
        if i >= msg.len() {
            bail!("dns name truncated");
        }
        let l = msg[i];
        if l == 0 {
            return Ok(i + 1);
        }
        if l & 0xc0 == 0xc0 {
            if i + 2 > msg.len() {
                bail!("dns ptr truncated");
            }
            return Ok(i + 2);
        }
        i += 1 + l as usize;
    }
}
