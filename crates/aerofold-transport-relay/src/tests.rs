//! T7 具名用例（plan ≥8 门槛，实际 10）。全部走 fake relay 内存件 + crate 内部
//! `connect_relay`（取回具体 `RelayConn` 以断言精确 `TransportError`）。

use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use tokio::io::{AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio_tungstenite::client_async_tls_with_config;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use aerofold_send::{
    EventSink, MirrorCache, SendConfig, SendError, SendEvent, SendReport, build_manifest, run_send,
};
use aerofold_transport::{ConnectOpts, TransportConn, TransportError};
use aerofold_wire::{CloseCode, decode_credit};

use crate::conn::{MAX_NOISE_SEGMENT, RelayConn};
use crate::connect::{Params, connect_relay};
use crate::fake_relay::{
    FIRST_GRANT_2MIB, FakeRelay, HandshakeBehavior, LegScript, MIB, PeerAction,
};
use crate::reattach::{Decision, reattach};

const SID: &str = "0123456789abcdef0123456789abcdef";
/// §3.6 首秒上界（R1-RA18 口径）：初始水位 750,000 + 首秒注入 812,500，界值留 2.4% 余量
const FIRST_SECOND_BOUND: usize = 1_600_000;

/// 与 T2 relayticket 冻结 claims 形态同构的最小 JWT（客户端/假中继都只解 payload，不验签）
fn fake_ticket(role: &str) -> String {
    let payload = format!(
        r#"{{"v":1,"sid":"{SID}","role":"{role}","fp":"fp","iat":1,"exp":9999999999,"jti":"j","max_attach":16}}"#
    );
    format!(
        "{}.{}.sig",
        URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#),
        URL_SAFE_NO_PAD.encode(payload)
    )
}

fn opts_for(relay: &FakeRelay, ticket: &str) -> ConnectOpts {
    ConnectOpts {
        url: relay.url_with_ticket(ticket),
        ticket: ticket.to_string(),
        hint_mbps: None,
        resolve: None,
    }
}

/// 轮询取终错（终错由任务组异步落槽）
async fn wait_for_error(conn: &mut RelayConn, budget: Duration) -> Option<TransportError> {
    let deadline = Instant::now() + budget;
    loop {
        if let Some(e) = conn.take_error() {
            return Some(e);
        }
        if Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn load_vectors(file: &str) -> Vec<serde_json::Value> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../wire/vectors/");
    let raw = std::fs::read_to_string(format!("{path}{file}"))
        .expect("vector file missing: T1 落盘必须先于 T7 测试");
    serde_json::from_str(&raw).expect("vector file is valid JSON array")
}

fn decode_hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("valid hex digit"))
        .collect()
}

/// 用例 1：credit 序列（消费 wire/vectors/credit.json accept 向量组帧授信）。
/// 守恒断言：服务端实收 ≤ 累计授予（本地闸门不越界）；正常序列无本地 Credit 拒绝。
#[tokio::test]
async fn credit_sequence_grants_from_shared_vectors() {
    let vectors = load_vectors("credit.json");
    // T1 名单逐字（与 T6 断言同源；此处消费 accept 域作为授信序列）
    let grants: Vec<u64> = vectors
        .iter()
        .filter(|v| v["expect"] == "accept")
        .map(|v| decode_credit(&decode_hex(v["hex"].as_str().unwrap())).unwrap())
        .collect();
    assert!(grants.contains(&FIRST_GRANT_2MIB), "向量须含首灌 2MiB");

    let record = Arc::new(Mutex::new(Vec::new()));
    let relay = FakeRelay::start(vec![LegScript {
        grants_first: grants.clone(),
        handshake: HandshakeBehavior::Normal,
        actions: vec![],
        record: Some(Arc::clone(&record)),
        record_plain: None,
    }])
    .await;
    let params = Params {
        credit_wait: Duration::from_secs(2),
        ..Params::default()
    };

    let mut conn = connect_relay(&opts_for(&relay, &fake_ticket("host")), &params)
        .await
        .expect("connect");
    // 100×1000B：全部落在授信窗内（首向量 0 不加窗、2MiB 起窗——本地闸门应全放行）
    for _ in 0..100 {
        conn.write_all(&[0x5A; 1000])
            .await
            .expect("write in window");
    }
    let err = wait_for_error(&mut conn, Duration::from_millis(500)).await;
    assert!(err.is_none(), "正常授信序列不得触发本地拒绝: {err:?}");

    // 记录面 = 密文域数据字节（1000B 明文 + 16B tag/条）：
    // 守恒下界 = 100 条全部到齐；上界 = 累计授予（本地先拒防溢出的核心不变量）
    let received = record.lock().unwrap().len() as u64;
    let granted: u64 = grants.iter().sum();
    assert_eq!(received, 100 * 1016, "客户端 100 条应全部到齐");
    assert!(received <= granted, "实收 {received} 超授予 {granted}");
}

