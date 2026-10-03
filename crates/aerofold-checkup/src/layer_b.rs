//! Layer B 发起侧逐候选探测（plan C3）：ICE 式 paced UDP 探针——单 socket、全局
//! Ta 错峰发包、异步收包匹配、逐候选静默超时、总预算硬顶。
//!
//! 语义红线（plan C3/GC-C 逐字）：
//! - **race 反语义**：禁用 punch::race（建链竞速语义——并行互发+抢 socket 交出）；
//!   本模块新写逐候选 paced 探测，只测可达性不建链、不交 socket。
//! - **禁放大（GC-C）**：每候选恰 [`PROBE_PACKETS`] 包，无确认驱动重发、无风暴；
//!   静默即按窗判死，不发补发包。
//! - **punch_time_ms=纯预测值**：见 [`crate::CandResult::punch_time_ms`] doc 钉
//!   （FR-9.12 端口轮换杀 NAT 映射，「体检即预热」是错觉）。
//!
//! 复用锚与同源：
//! - punch codec 单源复用 = `aerofold_transport_quic::punch` encode/decode——与产品
//!   应答面 probe_responder（client/src-tauri/src/probe_responder.rs:20）同 codec 面，
//!   线协议 29B/37B 帧互通（互喂用例锁死于 src-tauri tests/probe_interop.rs）。
//! - tag 同源 = [`crate::CheckupOptions::session_tag`] 透传，与 probe_responder
//!   expected_tag 同为会话 punch tag（recv_answer.rs:373 demux_tag(&sid)，壳注入）。
//! - 目标口 = 候选 IP + probe_port（探针应答面独立于候选口——probe_responder 自绑
//!   独立 socket，与其 answer punch race socket 无关）。

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;

use aerofold_transport_quic::punch::{decode, encode_packet, PunchPacket, Role, Wire};
use tokio::time::{sleep_until, Instant as TokioInstant};

use crate::cancel::CancellationToken;
use crate::{CandProbe, CandResult};

/// 每候选探针包数（plan 契约逐字；race PACKETS_PER_ROUND 同值 8，语义独立——
/// 此处为逐候选总量硬顶，非竞速轮制）。
pub const PROBE_PACKETS: usize = 8;

/// 逐候选静默窗（契约 2.5s）：首包发出起算，窗内零 ACK → reachable=Some(false)。
const PROBE_TIMEOUT: Duration = Duration::from_millis(2_500);

/// 收包缓冲：punch/probe_responder 同值（最大法定帧 37B 取 64 留余量）。
const RECV_BUF: usize = 64;

/// 生产 Ta（全局发包节拍，契约 50ms 错峰）；run_checkup 注入值。
pub(crate) const LAYER_B_TA: Duration = Duration::from_millis(50);

/// Layer B 总预算硬顶（契约 10s）；到点仍未决的候选 → reachable=None（undetermined）。
pub(crate) const LAYER_B_BUDGET: Duration = Duration::from_secs(10);

