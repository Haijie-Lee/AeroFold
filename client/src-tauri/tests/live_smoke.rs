//! T10 真链冒烟（plan §5-T10 步骤 3，C-12 公网入口）：
//! register → presence 保持 60s → 假 sid 404 语义，全程**直调内核**（F-1：不经
//! tauri 壳——壳的 dir 解析/事件广播与本判据无关）。
//!
//! 门控 = 运行时 env 检查（AEROFOLD_LIVE），**禁 cfg(env)**——cargo 编译缓存会吞
//! env 变化致假跳过/假包含；未设 env 时打印 skipped 并 PASS（假跳过而非假包含）。
//! 判据三连：
//!   ① register 全链成（C-1 register→challenge→sign→token 落 identity.json）；
//!   ② presence 60s 保持：无 1001 型 close（表现为 online 后的 offline 拍）且无
//!      4401 型 fatal（表现为循环任务终止）且 online=true；
//!   ③ 假 sid `00000000-…` 查询回 404 SESSION_NOT_FOUND（Bearer 鉴权通过 + 契约
//!      错误码形态正确——KI-018 干扰面由 rustls TLS1.3 承担，C-12/R-5）。
//! 脱敏（GC1/G4/G6）：设备 id/sid 输出一律 %.8s 截断形态（trunc8）；token/signature
//! 全程不打印。
//! 执行：`AEROFOLD_LIVE=1 [AEROFOLD_IDENTITY_DIR=<dir>] $CARGO test --test live_smoke -- --nocapture`
//! R-5：rustls 握手/连接重置形态的 TLS 失败 = 如实 panic 输出，禁伪造通过。

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aerofold_ui_lib::commands::{register_device_core, session_get_core};
use aerofold_ui_lib::presence::{EventSink, PresenceCore, PresenceInfo, HEARTBEAT_PROD};
use aerofold_ui_lib::rest::http_client;

/// C-12 公网入口（唯一真链判据地址）。
const SERVER: &str = "https://203-0-113-10.sslip.io";

const FAKE_SID: &str = "00000000-0000-0000-0000-000000000000";
/// presence 保持窗（plan 步骤 3 逐字 60s）。
const HOLD: Duration = Duration::from_secs(60);

/// GC1 脱敏：%.8s 截断形态。
fn trunc8(s: &str) -> String {
    s.chars().take(8).collect()
}

struct CollectSink(Arc<Mutex<Vec<PresenceInfo>>>);

impl EventSink for CollectSink {
    fn emit_status(&self, p: PresenceInfo) {
        self.0.lock().unwrap().push(p);
    }
}

async fn wait_for(cond: impl Fn() -> bool, max: Duration) -> bool {
    let deadline = Instant::now() + max;
    while Instant::now() < deadline {
        if cond() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    cond()
}

#[tokio::test]
async fn live_smoke_public_entry() {
    // 运行时门控（plan 逐字形态）：本地/CI 默认无此 env → 打印 skipped 即 PASS
    if std::env::var("AEROFOLD_LIVE").is_err() {
        eprintln!("skipped: set AEROFOLD_LIVE=1");
        return;
    }

    // 身份目录：AEROFOLD_IDENTITY_DIR 注入优先（人工复跑可指定）；否则临时唯一子目录
    let (dir, owns_dir) = match std::env::var("AEROFOLD_IDENTITY_DIR") {
        Ok(d) if !d.is_empty() => (PathBuf::from(d), false),
        _ => {
            let d = std::env::temp_dir().join(format!(
                "aerofold-live-{}",
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&d).unwrap();
            (d, true)
        }
    };
    eprintln!("[live-smoke] server={SERVER}");

    let client = http_client().unwrap();

    // ① 注册链：generate→register→challenge→sign→token（C-1 全链，Rust 内核）
    let info = register_device_core(&client, &dir, SERVER)
        .await
        .unwrap_or_else(|e| panic!("① register 链失败: {e:?}"));
    eprintln!(
        "[live-smoke] ① register device_id={} created={}",
        trunc8(&info.device_id),
        info.created
    );

    // ② presence 保持 60s：在线且无断连
    let sink: Arc<Mutex<Vec<PresenceInfo>>> = Arc::new(Mutex::new(Vec::new()));
    let core = PresenceCore::new(Arc::new(CollectSink(sink.clone())), HEARTBEAT_PROD);
    let (dir_t, server_t, client_t) = (dir.clone(), SERVER.to_string(), client.clone());
    let ws_task = tokio::spawn(async move { core.run(&client_t, &dir_t, &server_t).await });

    assert!(
        wait_for(
            || sink.lock().unwrap().last().is_some_and(|p| p.online),
            Duration::from_secs(30)
        )
        .await,
        "② 30s 内未观测到 online（TLS/挑战/WS 握手任一环失败）: {:?}",
        sink.lock().unwrap()
    );
    eprintln!("[live-smoke] ② presence online=true");

    // 保持窗巡检：fatal 终了 = 4401 型；offline 拍 = 1001/断连重连型——两者都判失败
    let started = Instant::now();
    while started.elapsed() < HOLD {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if ws_task.is_finished() {
            let res = ws_task.await;
            panic!("② presence 循环在保持窗内终止（fatal close，如 4401）: {res:?}");
        }
        let offline_after_online = sink
            .lock()
            .unwrap()
            .iter()
            .skip(1) // 首拍为基线 offline
            .any(|p| !p.online);
        assert!(
            !offline_after_online,
            "② 保持窗内出现 offline 拍（断连重连，如 1001 close）: {:?}",
            sink.lock().unwrap()
        );
    }
    eprintln!("[live-smoke] ② presence held 60s，无 1001/4401 close");

    // ③ 假 sid → 404 SESSION_NOT_FOUND：Bearer 鉴权通过 + 契约错误码形态正确
    let err = session_get_core(&client, &dir, SERVER, FAKE_SID)
        .await
        .expect_err("③ 假 sid 必须返回错误");
    eprintln!(
        "[live-smoke] ③ session_get fake_sid={} → code={}",
        trunc8(FAKE_SID),
        err.code
    );
    assert_eq!(
        err.code, "SESSION_NOT_FOUND",
        "③ want 404 SESSION_NOT_FOUND（got {err:?}）"
    );

    eprintln!("[live-smoke] PASS");
    if owns_dir {
        std::fs::remove_dir_all(&dir).ok();
    }
}