/// 用例 2：4002/4001/4003 → TransportError::Closed(code) 精确映射。
/// 4003 走 connect 阶段直通（生产形态：guest attach 到未知/已 GC sid）；4002/4001 走握手后协议关。
#[tokio::test]
async fn close_codes_map_to_transport_error_closed() {
    // 握手后协议关：4002 PEER_GONE / 4001 SLOW_CONSUMER
    for (code, expect) in [
        (4002u16, CloseCode::PeerGone),
        (4001, CloseCode::SlowConsumer),
    ] {
        let relay = FakeRelay::start(vec![LegScript {
            grants_first: vec![FIRST_GRANT_2MIB],
            handshake: HandshakeBehavior::Normal,
            actions: vec![PeerAction::Close(code)],
            record: None,
            record_plain: None,
        }])
        .await;
        let mut conn = connect_relay(&opts_for(&relay, &fake_ticket("host")), &Params::default())
            .await
            .expect("connect");
        // reader 收到 Close 即落槽（先于 EOF）——直接等精确终错；
        // 先读后取不可行：poll_read 在 EOF 会把槽消费成 io::Error
        let err = wait_for_error(&mut conn, Duration::from_secs(3))
            .await
            .expect("terminal error present");
        assert_eq!(err, TransportError::Closed(expect), "code {code} 映射失真");
    }

    // connect 阶段协议关：4003 SESSION_EXPIRED（假中继升级后立即关）
    let relay = FakeRelay::start(vec![LegScript {
        grants_first: vec![],
        handshake: HandshakeBehavior::CloseAt(4003),
        actions: vec![],
        record: None,
        record_plain: None,
    }])
    .await;
    let err = connect_relay(&opts_for(&relay, &fake_ticket("host")), &Params::default())
        .await
        .err()
        .expect("connect must fail with Closed(4003)");
    assert_eq!(err, TransportError::Closed(CloseCode::SessionExpired));
}

/// 用例 3（R5）：握手失败硬失败——假中继断言收到的字节非明文，且 connect 返回 Handshake。
#[tokio::test]
async fn handshake_failure_hard_fails_no_plaintext_leak() {
    const MARKER: &[u8] = b"AEROFOLD-PLAINTEXT-MUST-NOT-LEAK";
    let record = Arc::new(Mutex::new(Vec::new()));
    let relay = FakeRelay::start(vec![LegScript {
        grants_first: vec![FIRST_GRANT_2MIB],
        handshake: HandshakeBehavior::Garbage,
        actions: vec![],
        record: Some(Arc::clone(&record)),
        record_plain: None,
    }])
    .await;
    let result = tokio::time::timeout(
        Duration::from_secs(15),
        connect_relay(&opts_for(&relay, &fake_ticket("host")), &Params::default()),
    )
    .await
    .expect("connect resolves")
    .err()
    .expect("handshake must fail");
    // R5：硬失败不降级——错误形状必须是 Handshake，且没有「降级明文连接」被返回
    assert!(matches!(result, TransportError::Handshake(_)), "{result:?}");

    // 假中继记录面：至少收到 M1（48B 密文），且明文标记零出现
    let recorded = record.lock().unwrap().clone();
    assert!(!recorded.is_empty(), "至少应记录到客户端握手密文");
    assert!(
        !recorded.windows(MARKER.len()).any(|w| w == MARKER),
        "明文标记泄漏：记录 {} 字节",
        recorded.len()
    );
}

/// 用例 4：重挂——腿 1 被 4002 关 → 监督循环退避重连 → 腿 2 同 ticket 健康面收尾。
#[tokio::test]
async fn reattach_supervisor_reconnects_same_ticket() {
    let conn_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let relay = FakeRelay::start(vec![
        // 腿 1：握手后 4002
        LegScript {
            grants_first: vec![FIRST_GRANT_2MIB],
            handshake: HandshakeBehavior::Normal,
            actions: vec![PeerAction::Close(4002)],
            record: None,
            record_plain: None,
        },
        // 腿 2：健康数据面
        LegScript {
            grants_first: vec![FIRST_GRANT_2MIB],
            handshake: HandshakeBehavior::Normal,
            actions: vec![PeerAction::SendData(vec![0xC3; 128])],
            record: None,
            record_plain: None,
        },
    ])
    .await;
    let ticket = fake_ticket("guest"); // guest 腿 → 对端=host initiator（对偶覆盖 EG-4）
    let cc = Arc::clone(&conn_count);
    reattach(opts_for(&relay, &ticket), move |mut conn| {
        let cc = Arc::clone(&cc);
        async move {
            let n = cc.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if n == 0 {
                // 先等精确终错（reader 收 4002 即落槽，先于 EOF 消费）
                let err = wait_for_error(&mut conn, Duration::from_secs(3)).await;
                assert!(
                    matches!(err, Some(TransportError::Closed(CloseCode::PeerGone))),
                    "腿1 应死于 4002: {err:?}"
                );
                Decision::Retry
            } else {
                let mut buf = [0u8; 256];
                let got = conn.read(&mut buf).await.expect("腿2 读健康");
                assert_eq!(got, 128);
                Decision::Stop
            }
        }
    })
    .await
    .expect("reattach loop completes");
    assert_eq!(
        conn_count.load(std::sync::atomic::Ordering::SeqCst),
        2,
        "恰好两次 attach"
    );
}

