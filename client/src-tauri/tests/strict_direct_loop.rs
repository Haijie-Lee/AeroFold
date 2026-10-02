//! U-C-04 T4 回环全环冒烟（plan §9-0 F7 / C-5）：strict=true 全链单机回环——
//! decide_connect 七步流（bind→candidates REST 上报→pending drain→punch race→FPX
//! 控制信道交换→QUIC 确立→relay 关闭）+ QuicConn 进真 run_send ↔ 壳内移植
//! fake_receiver（只读参照 crates/aerofold-send/tests/push_ack_loop.rs，aerofold-wire
//! 公共面组帧：HELLO/BITMAP/CHUNK/ACK/DONE/VERIFY）。
//!
//! 编排形态（任务指令逐字）：
//! - FPX 控制信道两腿 = memory_relay_pair（host 腿入 decide_connect，guest 腿测试自扮）；
//! - punch 双 socket：host 侧由 decide_connect 自绑（0.0.0.0:0——注入面不存在），
//!   其地址经 candidates REST 上报对出（= 生产对端发现通道）；guest 侧 =
//!   prebound_punch_pair 的 guest 腿，测试以 punch::race 对发自扮对端；
//! - guest QUIC client：endpoint_from_socket(is_server=false, expected_fp=host_fp，
//!   fp 自 FPX 学得）connect 到 host prflx 地址；host 侧 accept（role==Host）。
//!
//! 断言清单：Decision::Direct 生效 / relay 腿关闭（读端 EOF 证）/ run_send Ok(report)
//! 三分片确认 / 分片内容逐字节对公式（b[i]=i%251）/ candidates REST 上报恰一次且路径
//! 逐字 / 事件面 3×ChunkConfirmed+FileDone。真时间（非 paused）——QUIC/UDP 面需真 I/O；
//! 各阶段窗口上界见常量，总耗时 ≪ 各窗口和（loopback race 首轮即确认）。

