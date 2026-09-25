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

#[cfg(test)]
mod fake_relay;
#[cfg(test)]
mod tests;

use aerofold_transport::{ConnectOpts, Transport, TransportConn, TransportError};

pub use conn::RelayConn;
pub use connect::Params;
pub use reattach::{reattach, Decision};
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
