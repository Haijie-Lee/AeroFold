//! AeroFold Transport 公共契约（U-M2-02 T7；§3.9 逐字）。
//!
//! 契约真源 = docs/architecture/wire-contract-relay.md C.9（唯一真源 plan §3.9）。
//! 语义 = 「机密、认证的字节流」（`AsyncRead + AsyncWrite`）；QUIC 未来实现同契约（U-M2-05 挂点）。
//! 本 crate 仅类型与 trait（hexagonal 的 outbound port 面），零网络依赖——
//! WS/noise 实现面在 [`aerofold-transport-relay`]。

use std::io;
use std::net::IpAddr;

use tokio::io::{AsyncRead, AsyncWrite};

// CloseCode 随契约透出：TransportError::Closed 的载荷类型（§3.5 注册表在 wire crate 单源）。
pub use aerofold_wire::CloseCode;

/// 连接选项（§3.9 逐字字段集）。
///
/// 手写 [`Debug`] 而非派生：ticket 是机密票（JWT HS256，G4 不入日志），派生实现会把
/// 明文打进日志/panic 输出——此处打 `"<redacted>"`，其余字段照常。
#[derive(Clone)]
pub struct ConnectOpts {
    /// 目标 URL（基础端点，如 `wss://host/m2relay/pair`；ticket 由 connect 自动拼入
    /// query——url 已含 `ticket=` 时不重复追加）。
    pub url: String,
    /// 能力票（JWT HS256；客户端只解 payload 不验签——R1-RA13）。
    pub ticket: String,
    /// 客户端带宽提示（Mbps；中继侧 clamp 到 [1,1000] 存而不用——§3.1）。
    pub hint_mbps: Option<u16>,
    /// 钉 IP 直拨：TCP 连该 IP，SNI/Host 仍用 url 域名（CGNAT 域名解析污染绕行）。
    pub resolve: Option<IpAddr>,
}

impl std::fmt::Debug for ConnectOpts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectOpts")
            .field("url", &self.url)
            .field("ticket", &"<redacted>")
            .field("hint_mbps", &self.hint_mbps)
            .field("resolve", &self.resolve)
            .finish()
    }
}

/// Transport 层错误（§3.9 逐字变体集）。
#[derive(Debug)]
pub enum TransportError {
    /// WS 升级失败（HTTP/TLS 面）。
    Upgrade(String),
    /// E2E Noise 握手失败/超时——硬失败不降级明文（R5）。
    Handshake(String),
    /// 本地信用不足拒绝（发送窗口耗尽且等待超时——R2 溢出的前置防线）。
    Credit,
    /// 中继协议关（§3.5 注册表 4000-4008 映射）。
    Closed(CloseCode),
    /// 底层 IO 错误（含传输态解密失败 = 密文失步/篡改，硬失败）。
    Io(io::Error),
    /// 非 E2E 握手域的通用超时（TCP 拨号 / 空闲看门狗 R1-RA16）。
    Timeout,
}

impl TransportError {
    /// 映射到 [`io::Error`]：AsyncRead/AsyncWrite 面只能表达 io::Error，
    /// 精确的 [`TransportError`]（尤其 `Closed` 的 CloseCode）经实现方具体类型取回
    /// （transport-relay 的 `RelayConn::take_error`）。
    pub fn to_io(&self) -> io::Error {
        match self {
            TransportError::Upgrade(m) => io::Error::other(format!("upgrade failed: {m}")),
            TransportError::Handshake(m) => io::Error::other(format!("e2e handshake failed: {m}")),
            // 本地先拒：连接未死于服务端记账，但写侧已不可用，对调用方呈现为中止
            TransportError::Credit => io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "credit exhausted (local reject before send)",
            ),
            TransportError::Closed(cc) => io::Error::new(
                io::ErrorKind::ConnectionAborted,
                format!("relay closed: {}({})", cc.name(), cc.hex()),
            ),
            TransportError::Io(e) => io::Error::new(e.kind(), e.to_string()),
            TransportError::Timeout => io::Error::new(io::ErrorKind::TimedOut, "transport timeout"),
        }
    }
}

impl From<TransportError> for io::Error {
    fn from(e: TransportError) -> io::Error {
        e.to_io()
    }
}

