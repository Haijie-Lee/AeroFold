//! 临时密钥轮换器壳 shim（AN-05 T5）：轮换主体（RENEW_AHEAD 等常量/decide/Action/
//! fetch_current/rotate_key/create_key/PAUSED 暂停桥/明文缓存/RotatedPayload/
//! rotation_loop + 全部单测）物理迁 `aerofold_core::keyring`（CTR-N8 同 commit 三件套），
//! 此处仅留 start 薄壳（lib.rs setup 启动点：事件桥 + 目录/设置闭包注入 +
//! 宿主 spawn——runtime 归宿主 GC-N8）+ glob 再出口保活 `crate::keyring::*` 既有路径
//! （key_rotate_now/key_copy_current/keyring_set_paused 命令壳消费点不动）。

pub use aerofold_core::keyring::*;

use std::sync::Arc;

use aerofold_core::bridge::EventBridge;

use crate::commands::DirFn;

/// 后台循环薄壳（lib.rs setup 启动；F15）：注入缝接线（事件桥 + 目录/设置闭包）
/// 后驱动 [`rotation_loop`]；runtime 归宿主（GC-N8）。
pub fn start(app: tauri::AppHandle) {
    let bridge: Arc<dyn EventBridge> = Arc::new(crate::bridge::TauriEventBridge(app.clone()));
    let dir_app = app.clone();
    let dir_of: DirFn = Arc::new(move || crate::commands::resolve_identity_dir(&dir_app));
    let settings_app = app.clone();
    let settings_of: Arc<dyn Fn() -> crate::settings::Settings + Send + Sync> =
        Arc::new(move || crate::settings::load(&settings_app));
    tauri::async_runtime::spawn(rotation_loop(dir_of, settings_of, bridge));
}
