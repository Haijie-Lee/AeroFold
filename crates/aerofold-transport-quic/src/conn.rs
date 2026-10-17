//! QUIC 连接与端点工厂（U-M2-05 T1；契约矩阵 conn.rs 段）。
//!
//! 形态：`QuicConn` 包装 `quinn::Connection` 的单条双向流（client=open_bi /
//! server=accept_bi，本单元约定 stream 0=数据流），实现 AsyncRead+AsyncWrite+stats，
//! 计数域=该流应用字节自计数（litmus P9）。工厂 `endpoint_from_socket` 在给定
//! std UdpSocket 上建端点（打洞 socket 原样交出，NAT 映射不换——R3 构造约束）。

use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};

use aerofold_transport::{ConnStats, TransportConn, TransportError};
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::controller::{QUIC_IDLE_TIMEOUT, QUIC_KEEP_ALIVE};
use crate::identity::{pin_verifier, Identity, ALPN};

/// 单条双向流上的连接：持有 conn 使流生命周期与连接绑定，
/// send/recv 直通 quinn 的 tokio AsyncWrite/AsyncRead 原语。
pub struct QuicConn {
    conn: quinn::Connection,
    send: quinn::SendStream,
    recv: quinn::RecvStream,
    // 契约矩阵记作 "in/out: AtomicU64"——`in` 是 Rust 关键字，落码字节域名 bytes_in/out（R8 勘误）
    bytes_in: AtomicU64,
    bytes_out: AtomicU64,
}

impl QuicConn {
    /// 底层 quinn 连接句柄（T3 controller 经此开 stream 1 控制流，FREEZE/ACK 专用）。
    pub fn connection(&self) -> &quinn::Connection {
        &self.conn
    }
}

/// 流建立：is_client=true→open_bi（流索引 0）/ false→accept_bi（契约矩阵 litmus P9）。
/// 双端对称各调一次，构造即完成 stream 0 的建立。
pub async fn accept_or_open(
    conn: quinn::Connection,
    is_client: bool,
) -> Result<QuicConn, TransportError> {
    let (mut send, mut recv) = if is_client {
        conn.open_bi().await
    } else {
        conn.accept_bi().await
    }
    .map_err(conn_err_to_transport)?;
    // R8⑥ 公告字节：quinn 0.11.12 中远端流仅在首个 STREAM/RESET 帧到达后才对
    // accept 就绪（流不随 open_bi 公告、write(&[]) 为 no-op——实证探针挂死），
    // 契约「构造即完成流建立」落码=client 构造期写出 1B 公告、server 构造期消费。
    // 公告字节为协议字节：经原始 quinn 流收发、不入 QuicConn 自计数（应用字节域）。
    if is_client {
        // 全限定 tokio trait 调用：quinn 固有 write_all 返回 WriteError 而非 io::Error
        tokio::io::AsyncWriteExt::write_all(&mut send, &[0x00])
            .await
            .map_err(TransportError::Io)?;
    } else {
        let mut announcement = [0u8; 1];
        tokio::io::AsyncReadExt::read_exact(&mut recv, &mut announcement)
            .await
            .map_err(TransportError::Io)?;
    }
    Ok(QuicConn {
        conn,
        send,
        recv,
        bytes_in: AtomicU64::new(0),
        bytes_out: AtomicU64::new(0),
    })
}

/// 建流期错误映射：idle/握手超时归 Timeout（调用方据此走握手截止窗），
/// 其余连接级失败归 Handshake（运行期 IO 经 AsyncRead/AsyncWrite 面呈现为 io::Error）。
fn conn_err_to_transport(e: quinn::ConnectionError) -> TransportError {
    match e {
        quinn::ConnectionError::TimedOut => TransportError::Timeout,
        other => TransportError::Handshake(other.to_string()),
    }
}

