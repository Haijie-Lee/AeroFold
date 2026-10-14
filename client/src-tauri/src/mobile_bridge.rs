//! AN-06 T2（CTR-A3 探针定案 2026-10-12）：Rust↔Kotlin 桥 = **tauri 移动插件形态**
//! （否 JNI 直连）。Rust 侧 `PluginApi::register_android_plugin("com.aerofold.app",
//! "AerofoldBridge")` 取 `PluginHandle`，`run_mobile_plugin` 阻塞调 Kotlin
//! `@TauriPlugin class AerofoldBridge(activity): Plugin(activity)` 的 `@Command`
//! （Invoke resolve/reject 回包）；类装载反射形 `com/aerofold/app/AerofoldBridge`
//! +(Activity) 构造。Kotlin 本体 = gen/android/app/src/main/java/com/aerofold/app/
//! AerofoldBridge.kt（本文件镜像其命令面，改名须两侧同改）。
//!
//! 本模块仅 cfg(android) 编译（lib.rs 挂 cfg）；桌面侧零引用零编译。命令面：
//! - `copyContentUri`：SAF URI → dest 流拷贝（GC-A7 picked 副本落地的唯一写手）；
//! - `openDir`：文件管理器 intent（CTR-A6 open_recv_dir 移动臂；best-effort，
//!   失败显式 reject 禁假装成功——GC-A5）。
//! （T3 起另有 FGS 起停/通知/WakeLock 命令入本类，CTR-A3 命令面清单为准；
//! AN-11 增 networkMetered/watchNetworkMetered——计量探测与切换回调代理。）

use std::path::Path;

use tauri::plugin::mobile::PluginInvokeError;
use tauri::plugin::{PluginApi, PluginHandle};
use tauri::Manager;

use aerofold_core::commands::CmdError;

/// Kotlin 桥实例句柄（setup 注册入 manage，命令侧 `state()` 取）。
pub struct BridgeState(pub PluginHandle<tauri::Wry>);

/// 插件注册（dialog 判例同构：tauri::plugin::Builder + setup 内 register_android_plugin）。
/// 插件名 `aerofold-bridge` 仅 Rust 侧标识；Kotlin 类查找走 register 参数两元组。
pub fn init() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("aerofold-bridge")
        .setup(|app, api: PluginApi<tauri::Wry, ()>| {
            let handle = api.register_android_plugin("com.aerofold.app", "AerofoldBridge")?;
            app.manage(BridgeState(handle));
            Ok(())
        })
        .build()
}

/// Kotlin reject→CmdError 映射：显式 code 原样透传（F10 行内只显 code，语义须真）；
/// 无 code/通道类失败→INTERNAL_ERROR（message 可含路径，G4 不落 UI/日志判例同 F10）。
fn invoke_err(e: PluginInvokeError) -> CmdError {
    match e {
        PluginInvokeError::InvokeRejected(r) => CmdError {
            code: r.code.unwrap_or_else(|| "BRIDGE_REJECTED".to_string()),
            message: r.message.unwrap_or_default(),
            retry_after_seconds: None,
        },
        other => CmdError::internal(other.to_string()),
    }
}

#[derive(serde::Serialize)]
struct CopyReq<'a> {
    uri: &'a str,
    dest: &'a str,
}

/// copyContentUri 调用面：阻塞式（调用方 spawn_blocking 里跑，禁占 async worker）。
/// 成功=dest 落盘（size 由调用方 stat 实测——CTR-A2「size 权威=拷贝后 fs 实测」）。
pub fn copy_content_uri(app: &tauri::AppHandle, uri: &str, dest: &Path) -> Result<(), CmdError> {
    app.state::<BridgeState>()
        .0
        .run_mobile_plugin::<()>(
            "copyContentUri",
            CopyReq {
                uri,
                dest: &dest.to_string_lossy(),
            },
        )
        .map_err(invoke_err)
}

#[derive(serde::Serialize)]
struct OpenDirReq<'a> {
    path: &'a str,
}

/// openDir 调用面（CTR-A6）：文件管理器 intent best-effort。Kotlin 侧无 handler
/// 即 reject OPEN_DIR_FAILED——调用方把该 code 透给 UI，禁吞成功。
pub fn open_dir(app: &tauri::AppHandle, path: &Path) -> Result<(), CmdError> {
    app.state::<BridgeState>()
        .0
        .run_mobile_plugin::<()>(
            "openDir",
            OpenDirReq {
                path: &path.to_string_lossy(),
            },
        )
        .map_err(invoke_err)
}

// ---- T3（CTR-A4/A5）：FGS 起停 + 通知更新 + 运行时权限（阻塞式，调用方走线程）----

