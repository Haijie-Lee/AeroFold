//! AN-06 T3（CTR-A4）：FGS 管理器（android-only，桌面零编译面）。
//!
//! 起停=收发双侧会话键控（裁定 A/B）：起=任一 send/answer 会话在册后；停=**双计数
//! 归零**（`active_send_count()==0 && active_answer_count()==0`——core 纯函数单源，
//! R-A8 禁壳重算）；查询点=bridge 事件钩子/命令返回点（CTR-A4 逐字）。
//!
//! `ACTIVE`（控制面 id 登记）只喂通知取消按钮载荷（JS 收后逐 id 走壳命令
//! send_cancel/answer_cancel——F11 禁直调 core）；**停判不读 ACTIVE**（R-A8 防
//! 双源漂移：登记漂了只影响按钮覆盖面，陈旧 id 命中幂等命令无害）。G4：日志只记
//! 件数/百分比，session_id/路径不入日志。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 通知取消按钮的会话 id 集（控制面；insert=命令返回点，clear=双计数归零）。
/// BTreeSet 取 const new（HashSet::new 非 const——静态初始化面，aarch64 闸实证）。
static ACTIVE: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// FGS 当前是否已下令起（停判真源=双计数，本位只防重复起停令）。
static FGS_RUNNING: AtomicBool = AtomicBool::new(false);

/// POST_NOTIFICATIONS 请求一次性门（首传前请求，CTR-A5；设置页重试另有独立入口）。
static NOTIF_ASKED: AtomicBool = AtomicBool::new(false);

/// 通知节流位（≥2s 或 force 才刷——chunk 事件高频，禁逐事件刷通知）。
static LAST_NOTIFY: Mutex<Option<Instant>> = Mutex::new(None);

/// T3 审查 M-2 修：起令失败时间闸——API 31+ 后台起 FGS 可抛异常（ForegroundService
/// StartNotAllowed），失败回退 FGS_RUNNING 后 30s 内不重试（防 chunk 频率下逐事件
/// 起令风暴）；窗口过后下次 sync 点自然重试。
static LAST_START_FAIL: Mutex<Option<Instant>> = Mutex::new(None);

/// 进度累计（通知文案面；近似口径见 progress_text 注）。
struct Prog {
    total: u64,
    /// (leg, file_id) → (acked_chunks, total_chunks)：载荷 acked_in_file/total_in_file
    /// 是**分片数**不是字节（SafePayload C-3/F8 表逐字）——旧版拿分片数除字节 total
    /// 恒 0%（F-AN09-6 根因：40MB/8MiB 分片=5 片，5×100/41943040=0）。字节面 =
    /// Σacked/Σtotal × total_bytes 折算（App.tsx ackedChunks 同款近似；本累计面无
    /// send-report 校正臂，尾片 acked==total 时恰收敛全量=自正）。leg 0=send 1=recv
    /// （事件无 session_id——SafePayload 纪律；并发多会话同 file_id 时取 max 为近似）。
    files: BTreeMap<(u8, u8), (u64, u64)>,
}

static PROGRESS: Mutex<Prog> = Mutex::new(Prog {
    total: 0,
    files: BTreeMap::new(),
});

fn lock_active() -> std::sync::MutexGuard<'static, BTreeSet<String>> {
    ACTIVE.lock().unwrap_or_else(|p| p.into_inner())
}

fn lock_prog() -> std::sync::MutexGuard<'static, Prog> {
    PROGRESS.lock().unwrap_or_else(|p| p.into_inner())
}

/// 会话在册（send_start/answer_start 命令返回点调）：入登记→首传权限请求→起停同步
/// →首刷通知。
pub fn on_session_started(app: &tauri::AppHandle, session_id: &str) {
    lock_active().insert(session_id.to_string());
    if !NOTIF_ASKED.swap(true, Ordering::SeqCst) {
        // CTR-A5：首传前请求，fire-and-forget（拒绝→Kotlin notify 静默降级无通知
        // FGS，**不阻断传输**；结果不落账——降级行为在 Kotlin notify 面）
        let app = app.clone();
        std::thread::spawn(move || {
            let _ = crate::mobile_bridge::request_notif_permission(&app);
        });
    }
    sync(app);
    maybe_notify(app, true);
}

/// 会话显式取消（send_cancel/answer_cancel 命令返回点调）：出登记→起停同步。
pub fn on_session_cancelled(app: &tauri::AppHandle, session_id: &str) {
    lock_active().remove(session_id);
    sync(app);
}

