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

use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aerofold_core::bridge::EventBridge;
use aerofold_core::commands::DirFn;
use aerofold_send::{
    build_manifest, read_frame, run_send, write_frame, EventSink, MirrorCache, SendConfig,
    SendEvent, SendReport,
};
use aerofold_transport::ConnectOpts;
use aerofold_transport_quic::conn::{accept_or_open, endpoint_from_socket, QuicConn};
use aerofold_transport_quic::controller::{fpx_decode, fpx_encode, FPX_DEADLINE};
use aerofold_transport_quic::identity::{Identity, SERVER_NAME};
use aerofold_transport_quic::punch::{
    decode, demux_tag, encode_ack as encode_punch_ack, encode_packet, race, PunchAck, PunchPacket,
    RaceOutcome, Role, Wire,
};
use aerofold_transport_quic::testutil::{memory_relay_pair, prebound_punch_pair};
use aerofold_transport_relay::{connect_with_params, fake_relay::FakeRelay, Params};
use aerofold_ui_lib::identity;
use aerofold_ui_lib::recv_answer::{answer_start, RECV_EVENT};
use aerofold_ui_lib::send_engine::{start_send, SEND_EVENT};
use aerofold_ui_lib::strict_direct::{
    decide_connect, decide_connect_with_sock, push_peer_candidates, take_rx, Decision, StrictOpts,
    CODE_NAT_SYMMETRIC_BILATERAL, CODE_PUNCH_TIMEOUT, CODE_UDP_BLOCKED,
    REASON_DIRECT_UNAVAILABLE_RELAY, REASON_NO_PEERS, REASON_ZERO_OBSERVED, STRICT_HINT,
};
use aerofold_ui_lib::testutil::{spawn_ok, spawn_one_way_mock, MockAction};
use aerofold_wire::transfer::{
    decode_chunk, decode_done, decode_hello, encode_ack, encode_bitmap, encode_verify, AckBatch,
    Bitmap, FrameType, Verify,
};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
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
    let (base, rest_log) = spawn_ok().await;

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
        // 回环腿无产品应答器（C10 公告位缺席语义）
        probe_port: None,
    };
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let host_task = tokio::spawn(async move {
        decide_connect(
            true,
            false, // Strict 档（回环全环考 fail-hard 确立路径；Prefer 回退面在 core 单测）
            ra,
            opts,
            take_rx(SESSION),
            PUNCH_WINDOW_TEST,
            &http,
        )
        .await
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
        // T5 B 三态迁移（裁定 1）：loopback 双向确认 → 必 Confirmed 变体（公开面同步）
        let RaceOutcome::Confirmed {
            socket: raced_sock,
            confirmed_addr,
        } = raced
        else {
            panic!("guest race must confirm");
        };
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
        let ep = endpoint_from_socket(raced_sock, false, host_fp, &guest_identity)
            .expect("guest endpoint");
        let conn = tokio::time::timeout(GUARD, async {
            ep.connect(confirmed_addr, SERVER_NAME)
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
        Ok(Decision::Direct(q, _, _)) => q,
        Ok(Decision::Relay(_, _)) | Ok(Decision::RelayReplay(_, _)) => {
            panic!("strict=true must never yield Decision::Relay")
        }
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
    // report_candidates 面——载荷含本端 lan 项）。D-2 GET 兜底（lan-direct 批 T2）：
    // host 入场 try_recv 先于 guest 回灌时 peers 空 → 壳内允许恰一次 GET 兜底（本 mock
    // 回 "{}" 形状拒 → 空 Vec → 等待窗照常收 guest 回灌），故上报计数改按 POST 维——
    // GET（若发生）恒在 POST 之后，rec[0] 仍为上报原文
    let rec = rest_log.lock().unwrap().clone();
    assert_eq!(
        rec.iter().filter(|r| r.head.starts_with("POST")).count(),
        1,
        "恰一次 candidates 上报"
    );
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

// ---------- T8 回环全环 + 真装配链（lan-direct 批 T8；u-c-04 配料扩展） ----------
//
// 具名测试 loop_ring_strict_fallback_and_oneway_legs（plan T8 步 1 逐字）三段：
// - strict 三分片：udp_blocked / nat_symmetric_bilateral / punch_timeout 三码经真
//   start_send/answer_start 组装面透传 strict_cmd_error（码 = FR-10.9 字面不改写
//   的集成证据；connect_first_available 全真执行）；
// - F 回退腿（T4-M2 指针义务）：双引擎 Prefer 档 punch 失败 → Decision::Relay 句柄
//   回交 + C8 emit（SEND/RECV 各恰一帧）+ 真 run_send/run_recv 经 relay 腿续跑——
//   回退臂本体（emit + Relay 装配）经真实装配路径执行一次（T4 capture 单测只验
//   payload 构造器，此处补执行背书）；
// - B 单向腿：真 start_send host Partial→serve + mock guest 单向轰击 → Direct 全环
//   传输（T5 的 one_way 具名测试在 decide_connect 单元面，此处升组装面）。
//
// relay 面 = fake_relay::start_piped（plan T7 钉形「内存 WS server」）：双腿同 sid
// 经真 connect_relay 全路径（WS 升级 + Noise_XX E2E + credit）配对——start_send/
// answer_start 内部 connect_first_available 无注入缝，此为全链起跑唯一通道，比
// memory_relay_pair 深一层（装配函数本体被真实执行）。真时间（loop 判例：UDP/
// QUIC/WS 面需真 I/O）；strict punch 分片承担生产 PUNCH_WINDOW 3s（引擎无窗注入缝
// 的最短诚实证据面）。

/// relay 端点 URL（connect_relay 自动拼 ticket query——connect.rs 幂等守卫，禁预拼）。
fn t8_relay_url(relay: &FakeRelay) -> String {
    format!("ws://127.0.0.1:{}/m2relay/pair", relay.port())
}

/// JWT craft（transport-relay 测试 fake_ticket 判例同构——parse_ticket 只解 payload
/// 不验签，R1-RA13；sid 32hex、role ∈ host|guest）。
fn t8_ticket(sid: &str, role: &str) -> String {
    let payload = format!(
        r#"{{"v":1,"sid":"{sid}","role":"{role}","fp":"fp","iat":1,"exp":9999999999,"jti":"j","max_attach":16}}"#
    );
    format!(
        "{}.{}.sig",
        URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#),
        URL_SAFE_NO_PAD.encode(payload)
    )
}

/// 32hex sid（parse_ticket 形态闸逐字；demux_tag 派生域同源；纳秒 ⊕ 段标签字节 +
/// 进程内自增计数防跨段/同段碰撞）。
fn t8_sid(tag: &str) -> String {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos()
        | (u128::from(seq) << 64)
        | (u128::from(tag.as_bytes().iter().fold(0u8, |a, b| a.wrapping_add(*b))) << 120);
    format!("{:032x}", n)
}

/// 身份目录注入：identity.json（device_id 空 = load Corrupt 判据，非空三字段后落盘）
/// + server_override（AN-10 override 链 = effective_server_base_in_dir 的测试通道，
///
/// 目录局部态——env set_var 并行互踩禁用）。
fn t8_identity_dir(tag: &str, rest_base: &str) -> PathBuf {
    let dir = temp_dir(tag);
    let mut id = identity::generate();
    id.device_id = format!("dev-{tag}");
    id.token = format!("tok-{tag}");
    id.server = rest_base.to_string();
    id.save(&dir).expect("identity save");
    std::fs::write(dir.join("server_override"), rest_base).expect("server_override write");
    dir
}

/// DirFn 注入（commands.rs 惰性闭包形逐字）：恒返回目录。
fn t8_dir_of(dir: PathBuf) -> DirFn {
    Arc::new(move || Ok(dir.clone()))
}

/// 事件采集桥（core 单测 CaptureBridge 判例复刻——cfg(test) 对 tests/ 不可见，集成
/// 侧复刻缘由同 spawn_ok 收敛前的 mock_http 三份）。
#[derive(Clone, Default)]
struct T8Bridge(Arc<Mutex<Vec<(String, serde_json::Value)>>>);

impl EventBridge for T8Bridge {
    fn emit(&self, event: &str, payload: serde_json::Value) {
        self.0.lock().unwrap().push((event.to_string(), payload));
    }
}

/// 轮询等待桥上首条指定 type 的事件载荷（run 任务由 start_send/answer_start 内部
/// spawn，终态无句柄可 await——轮询为唯一观察面；GUARD 保险窗防悬挂）。
async fn t8_wait_payload(bridge: &T8Bridge, ty: &str, guard: Duration) -> serde_json::Value {
    let deadline = std::time::Instant::now() + guard;
    loop {
        {
            let ev = bridge.0.lock().unwrap();
            if let Some((_, v)) = ev.iter().find(|(_, v)| v["type"] == ty) {
                return v.clone();
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "bridge event {ty} wait timeout"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// companion relay 腿（loop 判例「guest 腿测试自扮」的真实 WS 版）：与引擎腿同 sid
/// 配对收束 connect_first_available 的 E2E Noise 握手。strict 三分片段的失败构造点
/// 全在候选/竞速面（FPX 前），腿即弃零消费。
async fn t8_companion_leg(relay: &FakeRelay, sid: &str, role: &str) {
    let opts = ConnectOpts {
        url: t8_relay_url(relay),
        ticket: t8_ticket(sid, role),
        hint_mbps: None,
        resolve: None,
    };
    // 30s 超时护栏（T8-M3）：companion 腿悬挂（relay 配对失败/握手死锁）必须以
    // 定位信息 fail-fast，而非拖死整个测试进程——单点修覆盖全部 join 调用点
    //（:663/:695/:732 三处 tokio::join! 均经本 helper）
    let _conn = tokio::time::timeout(
        Duration::from_secs(30),
        connect_with_params(opts, Params::default()),
    )
    .await
    .expect("companion relay leg hung (30s guard)")
    .expect("companion relay leg must connect");
}

/// 候选批 JSON（server candidates.Candidate 四键镜像——answer_interop lan_cand_json
/// 同构；壳内测试件不复用缘由同 spawn_ok）。
fn t8_lan_cand(addr: SocketAddr) -> serde_json::Value {
    serde_json::json!([
        {
            "type": "lan",
            "ip": addr.ip().to_string(),
            "port": addr.port(),
            "priority": 100
        }
    ])
}

/// 轮询 REST 日志取本会话 candidates 上报的 punch 实绑端口（生产 = 对端自 candidates
/// 帧发现；测试 = REST 日志对偶发现——发现通道消费侧反置，端口承重语义同一）。
async fn t8_wait_punch_port(rest_log: &aerofold_ui_lib::testutil::Log, session: &str) -> u16 {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let rec = rest_log.lock().unwrap().clone();
        if let Some(r) = rec
            .iter()
            .find(|r| r.path.contains(session) && r.path.ends_with("/candidates"))
        {
            let v: serde_json::Value = serde_json::from_str(&r.body).unwrap();
            return v["candidates"][0]["port"].as_u64().unwrap() as u16;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "candidates POST wait timeout for {session}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// STUN wire 常量（RFC 5389 子集字面——strict_direct.rs 私有常量镜像值，壳内禁引
/// 新 dep，字面独立维护）。
const T8_STUN_MAGIC: u32 = 0x2112_A442;
const T8_STUN_BINDING_SUCCESS: u16 = 0x0101;
const T8_STUN_ATTR_XOR_MAPPED: u16 = 0x0020;

/// 手卷 Binding 成功响应（⑦ 单测 stun_success_response 判例同构：XORMAPPED v4，
/// 事务 ID 原样回带）。
fn t8_stun_success(txn: &[u8; 12], mapped: (std::net::Ipv4Addr, u16)) -> Vec<u8> {
    let mut m = Vec::with_capacity(32);
    m.extend_from_slice(&T8_STUN_BINDING_SUCCESS.to_be_bytes());
    m.extend_from_slice(&12u16.to_be_bytes());
    m.extend_from_slice(&T8_STUN_MAGIC.to_be_bytes());
    m.extend_from_slice(txn);
    m.extend_from_slice(&T8_STUN_ATTR_XOR_MAPPED.to_be_bytes());
    m.extend_from_slice(&8u16.to_be_bytes());
    m.push(0x00); // 保留字节
    m.push(0x01); // family = IPv4
    m.extend_from_slice(&(mapped.1 ^ (T8_STUN_MAGIC >> 16) as u16).to_be_bytes());
    m.extend_from_slice(&(u32::from(mapped.0) ^ T8_STUN_MAGIC).to_be_bytes());
    m
}

/// 本地 mock STUN（⑧ 判例同构——对称 NAT 双观测点构造件；cfg(test) 对 tests/
/// 不可见故集成侧复刻）：收 Binding 请求回带事务 ID 的 XORMAPPED 应答。
async fn t8_stun_mock(mapped: (std::net::Ipv4Addr, u16)) -> SocketAddr {
    let sock = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = sock.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buf = [0u8; 64];
        loop {
            let Ok((n, src)) = sock.recv_from(&mut buf).await else {
                return;
            };
            if n < 20 {
                continue;
            }
            let mut txn = [0u8; 12];
            txn.copy_from_slice(&buf[8..20]);
            let _ = sock.send_to(&t8_stun_success(&txn, mapped), src).await;
        }
    });
    addr
}

/// T8 具名测试（plan T8 步 1 逐字）：回环全环三段——strict 三分片 + F 回退腿 +
/// B 单向腿，strict/F 段真跑 start_send/answer_start 全链（T4-M2 指针义务）。
#[tokio::test(flavor = "multi_thread")]
async fn loop_ring_strict_fallback_and_oneway_legs() {
    // 全段共享：mock REST（spawn_ok 循环 accept——candidates/relay-usage 上报面）+
    // 内存 WS relay（start_piped 按 sid 配对——各段独立 sid 互不串管）
    let (rest_base, rest_log) = spawn_ok().await;
    let relay = FakeRelay::start_piped().await;

    // ---- 段一：strict 三分片（fail-hard 三码经真组装面 strict_cmd_error 透传） ----

    // ① udp_blocked：STUN 首包 send 失败（0.0.0.0:1 → Windows WSAEADDRNOTAVAIL，
    // ⑩ 判例同靶）。失败点 = generate_candidates STUN 探测（FPX 前，GC1 闭集内），
    // Strict 档恒 Err——connect_first_available 先行全真执行（companion 腿配对）。
    {
        let sid = t8_sid("a");
        let session = format!("sess-t8a-{sid}");
        let src = make_source(&temp_dir("t8a-src"), "t8a.bin", 13);
        let dir = t8_identity_dir("t8a", &rest_base);
        let (res, ()) = tokio::join!(
            start_send(
                Arc::new(T8Bridge::default()),
                t8_dir_of(dir.clone()),
                session.clone(),
                t8_ticket(&sid, "host"),
                vec![t8_relay_url(&relay)],
                sid.clone(),
                None,
                vec![src.to_string_lossy().into_owned()],
                temp_dir("t8a-cache"),
                true, // Strict 档（fail-hard，FR-8.8）
                false,
                vec!["0.0.0.0:1".to_string()],
            ),
            t8_companion_leg(&relay, &sid, "guest"),
        );
        let err = res.expect_err("udp_blocked must fail hard through start_send");
        assert_eq!(err.code, CODE_UDP_BLOCKED);
        assert!(err.message.contains("stun send"), "detail 载源错: {err:?}");
        assert!(
            err.message.contains(STRICT_HINT),
            "hint 并入 message: {err:?}"
        );
    }

    // ② nat_symmetric_bilateral：双 mock STUN 反射 IP 不一致（⑧ 判据同构）→
    //    race 前 fail fast；码 = FR-10.9 字面。
    {
        let sid = t8_sid("b");
        let session = format!("sess-t8b-{sid}");
        let src = make_source(&temp_dir("t8b-src"), "t8b.bin", 13);
        let dir = t8_identity_dir("t8b", &rest_base);
        let stun_a = t8_stun_mock((std::net::Ipv4Addr::new(203, 0, 113, 7), 40001)).await;
        let stun_b = t8_stun_mock((std::net::Ipv4Addr::new(203, 0, 113, 8), 40002)).await;
        let (res, ()) = tokio::join!(
            start_send(
                Arc::new(T8Bridge::default()),
                t8_dir_of(dir.clone()),
                session.clone(),
                t8_ticket(&sid, "host"),
                vec![t8_relay_url(&relay)],
                sid.clone(),
                None,
                vec![src.to_string_lossy().into_owned()],
                temp_dir("t8b-cache"),
                true,
                false,
                vec![stun_a.to_string(), stun_b.to_string()],
            ),
            t8_companion_leg(&relay, &sid, "guest"),
        );
        let err = res.expect_err("symmetric nat must fail hard through start_send");
        assert_eq!(err.code, CODE_NAT_SYMMETRIC_BILATERAL);
        assert!(
            err.message.contains("reflexive mapping mismatch"),
            "detail 载观测点不一致源错: {err:?}"
        );
    }

    // ③ punch_timeout：静默对端候选（真实绑定只吞不应，⑪ 判例同靶）→ 生产
    //    PUNCH_WINDOW 3s 竞速窗耗尽无观察源 → answer_start Strict 档 fail-hard
    //    （接收向引擎的码透传对偶证据）。
    {
        let sid = t8_sid("c");
        let session = format!("sess-t8c-{sid}");
        let dir = t8_identity_dir("t8c", &rest_base);
        let silent = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let silent_addr = silent.local_addr().unwrap();
        // 候选先推（pending 桶——引擎步③ drain 并入；rx 由引擎内部 take_rx 取）
        push_peer_candidates(&session, t8_lan_cand(silent_addr)).unwrap();
        let t0 = std::time::Instant::now();
        let (res, ()) = tokio::join!(
            answer_start(
                Arc::new(T8Bridge::default()),
                t8_dir_of(dir.clone()),
                session.clone(),
                t8_ticket(&sid, "guest"),
                vec![t8_relay_url(&relay)],
                sid.clone(),
                None,
                true, // Strict 档（fail-hard）
                false,
                Vec::new(),
                temp_dir("t8c-recv"),
            ),
            t8_companion_leg(&relay, &sid, "host"),
        );
        let err = res.expect_err("punch timeout must fail hard through answer_start");
        assert_eq!(err.code, CODE_PUNCH_TIMEOUT);
        assert!(
            t0.elapsed() < Duration::from_secs(15),
            "生产窗 3s + 装配开销必须 <15s（真窗证据），took {:?}",
            t0.elapsed()
        );
        assert!(
            t0.elapsed() >= Duration::from_secs(3),
            "生产 PUNCH_WINDOW 真窗下界（防回归跳过竞速窗仍绿），took {:?}",
            t0.elapsed()
        );
        let rec = rest_log.lock().unwrap();
        assert_eq!(
            rec.iter().filter(|r| r.path.contains(&session)).count(),
            1,
            "恰一次 candidates 上报"
        );
    }

    // ---- 段二：F 回退腿（T4-M2 指针义务——回退臂本体经真实装配路径执行） ----
    // 双引擎 Prefer 档：候选 = 不可达地址（pending 先推一份，先到引擎步③ drain 得之
    // → race 首错 Io 立即 punch_timeout；后到引擎空候选 → GET 兜底 + 等待窗耗尽同码）
    // ——两臂失败点全在 FPX write 前（fallback_eligible=true）→ Decision::Relay 句柄
    // 回交 → C8 emit（SEND/RECV 各恰一帧）→ 真 run_send/run_recv 经 relay 腿续跑。
    // T3 K3/K4 改锚留痕：①候选由静默对端改不可达地址（0.0.0.0:1 Windows 判例，
    // punch_candidates_error 同靶）——静默对端形在 guest 先 drain 时会进 K4 dial-known
    // 支，其读探针会消费回退数据流字节前缀，GC-A 同连接续跑面结构性被破（推导留痕：
    // drain 序跨引擎不定，任何 FPX 触碰都与本腿回退传输互斥）；不可达候选使双引擎
    // 失败点恒 pre-FPX，腿义不变。②K3 细分后 drainer reason=None → 帧面回落
    // direct_unavailable_relay，loser no_peers——drain 序不定，双桥 reason 断言改集合闭。
    {
        let sid = t8_sid("f");
        let session = format!("sess-t8f-{sid}");
        let src_dir = temp_dir("t8f-src");
        let cache_root = temp_dir("t8f-cache");
        let recv_root = temp_dir("t8f-recv");
        let total = 13u64; // 单分片（start_send 组装 CHUNK_SIZE=8MiB 壳层常量）
        let src = make_source(&src_dir, "t8fb.bin", total);
        let host_dir = t8_identity_dir("t8fh", &rest_base);
        let guest_dir = t8_identity_dir("t8fg", &rest_base);
        push_peer_candidates(
            &session,
            t8_lan_cand("0.0.0.0:1".parse().expect("unroutable cand addr")),
        )
        .unwrap();

        let s_bridge = T8Bridge::default();
        let r_bridge = T8Bridge::default();
        let send_task = tokio::spawn(start_send(
            Arc::new(s_bridge.clone()),
            t8_dir_of(host_dir.clone()),
            session.clone(),
            t8_ticket(&sid, "host"),
            vec![t8_relay_url(&relay)],
            sid.clone(),
            None,
            vec![src.to_string_lossy().into_owned()],
            cache_root.clone(),
            false, // Prefer 档（C2 表：!strict ∧ prefer_direct 解析产物）
            true,
            Vec::new(),
        ));
        let answer_task = tokio::spawn(answer_start(
            Arc::new(r_bridge.clone()),
            t8_dir_of(guest_dir.clone()),
            session.clone(),
            t8_ticket(&sid, "guest"),
            vec![t8_relay_url(&relay)],
            sid.clone(),
            None,
            false,
            true,
            Vec::new(),
            recv_root.clone(),
        ));
        tokio::time::timeout(GUARD, send_task)
            .await
            .expect("send task guard")
            .expect("send task join")
            .expect("start_send prefer must fall back to relay");
        tokio::time::timeout(GUARD, answer_task)
            .await
            .expect("answer task guard")
            .expect("answer task join")
            .expect("answer_start prefer must fall back to relay");

        // C8 降级叙事双帧：SEND/RECV 各恰一帧（按 payload type 过滤——桥与引擎
        // BridgeSink 共享，run 任务的 session-started 等事件同桥到达序不定），reason
        // 集合闭（T3 K3 改锚：drainer race-Io 无细分 → 回落 direct_unavailable_relay、
        // loser GET 兜底空 → no_peers；drain 序不定故 per-bridge 二选一，集合恰二值）+
        // G4 键集闭（恰 type+reason 两键，无 sid/无路径）
        let (s_reason, r_reason) = {
            let ev = s_bridge.0.lock().unwrap();
            let fb: Vec<_> = ev
                .iter()
                .filter(|(e, p)| e == SEND_EVENT && p["type"] == "direct-fallback")
                .collect();
            assert_eq!(
                fb.len(),
                1,
                "SEND 恰一帧 direct-fallback（回退臂单源 emit）: {fb:?}"
            );
            assert_eq!(
                fb[0].1.as_object().unwrap().len(),
                2,
                "G4 键集闭：恰 type+reason 两键"
            );
            (
                fb[0].1["reason"].as_str().expect("reason str").to_string(),
                {
                    let ev = r_bridge.0.lock().unwrap();
                    let fb: Vec<_> = ev
                        .iter()
                        .filter(|(e, p)| e == RECV_EVENT && p["type"] == "direct-fallback")
                        .collect();
                    assert_eq!(
                        fb.len(),
                        1,
                        "RECV 恰一帧 direct-fallback（回退臂单源 emit）: {fb:?}"
                    );
                    assert_eq!(fb[0].1.as_object().unwrap().len(), 2, "G4 键集闭");
                    fb[0].1["reason"].as_str().expect("reason str").to_string()
                },
            )
        };
        {
            let mut got = vec![s_reason, r_reason];
            got.sort();
            assert_eq!(
                got,
                vec![
                    REASON_DIRECT_UNAVAILABLE_RELAY.to_string(),
                    REASON_NO_PEERS.to_string()
                ],
                "K3 集合闭：drainer 回落变体名 + loser no_peers（drain 序不定）"
            );
        }

        // 回退数据面：真 run_send/run_recv 经 relay 腿续跑（引擎内部 spawn——终态经桥）
        let report = t8_wait_payload(&s_bridge, "send-report", GUARD).await;
        assert_eq!(report["result"], "ok", "send-report ok: {report}");
        assert_eq!(report["files"], 1);
        assert_eq!(report["chunks_confirmed"], 1);
        assert_eq!(report["bytes_confirmed"], total);
        assert_eq!(report["retransmits"], 0);
        let rr = t8_wait_payload(&r_bridge, "recv-report", GUARD).await;
        assert_eq!(rr["result"], "ok", "recv-report ok: {rr}");
        assert_eq!(rr["files_verified"], 1);
        assert_eq!(rr["bytes_total"], total);
        assert_eq!(
            std::fs::read(recv_root.join(&session).join("t8fb.bin")).unwrap(),
            expected_chunk(total, 8 * MIB, 0),
            "回退腿接收文件逐字节对公式 b[i]=i%251"
        );

        let _ = std::fs::remove_dir_all(&src_dir);
        let _ = std::fs::remove_dir_all(&cache_root);
        let _ = std::fs::remove_dir_all(&recv_root);
    }

    // ---- 段三：B 单向腿（Partial → host serve-without-confirm → Direct 全环） ----
    // 真 start_send host 引擎 + mock guest 单向形态（spawn_one_way_mock 判例同构：
    // 只发 PUNCH 不回 ACK → 引擎窗耗尽得 Partial{observed=[mock]}）；轰击目标 =
    // 引擎 punch 实绑端口（REST 日志对偶发现——引擎生产自绑无 seam，端口经候选上报
    // 通道反置消费）。FPX 经 relay 双腿（mock = guest ticket 腿）；QUIC = mock dial
    // host（remote ∈ observed 过滤放行）→ fake_receiver 全环对公式。B 成立 = 零
    // direct-fallback + send-report ok（T5 one_way 具名测试的组装面升级）。
    {
        let sid = t8_sid("w");
        let session = format!("sess-t8w-{sid}");
        let src_dir = temp_dir("t8w-src");
        let cache_root = temp_dir("t8w-cache");
        let total = 13u64;
        let src = make_source(&src_dir, "t8ow.bin", total);
        let host_dir = t8_identity_dir("t8w", &rest_base);
        let tag = demux_tag(&sid);
        // mock punch socket 先绑（轰击源 = observed 唯一合法源；PUNCH 与 QUIC dial
        // 同 socket——remote ∈ observed 断言前提，spawn_one_way_mock 判例逐字）
        let mock_sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let mock_addr = mock_sock.local_addr().unwrap();
        // 候选先推（pending 桶——引擎步③ drain 并入）
        push_peer_candidates(&session, t8_lan_cand(mock_addr)).unwrap();

        let s_bridge = T8Bridge::default();
        let engine = tokio::spawn(start_send(
            Arc::new(s_bridge.clone()),
            t8_dir_of(host_dir.clone()),
            session.clone(),
            t8_ticket(&sid, "host"),
            vec![t8_relay_url(&relay)],
            sid.clone(),
            None,
            vec![src.to_string_lossy().into_owned()],
            cache_root.clone(),
            false,
            true, // Prefer 档（T5 B 批主场景判例；Direct 成立 = 零回退）
            Vec::new(),
        ));
        // mock 的 relay 腿后连（时序判据：piped 配对 = 首腿挂起等次腿——引擎腿先入
        // pending，本腿到达即双腿 splice，E2E Noise 双向收束；先连本腿会自锁 10s
        // 握手超时——首跑实证）
        let mock_relay = connect_with_params(
            ConnectOpts {
                url: t8_relay_url(&relay),
                ticket: t8_ticket(&sid, "guest"),
                hint_mbps: None,
                resolve: None,
            },
            Params::default(),
        )
        .await
        .expect("mock relay leg must connect");
        // 引擎 punch 端口发现（REST 日志对偶）→ mock 轰击起跑
        let host_port = t8_wait_punch_port(&rest_log, &session).await;
        let host_punch: SocketAddr = format!("127.0.0.1:{host_port}").parse().unwrap();
        let shared = Arc::new(Mutex::new(RxShared::default()));
        let mock_task = {
            let shared = shared.clone();
            tokio::spawn(async move {
                // ① 单向轰击：只发 PUNCH（role 相反）不收不回 ACK；2.4s 跨 ≥4 轮
                //（500ms 轮节拍）——GC2 稳定判据余量 4×
                let bomb = mock_sock.try_clone().unwrap();
                bomb.set_nonblocking(true).unwrap();
                let bomb = tokio::net::UdpSocket::from_std(bomb).unwrap();
                let frame = encode_packet(&PunchPacket {
                    tag,
                    role: Role::Guest,
                    nonce: 1,
                });
                let t0 = std::time::Instant::now();
                while t0.elapsed() < Duration::from_millis(2400) {
                    let _ = bomb.send_to(&frame, host_punch).await;
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                drop(bomb);
                // ② FPX 互镜：读 host 帧（引擎先写序——R3-F1）→ 回 mock 帧
                let mut relay_half = mock_relay;
                let frame_len = fpx_encode(&[0u8; 32]).len();
                let mut frame = vec![0u8; frame_len];
                tokio::io::AsyncReadExt::read_exact(&mut relay_half, &mut frame)
                    .await
                    .expect("mock fpx read");
                let host_fp = fpx_decode(&frame).expect("mock fpx decode");
                let mock_id = Identity::generate().unwrap();
                tokio::io::AsyncWriteExt::write_all(
                    &mut relay_half,
                    &fpx_encode(&mock_id.fingerprint()),
                )
                .await
                .expect("mock fpx write");
                // ③ QUIC 对端动作互镜（MockAction::Dial 判例）：mock 为 client——
                // dial host punch 地址（observed 源）+ open_bi；接收面 = fake_receiver
                let ep = endpoint_from_socket(mock_sock, false, host_fp, &mock_id)
                    .expect("mock endpoint");
                let conn = tokio::time::timeout(Duration::from_secs(10), async {
                    ep.connect(host_punch, SERVER_NAME)
                        .expect("mock connect call")
                        .await
                        .expect("mock handshake")
                })
                .await
                .expect("mock dial guard");
                let qconn = accept_or_open(conn, true).await.expect("mock open_bi");
                tokio::spawn(fake_receiver(qconn, shared));
                // 连接在场保持至引擎 run_send 终局（QuicConn drop 即断——主断言前置）
                tokio::time::sleep(Duration::from_secs(20)).await;
            })
        };
        tokio::time::timeout(GUARD, engine)
            .await
            .expect("B leg engine guard")
            .expect("engine task join")
            .expect("start_send must establish Direct via one-way leg");
        // B 成立证据链：零 direct-fallback（未回退）+ send-report ok（数据面 = QUIC 直连）
        {
            let ev = s_bridge.0.lock().unwrap();
            assert!(
                !ev.iter()
                    .any(|(e, p)| e == SEND_EVENT && p["type"] == "direct-fallback"),
                "B 单向腿成立 = 零回退（Direct 确立，非 relay 兜底）"
            );
        }
        let report = t8_wait_payload(&s_bridge, "send-report", GUARD).await;
        assert_eq!(report["result"], "ok", "send-report ok: {report}");
        assert_eq!(report["chunks_confirmed"], 1);
        assert_eq!(report["bytes_confirmed"], total);
        assert_eq!(report["retransmits"], 0);
        // fake_receiver 内容对公式（b[i]=i%251）——单向腿数据完整性
        let sh = shared.lock().unwrap();
        assert_eq!(sh.chunks.len(), 1, "恰 1 分片到账");
        assert_eq!(sh.chunks[&(0, 0)], expected_chunk(total, 8 * MIB, 0));
        drop(sh);
        mock_task.abort();

        let _ = std::fs::remove_dir_all(&src_dir);
        let _ = std::fs::remove_dir_all(&cache_root);
    }
}

/// T7-M1 指针（ledger「Task T7: minor (deferred): M1」）：Confirmed 臂过滤器负向
/// 覆盖——「非 confirmed_addr 源对 Confirmed host」被拒断言。T7 的
/// accept_rejects_non_observed_source 覆盖 Partial serve 臂（observed 集过滤）；
/// Confirmed 臂（remote==confirmed_addr 单址过滤）负向由此补。prebound_punch_pair
/// 静态互知地址（plan T8 配料件），rogue 经 fp 转发完成 pin 握手先于 confirmed 源
/// dial-in（T7 oneshot 门判例同构）；GC5 防假绿：rogue 报告 handshake_done+dropped
/// 双 flag 必真——假绿形态 = rogue 静默死亡、mock 单独走通正向腿。
#[tokio::test(flavor = "multi_thread")]
async fn confirmed_host_rejects_non_confirmed_source() {
    let (base, _log) = spawn_ok().await;
    let sid = "t8-confirmed-filter"; // demux_tag 派生域（opts.sid 同源同值）
    let tag = demux_tag(sid);
    // host punch = prebound pair A（sock_override seam——地址静态互知，REST 日志对偶
    // 发现在 decide 面不需要）；pair B = confirmed 源 mock
    let (host_sock, peer_sock) = prebound_punch_pair();
    let host_addr = host_sock.local_addr().unwrap();
    let peer_addr = peer_sock.local_addr().unwrap();
    let rogue_sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let rogue_addr = rogue_sock.local_addr().unwrap();
    assert_ne!(
        rogue_addr, peer_addr,
        "测试自洽：rogue 与 confirmed 源必须异址"
    );
    let (ra, rb) = memory_relay_pair(8192);
    // host_fp 转发道：peer FPX 读得 host 指纹 → 转交 rogue（rogue 无 relay 面，
    // 唯此途得知 pin 值——非 confirmed 源完成 pin 握手的构造关键）
    let (fp_tx, fp_rx) = tokio::sync::oneshot::channel::<[u8; 32]>();
    // rogue → mock 放行门（T7 判例逐字）：rogue 握手+丢弃检查毕才放 mock dial
    //（到达序 = rogue 先进 host accept 面——「拒异源、收 confirmed 源」两半都执行）
    let (rogue_gate_tx, rogue_gate_rx) = tokio::sync::oneshot::channel::<()>();
    let (report_tx, report_rx) = tokio::sync::oneshot::channel::<(bool, bool)>();

    // confirmed 源 mock：读 host PUNCH → ACK（echo = 帧内 nonce → host 确认，
    // confirmed_addr = peer_addr）→ FPX 读 + 转发 host_fp + 回本端帧 → 等 rogue 门
    // → dial host（正向腿，remote == confirmed_addr 放行）
    let peer_task = tokio::spawn(async move {
        // ACK 回显读面（try_clone——原 socket 留给 QUIC endpoint；prflx 学习回执
        // echo 判据在 host race 侧，本端只管回）
        let echo = tokio::net::UdpSocket::from_std(peer_sock.try_clone().unwrap()).unwrap();
        let mut buf = [0u8; 64];
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let (n, src) = tokio::time::timeout_at(deadline, echo.recv_from(&mut buf))
                .await
                .expect("peer echo guard")
                .expect("peer recv");
            if let Ok(Wire::Packet(p)) = decode(&buf[..n]) {
                if p.tag == tag {
                    // ACK echo = host 的 PUNCH nonce → host race echo 判据命中
                    //（nonce ∈ (base, counter]）→ Confirmed{confirmed_addr = src}
                    let ack = encode_punch_ack(&PunchAck {
                        tag,
                        role: Role::Guest,
                        nonce: 1,
                        echo: p.nonce,
                    });
                    let _ = echo.send_to(&ack, src).await;
                    break;
                }
            }
        }
        // FPX（host 先写序——R3-F1）：读 host 帧 → 转发 host_fp 给 rogue → 回 mock 帧
        let mut relay_half = Box::into_pin(rb);
        let frame_len = fpx_encode(&[0u8; 32]).len();
        let mut frame = vec![0u8; frame_len];
        tokio::io::AsyncReadExt::read_exact(&mut relay_half, &mut frame)
            .await
            .expect("peer fpx read");
        let host_fp = fpx_decode(&frame).expect("peer fpx decode");
        let _ = fp_tx.send(host_fp);
        let peer_id = Identity::generate().unwrap();
        tokio::io::AsyncWriteExt::write_all(&mut relay_half, &fpx_encode(&peer_id.fingerprint()))
            .await
            .expect("peer fpx write");
        rogue_gate_rx.await.expect("rogue gate must open");
        let ep = endpoint_from_socket(peer_sock, false, host_fp, &peer_id).expect("peer endpoint");
        let conn = tokio::time::timeout(Duration::from_secs(5), async {
            ep.connect(host_addr, SERVER_NAME)
                .expect("peer connect call")
                .await
                .expect("peer handshake")
        })
        .await
        .expect("peer dial guard");
        let _q = accept_or_open(conn, true).await.expect("peer open_bi");
        // 连接在场保持至主断言（QuicConn drop 即断）
        tokio::time::sleep(Duration::from_secs(20)).await;
    });

    // rogue（非 confirmed 源）：等 host_fp → pin 握手 dial-in → close_reason 轮询
    //（host drop → quinn implicit_close 收敛；host 误收异源则连接存活 → 红）
    let rogue_task = tokio::spawn(async move {
        let host_fp = fp_rx.await.expect("rogue must receive host fp");
        let rogue_id = Identity::generate().unwrap();
        let ep = endpoint_from_socket(rogue_sock, false, host_fp, &rogue_id).expect("rogue ep");
        let mut handshake_done = false;
        let mut dropped = false;
        let connecting = ep
            .connect(host_addr, SERVER_NAME)
            .expect("rogue connect call");
        // single_match 惯用形（clippy 机械改写，语义冻结）：握手失败/超时 flag 保 false 兜假绿
        if let Ok(Ok(conn)) = tokio::time::timeout(Duration::from_secs(3), connecting).await {
            handshake_done = true;
            for _ in 0..40 {
                if conn.close_reason().is_some() {
                    dropped = true;
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        // 报告先行（主断言面消费）、放行门后至（mock 随后 dial 补正向腿）
        let _ = report_tx.send((handshake_done, dropped));
        let _ = rogue_gate_tx.send(());
    });

    // host 引擎（Confirmed 臂）：race 真窗 3s（首包回环即确认，窗宽只影响失败路径
    // ——loop 判例同口径）；peer 候选 = confirmed 源地址
    let opts = StrictOpts {
        session_id: "sess-t8-conf".to_string(),
        sid: sid.to_string(),
        role: Role::Host,
        base_url: base,
        device_token: "tok-t8-conf".to_string(),
        stun_servers: Vec::new(),
        probe_port: None, // decide 面无产品应答器（C10 缺席语义）
    };
    let rx = take_rx("sess-t8-conf");
    push_peer_candidates("sess-t8-conf", t8_lan_cand(peer_addr)).unwrap();
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let out = tokio::time::timeout(
        Duration::from_secs(20),
        decide_connect_with_sock(
            true,
            true, // Prefer 档（B 批主场景判例；本测焦点 = Direct 产物的 accept 过滤）
            Box::into_pin(ra),
            opts,
            rx,
            Duration::from_secs(3),
            &http,
            Some(host_sock),
        ),
    )
    .await
    .expect("confirmed filter test must not hang")
    .expect("confirmed source must establish Decision::Direct despite rogue dial-in");
    // GC5 防假绿：rogue 两 flag 必须双真——假绿形态 = rogue 静默死亡、mock 单独
    // 走通正向腿（host accept 面从未被异源叩过，Confirmed 过滤零命中）
    let (handshake_done, dropped) = report_rx
        .await
        .expect("rogue report must arrive (task alive)");
    assert!(
        handshake_done,
        "rogue 必须完成过与 host 的 pin 握手（异源叩门未发生 = 过滤零命中 = 假绿）"
    );
    assert!(
        dropped,
        "非 confirmed_addr 源连接必须被 host 丢弃（close_reason 收敛——误收即红）"
    );
    // 裁定 4 断言面同构：非 confirmed 源不进 Direct 产物——remote = confirmed 源
    let Decision::Direct(qconn, _, _) = out else {
        panic!("confirmed source must yield Decision::Direct（rogue 被拒后正向腿成立）");
    };
    assert_eq!(
        qconn.connection().remote_address(),
        peer_addr,
        "Direct 产物 remote = confirmed_addr 源；rogue（非 confirmed 源）必须被拒于 accept 面"
    );
    peer_task.abort();
    rogue_task.abort();
}

// ---------- T1 观测面（lan-path-observability 批 T1；K4/K5 三臂帧契约） ----------

/// K4 七键闭集断言（GC1）：path-established 帧恰 type/path/outcome/punch_ms/fpx_ms/
/// punch_timeouts/reason 七键，禁增键。
fn t1_assert_frame_keys(v: &serde_json::Value) {
    let obj = v.as_object().expect("payload object");
    assert_eq!(obj.len(), 7, "GC1 七键闭集（禁增键）: {v}");
    for k in [
        "type",
        "path",
        "outcome",
        "punch_ms",
        "fpx_ms",
        "punch_timeouts",
        "reason",
    ] {
        assert!(obj.contains_key(k), "缺键 {k}: {v}");
    }
    assert_eq!(v["type"], "path-established");
}

/// 桥上恰一帧 path-established 并返回载荷（恰一性 = Review Focus 2 断言面）。
fn t1_only_path_frame(bridge: &T8Bridge, event: &str, ctx: &str) -> serde_json::Value {
    let ev = bridge.0.lock().unwrap();
    let frames: Vec<_> = ev
        .iter()
        .filter(|(e, p)| e == event && p["type"] == "path-established")
        .collect();
    assert_eq!(frames.len(), 1, "{ctx} 恰一帧 path-established: {frames:?}");
    frames[0].1.clone()
}

/// K4 direct 形逐字段断言：punch_ms/fpx_ms 数值在场（Some → JSON 数值）、reason null。
fn t1_assert_direct_frame(v: &serde_json::Value, want_outcome: &str, ctx: &str) {
    t1_assert_frame_keys(v);
    assert_eq!(v["path"], "direct", "{ctx}");
    assert_eq!(v["outcome"], want_outcome, "{ctx}");
    assert!(
        v["punch_ms"].is_number(),
        "{ctx} direct 必带 punch_ms 数值: {v}"
    );
    assert!(
        v["fpx_ms"].is_number(),
        "{ctx} direct 必带 fpx_ms 数值: {v}"
    );
    assert!(v["punch_timeouts"].is_number(), "{ctx} 计数数值在场: {v}");
    assert!(v["reason"].is_null(), "{ctx} direct reason 必 null: {v}");
}

/// K4 relay 形逐字段断言：metrics 双 null；reason 按臂形核对——空表=null（直通中继
/// 臂），非空表=集合闭成员（T3 K3 细分后回退触发出口可携细分值，per-bridge 取值以
/// 集合闭钉值域）。
fn t1_assert_relay_frame(v: &serde_json::Value, want_reasons: &[&str], ctx: &str) {
    t1_assert_frame_keys(v);
    assert_eq!(v["path"], "relay", "{ctx}");
    assert_eq!(v["outcome"], "none", "{ctx}");
    assert!(v["punch_ms"].is_null(), "{ctx} relay punch_ms 必 null: {v}");
    assert!(v["fpx_ms"].is_null(), "{ctx} relay fpx_ms 必 null: {v}");
    assert!(v["punch_timeouts"].is_number(), "{ctx} 计数数值在场: {v}");
    if want_reasons.is_empty() {
        assert!(v["reason"].is_null(), "{ctx} reason 必 null: {v}");
    } else {
        let got = v["reason"].as_str().expect("reason str");
        assert!(
            want_reasons.contains(&got),
            "{ctx} reason ∈ 集合闭 {want_reasons:?}: {v}"
        );
    }
}

/// 五腿一体（plan T1 步 8 逐字）：①单向建链（Partial）→ direct/partial 帧；②机会式
/// 回退（Prefer 双引擎）→ relay/direct_unavailable_relay 帧（SEND/RECV 各一）；③
/// 直通中继（RelayOnly）→ relay/reason=null 帧；④strict 三分类错误（udp_blocked/
/// nat_symmetric_bilateral/punch_timeout）→ 零帧负向；⑤Confirmed 成功腿（prebound
/// 思路的 REST 端口发现变体：mock ACK 回显 → 确认收场）→ direct/confirmed 帧。
/// 全部帧字段逐一对 K4 断言（GC1 七键闭集）。共享 FakeRelay 按 sid 配对（t8 判例）。
#[tokio::test(flavor = "multi_thread")]
async fn path_established_frames_all_arms() {
    let (rest_base, rest_log) = spawn_ok().await;
    let relay = FakeRelay::start_piped().await;

    // ---- 腿①：单向建链（Partial，前批 B 任务形 = T8 段三同构） ----
    {
        let sid = t8_sid("p1");
        let session = format!("sess-t1a-{sid}");
        let src_dir = temp_dir("t1a-src");
        let cache_root = temp_dir("t1a-cache");
        let total = 13u64;
        let src = make_source(&src_dir, "t1a.bin", total);
        let host_dir = t8_identity_dir("t1a", &rest_base);
        let tag = demux_tag(&sid);
        // mock punch socket 先绑（轰击源 = observed 唯一源；PUNCH 与 QUIC dial 同 socket）
        let mock_sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let mock_addr = mock_sock.local_addr().unwrap();
        push_peer_candidates(&session, t8_lan_cand(mock_addr)).unwrap();

        let s_bridge = T8Bridge::default();
        let engine = tokio::spawn(start_send(
            Arc::new(s_bridge.clone()),
            t8_dir_of(host_dir.clone()),
            session.clone(),
            t8_ticket(&sid, "host"),
            vec![t8_relay_url(&relay)],
            sid.clone(),
            None,
            vec![src.to_string_lossy().into_owned()],
            cache_root.clone(),
            false,
            true, // Prefer 档（B 任务形主场景）
            Vec::new(),
        ));
        // mock relay 腿后连（piped 配对时序判例：先连会自锁 10s 握手超时——T8 实证）
        let mock_relay = connect_with_params(
            ConnectOpts {
                url: t8_relay_url(&relay),
                ticket: t8_ticket(&sid, "guest"),
                hint_mbps: None,
                resolve: None,
            },
            Params::default(),
        )
        .await
        .expect("mock relay leg must connect");
        let host_port = t8_wait_punch_port(&rest_log, &session).await;
        let host_punch: SocketAddr = format!("127.0.0.1:{host_port}").parse().unwrap();
        let shared = Arc::new(Mutex::new(RxShared::default()));
        let mock_task = {
            let shared = shared.clone();
            tokio::spawn(async move {
                // ① 单向轰击：只发 PUNCH 不回 ACK（2.4s 跨 ≥4 轮——T8 判例逐字）
                let bomb = mock_sock.try_clone().unwrap();
                bomb.set_nonblocking(true).unwrap();
                let bomb = tokio::net::UdpSocket::from_std(bomb).unwrap();
                let frame = encode_packet(&PunchPacket {
                    tag,
                    role: Role::Guest,
                    nonce: 1,
                });
                let t0 = std::time::Instant::now();
                while t0.elapsed() < Duration::from_millis(2400) {
                    let _ = bomb.send_to(&frame, host_punch).await;
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                drop(bomb);
                // ② FPX 互镜（引擎先写序）③ QUIC dial + fake_receiver 全环
                let mut relay_half = mock_relay;
                let frame_len = fpx_encode(&[0u8; 32]).len();
                let mut frame = vec![0u8; frame_len];
                tokio::io::AsyncReadExt::read_exact(&mut relay_half, &mut frame)
                    .await
                    .expect("mock fpx read");
                let host_fp = fpx_decode(&frame).expect("mock fpx decode");
                let mock_id = Identity::generate().unwrap();
                tokio::io::AsyncWriteExt::write_all(
                    &mut relay_half,
                    &fpx_encode(&mock_id.fingerprint()),
                )
                .await
                .expect("mock fpx write");
                let ep = endpoint_from_socket(mock_sock, false, host_fp, &mock_id)
                    .expect("mock endpoint");
                let conn = tokio::time::timeout(Duration::from_secs(10), async {
                    ep.connect(host_punch, SERVER_NAME)
                        .expect("mock connect call")
                        .await
                        .expect("mock handshake")
                })
                .await
                .expect("mock dial guard");
                let qconn = accept_or_open(conn, true).await.expect("mock open_bi");
                tokio::spawn(fake_receiver(qconn, shared));
                tokio::time::sleep(Duration::from_secs(20)).await;
            })
        };
        tokio::time::timeout(GUARD, engine)
            .await
            .expect("leg1 engine guard")
            .expect("engine task join")
            .expect("start_send must establish Direct via one-way leg");
        // 恰一帧 direct/partial + K4 逐字段（metrics 数值在场）
        let frame = t1_only_path_frame(&s_bridge, SEND_EVENT, "腿①单向建链");
        t1_assert_direct_frame(&frame, "partial", "腿①");
        let report = t8_wait_payload(&s_bridge, "send-report", GUARD).await;
        assert_eq!(report["result"], "ok", "腿① send-report ok: {report}");
        mock_task.abort();

        let _ = std::fs::remove_dir_all(&src_dir);
        let _ = std::fs::remove_dir_all(&cache_root);
    }

    // ---- 腿②：机会式回退（Prefer 双引擎，T8 段二同构）→ 双桥各一帧 relay 帧 ----
    {
        let sid = t8_sid("p2");
        let session = format!("sess-t1b-{sid}");
        let src_dir = temp_dir("t1b-src");
        let cache_root = temp_dir("t1b-cache");
        let recv_root = temp_dir("t1b-recv");
        let total = 13u64;
        let src = make_source(&src_dir, "t1b.bin", total);
        let host_dir = t8_identity_dir("t1bh", &rest_base);
        let guest_dir = t8_identity_dir("t1bg", &rest_base);
        // T3 K3/K4 改锚留痕（F 腿同款推导）：候选改不可达地址——静默对端形在 guest 先
        // drain 时会进 K4 dial-known 支，读探针消费回退数据流前缀破 GC-A 续跑面；
        // 不可达候选使双引擎失败点恒 pre-FPX（race 首错 Io / no_peers），腿义不变
        push_peer_candidates(
            &session,
            t8_lan_cand("0.0.0.0:1".parse().expect("unroutable cand addr")),
        )
        .unwrap();

        let s_bridge = T8Bridge::default();
        let r_bridge = T8Bridge::default();
        let send_task = tokio::spawn(start_send(
            Arc::new(s_bridge.clone()),
            t8_dir_of(host_dir.clone()),
            session.clone(),
            t8_ticket(&sid, "host"),
            vec![t8_relay_url(&relay)],
            sid.clone(),
            None,
            vec![src.to_string_lossy().into_owned()],
            cache_root.clone(),
            false,
            true,
            Vec::new(),
        ));
        let answer_task = tokio::spawn(answer_start(
            Arc::new(r_bridge.clone()),
            t8_dir_of(guest_dir.clone()),
            session.clone(),
            t8_ticket(&sid, "guest"),
            vec![t8_relay_url(&relay)],
            sid.clone(),
            None,
            false,
            true,
            Vec::new(),
            recv_root.clone(),
        ));
        tokio::time::timeout(GUARD, send_task)
            .await
            .expect("leg2 send guard")
            .expect("send join")
            .expect("start_send prefer must fall back");
        tokio::time::timeout(GUARD, answer_task)
            .await
            .expect("leg2 answer guard")
            .expect("answer join")
            .expect("answer_start prefer must fall back");
        // 双桥各恰一帧 relay（K4 relay 形逐字段）；reason 集合闭（T3 K3 改锚：
        // drainer race-Io 无细分 → 回落 direct_unavailable_relay、loser no_peers，
        // drain 序不定故 per-bridge 二选一）
        let s_frame = t1_only_path_frame(&s_bridge, SEND_EVENT, "腿②SEND");
        t1_assert_relay_frame(
            &s_frame,
            &[REASON_DIRECT_UNAVAILABLE_RELAY, REASON_NO_PEERS],
            "腿②SEND",
        );
        let r_frame = t1_only_path_frame(&r_bridge, RECV_EVENT, "腿②RECV");
        t1_assert_relay_frame(
            &r_frame,
            &[REASON_DIRECT_UNAVAILABLE_RELAY, REASON_NO_PEERS],
            "腿②RECV",
        );
        // 回退数据面续跑证（relay 腿真跑）
        let report = t8_wait_payload(&s_bridge, "send-report", GUARD).await;
        assert_eq!(report["result"], "ok", "腿② send-report ok: {report}");
        let rr = t8_wait_payload(&r_bridge, "recv-report", GUARD).await;
        assert_eq!(rr["result"], "ok", "腿② recv-report ok: {rr}");

        let _ = std::fs::remove_dir_all(&src_dir);
        let _ = std::fs::remove_dir_all(&cache_root);
        let _ = std::fs::remove_dir_all(&recv_root);
    }

    // ---- 腿③：直通中继（RelayOnly）→ 双桥各一帧 relay/reason=null ----
    {
        let sid = t8_sid("p3");
        let session = format!("sess-t1c-{sid}");
        let src_dir = temp_dir("t1c-src");
        let cache_root = temp_dir("t1c-cache");
        let recv_root = temp_dir("t1c-recv");
        let total = 13u64;
        let src = make_source(&src_dir, "t1c.bin", total);
        let host_dir = t8_identity_dir("t1ch", &rest_base);
        let guest_dir = t8_identity_dir("t1cg", &rest_base);

        let s_bridge = T8Bridge::default();
        let r_bridge = T8Bridge::default();
        let send_task = tokio::spawn(start_send(
            Arc::new(s_bridge.clone()),
            t8_dir_of(host_dir.clone()),
            session.clone(),
            t8_ticket(&sid, "host"),
            vec![t8_relay_url(&relay)],
            sid.clone(),
            None,
            vec![src.to_string_lossy().into_owned()],
            cache_root.clone(),
            false,
            false, // RelayOnly 档（C2 表：双 false）
            Vec::new(),
        ));
        let answer_task = tokio::spawn(answer_start(
            Arc::new(r_bridge.clone()),
            t8_dir_of(guest_dir.clone()),
            session.clone(),
            t8_ticket(&sid, "guest"),
            vec![t8_relay_url(&relay)],
            sid.clone(),
            None,
            false,
            false,
            Vec::new(),
            recv_root.clone(),
        ));
        tokio::time::timeout(GUARD, send_task)
            .await
            .expect("leg3 send guard")
            .expect("send join")
            .expect("start_send relayonly must succeed");
        tokio::time::timeout(GUARD, answer_task)
            .await
            .expect("leg3 answer guard")
            .expect("answer join")
            .expect("answer_start relayonly must succeed");
        let s_frame = t1_only_path_frame(&s_bridge, SEND_EVENT, "腿③SEND");
        t1_assert_relay_frame(&s_frame, &[], "腿③SEND");
        let r_frame = t1_only_path_frame(&r_bridge, RECV_EVENT, "腿③RECV");
        t1_assert_relay_frame(&r_frame, &[], "腿③RECV");
        let report = t8_wait_payload(&s_bridge, "send-report", GUARD).await;
        assert_eq!(report["result"], "ok", "腿③ send-report ok: {report}");

        let _ = std::fs::remove_dir_all(&src_dir);
        let _ = std::fs::remove_dir_all(&cache_root);
        let _ = std::fs::remove_dir_all(&recv_root);
    }

    // ---- 腿④：strict 三分类错误 → 零帧负向（错误路径不产 path-established） ----
    {
        // ④a udp_blocked（T8 段一 ① 同构）
        {
            let sid = t8_sid("p4a");
            let session = format!("sess-t1d-{sid}");
            let src = make_source(&temp_dir("t1da-src"), "t1da.bin", 13);
            let dir = t8_identity_dir("t1da", &rest_base);
            let bridge = T8Bridge::default();
            let (res, ()) = tokio::join!(
                start_send(
                    Arc::new(bridge.clone()),
                    t8_dir_of(dir.clone()),
                    session,
                    t8_ticket(&sid, "host"),
                    vec![t8_relay_url(&relay)],
                    sid.clone(),
                    None,
                    vec![src.to_string_lossy().into_owned()],
                    temp_dir("t1da-cache"),
                    true,
                    false,
                    vec!["0.0.0.0:1".to_string()],
                ),
                t8_companion_leg(&relay, &sid, "guest"),
            );
            let err = res.expect_err("udp_blocked must fail hard");
            assert_eq!(err.code, CODE_UDP_BLOCKED);
            let ev = bridge.0.lock().unwrap();
            assert!(
                !ev.iter().any(|(_, p)| p["type"] == "path-established"),
                "腿④a 错误路径零 path-established 帧: {ev:?}"
            );
        }
        // ④b nat_symmetric_bilateral（双 mock STUN 反射 IP 不一致，T8 段一 ② 同构）
        {
            let sid = t8_sid("p4b");
            let session = format!("sess-t1d-{sid}");
            let src = make_source(&temp_dir("t1db-src"), "t1db.bin", 13);
            let dir = t8_identity_dir("t1db", &rest_base);
            let stun_a = t8_stun_mock((std::net::Ipv4Addr::new(203, 0, 113, 7), 40001)).await;
            let stun_b = t8_stun_mock((std::net::Ipv4Addr::new(203, 0, 113, 8), 40002)).await;
            let bridge = T8Bridge::default();
            let (res, ()) = tokio::join!(
                start_send(
                    Arc::new(bridge.clone()),
                    t8_dir_of(dir.clone()),
                    session,
                    t8_ticket(&sid, "host"),
                    vec![t8_relay_url(&relay)],
                    sid.clone(),
                    None,
                    vec![src.to_string_lossy().into_owned()],
                    temp_dir("t1db-cache"),
                    true,
                    false,
                    vec![stun_a.to_string(), stun_b.to_string()],
                ),
                t8_companion_leg(&relay, &sid, "guest"),
            );
            let err = res.expect_err("symmetric nat must fail hard");
            assert_eq!(err.code, CODE_NAT_SYMMETRIC_BILATERAL);
            let ev = bridge.0.lock().unwrap();
            assert!(
                !ev.iter().any(|(_, p)| p["type"] == "path-established"),
                "腿④b 错误路径零 path-established 帧: {ev:?}"
            );
        }
        // ④c punch_timeout（静默对端候选，接收向引擎，T8 段一 ③ 同构）
        {
            let sid = t8_sid("p4c");
            let session = format!("sess-t1d-{sid}");
            let dir = t8_identity_dir("t1dc", &rest_base);
            let silent = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
            let silent_addr = silent.local_addr().unwrap();
            push_peer_candidates(&session, t8_lan_cand(silent_addr)).unwrap();
            let bridge = T8Bridge::default();
            let (res, ()) = tokio::join!(
                answer_start(
                    Arc::new(bridge.clone()),
                    t8_dir_of(dir.clone()),
                    session,
                    t8_ticket(&sid, "guest"),
                    vec![t8_relay_url(&relay)],
                    sid.clone(),
                    None,
                    true,
                    false,
                    Vec::new(),
                    temp_dir("t1dc-recv"),
                ),
                t8_companion_leg(&relay, &sid, "host"),
            );
            let err = res.expect_err("punch timeout must fail hard");
            assert_eq!(err.code, CODE_PUNCH_TIMEOUT);
            let ev = bridge.0.lock().unwrap();
            assert!(
                !ev.iter().any(|(_, p)| p["type"] == "path-established"),
                "腿④c 错误路径零 path-established 帧: {ev:?}"
            );
        }
    }

    // ---- 腿⑤：Confirmed 成功腿（mock ACK 回显 → race 确认收场）→ direct/confirmed ----
    {
        let sid = t8_sid("p5");
        let session = format!("sess-t1e-{sid}");
        let src_dir = temp_dir("t1e-src");
        let cache_root = temp_dir("t1e-cache");
        let total = 13u64;
        let src = make_source(&src_dir, "t1e.bin", total);
        let host_dir = t8_identity_dir("t1e", &rest_base);
        let tag = demux_tag(&sid);
        let mock_sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let mock_addr = mock_sock.local_addr().unwrap();
        push_peer_candidates(&session, t8_lan_cand(mock_addr)).unwrap();

        let s_bridge = T8Bridge::default();
        let engine = tokio::spawn(start_send(
            Arc::new(s_bridge.clone()),
            t8_dir_of(host_dir.clone()),
            session.clone(),
            t8_ticket(&sid, "host"),
            vec![t8_relay_url(&relay)],
            sid.clone(),
            None,
            vec![src.to_string_lossy().into_owned()],
            cache_root.clone(),
            true,
            false, // Strict 档（confirmed_host 判例的成功腿形态；fail-hard 无碍——必成功）
            Vec::new(),
        ));
        let mock_relay = connect_with_params(
            ConnectOpts {
                url: t8_relay_url(&relay),
                ticket: t8_ticket(&sid, "guest"),
                hint_mbps: None,
                resolve: None,
            },
            Params::default(),
        )
        .await
        .expect("mock relay leg must connect");
        let host_port = t8_wait_punch_port(&rest_log, &session).await;
        let host_punch: SocketAddr = format!("127.0.0.1:{host_port}").parse().unwrap();
        let shared = Arc::new(Mutex::new(RxShared::default()));
        let mock_task = {
            let shared = shared.clone();
            tokio::spawn(async move {
                // ⓪ ACK 回显（confirmed_host 判例同构）：PUNCH → ACK echo = host nonce
                // → host race Confirmed{confirmed_addr = mock 源}
                let echo = tokio::net::UdpSocket::from_std(mock_sock.try_clone().unwrap()).unwrap();
                let mut buf = [0u8; 64];
                let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
                loop {
                    let (n, src) = tokio::time::timeout_at(deadline, echo.recv_from(&mut buf))
                        .await
                        .expect("mock echo guard")
                        .expect("mock recv");
                    if let Ok(Wire::Packet(p)) = decode(&buf[..n]) {
                        if p.tag == tag {
                            let ack = encode_punch_ack(&PunchAck {
                                tag,
                                role: Role::Guest,
                                nonce: 1,
                                echo: p.nonce,
                            });
                            let _ = echo.send_to(&ack, src).await;
                            break;
                        }
                    }
                }
                // ① FPX 互镜（引擎先写序）② QUIC dial confirmed 源 + fake_receiver
                let mut relay_half = mock_relay;
                let frame_len = fpx_encode(&[0u8; 32]).len();
                let mut frame = vec![0u8; frame_len];
                tokio::io::AsyncReadExt::read_exact(&mut relay_half, &mut frame)
                    .await
                    .expect("mock fpx read");
                let host_fp = fpx_decode(&frame).expect("mock fpx decode");
                let mock_id = Identity::generate().unwrap();
                tokio::io::AsyncWriteExt::write_all(
                    &mut relay_half,
                    &fpx_encode(&mock_id.fingerprint()),
                )
                .await
                .expect("mock fpx write");
                let ep = endpoint_from_socket(mock_sock, false, host_fp, &mock_id)
                    .expect("mock endpoint");
                let conn = tokio::time::timeout(Duration::from_secs(10), async {
                    ep.connect(host_punch, SERVER_NAME)
                        .expect("mock connect call")
                        .await
                        .expect("mock handshake")
                })
                .await
                .expect("mock dial guard");
                let qconn = accept_or_open(conn, true).await.expect("mock open_bi");
                tokio::spawn(fake_receiver(qconn, shared));
                tokio::time::sleep(Duration::from_secs(20)).await;
            })
        };
        tokio::time::timeout(GUARD, engine)
            .await
            .expect("leg5 engine guard")
            .expect("engine task join")
            .expect("start_send must establish Direct via confirmed source");
        let frame = t1_only_path_frame(&s_bridge, SEND_EVENT, "腿⑤Confirmed");
        t1_assert_direct_frame(&frame, "confirmed", "腿⑤");
        let report = t8_wait_payload(&s_bridge, "send-report", GUARD).await;
        assert_eq!(report["result"], "ok", "腿⑤ send-report ok: {report}");
        mock_task.abort();

        let _ = std::fs::remove_dir_all(&src_dir);
        let _ = std::fs::remove_dir_all(&cache_root);
    }
}

/// F3（Ruling-7）：zero_observed 引擎级帧面闭环——host 侧 prefer + 静默候选 →
/// race 生产窗 3s 耗尽 Timeout（host 不进 dial-known=无 F1 风险面，单引擎 drain
/// 序确定）→ 回退 → SEND 桥 direct-fallback 帧与 path-established relay 帧 reason
/// 恒 zero_observed（decide 层/payload 层各自单测之外的组装链覆盖——错误结构细分
/// 值与帧面装配的引擎级一致性）。
#[tokio::test(flavor = "multi_thread")]
async fn prefer_fallback_reason_zero_observed_frames() {
    let (rest_base, _rest_log) = spawn_ok().await;
    let relay = FakeRelay::start_piped().await;
    let sid = t8_sid("z1");
    let session = format!("sess-t3z-{sid}");
    let src_dir = temp_dir("t3z-src");
    let cache_root = temp_dir("t3z-cache");
    let src = make_source(&src_dir, "t3z.bin", 13);
    let host_dir = t8_identity_dir("t3z", &rest_base);
    // 静默候选（真实绑定只吞不应，t8 段二判例同款——race 必 Timeout 非 Io）
    let silent = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let silent_addr = silent.local_addr().unwrap();
    push_peer_candidates(&session, t8_lan_cand(silent_addr)).unwrap();
    let s_bridge = T8Bridge::default();
    let engine = tokio::spawn(start_send(
        Arc::new(s_bridge.clone()),
        t8_dir_of(host_dir.clone()),
        session,
        t8_ticket(&sid, "host"),
        vec![t8_relay_url(&relay)],
        sid.clone(),
        None,
        vec![src.to_string_lossy().into_owned()],
        cache_root.clone(),
        false, // Prefer 档（回退主场景）
        true,
        Vec::new(),
    ));
    // companion 腿并发（piped FakeRelay 配对前置——首腿挂起等次腿，t8 判例；腿即
    // 弃零消费，失败构造点全在 race 面）
    let (fb, ()) = tokio::join!(
        async { t8_wait_payload(&s_bridge, "direct-fallback", GUARD).await },
        t8_companion_leg(&relay, &sid, "guest"),
    );
    assert_eq!(
        fb["reason"], REASON_ZERO_OBSERVED,
        "host Timeout 细分随 C8 帧直穿: {fb}"
    );
    let frame = t1_only_path_frame(&s_bridge, SEND_EVENT, "F3");
    t1_assert_relay_frame(&frame, &[REASON_ZERO_OBSERVED], "F3");
    // 帧面已闭环；run_send 位图等待无对端可收——abort 收束（断言先于终态）
    engine.abort();
    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&cache_root);
}

// ---------- T4 回环 harness 三仿真腿（K7；批 2026-10-18-nat-traversal-two-way） ----------
//
// 两新腿经 aerofold_ui_lib::testutil 单源消费仿真件（K7 迁移单源化：mock IGD 应答器
// +单向丢包仿真居 core/src/testutil.rs 恰一份，本 harness 与 core 单测同源）。

/// K7 腿 oneway_loss_dial_known：方向性 drop 注入（A→B 丢——mock 对本端方向零 PUNCH
/// 发送；B→A 通——回环实通）下 guest race 窗耗尽 Timeout（零观测）→ FPX 读探针 →
/// 拨 known 候选成链 → Decision::Direct 且 remote = known 候选（T3 核心单测
/// dial_known_oneway_loss 的组装面对偶——decide_connect_with_sock 公开面执行同一条
/// 七步代码；mock 不带 pin 面，remote∈known 即等价证据，T5 RF1 同口径）。
#[tokio::test(flavor = "multi_thread")]
async fn oneway_loss_dial_known() {
    let (base, _log) = spawn_ok().await;
    let session = "sess-t4-oneway";
    let sid = "t4-oneway-dial-known"; // demux_tag 派生域（opts.sid 与 mock tag 同源）
    let tag = demux_tag(sid);
    let guest_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("guest punch bind");
    let guest_addr = guest_sock.local_addr().expect("guest addr");
    let opts = StrictOpts {
        session_id: session.to_string(),
        sid: sid.to_string(),
        role: Role::Guest,
        base_url: base.clone(),
        device_token: "tok-t4-oneway".to_string(),
        stun_servers: Vec::new(), // 回环 lan-only（loop 全环判例同款）
        probe_port: None,         // decide 面无产品应答器（C10 缺席语义）
    };
    let (ra, rb) = memory_relay_pair(8192);
    // 单向丢包仿真（testutil 单源）：bombard=ZERO = host→guest 方向 drop 注入 +
    // 写先 FPX + Serve（dial-known 接受端）——core 单测 dial_known_oneway_loss 同款
    let mock_addr = spawn_one_way_mock(
        tag,
        Role::Host,
        guest_addr,
        Duration::ZERO,
        Box::into_pin(rb),
        MockAction::ServeDialKnown,
    );
    let rx = take_rx(session);
    push_peer_candidates(session, t8_lan_cand(mock_addr)).expect("push must succeed");
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let out = tokio::time::timeout(
        GUARD,
        decide_connect_with_sock(
            true,
            true, // Prefer 档（K4 主场景，core 单测同款）
            Box::into_pin(ra),
            opts,
            rx,
            Duration::from_millis(1500), // race 窗毫秒级注入（T5 判例同款）→ 必 Timeout
            &http,
            Some(guest_sock),
        ),
    )
    .await
    .expect("dial-known must not hang")
    .expect("dial-known must establish Decision::Direct");
    let Decision::Direct(qconn, info, _) = out else {
        panic!("dial-known must yield Decision::Direct（RF1：非 Relay）");
    };
    // 成链证据：remote = known 候选（mock 源）+ outcome = confirmed（握手即双向实通）
    assert_eq!(
        qconn.connection().remote_address(),
        mock_addr,
        "dial-known 对端 = known 候选（remote∈known 为等价证据）"
    );
    assert_eq!(info.outcome, "confirmed", "握手完成 = confirmed 观测口径");
}

/// K7 腿 no_peers_get_fallback_empty：候选缺席腿——pending 空 + 通道存量空（零推送）
/// + GET 兜底空（spawn_ok 恒回 {} → CandidatesResponse 形状拒 → 空 Vec 机会式兜底）
/// → 等待窗耗尽 → Prefer 档 Decision::Relay 且 reason 槽 = no_peers（K3 出口一；
/// core 单测 reason_no_peers 的 decide 层对偶——run_strict pub(crate) 对集成测试不可
/// 见，Prefer 回交臂的 reason 槽即同一出口的公开断言面）。
#[tokio::test(flavor = "multi_thread")]
async fn no_peers_get_fallback_empty() {
    let (base, _log) = spawn_ok().await;
    let session = "sess-t4-nopeers";
    let opts = StrictOpts {
        session_id: session.to_string(),
        sid: SID.to_string(),
        role: Role::Guest,
        base_url: base,
        device_token: "tok-t4-nopeers".to_string(),
        stun_servers: Vec::new(),
        probe_port: None,
    };
    let rx = take_rx(session); // 持 rx（零推送 = 通道存量空）
    let (ra, _rb) = memory_relay_pair(8192);
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let out = tokio::time::timeout(
        GUARD,
        decide_connect(
            true,
            true, // Prefer 档（GC1 闭集内失败句柄回交——no_peers 在 FPX write 前）
            Box::into_pin(ra),
            opts,
            rx,
            Duration::from_millis(200), // 等待窗毫秒级注入（core 单测同款）
            &http,
        ),
    )
    .await
    .expect("no_peers fallback must not hang")
    .expect("prefer fallback must be Ok");
    let Decision::Relay(_handle, reason) = out else {
        panic!("no_peers must yield Decision::Relay（Prefer 档 GC1 闭集内回交）");
    };
    assert_eq!(
        reason,
        Some(REASON_NO_PEERS),
        "候选/兜底全空细分 = no_peers（K3 值域）"
    );
}
