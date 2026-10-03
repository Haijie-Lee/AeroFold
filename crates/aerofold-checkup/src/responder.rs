//! 体检统一应答器（PC-02 C4B 裁定一）：answer 侧**单 UDP socket 同口分诊**——
//! punch 29B/37B 探测帧（tag 匹配）→ 1:1 回显（Layer B 面，原 probe_responder 职责
//! 全收编）；QUIC 包 → quinn endpoint（Layer C 面）。probe_port 公告位即此口（C1
//! schema 零变、C10 接线形状零变——公告的还是「应答器口」，只是 socket 归属统一）。
//!
//! 挂点 = recv_answer.rs spawn 区（原双应答器同挂点收编为单 spawn）；生命周期不变：
//! 挂 answer_start 面，终局 shutdown/Drop abort 语义保持。
//!
//! 帧分诊判例对齐（recv_answer.rs:373 demux_tag 同族 idiom——首字节/帧形判别 + tag
//! 校验）：punch::decode 帧形（29B/37B + AFP1 魔数）且 tag 同会话 → 回显；其余
//! （QUIC 包/畸形/异 tag/Ack 形态）→ 喂 quinn endpoint，quinn 对非法 QUIC 静默弃
//! ——外部观感与「静默丢弃」等价（零回包零计数）。
//!
//! 安全纪律（C4B 裁定二 + GC-C 成文）：**双向 SPKI pin**——responder 侧强制客户端
//! 证书且 SPKI 公钥点须与会话派生点匹配（layer_c::server_config；错 tag 拒握手，
//! pin 失败连接零字节回灌）；**回灌仅对通过 pin 的连接、总量有界**——每连接 echo
//! 字节上限 [`ECHO_CAP`]，到限静默关流；punch 回显固定 1:1 禁放大（每合法入包至多
//! 一 ACK 回收包源，无重发/无周期广播）。

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll};

use aerofold_transport_quic::punch::{decode, encode_ack, PunchAck, Role, Wire};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::layer_c;

/// 每连接回灌字节上限（C4B 裁定二纵深防御，GC-C 成文）：64 MiB = 深度档 30s ×
/// 合理回灌上界；到限静默关流（serve_conn 直接收臂，连接随 drop 链关闭，禁错误帧
/// 外泄）；echo 仅对通过双向 pin 的连接发生——pin 失败连接根本进不了 serve_conn。
const ECHO_CAP: u64 = 64 * 1024 * 1024;

/// QUIC 入包通道容量：demux 分诊后灌给 endpoint driver 的在途缓冲；满即弃——QUIC
/// 面丢包由其重传自愈，禁无界队列（GC-C 同纪律）。
const QUIC_FEED_CAP: usize = 256;

/// QUIC 单 datagram 上界收包缓冲（max_udp_payload_size 65527 取 64KiB；punch 帧
/// 37B 同被此缓冲承载）。
const RECV_BUF: usize = 64 * 1024;

/// 计数全局表：key = 会话短号（spawn 传入，壳层 recv_answer::short_id %.8s 单源）。
/// spawn 时登记 Arc 共享计数（demux 回显循环与 probe_counts 命令两端共读）；shutdown
/// 后条目**保留**——会话 done 后 UI 仍可查终值（probe_responder 判例迁移同语义），
/// 同会话重跑整条覆写。
fn registry() -> &'static Mutex<HashMap<String, Arc<AtomicU64>>> {
    static REG: OnceLock<Mutex<HashMap<String, Arc<AtomicU64>>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

/// probe_counts 命令内核（原 src-tauri probe_responder::counts 迁移）：按会话短号查
/// 全局计数表；无会话/未登记返 0。shutdown 后条目保留 → 会话终态后计数仍可读。
pub fn probe_counts(session_short: &str) -> u64 {
    registry()
        .lock()
        .unwrap()
        .get(session_short)
        .map(|c| c.load(Ordering::Relaxed))
        .unwrap_or(0)
}

/// 统一应答器句柄：持任务 JoinHandle（shutdown/Drop abort）+ 共享计数。
pub struct UnifiedResponder {
    handle: Option<JoinHandle<()>>,
    counter: Arc<AtomicU64>,
}