/// 逐候选 paced 探测（plan 契约矩阵 Layer B 行逐字签名）。
///
/// 发送序 = round-robin 错峰：第 k 包发给 eligible[k % n]，相邻发送恰隔 ta（绝对
/// 锚 sleep_until，禁相对 sleep 累加漂移——punch.rs 同纪律）。每候选首发起算
/// [`PROBE_TIMEOUT`] 静默窗；ACK echo 命中已发 nonce 即定案 Some(true)（首发→首
/// ACK 为 rtt/punch_time）。总预算 deadline 到点仍未决 → reachable=None。
///
/// 返回 Vec 与入参等长同序。取消语义：cancel 触发即返回已决部分（未决保持 None）——
/// 契约无 Err 位，Cancelled 归因由 run_checkup 查取消位完成，禁静默吞。
pub async fn probe_candidates(
    cands: &[CandProbe],
    tag: [u8; 16],
    ta: Duration,
    deadline: Duration,
    cancel: &CancellationToken,
) -> Vec<CandResult> {
    let mut results: Vec<CandResult> = cands
        .iter()
        .map(|c| CandResult {
            addr: c.addr,
            reachable: None,
            rtt_ms: None,
            punch_time_ms: None,
        })
        .collect();
    // eligible = 有探针口的候选；probe_port=None 不进发送表（零包零计数，reachable
    // 恒 None 归因「未公告」——语义红线：禁放大不只要限包数，也要零废包）
    let eligible: Vec<usize> = cands
        .iter()
        .enumerate()
        .filter(|(_, c)| c.probe_port.is_some())
        .map(|(i, _)| i)
        .collect();
    if eligible.is_empty() || cancel.is_cancelled() {
        return results;
    }
    let sock = match tokio::net::UdpSocket::bind("0.0.0.0:0").await {
        Ok(s) => s,
        // 本端 socket 建不出=环境故障，非任何候选的可达性事实——全体保持 None。
        // 双错罕见残余：run_checkup 已按 Layer A udp_outbound 前置跳过本层
        // （C3 审查 M-2），至此仍 bind 失败=刚才能发现在不能发，budget 归因
        // 由 lib.rs 门控兜住，此处不重复判。
        Err(_) => return results,
    };

    let start = TokioInstant::now();
    let budget_end = start + deadline;
    // 目标口 = 候选 IP + probe_port（候选口≠探针口；unwrap 安全——eligible 已滤 None）
    let dst = |c: &CandProbe| SocketAddr::new(c.addr.ip(), c.probe_port.expect("filtered"));
    // 每候选首发时戳：静默窗与 rtt 的起算锚（首发→首 ACK）
    let mut first_send: Vec<Option<TokioInstant>> = vec![None; cands.len()];
    // echo→候选 配对表：nonce 全会话唯一（基值=进程时钟纳秒，punch.rs 同 idiom）
    let mut nonce_map: HashMap<u64, usize> = HashMap::new();
    let mut nonce = system_nanos();
    let total_sends = eligible.len() * PROBE_PACKETS;
    let mut sent = 0usize;
    let mut buf = [0u8; RECV_BUF];

    loop {
        let pending = eligible.iter().any(|&i| results[i].reachable.is_none());
        // 全部候选已决且发包完毕 → 收工（不等预算/静默窗；禁放大总量恰为 候选数×8）
        if sent >= total_sends && !pending {
            break;
        }
        // 下一事件时点全部自绝对锚推导（sleep_until，禁相对 sleep 累加漂移）
        let next_send_at = (sent < total_sends).then(|| start + ta * (sent as u32));
        let next_timeout_at = eligible
            .iter()
            .filter(|&&i| results[i].reachable.is_none())
            .filter_map(|&i| first_send[i].map(|t| (t + PROBE_TIMEOUT, i)))
            .min()
            .map(|(t, _)| t);
        let wake_at = [next_send_at, next_timeout_at, Some(budget_end)]
            .into_iter()
            .flatten()
            .min()
            .expect("budget_end always present");

        let recv = sock.recv_from(&mut buf);
        tokio::select! {
            _ = cancel.cancelled() => {
                // 契约无 Err 位：未决保持 None 返回已决部分；Cancelled 归因在 run_checkup
                return results;
            }
            r = recv => {
                // Windows 陷阱：send 命中的 ICMP 不可达以 ConnectionReset 落在下一次
                // recv 上（punch.rs 同判例）——环境噪声，静默继续
                let (n, _) = match r {
                    Ok(v) => v,
                    Err(_) => continue,
                };
                // 收包匹配=punch codec decode + tag 校验 + echo 命中已发 nonce（防假通，
                // race Review Focus #1 同判据）；首 ACK 定案，迟到 ACK 忽略
                if let Ok(Wire::Ack(a)) = decode(&buf[..n]) {
                    if a.tag == tag {
                        if let Some(&idx) = nonce_map.get(&a.echo) {
                            if results[idx].reachable.is_none() {
                                // rtt=首发→首 ACK echo；punch_time_ms 同测量值（纯预测，
                                // 语义钉在 CandResult::punch_time_ms doc）
                                let rtt = first_send[idx]
                                    .map(|t| t.elapsed().as_millis() as u32)
                                    .unwrap_or(0);
                                results[idx] = CandResult {
                                    addr: cands[idx].addr,
                                    reachable: Some(true),
                                    rtt_ms: Some(rtt),
                                    punch_time_ms: Some(rtt),
                                };
                            }
                        }
                    }
                }
            }
            _ = sleep_until(wake_at) => {
                let now = TokioInstant::now();
                if now >= budget_end {
                    // 总预算硬顶：仍未决 → None（undetermined）；budget_exhausted 由
                    // run_checkup 按「probe_port=Some 且 reachable=None」派生
                    break;
                }
                // 逐候选静默超时：first_send+2.5s 到点零 ACK → Some(false)
                for &i in &eligible {
                    if results[i].reachable.is_none() {
                        if let Some(t) = first_send[i] {
                            if now >= t + PROBE_TIMEOUT {
                                results[i] = CandResult {
                                    addr: cands[i].addr,
                                    reachable: Some(false),
                                    rtt_ms: None,
                                    punch_time_ms: None,
                                };
                            }
                        }
                    }
                }
                // 节拍发包：恰发 sent 序号一包（round-robin 错峰，相邻发送隔 ta）；
                // 已决候选照发——每候选恰 8 包是总量硬顶，禁确认驱动的提前停发
                if sent < total_sends && now >= start + ta * (sent as u32) {
                    let idx = eligible[sent % eligible.len()];
                    if first_send[idx].is_none() {
                        first_send[idx] = Some(now);
                    }
                    nonce += 1;
                    nonce_map.insert(nonce, idx);
                    let frame =
                        encode_packet(&PunchPacket { tag, role: Role::Host, nonce });
                    // 单发不重试：UDP 探针丢包由后续节拍包自愈（probe_responder 同纪律）；
                    // send 错误不致命——候选走静默窗判死（Layer A udp_outbound 已先挡环境级阻断）
                    let _ = sock.send_to(&frame, dst(&cands[idx])).await;
                    sent += 1;
                }
            }
        }
    }
    results
}

