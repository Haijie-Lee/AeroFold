//! 真网面冒烟（live_smoke 判例，client/src-tauri/tests/live_smoke.rs 同门控纪律）：
//! 门控 = 运行时 env 检查（AEROFOLD_LIVE），**禁 cfg(env)**——cargo 编译缓存会吞
//! env 变化，cfg 门控会永久性假 SKIP 或假 LIVE。SKIP 必须显式计数（eprintln 行
//! 与 ok 行成对出现），不许静默。
//!
//! 执行：`AEROFOLD_LIVE=1 cargo test -p aerofold-checkup --test live -- --nocapture`
//! （打默认 STUN 面 203-0-113-10.sslip.io:3478/3479——同源依据见 lib.rs 常量注）

use aerofold_checkup::{run_checkup, CancellationToken, CheckupOptions};

#[tokio::test]
async fn live_layer_a_real_stun() {
    if std::env::var("AEROFOLD_LIVE").is_err() {
        // SKIP 显式计数：测试 ok 行 + 本行 stderr 成对可查
        eprintln!("SKIP live_layer_a_real_stun: set AEROFOLD_LIVE=1 to run");
        return;
    }
    let opts = CheckupOptions {
        session_tag: [0u8; 16],
        cands: Vec::new(),
        stun_servers: Vec::new(), // 空 = DEFAULT_STUN_SERVERS（无会话模式默认面）
        relay: None,
        deep: false,
        layer_a_only: true,
    };
    let report = run_checkup(opts, CancellationToken::new())
        .await
        .expect("live layer_a path must complete");
    let la = &report.layer_a;
    eprintln!("layer_a = {la:#?}");
    eprintln!("meta = {:?}", report.meta);
    assert!(la.udp_outbound, "真网面 UDP 出站应可达（默认 STUN 面在位）");
    assert!(la.signaling_rtt_ms.is_some(), "真网 RTT 必可测");
}
