//! UDP 打洞竞速（U-M2-05 T2；契约矩阵 punch.rs 段）。
//!
//! 形态：双端在候选集上并行互发 PUNCH；收到对端 PUNCH 则向**源地址**回 PUNCH_ACK
//! （prflx 学习——对端真实源=收包源，不信候选表）；收到回显本端 nonce 的 ACK 即确认
//! （双向确认防半通挂死——plan Review Focus #1）；竞速赢下的 socket 以 std 形态原样交出
//! （NAT 映射不换——R3 构造约束）。
//!
//! 纪律（litmus P12/P13 逐字）：
//! - 线字节序：魔数 4B 最前 → tag 16B → role 1B u8 → nonce 8B u64BE；ACK 同序后接 echo 8B。
//! - 全程 send_to/recv_from 判源，**禁 connect 形态**（OS 层会过滤异源回包，learnings
//!   docs/learnings/2026-09-25-u-m2-04-udp-env-traps-and-anchor-drift.md §1）。
//! - 节奏：每轮对全部 peer 各发 8 包（100ms 间隔），轮间隔 500ms 自**轮首包**起算。
//!   8 包跨 700ms 必已越过 500ms 锚点，故下一轮在 8 包发完后立即起轮（锚点条件届时已满足）。
//! - 非本 tag / 畸形 / echo 不匹配的包一律静默丢弃，不中断 race。

use std::net::SocketAddr;
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::time::{sleep_until, Instant as TokioInstant};

/// 打洞会话角色（与 relay jwt Role 语义对齐、独立定义——relay 侧为 pub(crate)，跨 crate 不复用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Host = 0,
    Guest = 1,
}

impl Role {
    /// 线上 role 字节只认 0/1，其余归 Malformed（decode 侧判据）。
    fn from_u8(v: u8) -> Option<Role> {
        match v {
            0 => Some(Role::Host),
            1 => Some(Role::Guest),
            _ => None,
        }
    }
}

/// race 失败形态：Timeout=window 尽；Candidates=仅 peers 空入参（全 Err 改判 Io——
/// LAN-02 P1）；Malformed=decode 长度/魔数/截断（litmus P11）；Io=send_to 首错上抛
/// （os 源错文本，macOS 本地网络授权 EHOSTUNREACH 判例）。
// Io(String) 使 Copy 不可派生：消费点已核零 Copy 依赖（strict_direct 仅 format!("{e}")、
// controller 仅 Err(_)、内部均构造值）
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PunchError {
    Timeout,
    Candidates,
    Malformed,
    Io(String),
}

impl std::fmt::Display for PunchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PunchError::Timeout => f.write_str("punch window elapsed"),
            PunchError::Candidates => f.write_str("no viable punch candidate"),
            PunchError::Malformed => f.write_str("malformed punch frame"),
            PunchError::Io(src) => write!(f, "punch send error: {src}"),
        }
    }
}

impl std::error::Error for PunchError {}

/// 线格式魔数（契约矩阵逐字）。
pub const PUNCH_MAGIC: [u8; 4] = *b"AFP1";

/// tag 派生域分隔符：tag = SHA256(b"aerofold-punch-v1" || sid)[0..16]。
const DEMUX_DOMAIN: &[u8] = b"aerofold-punch-v1";

/// PUNCH 帧长 / ACK 帧长：decode 按精确长度分型（datagram 自带边界，29<n<37 必为畸形）。
const PACKET_LEN: usize = 29;
const ACK_LEN: usize = 37;

/// race 节奏常量（契约矩阵 race 纪律数值逐字）。
const PACKETS_PER_ROUND: usize = 8;
const PACKET_INTERVAL: Duration = Duration::from_millis(100);
const ROUND_INTERVAL: Duration = Duration::from_millis(500);

/// 确认后宽限窗（R8⑦）：确认方收到 ACK 即刻退出会让对端的 PUNCH 滞留本端 socket
/// 缓冲无人应答（对端永不确认=必然半通——T3 实证：双端背靠背起 race，先读者
/// 确认退出、后起者 Timeout）。确认后继续 drain 并对 PUNCH 回 ACK 至此窗，
/// 保证对端在其窗口内确认；代价=确认侧固定延后此窗才交出 socket。
const CONFIRM_GRACE: Duration = Duration::from_millis(300);

