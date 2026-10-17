//! UDP 打洞竞速（U-M2-05 T2；契约矩阵 punch.rs 段）。
//!
//! 形态：双端在候选集上并行互发 PUNCH；收到对端 PUNCH 则向**源地址**回 PUNCH_ACK
//! （prflx 学习——对端真实源=收包源，不信候选表）；收到回显本端 nonce 的 ACK 即确认
//! （双向确认防半通挂死——plan Review Focus #1）；竞速赢下的 socket 以 std 形态原样交出
//! （NAT 映射不换——R3 构造约束）。T5 B 单向（lan-direct 批）：产物三态化——窗耗尽时
//! 有 GC2 三重校验全过的观察源（tag+role 相反+跨 ≥2 轮稳定）→ `Partial`（上层单向
//! 建链供料），无 → `Timeout`；双向确认不变 `Confirmed`。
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

/// race 失败形态：Timeout=window 尽（T5 B 三态迁移起窗耗尽改走 `RaceOutcome`
/// Ok 出口，本变体保留兼容）；Candidates=仅 peers 空入参（全 Err 改判 Io——
/// LAN-02 P1）；Malformed=decode 长度/魔数/截断（litmus P11）；Io=send_to 首错上抛
/// （os 源错文本，macOS 本地网络授权 EHOSTUNREACH 判例）。
// Io(String) 使 Copy 不可派生：消费点已核零 Copy 依赖（strict_direct 仅 format!("{e}")、
// controller 仅 Err(_)、内部均构造值）
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PunchError {
    /// race 自 RaceOutcome 起不再产出，保留兼容（裁定 1：窗耗尽改 Ok 三态出口）。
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

/// race 三态产物（T5 B 单向，C1 契约逐字）：
/// - `Confirmed`：双向确认完成，语义同旧 RaceResult（socket 原样交出 + prflx 确认地址）；
/// - `Partial`：窗口耗尽但有 GC2 三重校验全过的观察源（B 单向——对端 PUNCH 到、
///   本端 ACK 不达），上层可单向建链（strict_direct host serve / guest observed-dial）；
/// - `Timeout`：窗口耗尽且无合法观察源。
/// 不 derive PartialEq——UdpSocket 不可比较，调用方断言走 addr/socket.local_addr（既有判例）。
#[derive(Debug)]
pub enum RaceOutcome {
    Confirmed {
        socket: std::net::UdpSocket,
        confirmed_addr: SocketAddr,
    },
    Partial {
        socket: std::net::UdpSocket,
        observed: Vec<ObservedSrc>,
    },
    Timeout,
}

/// 单向观察源（GC2 三重校验全过者）：addr = PUNCH 真实源（prflx）；role_opposite =
/// 帧内 role 与本端相反**全帧一致**（Ruling-14：任一同 role 帧即该源出局，非粘滞
/// OR）；stable_rounds = 源出现过的不同轮数（轮节拍 = ROUND_INTERVAL
/// 500ms，2 轮 ≈ 1s 上界）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObservedSrc {
    pub addr: SocketAddr,
    pub role_opposite: bool,
    pub stable_rounds: u8,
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
/// - 成功：`RaceOutcome::Confirmed`（socket 为入参 socket 的 std 形态——同一 socket，
///   NAT 映射不换；confirmed_addr = prflx 学得的对端真实源）。
/// - `peers` 空 → 立即 `Err(Candidates)`（Candidates 语义残部仅此入点）；存活 peer 全灭
///   （send_to 报错）→ 立即返回，目击过 send 错误时以 Io 替代返回（LAN-02 macOS 本地
///   网络授权 EHOSTUNREACH 判例）。
/// - window 尽 → 三态（T5 B 裁定 1）：目击过 send 错误 → `Err(Io)`（首错口径不变）；
///   有 GC2 三重校验全过的观察源 → `Ok(Partial)`（B 单向建链供料）；否则 `Ok(Timeout)`。
pub async fn race(
    sock: UdpSocket,
    tag: [u8; 16],
    role: Role,
    peers: &[SocketAddr],
    window: Duration,
) -> Result<RaceOutcome, PunchError> {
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
    // B 单向观察表（GC2/裁定 2）：函数局部 Vec——race 调用内天然作用域（GC8：函数局部
    // 即满足 session 键控语义，禁建模块级观察表）。条目=(源, role 相反标记, 出现过的
    // 轮序号集合)；「三项全过」的过滤在窗耗尽出口统一收口
    let mut observed: Vec<(SocketAddr, bool, Vec<usize>)> = Vec::new();
    let mut round_idx: usize = 0;

    loop {
        if TokioInstant::now() >= deadline {
            // 窗耗尽三态出口（T5 B 裁定 1）：首错 Io / 合法观察源 Partial / 裸超时 Timeout
            return window_exhaustion(sock, first_send_err, &observed);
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
                        // B 单向观察采集（GC2/裁定 2）：tag 匹配（分支守卫已过）+ role
                        // 字节相反（帧内 role vs 本端 role 参数）全帧一致收口
                        //（Ruling-14：AND 语义——任一同 role 帧出现即该源 disqualified，
                        // 「粘滞 OR」会让混合形态源带 true 蒙混入表）；轮集合按
                        // round_idx 去重累计——「三项全过」的过滤在窗耗尽出口
                        let entry = observed.iter_mut().find(|(a, _, _)| *a == src);
                        match entry {
                            Some((_, opposite, rounds)) => {
                                *opposite &= p.role != role;
                                if !rounds.contains(&round_idx) {
                                    rounds.push(round_idx);
                                }
                            }
                            None => observed.push((src, p.role != role, vec![round_idx])),
                        }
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
                        return Ok(RaceOutcome::Confirmed { socket: std_sock, confirmed_addr: src });
                    }
                    // 非本 tag / 畸形 / echo 不匹配：静默丢弃，不中断 race（litmus P13）
                    _ => {}
                }
            }
            _ = sleep_until(wake_at) => {
                if TokioInstant::now() >= deadline {
                    // 窗耗尽三态出口（同 loop 头——select 双臂各自可达截止点）
                    return window_exhaustion(sock, first_send_err, &observed);
                }
                if seq >= PACKETS_PER_ROUND {
                    // 下一轮：轮首锚点=当下（上轮 8 包跨 700ms，500ms 轮间隔锚点届时必已越过）
                    round_start = TokioInstant::now();
                    seq = 0;
                    // B 单向观察的轮序号推进（GC2 稳定判据的计数边界=round_start 切换）
                    round_idx += 1;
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

/// 窗耗尽三态出口（T5 B，裁定 1/2）：GC2 三项全过（tag 入表前置 + role 相反 +
/// 跨 ≥2 轮稳定）的源收进 Partial.observed（Ruling-13：观察源在场时 Partial 优先，
/// 无论首错在不在）→ 全不过按 LAN-02 首错口径上抛 Err(Io)、再不然 Ok(Timeout)。
/// socket 原样交出（R3：NAT 映射不换——对端钉的就是本端端口）。
fn window_exhaustion(
    sock: UdpSocket,
    first_send_err: Option<std::io::Error>,
    observed: &[(SocketAddr, bool, Vec<usize>)],
) -> Result<RaceOutcome, PunchError> {
    // GC2 三重校验收口：role 相反（全帧一致，Ruling-14）∧ 跨 ≥2 轮（tag 匹配是
    // 入表前置）；Partial.observed 只含三项全过者
    let stable: Vec<ObservedSrc> = observed
        .iter()
        .filter(|(_, opposite, rounds)| *opposite && rounds.len() >= 2)
        .map(|(addr, _, rounds)| ObservedSrc {
            addr: *addr,
            // 入列过滤已过 role 判据，恒 true——字段保留 = C1 契约逐字
            role_opposite: true,
            // 轮数上界 = window/ROUND_INTERVAL，u8 截断仅理论面
            stable_rounds: rounds.len() as u8,
        })
        .collect();
    if !stable.is_empty() {
        // Ruling-13：观察源在场时 Partial 优先，LAN-02 首错上抛限无观察源档
        //（plan T5 步 1「race 超时且有合法观察源 → Partial」逐字优先）
        // into_std 仅在 socket 已失效时失败——确认路径同判例归并 Candidates（实务不可达）
        let std_sock = sock.into_std().map_err(|_| PunchError::Candidates)?;
        return Ok(RaceOutcome::Partial {
            socket: std_sock,
            observed: stable,
        });
    }
    // 无观察源档：LAN-02 P1 首错口径不变（目击过 send 错误仍以 Io 上抛），否则裸超时
    if let Some(e) = first_send_err {
        return Err(PunchError::Io(e.to_string()));
    }
    Ok(RaceOutcome::Timeout)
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

    // ---------- race（T2 具名测试 5-8 + 补充 9 + T5 B 迁移） ----------

    /// T5 三态迁移助手（裁定 4）：Confirmed 变体解构——其余形态 panic，语义与旧
    /// `expect("race confirms")` 等价（迁移零语义变更）。
    fn expect_confirmed(r: RaceOutcome) -> (std::net::UdpSocket, SocketAddr) {
        match r {
            RaceOutcome::Confirmed { socket, confirmed_addr } => (socket, confirmed_addr),
            other => panic!("expected Confirmed, got {other:?}"),
        }
    }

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

        // T5 三态迁移：双向确认 → Confirmed 变体解构（裁定 4，语义不变）
        let (host_sock, host_confirmed) = expect_confirmed(host);
        let (guest_sock, guest_confirmed) = expect_confirmed(guest);

        assert_eq!(
            host_confirmed, addr_b,
            "host confirms guest real source"
        );
        assert_eq!(
            guest_confirmed, addr_a,
            "guest confirms host real source"
        );
        assert!(
            host_elapsed < window,
            "race must finish inside window, took {host_elapsed:?}"
        );
        // socket 原样交出：本地端口不变（R3——NAT 映射不换）
        assert_eq!(host_sock.local_addr().expect("host local"), addr_a);
        assert_eq!(guest_sock.local_addr().expect("guest local"), addr_b);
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
        // T5 三态迁移：Confirmed 变体解构（裁定 4，语义不变）
        let (_, confirmed) = expect_confirmed(result);
        assert_eq!(confirmed, third_addr, "prflx: confirmed = ACK source");
        assert_ne!(confirmed, decoy_addr, "must not trust candidate addr");
        assert!(t0.elapsed() < Duration::from_secs(3));
    }

    /// T2 具名测试 7（T5 三态迁移）：无应答对端 → Ok(Timeout)（无观察源窗耗尽，
    /// 裁定 4：Err(Timeout) 断言 → Ok(RaceOutcome::Timeout)）且耗时 ≥ window-100ms
    /// （短窗 1200ms 防拖慢）。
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
        .expect("silent peer must end in Ok(Timeout)（无观察源窗耗尽三态）");
        let elapsed = t0.elapsed();
        assert!(
            matches!(verdict, RaceOutcome::Timeout),
            "无观察源窗耗尽必须 Ok(Timeout), got {verdict:?}"
        );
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

    // ---------- T5 B 单向建链（GC2 三重校验 + 裁定 1 三态，lan-direct 批） ----------

    /// T5 B 正例：对端只发 PUNCH（role 相反）不回 ACK（单向形态 fixture 口径——裁定 6
    /// 「不回 ACK 的对端 mock」，本端 ACK 不达=对端永不确认）→ 窗口耗尽出 Ok(Partial)，
    /// observed 恰含该源且三项判据在列；socket 原样交出（本地端口不变——R3）。
    #[tokio::test]
    async fn race_partial_observes_punch_only_peer() {
        let tag = demux_tag("t5-b-partial");
        let me = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind me");
        let my_addr = me.local_addr().expect("my addr");
        let mock = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind mock");
        let mock_addr = mock.local_addr().expect("mock addr");
        let window = Duration::from_millis(1200);
        // mock：只发不收（恒不回 ACK）——本端收得到 PUNCH、回执石沉大海的单向形态
        let striker = tokio::spawn(async move {
            let frame = encode_packet(&PunchPacket { tag, role: Role::Guest, nonce: 1 });
            let t0 = StdInstant::now();
            while t0.elapsed() < Duration::from_millis(1500) {
                let _ = mock.send_to(&frame, my_addr).await;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        let verdict = tokio::time::timeout(
            window * 3,
            race(me, tag, Role::Host, &[mock_addr], window),
        )
        .await
        .expect("race must not hang")
        .expect("有合法观察源的窗耗尽必须 Ok(Partial) 而非 Err（裁定 1）");
        striker.await.expect("striker task");
        let RaceOutcome::Partial { socket, observed } = verdict else {
            panic!("punch-only peer must yield Partial, got {verdict:?}");
        };
        assert_eq!(observed.len(), 1, "恰一观察源（只发 PUNCH 的 mock）");
        assert_eq!(observed[0].addr, mock_addr, "观察源 = PUNCH 真实源（prflx）");
        assert!(observed[0].role_opposite, "role 字节相反判据在列（GC2）");
        assert!(
            observed[0].stable_rounds >= 2,
            "源跨 ≥2 轮稳定（GC2：轮节拍 500ms，1.2s 窗跨 2 轮）"
        );
        // socket 原样交出：本地端口不变（R3——NAT 映射不换，对端钉的就是这个端口）
        assert_eq!(socket.local_addr().expect("partial local"), my_addr);
    }

    /// T5 B 负向（GC2 三重校验，裁定 6）：role 相同源（跨 ≥2 轮）与 role 相反但仅单轮
    /// 源都不得入 observed——两者在场的窗耗尽必 Ok(Timeout)。若任一判据缺失，对应源会
    /// 入 observed → Partial，本断言即红（role/stable 两个过滤器各有独立红路）。
    #[tokio::test]
    async fn race_partial_excludes_same_role_and_unstable_sources() {
        let tag = demux_tag("t5-b-negative");
        let me = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind me");
        let my_addr = me.local_addr().expect("my addr");
        let same = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind same-role");
        let same_addr = same.local_addr().expect("same addr");
        let opposite_once = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind opposite-once");
        let once_addr = opposite_once.local_addr().expect("once addr");
        let window = Duration::from_millis(1200);
        let striker = tokio::spawn(async move {
            // opposite_once：role 相反但仅轮 0 内两包（stable<2）——稳定判据必须排除
            let frame_once =
                encode_packet(&PunchPacket { tag, role: Role::Guest, nonce: 9 });
            let _ = opposite_once.send_to(&frame_once, my_addr).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            let _ = opposite_once.send_to(&frame_once, my_addr).await;
            // same：role 与本端相同（Host），跨 ≥2 轮轰击——role 判据必须排除
            let frame_same = encode_packet(&PunchPacket { tag, role: Role::Host, nonce: 7 });
            let t0 = StdInstant::now();
            while t0.elapsed() < Duration::from_millis(1500) {
                let _ = same.send_to(&frame_same, my_addr).await;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        let verdict = tokio::time::timeout(
            window * 3,
            race(me, tag, Role::Host, &[same_addr, once_addr], window),
        )
        .await
        .expect("race must not hang")
        .expect("无合法观察源的窗耗尽必须 Ok(Timeout) 而非 Err（裁定 1）");
        striker.await.expect("striker task");
        assert!(
            matches!(verdict, RaceOutcome::Timeout),
            "role-same / unstable 源都不得入 observed（GC2），got {verdict:?}"
        );
    }

    /// Ruling-14 混合形态负向（T7 B 装载）：同一源先发一帧相反 role（轮 0）再发同
    /// role 帧（轮 1，跨 ≥2 轮满足稳定判据）→ 全帧一致判据必须 disqualify 该源——
    /// 粘滞 OR（任一相反帧即置位）下本源会带 role_opposite=true 入 observed →
    /// Partial，本断言即红；全帧一致（任一同 role 帧即出局）下必 Ok(Timeout)。
    #[tokio::test]
    async fn race_partial_excludes_mixed_role_frames() {
        let tag = demux_tag("t7-ruling14-mixed");
        let me = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind me");
        let my_addr = me.local_addr().expect("my addr");
        let mixed = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind mixed");
        let mixed_addr = mixed.local_addr().expect("mixed addr");
        let window = Duration::from_millis(1200);
        let striker = tokio::spawn(async move {
            // 轮 0（t≈0）：相反 role 帧（Guest，本端 Host）
            let opposite = encode_packet(&PunchPacket { tag, role: Role::Guest, nonce: 1 });
            let _ = mixed.send_to(&opposite, my_addr).await;
            // 轮 1（round_start 切换 ≈700ms 起，1200ms 窗内）：同 role 帧——粘滞下
            // 源仍「opposite=true」蒙混过关，全帧一致下源即出局
            tokio::time::sleep(Duration::from_millis(900)).await;
            let same = encode_packet(&PunchPacket { tag, role: Role::Host, nonce: 2 });
            let _ = mixed.send_to(&same, my_addr).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            let _ = mixed.send_to(&same, my_addr).await;
        });
        let verdict = tokio::time::timeout(
            window * 3,
            race(me, tag, Role::Host, &[mixed_addr], window),
        )
        .await
        .expect("race must not hang")
        .expect("混合 role 帧源出局后无合法观察源，窗耗尽必须 Ok(Timeout) 而非 Err");
        striker.await.expect("striker task");
        assert!(
            matches!(verdict, RaceOutcome::Timeout),
            "一帧同 role 即 disqualified（Ruling-14 全帧一致），got {verdict:?}"
        );
    }

    /// Ruling-13（审查前置裁定，fix round 1）：混合档——send 错误在案（v6 peer 立错
    /// 除名判例 = race_send_error_surfaces_io 同款，first_send_err 必 Some）**但**有
    /// 合法观察源（mock 跨 ≥2 轮 PUNCH，role 相反）→ 窗耗尽 Ok(Partial) 优先于首错
    /// Io；LAN-02 档（全无观察源 + send 错误）仍 Err(Io) 不变
    /// （race_window_with_send_error_maps_io 既有钉）。
    #[tokio::test]
    async fn race_partial_wins_over_send_first_error() {
        let tag = demux_tag("t5-b-ruling13");
        let me = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind me");
        let my_addr = me.local_addr().expect("my addr");
        let mock = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind mock");
        let mock_addr = mock.local_addr().expect("mock addr");
        let window = Duration::from_millis(1200);
        let striker = tokio::spawn(async move {
            let frame = encode_packet(&PunchPacket { tag, role: Role::Guest, nonce: 3 });
            let t0 = StdInstant::now();
            while t0.elapsed() < Duration::from_millis(1500) {
                let _ = mock.send_to(&frame, my_addr).await;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        let verdict = tokio::time::timeout(
            window * 3,
            race(
                me,
                tag,
                Role::Host,
                &[
                    "[::1]:9".parse::<SocketAddr>().expect("v6 peer"),
                    mock_addr,
                ],
                window,
            ),
        )
        .await
        .expect("race must not hang")
        .expect("有合法观察源必须 Ok(Partial)——Ruling-13 Partial 优先于首错 Io");
        striker.await.expect("striker task");
        let RaceOutcome::Partial { observed, .. } = verdict else {
            panic!("mixed send-error + observed source must yield Partial, got {verdict:?}");
        };
        assert_eq!(
            observed.len(),
            1,
            "恰 mock 一源（send 失败 peer 除名不可能入 observed）"
        );
        assert_eq!(observed[0].addr, mock_addr, "观察源 = mock 真实源（prflx）");
    }
}