mod mock_http {
    //! 手卷 HTTP/1.1 应答器（commands.rs test_http 判例壳外复刻——pub(crate) 面
    //! 对集成测试不可见）：逐连接收一请求回 200 "{}"，记录 path+body 供断言与
    //! guest 侧「对端候选发现」消费。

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

use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aerofold_send::{
    build_manifest, read_frame, run_send, write_frame, EventSink, MirrorCache, SendConfig,
    SendEvent, SendReport,
};
use aerofold_transport_quic::conn::{accept_or_open, endpoint_from_socket, QuicConn};
use aerofold_transport_quic::controller::{fpx_decode, fpx_encode, FPX_DEADLINE};
use aerofold_transport_quic::identity::{Identity, SERVER_NAME};
use aerofold_transport_quic::punch::{demux_tag, race, Role};
use aerofold_transport_quic::testutil::{memory_relay_pair, prebound_punch_pair};
use aerofold_ui_lib::strict_direct::{
    decide_connect, push_peer_candidates, take_rx, Decision, StrictOpts,
};
use aerofold_wire::transfer::{
    decode_chunk, decode_done, decode_hello, encode_ack, encode_bitmap, encode_verify, AckBatch,
    Bitmap, FrameType, Verify,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const CHUNK_SZ: u32 = 1_048_576;
const MIB: u64 = 1_048_576;
/// FPX 帧长（controller.rs 39B 单源锚定——帧长自 fpx_encode 产物推导，不引常量）。
const FPX_FRAME_LEN: usize = 39;
/// punch 竞速窗（生产 PUNCH_WINDOW=3s；测试放宽到 5s 抗 CI 抖动——race 首轮即确认，
/// 放宽只影响失败路径耗时）。FPX/握手窗由 strict_direct/controller 契约常量承担。
const PUNCH_WINDOW_TEST: Duration = Duration::from_secs(5);
/// 全任务外层保险窗（防悬挂拖垮测试套件——controller.rs GUARD 同判例）。
const GUARD: Duration = Duration::from_secs(30);
/// 会话 id（'static 供 run_send spawn 借用；sid 32hex 形态对齐生产 demux_tag 域）。
const SESSION: &str = "sess-loop-0123456789abcdef";
const SID: &str = "0123456789abcdef0123456789abcdef";

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "aerofold-loop-test-{tag}-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// 源文件生成（b[i] = (i % 251)，push_ack_loop 场景 1 同公式）。
fn make_source(dir: &Path, name: &str, size: u64) -> PathBuf {
    let p = dir.join(name);
    let bytes: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
    std::fs::write(&p, bytes).unwrap();
    p
}

/// 期望分片字节（与文件同公式按区间推导——测试真值与引擎取源路径解耦）。
fn expected_chunk(total: u64, chunk_size: u64, idx: u32) -> Vec<u8> {
    let start = u64::from(idx) * chunk_size;
    let end = (start + chunk_size).min(total);
    (start..end).map(|i| (i % 251) as u8).collect()
}

/// 跨任务采集事件面（run_send 按值收走 sink——Arc<Mutex> 句柄供主线程断言）。
#[derive(Clone, Default)]
struct CollectSink(Arc<Mutex<Vec<SendEvent>>>);

impl EventSink for CollectSink {
    fn on_event(&mut self, ev: SendEvent) {
        self.0.lock().unwrap().push(ev);
    }
}

/// fake_receiver 收面共享（内容逐字节对公式 + 帧序日志）。
#[derive(Default)]
struct RxShared {
    chunks: HashMap<(u8, u32), Vec<u8>>,
    log: Vec<String>,
}

/// 壳内移植 fake_receiver（happy-path 裁剪——参照 push_ack_loop.rs 场景 1 形态，
/// 只读不抄测试断言）：HELLO → 逐文件恰一帧 BITMAP → CHUNK（存内容+写穿透 ACK）→
/// DONE → VERIFY ok，EOF 收场。
async fn fake_receiver(mut stream: QuicConn, shared: Arc<Mutex<RxShared>>) {
    let mut buf = Vec::new();
    let (_, payload) = read_frame(&mut stream, &mut buf)
        .await
        .unwrap()
        .expect("hello frame");
    let hello = decode_hello(&payload).unwrap();
    // G4 脱敏口径：session_id 只出前 8 字符
    shared.lock().unwrap().log.push(format!(
        "hello sid8={}",
        &hello.session_id[..hello.session_id.len().min(8)]
    ));
    // 收 HELLO 后对每文件恰发一帧 BITMAP（空存量——全新接收，差集=全集）
    for f in &hello.files {
        let bm = Bitmap {
            file_id: f.file_id,
            contiguous: 0,
            chunks: vec![],
        };
        write_frame(&mut stream, FrameType::Bitmap, &encode_bitmap(&bm))
            .await
            .unwrap();
    }
    loop {
        let (t, payload) = match read_frame(&mut stream, &mut buf).await {
            Ok(Some(frame)) => frame, // Ok(None) = 流级干净 EOF（duplex 判例语义）
            // QUIC 连接级收场：host run_send 终态 drop QuicConn → quinn 自动
            // ApplicationClose（T1 红轮语义）——接收端呈现 ConnectionLost 而非流 EOF。
            // 数据完整性由下方分片内容断言兜底（host 仅在 VERIFY ok 后才 drop），
            // 此处视同正常收场
            Err(_) => break,
            Ok(None) => break,
        };
        match t {
            FrameType::Chunk => {
                let (hdr, data) = decode_chunk(&payload).unwrap();
                let key = (hdr.file_id, hdr.chunk_index);
                shared
                    .lock()
                    .unwrap()
                    .log
                    .push(format!("chunk {}:{}", hdr.file_id, hdr.chunk_index));
                // FR-6.8 幂等去重同口径：已存在不重写
                {
                    let mut sh = shared.lock().unwrap();
                    if let Entry::Vacant(e) = sh.chunks.entry(key) {
                        e.insert(data.to_vec());
                    }
                }
                write_frame(
                    &mut stream,
                    FrameType::Ack,
                    &encode_ack(&AckBatch { acks: vec![key] }),
                )
                .await
                .unwrap();
            }
            FrameType::Done => {
                let done = decode_done(&payload).unwrap();
                shared
                    .lock()
                    .unwrap()
                    .log
                    .push(format!("done {}", done.file_id));
                write_frame(
                    &mut stream,
                    FrameType::Verify,
                    &encode_verify(&Verify {
                        file_id: done.file_id,
                        ok: true,
                    }),
                )
                .await
                .unwrap();
            }
            _ => panic!("receiver got unexpected frame {t:?}"),
        }
    }
}

/// 回环全环：strict 七步流确立 Direct → relay 腿 EOF → run_send 三分片全环对公式。
#[tokio::test(flavor = "multi_thread")]
async fn strict_direct_loop_punch_fpx_quic_run_send_full_ring() {
    let src_dir = temp_dir("loop-src");
    let cache_root = temp_dir("loop-cache");
    // 3 分片：2×1MiB 满 + 13B 尾包
    let total = 2 * MIB + 13;
    let src = make_source(&src_dir, "loop.bin", total);
    let manifest = build_manifest(&[src], CHUNK_SZ).unwrap();
    assert_eq!(manifest.len(), 1);
    let cache = MirrorCache::new(&cache_root, SESSION).unwrap();

    // mock REST（candidates 上报记录面——guest 侧发现 host punch 地址的通道）
    let (base, rest_log) = mock_http::spawn().await;

    // FPX 控制信道两腿：host 腿入 decide_connect（dyn 非 Unpin → Pin<Box>，
    // strict_direct 单测同判例），guest 腿测试自扮
    let (ra, rb) = memory_relay_pair(128 * 1024);
    let ra = Box::into_pin(ra);
    let mut rb = Box::into_pin(rb);

    // punch 双 socket：guest 腿测试持有；host 腿无注入通道（decide_connect 内部自绑
    // 0.0.0.0:0）——占位即弃，host 地址走 candidates 上报对出
    let (host_side_sock, guest_sock) = prebound_punch_pair();
    let guest_addr: SocketAddr = guest_sock.local_addr().unwrap();
    drop(host_side_sock);

    // host 侧 decide_connect 任务（strict=true 七步流）
    let opts = StrictOpts {
        session_id: SESSION.to_string(),
        sid: SID.to_string(),
        role: Role::Host,
        base_url: base.clone(),
        device_token: "tok-loop-test".to_string(),
        // 回环场景 lan-only（无 STUN——生成面恰单 lan 项，punch 地址即上报项）
        stun_servers: Vec::new(),
    };
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let host_task = tokio::spawn(async move {
        decide_connect(true, ra, opts, take_rx(SESSION), PUNCH_WINDOW_TEST, &http).await
    });

    // guest 对端扮演任务：发现 host 地址 → 候选回灌 → race 对发 → FPX → QUIC client。
    // 序（防死锁）：race 先于 FPX 读——host 的 race 完成依赖本端 race 应答，host 的
    // FPX 写在 race 之后，本端若先读 FPX = 互等死锁（R3-F1 对偶面）
    let guest_log = rest_log.clone();
    let guest_task = tokio::spawn(async move {
        // ① host punch 地址自 candidates 上报学得（生产 = server WS candidates 帧回灌）。
        // 回环拓扑适配：只取上报 port（punch socket 实绑端口=承重发现量），IP 恒替
        // 127.0.0.1——上报 lan IP 在接口发现退化时可为 0.0.0.0（不可发，race 即
        // Candidates），loopback 双端本就同机，prflx 语义下真实源以收包源为准
        let host_port = loop {
            let rec = guest_log.lock().unwrap().clone();
            if let Some(r) = rec.iter().find(|r| r.path.ends_with("/candidates")) {
                let v: serde_json::Value = serde_json::from_str(&r.body).unwrap();
                break v["candidates"][0]["port"].as_u64().unwrap() as u16;
            }
            drop(rec);
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        let host_addr: SocketAddr = format!("127.0.0.1:{host_port}").parse().unwrap();
        // ② 本端候选回灌 host（生产 = WS connect.candidates → push_peer_candidates；
        // 此刻无 rx 消费者尚在途 → 帧走通道缓冲，host take_rx 后照常消费）
        push_peer_candidates(
            SESSION,
            serde_json::json!([{
                "type": "lan",
                "ip": guest_addr.ip().to_string(),
                "port": guest_addr.port(),
                "priority": 100
            }]),
        )
        .unwrap();
        // ③ punch::race 对发（tag 同源 demux_tag(sid)）
        let tag = demux_tag(SID);
        guest_sock.set_nonblocking(true).unwrap();
        let gsock = tokio::net::UdpSocket::from_std(guest_sock).unwrap();
        let raced = race(gsock, tag, Role::Guest, &[host_addr], PUNCH_WINDOW_TEST)
            .await
            .expect("guest race must confirm");
        // ④ FPX 指纹交换经 relay guest 腿（先写本端 39B 再读对端 39B——R3-F1 同序；
        // codec 复用 transport-quic pub 面，壳内禁重写）
        let guest_identity = Identity::generate().unwrap();
        let guest_fp = guest_identity.fingerprint();
        rb.write_all(&fpx_encode(&guest_fp)).await.unwrap();
        let mut frame = vec![0u8; FPX_FRAME_LEN];
        tokio::time::timeout(FPX_DEADLINE, rb.read_exact(&mut frame))
            .await
            .expect("fpx read guard")
            .expect("fpx read");
        let host_fp = fpx_decode(&frame).expect("fpx decode");
        // ⑤ QUIC client：expected_fp = FPX 学得的 host 指纹（信任模型：客户端 pin 服务端）
        let ep = endpoint_from_socket(raced.socket, false, host_fp, &guest_identity)
            .expect("guest endpoint");
        let conn = tokio::time::timeout(GUARD, async {
            ep.connect(raced.confirmed_addr, SERVER_NAME)
                .expect("guest connect call")
                .await
                .expect("guest handshake")
        })
        .await
        .expect("guest handshake guard");
        let qconn = accept_or_open(conn, true).await.expect("guest stream 0");
        (qconn, rb)
    });

    // 双侧确立：host 必 Decision::Direct（relay 句柄已被 decide_connect 内部消费）
    let decision = tokio::time::timeout(GUARD, host_task)
        .await
        .expect("host task guard")
        .expect("host task join");
    let qconn_host = match decision {
        Ok(Decision::Direct(q)) => q,
        Ok(Decision::Relay(_)) => panic!("strict=true must never yield Decision::Relay"),
        Err(e) => panic!("decide_connect failed: {e}"),
    };
    let (qconn_guest, mut rb) = tokio::time::timeout(GUARD, guest_task)
        .await
        .expect("guest task guard")
        .expect("guest task join");

    // relay 腿关闭证（C-2 ⑥「数据面已直连」）：host 腿在 decide_connect Ok 前 drop →
    // guest 腿读端 EOF；若未关闭本读将挂至 guard 超时 = 负证
    let mut eof_probe = [0u8; 16];
    let n = tokio::time::timeout(GUARD, rb.read(&mut eof_probe))
        .await
        .expect("relay eof guard")
        .unwrap();
    assert_eq!(n, 0, "relay leg must be EOF once Direct is established");

    // 全环：host QuicConn 进真 run_send ↔ guest QuicConn 接 fake_receiver
    let sink = CollectSink::default();
    let shared = Arc::new(Mutex::new(RxShared::default()));
    let rx_task = tokio::spawn(fake_receiver(qconn_guest, shared.clone()));
    let send_task = tokio::spawn(run_send(
        qconn_host,
        None::<tokio::io::DuplexStream>,
        SESSION,
        manifest,
        cache,
        None,
        SendConfig {
            window: 4,
            ack_timeout: Duration::from_secs(2),
            retry_max: 8,
            chunk_size: CHUNK_SZ,
            bitmap_wait_timeout: Duration::from_secs(15),
            verify_wait_timeout: Duration::from_secs(15),
        },
        sink.clone(),
    ));
    let report = tokio::time::timeout(GUARD, send_task)
        .await
        .expect("send task guard")
        .expect("send task join")
        .expect("run_send must succeed over strict direct quic");
    tokio::time::timeout(GUARD, rx_task)
        .await
        .expect("receiver task guard")
        .expect("receiver task join");

    // 断言 1：report 三分片精确计数（files/chunks/bytes 逐字段，零重传零缓存）
    assert_eq!(
        report,
        SendReport {
            files: 1,
            chunks_confirmed: 3,
            bytes_confirmed: total,
            retransmits: 0,
            from_cache: 0,
            events_dropped: 0,
        }
    );
    // 断言 2：fake_receiver 收到字节逐片对内容公式（b[i]=i%251）
    {
        let sh = shared.lock().unwrap();
        assert_eq!(sh.chunks.len(), 3, "恰 3 分片到账");
        for idx in 0..3u32 {
            assert_eq!(
                sh.chunks[&(0, idx)],
                expected_chunk(total, u64::from(CHUNK_SZ), idx),
                "chunk {idx} 内容逐字节对公式"
            );
        }
        // 接收端时序：DONE 必在全部 CHUNK 帧之后（引擎确定性序——push_ack_loop 同判据）
        let d = sh.log.iter().position(|l| l == "done 0").unwrap();
        assert_eq!(d, 4, "日志形 = hello + 3×chunk + done，done 收尾");
    }
    // 断言 3：事件面 = SessionStarted 首位 + 3×ChunkConfirmed + FileDone(0) 在场
    let ev = sink.0.lock().unwrap();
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
    drop(ev);
    // 断言 4：candidates REST 上报恰一次且路径逐字（契约端点 + Idempotency-Key 走壳内
    // report_candidates 面——载荷含本端 lan 项）
    let rec = rest_log.lock().unwrap().clone();
    assert_eq!(rec.len(), 1, "恰一次 candidates 上报");
    assert_eq!(
        rec[0].path,
        format!("/api/v1/sessions/{SESSION}/candidates")
    );
    assert!(
        rec[0].body.contains("\"lan\""),
        "载荷含 lan 项: {}",
        rec[0].body
    );

    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&cache_root);
}
