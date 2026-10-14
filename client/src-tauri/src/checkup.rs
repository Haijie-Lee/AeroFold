//! PC-02 C6 壳命令接线 shim（AN-05 T4）：checkup 主体（进度值域/报告 DTO/进度派生/
//! 成本映射核+iphlpapi FFI/取消链单槽/会话装配三腿/命令内核+全部单测）物理迁
//! `aerofold_core::checkup`（CTR-N8 同 commit 三件套），此处仅留四件壳 + glob 再出口
//! 保活 `crate::checkup::*` 既有路径（generate_handler 注册名不变，见壳 lib.rs）。

pub use aerofold_core::checkup::*;

use crate::commands::{self, CmdError};
use tauri::Emitter;

/// network_cost_hint 壳（契约签名逐字：无 Result——降级在值域内表达；AN-11 T1 注入
/// `app: tauri::AppHandle` 框架参——Kotlin 桥取 ConnectivityManager 必经 AppHandle，
/// 前端 invoke("network_cost_hint") 零参契约零变）。`(async)` 标记 = 同步 fn 跑专用
/// 线程（tauri v2 语义）：android 臂含阻塞式 Kotlin 桥调用，禁占主线程。
/// cfg 臂形钉死（裁定 R1-F3）：android 臂 `target_os="android"` 与 None 臂
/// `all(not(windows), not(target_os="android"))` 互斥——裸 not(windows) 与 android
/// 臂并列会在 android 上双真，let 遮蔽/重定义必炸。
#[tauri::command(async)]
// app 仅 android 臂消费（桌面 Windows 走 FFI/其余 None 臂）——桌面目标 unused 静默
#[cfg_attr(not(target_os = "android"), allow(unused_variables))]
pub fn network_cost_hint(app: tauri::AppHandle) -> CostHint {
    #[cfg(windows)]
    let raw = windows_cost_hint_raw();
    #[cfg(target_os = "android")]
    // AN-11 T1：isActiveNetworkMetered → 映射核复用（Some(2)=metered→(true,true)/
    // Some(1)→(false,true)——Android 检测面二值确定，禁产 (true,false) 未知态）；
    // 桥失败 None = 降级恒确认（checkup 哲学同源）
    let raw: Option<u8> =
        crate::mobile_bridge::network_metered(&app)
            .ok()
            .map(|m| if m { 2 } else { 1 });
    #[cfg(all(not(windows), not(target_os = "android")))]
    let raw: Option<u8> = None;
    cost_hint_from_raw(raw)
}

/// 取消链单点注册（setup 时一次）：前端 `emit("checkup-cancel")` → 在册 run 令牌
/// cancel()。仓内事件方向先例=壳 emit/前端 listen（RECV_EVENT/SEND_EVENT 判例）；
/// 本件反向（前端 emit/壳 listen）——tauri::Listener::listen 为框架正典注册面，
/// 挂 lib.rs setup 与 keyring::start 同列（后台链启动区），一次注册无重入。
pub fn register_cancel_listener(app: tauri::AppHandle) {
    use tauri::Listener;
    let _id = app.listen(CHECKUP_CANCEL_EVENT, move |_| {
        cancel_running_checkup();
    });
}

// ---- 命令壳（generate_handler 注册见 lib.rs；漏注册=command not found） ----

/// checkup_run 壳（契约签名逐字）：session_id 空 = Layer A-only（设置页腿）。
#[tauri::command]
pub async fn checkup_run(
    app: tauri::AppHandle,
    session_id: String,
    deep: bool,
) -> Result<CheckupReportDto, CmdError> {
    let dir = commands::resolve_identity_dir(&app)?;
    let client = crate::rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    let emit_app = app.clone();
    checkup_run_core(
        &client,
        &dir,
        // AN-10 T2：生效基址单源（override 感知）——体检信令随设置页改址切换
        &commands::effective_server_base_in_dir(&dir),
        &session_id,
        deep,
        &move |p| {
            // emit 失败吞（通知语义禁拖慢体检主环，send_engine.rs:222 判例同款）
            let _ = emit_app.emit(CHECKUP_PROGRESS_EVENT, &p);
        },
    )
    .await
}

/// checkup_profile_valid 壳（契约签名逐字；C5 load_valid 现取值）。目录解析失败
/// 降级 false（无先验=诚实缺席语义，非故障上抛面）。
#[tauri::command]
pub fn checkup_profile_valid(app: tauri::AppHandle) -> bool {
    match commands::resolve_identity_dir(&app) {
        Ok(dir) => checkup_profile_valid_core(&dir),
        Err(e) => {
            eprintln!("checkup: profile valid check degraded, code={}", e.code);
            false
        }
    }
}
