//! aerofold-core：业务装配层（不依赖壳层平台框架）。
//!
//! 形态预留（CTR-N6）：纯 Rust lib——async fn 入口由调用方驱动、事件桥由宿主实现、
//! tokio runtime 由宿主提供；本 crate 不产跨语言边界产物（本程序不消费）。

pub mod bridge;
// AN-05 T3（批 1）：零平台耦合五件 + commands 纯件物理迁入（CTR-N8 三件套之
// 模块表；壳侧经 pub use 再出口保活既有路径）
pub mod commands;
pub mod identity;
pub mod rest;
pub mod strict_direct;
pub mod testutil;
pub mod tls_pq;