/// fgsStart：started service（onCreate=startForeground+PARTIAL_WAKE_LOCK）。
pub fn fgs_start(app: &tauri::AppHandle) -> Result<(), CmdError> {
    app.state::<BridgeState>()
        .0
        .run_mobile_plugin::<()>("fgsStart", ())
        .map_err(invoke_err)
}

/// fgsStop：停令只来自壳 FGS 管理器（双计数归零）。
pub fn fgs_stop(app: &tauri::AppHandle) -> Result<(), CmdError> {
    app.state::<BridgeState>()
        .0
        .run_mobile_plugin::<()>("fgsStop", ())
        .map_err(invoke_err)
}

#[derive(serde::Serialize)]
struct NotifyReq<'a> {
    title: &'a str,
    body: &'a str,
    session_ids: &'a [String],
    /// AN-11 T4：进度百分比（0..100 有效；-1=无进度面）。键恒发全量（免缺键时
    /// Kotlin @InvokeArg 默认值歧义——AN-08 T6 D2 类型面教训同族）。
    progress: i32,
}

/// notifyUpdate：同 ID 覆写持久通知（取消按钮载荷=session_ids 控制面；progress 有效
/// 时 Kotlin NotificationCompat.setProgress 同帧推进——F-AN09-6 修复链）。
pub fn notify_update(
    app: &tauri::AppHandle,
    title: &str,
    body: &str,
    session_ids: &[String],
    progress: i32,
) -> Result<(), CmdError> {
    app.state::<BridgeState>()
        .0
        .run_mobile_plugin::<()>(
            "notifyUpdate",
            NotifyReq {
                title,
                body,
                session_ids,
                progress,
            },
        )
        .map_err(invoke_err)
}

#[derive(serde::Deserialize)]
struct NotifPermResp {
    granted: bool,
}

/// requestNotifPermission：POST_NOTIFICATIONS 运行时请求（CTR-A5 首传前/设置页重试）。
/// granted=结果观测；降级行为在 Kotlin notify 面（未授=静默无通知 FGS）。
pub fn request_notif_permission(app: &tauri::AppHandle) -> Result<bool, CmdError> {
    app.state::<BridgeState>()
        .0
        .run_mobile_plugin::<NotifPermResp>("requestNotifPermission", ())
        .map(|r| r.granted)
        .map_err(invoke_err)
}

#[derive(serde::Deserialize)]
struct NetworkMeteredResp {
    metered: bool,
}

/// networkMetered 调用面（AN-11 T1）：ConnectivityManager.isActiveNetworkMetered 代理
/// （checkup.rs network_cost_hint android 臂消费——二值确定，方向筛在 Rust 映射核）。
/// 阻塞式：仅 checkup 壳 `#[tauri::command(async)]` 线程调（禁占主线程/async worker）。
pub fn network_metered(app: &tauri::AppHandle) -> Result<bool, CmdError> {
    app.state::<BridgeState>()
        .0
        .run_mobile_plugin::<NetworkMeteredResp>("networkMetered", ())
        .map(|r| r.metered)
        .map_err(invoke_err)
}

/// watchNetworkMetered 调用面（AN-11 T3）：registerDefaultNetworkCallback 注册面。
/// Kotlin 侧值变化 trigger("network-metered-changed")→JS Channel（网络切换侦测为
/// 回调桥优先形，裁定钉死；幂等注册）。阻塞式：调用方走线程（fgs_start 同判）。
pub fn watch_network_metered(app: &tauri::AppHandle) -> Result<(), CmdError> {
    app.state::<BridgeState>()
        .0
        .run_mobile_plugin::<()>("watchNetworkMetered", ())
        .map_err(invoke_err)
}

/// registerListener 调用面（T7② ACL 修）：JS Channel 转投 Kotlin 基类 registerListener
/// （payload 的 handler 经 Channel serde 出 `__CHANNEL__:` 标记，Kotlin
/// ChannelDeserializer 对收）。
pub fn register_listener(
    app: &tauri::AppHandle,
    req: impl serde::Serialize,
) -> Result<(), CmdError> {
    app.state::<BridgeState>()
        .0
        .run_mobile_plugin::<()>("registerListener", req)
        .map_err(invoke_err)
}

/// take_pending_share 调用面（AN-08 T6 冷臂）：Kotlin 恒 resolve JSObject{uris}
/// （无 pending=空数组不 reject），拉后即清（pull 设计——JS 就绪前 trigger 必丢，
/// 冷存由 JS 主动拉取，杀队列竞争）。方法名 snake_case 逐字对 Kotlin @Command。
pub fn take_pending_share(
    app: &tauri::AppHandle,
) -> Result<crate::commands::SharePendingResp, CmdError> {
    app.state::<BridgeState>()
        .0
        .run_mobile_plugin::<crate::commands::SharePendingResp>("take_pending_share", ())
        .map_err(invoke_err)
}