/// 收包缓冲：最大法定帧 37B，取 64 留余量；超长 datagram 截断后必过不了 decode 长度域。
const RECV_BUF: usize = 64;

/// PUNCH 帧（线格式 29B）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PunchPacket {
    pub tag: [u8; 16],
    pub role: Role,
    pub nonce: u64,
}

/// PUNCH_ACK 帧（线格式 37B = PUNCH 同序 + echo 8B）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PunchAck {
    pub tag: [u8; 16],
    pub role: Role,
    pub nonce: u64,
    pub echo: u64,
}

/// decode 判别面：29B→Packet / 37B→Ack，其余 Err(Malformed)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wire {
    Packet(PunchPacket),
    Ack(PunchAck),
}

/// race 成功产物：竞速赢下的 socket（std 形态原样交出，端口不变）+ 确认的对端真实源地址。
/// 不 derive PartialEq——UdpSocket 不可比较，调用方断言走 confirmed_addr/socket.local_addr。
#[derive(Debug)]
pub struct RaceResult {
    pub socket: std::net::UdpSocket,
    pub confirmed_addr: SocketAddr,
}

/// 会话 tag 派生：SHA256(b"aerofold-punch-v1" || sid)[0..16]（契约矩阵逐字）。
pub fn demux_tag(sid: &str) -> [u8; 16] {
    let mut input = Vec::with_capacity(DEMUX_DOMAIN.len() + sid.len());
    input.extend_from_slice(DEMUX_DOMAIN);
    input.extend_from_slice(sid.as_bytes());
    let digest = ring::digest::digest(&ring::digest::SHA256, &input);
    let mut tag = [0u8; 16];
    tag.copy_from_slice(&digest.as_ref()[..16]);
    tag
}

/// 编码 PUNCH 帧，恰 29B。
pub fn encode_packet(p: &PunchPacket) -> [u8; 29] {
    let mut out = [0u8; PACKET_LEN];
    // 线序（litmus P12）：魔数最前 → tag → role u8 → nonce u64BE
    out[..4].copy_from_slice(&PUNCH_MAGIC);
    out[4..20].copy_from_slice(&p.tag);
    out[20] = p.role as u8;
    out[21..29].copy_from_slice(&p.nonce.to_be_bytes());
    out
}

/// 编码 PUNCH_ACK 帧，恰 37B。
pub fn encode_ack(p: &PunchAck) -> [u8; 37] {
    let mut out = [0u8; ACK_LEN];
    // ACK = PUNCH 同序 + echo u64BE
    out[..4].copy_from_slice(&PUNCH_MAGIC);
    out[4..20].copy_from_slice(&p.tag);
    out[20] = p.role as u8;
    out[21..29].copy_from_slice(&p.nonce.to_be_bytes());
    out[29..37].copy_from_slice(&p.echo.to_be_bytes());
    out
}

/// 解码：长度/魔数/role 字节任一不符 → Err(Malformed)。
pub fn decode(buf: &[u8]) -> Result<Wire, PunchError> {
    // datagram 自带边界：长度必须恰等于帧型长度（29<n<37 与超长均判 Malformed）
    let is_ack = match buf.len() {
        PACKET_LEN => false,
        ACK_LEN => true,
        _ => return Err(PunchError::Malformed),
    };
    if buf[0..4] != PUNCH_MAGIC {
        return Err(PunchError::Malformed);
    }
    let role = Role::from_u8(buf[20]).ok_or(PunchError::Malformed)?;
    let mut tag = [0u8; 16];
    tag.copy_from_slice(&buf[4..20]);
    // try_into 失败按 Malformed 归并而非 expect——decode 吃外部字节，保持零 panic 面
    let nonce = u64::from_be_bytes(buf[21..29].try_into().map_err(|_| PunchError::Malformed)?);
    if !is_ack {
        return Ok(Wire::Packet(PunchPacket { tag, role, nonce }));
    }
    let echo = u64::from_be_bytes(buf[29..37].try_into().map_err(|_| PunchError::Malformed)?);
    Ok(Wire::Ack(PunchAck {
        tag,
        role,
        nonce,
        echo,
    }))
}

