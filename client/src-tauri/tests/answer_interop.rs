//! U-R-02 T4 引擎层互证（plan §4 C-6 ①-④）：host↔guest **双产品引擎腿**全环——
//! 双侧都走产品代码路径（比 U-C-04 回环「测试自扮 guest」更进一步，GC-B 逐字），
//! AppHandle 豁免（U-C-04 判例——直接调引擎核，不穿命令壳）。
//!
//! 场景 ↔ C-6 映射：
//! ① host↔guest 引擎全环：双 prebound_punch_pair socket 经 C-1 ② sock_override seam
//!    注入（host=decide_connect_with_sock(Role::Host)、guest=同函数 Role::Guest——
//!    recv_answer strict 链的引擎核即此函数，T1 实际形态）；memory_relay_pair 双腿承载
//!    FPX 控制信道（各腿入各自引擎）；本端候选经 pending/通道多路表互 push（take_rx
//!    各取各腿）→ punch race 双向 → FPX 镜像 → QUIC 确立（host accept/guest connect）
//!    → 真 run_send（host，3 分片临时文件 + MirrorCache temp）↔ 真 run_recv（guest，
//!    recv_root temp）互喂；
//! ② strict=false guest relay 路径：memory_relay_pair 双腿直喂 run_send/run_recv
//!    （connect_with_params 的测试等价物——内存对即建连产物），不经 punch；
//! ③ answer_cancel 生命周期：cancel 表引擎核直调（recv_answer::test_register_session
//!    测试钩子——形态报备：doc(hidden) pub，answer_start 注册形态的引擎层等价入口）；
//! ④ probe 互证增量：probe_responder ↔ 真 punch::race 对打（T2 单测为手卷单帧，此处
//!    race 真发包节奏/nonce 空间/echo 确认判据全活体）；
//! ⑤ host 零回归 = strict_direct_loop.rs 原样随套运行（本文件零触碰它）。
//!
//! 断言清单（①）：双侧 Decision::Direct / send report 3 确认零重传 / recv report 零
//! 重传 / 最终文件逐字节对公式（b[i]=i%251）/ relay 控制腿双双关闭 / candidates REST
//! 双腿各恰一次且端口=各自注入 socket 实绑端口（seam 证据）。
//!
//! 时间面：真时间（非 paused）——QUIC/UDP 面需真 I/O（strict_direct_loop 判例同口径）；
//! 各等待裹 GUARD 保险窗，总耗时 ≪ 窗口和（loopback race 首轮即确认）。

mod mock_http {
    //! 手卷 HTTP/1.1 应答器（commands.rs test_http 判例壳外复刻——pub(crate) 面
    //! 对集成测试不可见，strict_direct_loop.rs 同款；逐连接收一请求回 200 "{}"，
    //! 记录 path+body 供 candidates 上报断言）。

    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    #[derive(Debug, Clone)]
    pub struct Recorded {
        pub path: String,
        pub body: String,
    }

    pub type Log = Arc<Mutex<Vec<Recorded>>>;

    pub async fn spawn() -> (String, Log) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let log_task = log.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let log = log_task.clone();
                tokio::spawn(async move {
                    if let Some(rec) = read_request(&mut stream).await {
                        log.lock().unwrap().push(rec);
                    }
                    let _ = stream
                        .write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
                        )
                        .await;
                });
            }
        });
        (format!("http://{addr}"), log)
    }

    async fn read_request(stream: &mut TcpStream) -> Option<Recorded> {
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 4096];
        let header_end;
        loop {
            let n = stream.read(&mut chunk).await.ok()?;
            if n == 0 {
                return None;
            }
            buf.extend_from_slice(&chunk[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = pos;
                break;
            }
        }
        let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
        let path = head.lines().next()?.split_whitespace().nth(1)?.to_string();
        let content_len: usize = head
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.eq_ignore_ascii_case("content-length")
                    .then(|| v.trim().parse().ok())?
            })
            .unwrap_or(0);
        let want = header_end + 4 + content_len;
        while buf.len() < want {
            let n = stream.read(&mut chunk).await.ok()?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        let body = String::from_utf8_lossy(&buf[header_end + 4..]).to_string();
        Some(Recorded { path, body })
    }
}

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aerofold_recv::{run_recv, RecvConfig, RecvEvent, RecvEventSink, RecvReport};
use aerofold_send::{
    build_manifest, run_send, EventSink, MirrorCache, SendConfig, SendEvent, SendReport,
};
use aerofold_transport_quic::punch::{demux_tag, race, Role};
use aerofold_transport_quic::testutil::{memory_relay_pair, prebound_punch_pair};
use aerofold_ui_lib::probe_responder::ProbeResponder;
use aerofold_ui_lib::recv_answer;
use aerofold_ui_lib::strict_direct::{
    decide_connect_with_sock, push_peer_candidates, take_rx, Decision, StrictOpts,
};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::timeout;

