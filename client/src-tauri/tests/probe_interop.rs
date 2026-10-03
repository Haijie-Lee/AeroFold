//! PC-02 C3 互喂真环回（plan C3 步骤③）：体检引擎发起侧 probe_candidates
//! （aerofold-checkup Layer B）↔ 产品应答面 ProbeResponder（recv_answer spawn 的
//! 同一 spawn 面，src/probe_responder.rs）全环——双侧都走产品代码路径。
//!
//! probe_responder 在 src-tauri（壳 crate），跨 crate 互喂按判例落 src-tauri tests
//! （answer_interop.rs 同位）。**归属：PC-02 C3**（brief C3 步骤③）。
//!
//! 断言面：
//! ① 发起侧 reachable=Some(true) + rtt 有值——ACK 由真产品应答面回（非手卷 mock）；
//! ② 应答侧计数恰 8（=PROBE_PACKETS；发起侧总量硬顶 × 应答侧 1:1 双侧禁放大互证）；
//! ③ 目标口=probe_port：CandProbe.addr 用占位 discard 口 9——发起侧若误取候选口，
//!    包进 discard 口应答零回，reachable 断言必炸（取口语义活体锁死）；
//! ④ tag 同源活体：tag=punch::demux_tag(sid)，与 recv_answer.rs:373 spawn 处给
//!    probe_responder 的 expected_tag 同源（会话 punch tag）。

use std::net::SocketAddr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aerofold_checkup::{probe_candidates, CandProbe, CancellationToken};
use aerofold_transport_quic::punch::demux_tag;
use aerofold_ui_lib::probe_responder::ProbeResponder;
use tokio::time::timeout;

/// 保险窗（防悬挂拖垮套件——answer_interop GUARD 同判例；正常耗时 ≪ 窗）。
const GUARD: Duration = Duration::from_secs(10);

#[tokio::test]
async fn probe_candidates_feeds_probe_responder_loopback() {
    // sid 形态对齐生产域 + 纳秒后缀防互踩；tag 派生与 recv_answer spawn 处同源
    let sid = format!(
        "pc02c3interop{:024}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    );
    let tag = demux_tag(&sid);

    // 产品应答面：std socket 自持（生产 = recv_answer 自绑独立 socket 同形态），
    // 探针口独立于候选口——CandProbe.addr 候选口占位 discard 9 由下式承载
    let sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind responder");
    let responder_addr = sock.local_addr().expect("responder addr");
    let mut responder = ProbeResponder::spawn(sock, tag, sid[..8].to_string());

    let cands = vec![CandProbe {
        addr: SocketAddr::from(([127, 0, 0, 1], 9)),
        probe_port: Some(responder_addr.port()),
    }];
    let results = timeout(
        GUARD,
        probe_candidates(
            &cands,
            tag,
            Duration::from_millis(20), // 测试快拍（生产 Ta=50ms 走 run_checkup 注入）
            Duration::from_secs(5),
            &CancellationToken::new(),
        ),
    )
    .await
    .expect("probe must not hang past guard");
    assert_eq!(results.len(), 1);

    // ① 真产品应答面回包 → 可达 + rtt 有值 + punch_time 同测量值（纯预测契约）
    assert_eq!(
        results[0].reachable,
        Some(true),
        "产品应答面在探针口真回 ACK，必须判可达"
    );
    assert!(results[0].rtt_ms.is_some());
    assert_eq!(results[0].punch_time_ms, results[0].rtt_ms);
    // ② 禁放大互证：发起侧恰 8 包 → 应答面恰 8 ACK。发送侧 send_to 返回 ≠ 应答侧
    // 已处理完第 8 包（同运行时调度窗）——有界轮询收敛后再断言恰等，锚不被抖动打歪
    let drain_end = tokio::time::Instant::now() + Duration::from_secs(2);
    while responder.counts() < 8 && tokio::time::Instant::now() < drain_end {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        responder.counts(),
        8,
        "每候选恰 PROBE_PACKETS 包：应答侧 1:1 计数互证"
    );
    responder.shutdown();
}