impl From<io::Error> for TransportError {
    fn from(e: io::Error) -> TransportError {
        TransportError::Io(e)
    }
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TransportError::Upgrade(m) => write!(f, "upgrade failed: {m}"),
            TransportError::Handshake(m) => write!(f, "e2e handshake failed: {m}"),
            TransportError::Credit => write!(f, "credit exhausted (local reject)"),
            TransportError::Closed(cc) => write!(f, "relay closed: {}({})", cc.name(), cc.hex()),
            TransportError::Io(e) => write!(f, "io error: {e}"),
            TransportError::Timeout => write!(f, "transport timeout"),
        }
    }
}

impl std::error::Error for TransportError {}

// 手写 PartialEq 供测试/调用方精确断言 Closed(CloseCode)：
// io::Error 不实现 PartialEq，按 kind+message 等价比较。
impl PartialEq for TransportError {
    fn eq(&self, other: &Self) -> bool {
        use TransportError::*;
        match (self, other) {
            (Upgrade(a), Upgrade(b)) | (Handshake(a), Handshake(b)) => a == b,
            (Credit, Credit) | (Timeout, Timeout) => true,
            (Closed(a), Closed(b)) => a == b,
            (Io(a), Io(b)) => a.kind() == b.kind() && a.to_string() == b.to_string(),
            _ => false,
        }
    }
}

/// 连接统计（§3.9 逐字字段）。
///
/// 口径 = WS 层收发的**数据消息**字节：CREDIT 8B 帧不计（与 §3.4 计量同口径，R1-RA12）；
/// 计数域 = 密文域（含 Noise tag 与 E2E 握手消息——R2-RB1），故可与中继
/// `relay_leg_bytes_total` 对账（有界区间口径）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ConnStats {
    pub bytes_in: u64,
    pub bytes_out: u64,
}

/// 一条已建立的连接：机密、认证的字节流 + 统计（§3.9 逐字；dyn 兼容，Box<dyn TransportConn>）。
pub trait TransportConn: AsyncRead + AsyncWrite {
    fn stats(&self) -> ConnStats;
}

/// Transport 工厂面（§3.9 逐字）。
///
/// 裁定（T7 报告记录项）：async trait 形态用 RPITIT（原生 async fn in trait，Rust ≥1.75），
/// 不引 async_trait——本 trait 无 `dyn Transport` 用例（工厂都是具体类型），
/// RPITIT 免去每次 connect 的 Box 装箱；allow 该 lint 即上述裁定的机械落点。
#[allow(async_fn_in_trait)]
pub trait Transport {
    async fn connect(&self, opts: ConnectOpts) -> Result<Box<dyn TransportConn>, TransportError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// io::Error 降维映射的 Kind 断言（AsyncRead/AsyncWrite 消费面依赖此行为）
    #[test]
    fn transport_error_to_io_kind_mapping() {
        assert_eq!(
            TransportError::Closed(CloseCode::PeerGone).to_io().kind(),
            io::ErrorKind::ConnectionAborted
        );
        assert_eq!(
            TransportError::Credit.to_io().kind(),
            io::ErrorKind::ConnectionAborted
        );
        assert_eq!(
            TransportError::Timeout.to_io().kind(),
            io::ErrorKind::TimedOut
        );
        // Closed 的 io 文案须含注册表专名（G4：日志只记名不记值）
        let msg = TransportError::Closed(CloseCode::SessionExpired)
            .to_io()
            .to_string();
        assert!(msg.contains("SESSION_EXPIRED"), "{msg}");
    }

    /// Display 面含 close 名与 4 位小写 hex（与 wire crate `hex()` 同构）
    #[test]
    fn transport_error_display_includes_registry_name() {
        let e = TransportError::Closed(CloseCode::CreditOverflow);
        assert_eq!(e.to_string(), "relay closed: CREDIT_OVERFLOW(0fa0)");
        assert_eq!(TransportError::Timeout.to_string(), "transport timeout");
    }

    /// Debug 面不得泄露 ticket 明文（G4）：ticket 打 `"<redacted>"`，其余字段照常
    #[test]
    fn connect_opts_debug_redacts_ticket() {
        let opts = ConnectOpts {
            url: "wss://host/m2relay/pair".into(),
            ticket: "super-secret-jwt".into(),
            hint_mbps: Some(500),
            resolve: None,
        };
        let dbg = format!("{opts:?}");
        assert!(!dbg.contains("super-secret-jwt"), "{dbg}");
        assert!(dbg.contains("<redacted>"), "{dbg}");
        assert!(dbg.contains("wss://host/m2relay/pair"), "{dbg}");
        assert!(dbg.contains("Some(500)"), "{dbg}");
    }
}
