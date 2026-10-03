//! AeroFold relay transport（U-M2-02 T7；§3.9/C.9 实现面）。
//!
//! 职责链：TCP 拨号（可钉 IP）→ WS over rustls（webpki-roots）→ CREDIT 记账 →
//! snow Noise_XX E2E（prologue 绑 sid；initiator=host）→ 暴露 `AsyncRead + AsyncWrite`
//! 加密流 + `stats()` 数据字节口径 + `reattach()` 重挂监督（空闲看门狗内置）。
//!
//! T0 附录 A 语义处置锚点（对照表见任务报告）：A① max_message_size 显式 4MiB（connect.rs）；
//! A② 无 deflate（零配置）；A③ close 自驱动 + 5s 超时（conn.rs reader/writer）；
//! A④ 读 cancel-safe（select! 混读安全）；A⑤ split 双任务并发 + 写侧不 drop；
//! A⑥ ping 自动 pong 由写侧周期 flush 驱动。

mod conn;
mod connect;
mod jwt;
mod pipe;
mod reattach;
mod report;

// test-util：PC-02 C4 环回测试件面（start_piped 双腿管道）——下游 dev-dep 消费，
// 生产构建（无 feature 无 test）零测试件字节
#[cfg(any(test, feature = "test-util"))]
pub mod fake_relay;
#[cfg(test)]
mod tests;

use aerofold_transport::{ConnectOpts, Transport, TransportConn, TransportError};

pub use conn::{ControlWriter, RelayConn};
pub use connect::Params;
pub use reattach::{Decision, reattach};
// C-B 上报钩子契约面（HTTP 实现在 aerofold-report::ReportClient，path 依赖本 crate）
pub use report::{ReportAck, ReportError, UsageReporter};

/// relay transport 实现（`Transport` port 的 WS/noise adapter；QUIC 为 U-M2-05 同契约另 adapter）。
pub struct RelayTransport;

impl Transport for RelayTransport {
    // RPITIT：见 aerofold-transport 裁定注释。
    async fn connect(&self, opts: ConnectOpts) -> Result<Box<dyn TransportConn>, TransportError> {
        // 生产参数出厂（G9 客户端侧不读中继 env，仅 ConnectOpts）
        let conn = connect::connect_relay(&opts, &Params::default()).await?;
        Ok(Box::new(conn) as Box<dyn TransportConn>)
    }
}

/// 显式 Params 的连接入口（U-M2-08 T3 消费面；plan C-B/T4 装配台账的落点）：
/// `Transport::connect` port 恒出厂默认 Params（port 面不带装配参数），而 relaypair
/// host 腿需装配 `Params.usage_reporter`（C-D：--report-url+--token 在场时收尾上报）。
/// 实现仍单源 `connect_relay`，与 port 路径零语义差；按值收参便于调用方 spawn。
pub async fn connect_with_params(
    opts: ConnectOpts,
    params: Params,
) -> Result<RelayConn, TransportError> {
    connect::connect_relay(&opts, &params).await
}
