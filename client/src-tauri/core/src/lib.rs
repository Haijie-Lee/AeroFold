//! aerofold-core：业务装配层（不依赖壳层平台框架）。
//!
//! 形态预留（CTR-N6）：纯 Rust lib——async fn 入口由调用方驱动、事件桥由宿主实现、
//! tokio runtime 由宿主提供；本 crate 不产跨语言边界产物（本程序不消费）。

pub mod bridge;
