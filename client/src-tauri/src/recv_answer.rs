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
pub fn default_recv_root(app: &AppHandle) -> PathBuf {
    recv_root_from(
        std::env::var("AEROFOLD_RECV_DIR").ok(),
        crate::settings::load(app).recv_dir,
    )
}