const CHUNK_SZ: u32 = 1_048_576;
const MIB: u64 = 1_048_576;
/// 3 分片：2×1MiB 满 + 13B 尾包（strict_direct_loop 三分片同参数）。
const TOTAL: u64 = 2 * MIB + 13;
/// punch 竞速窗（loopback 首轮即确认；放宽只影响失败路径耗时——loop 判例同值）。
const PUNCH_WINDOW_TEST: Duration = Duration::from_secs(5);
/// 单阶段保险窗（防悬挂拖垮测试套件——strict_direct_loop GUARD 同判例）。
const GUARD: Duration = Duration::from_secs(30);
/// 会话 id 全 [A-Za-z0-9_-]（sanitize 恒等——接收目录名 = 本值）；sid 32hex 对齐生产
/// demux_tag 域。
const SESSION_RING: &str = "sess-interop-ring";
const SESSION_RELAY: &str = "sess-interop-relay";
const SID_RING: &str = "0123456789abcdef0123456789abcdef";

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "aerofold-interop-test-{tag}-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// 源文件生成（b[i] = i%251，push_ack_loop/recv_loop 同公式）。
fn make_source(dir: &Path, name: &str, size: u64) -> PathBuf {
    let p = dir.join(name);
    let bytes: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
    std::fs::write(&p, bytes).unwrap();
    p
}

/// 期望全文件字节（测试真值与引擎取源路径解耦——recv_loop 判例同式）。
fn expected_content(size: u64) -> Vec<u8> {
    (0..size).map(|i| (i % 251) as u8).collect()
}

/// 互喂发送配置（recv_loop send_cfg 同值：recv 1s 冲批恒先于 send 2s ack 超时零退避）。
fn send_cfg() -> SendConfig {
    SendConfig {
        window: 4,
        ack_timeout: Duration::from_secs(2),
        retry_max: 8,
        chunk_size: CHUNK_SZ,
        bitmap_wait_timeout: Duration::from_secs(15),
        verify_wait_timeout: Duration::from_secs(15),
    }
}

/// 跨任务采集发送事件面（run_send 按值收走 sink——Arc 句柄供主线程断言，loop 判例）。
#[derive(Clone, Default)]
struct SendCollect(Arc<Mutex<Vec<SendEvent>>>);

impl EventSink for SendCollect {
    fn on_event(&mut self, ev: SendEvent) {
        self.0.lock().unwrap().push(ev);
    }
}

/// 跨任务采集接收事件面（RecvEventSink 值语义同 recv_answer RecvBridgeSink 形态）。
#[derive(Clone, Default)]
struct RecvCollect(Arc<Mutex<Vec<RecvEvent>>>);

impl RecvEventSink for RecvCollect {
    fn on_event(&mut self, ev: RecvEvent) {
        self.0.lock().unwrap().push(ev);
    }
}

/// relay 腿关闭探针：包裹引擎消费的 FPX 控制腿，Drop 即置位。全环拓扑下双腿都被引擎
/// 按值消费（strict_direct_loop 的「测试持对端半读 EOF」形态结构性不可用）——双半桥
/// 全弃 = 信道终态 EOF，Drop 探针即其等价载体；断言点 = run_strict 步⑥收束「Ok(Direct)
/// 前显式 drop(relay)」（strict_direct.rs 逐字行为）。
struct RelaySpy<C> {
    inner: C,
    closed: Arc<AtomicBool>,
}

impl<C> RelaySpy<C> {
    fn wrap(inner: C) -> (Self, Arc<AtomicBool>) {
        let closed = Arc::new(AtomicBool::new(false));
        (
            Self {
                inner,
                closed: Arc::clone(&closed),
            },
            closed,
        )
    }
}

impl<C> Drop for RelaySpy<C> {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
    }
}