/// 短窗竞速：对 `peers` 按节奏互发 PUNCH，双向确认（PUNCH→ACK 回源 + ACK echo 命中）即成功。
///
/// - 成功：`RaceResult.socket` 为入参 socket 的 std 形态（同一 socket，NAT 映射不换）。
/// - `peers` 空 → 立即 `Err(Candidates)`（Candidates 语义残部仅此入点）；存活 peer 全灭
///   （send_to 报错）→ 立即返回，目击过 send 错误时以 Io 替代返回（LAN-02 macOS 本地
///   网络授权 EHOSTUNREACH 判例）。
/// - window 尽 → `Err(Timeout)`；目击过 send 错误时以 Io 替代返回。
pub async fn race(
    sock: UdpSocket,
    tag: [u8; 16],
    role: Role,
    peers: &[SocketAddr],
    window: Duration,
) -> Result<RaceResult, PunchError> {
    if peers.is_empty() {
        // peers 空：立即失败，不耗 window（契约：Candidates）
        return Err(PunchError::Candidates);
    }
    // 存活 peer 表：send_to 报错的 peer 即刻除名（UDP 发送错误=EINVAL/不可达类持久故障；
    // Windows 下对无监听端口的 send 恒成功、ICMP 异步以 ConnectionReset 落在 recv 侧，
    // 故除名不会误杀 NAT 后的哑对端）。全灭时立即返回：目击过 send 错误以 Io 替代
    // （LAN-02 macOS 本地网络授权 EHOSTUNREACH 判例），不等 window。
    let mut alive: Vec<SocketAddr> = peers.to_vec();
    // send_to 首错（LAN-02 P1）：race 失败时随错误链上抛——macOS 本地网络授权缺失的
    // EHOSTUNREACH/os error 65 原被 is_ok() 静默吞掉，终报 Timeout 零信号（learnings 实证）
    let mut first_send_err: Option<std::io::Error> = None;
    // 本端 nonce 空间：基值=进程时钟纳秒（跨会话碰撞可忽略），单调递增；
    // ACK 确认判据 = echo ∈ (base, counter]（恰为本端已发出过的 nonce 全集——防假通）
    let base = system_nanos();
    let mut counter = base;
    let deadline = TokioInstant::now() + window;
    let mut round_start = TokioInstant::now();
    let mut seq: usize = 0;
    let mut buf = [0u8; RECV_BUF];

    loop {
        if TokioInstant::now() >= deadline {
            // match 移动 first_send_err 后即 return，无跨点借用问题（plan A2）
            return Err(match first_send_err {
                Some(e) => PunchError::Io(e.to_string()),
                None => PunchError::Timeout,
            });
        }
        // 下一事件时点全部自锚点推导（anchor-drift 纪律：禁相对 sleep 累加漂移）——
        // 包 seq 目标时点=轮首+seq*100ms；轮间切换点=轮首+500ms（litmus P13 自轮首包起算）
        let next_send = if seq < PACKETS_PER_ROUND {
            round_start + PACKET_INTERVAL * (seq as u32)
        } else {
            round_start + ROUND_INTERVAL
        };
        let wake_at = if next_send < deadline {
            next_send
        } else {
            deadline
        };

        tokio::select! {
            res = sock.recv_from(&mut buf) => {
                // Windows 陷阱：先前 send 命中的 ICMP 不可达以 ConnectionReset 落在下一次 recv 上，
                // 属环境噪声非会话失败（错误态每次 recv 消费一条，不会自旋风暴），静默继续
                let (n, src) = match res {
                    Ok(v) => v,
                    Err(_) => continue,
                };
                match decode(&buf[..n]) {
                    // 收 PUNCH → 向源地址回 ACK（prflx 学习：对端地址以实际发包源为准）
                    Ok(Wire::Packet(p)) if p.tag == tag => {
                        counter += 1;
                        let ack =
                            encode_ack(&PunchAck { tag, role, nonce: counter, echo: p.nonce });
                        // 回执失败不致命：对端下一轮 PUNCH 会再次触发本路径
                        let _ = sock.send_to(&ack, src).await;
                    }
                    // 收 ACK → 双向确认完成；echo 必须命中本端已发 nonce（防假通——Review Focus #1），
                    // confirmed_addr = ACK 源地址（prflx）
                    Ok(Wire::Ack(a)) if a.tag == tag && a.echo > base && a.echo <= counter => {
                        // R8⑦ 确认后宽限：drain 缓冲中的对端 PUNCH 并逐个回 ACK，
                        // 否则对端永不确认（半通）。宽限内忽略非 PUNCH 包。
                        let grace_end = TokioInstant::now() + CONFIRM_GRACE;
                        // clippy while_let_loop：原 loop+match 仅成功臂执行、其余 break，while let 等价改写（语义零变更）
                        while let Ok(Ok((n, grace_src))) =
                            tokio::time::timeout_at(grace_end, sock.recv_from(&mut buf)).await
                        {
                            if let Ok(Wire::Packet(p)) = decode(&buf[..n]) {
                                if p.tag == tag {
                                    counter += 1;
                                    let ack = encode_ack(&PunchAck {
                                        tag,
                                        role,
                                        nonce: counter,
                                        echo: p.nonce,
                                    });
                                    let _ = sock.send_to(&ack, grace_src).await;
                                }
                            }
                        }
                        let std_sock = sock.into_std().map_err(|_| {
                            // into_std 仅在 socket 已失效时失败——按候选失效口径归并
                            // （此刻路径已确认，实务上不可达；非 send_to 首错，不占 Io 判例）
                            PunchError::Candidates
                        })?;
                        return Ok(RaceResult { socket: std_sock, confirmed_addr: src });
                    }
                    // 非本 tag / 畸形 / echo 不匹配：静默丢弃，不中断 race（litmus P13）
                    _ => {}
                }
            }
            _ = sleep_until(wake_at) => {
                if TokioInstant::now() >= deadline {
                    return Err(match first_send_err {
                        Some(e) => PunchError::Io(e.to_string()),
                        None => PunchError::Timeout,
                    });
                }
                if seq >= PACKETS_PER_ROUND {
                    // 下一轮：轮首锚点=当下（上轮 8 包跨 700ms，500ms 轮间隔锚点届时必已越过）
                    round_start = TokioInstant::now();
                    seq = 0;
                }
                counter += 1;
                let frame = encode_packet(&PunchPacket { tag, role, nonce: counter });
                let mut survivors = Vec::with_capacity(alive.len());
                for peer in &alive {
                    match sock.send_to(&frame, *peer).await {
                        Ok(_) => survivors.push(*peer),
                        // 除名 + 记首错（仅记首条——后续错不覆盖，错误链只需一个判例签名）
                        Err(e) => {
                            if first_send_err.is_none() {
                                first_send_err = Some(e);
                            }
                        }
                    }
                }
                alive = survivors;
                if alive.is_empty() {
                    // peers 全 Err：立即失败，不等 window（首错 → Io；None 臂仅类型完备——
                    // alive 空 ⟺ 本轮全部 send 失败 ⟺ first_send_err 恒 Some）
                    return Err(match first_send_err {
                        Some(e) => PunchError::Io(e.to_string()),
                        None => PunchError::Candidates,
                    });
                }
                seq += 1;
            }
        }
    }
}