/// bridge 事件钩子（TauriEventBridge.emit 调，send-event/recv-event 双源）：进度累计
/// →节流刷通知→起停同步（终态 report 事件后计数已落，此处即停令点）。
pub fn on_bridge_event(app: &tauri::AppHandle, event: &str, payload: &serde_json::Value) {
    let leg: u8 = match event {
        "send-event" => 0,
        "recv-event" => 1,
        _ => return,
    };
    match payload.get("type").and_then(|t| t.as_str()) {
        Some("session-started") => {
            if let Some(tb) = payload.get("total_bytes").and_then(|v| v.as_u64()) {
                lock_prog().total += tb;
            }
            // AN-11 T4：total 到位即强刷（越 2s 节流）——否则首帧进度文本要等首个
            // chunk 事件过闸，「小传输只见 0 B」旧观感残留
            maybe_notify(app, true);
        }
        Some("chunk-confirmed") | Some("file-progress") => {
            let fid = payload.get("file_id").and_then(|v| v.as_u64()).unwrap_or(0) as u8;
            let acked = payload
                .get("acked_in_file")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let total_in_file = payload
                .get("total_in_file")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let mut p = lock_prog();
            let e = p.files.entry((leg, fid)).or_insert((0, 0));
            if acked > e.0 {
                e.0 = acked;
            }
            if total_in_file > e.1 {
                e.1 = total_in_file;
            }
        }
        _ => {}
    }
    maybe_notify(app, false);
    sync(app);
}

/// 起停同步（CTR-A4）：停=双计数归零（core 纯函数单源）；起=有任一在册。起停令经
/// 桥异步线程发（run_mobile_plugin 阻塞禁占调用线程；通知语义吞失败）。
pub fn sync(app: &tauri::AppHandle) {
    let live = aerofold_core::send_engine::active_send_count()
        + aerofold_core::recv_answer::active_answer_count();
    if live == 0 {
        if FGS_RUNNING.swap(false, Ordering::SeqCst) {
            lock_active().clear();
            {
                let mut p = lock_prog();
                p.total = 0;
                p.files.clear();
            }
            let app = app.clone();
            std::thread::spawn(move || {
                let _ = crate::mobile_bridge::fgs_stop(&app);
            });
        }
    } else if !FGS_RUNNING.load(Ordering::SeqCst) {
        // T3 审查 M-2 修：起令失败回退+30s 时间闸（失败即 FGS_RUNNING 归位，
        // 后续 sync 点过闸后重试——防「失败一次永不重试」与「逐事件风暴」双害）
        {
            let last = LAST_START_FAIL.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(t) = *last {
                if t.elapsed() < Duration::from_secs(30) {
                    return;
                }
            }
        }
        if FGS_RUNNING.swap(true, Ordering::SeqCst) {
            return; // 并发 sync 已有人起令
        }
        let app = app.clone();
        std::thread::spawn(move || {
            if crate::mobile_bridge::fgs_start(&app).is_err() {
                FGS_RUNNING.store(false, Ordering::SeqCst);
                *LAST_START_FAIL.lock().unwrap_or_else(|p| p.into_inner()) = Some(Instant::now());
            }
        });
    }
}

/// 节流刷通知（force=首刷/会话起）：标题带会话数，正文=进度；session_ids 入取消按钮
/// 载荷（控制面）。通知先于服务 onCreate 落地会丢（channel 未建）——下一次节流自愈，
/// 不重试不排队。
fn maybe_notify(app: &tauri::AppHandle, force: bool) {
    if !FGS_RUNNING.load(Ordering::SeqCst) {
        return;
    }
    {
        let mut last = LAST_NOTIFY.lock().unwrap_or_else(|p| p.into_inner());
        match *last {
            Some(t) if !force && t.elapsed() < Duration::from_secs(2) => return,
            _ => *last = Some(Instant::now()),
        }
    }
    let ids: Vec<String> = lock_active().iter().cloned().collect();
    let (title, body, pct) = progress_text(ids.len());
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = crate::mobile_bridge::notify_update(&app, &title, &body, &ids, pct);
    });
}

/// 通知文案（G4：只件数/百分比，零 id 零路径）。并发多会话同 file_id 时 acked 取
/// max 为近似（SafePayload 无 session_id 纪律所致）；单会话精确。
/// 返回三元组：标题/正文/进度百分比（-1=无分片观测面——AN-11 T4 Kotlin
/// setProgress 消费，恒发全量键免缺键歧义）。
fn progress_text(sessions: usize) -> (String, String, i32) {
    let p = lock_prog();
    let mut acked = 0u64;
    let mut total_chunks = 0u64;
    for &(a, t) in p.files.values() {
        acked += a;
        total_chunks += t;
    }
    // 百分比按分片占比（分片/分片单位自洽）；字节面按同占比折算 total 字节——
    // 修复前是分片数除字节数（单位错配）恒 0%
    let pct: i32 = if total_chunks > 0 {
        (acked.saturating_mul(100) / total_chunks).min(100) as i32
    } else {
        -1
    };
    let confirmed = if total_chunks > 0 {
        p.total.saturating_mul(acked) / total_chunks
    } else {
        0
    };
    let body = if p.total == 0 {
        format!("已确认 {}", human(confirmed))
    } else {
        format!(
            "{} / {}（{}%）",
            human(confirmed),
            human(p.total),
            pct.max(0)
        )
    };
    (format!("AeroFold 传输中（{sessions} 会话）"), body, pct)
}

fn human(b: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    let mb = b as f64 / MIB;
    if mb >= 1.0 {
        format!("{mb:.1} MB")
    } else {
        format!("{b} B")
    }
}