impl UnifiedResponder {
    /// 自持 socket 起统一应答器：sock 归调用方绑定的单 UDP（生产 = recv_answer 自绑
    /// 0.0.0.0:0）；session_tag = 会话 punch tag（demux_tag(&sid)，发起侧
    /// CheckupOptions.session_tag 同值）；sid_short = 计数表键（%.8s 短号）。
    pub fn spawn(sock: std::net::UdpSocket, session_tag: [u8; 16], sid_short: String) -> Self {
        spawn_inner(sock, session_tag, sid_short, ECHO_CAP)
    }

    /// 本会话已回 ACK 数（共享计数直读，shutdown 后仍可读终值）。
    pub fn counts(&self) -> u64 {
        self.counter.load(Ordering::Relaxed)
    }

    /// 终局（recv_answer run_recv 终态臂接线）：abort 应答任务（demux 与 accept 同
    /// 任务 select!——一击两落）。计数表条目保留（probe_counts 仍可查终值）。
    pub fn shutdown(&mut self) {
        if let Some(h) = self.handle.take() {
            h.abort();
        }
    }
}

impl Drop for UnifiedResponder {
    /// 会话终局兜底（cancel 臂/anyhow 提前返回路径不经过 shutdown 显式调用）：
    /// Drop 即 abort，禁孤儿应答器活过 answer 会话（probe_responder C-3 同裁定）。
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// spawn 内核（echo_cap 参数化仅供测试缩帽快拍；生产走 [`UnifiedResponder::spawn`]
/// 的 ECHO_CAP）。
fn spawn_inner(
    sock: std::net::UdpSocket,
    session_tag: [u8; 16],
    sid_short: String,
    echo_cap: u64,
) -> UnifiedResponder {
    let counter = Arc::new(AtomicU64::new(0));
    registry()
        .lock()
        .unwrap()
        .insert(sid_short, Arc::clone(&counter));
    // 降级纪律（probe_responder 判例）：socket 转换失败/身份派生失败/端点装配失败 →
    // 死句柄，体检应答属辅助面，禁拖垮 answer 会话
    let handle = layer_c::derive_session_identity(&session_tag)
        .ok()
        .map(|identity| {
            // 计数双面：句柄 counts 与 demux 回显循环共读同槽——async move 前克隆，
            // 原件留句柄（E0382：async move 捕获会整体搬走）
            let counter = Arc::clone(&counter);
            tokio::spawn(async move {
                // std→tokio 转换（from_std 前必须置非阻塞，controller.rs 同序——否则
                // panic）；Arc 共享：demux recv 臂与分诊壳 try_send 臂两端并用
                let io = sock
                    .set_nonblocking(true)
                    .ok()
                    .and_then(|_| tokio::net::UdpSocket::from_std(sock).ok())
                    .map(Arc::new);
                let Some(io) = io else { return };
                let (socket, feed) = DemuxSocket::new(Arc::clone(&io));
                // 端点装配失败 = 本端环境故障：应答面退场（降级纪律同上）
                let Ok(ep) = layer_c::unified_server_endpoint(Arc::new(socket), &identity) else {
                    return;
                };
                // demux 与 accept 同任务 select!：shutdown abort 一击两落，禁孤儿循环
                tokio::select! {
                    _ = demux_loop(io, session_tag, counter, feed) => {}
                    _ = accept_loop(ep, echo_cap) => {}
                }
            })
        });
    UnifiedResponder { handle, counter }
}

/// 分诊循环（recv 单消费者）：punch 29B/37B Packet 帧（tag 匹配）→ 1:1 回 ACK +
/// 计数（Layer B 面，GC-C 禁放大）；其余（QUIC 包/畸形/异 tag/Ack 形态）→ 灌
/// quinn endpoint（Layer C 面，判例对齐见模块 doc）。
async fn demux_loop(
    io: Arc<tokio::net::UdpSocket>,
    tag: [u8; 16],
    counter: Arc<AtomicU64>,
    feed: mpsc::Sender<(Vec<u8>, SocketAddr)>,
) {
    let mut buf = vec![0u8; RECV_BUF];
    loop {
        match io.recv_from(&mut buf).await {
            Ok((n, src)) => {
                // 帧形判别 + tag 校验：合法 Packet 且 tag 同会话才回显
                if let Ok(Wire::Packet(p)) = decode(&buf[..n]) {
                    if p.tag == tag {
                        let ack = encode_ack(&PunchAck {
                            tag: p.tag,
                            role: Role::Guest,
                            nonce: p.nonce,
                            echo: p.nonce, // nonce 回带：发送侧以此确认双向可达
                        });
                        // 单发不重试（probe_responder 判例）：UDP 探针丢包由发送侧
                        // 下轮探测自愈；try_send_to 同步非阻塞（发送缓冲满丢此回包，
                        // 同自愈面，不阻塞分诊循环）
                        if io.try_send_to(&ack[..], src).is_ok() {
                            counter.fetch_add(1, Ordering::Relaxed);
                        }
                        continue;
                    }
                }
                // QUIC 面：满即弃（QUIC_FEED_CAP 注）——重传自愈
                let _ = feed.try_send((buf[..n].to_vec(), src));
            }
            // recv 系统级错误（Windows 先前 send 命中的 ICMP 以 ConnectionReset 落
            // 下一次 recv 上——punch.rs 同判例）：瞬时错误面继续循环，shutdown 负责终局
            Err(_) => continue,
        }
    }
}

/// accept 循环：每连接独立任务；握手失败（含裁定二双向 pin 拒）静默弃——pin 失败
/// 连接零字节回灌（serve_conn 根本不会运行）。
async fn accept_loop(ep: quinn::Endpoint, echo_cap: u64) {
    // endpoint accept 返回 None = 任务 abort 后句柄链 drop——正常收场
    while let Some(incoming) = ep.accept().await {
        tokio::spawn(async move {
            if let Ok(conn) = incoming.await {
                serve_conn(conn, echo_cap).await;
            }
        });
    }
}

/// 单连接服务环：accept_bi → 触发字节定方向 → sink / echo 写（语义见模块 doc）。
/// GC-C 成文：echo 仅对通过双向 pin 的连接发生（握手即强制）、总量有界（echo_cap
/// 到限静默关流）；sink 臂只读不回灌不占账。
async fn serve_conn(conn: quinn::Connection, echo_cap: u64) {
    // 本连接累计回灌字节（裁定二上限账本）
    let mut echoed: u64 = 0;
    loop {
        let Ok((mut send, mut recv)) = conn.accept_bi().await else {
            return; // 连接级失败/关闭：收臂
        };
        // 首数据触发字节（quinn 远端流首数据才对 accept 就绪——conn.rs R8⑥ 同实证）
        let mut trigger = [0u8; 1];
        if recv.read_exact(&mut trigger).await.is_err() {
            continue; // 单流失败不弃连接（下一方向新流）
        }
        match trigger[0] {
            layer_c::TRIGGER_SINK => {
                // sink 到 EOF 丢弃（SendToRecv 对端半侧；只读不存——FR-9.5 应答侧不落盘）
                let mut buf = vec![0u8; layer_c::CHUNK];
                while let Ok(Some(_)) = recv.read(&mut buf).await {}
            }
            layer_c::TRIGGER_ECHO => {
                // 持续写零块直到对端关连接或到限（RecvToSend 对端半侧）；到限静默
                // 关流——FIN 收流（对端读臂 EOF 感知，禁错误帧外泄），连接随 drop
                // 链收场。直接 drop conn 不发 FIN 会让对端读臂吊死到 idle 超时
                // （首跑实证：30s transport 上限下读臂永不 EOF）
                let chunk = vec![0u8; layer_c::CHUNK];
                loop {
                    if echoed >= echo_cap {
                        // 到限静默关流：quinn 0.11 finish = 同步 FIN 标记（对端读臂
                        // EOF 感知，禁错误帧外泄）。FIN 后不立即收臂——立即 return
                        // 会 drop conn → ApplicationClose(0) 打翻对端未读缓冲
                        //（首跑实证：客户端零读即 ApplicationClosed）；挂起等对端
                        // 收尾关连接（measure_direct 收尾恒 close）或 grace 到点
                        // 退场，残余由会话终局 abort 兜底
                        let _ = send.finish();
                        let grace_end = tokio::time::Instant::now() + layer_c::LAYER_C_DUR * 2;
                        loop {
                            match tokio::time::timeout_at(grace_end, conn.accept_bi()).await {
                                Ok(Ok(_)) => continue, // 协议外新流：忽略，继续等终局
                                _ => return,           // 对端 close/断/grace 到点：收场
                            }
                        }
                    }
                    if send.write(&chunk).await.is_err() {
                        return;
                    }
                    echoed += chunk.len() as u64;
                }
            }
            _ => {} // 未知触发 = 协议破坏：弃流不弃连接
        }
    }
}

// ---- 分诊壳 socket（quinn 抽象 socket 面） ----

/// 分诊壳：quinn 端点的入包 = demux_loop 分诊后的通道（QUIC 面只见 QUIC 包），出包
/// 直写共享 socket。Send/Sync：endpoint driver 单任务 poll_recv（Mutex 临界区零
/// await）+ 任意任务 try_send（tokio UdpSocket &self 面并发安全）。
struct DemuxSocket {
    local: SocketAddr,
    sock: Arc<tokio::net::UdpSocket>,
    rx: Mutex<mpsc::Receiver<(Vec<u8>, SocketAddr)>>,
}

impl DemuxSocket {
    fn new(sock: Arc<tokio::net::UdpSocket>) -> (Self, mpsc::Sender<(Vec<u8>, SocketAddr)>) {
        let local = sock.local_addr().expect("bound socket has local addr");
        let (tx, rx) = mpsc::channel(QUIC_FEED_CAP);
        (
            Self {
                local,
                sock,
                rx: Mutex::new(rx),
            },
            tx,
        )
    }
}

impl std::fmt::Debug for DemuxSocket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DemuxSocket")
            .field("local", &self.local)
            .finish_non_exhaustive()
    }
}