/// 用例 5（EG-3/litmus#1）：首秒爬坡——每腿「接收」0–1s 数据字节 ≤1_600_000；
/// t=0 = RELAYED（假中继整形注入与首灌同刻起表）；8B CREDIT 不计（假中继首灌帧不产生读数）。
#[tokio::test]
async fn first_second_ramp_receive_within_bound() {
    const PAYLOAD: usize = 4 * MIB; // ≥4MiB：整形必须真绑定（EG-3），否则断言恒真空洞
    let relay = FakeRelay::start(vec![LegScript {
        grants_first: vec![FIRST_GRANT_2MIB],
        handshake: HandshakeBehavior::Normal,
        actions: vec![PeerAction::RampSend { bytes: PAYLOAD }],
        record: None,
        record_plain: None,
    }])
    .await;
    let mut conn = connect_relay(&opts_for(&relay, &fake_ticket("host")), &Params::default())
        .await
        .expect("connect");

    // t0 = connect 返回 ≈ RELAYED + 握手毫秒（窗口推导见用例尾注释：边界效应 ≤ 千字节级）
    let t0 = Instant::now();
    let mut total = 0usize;
    let mut first_sec = 0usize;
    let mut buf = [0u8; 8192];
    while total < PAYLOAD {
        let n = tokio::time::timeout(Duration::from_secs(30), conn.read(&mut buf))
            .await
            .expect("ramp read in time")
            .expect("read ok");
        assert!(n > 0);
        total += n;
        if t0.elapsed() <= Duration::from_secs(1) {
            first_sec = total;
        }
    }
    assert_eq!(total, PAYLOAD, "整形拖慢但不丢字节");
    assert!(
        first_sec <= FIRST_SECOND_BOUND,
        "首秒接收 {first_sec} 超 §3.6 界 {FIRST_SECOND_BOUND}"
    );
    // 界必须真绑定（EG-3 反空洞哨兵）：§3.6 下首秒放行 ≈1,562,500；无整形时 4MiB 首秒
    // 全到齐必红，整形未生效（首秒远小于下界）也红。下界只证数据在流，防切流契约在上界——
    // 2026-09-24 T8 会话实证：并行负载下发送侧调度延迟致首秒实收 0.92M，原下界 1M 假红
    assert!(
        first_sec > 200_000,
        "first_sec={first_sec}——整形注入疑似未生效或过慢"
    );
}

/// 用例 6（R2-RC10）：假中继完成 WS 升级后沉默 → 10s → TransportError::Handshake。
#[tokio::test]
async fn handshake_timeout_10s_when_relay_never_speaks() {
    let relay = FakeRelay::start(vec![LegScript {
        grants_first: vec![],
        handshake: HandshakeBehavior::Never,
        actions: vec![],
        record: None,
        record_plain: None,
    }])
    .await;
    let t0 = Instant::now();
    let err = connect_relay(&opts_for(&relay, &fake_ticket("guest")), &Params::default())
        .await
        .err()
        .expect("connect must time out");
    let elapsed = t0.elapsed();
    assert!(matches!(err, TransportError::Handshake(_)), "{err:?}");
    assert!(elapsed >= Duration::from_secs(9), "超时过早: {elapsed:?}");
    assert!(elapsed <= Duration::from_secs(13), "超时过迟: {elapsed:?}");
}

/// 用例 7：CREDIT 溢出保护——授予 100KB、试图发 10MB → 本地先拒（Credit），
/// 服务端实收 ≤ 授予（字节永不上线，杜绝 4000 烧 max_attach）。
#[tokio::test]
async fn credit_overflow_local_reject_before_send() {
    const GRANT: u64 = 100_000;
    let record = Arc::new(Mutex::new(Vec::new()));
    let relay = FakeRelay::start(vec![LegScript {
        grants_first: vec![GRANT],
        handshake: HandshakeBehavior::Normal,
        actions: vec![],
        record: Some(Arc::clone(&record)),
        record_plain: None,
    }])
    .await;
    let params = Params {
        credit_wait: Duration::from_millis(400),
        ..Params::default()
    };
    let mut conn = connect_relay(&opts_for(&relay, &fake_ticket("host")), &params)
        .await
        .expect("connect");

    let big = vec![0x11u8; 10 * MIB];
    let write_result = tokio::time::timeout(Duration::from_secs(10), conn.write_all(&big)).await;
    match write_result {
        Err(_elapsed) => {} // 超时=写任务在信用闸门前排队（也是「未发出」的正确形态）
        Ok(Ok(())) => {}    // 受理后闸门拒：错误经终态浮现（下断言）
        Ok(Err(_)) => {}    // 直接报错（Credit 经 io 层）
    }
    let err = wait_for_error(&mut conn, Duration::from_secs(3))
        .await
        .expect("Credit 终错必须浮现");
    assert_eq!(err, TransportError::Credit);

    // 守恒：服务端实收 ≤ 授予（记录面为密文域=服务端记账域；含握手 M1+M3 也 < 100KB）
    let received = record.lock().unwrap().len() as u64;
    assert!(
        received <= GRANT,
        "超授予字节上线：实收 {received} > 授予 {GRANT}"
    );
    assert!(received > 0, "授信窗内字节应已到齐");
}