/// 在既有 std UdpSocket 上建 QUIC 端点（打洞竞速赢下的 socket 原样入列）。
///
/// - 服务端：单证书 + alpn_protocols 声明 ALPN；expected_fp 不消费
///   （服务端不做 mTLS 客户端 pin 验——信任模型=客户端 pin 服务端，票对/sid 为锚；
///   T7 B 起服务端信任底线增**观察源 remote_address 绑定**——实施面在 strict_direct
///   host accept 臂（Confirmed={confirmed_addr}/Partial=observed 源集，lan-direct 批
///   裁定 1），本工厂配置形态不变；layer_c 双向 pin 评估结论记 T7 Ruling）。
/// - 客户端：pin_verifier(expected_fp) + ALPN + 同一套 TransportConfig；
///   server_name 在 `endpoint.connect(addr, SERVER_NAME)` 时由调用方传入（R8 勘误）。
pub fn endpoint_from_socket(
    sock: std::net::UdpSocket,
    is_server: bool,
    expected_fp: [u8; 32],
    identity: &Identity,
) -> Result<quinn::Endpoint, TransportError> {
    let runtime = quinn::default_runtime().ok_or_else(|| {
        TransportError::Io(io::Error::other("no async runtime available for quinn"))
    })?;
    let endpoint = if is_server {
        // quinn 0.11 的 ServerConfig::with_single_cert 无 ALPN 挂点（R8 勘误）——
        // 自建 rustls::ServerConfig 声明 ALPN 后经 QuicServerConfig::try_from 包进 quinn
        let provider = rustls::crypto::ring::default_provider();
        let mut server_rustls = rustls::ServerConfig::builder_with_provider(provider.into())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .expect("ring provider supports TLS 1.3")
            .with_no_client_auth()
            .with_single_cert(
                vec![identity.cert_der().clone()],
                identity.key_der().clone_key(),
            )
            .map_err(|e| TransportError::Handshake(format!("server cert load failed: {e}")))?;
        // 漏设 ALPN=握手 NoApplicationProtocol（R3-F3）
        server_rustls.alpn_protocols = vec![ALPN.as_bytes().to_vec()];
        let mut server_config = quinn::ServerConfig::with_crypto(Arc::new(
            QuicServerConfig::try_from(server_rustls)
                .map_err(|e| TransportError::Handshake(format!("quic server config: {e}")))?,
        ));
        server_config.transport_config(Arc::new(new_transport_config()));
        quinn::Endpoint::new(
            quinn::EndpointConfig::default(),
            Some(server_config),
            sock,
            runtime,
        )
    } else {
        // 客户端：ring provider builder（litmus P10 单源）+ pin 验证器（不验链不验名）
        let provider = rustls::crypto::ring::default_provider();
        let mut client_rustls = rustls::ClientConfig::builder_with_provider(provider.into())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .expect("ring provider supports TLS 1.3")
            .dangerous()
            .with_custom_certificate_verifier(pin_verifier(expected_fp))
            .with_no_client_auth();
        client_rustls.alpn_protocols = vec![ALPN.as_bytes().to_vec()];
        let mut client_config = quinn::ClientConfig::new(Arc::new(
            QuicClientConfig::try_from(client_rustls)
                .map_err(|e| TransportError::Handshake(format!("quic client config: {e}")))?,
        ));
        client_config.transport_config(Arc::new(new_transport_config()));
        // 客户端形态：端点不带 ServerConfig，默认客户端配置承载 pin/ALPN/传输参数
        let mut endpoint =
            quinn::Endpoint::new(quinn::EndpointConfig::default(), None, sock, runtime)
                .map_err(TransportError::from)?;
        endpoint.set_default_client_config(client_config);
        return Ok(endpoint);
    };
    endpoint.map_err(TransportError::from)
}

/// 共用 TransportConfig：keep_alive(12s) / idle_timeout(30s)（FR-8.17 双阈值）。
fn new_transport_config() -> quinn::TransportConfig {
    let mut tc = quinn::TransportConfig::default();
    tc.keep_alive_interval(Some(QUIC_KEEP_ALIVE));
    tc.max_idle_timeout(Some(
        // 30s 的毫秒值恒在 VarInt 域内，静态不可能失败
        quinn::IdleTimeout::try_from(QUIC_IDLE_TIMEOUT).expect("30s fits VarInt millis"),
    ));
    tc
}

impl AsyncRead for QuicConn {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let poll = Pin::new(&mut self.recv).poll_read(cx, buf);
        // 只在成功且实际填充时累加——应用字节计数域（litmus P9），EOF 零填充不加
        if let Poll::Ready(Ok(())) = &poll {
            let added = (buf.filled().len() - before) as u64;
            self.bytes_in.fetch_add(added, Ordering::Relaxed);
        }
        poll
    }
}