impl quinn::AsyncUdpSocket for DemuxSocket {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn quinn::UdpPoller>> {
        // 恒就绪 poller：try_send 走 tokio try_send_to 同步面，WouldBlock（发送缓冲
        // 满）为瞬态——恒就绪让 quinn 快重试即可，无需 OS writability 注册（tokio 无
        // poll 级 writability 公开面、AsyncFd 仅 unix——Windows 主场取此折中）
        Box::pin(ReadyPoller)
    }

    fn try_send(&self, transmit: &quinn::udp::Transmit) -> io::Result<()> {
        // segment_size 恒 None（max_transmit_segments=1 缺省，无 GSO 面）
        self.sock
            .try_send_to(transmit.contents, transmit.destination)
            .map(|_| ())
    }

    fn poll_recv(
        &self,
        cx: &mut Context,
        bufs: &mut [io::IoSliceMut<'_>],
        meta: &mut [quinn::udp::RecvMeta],
    ) -> Poll<io::Result<usize>> {
        let mut rx = self.rx.lock().unwrap();
        match rx.poll_recv(cx) {
            Poll::Ready(Some((data, src))) => {
                let n = data.len().min(bufs[0].len());
                bufs[0][..n].copy_from_slice(&data[..n]);
                meta[0] = quinn::udp::RecvMeta {
                    addr: src,
                    len: n,
                    stride: n,
                    ecn: None,
                    dst_ip: None,
                };
                Poll::Ready(Ok(1))
            }
            Poll::Ready(None) => Poll::Ready(Err(io::Error::other("demux channel closed"))),
            Poll::Pending => Poll::Pending,
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(self.local)
    }
}

/// 恒就绪 writability poller（create_io_poller 注）。
#[derive(Debug)]
struct ReadyPoller;

impl quinn::UdpPoller for ReadyPoller {
    fn poll_writable(self: Pin<&mut Self>, _cx: &mut Context) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layer_c::{self, QuicTarget};
    use crate::{measure_direct, CancellationToken, Direction};
    use aerofold_transport_quic::punch::{
        decode, demux_tag, encode_ack, encode_packet, PunchAck, PunchPacket, Role, Wire,
    };
    use std::time::Duration;
    use tokio::net::UdpSocket;
    use tokio::time::timeout;

    /// 收包缓冲：最大法定帧 37B 取 64 留余量（probe_responder 判例迁移同值）。
    const RECV_BUF: usize = 64;

    /// 真 QUIC 面用例统一守卫窗（防悬挂拖垮套件——probe_interop GUARD 同判例）。
    const GUARD: Duration = Duration::from_secs(20);

    /// 测试 sid：label 置于前 8 字符内（registry 键 = spawn 传入短号，并行测试必须
    /// 短号即互异——probe_responder 判例迁移）。
    fn unique_sid(label: &str) -> String {
        format!(
            "sess-{label}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )
    }

    async fn recv_ack(tester: &UdpSocket, wait: Duration) -> Option<PunchAck> {
        let mut buf = [0u8; RECV_BUF];
        let n = timeout(wait, tester.recv(&mut buf)).await.ok()?.ok()?;
        match decode(&buf[..n]) {
            Ok(Wire::Ack(a)) => Some(a),
            _ => None,
        }
    }

    // ---- Layer B 回显面（纯 UDP loopback 免门控——probe_responder 判例迁移， ----
    // ---- echo 行为不变：回显/计数/禁放大/异 tag 丢弃逐条保真） ----

    /// 独立 socket 真收发：发 PunchPacket（tag=expected）→ 收 PunchAck（nonce 回带）
    /// → 计数 1；句柄 counts 与全局 probe_counts 双面一致。
    #[tokio::test]
    async fn echoes_packet_and_counts() {
        let sid = unique_sid("echo");
        let tag = demux_tag(&sid);
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let probe_addr = sock.local_addr().unwrap();
        let mut probe = UnifiedResponder::spawn(sock, tag, sid[..8].to_string());
        let tester = UdpSocket::bind("127.0.0.1:0").await.unwrap();

        tester
            .send_to(
                &encode_packet(&PunchPacket {
                    tag,
                    role: Role::Host,
                    nonce: 42,
                }),
                probe_addr,
            )
            .await
            .unwrap();
        let ack = recv_ack(&tester, Duration::from_secs(3))
            .await
            .expect("ACK 必达");
        assert_eq!(ack.tag, tag, "ACK tag = 会话 tag");
        assert_eq!(ack.echo, 42, "nonce 回带（双向确认判据）");
        assert_eq!(probe.counts(), 1);
        assert_eq!(
            probe_counts(&sid[..8]),
            1,
            "probe_counts 命令面同值（全局表）"
        );
        probe.shutdown();
    }

    /// tag 不匹配丢弃：异 tag 探测不回包不计数（GC-C tag 校验面；统一口下异 tag
    /// 帧灌入 QUIC 面——quinn 静默弃，外部观感等价零回包）。
    #[tokio::test]
    async fn tag_mismatch_dropped() {
        let sid = unique_sid("mis");
        let tag = demux_tag(&sid);
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let probe_addr = sock.local_addr().unwrap();
        let mut probe = UnifiedResponder::spawn(sock, tag, sid[..8].to_string());
        let tester = UdpSocket::bind("127.0.0.1:0").await.unwrap();

        let other = demux_tag("sess-someone-else");
        assert_ne!(other, tag);
        tester
            .send_to(
                &encode_packet(&PunchPacket {
                    tag: other,
                    role: Role::Host,
                    nonce: 7,
                }),
                probe_addr,
            )
            .await
            .unwrap();
        assert!(
            timeout(Duration::from_millis(300), tester.recv(&mut [0u8; 64]))
                .await
                .is_err(),
            "异 tag 必须零回包"
        );
        assert_eq!(probe.counts(), 0, "异 tag 不计数");
        assert_eq!(probe_counts(&sid[..8]), 0);
        probe.shutdown();
    }

    /// 1:1 禁放大（GC-C）：N 发恰 N 回——畸形字节与 Ack 形态帧混入全丢弃，静默窗后
    /// 确认无第 N+1 回；shutdown 后再探测零回包（生命周期）。
    #[tokio::test]
    async fn one_to_one_no_amplification() {
        let sid = unique_sid("ratio");
        let tag = demux_tag(&sid);
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let probe_addr = sock.local_addr().unwrap();
        let mut probe = UnifiedResponder::spawn(sock, tag, sid[..8].to_string());
        let tester = UdpSocket::bind("127.0.0.1:0").await.unwrap();

        const N: u64 = 5;
        for nonce in 0..N {
            tester
                .send_to(
                    &encode_packet(&PunchPacket {
                        tag,
                        role: Role::Host,
                        nonce,
                    }),
                    probe_addr,
                )
                .await
                .unwrap();
        }
        // 丢弃面混入：畸形（非魔数）+ 合法 Ack 形态帧——均不得触发回包
        tester
            .send_to(b"XXXX-garbage-not-a-frame", probe_addr)
            .await
            .unwrap();
        tester
            .send_to(
                &encode_ack(&PunchAck {
                    tag,
                    role: Role::Host,
                    nonce: 99,
                    echo: 99,
                }),
                probe_addr,
            )
            .await
            .unwrap();

        // 回包全收（回环即时达），500ms 静默窗 = 无第 N+1 回证据
        let mut echoes = 0;
        while let Some(ack) = recv_ack(&tester, Duration::from_millis(500)).await {
            assert_eq!(ack.echo, echoes, "回显序 = 入包 nonce 序（1:1 对账）");
            echoes += 1;
        }
        assert_eq!(echoes, N, "N 发恰 N 回：静默窗收尾即无放大证据");
        assert_eq!(probe.counts(), N);

        probe.shutdown();
        tester
            .send_to(
                &encode_packet(&PunchPacket {
                    tag,
                    role: Role::Host,
                    nonce: 1234,
                }),
                probe_addr,
            )
            .await
            .unwrap();
        assert!(
            timeout(Duration::from_millis(300), tester.recv(&mut [0u8; 64]))
                .await
                .is_err(),
            "shutdown 后零回包（会话终即止）"
        );
        assert_eq!(probe.counts(), N, "shutdown 不清计数（终值可查）");
    }

    // ---- 裁定一主用例（真 QUIC 面，AEROFOLD_LIVE=1 门控，默认 SKIP 显式） ----

    /// 统一 socket 分诊（C4B 裁定一）：同一口——punch 29B 探测帧（tag 匹配）得 1:1
    /// 回显（Layer B 面）+ measure_direct QUIC 握手/双向测速可达（Layer C 面）。
    /// 双应答器双口结构下二者必居其一（公告位两难），同口分诊后两全。
    #[tokio::test]
    async fn unified_socket_demux_punch_and_quic() {
        if std::env::var("AEROFOLD_LIVE").ok().as_deref() != Some("1") {
            eprintln!("SKIP unified_socket_demux_punch_and_quic: 真 QUIC 面需 AEROFOLD_LIVE=1");
            return;
        }
        let sid = unique_sid("demux");
        let tag = demux_tag(&sid);
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind");
        let addr = sock.local_addr().expect("addr");
        let mut responder = UnifiedResponder::spawn(sock, tag, sid[..8].to_string());

        // Layer B 面：punch 探测帧同口回显 + 计数
        let tester = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        tester
            .send_to(
                &encode_packet(&PunchPacket {
                    tag,
                    role: Role::Host,
                    nonce: 42,
                }),
                addr,
            )
            .await
            .unwrap();
        let ack = recv_ack(&tester, Duration::from_secs(3))
            .await
            .expect("同口 punch 回显必达");
        assert_eq!(ack.echo, 42, "nonce 回带（双向确认判据）");
        assert_eq!(responder.counts(), 1, "回显计数同面");

        // Layer C 面：QUIC 握手 + 双向测速同口（测试快拍 1s/方向，生产 30s 走 LAYER_C_DUR）
        let target = QuicTarget {
            addr,
            session_tag: tag,
        };
        let cancel = CancellationToken::new();
        let s2r = timeout(
            GUARD,
            measure_direct(
                &target,
                Direction::SendToRecv,
                Duration::from_secs(1),
                &cancel,
            ),
        )
        .await
        .expect("SendToRecv 必须在守卫窗内完成")
        .expect("SendToRecv 真面测量");
        let r2s = timeout(
            GUARD,
            measure_direct(
                &target,
                Direction::RecvToSend,
                Duration::from_secs(1),
                &cancel,
            ),
        )
        .await
        .expect("RecvToSend 必须在守卫窗内完成")
        .expect("RecvToSend 真面测量");
        assert!(s2r.bytes_total > 0, "SendToRecv 吞吐非零");
        assert!(r2s.bytes_total > 0, "RecvToSend 吞吐非零");
        assert_eq!(s2r.per_second.len(), 30, "恒 30 格（不足补零）");
        assert_eq!(r2s.per_second.len(), 30);
        responder.shutdown();
    }

    // ---- 裁定二负例（真 QUIC 面，AEROFOLD_LIVE=1 门控） ----

    /// 双向 SPKI pin 负例：错 tag 身份连接被拒零回灌。发起方 pin 服务器正确（
    /// expected_point = 真 tag 派生点）、客户端证书 = 异 tag 派生——唯一能拒它的只有
    /// responder 侧双向 pin（服务端验发起方 SPKI 点）；对偶证明 = 真 tag 发起方照常
    /// 全链成功（服务未被污染，错连接握手即拒零流零回灌）。
    #[tokio::test]
    async fn wrong_tag_client_rejected_zero_echo() {
        if std::env::var("AEROFOLD_LIVE").ok().as_deref() != Some("1") {
            eprintln!("SKIP wrong_tag_client_rejected_zero_echo: 真 QUIC 面需 AEROFOLD_LIVE=1");
            return;
        }
        let sid = unique_sid("wtag");
        let tag = demux_tag(&sid);
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind");
        let addr = sock.local_addr().expect("addr");
        let mut responder = UnifiedResponder::spawn(sock, tag, sid[..8].to_string());

        let true_ident = layer_c::derive_session_identity(&tag).expect("true identity");
        let wrong = layer_c::derive_session_identity(&[0x5Au8; 16]).expect("wrong identity");
        assert_ne!(
            true_ident.point, wrong.point,
            "异 tag 必异公钥点（pin 判据可分）"
        );
        // 客户端端点：pin 判据锚 = 真点（服务器侧不被客户端疑拒），出证 = 异 tag 身份
        let csock = std::net::UdpSocket::bind("0.0.0.0:0").expect("client bind");
        let ep =
            layer_c::client_endpoint(csock, true_ident.point, &wrong).expect("client endpoint");
        let connecting = ep
            .connect(addr, aerofold_transport_quic::identity::SERVER_NAME)
            .expect("connect call");
        match timeout(GUARD, connecting).await {
            // TLS 1.3 时序：客户端在服务端验证其证书**前**即可能收场握手——同步
            // Ok(conn) 不代表 pin 放行；拒 = 连接必以错误（alert）收场，等裁决
            Ok(Ok(conn)) => {
                let e = timeout(GUARD, conn.closed())
                    .await
                    .expect("服务端必须在守卫窗内裁决 pin");
                eprintln!("wrong-tag client closed by server pin: {e}");
            }
            Ok(Err(_)) => {} // 握手同步拒（alert 早于客户端收场）
            Err(_) => panic!("握手窗超时（对端无响应≠pin 拒）"),
        }

        // 零回灌对偶证明：真 tag 发起方照常全链（服务未污染）
        let target = QuicTarget {
            addr,
            session_tag: tag,
        };
        let r2s = timeout(
            GUARD,
            measure_direct(
                &target,
                Direction::RecvToSend,
                Duration::from_secs(1),
                &CancellationToken::new(),
            ),
        )
        .await
        .expect("真 tag 测量必须在守卫窗内完成")
        .expect("真 tag 全链必须成功");
        assert!(
            r2s.bytes_total > 0,
            "真 tag 回灌非零（错 tag 零回灌的对偶）"
        );
        responder.shutdown();
    }

    /// 回灌上限到顶关流（裁定二纵深防御）：echo 总量到 echo_cap 即静默关流——读臂
    /// EOF 早于 dur 收场，且回读字节 ≤ cap + 单块（在途块余量）；无上限则读满 dur
    /// 挂到守卫窗炸。测试快拍 cap = 256 KiB（生产 64 MiB 走 ECHO_CAP）。
    #[tokio::test]
    async fn echo_cap_silently_closes_stream() {
        if std::env::var("AEROFOLD_LIVE").ok().as_deref() != Some("1") {
            eprintln!("SKIP echo_cap_silently_closes_stream: 真 QUIC 面需 AEROFOLD_LIVE=1");
            return;
        }
        const TEST_CAP: u64 = 256 * 1024;
        let sid = unique_sid("cap");
        let tag = demux_tag(&sid);
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind");
        let addr = sock.local_addr().expect("addr");
        let mut responder = spawn_inner(sock, tag, sid[..8].to_string(), TEST_CAP);
        let target = QuicTarget {
            addr,
            session_tag: tag,
        };
        // dur 取生产深度档 30s：无上限 = 读满 30s 必挂 guard；有上限 = EOF 提前收场
        let b = timeout(
            GUARD,
            measure_direct(
                &target,
                Direction::RecvToSend,
                crate::layer_c::LAYER_C_DUR,
                &CancellationToken::new(),
            ),
        )
        .await
        .expect("上限关流必须在守卫窗内 EOF（无上限则此处超时）")
        .expect("measure 必须成功");
        assert!(b.bytes_total > 0, "回灌非零");
        assert!(
            b.bytes_total <= TEST_CAP + layer_c::CHUNK as u64,
            "回灌到限必须收手：got {} > cap {} + 单块余量",
            b.bytes_total,
            TEST_CAP
        );
        responder.shutdown();
    }
}