/// 用例 8：ConnStats 数据字节口径——CREDIT 8B 帧不计；密文域（含握手与 tag——R2-RB1）。
/// host 腿基线（connect 返回时）：bytes_out = M1+M3 密文、bytes_in = M2 密文（快照差分，
/// 不硬编码 XX 消息长度）；随后对端发 3 条 1000B 数据 + 1 帧额外 CREDIT、客户端回 2 条 1000B。
#[tokio::test]
async fn conn_stats_counts_data_bytes_excluding_credit() {
    let relay = FakeRelay::start(vec![LegScript {
        grants_first: vec![FIRST_GRANT_2MIB],
        handshake: HandshakeBehavior::Normal,
        actions: vec![
            PeerAction::Grant(7), // 若 8B CREDIT 被计入 bytes_in，差分断言必红
            PeerAction::SendData(vec![0x01; 1000]),
            PeerAction::SendData(vec![0x02; 1000]),
            PeerAction::SendData(vec![0x03; 1000]),
        ],
        record: None,
        record_plain: None,
    }])
    .await;
    // 覆盖 resolve 钉 IP 分支：url 域名用 localhost、TCP 直拨 127.0.0.1（SNI/Host 恒域名的
    // 客户端语义在 ws:// 下由 Host header 承载）
    let ticket = fake_ticket("host");
    let opts = ConnectOpts {
        url: format!(
            "ws://localhost:{}/m2relay/pair?ticket={ticket}",
            relay.port()
        ),
        ticket,
        hint_mbps: None,
        resolve: Some(IpAddr::from([127, 0, 0, 1])),
    };
    let mut conn = connect_relay(&opts, &Params::default())
        .await
        .expect("connect");
    let base = conn.stats();

    conn.write_all(&[0x07u8; 1000]).await.expect("write 1");
    conn.write_all(&[0x07u8; 1000]).await.expect("write 2");
    // 读齐对端 3000B 明文
    let mut got = 0usize;
    let mut buf = [0u8; 4096];
    while got < 3000 {
        let n = tokio::time::timeout(Duration::from_secs(5), conn.read(&mut buf))
            .await
            .expect("read in time")
            .expect("read ok");
        got += n;
    }
    // bytes_out 稳定等待（受理≠已发；等 writer 排空到期望值）
    let expect_out = base.bytes_out + 2 * 1016;
    let deadline = Instant::now() + Duration::from_secs(5);
    while conn.stats().bytes_out < expect_out && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let s = conn.stats();
    assert_eq!(
        s.bytes_in - base.bytes_in,
        3 * 1016,
        "入向差分=3 条密文；若 CREDIT(2×8B) 计入则此断言红"
    );
    assert_eq!(s.bytes_out - base.bytes_out, 2 * 1016);
}

/// 用例 9（A① 处置）：>4MiB 单消息——tungstenite 不自动关（返回 Capacity），
/// 客户端读侧按 Io 终结（调用方处置语义的落地形态）。
#[tokio::test]
async fn ws_message_cap_4mib_enforced() {
    let relay = FakeRelay::start(vec![LegScript {
        grants_first: vec![FIRST_GRANT_2MIB],
        handshake: HandshakeBehavior::Normal,
        actions: vec![PeerAction::SendRaw(vec![0u8; 5 * MIB])],
        record: None,
        record_plain: None,
    }])
    .await;
    let mut conn = connect_relay(&opts_for(&relay, &fake_ticket("host")), &Params::default())
        .await
        .expect("connect");
    // 超限帧到达即落槽（读侧 Capacity → Io）——先等终错再收尾
    let err = wait_for_error(&mut conn, Duration::from_secs(5))
        .await
        .expect("超限消息必须终结连接");
    assert!(matches!(err, TransportError::Io(_)), "{err:?}");
}

/// 用例 10（R1-RA16/R2-RB13）：空闲看门狗——credit==0（授 0 值=credit-v1-zero 向量语义）
/// 且无入站数据 ≥ 阈值 → Timeout 终错主动断；对照腿 credit>0 同窗不得触发。
#[tokio::test]
async fn idle_watchdog_kills_starved_connection() {
    let params = Params {
        watchdog_idle: Duration::from_millis(1200),
        watchdog_tick: Duration::from_millis(200),
        ..Params::default()
    };

    // 腿 1：饿死面
    let relay = FakeRelay::start(vec![LegScript {
        grants_first: vec![0], // 0 值授予不喂狗（R2-RB13：8B CREDIT 不是「数据」）
        handshake: HandshakeBehavior::Normal,
        actions: vec![],
        record: None,
        record_plain: None,
    }])
    .await;
    let mut conn = connect_relay(&opts_for(&relay, &fake_ticket("host")), &params)
        .await
        .expect("connect");
    tokio::time::sleep(Duration::from_millis(2000)).await;
    let err = conn.take_error();
    assert_eq!(
        err,
        Some(TransportError::Timeout),
        "看门狗应已触发: {err:?}"
    );
    drop(conn);
    drop(relay); // 停听并 abort 在途腿

    // 腿 2：对照面——credit=2MiB>0，同窗不得触发
    let relay2 = FakeRelay::start(vec![LegScript::default()]).await;
    let mut conn2 = connect_relay(&opts_for(&relay2, &fake_ticket("host")), &params)
        .await
        .expect("connect");
    tokio::time::sleep(Duration::from_millis(2000)).await;
    assert_eq!(conn2.take_error(), None, "健康授信窗不得触发看门狗");
}

