//! 壳侧事件桥（CTR-N1）：core `EventBridge` → 平台事件总线 emit；失败吞（通知语义
//! 禁拖慢主环——send_engine BridgeSink 判例同款）。
use serde_json::Value;
use tauri::Emitter;

pub struct TauriEventBridge(pub tauri::AppHandle);

impl aerofold_core::bridge::EventBridge for TauriEventBridge {
    fn emit(&self, event: &str, payload: Value) {
        let _ = self.0.emit(event, payload);
    }
}