impl<C: AsyncRead + Unpin> AsyncRead for RelaySpy<C> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        // 全字段 Unpin——get_mut 后 Pin::new 直通（recv_answer RecvConn 同判例）
        Pin::new(&mut self.get_mut().inner).poll_read(cx, buf)
    }
}

impl<C: AsyncWrite + Unpin> AsyncWrite for RelaySpy<C> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

/// 候选批 JSON（server candidates.Candidate 四键镜像——push_peer_candidates shape 闸口径）。
fn lan_cand_json(addr: SocketAddr) -> serde_json::Value {
    serde_json::json!([{
        "type": "lan",
        "ip": addr.ip().to_string(),
        "port": addr.port(),
        "priority": 100
    }])
}

/// 场景①（C-6 ①）：host↔guest 双引擎腿全环——seam 注入 → 候选互 push → race 双向 →
/// FPX 镜像 → QUIC 确立 → run_send↔run_recv 真互喂。
#[tokio::test(flavor = "multi_thread")]
async fn host_guest_engines_full_ring_punch_fpx_quic_run_send_run_recv() {
    let src_dir = temp_dir("ring-src");
    let cache_root = temp_dir("ring-cache");
    let recv_root = temp_dir("ring-recv");
    let src = make_source(&src_dir, "interop.bin", TOTAL);
    let manifest = build_manifest(&[src], CHUNK_SZ).unwrap();
    assert_eq!(manifest.len(), 1);
    let cache = MirrorCache::new(&cache_root, SESSION_RING).unwrap();

    // mock REST（双腿 candidates 上报记录面——seam 证据：端口=各自注入 socket 实绑）
    let (base, rest_log) = mock_http::spawn().await;

    // FPX 控制信道双腿（memory_relay_pair）：host 腿/guest 腿各入各自引擎——C-6 ①
    // 「双腿承载 FPX」的分配形态；Drop 探针随腿同生（关闭证见文末断言）
    let (ra, rb) = memory_relay_pair(128 * 1024);
    let (host_leg, host_closed) = RelaySpy::wrap(Box::into_pin(ra));
    let (guest_leg, guest_closed) = RelaySpy::wrap(Box::into_pin(rb));

    // 双 prebound punch socket：host=sock_a 经 seam 入 host 引擎，guest=sock_b 入
    // guest 引擎（生产 = 各端自绑；测试 = 已知地址的候选交换真值源）
    let (sock_a, sock_b) = prebound_punch_pair();
    let host_punch_addr: SocketAddr = sock_a.local_addr().unwrap();
    let guest_punch_addr: SocketAddr = sock_b.local_addr().unwrap();

    // 候选互 push（多路化 take_rx 各取各腿）：通道缓冲时序 = 先取 host 腿 → push guest
    // 候选（帧进 host 通道缓冲）→ 再取 guest 腿（槽位空换新门重接路由）→ push host 候选
    // （帧进 guest 通道缓冲）。各引擎入场 drain+try_recv 即并入本腿存量——host 得 guest
    // 地址、guest 得 host 地址，pending 桶零涉（通道全活，结构性零丢失）
    let rx_host = take_rx(SESSION_RING);
    push_peer_candidates(SESSION_RING, lan_cand_json(guest_punch_addr)).unwrap();
    let rx_guest = take_rx(SESSION_RING);
    push_peer_candidates(SESSION_RING, lan_cand_json(host_punch_addr)).unwrap();

    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();

    // 双引擎腿（同一 decide_connect_with_sock 核，role 差异 = 唯一不对称点）
    let host_opts = StrictOpts {
        session_id: SESSION_RING.to_string(),
        sid: SID_RING.to_string(),
        role: Role::Host,
        base_url: base.clone(),
        device_token: "tok-interop-test".to_string(),
        // 回环 lan-only（无 STUN——上报恰单 lan 项，punch 地址即注入 socket 实绑端口）
        stun_servers: Vec::new(),
    };
    let guest_opts = StrictOpts {
        role: Role::Guest,
        ..host_opts.clone()
    };
    let http_guest = http.clone();
    let host_task = tokio::spawn(async move {
        // seam 注入：Some(sock_a) 跳过自绑（C-1 ②）——候选生成/race/QUIC 全链用已知端口
        decide_connect_with_sock(
            true,
            host_leg,
            host_opts,
            rx_host,
            PUNCH_WINDOW_TEST,
            &http,
            Some(sock_a),
        )
        .await
    });
    let guest_task = tokio::spawn(async move {
        // guest 应答引擎核 = recv_answer strict 链同一入口（T1 实际形态：Role::Guest）
        decide_connect_with_sock(
            true,
            guest_leg,
            guest_opts,
            rx_guest,
            PUNCH_WINDOW_TEST,
            &http_guest,
            Some(sock_b),
        )
        .await
    });

    // 双侧确立：恒 Decision::Direct（strict=true 类型系统不变量——loop 判例同断言）
    let decision = tokio::time::timeout(GUARD, host_task)
        .await
        .expect("host task guard")
        .expect("host task join");
    let qconn_host = match decision {
        Ok(Decision::Direct(q)) => q,
        Ok(Decision::Relay(_)) => panic!("strict=true must never yield Decision::Relay"),
        Err(e) => panic!("host decide failed: {e}"),
    };
    let decision = tokio::time::timeout(GUARD, guest_task)
        .await
        .expect("guest task guard")
        .expect("guest task join");
    let qconn_guest = match decision {
        Ok(Decision::Direct(q)) => q,
        Ok(Decision::Relay(_)) => panic!("strict=true must never yield Decision::Relay"),
        Err(e) => panic!("guest decide failed: {e}"),
    };

    // relay 控制腿双双关闭证：两腿 Ok 前 run_strict 步⑥收束显式 drop——探针必已置位
    //（双半桥全弃 = FPX 信道终态 EOF；读取式 EOF 证需测试持半桥，全环拓扑结构性不可用）
    assert!(
        host_closed.load(Ordering::SeqCst),
        "host 腿 FPX 控制信道必须在 Direct 确立时关闭"
    );
    assert!(
        guest_closed.load(Ordering::SeqCst),
        "guest 腿 FPX 控制信道必须在 Direct 确立时关闭"
    );

    // 真互喂：host QuicConn 进真 run_send ↔ guest QuicConn 进真 run_recv（四 crate
    // 活体链：strict_direct 编排 + transport-quic 连接 + aerofold-send + aerofold-recv）
    // guest conn 克隆句柄（pub 面 QuicConn::connection()，T3 控制流同源）：run_recv 回写
    // VERIFY 即 Ok 返回并 drop QuicConn——quinn 隐式 ApplicationClose 会抢杀在途 VERIFY
    //（conn.rs echo 红轮判例），send 侧读 VERIFY 前由测试持克隆句柄压住连接生命周期
    let guest_keepalive = qconn_guest.connection().clone();
    let r_sink = RecvCollect::default();
    let rx_task = tokio::spawn(run_recv(
        qconn_guest,
        recv_root.clone(),
        Some(SESSION_RING),
        RecvConfig::default(),
        r_sink.clone(),
    ));
    let s_sink = SendCollect::default();
    let send_task = tokio::spawn(run_send(
        qconn_host,
        None::<tokio::io::DuplexStream>,
        SESSION_RING,
        manifest,
        cache,
        None,
        send_cfg(),
        s_sink.clone(),
    ));
    // join 序 = send 先（recv 完成早于 send 读到 VERIFY——keepalive 句柄保证此序下零互杀）
    let report = timeout(GUARD, send_task)
        .await
        .expect("send task guard")
        .expect("send task join")
        .expect("run_send must succeed over guest-answered quic");
    let recv_report = timeout(GUARD, rx_task)
        .await
        .expect("recv task guard")
        .expect("recv task join")
        .expect("run_recv must succeed over strict direct quic");
    drop(guest_keepalive);

    // 断言 1：send report 三分片精确计数（零重传零缓存——loop 判例同表）
    assert_eq!(
        report,
        SendReport {
            files: 1,
            chunks_confirmed: 3,
            bytes_confirmed: TOTAL,
            retransmits: 0,
            from_cache: 0,
            events_dropped: 0,
        }
    );
    // 断言 2：recv report 对偶面（零重传）
    assert_eq!(
        recv_report,
        RecvReport {
            files_verified: 1,
            bytes_total: TOTAL,
            chunks_acked: 3,
            retransmits_seen: 0,
        }
    );
    // 断言 3：recv 最终文件逐字节对公式（.part 已转正——recv_loop 场景①同判据）
    let final_path = recv_root.join(SESSION_RING).join("interop.bin");
    assert_eq!(
        std::fs::read(&final_path).unwrap(),
        expected_content(TOTAL),
        "接收文件逐字节对公式 b[i]=i%251"
    );
    // 断言 4：事件面双侧对偶（send 首位 SessionStarted+3×ChunkConfirmed+FileDone；
    // recv SessionStarted→FileProgress×3→FileVerified→SessionDone——recv_loop 同序）
    {
        let ev = s_sink.0.lock().unwrap();
        assert!(matches!(
            ev.first(),
            Some(SendEvent::SessionStarted { files: 1, .. })
        ));
        assert_eq!(
            ev.iter()
                .filter(|e| matches!(e, SendEvent::ChunkConfirmed { .. }))
                .count(),
            3
        );
        assert!(ev.contains(&SendEvent::FileDone { file_id: 0 }));
        assert!(ev.contains(&SendEvent::TerminalCleaned { kept_state: true }));
    }
    {
        let ev = r_sink.0.lock().unwrap();
        assert!(matches!(
            ev.first(),
            Some(RecvEvent::SessionStarted {
                files: 1,
                total_bytes: TOTAL
            })
        ));
        assert_eq!(
            ev.iter()
                .filter(|e| matches!(e, RecvEvent::FileProgress { .. }))
                .count(),
            3,
            "FileProgress×3（分片写穿透对偶）"
        );
        assert!(ev.contains(&RecvEvent::FileVerified { file_id: 0 }));
        assert!(ev.contains(&RecvEvent::SessionDone {
            files_verified: 1,
            bytes_total: TOTAL
        }));
    }
    // 断言 5：candidates REST 双腿各恰一次、路径逐字、端口=各自注入 socket 实绑端口
    //（seam 证据：生成面吃的是注入 socket 而非自绑新口）
    let rec = rest_log.lock().unwrap().clone();
    assert_eq!(rec.len(), 2, "host/guest 各恰一次 candidates 上报");
    let mut reported_ports = Vec::new();
    for r in &rec {
        assert_eq!(
            r.path,
            format!("/api/v1/sessions/{SESSION_RING}/candidates"),
            "上报路径 = 契约端点"
        );
        let v: serde_json::Value = serde_json::from_str(&r.body).unwrap();
        reported_ports.push(v["candidates"][0]["port"].as_u64().unwrap() as u16);
    }
    reported_ports.sort_unstable();
    let mut want_ports = vec![host_punch_addr.port(), guest_punch_addr.port()];
    want_ports.sort_unstable();
    assert_eq!(
        reported_ports, want_ports,
        "双侧上报端口 = 各自注入 socket 实绑端口（seam 注入全链生效证据）"
    );

    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&cache_root);
    let _ = std::fs::remove_dir_all(&recv_root);
}