/// 用例 11（T8 部署验证发现，T7 回归）：rustls CryptoProvider 落位。connect.rs 走
/// tokio-tungstenite connector=None 内建 rustls 配置路径，`ClientConfig::builder()` 需要
/// process-level CryptoProvider；依赖图（tokio-rustls default-features=false）只激活
/// rustls `std` 时该调用确定性 panic（Win10 + ECS linux 同崩）。既有 17 用例全走
/// fake_relay 的 ws:// 明文腿，永不触 TLS——此用例堵假阴性：对 wss:// 直接调用与
/// connect.rs 同一构造入口；workspace 声明 ring feature 前必红（panic），之后
/// ClientConfig 构造成功、对端假服务器以协议/Io 错误收场即证明配置已建成。
#[tokio::test]
async fn tls_provider_builds_client_config() {
    // 本地 listener 承接拨号，accept 后立即 drop：客户端读侧 EOF/RST 快速收场不悬挂；
    // 缺陷态的 panic 发生在配置构造处，早于任何 TLS 字节交换，不受对端行为影响
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        let _ = listener.accept().await;
    });

    // 与 connect.rs 同一入口：connector=None → tokio-tungstenite 内建 webpki-roots rustls 配置
    let request = format!("wss://{addr}/")
        .into_client_request()
        .expect("wss url -> request");
    let tcp = tokio::net::TcpStream::connect(addr)
        .await
        .expect("dial loopback");
    let outcome = client_async_tls_with_config(request, tcp, None, None).await;

    // 对端非 TLS 服务器，Err 属预期；但错误必须来自 TLS/IO 层而非
    // "no process-level CryptoProvider"——后者即缺陷复现
    let err = outcome
        .expect_err("dummy listener 必以错误收场")
        .to_string();
    assert!(
        !err.contains("CryptoProvider"),
        "rustls provider 缺失经错误面暴露: {err}"
    );
}

/// 用例 12（T8 部署验证发现，T7 回归第二处）：connect 必须把 ticket 自动拼入升级请求
/// query——服务端 /pair 硬性要求 query ticket（缺→400），而 T7 全部用例经 url_with_ticket
/// 预拼 URL，恒不走追加分支，故假阴性。腿 1：基础端点 URL（无 query）→ 升级 URI 含
/// 恰一次 `ticket=`；腿 2：URL 已含 ticket= → 幂等守卫不二次追加。
#[tokio::test]
async fn connect_appends_ticket_query_idempotently() {
    let ticket = fake_ticket("host");

    // 腿 1：url=基础端点（生产形态）→ connect 追加 ?ticket=（分隔符取 ?，path 保留）
    let relay = FakeRelay::start(vec![LegScript::default()]).await;
    let opts = ConnectOpts {
        url: format!("ws://127.0.0.1:{}/m2relay/pair", relay.port()),
        ticket: ticket.clone(),
        hint_mbps: None,
        resolve: None,
    };
    let conn = connect_relay(&opts, &Params::default())
        .await
        .expect("基础端点 + ticket 字段必须能建立连接");
    drop(conn);
    let uris = relay.upgrade_uris();
    assert_eq!(uris.len(), 1, "恰好一条升级请求: {uris:?}");
    let uri = &uris[0];
    assert!(
        uri.contains("/m2relay/pair?ticket="),
        "path+query 形态（? 分隔符）: {uri}"
    );
    assert_eq!(uri.matches("ticket=").count(), 1, "恰一次 ticket=: {uri}");
    assert!(
        uri.ends_with(&ticket),
        "ticket 原文携带（URL-safe 免转义）: {uri}"
    );

    // 腿 2：URL 已含 ticket=（T7 既有调用形态）→ 幂等守卫不二次追加
    let relay2 = FakeRelay::start(vec![LegScript::default()]).await;
    let conn2 = connect_relay(&opts_for(&relay2, &ticket), &Params::default())
        .await
        .expect("预拼 URL 兼容形态必须能建立连接");
    drop(conn2);
    let uris2 = relay2.upgrade_uris();
    assert_eq!(uris2.len(), 1, "恰好一条升级请求: {uris2:?}");
    assert_eq!(
        uris2[0].matches("ticket=").count(),
        1,
        "幂等守卫：不得二次追加: {}",
        uris2[0]
    );
}

// ---- 用例 13（KI-021 机理锁定）：fake_relay 慢交付 × ack_timeout 确定性对偶 ----

/// C-3 下界分片（1MiB：decode_hello chunk_size∈[1MiB,32MiB] 校验不撞）——单分片文件面。
const KI021_CHUNK: u32 = 1_048_576;

/// 隔离临时目录（进程 id + 用例 tag 防并行互踩；首调先清残留——push_ack_loop 同款）。
fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("afrelay-ki021-{}-{}", std::process::id(), tag));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// 事件采集 sink（Arc<Mutex> 跨 run_send 所有权边界；直调序 = Vec 序）。
struct EventArc(Arc<Mutex<Vec<SendEvent>>>);

impl EventSink for EventArc {
    fn on_event(&mut self, ev: SendEvent) {
        self.0.lock().unwrap().push(ev);
    }
}

