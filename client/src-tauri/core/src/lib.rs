//! aerofold-core：业务装配层（不依赖壳层平台框架）。
//!
//! FFI 边界形态（CTR-N6，本程序不消费、仅形态预留）：
//! 1. 纯 Rust lib：async fn 入口由调用方驱动（宿主决定何时 poll/何时起跑）；
//! 2. 事件桥 [`bridge::EventBridge`] 由宿主实现（宿主事件总线注入，失败吞语义归宿主）；
//! 3. tokio runtime 由宿主提供——本 crate 一切 spawn 都假定在宿主 runtime 上下文内；
//! 4. 不产 C-ABI/跨语言边界产物；
//! 5. 装配不变量：宿主起跑前须先调 `tls_pq::install_pq_provider()`（宿主 run() 首行，
//!    先于一切网络面——KI-018b 切点，PQ 共享装配序）。

pub mod bridge;
// AN-05 T4（批 2）：presence 整件 + settings/send_sessions/checkup 主体物理迁入
// （CTR-N8；壳侧 presence 行改模块再出口、余三件薄 shim glob 再出口保活既有路径）
pub mod checkup;
// AN-05 T3（批 1）：零平台耦合五件 + commands 纯件物理迁入（CTR-N8 三件套之
// 模块表；壳侧经 pub use 再出口保活既有路径）
pub mod commands;
pub mod identity;
// AN-05 T5（批 3，末批）：keyring 主体（壳留 start 薄壳）+ send_engine/recv_answer
// 主体（壳各留 default_*_root 拆半壳）+ commands 核面（24 个 *_core + DTO + 纯 helper；
// AN-06 T2 +resolve_send_files_direct_core）物理迁入（CTR-N8；三件壳侧薄 shim glob
// 再出口保活既有路径）
pub mod keyring;
// GC-A7 移动副本生命周期（AN-06 T2）：picked 文件名/清扫纯函数，零平台
pub mod picked;
// T2（批 2026-10-18-nat-traversal-two-way）：portmap 候选生产者（K1/K5 契约；
// K2 分型锚 strict_direct::portmap_candidate）
pub mod portmap;
pub mod presence;
pub mod recv_answer;
pub mod rest;
pub mod send_engine;
pub mod send_sessions;
pub mod settings;
pub mod strict_direct;
pub mod testutil;
pub mod tls_pq;
