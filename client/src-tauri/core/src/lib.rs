//! aerofold-core：业务装配层（不依赖壳层平台框架）。
//!
//! 形态预留（CTR-N6）：纯 Rust lib——async fn 入口由调用方驱动、事件桥由宿主实现、
//! tokio runtime 由宿主提供；本 crate 不产跨语言边界产物（本程序不消费）。

pub mod bridge;
// AN-05 T4（批 2）：presence 整件 + settings/send_sessions/checkup 主体物理迁入
// （CTR-N8；壳侧 presence 行改模块再出口、余三件薄 shim glob 再出口保活既有路径）
pub mod checkup;
// AN-05 T3（批 1）：零平台耦合五件 + commands 纯件物理迁入（CTR-N8 三件套之
// 模块表；壳侧经 pub use 再出口保活既有路径）
pub mod commands;
pub mod identity;
// AN-05 T5（批 3，末批）：keyring 主体（壳留 start 薄壳）+ send_engine/recv_answer
// 主体（壳各留 default_*_root 拆半壳）+ commands 核面（23 个 *_core + DTO + 纯 helper）
// 物理迁入（CTR-N8；三件壳侧薄 shim glob 再出口保活既有路径）
pub mod keyring;
pub mod presence;
pub mod recv_answer;
pub mod rest;
pub mod send_engine;
pub mod send_sessions;
pub mod settings;
pub mod strict_direct;
pub mod testutil;
pub mod tls_pq;