/// KI-021 对偶腿执行器：1MiB 单分片源 × 真 RelayConn（fake_relay 慢交付对端在 ACK 前注入
/// `ack_delay` 在途时延），返回（引擎终局, 事件序, 对端分片收执 = 上 wire 副本观测面）。
async fn ki021_leg(
    ack_timeout: Duration,
    ack_delay: Duration,
    tag: &str,
) -> (
    Result<SendReport, SendError>,
    Vec<SendEvent>,
    Vec<(u8, u32)>,
) {
    let src_dir = temp_dir(&format!("{tag}-src"));
    let cache_root = temp_dir(&format!("{tag}-cache"));
    let src = src_dir.join("a.bin");
    // b[i]=(i%251) 源公式（push_ack_loop 同款：测试真值与引擎取源路径解耦）
    std::fs::write(&src, (0..MIB).map(|i| (i % 251) as u8).collect::<Vec<u8>>()).unwrap();
    let manifest = build_manifest(&[src], KI021_CHUNK).unwrap();
    let cache = MirrorCache::new(&cache_root, tag).expect("cache root");
    let receipts = Arc::new(Mutex::new(Vec::new()));
    let relay = FakeRelay::start(vec![LegScript {
        // 双倍首灌 4MiB：红腿重传副本上线后累计 ~2.1MiB 仍在预算内——重传不得被信用闸
        // 截胡（否则红腿死于 TransportError::Credit，呈现不了机理）
        grants_first: vec![FIRST_GRANT_2MIB, FIRST_GRANT_2MIB],
        handshake: HandshakeBehavior::Normal,
        actions: vec![PeerAction::ServeTransfer {
            ack_delay,
            receipts: Arc::clone(&receipts),
        }],
        record: None,
        record_plain: None,
    }])
    .await;
    let conn = connect_relay(&opts_for(&relay, &fake_ticket("host")), &Params::default())
        .await
        .expect("connect");
    let events = Arc::new(Mutex::new(Vec::new()));
    // 除 ack_timeout 外全字段 = 产品默认（window4/retry8/位图15s/verify15s）：锁的参数面
    // 只有 ack_timeout，其余形状保持保真
    let report = run_send(
        conn,
        None::<tokio::io::DuplexStream>,
        tag,
        manifest,
        cache,
        None,
        SendConfig {
            ack_timeout,
            window: 4,
            retry_max: 8,
            chunk_size: KI021_CHUNK,
            bitmap_wait_timeout: Duration::from_secs(15),
            verify_wait_timeout: Duration::from_secs(15),
        },
        EventArc(Arc::clone(&events)),
    )
    .await;
    drop(relay); // 停听并 abort 在途腿
    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&cache_root);
    (
        report,
        std::mem::take(&mut *events.lock().unwrap()),
        receipts.lock().unwrap().clone(),
    )
}

/// 用例 13（KI-021 机理锁定；TODO 2026-09-28「fake_relay 慢交付确定性回归用例」）：
/// 真引擎 run_send × 真 RelayConn × fake_relay 慢交付对端，双向锁「ack_timeout < 在途必
/// 整片重传、> 在途必单遍」——失配必炸、适配即绿。
///
/// 确定性对偶参数化（虚拟时钟不可用记录）：fake_relay 绑真 TCP（tokio-tungstenite 实套接
/// 字），`start_paused` 的自动推进会在任务等待真实 I/O 就绪时把全部挂起定时器即时烧完，
/// 超时与交付的先后序失去意义；且慢交付 pacing 混用 Instant::now()（墙钟）与 tokio::sleep
/// （虚钟），暂停态两钟必失步——故降档小数值对偶：ack_timeout 1s × 在途 3s（形状同生产
/// 失配 10s × 12-15s）。在途取 3s 的确定性锚：引擎重传点 = ack_timeout(1s) + 250ms tick
/// 上界 + 首档退避(1s) ≤ 2.5s < 3.0s ≤ 迟到 ACK——重传恒先于 ACK 到达（retransmits==1
/// 恒定；2s 整点对偶会在 tick 窗口内与 ACK 撞线抖动，非确定，故不取）。
///
/// 红腿（失配形态 = 修法前）：重传副本必上 wire（对端收执 2 帧）+ 恰一次 Retrying(1,1000)
/// + report.retransmits == 1；绿腿（适配形态 = 修法①，90s 与产品 product_send_config / e2e
/// relay_send_config 同配方）：单遍零重传。范围注：verify 撞线死亡（重传 bulk 堵 DONE/
/// VERIFY → verify_wait 15s 超时→会话双亡）需 8MiB×整形真节奏（≥11s 级真实等待），对偶档
/// 只锁「失配→必然整片冗余重传」上游机理，不复刻该终局（根治项=控制帧优先通道，已入档 M3）。
#[tokio::test]
async fn slow_delivery_vs_ack_timeout_mismatch_retransmits_fit_passes() {
    // 红腿：ack_timeout(1s) < 在途(3s) —— 失配必炸
    let (report, events, receipts) =
        ki021_leg(Duration::from_secs(1), Duration::from_secs(3), "ki021-red").await;
    let report = report.expect("慢交付对端终会 ACK——失配死的是零冗余，不是会话");
    assert_eq!(
        report.retransmits, 1,
        "失配必触发恰一次整片重传: {report:?}"
    );
    assert_eq!(
        report.chunks_confirmed, 1,
        "确认语义不受重传影响: {report:?}"
    );
    assert_eq!(report.bytes_confirmed, MIB as u64);
    assert_eq!(
        receipts,
        vec![(0u8, 0u32), (0, 0)],
        "首发 + 重传副本都必须上 wire（整片重传 2x 真身）"
    );
    let retrying: Vec<&SendEvent> = events
        .iter()
        .filter(|e| matches!(e, SendEvent::Retrying { .. }))
        .collect();
    assert_eq!(retrying.len(), 1, "恰一次退避重传事件: {events:?}");
    assert!(matches!(
        retrying[0],
        SendEvent::Retrying {
            file_id: 0,
            chunk_index: 0,
            attempt: 1,
            delay_ms: 1000
        }
    ));
    // 会话终局完整面：启动 → 确认 → DONE → 终态清理（迟到的重复 ACK 只产生 ProtocolNote，
    // 不进断言面——其文案属引擎措辞，非本用例锁点）
    assert!(matches!(
        events.first(),
        Some(SendEvent::SessionStarted {
            files: 1,
            total_bytes,
        }) if *total_bytes == MIB as u64
    ));
    assert!(events.contains(&SendEvent::ChunkConfirmed {
        file_id: 0,
        chunk_index: 0,
        acked_in_file: 1,
        total_in_file: 1
    }));
    assert!(events.contains(&SendEvent::FileDone { file_id: 0 }));
    assert!(events.contains(&SendEvent::TerminalCleaned { kept_state: true }));

    // 绿腿：ack_timeout(90s) > 在途(3s) —— 适配即绿（单遍零重传）
    let (report, events, receipts) = ki021_leg(
        Duration::from_secs(90),
        Duration::from_secs(3),
        "ki021-green",
    )
    .await;
    let report = report.expect("适配腿单遍完成");
    assert_eq!(report.retransmits, 0, "适配形态必须零重传: {report:?}");
    assert_eq!(report.chunks_confirmed, 1);
    assert_eq!(report.bytes_confirmed, MIB as u64);
    assert_eq!(receipts, vec![(0u8, 0u32)], "单遍：恰一次上 wire");
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, SendEvent::Retrying { .. })),
        "适配形态不得出现退避事件: {events:?}"
    );
}

