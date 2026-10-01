//! relay-usage 收尾上报钩子契约（U-M2-08 T4；plan 矩阵 C-B 逐字）。
//!
//! trait 归属裁定（litmus 补钉）：`UsageReporter`/`ReportAck`/`ReportError` 与
//! `Params` 同 crate 定义——`Params.usage_reporter` 字段直接引用，零反向依赖；
//! HTTP 实现面在 `crates/aerofold-report`（`ReportClient` path 依赖本 crate 实现 trait）。
//!
//! 签名为同步（`Arc<dyn UsageReporter>` 需 dyn 兼容，async fn in trait 不可 dyn）；
//! 实现体自行桥接运行时（见 aerofold-report：block_in_place + Handle::block_on）。

/// 上报成功回执（C-A 响应体 `200 {"recorded":<bool>,"left":<int64>}` 逐字两键；
/// 幂等重放 recorded=false，重放不是失败）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportAck {
    pub recorded: bool,
    pub left: i64,
}

/// 上报失败面。收尾调用点是通知语义——任何变体都不影响连接收尾（conn.rs poll_shutdown）；
/// 客户端重试策略 = plan 挂起项（触发 = 生产客户端接入批）。
#[derive(Debug)]
pub enum ReportError {
    /// 传输/运行时上下文失败（TCP 读写错误、无 tokio runtime 可桥接）。
    Io(std::io::Error),
    /// HTTP 层拒绝：非 2xx 终态状态码（1xx/3xx 走 Protocol 显式不支持面）。
    Http(u16),
    /// 协议面显式失败：HTTP/1.1 手写客户端不支持或响应不符合手写边界
    /// （chunked/重定向/1xx/缺 Content-Length/坏包络等）。
    Protocol(String),
}

impl std::fmt::Display for ReportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReportError::Io(e) => write!(f, "io: {e}"),
            ReportError::Http(code) => write!(f, "http status {code}"),
            ReportError::Protocol(m) => write!(f, "protocol: {m}"),
        }
    }
}

/// relay-usage 上报钩子（C-B 签名逐字）。`reporter` 实参 = 连接 ticket.role 映射的
/// `"host"/"guest"`（`crate::jwt::Role::as_str` 单源，禁硬编码——契约 :143 角色一致性执法）；
/// `bytes` = 会话发送字节（密文域 = 服务端记账口径，§3.4）。
pub trait UsageReporter: Send + Sync {
    fn report(
        &self,
        session_id: &str,
        reporter: &str,
        bytes: u64,
    ) -> Result<ReportAck, ReportError>;
}