/// 场景②（C-6 ③）：strict=false guest relay 路径——memory_relay_pair 双腿直喂真
/// run_send/run_recv（不经 punch/FPX；connect_with_params 的测试等价物 = 内存对本身）。
#[tokio::test(flavor = "multi_thread")]
async fn guest_relay_path_memory_pair_run_send_run_recv_ring() {
    let src_dir = temp_dir("relay-src");
    let cache_root = temp_dir("relay-cache");
    let recv_root = temp_dir("relay-recv");
    let src = make_source(&src_dir, "relay.bin", TOTAL);
    let manifest = build_manifest(&[src], CHUNK_SZ).unwrap();
    let cache = MirrorCache::new(&cache_root, SESSION_RELAY).unwrap();

    // 双腿分配：host 腿（ra）喂 run_send、guest 腿（rb）喂 run_recv——4MiB 缓冲容
    // 1MiB 级 CHUNK 整帧（recv_loop duplex_pair 同值）；Pin<Box> 化满足 S 界（dyn 非
    // Unpin——strict_direct 单测同判例）
    let (ra, rb) = memory_relay_pair(4 * 1024 * 1024);
    let s_sink = SendCollect::default();
    let r_sink = RecvCollect::default();
    let send_task = tokio::spawn(run_send(
        Box::into_pin(ra),
        None::<tokio::io::DuplexStream>,
        SESSION_RELAY,
        manifest,
        cache,
        None,
        send_cfg(),
        s_sink,
    ));
    let rx_task = tokio::spawn(run_recv(
        Box::into_pin(rb),
        recv_root.clone(),
        Some(SESSION_RELAY),
        RecvConfig::default(),
        r_sink,
    ));

    let report = timeout(GUARD, send_task)
        .await
        .expect("send task guard")
        .expect("send task join")
        .expect("run_send must succeed over relay pair");
    let recv_report = timeout(GUARD, rx_task)
        .await
        .expect("recv task guard")
        .expect("recv task join")
        .expect("run_recv must succeed over relay pair");

    assert_eq!(
        report,
        SendReport {
            files: 1,
            chunks_confirmed: 3,
            bytes_confirmed: TOTAL,
            retransmits: 0,
            from_cache: 0,
            events_dropped: 0,
        }
    );
    assert_eq!(
        recv_report,
        RecvReport {
            files_verified: 1,
            bytes_total: TOTAL,
            chunks_acked: 3,
            retransmits_seen: 0,
        }
    );
    assert_eq!(
        std::fs::read(recv_root.join(SESSION_RELAY).join("relay.bin")).unwrap(),
        expected_content(TOTAL),
        "relay 路径接收文件逐字节对公式"
    );

    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&cache_root);
    let _ = std::fs::remove_dir_all(&recv_root);
}

