//! 注入缝定义（CTR-N1）：宿主事件桥抽象——业务层只依赖本 trait，壳实现落平台事件总线。
use serde_json::Value;

/// 宿主事件桥：通知语义（宿主实现内部吞失败，业务层零判错）。
pub trait EventBridge: Send + Sync {
    fn emit(&self, event: &str, payload: Value);
}
