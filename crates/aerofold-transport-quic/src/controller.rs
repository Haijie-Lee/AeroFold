//! PathController（冻结晋升状态机）——主体由 T3 填充；本文件现仅承载契约矩阵钉死的
//! FR-8.17 双阈值常量（T1 的 conn.rs 工厂消费；其余常量与状态机随 T3 落地）。

use std::time::Duration;

/// QUIC keep-alive 周期（FR-8.17 双阈值模式落点；12s=stage1 借鉴值——SRS 探测周期为
/// 15s，此处非其数值，gate-F1）。须小于对端 idle 阈值才有效：12<30 构造成立。
pub const QUIC_KEEP_ALIVE: Duration = Duration::from_secs(12);

/// QUIC idle 判死阈值（FR-8.17；SRS 30s 判死窗口逐字）。
pub const QUIC_IDLE_TIMEOUT: Duration = Duration::from_secs(30);
