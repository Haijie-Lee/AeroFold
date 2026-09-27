//! 探针接收器（U-R-02 T2，plan C-3）：C7 Layer B「发送侧逐候选探测」的对称应答面
//! ——独立 UDP socket 收探测帧、回显、计数，只计数不落盘（FR-9.5 应答侧）。
//!
//! doc 钉（plan §9-0 F3 裁定逐字）：FR-9.5『40B×N』为 SRS 量级描述；线协议复用
//! punch 29B/37B 帧（[`aerofold_transport_quic::punch`] encode/decode 单源）——
//! Layer B 发起侧后续批与本面对齐。
//!
//! 生命周期：挂 answer_start 会话（recv_answer 接线——strict 链前 spawn、run_recv
//! 终态/cancel 臂退出即 Drop abort）；socket 独立自绑 0.0.0.0:0，与 answer 的 punch
//! race socket 无关（race 的 socket 归 endpoint，无插入位——C-3 同裁定）。
//!
//! 安全纪律（plan GC-C）：**回显固定 1:1 禁放大**——每个合法入包至多一个 ACK 回
//! 收包源，无重发/无周期广播/无多播扩散，本模块结构性不存在放大面；tag 不匹配/
//! 畸形/非 Packet 形态一律静默丢弃（punch race 同纪律）。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use aerofold_transport_quic::punch::{decode, encode_ack, PunchAck, Role, Wire};
use tokio::task::JoinHandle;

/// 收包缓冲：punch RECV_BUF 同值（最大法定帧 37B 取 64 留余量；超长 datagram 截断
/// 后必过不了 decode 长度域，归丢弃面）。
const RECV_BUF: usize = 64;

/// 计数全局表：key = session 短号（G4 %.8s，[`crate::recv_answer::short_id`] 单源）。
/// spawn 时登记 Arc 共享计数（应答循环与 probe_counts 命令两端共读）；shutdown 后
/// 条目**保留**——会话 done 后 UI 仍可查终值（recv_answer done_answers 同款进程内
/// 生命周期），同会话重跑整条覆写。
fn registry() -> &'static Mutex<HashMap<String, Arc<AtomicU64>>> {
    static REG: OnceLock<Mutex<HashMap<String, Arc<AtomicU64>>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 探针接收器句柄：持任务 JoinHandle（shutdown/Drop abort）+ 共享计数。
pub struct ProbeResponder {
    handle: Option<JoinHandle<()>>,
    counter: Arc<AtomicU64>,
    sid_short: String,
}

impl ProbeResponder {
    /// 自持 socket 起应答循环（C-3 签名逐字）：recv_from → decode → 形态/tag 双校验
    /// → encode_ack（nonce 回带）send_to 回源 → 计数 +1。socket 归调用方绑定的
    /// 独立 UDP（生产 = recv_answer 自绑 0.0.0.0:0）。
    pub fn spawn(sock: std::net::UdpSocket, expected_tag: [u8; 16], sid_short: String) -> Self {
        let counter = Arc::new(AtomicU64::new(0));
        registry()
            .lock()
            .unwrap()
            .insert(sid_short.clone(), Arc::clone(&counter));
        // std→tokio 转换（from_std 前必须置非阻塞，controller.rs 同序——否则 panic）；
        // 转换失败（fd 耗尽级异常）降级为无循环死句柄：探针属辅助面，禁拖垮 answer 会话
        let io = sock
            .set_nonblocking(true)
            .ok()
            .and_then(|_| tokio::net::UdpSocket::from_std(sock).ok());
        let handle = io.map(|io| {
            let counter = Arc::clone(&counter);
            let tag = expected_tag;
            tokio::spawn(async move {
                // 回显循环（1:1 纪律见模块 doc）：合法 Packet 恰一回 ACK，其余全丢弃
                let mut buf = [0u8; RECV_BUF];
                loop {
                    match io.recv_from(&mut buf).await {
                        Ok((n, src)) => {
                            // decode 失败（长度/魔数/role）/非 Packet 形态/tag 不匹配
                            // 一律静默丢弃：不回包不计数（GC-C 禁放大 + tag 校验面）
                            if let Ok(Wire::Packet(p)) = decode(&buf[..n]) {
                                if p.tag == tag {
                                    let ack = encode_ack(&PunchAck {
                                        tag: p.tag,
                                        role: Role::Guest,
                                        nonce: p.nonce,
                                        echo: p.nonce, // nonce 回带：发送侧以此确认双向可达
                                    });
                                    // 单发不重试：UDP 探针丢包由发送侧下轮探测自愈
                                    if io.send_to(&ack[..], src).await.is_ok() {
                                        counter.fetch_add(1, Ordering::Relaxed);
                                    }
                                }
                            }
                        }
                        // recv 系统级错误：继续循环（瞬时错误面），shutdown 负责终局
                        Err(_) => continue,
                    }
                }
            })
        });
        Self {
            handle,
            counter,
            sid_short,
        }
    }