/// 场景③（C-6 ④）：answer_cancel 生命周期——引擎核取消表直调（test_register_session
/// 测试钩子，形态报备见 recv_answer.rs doc）：unknown idle → 注册 running → cancel
/// true + oneshot 信号真达 → done → 二次 cancel false → done 保持。
#[test]
fn answer_cancel_lifecycle_engine_core() {
    // 纳秒后缀防并行互踩（recv_answer 全局静态表——T1 单测同手法）
    let session = format!(
        "sess-interop-cancel-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    assert_eq!(
        recv_answer::answer_status(&session),
        "idle",
        "未知会话 idle"
    );
    assert!(
        !recv_answer::cancel_answer(&session),
        "未知会话取消幂等 false"
    );

    // 注册形态 = answer_start「先在册后 spawn」同款（钩子 doc 报备）
    let mut cancel_rx = recv_answer::test_register_session(&session);
    assert_eq!(recv_answer::answer_status(&session), "running");

    assert!(recv_answer::cancel_answer(&session), "运行中会话取消必成");
    assert!(
        cancel_rx.try_recv().is_ok(),
        "取消信号必经真实 oneshot 通道送达"
    );
    assert_eq!(recv_answer::answer_status(&session), "done", "取消即终态");
    assert!(!recv_answer::cancel_answer(&session), "二次取消幂等 false");
    assert_eq!(recv_answer::answer_status(&session), "done");
}