/// 用例 15（收尾 Io 误报根因修复，2026-10-01）：shutdown 必须先排干写管道再发 close——
/// poll_write 受理进写管道的数据在 shutdown 时仍可能未上线（writer 任务异步投递），
/// close 超车丢弃该残余 = 收端 VERIFY 帧丢失 → 发端 VerifyWait 收 4002 → SendError::Io
/// 误报（文件实际完整落地）。current_thread 单线程下序列全确定：poll_write 受理不 yeild、
/// writer 未跑；shutdown 首拍同步关写侧入队口，writer 首跑必见满队列——现码 Ctrl::Close
/// 臂直接 break 弃队列 = RED，排干修后数据先于 close 到达 fake relay = GREEN。
#[tokio::test(flavor = "current_thread")]
async fn shutdown_drains_queued_data_before_close() {
    const GRANT: u64 = 100_000;
    let record = Arc::new(Mutex::new(Vec::new()));
    let relay = FakeRelay::start(vec![LegScript {
        grants_first: vec![GRANT],
        handshake: HandshakeBehavior::Normal,
        actions: vec![],
        record: Some(Arc::clone(&record)),
        record_plain: None,
    }])
    .await;
    let mut conn = connect_relay(&opts_for(&relay, &fake_ticket("host")), &Params::default())
        .await
        .expect("connect");

    // 受理入队（current_thread 下 writer 尚未调度——无 yield 点）
    conn.write_all(&[0x5A; 1000]).await.expect("write accepted");
    // graceful shutdown：残余 chunk 必须先于 close 帧上 wire
    tokio::time::timeout(Duration::from_secs(5), conn.shutdown())
        .await
        .expect("shutdown guard")
        .expect("shutdown ok");

    // fake relay 收到的二进制消息 = 密文（握手密文不入 record，见 fake_relay record_msg
    // 调用点）——排干修复后恰一条 chunk 密文消息（1000B 明文 + 16B AEAD tag = 1016）；
    // 现码 close 超车丢弃 → record 为空。恰等断言同时排除重复投递病态形态。
    let rec = record.lock().unwrap();
    assert_eq!(
        rec.len(),
        1016,
        "排干语义破坏：record 空=close 超车丢弃残余；长度不符=重复投递/分段异常"
    );
}

// ---- 用例 14（KI-021 根治修法③，PC-01 T2a）：控制帧跳过 bulk 积压的确定性对偶 ----