    /// 本会话已回 ACK 数（共享计数直读，shutdown 后仍可读终值）。
    pub fn counts(&self) -> u64 {
        self.counter.load(Ordering::Relaxed)
    }

    /// 终局（recv_answer run_recv 终态臂接线）：abort 应答循环。计数表条目保留
    /// （probe_counts 仍可查终值）。
    pub fn shutdown(&mut self) {
        if let Some(h) = self.handle.take() {
            h.abort();
        }
    }

    /// 短号（G4 供 probe_counts 命令对账——与 registry 键同域）。
    pub fn sid_short(&self) -> &str {
        &self.sid_short
    }
}

impl Drop for ProbeResponder {
    /// 会话终局兜底（cancel 臂/anyhow 提前返回路径不经过 shutdown 显式调用）：
    /// Drop 即 abort，禁孤儿循环活过 answer 会话（C-3 生命周期裁定）。
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// probe_counts 命令内核（C-4）：按会话短号查全局计数表；无会话/未登记返 0。
/// shutdown 后条目保留 → 会话终态后计数仍可读（registry 注）。
pub fn counts(session_id: &str) -> u64 {
    let short = crate::recv_answer::short_id(session_id);
    registry()
        .lock()
        .unwrap()
        .get(&short)
        .map(|c| c.load(Ordering::Relaxed))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aerofold_transport_quic::punch::{demux_tag, encode_packet, PunchPacket};
    use std::time::Duration;
    use tokio::net::UdpSocket;
    use tokio::time::timeout;

    /// 测试 sid：label 置于前 8 字符内（全局 registry 键 = G4 短号 %.8s，并行测试
    /// 必须短号即互异——纳秒后缀不足以防互踩，recv_answer 手法在此不适用）。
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

    /// 独立 socket 真收发（C-6②）：发 PunchPacket（tag=expected）→ 收 PunchAck
    /// （nonce 回带）→ 计数 1；句柄 counts 与全局 counts 双面一致。
    #[tokio::test]
    async fn echoes_packet_and_counts() {
        let sid = unique_sid("echo");
        let tag = demux_tag(&sid);
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let probe_addr = sock.local_addr().unwrap();
        let mut probe = ProbeResponder::spawn(sock, tag, crate::recv_answer::short_id(&sid));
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
        assert_eq!(counts(&sid), 1, "probe_counts 命令面同值（全局表）");
        probe.shutdown();
    }

    /// tag 不匹配丢弃（C-6②）：异 tag 探测不回包不计数（GC-C tag 校验面）。
    #[tokio::test]
    async fn tag_mismatch_dropped() {
        let sid = unique_sid("mis");
        let tag = demux_tag(&sid);
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let probe_addr = sock.local_addr().unwrap();
        let mut probe = ProbeResponder::spawn(sock, tag, crate::recv_answer::short_id(&sid));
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
        assert_eq!(counts(&sid), 0);
        probe.shutdown();
    }

    /// 1:1 禁放大（C-6②/GC-C）：N 发恰 N 回——畸形字节与 Ack 形态帧混入全丢弃，
    /// 静默窗后确认无第 N+1 回；shutdown 后再探测零回包（生命周期）。
    #[tokio::test]
    async fn one_to_one_no_amplification() {
        let sid = unique_sid("ratio");
        let tag = demux_tag(&sid);
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let probe_addr = sock.local_addr().unwrap();
        let mut probe = ProbeResponder::spawn(sock, tag, crate::recv_answer::short_id(&sid));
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
}