/// nonce 基值：UNIX 纪元纳秒（时钟回拨退化取 0——nonce 只需会话内单调，不依赖绝对值）。
fn system_nanos() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant as StdInstant;

    // ---------- codec（T2 具名测试 1-4） ----------

    /// T2 具名测试 1：PUNCH 往返 + 线字节序逐字节钉死（litmus P12）。
    #[test]
    fn codec_roundtrip_packet() {
        let p = PunchPacket {
            tag: [7u8; 16],
            role: Role::Guest,
            nonce: 0x0102030405060708,
        };
        let bytes = encode_packet(&p);
        assert_eq!(bytes.len(), 29);
        // 线序：魔数 4B 最前 → tag 16B → role 1B u8 → nonce 8B u64BE
        assert_eq!(&bytes[0..4], &PUNCH_MAGIC);
        assert_eq!(&bytes[4..20], &[7u8; 16]);
        assert_eq!(bytes[20], 1u8, "Guest=1");
        assert_eq!(&bytes[21..29], &0x0102030405060708u64.to_be_bytes());
        match decode(&bytes).expect("decode packet") {
            Wire::Packet(back) => assert_eq!(back, p),
            other => panic!("expected Packet, got {other:?}"),
        }
    }

    /// T2 具名测试 2：ACK 往返 + echo 位字节钉死。
    #[test]
    fn codec_roundtrip_ack() {
        let a = PunchAck {
            tag: [9u8; 16],
            role: Role::Host,
            nonce: 0x1122334455667788,
            echo: 0x99AABBCCDDEEFF00,
        };
        let bytes = encode_ack(&a);
        assert_eq!(bytes.len(), 37);
        assert_eq!(&bytes[0..4], &PUNCH_MAGIC);
        assert_eq!(&bytes[4..20], &[9u8; 16]);
        assert_eq!(bytes[20], 0u8, "Host=0");
        assert_eq!(&bytes[21..29], &0x1122334455667788u64.to_be_bytes());
        // ACK = PUNCH 同序后接 echo 8B u64BE
        assert_eq!(&bytes[29..37], &0x99AABBCCDDEEFF00u64.to_be_bytes());
        match decode(&bytes).expect("decode ack") {
            Wire::Ack(back) => assert_eq!(back, a),
            other => panic!("expected Ack, got {other:?}"),
        }
    }

    /// T2 具名测试 3（负向）：<29B / 截断 ACK / 超长 → Malformed。
    #[test]
    fn codec_rejects_short() {
        let full = encode_packet(&PunchPacket {
            tag: [1; 16],
            role: Role::Host,
            nonce: 9,
        });
        for cut in [0usize, 1, 4, 20, 28] {
            assert_eq!(
                decode(&full[..cut]),
                Err(PunchError::Malformed),
                "len={cut}"
            );
        }
        // 29<n<37 之间=截断 ACK，同样 Malformed（精确长度分型）
        let ack = encode_ack(&PunchAck {
            tag: [1; 16],
            role: Role::Guest,
            nonce: 9,
            echo: 10,
        });
        assert_eq!(decode(&ack[..33]), Err(PunchError::Malformed));
        // 超长帧亦非法（datagram 长度必须恰等于帧长）
        let mut overlong = ack.to_vec();
        overlong.push(0);
        assert_eq!(decode(&overlong), Err(PunchError::Malformed));
    }

    /// T2 具名测试 4（负向）：坏魔数 / 非法 role 字节 → Malformed。
    #[test]
    fn codec_rejects_bad_magic() {
        let mut bad = encode_packet(&PunchPacket {
            tag: [2; 16],
            role: Role::Host,
            nonce: 1,
        });
        bad[0] = b'X';
        assert_eq!(decode(&bad), Err(PunchError::Malformed));

        let mut bad_ack = encode_ack(&PunchAck {
            tag: [2; 16],
            role: Role::Guest,
            nonce: 1,
            echo: 2,
        });
        bad_ack[3] = b'2';
        assert_eq!(decode(&bad_ack), Err(PunchError::Malformed));

        // 魔数对但 role 字节出域（非 0/1）→ Malformed
        let mut bad_role = encode_packet(&PunchPacket {
            tag: [2; 16],
            role: Role::Host,
            nonce: 1,
        });
        bad_role[20] = 9;
        assert_eq!(decode(&bad_role), Err(PunchError::Malformed));
    }

    // ---------- race（T2 具名测试 5-8 + 补充 9） ----------

    /// T2 具名测试 5：本机双 socket 互发，双向确认；confirmed_addr=对端真实源地址；
    /// socket 原样交出（本地端口不变）且耗时 < window。
    #[tokio::test]
    async fn race_loopback_success() {
        let tag = demux_tag("u-m2-05-t2-loopback");
        let a = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind a");
        let b = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind b");
        let addr_a = a.local_addr().expect("addr a");
        let addr_b = b.local_addr().expect("addr b");
        let window = Duration::from_secs(3);

        let guest = tokio::spawn(async move { race(b, tag, Role::Guest, &[addr_a], window).await });
        let t0 = StdInstant::now();
        let host = tokio::time::timeout(window * 2, race(a, tag, Role::Host, &[addr_b], window))
            .await
            .expect("host race must not hang")
            .expect("host race confirms");
        let host_elapsed = t0.elapsed();
        let guest = guest
            .await
            .expect("guest task")
            .expect("guest race confirms");

        assert_eq!(
            host.confirmed_addr, addr_b,
            "host confirms guest real source"
        );
        assert_eq!(
            guest.confirmed_addr, addr_a,
            "guest confirms host real source"
        );
        assert!(
            host_elapsed < window,
            "race must finish inside window, took {host_elapsed:?}"
        );
        // socket 原样交出：本地端口不变（R3——NAT 映射不换）
        assert_eq!(host.socket.local_addr().expect("host local"), addr_a);
        assert_eq!(guest.socket.local_addr().expect("guest local"), addr_b);
    }

    /// T2 具名测试 6：对端从第三地址回 ACK → confirmed_addr 必须学习 ACK 源地址（prflx），
    /// 而非候选表地址。
    #[tokio::test]
    async fn race_prflx_learns_source() {
        let tag = demux_tag("u-m2-05-t2-prflx");
        let me = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind me");
        let my_addr = me.local_addr().expect("my addr");
        let decoy = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind decoy");
        let decoy_addr = decoy.local_addr().expect("decoy addr");
        let third = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind third");
        let third_addr = third.local_addr().expect("third addr");

        // helper：在 decoy 收本端 PUNCH（捕获真实 nonce），再从 third 地址回 ACK——
        // race 的 confirmed_addr 必须落到 third（ACK 源），不是候选表里的 decoy
        let helper = tokio::spawn(async move {
            let mut buf = [0u8; 64];
            let (n, _) = tokio::time::timeout(Duration::from_secs(2), decoy.recv_from(&mut buf))
                .await
                .expect("helper must see our PUNCH")
                .expect("recv punch");
            let punch = match decode(&buf[..n]).expect("decode punch") {
                Wire::Packet(p) => p,
                other => panic!("expected Packet, got {other:?}"),
            };
            let ack = encode_ack(&PunchAck {
                tag,
                role: Role::Host,
                nonce: 0,
                echo: punch.nonce,
            });
            // prflx 关键动作：ACK 从第三地址发出
            third
                .send_to(&ack, my_addr)
                .await
                .expect("send ack from third");
        });

        let t0 = StdInstant::now();
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            race(me, tag, Role::Guest, &[decoy_addr], Duration::from_secs(3)),
        )
        .await
        .expect("race must not hang")
        .expect("race confirms via third-party ACK");
        helper.await.expect("helper task");
        assert_eq!(
            result.confirmed_addr, third_addr,
            "prflx: confirmed = ACK source"
        );
        assert_ne!(
            result.confirmed_addr, decoy_addr,
            "must not trust candidate addr"
        );
        assert!(t0.elapsed() < Duration::from_secs(3));
    }

    /// T2 具名测试 7：无应答对端 → Err(Timeout) 且耗时 ≥ window-100ms（短窗 1200ms 防拖慢）。
    #[tokio::test]
    async fn race_timeout_window() {
        let tag = demux_tag("u-m2-05-t2-timeout");
        let me = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind me");
        // 静默对端：真实绑定的 socket 只吞包不应答——send_to 恒成功，排除 Candidates 误触发
        let silent = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind silent");
        let silent_addr = silent.local_addr().expect("silent addr");
        let window = Duration::from_millis(1200);

        let t0 = StdInstant::now();
        let verdict = tokio::time::timeout(
            window * 3,
            race(me, tag, Role::Host, &[silent_addr], window),
        )
        .await
        .expect("race must not hang past window")
        .expect_err("silent peer must end in Timeout");
        let elapsed = t0.elapsed();
        assert_eq!(verdict, PunchError::Timeout);
        assert!(
            elapsed >= window - Duration::from_millis(100),
            "must respect window, took {elapsed:?}"
        );
        assert!(
            elapsed < window + Duration::from_secs(1),
            "must not overshoot window, took {elapsed:?}"
        );
    }

    /// LAN-02 P1：send_to 首错随 PunchError::Io 上抛。v4 sock 向 v6 peer（[::1]:9）
    /// 族不匹配 → 全平台同步立错（Linux/macOS EINVAL、Windows WSAEAFNOSUPPORT/
    /// WSAEINVAL；本模块 alive 注释「Windows 下对无监听端口的 send 恒成功」仅指同族
    /// 无监听端口场景，不覆盖族不匹配）——走 alive 全灭点立即失败，不耗窗。
    #[tokio::test]
    async fn race_send_error_surfaces_io() {
        let tag = demux_tag("lan-02-p1-send-io");
        let me = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind me");
        let t0 = StdInstant::now();
        let verdict = race(
            me,
            tag,
            Role::Host,
            &["[::1]:9".parse::<SocketAddr>().expect("v6 peer")],
            Duration::from_secs(3),
        )
        .await;
        // 断言变体而非整个 Result（RaceResult 含 UdpSocket 不可比较，既有判例同）
        assert!(matches!(verdict, Err(PunchError::Io(_))));
        assert!(
            t0.elapsed() < Duration::from_millis(500),
            "send error must fail immediately, took {:?}",
            t0.elapsed()
        );
    }

    /// LAN-02 P1：混合候选——v6 peer 立错除名并记首错 + v4 哑口静默存活 → 窗口耗尽
    /// 返回 Io 而非 Timeout（首错优先于超时口径，plan §5 混合场景语义）。
    #[tokio::test]
    async fn race_window_with_send_error_maps_io() {
        let tag = demux_tag("lan-02-p1-window-io");
        let me = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind me");
        // 哑口：真实绑定只吞包不读——send_to 恒成功（race_timeout_window 既有手法）
        let silent = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind silent");
        let silent_addr = silent.local_addr().expect("silent addr");
        let window = Duration::from_millis(300);
        let verdict = tokio::time::timeout(
            window * 3,
            race(
                me,
                tag,
                Role::Host,
                &[
                    "[::1]:9".parse::<SocketAddr>().expect("v6 peer"),
                    silent_addr,
                ],
                window,
            ),
        )
        .await
        .expect("race must not hang past window");
        // 断言变体而非整个 Result（既有判例同）；Err 形态钉死「非 Timeout 走 Io」
        assert!(matches!(verdict, Err(PunchError::Io(_))));
    }

    /// T2 具名测试 8：peers 空 → 立即 Err(Candidates)，不耗 window。
    #[tokio::test]
    async fn race_early_fail_zero_peers() {
        let me = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind me");
        let t0 = StdInstant::now();
        let verdict = race(
            me,
            demux_tag("u-m2-05-t2-empty"),
            Role::Host,
            &[],
            Duration::from_secs(3),
        )
        .await;
        // RaceResult 含 UdpSocket 不可比较——断言变体而非整个 Result
        assert!(matches!(verdict, Err(PunchError::Candidates)));
        assert!(
            t0.elapsed() < Duration::from_millis(100),
            "empty peers must fail immediately, took {:?}",
            t0.elapsed()
        );
    }

    /// 补充测试（race 纪律「peers 全 Err 立即返回」半边，LAN-02 P1 语义迁移）：全部
    /// peer send_to 失败 → 立即 Err(Io)（首错上抛——EHOSTUNREACH 快失败正是修复目标，
    /// 原 Candidates 改判）。0.0.0.0 目标在 Windows 上 send_to 恒 WSAEADDRNOTAVAIL；
    /// Linux 语义不同（0.0.0.0 视同 loopback），故 cfg(windows) 限定——本单元 Rust 面
    /// 以本地 Windows cargo 为准（plan §3）。
    #[cfg(windows)]
    #[tokio::test]
    async fn race_all_peers_send_err_io() {
        let me = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind me");
        let t0 = StdInstant::now();
        let verdict = race(
            me,
            demux_tag("u-m2-05-t2-allerr"),
            Role::Host,
            &[SocketAddr::from(([0u8, 0, 0, 0], 1))],
            Duration::from_secs(3),
        )
        .await;
        // 同上：断言变体而非整个 Result
        assert!(matches!(verdict, Err(PunchError::Io(_))));
        assert!(
            t0.elapsed() < Duration::from_millis(500),
            "all-err peers must fail immediately, took {:?}",
            t0.elapsed()
        );
    }
}