/// 用例 14：控制帧优先通道——biased select 先排 cframe。设计锚三件套（无调度彩票）：
/// ①信用闸停发：首灌=恰一帧信用（密文域口径 =1×MAX_NOISE_SEGMENT 量级；b1 明文取
///   MAX_NOISE_SEGMENT-16，密文 65519 恰耗尽授予）→ writer 发出 1 帧 bulk 后对 bulk 零信用；
/// ②管道填满：poll_write 连写 144 帧小 payload，PIPE_CAP=128 满 → Pending 即填满信号
///   （poll 域转译为哨兵不泊车——泊车会与信用闸停发的 writer 互等成死锁）；
/// ③个位断言：特征帧 b"CTRL-DONE-PROBE" 出现在对端解密消息序第 2 位（第 1 位=信用已付的
///   那帧 bulk；跳过其时排队中的 128 帧 bulk）。
/// 排序确定性论证：b1 上线后 writer 泊于 select 且两管道皆空；144 帧突发与 CTRL 入队之间
/// 无 yield 点（current_thread），writer 必然在 CTRL 入队后才首次见到非空 cframe——biased
/// 序（abort→ctrl(Close)→cframe→write_rx）钉死先排控制帧；放大额信用（actions Grant，触发
/// 时机无关）只影响何时排空、不影响何序排空——含「BIG 未到账则 writer 在 cframe 臂内等信
/// 用」的交错形态，序不变。
#[tokio::test(flavor = "current_thread")]
async fn control_frame_jumps_bulk_backlog() {
    const MARKER: &[u8] = b"CTRL-DONE-PROBE";
    // 恰一帧信用：b1 密文（明文+16 tag）逐字节耗尽首灌——信用域=密文字节（§3.4）
    const FIRST_BULK: usize = MAX_NOISE_SEGMENT - 16;
    const GRANT_ONE_FRAME: u64 = MAX_NOISE_SEGMENT as u64;
    const SMALL_BULK: &[u8] = &[0x5A; 100];
    const BURST_ATTEMPTS: usize = 144; // > PIPE_CAP+1：必撞满

    let plain_log = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
    let relay = FakeRelay::start(vec![LegScript {
        grants_first: vec![GRANT_ONE_FRAME],
        handshake: HandshakeBehavior::Normal,
        actions: vec![PeerAction::Grant(FIRST_GRANT_2MIB)], // 运行中授予面：放大额信用
        record: None,
        record_plain: Some(Arc::clone(&plain_log)),
    }])
    .await;
    let mut conn = connect_relay(&opts_for(&relay, &fake_ticket("host")), &Params::default())
        .await
        .expect("connect");

    // ① 信用已付的那帧 bulk：受理入队（此时不 yield，writer 未跑）
    conn.write_all(&vec![0x11u8; FIRST_BULK])
        .await
        .expect("write b1");
    // 等 writer 把 b1 排上线（bytes_out=密文域口径，用例 8 同源）：此后 writer 泊于 select
    // 且两管道皆空——排序确定性的前提态
    let deadline = Instant::now() + Duration::from_secs(5);
    while conn.stats().bytes_out < GRANT_ONE_FRAME {
        assert!(Instant::now() < deadline, "b1 未在时限内上线");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    // ② 连写 144 帧：Pending=管道满信号（poll 域转译哨兵，host 不泊车）
    let mut queued = 0usize;
    for _ in 0..BURST_ATTEMPTS {
        let mut pinned = std::pin::Pin::new(&mut conn);
        let accepted =
            std::future::poll_fn(|cx| match pinned.as_mut().poll_write(cx, SMALL_BULK) {
                std::task::Poll::Ready(Ok(_)) => std::task::Poll::Ready(true),
                std::task::Poll::Pending => std::task::Poll::Ready(false), // 满=锚信号，停手
                std::task::Poll::Ready(Err(e)) => panic!("burst write: {e}"),
            })
            .await;
        if !accepted {
            break;
        }
        queued += 1;
    }
    assert_eq!(queued, 128, "PIPE_CAP=128 应恰容 128 帧后报满: {queued}");

    // ③ 特征帧入 cframe 管道（cap 16 受纳）。ControlWriter 持到用例尾：提前 drop 会关
    // 共享管道入队口，writer 的 None→continue 臂将空转（ctrl 面 Option 语义的测试面纪律）
    let mut ctrl = conn.control_writer().expect("生产装配=Some");
    ctrl.write_all(MARKER).await.expect("cframe 受纳");

    // 排空等待：writer 先排 CTRL 再排 128 帧 bulk，全量落 plain_log 后断言消息序
    let expect_total = FIRST_BULK + MARKER.len() + queued * SMALL_BULK.len();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let n: usize = plain_log.lock().unwrap().iter().map(|m| m.len()).sum();
        if n >= expect_total {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "对端未收齐（expect {expect_total}）: 已收 {n}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let msgs = plain_log.lock().unwrap().clone();
    assert_eq!(msgs.len(), 2 + queued, "消息条数守恒: {}", msgs.len());
    assert_eq!(
        msgs[0],
        vec![0x11u8; FIRST_BULK],
        "第 1 位=信用已付的那帧 bulk"
    );
    // 核心断言：biased select 先排 cframe——跳过排队中的 128 帧 bulk
    assert_eq!(msgs[1], MARKER, "特征帧必须出现在解密消息序第 2 位");
    for m in &msgs[2..] {
        assert_eq!(m, SMALL_BULK, "其后应全为排队 bulk 帧依序补排");
    }
}

/// 用例 15（A/B 审查 Important 1 熔断回归锚）：ControlWriter 在连接存活期 drop（共享
/// 管道 tx_open 单向置关）后，writer 不得忙旋——cframe 臂首见 None 即熔断（臂 future
/// 永久 Pending），biased 序让位，bulk 依序续排。忙旋形态下本用例整个运行时挂死
/// （current_thread 调度者被饿死，测试任务不可运行），故无运行期 RED 可取——熔断为
/// 审查裁定的结构修复，本用例于修复后落地，永久锚定「ctrl 面 drop 不饿死 bulk」。
#[tokio::test(flavor = "current_thread")]
async fn ctrl_writer_drop_does_not_starve_bulk() {
    let plain_log = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
    let relay = FakeRelay::start(vec![LegScript {
        grants_first: vec![FIRST_GRANT_2MIB],
        handshake: HandshakeBehavior::Normal,
        actions: vec![],
        record: None,
        record_plain: Some(Arc::clone(&plain_log)),
    }])
    .await;
    let mut conn = connect_relay(&opts_for(&relay, &fake_ticket("host")), &Params::default())
        .await
        .expect("connect");

    // 连接存活期 drop：conn 自持的 ctrl_frame_tx 克隆不保管道开放（tx_open 无引用计数）
    drop(conn.control_writer().expect("生产装配=Some"));

    // 熔断失效（忙旋）时 write_rx 臂饿死，下述字节永不到达对端
    conn.write_all(&[0x5A; 1000])
        .await
        .expect("write after ctrl drop");
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let n: usize = plain_log.lock().unwrap().iter().map(|m| m.len()).sum();
        if n >= 1000 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "bulk 在 ctrl 面 drop 后停滞=忙旋回归"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        plain_log.lock().unwrap().clone(),
        vec![vec![0x5Au8; 1000]],
        "恰一条依序到达，无重复/失序"
    );
}
