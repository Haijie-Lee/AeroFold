//! 发送会话 file_paths 持久化壳 shim（AN-05 T4）：内核层四核（upsert_from/clear_from/
//! paths_from/list_from，升 pub）+ 档案结构 + 全部单测物理迁 `aerofold_core::send_sessions`
//! （CTR-N8 同 commit 三件套），此处仅留 app 壳三件（identity_dir 解析 + 一行委托）
//! + glob 再出口保活 `crate::send_sessions::*` 既有路径。

pub use aerofold_core::send_sessions::*;

use std::path::PathBuf;

fn identity_dir(app: &tauri::AppHandle) -> Option<PathBuf> {
    crate::commands::resolve_identity_dir(app).ok()
}

/// clear 壳：send_engine 终态 Ok 臂 / send_cancel 成功臂消费（err 臂不调，见 plan §2 B）。
pub(crate) fn clear(app: &tauri::AppHandle, session_id: &str) {
    if let Some(dir) = identity_dir(app) {
        clear_from(&dir, session_id);
    }
}

/// paths 壳：send_session_paths 命令读面（缺档 None 透传；GC-A7 副本丢失臂在命令层
///——在档缺源→SourceLost Err，见 commands.rs，本壳不查）。
pub(crate) fn paths(app: &tauri::AppHandle, session_id: &str) -> Option<Vec<String>> {
    identity_dir(app).and_then(|dir| paths_from(&dir, session_id))
}

/// list 壳：send_session_list 命令读面（恒 Ok，失败回退空表）。
pub(crate) fn list(app: &tauri::AppHandle) -> Vec<(String, i64)> {
    match identity_dir(app) {
        Some(dir) => list_from(&dir),
        None => Vec::new(),
    }
}
