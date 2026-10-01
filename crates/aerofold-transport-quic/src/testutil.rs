//! 测试/探针专用工具（U-M2-05 T3；litmus P21）——**生产路径禁用**。
//!
//! 供本 crate 12 个 controller 具名测试与 T4 quicprobe selftest 跨 crate 消费：
//! - [`DuplexConn`]：`tokio::io::duplex` → `TransportConn` 适配器，`stats()` 自计数
//!   **应用字节**，与 PathController 计数域同口径（R1-F5/F17：relay 的 ConnStats 是
//!   密文域——含 Noise tag，跨路径比对必错，故内存 relay 侧同样自计数）。
//! - 打洞 socket 注入注册表：`PathControllerOpts` 无 bind 字段（litmus P16 钉死
//!   生产默认自绑 `0.0.0.0:0`），而测试/探针必须在 start 前**互知对端打洞地址**
//!   才能填 `peers`——以 sid 预注册预绑定 socket 解决；未注册 = 生产默认路径不受影响。

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::task::{Context, Poll};

use aerofold_transport::{ConnStats, TransportConn};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// 内存双工连接：包装 `tokio::io::DuplexStream`，实现 TransportConn（stats=应用字节自计数）。
pub struct DuplexConn {
    inner: tokio::io::DuplexStream,
    bytes_in: AtomicU64,
    bytes_out: AtomicU64,
}

/// 建一对内存 relay 连接（buf=duplex 缓冲上限字节；晋升用例建议 ≥128KiB——
/// 防止「写阻塞误判为冻结 backpressure」的测试噪声）。
pub fn memory_relay_pair(
    buf: usize,
) -> (Box<dyn TransportConn + Send>, Box<dyn TransportConn + Send>) {
    let (a, b) = tokio::io::duplex(buf);
    (Box::new(DuplexConn::new(a)), Box::new(DuplexConn::new(b)))
}

impl DuplexConn {
    fn new(inner: tokio::io::DuplexStream) -> Self {
        Self {
            inner,
            bytes_in: AtomicU64::new(0),
            bytes_out: AtomicU64::new(0),
        }
    }
}

impl AsyncRead for DuplexConn {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let poll = Pin::new(&mut self.inner).poll_read(cx, buf);
        // 只在成功且实际填充时累加——与 controller/QuicConn 同款应用字节口径
        if let Poll::Ready(Ok(())) = &poll {
            let added = (buf.filled().len() - before) as u64;
            self.bytes_in.fetch_add(added, Ordering::Relaxed);
        }
        poll
    }
}

impl AsyncWrite for DuplexConn {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let poll = Pin::new(&mut self.inner).poll_write(cx, buf);
        // 按实际受理字节数计数（部分写由 write_all 循环补齐，累计仍精确）
        if let Poll::Ready(Ok(n)) = &poll {
            self.bytes_out.fetch_add(*n as u64, Ordering::Relaxed);
        }
        poll
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

impl TransportConn for DuplexConn {
    fn stats(&self) -> ConnStats {
        ConnStats {
            bytes_in: self.bytes_in.load(Ordering::Relaxed),
            bytes_out: self.bytes_out.load(Ordering::Relaxed),
        }
    }
}

// ---------- 打洞 socket 注入注册表（测试/探针专用） ----------

fn registry() -> &'static Mutex<HashMap<String, std::net::UdpSocket>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, std::net::UdpSocket>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 预注册打洞 socket（测试/探针专用）：PathController start 时按 sid 取用（取即移除）。
/// sid 须测试内唯一——未取用（FPX 失败不启动 punch）的注册项残留至进程结束。
pub fn inject_punch_socket(sid: &str, sock: std::net::UdpSocket) {
    registry()
        .lock()
        .expect("punch socket registry poisoned")
        .insert(sid.to_string(), sock);
}

/// 取用预注册 socket（controller 消费面；未注册 → 生产默认自绑 0.0.0.0:0）。
pub fn take_punch_socket(sid: &str) -> Option<std::net::UdpSocket> {
    registry()
        .lock()
        .expect("punch socket registry poisoned")
        .remove(sid)
}

/// 预绑定一对 `127.0.0.1:0` 打洞 socket——loopback 测试的候选地址来源（地址互知）。
pub fn prebound_punch_pair() -> (std::net::UdpSocket, std::net::UdpSocket) {
    (
        std::net::UdpSocket::bind("127.0.0.1:0").expect("bind punch a"),
        std::net::UdpSocket::bind("127.0.0.1:0").expect("bind punch b"),
    )
}