/// 场景④（C-6 ②增量）：probe_responder ↔ 真 punch::race 对打——race 的真发包节奏
/// （8 包/轮×100ms）、nonce 空间（进程时钟基单调递增）、echo 命中判据全活体，命中
/// responder 的 tag 匹配回显（T2 单测为手卷单帧，此处为线协议真形态互证）。
#[tokio::test(flavor = "multi_thread")]
async fn probe_responder_answers_real_race_packets() {
    let sid = format!(
        "sess-interop-probe-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let tag = demux_tag(&sid);
    let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let probe_addr = sock.local_addr().unwrap();
    let mut probe = ProbeResponder::spawn(sock, tag, "interop4".to_string());

    // race 真发包（Role::Host 形态——Layer B 发起侧角色）：对 responder 单候选竞速，
    // 回显 ACK 的 echo ∈ 已发 nonce 全集 → 双向确认
    let (race_std, _unused) = prebound_punch_pair();
    race_std.set_nonblocking(true).unwrap();
    let raced_sock = tokio::net::UdpSocket::from_std(race_std).unwrap();
    let raced = timeout(
        GUARD,
        race(
            raced_sock,
            tag,
            Role::Host,
            &[probe_addr],
            Duration::from_secs(3),
        ),
    )
    .await
    .expect("race guard")
    .expect("race must confirm against probe responder");
    assert_eq!(
        raced.confirmed_addr, probe_addr,
        "确认地址 = 探针 socket 真实源（prflx）"
    );
    assert!(
        probe.counts() >= 1,
        "真 race 包形态必须命中回显计数（≥1：race 确认即止，首包命中即 1）"
    );
    probe.shutdown();
}