/// nonce 基值：UNIX 纪元纳秒（punch.rs system_nanos 同 idiom；时钟回拨退化取 0——
/// nonce 只需会话内唯一，不依赖绝对值）。
fn system_nanos() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aerofold_transport_quic::punch::{encode_ack, PunchAck};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Instant as StdInstant;

    /// mock 应答端（probe_responder 同协议手卷面）：合法 PUNCH 计数+打接收时戳；
    /// reply=true 回 punch ACK（echo=nonce 回带），reply=false 只吞不回（静默候选）。
    /// 计数语义 = 已处理完的入包数（send_to 返回 ≠ 接收侧已计数，见 await_count）。
    async fn spawn_mock(
        tag: [u8; 16],
        reply: bool,
    ) -> (SocketAddr, Arc<AtomicU64>, Arc<Mutex<Vec<StdInstant>>>) {
        let sock = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind mock");
        let addr = sock.local_addr().expect("mock addr");
        let count = Arc::new(AtomicU64::new(0));
        let stamps = Arc::new(Mutex::new(Vec::new()));
        let (c2, s2) = (Arc::clone(&count), Arc::clone(&stamps));
        tokio::spawn(async move {
            let mut buf = [0u8; RECV_BUF];
            loop {
                let (n, src) = match sock.recv_from(&mut buf).await {
                    Ok(v) => v,
                    Err(_) => continue,
                };
                if let Ok(Wire::Packet(p)) = decode(&buf[..n]) {
                    if p.tag == tag {
                        {
                            let mut st = s2.lock().unwrap();
                            st.push(StdInstant::now());
                        }
                        c2.fetch_add(1, Ordering::Relaxed);
                        if reply {
                            let ack = encode_ack(&PunchAck {
                                tag,
                                role: Role::Guest,
                                nonce: p.nonce,
                                echo: p.nonce, // nonce 回带：发起侧 echo 命中判据
                            });
                            let _ = sock.send_to(&ack[..], src).await;
                        }
                    }
                }
            }
        });
        (addr, count, stamps)
    }

    /// 计数收敛等待：发送侧 send_to 返回 ≠ 接收侧已处理（同运行时调度窗，互喂
    /// probe_interop 实证：直读恰差 1 包）——有界轮询至期望值，禁放大锚不被
    /// 调度抖动打歪。
    async fn await_count(c: &AtomicU64, want: u64) {
        let end = StdInstant::now() + Duration::from_secs(2);
        while c.load(Ordering::Relaxed) < want && StdInstant::now() < end {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// plan C3 ①具名用例：reachable/静默超时/未公告/禁放大/Ta 节拍/undetermined
    /// 六断言面（brief ①逐字：rtt 有值、静默 2.5s Some(false)、deadline 先耗尽
    /// None、包计数=候选数×8、首包间最小间隔≥Ta-slop）。
    #[tokio::test]
    async fn probe_candidates_paces_and_times_out() {
        let tag = [0x5Au8; 16];
        let (addr_a, count_a, stamps_a) = spawn_mock(tag, true).await;
        let (addr_b, count_b, stamps_b) = spawn_mock(tag, true).await;
        let (addr_s, count_s, _stamps_s) = spawn_mock(tag, false).await; // 静默候选
        let (addr_none, count_none, _stamps_n) = spawn_mock(tag, true).await; // 未公告候选的目标——必须零包

        // addr 口全用占位 9（discard）：目标口钉死 = probe_port——候选口≠探针口
        // （probe_responder 自绑独立 socket），此断言面锁死发起侧取口语义
        let probe = |port: u16| CandProbe {
            addr: SocketAddr::from(([127, 0, 0, 1], 9)),
            probe_port: Some(port),
        };
        let cands = vec![
            probe(addr_a.port()),
            probe(addr_b.port()),
            probe(addr_s.port()),
            CandProbe {
                addr: addr_none,
                probe_port: None,
            },
        ];
        let ta = Duration::from_millis(20); // 测试快拍（生产 50ms 走 run_checkup 注入）
        let cancel = CancellationToken::new();

        let t0 = StdInstant::now();
        let results = probe_candidates(&cands, tag, ta, Duration::from_secs(10), &cancel).await;
        let elapsed = t0.elapsed();

        // ① 应答候选：reachable=Some(true)，rtt 有值；punch_time_ms=同测量值（纯预测契约）
        for i in [0usize, 1] {
            assert_eq!(results[i].reachable, Some(true), "cand{i}");
            assert!(results[i].rtt_ms.is_some(), "cand{i} rtt must be set");
            assert_eq!(results[i].punch_time_ms, results[i].rtt_ms, "cand{i}");
        }
        // ② 静默候选：恰在逐候选 2.5s 窗上 Some(false)（总预算 10s 未耗尽）
        assert_eq!(results[2].reachable, Some(false));
        assert_eq!(results[2].rtt_ms, None);
        assert!(
            elapsed >= PROBE_TIMEOUT,
            "silent must respect 2.5s window, took {elapsed:?}"
        );
        assert!(
            elapsed < PROBE_TIMEOUT + Duration::from_secs(2),
            "must not overshoot window, took {elapsed:?}"
        );
        // ③ probe_port=None：不发包不计数，reachable=None 归因「未公告」
        assert_eq!(results[3].reachable, None);
        assert_eq!(results[3].rtt_ms, None);
        assert_eq!(results[3].punch_time_ms, None);
        assert_eq!(count_none.load(Ordering::Relaxed), 0, "未公告候选零发包");
        // ④ 禁放大锚：每候选恰 PROBE_PACKETS 包（含静默口；mock 端计数锁死——
        // 先等计数收敛，发送侧 send_to 返回 ≠ 接收侧已处理）
        await_count(&count_a, PROBE_PACKETS as u64).await;
        await_count(&count_b, PROBE_PACKETS as u64).await;
        await_count(&count_s, PROBE_PACKETS as u64).await;
        assert_eq!(count_a.load(Ordering::Relaxed), PROBE_PACKETS as u64);
        assert_eq!(count_b.load(Ordering::Relaxed), PROBE_PACKETS as u64);
        assert_eq!(count_s.load(Ordering::Relaxed), PROBE_PACKETS as u64);
        // ⑤ Ta 节拍：相邻候选首包间隔 ≥ ta-slop（slop=半拍，吃回环接收侧调度抖动）
        let slop = ta / 2;
        let first_a = stamps_a.lock().unwrap()[0];
        let first_b = stamps_b.lock().unwrap()[0];
        let gap = if first_b > first_a {
            first_b - first_a
        } else {
            first_a - first_b
        };
        assert!(
            gap >= ta - slop,
            "first-packet spacing {gap:?} must be ≥ ta-slop"
        );
        // 全发送相位：3 eligible×8 包 round-robin，mock_a 末包在第 21 拍——跨 21ta 禁突发
        // （守卫作用域收窄：MutexGuard 禁跨 await——clippy await_holding_lock 判例）。
        // slop=整拍：stamps 是 mock 接收侧时戳，首包到达抖动（并行负载实测 ~13ms）
        // 会压缩量程——发送侧绝对锚保证真 span≥21ta，此处容忍首戳一拍抖动；
        // 真突发（无节拍）span 塌到 ≪20ta 仍必炸，守卫不损（C3 审查后抖动实证修）。
        let span = {
            let sa = stamps_a.lock().unwrap();
            sa[PROBE_PACKETS - 1] - sa[0]
        };
        assert!(
            span >= ta * 21 - ta,
            "paced span {span:?} must cover 21 slots of {ta:?} (1-slot arrival slop)",
        );

        // ⑥ undetermined：deadline(300ms) 先于逐候选 2.5s 耗尽 → None，且不等满静默窗
        let t1 = StdInstant::now();
        let r2 = probe_candidates(
            &[probe(addr_s.port())],
            tag,
            ta,
            Duration::from_millis(300),
            &cancel,
        )
        .await;
        assert_eq!(r2[0].reachable, None, "budget cut → undetermined");
        assert!(
            t1.elapsed() < PROBE_TIMEOUT,
            "must return at budget, not wait silent window, took {:?}",
            t1.elapsed()
        );
    }
}