impl AsyncWrite for QuicConn {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        // 显式走 tokio trait 方法（quinn 还有同名固有 poll_write，返回 WriteError 而非 io::Error）
        let poll = tokio::io::AsyncWrite::poll_write(Pin::new(&mut self.send), cx, buf);
        // 按 quinn 实际受理字节数计数（部分写时 write_all 循环补齐，累计仍精确）
        if let Poll::Ready(Ok(n)) = &poll {
            self.bytes_out.fetch_add(*n as u64, Ordering::Relaxed);
        }
        poll
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        tokio::io::AsyncWrite::poll_flush(Pin::new(&mut self.send), cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        // shutdown=FIN（graceful 关发送侧），连接本身不被 close
        tokio::io::AsyncWrite::poll_shutdown(Pin::new(&mut self.send), cx)
    }
}

impl TransportConn for QuicConn {
    fn stats(&self) -> ConnStats {
        ConnStats {
            bytes_in: self.bytes_in.load(Ordering::Relaxed),
            bytes_out: self.bytes_out.load(Ordering::Relaxed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::Identity;
    use aerofold_transport::TransportConn;

    /// T1 具名测试 4：本机 Endpoint 对拨，1KiB 回显逐字节相等。
    #[tokio::test]
    async fn quic_conn_echo_loopback() {
        let (client_ep, server_ep, server_addr) = loopback_pair();
        let server = tokio::spawn(async move {
            let incoming = server_ep.accept().await.expect("incoming");
            let conn = incoming.await.expect("connection");
            let mut qconn = accept_or_open(conn, false).await.expect("server accept_bi");
            let mut buf = [0u8; 1024];
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            qconn.read_exact(&mut buf).await.expect("server read");
            qconn.write_all(&buf).await.expect("server echo");
            qconn.flush().await.expect("server flush");
            // 不立即 drop：QuicConn 持最后一个 Connection 句柄，先 drop 会触发 quinn
            // 自动 ApplicationClose，抢在客户端读走回显前杀流（红轮实证）——等对端收尾
            wait_peer_close(&mut qconn).await;
        });

        let conn = client_ep
            .connect(server_addr, crate::identity::SERVER_NAME)
            .expect("connect")
            .await
            .expect("client handshake");
        let mut qconn = accept_or_open(conn, true).await.expect("client open_bi");
        let data: Vec<u8> = (0..1024u32).map(|i| (i % 251) as u8).collect();
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        qconn.write_all(&data).await.expect("client write");
        qconn.flush().await.expect("client flush");
        let mut echoed = vec![0u8; data.len()];
        qconn.read_exact(&mut echoed).await.expect("client read");
        assert_eq!(echoed, data, "echo must be byte-identical");
        // 客户端收尾（FIN+drop 句柄）放行服务端的 wait_peer_close，再收任务
        qconn.shutdown().await.expect("client shutdown");
        drop(qconn);
        drop(client_ep);
        server.await.expect("server task");
    }

    /// T1 具名测试 5：echo 后 QuicConn 自计数 bytes_in/out == 1024（计数域=stream 0 应用字节）。
    #[tokio::test]
    async fn quic_conn_stats_counting() {
        let (client_ep, server_ep, server_addr) = loopback_pair();
        let server = tokio::spawn(async move {
            let incoming = server_ep.accept().await.expect("incoming");
            let conn = incoming.await.expect("connection");
            let mut qconn = accept_or_open(conn, false).await.expect("server accept_bi");
            let mut buf = [0u8; 1024];
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            qconn.read_exact(&mut buf).await.expect("server read");
            qconn.write_all(&buf).await.expect("server echo");
            qconn.flush().await.expect("server flush");
            let stats = TransportConn::stats(&qconn);
            assert_eq!(stats.bytes_in, 1024, "server bytes_in");
            assert_eq!(stats.bytes_out, 1024, "server bytes_out");
            // 同 echo 测试：等客户端读走回显并收尾，禁先 drop 连接
            wait_peer_close(&mut qconn).await;
        });

        let conn = client_ep
            .connect(server_addr, crate::identity::SERVER_NAME)
            .expect("connect")
            .await
            .expect("client handshake");
        let mut qconn = accept_or_open(conn, true).await.expect("client open_bi");
        let data: Vec<u8> = (0..1024u32).map(|i| (i % 251) as u8).collect();
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        qconn.write_all(&data).await.expect("client write");
        qconn.flush().await.expect("client flush");
        let mut echoed = vec![0u8; data.len()];
        qconn.read_exact(&mut echoed).await.expect("client read");
        assert_eq!(echoed, data);
        let stats = TransportConn::stats(&qconn);
        assert_eq!(stats.bytes_in, 1024, "client bytes_in");
        assert_eq!(stats.bytes_out, 1024, "client bytes_out");
        qconn.shutdown().await.expect("client shutdown");
        drop(qconn);
        drop(client_ep);
        server.await.expect("server task");
    }

    /// T1 具名测试 6：keep_alive(12s)/idle_timeout(30s) 配置生效
    /// （quinn 0.11 TransportConfig 无取值 getter——按 plan 允许的「构造不 panic」档 +
    /// 常量逐字断言，FR-8.17 双阈值）。
    #[tokio::test]
    async fn quic_idle_config_set() {
        assert_eq!(
            crate::controller::QUIC_KEEP_ALIVE,
            std::time::Duration::from_secs(12)
        );
        assert_eq!(
            crate::controller::QUIC_IDLE_TIMEOUT,
            std::time::Duration::from_secs(30)
        );
        let id = Identity::generate().expect("generate");
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind");
        let ep = endpoint_from_socket(sock, false, [0u8; 32], &id).expect("client endpoint builds");
        assert!(ep.local_addr().is_ok(), "endpoint must be bound");
    }

    /// T1 具名测试 7（负向）：客户端钉了错误指纹（第三方身份）→ 握手在证书验证步被拒。
    /// 骨架纪律（首版假绿实证）：服务端必须 accept 推进握手——Incoming 未 await 时服务端
    /// 不发任何 flight，客户端只会空等 30s 拿 Err(TimedOut)，负向断言形同虚设；故此处
    /// 断言锚定「pin 拒证」本体（crypto 域 TransportError + 拒证 reason），排除静默超时。
    #[tokio::test]
    async fn handshake_rejects_wrong_fp() {
        let client_id = Identity::generate().expect("generate client");
        let server_id = Identity::generate().expect("generate server");
        let decoy = Identity::generate().expect("generate decoy");
        let server_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind server");
        let server_addr = server_sock.local_addr().expect("server addr");
        let server_ep =
            endpoint_from_socket(server_sock, true, client_id.fingerprint(), &server_id)
                .expect("server endpoint");
        let server = tokio::spawn(async move {
            let incoming = server_ep.accept().await.expect("incoming");
            // 客户端 pin 拒证后握手中止——服务端侧失败即预期
            let _ = incoming.await;
        });
        // 客户端拿 decoy 指纹当期望 → 服务端证书指纹必不匹配
        let client_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind client");
        let client_ep = endpoint_from_socket(client_sock, false, decoy.fingerprint(), &client_id)
            .expect("client endpoint");
        let verdict = client_ep
            .connect(server_addr, crate::identity::SERVER_NAME)
            .expect("connect")
            .await;
        match verdict {
            Err(quinn::ConnectionError::TransportError(te)) => {
                assert!(
                    te.reason.contains("pinned fingerprint mismatch"),
                    "rejection must come from pin verifier, got: {te}"
                );
            }
            other => panic!("expected crypto TransportError, got {other:?}"),
        }
        server.await.expect("server task");
    }

    /// 服务端等客户端收尾：读到 EOF（FIN）或连接关闭即返回。
    /// red 轮实证的骨架纪律——echo 侧必须等对端读走数据后才能 drop 连接句柄。
    async fn wait_peer_close(qconn: &mut QuicConn) {
        use tokio::io::AsyncReadExt;
        let mut scratch = [0u8; 64];
        loop {
            match qconn.read(&mut scratch).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
    }

    /// 本机对拨双端点：server=with_single_cert+ALPN，client=pin(server fp)+ALPN。
    fn loopback_pair() -> (quinn::Endpoint, quinn::Endpoint, std::net::SocketAddr) {
        let client_id = Identity::generate().expect("generate client");
        let server_id = Identity::generate().expect("generate server");
        let server_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind server");
        let server_addr = server_sock.local_addr().expect("server addr");
        let server_ep =
            endpoint_from_socket(server_sock, true, client_id.fingerprint(), &server_id)
                .expect("server endpoint");
        let client_sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind client");
        let client_ep =
            endpoint_from_socket(client_sock, false, server_id.fingerprint(), &client_id)
                .expect("client endpoint");
        (client_ep, server_ep, server_addr)
    }
}
