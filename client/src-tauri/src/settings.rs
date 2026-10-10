//! 设置持久化壳 shim（AN-05 T4）：`Settings`/`load_from`/`save_to`/`update_with`
//! 及全部单测物理迁 `aerofold_core::settings`（CTR-N8 同 commit 三件套），此处仅留
//! app 壳三件（dir 解析 + 一行委托）+ glob 再出口保活 `crate::settings::*` 既有路径。

pub use aerofold_core::settings::*;

use std::path::PathBuf;

/// dir 解析（壳层专用）：app_data_dir 根（C-1 逐字）。错误折进 io 域统一返回面。
fn settings_dir(app: &tauri::AppHandle) -> Result<PathBuf, std::io::Error> {
    use tauri::Manager;
    app.path().app_data_dir().map_err(std::io::Error::other)
}

/// 读壳（C-1）：恒成功——dir 解析失败也回退 Default（读配置失败不阻断发送链）。
pub fn load(app: &tauri::AppHandle) -> Settings {
    match settings_dir(app) {
        Ok(dir) => load_from(&dir),
        Err(_) => Settings::default(),
    }
}

/// 写壳（C-1）：失败上抛（写失败 = 磁盘/权限问题，调用方必须能让前端感知没存上）。
pub fn save(app: &tauri::AppHandle, s: &Settings) -> Result<(), std::io::Error> {
    save_to(&settings_dir(app)?, s)
}

/// 改壳（U-R-03 T4）：dir 解析失败上抛（写路径语义同 [`save`]——存没存上必须可感知）。
pub fn update(
    app: &tauri::AppHandle,
    f: impl FnOnce(&mut Settings),
) -> Result<Settings, std::io::Error> {
    update_with(&settings_dir(app)?, f)
}
