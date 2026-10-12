//! 壳层接收应答引擎 shim（AN-05 T5）：引擎主体（RecvSafePayload 载荷映射/RecvBridgeSink/
//! 取消表/answer_start 组装入口/recv_root 优先级链核 + 全部单测）物理迁
//! `aerofold_core::recv_answer`（CTR-N8 同 commit 三件套），此处仅留 app 壳一件
//! （default_recv_root：env AEROFOLD_RECV_DIR/settings.recv_dir 读 + 一行委托核
//! [`recv_root_from`]）+ glob 再出口保活 `crate::recv_answer::*` 既有路径
//! （answer_start/answer_cancel/probe_counts 命令壳与 tests/answer_interop.rs 调用点不动）。

pub use aerofold_core::recv_answer::*;

use std::path::PathBuf;

use tauri::AppHandle;

/// recv_root 派生壳（C-5/T4 优先级链，**钉序：env AEROFOLD_RECV_DIR > settings.recv_dir >
/// 默认 `%USERPROFILE%\Downloads\AeroFold`**）：env 仍最高 = 单测/U-R-04 live 注入通道；
/// settings.recv_dir 为用户 dialog 持久化选择（set_recv_dir 落档）；默认仅双前缺省兜底
/// （FR-5.3）。settings 读失败 = Default（settings.rs 容错语义）→ None → 默认面，
/// 零 panic 零上抛。
#[cfg(not(target_os = "android"))]
pub fn default_recv_root(app: &AppHandle) -> PathBuf {
    recv_root_from(
        std::env::var("AEROFOLD_RECV_DIR").ok(),
        crate::settings::load(app).recv_dir,
    )
}

/// AN-06 T2（CTR-A6/C3 定案）：Android recv_root **固定** = `{app_data_dir}/received/`
/// （非 cacheDir 非 documents——cacheDir 会被系统清、documents 面向用户可见区；
/// app_dataDir 下 app 私有稳存）。settings.recv_dir 不入链（移动端无选目录 UI，
/// ReceiverSettingsScreen 显示固定目录+文件管理器 intent，CTR-A6）；env
/// AEROFOLD_RECV_DIR 仍最高 = 测试/live 注入通道不变（与桌面同序）。
#[cfg(target_os = "android")]
pub fn default_recv_root(app: &AppHandle) -> PathBuf {
    if let Ok(dir) = std::env::var("AEROFOLD_RECV_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    use tauri::Manager;
    app.path()
        .app_data_dir()
        .map(|b| b.join("received"))
        .unwrap_or_else(|_| PathBuf::from("received"))
}
