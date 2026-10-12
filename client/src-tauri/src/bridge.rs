//! 壳侧事件桥（CTR-N1）：core `EventBridge` → 平台事件总线 emit；失败吞（通知语义
//! 禁拖慢主环——send_engine BridgeSink 判例同款）。
use serde_json::Value;
use tauri::Emitter;

pub struct TauriEventBridge(pub tauri::AppHandle);

impl aerofold_core::bridge::EventBridge for TauriEventBridge {
    fn emit(&self, event: &str, payload: Value) {
        // AN-06 T3（CTR-A4）：bridge 事件钩子 = FGS 管理器查询点之一（进度累计 +
        // 双计数起停同步）；android-only，桌面零足迹
        #[cfg(target_os = "android")]
        crate::fgs::on_bridge_event(&self.0, event, &payload);
        let _ = self.0.emit(event, payload);
    }
}
