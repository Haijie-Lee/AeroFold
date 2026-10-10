//! 壳层发送引擎 shim（AN-05 T5）：引擎主体（SafePayload 载荷映射/BridgeSink/取消表/
//! start_send 组装入口/relay-usage 上报 + 全部单测）物理迁 `aerofold_core::send_engine`
//! （CTR-N8 同 commit 三件套），此处仅留 app 壳一件（default_cache_root：app_data_dir/
//! env 解析 + 一行委托核 [`cache_root_from`]）+ glob 再出口保活 `crate::send_engine::*`
//! 既有路径（send_start/send_cancel/send_status 命令壳与 lib.rs setup 调用点不动）。

pub use aerofold_core::send_engine::*;

use std::path::PathBuf;

use tauri::{AppHandle, Manager};

/// cache_root 派生壳（C-9）：与 commands.rs::resolve_identity_dir 同源三分支形态——
/// `AEROFOLD_IDENTITY_DIR` env 非空优先（单测/注入通道），否则 `{app_data_dir}`；
/// 身份目录 = base/aerofold，本缓存根 = base/mirror-cache（同 base 异子目录；FR-6.17
/// 缓存不与接收路径共用——本端无接收路径，天然满足）。app_data_dir 解析失败（沙盒/
/// 配置异常）降级 temp 目录：助手返回 PathBuf 不上抛，禁 panic 拖垮命令壳。
pub fn default_cache_root(app: &AppHandle) -> PathBuf {
    cache_root_from(
        std::env::var("AEROFOLD_IDENTITY_DIR").ok(),
        app.path().app_data_dir().ok(),
    )
}
