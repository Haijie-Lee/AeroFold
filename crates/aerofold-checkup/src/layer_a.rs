//! Layer A 本机画像（plan C2 步骤③）：网卡/MTU/默认出口/UDP 出站+STUN RTT/
//! RFC5780-lite NAT 分类/CGNAT+多层启发。分类判定序与资源常数同源 =
//! docs/plans/2026-09-25-u-m2-04-nat-classify-plan.md §3.1/§3.4（mapping 维：
//! 每口 5 发/间隔 100ms/单发读超时 1s/有效样本 <3 判 unavailable；filtering 维：
//! CHANGE-PORT 重试 3 次 + 可达性 fallback；总包数 ≤16）。ALLOCATION 维不做——
//! parity 需 10 样本端口统计，超 Layer A 预算，留 C4 deep 档。
//!
//! 套接字纪律（R1-F1/B2 同源）：探测面钉死非连接 socket（send_to/recv_from，
//! 事务 ID 配对）——连接式 Dial 的 OS 源过滤会吃掉兄弟口回包，filtering 维必错。

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use crate::cancel::CancellationToken;
use crate::ifaces;
use crate::stun;
use crate::{CheckupError, LayerAReport, NatType};

/// mapping 维观测（U-M2-04 §3.1 枚举闭集客户端子集）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MappingDim {
    /// 全样本地址:端口相等（非端口依赖映射，EIM|ADM 跨地址不可分）
    Stable,
    /// 任一样本差异（端口或地址——地址改写是更重的对称信号，一并归入）
    PortDependent,
    /// 任一口有效样本 <3（丢包整批静默误标的防门，R1-F8）
    Unavailable,
}

/// filtering 维观测（U-M2-04 §3.1：兄弟口回包=non_port_dependent；超时但主口
/// 可达=port_dependent；同口回落（server 不支持 discovery）或双失败=unavailable）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FilteringDim {
    NonPortDependent,
    PortDependent,
    Unavailable,
}

/// mapping 维判定序（§3.1 R2-2 按序短路）：①任一口 <3 有效样本 → Unavailable；
/// ②样本间任一差异 → PortDependent；③全等 → Stable。
pub(crate) fn mapping_dim(samples: &[Vec<SocketAddr>; 2]) -> MappingDim {
    if samples.iter().any(|s| s.len() < 3) {
        return MappingDim::Unavailable;
    }
    let first = samples[0][0];
    if samples.iter().flatten().all(|&m| m == first) {
        MappingDim::Stable
    } else {
        MappingDim::PortDependent
    }
}

/// NAT 分类真值表（U-M2-04 §3.1 判定矩阵客户端镜像；Public/UdpBlocked 为矩阵
/// 外前置闸）。stable+non_port_dependent → RestrictedCone：nat1|nat2 单公网 IP
/// 不可分，保守取 nat2（矩阵原文裁定）。
pub(crate) fn classify(
    public_iface: bool,
    udp_outbound: bool,
    mapping: MappingDim,
    filtering: FilteringDim,
) -> NatType {
    if !udp_outbound {
        return NatType::UdpBlocked;
    }
    if public_iface {
        return NatType::Public;
    }
    match mapping {
        MappingDim::PortDependent => NatType::Symmetric,
        MappingDim::Unavailable => NatType::Unknown,
        MappingDim::Stable => match filtering {
            FilteringDim::NonPortDependent => NatType::RestrictedCone,
            FilteringDim::PortDependent => NatType::PortRestricted,
            FilteringDim::Unavailable => NatType::Unknown,
        },
    }
}

/// 多层 NAT 启发（诚实标注 heuristic——层数不量化，只给真/假/不结论）：
/// - 映射 ∈ RFC1918 → Some(true)（出口仍是内网地址 ⇒ 上游至少还有一层 NAT）
/// - 映射 ∈ 100.64/10 → None（运营商 NAT 层已由 cgnat 字段承载，其上层数不结论）
/// - 映射公网 + TTL=2 双跳探达服务器 → None（服务器疑似同 NAT 部署，映射基线
///   不可信——自建 STUN 在同 NAT 内时映射会显私网，此闸防边角误判）
/// - 映射公网 + 两跳不可达 → Some(false)
/// - 无有效映射（v6 映射/回环/未指定/UDP 不通）→ None
pub(crate) fn multi_nat(mapped: Option<IpAddr>, ttl2_reached: bool) -> Option<bool> {
    let Some(IpAddr::V4(v4)) = mapped else {
        return None;
    };
    if ifaces::is_rfc1918(v4) {
        return Some(true);
    }
    if ifaces::is_cgnat(v4) {
        return None;
    }
    if !ifaces::is_public_v4(v4) {
        return None;
    }
    if ttl2_reached {
        return None;
    }
    Some(false)
}

/// MTU 解析链（纯函数，C2 审查 M-3 试锚）：出口接口命中优先；无出口↔接口
/// 映射时降级任一已知 mtu（枚举序首位）；全空 = None。
fn resolve_mtu(route_ip: Option<IpAddr>, ifaces: &[ifaces::IfaceAddr]) -> Option<u32> {
    route_ip
        .and_then(|ip| ifaces.iter().find(|ia| ia.addr == ip))
        .and_then(|ia| ia.mtu)
        .or_else(|| ifaces.iter().find_map(|ia| ia.mtu))
}

/// 默认出口 IP：connect-to-8.8.8.8:80 型 UDP connect 判例（strict_direct.rs:446
/// `lan_ip_via_connect` 同 idiom）——throwaway socket 只做路由选路不出数据包，
/// local_addr 即出口接口 IP。8.8.8.8:80 为判定锚，与 strict_direct 回退目标同值。
pub(crate) fn default_route_ip() -> Option<IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect(SocketAddr::from(([8, 8, 8, 8], 80))).ok()?;
    Some(s.local_addr().ok()?.ip())
}

/// Layer A 探测总入口。返回 (报告, 估算上行字节, 估算下行字节)——字节为探测
/// 报文实发实收累计（10 发 mapping + 1..4 发 filtering + 1 发 TTL 闸 × 20/28B
/// 请求 + 响应数据报实长），meta.bytes_*_est 的 Layer A 供数方。
pub(crate) async fn probe(
    servers: &[String],
    cancel: &CancellationToken,
) -> Result<(LayerAReport, u64, u64), CheckupError> {
    let mut bytes_up = 0u64;
    let mut bytes_down = 0u64;

    // ① 网卡枚举 + 地址过滤（过滤表分流：RFC1918→私网 / 100.64→CGNAT / 公网
    //    v4→Public 前提；v6 过滤表命中丢弃、余下 GUA 入表）
    let ifaces_list = ifaces::enumerate();
    let mut ipv4_private = Vec::new();
    let mut ipv6_gua = Vec::new();
    let mut public_iface = false;
    let mut iface_cgnat = false;
    for ia in &ifaces_list {
        match ia.addr {
            IpAddr::V4(v4) => {
                if ifaces::is_rfc1918(v4) {
                    ipv4_private.push(v4.to_string());
                } else if ifaces::is_cgnat(v4) {
                    iface_cgnat = true;
                } else if ifaces::is_public_v4(v4) {
                    public_iface = true;
                }
            }
            IpAddr::V6(v6) => {
                if !ifaces::is_filtered_v6(v6) {
                    ipv6_gua.push(v6.to_string());
                }
            }
        }
    }

    // ② 默认出口 + MTU：出口接口的 mtu 优先；无出口↔接口映射时降级任一已知
    //    mtu（GAA 枚举序首位）；std 无枚举平台 = None（brief 钦定降级形态）
    let route_ip = default_route_ip();
    let mtu = resolve_mtu(route_ip, &ifaces_list);

    // 早期降级报告构造器（软失败面：诊断报告自带归因位，不 Err 短路）
    let degraded = |nat: NatType| LayerAReport {
        ipv4_private: ipv4_private.clone(),
        ipv6_gua: ipv6_gua.clone(),
        mtu,
        default_route: route_ip.map(|ip| ip.to_string()),
        udp_outbound: false,
        signaling_rtt_ms: None,
        nat_type: nat,
        cgnat: iface_cgnat,
        multi_nat_heuristic: None,
    };

    // ③ 探测 socket（非连接形态，R1-F1；bind 失败 = 无 UDP 栈 → UdpBlocked 归因）
    let sock = match tokio::net::UdpSocket::bind("0.0.0.0:0").await {
        Ok(s) => s,
        Err(_) => return Ok((degraded(NatType::UdpBlocked), bytes_up, bytes_down)),
    };

    // ④ 目标解析：每项取首个 v4（strict_direct.rs:432 idiom），去重后最多 2 个
    //    ——第 1 口 = 主口，第 2 口 = 备口（§3.4 口径；同址重复项合并）
    let mut targets: Vec<SocketAddr> = Vec::with_capacity(2);
    for s in servers {
        if targets.len() >= 2 {
            break;
        }
        let resolved = tokio::select! {
            _ = cancel.cancelled() => return Err(CheckupError::Cancelled),
            r = tokio::net::lookup_host(s.as_str()) => r.ok(),
        };
        let Some(a) = resolved.and_then(|addrs| addrs.into_iter().find(|a| a.is_ipv4())) else {
            continue;
        };
        if !targets.contains(&a) {
            targets.push(a);
        }
    }
    if targets.is_empty() {
        // 无可用目标 = 配置/解析面问题，非 UDP 被墙——不结论 Unknown
        return Ok((degraded(NatType::Unknown), bytes_up, bytes_down));
    }

    // ⑤ mapping 维（§3.4 资源常数：每口 5 发/间隔 ≥100ms/单发读超时 1s）
    let mut samples: [Vec<SocketAddr>; 2] = [Vec::new(), Vec::new()];
    let mut rtt_min: Option<u32> = None;
    let mut udp_ok = false;
    let mut send_failed = false;
    for (ti, target) in targets.iter().enumerate() {
        for _ in 0..5 {
            let txn = stun::new_txn_id();
            let req = stun::build_binding_request(&txn);
            bytes_up += req.len() as u64;
            let out = exchange(&sock, &req, &txn, *target, cancel, Duration::from_secs(1)).await?;
            bytes_down += out.bytes_down;
            if out.send_err {
                send_failed = true;
                break;
            }
            if let (Some(mapped), Some(rtt)) = (out.mapped, out.rtt_ms) {
                udp_ok = true;
                samples[ti].push(mapped);
                rtt_min = Some(rtt_min.map_or(rtt, |prev| prev.min(rtt)));
            }
            wait(Duration::from_millis(100), cancel).await?;
        }
        if send_failed {
            break;
        }
    }

    // ⑥ filtering 维（CHANGE-PORT-lite；出站已证死则免跑）
    let filtering = if send_failed {
        FilteringDim::Unavailable
    } else {
        filtering_dim(
            &sock,
            targets[0],
            targets.get(1).copied(),
            cancel,
            &mut bytes_up,
            &mut bytes_down,
        )
        .await?
    };

    // ⑦ TTL=2 双跳闸（multi_nat 启发的辅助证据；set_ttl 被拒 = 探不证 → 视同未达）
    let ttl2 = if send_failed {
        false
    } else {
        let txn = stun::new_txn_id();
        let req = stun::build_binding_request(&txn);
        bytes_up += req.len() as u64;
        let reached = if sock.set_ttl(2).is_ok() {
            let out = exchange(
                &sock,
                &req,
                &txn,
                targets[0],
                cancel,
                Duration::from_secs(1),
            )
            .await?;
            bytes_down += out.bytes_down;
            out.mapped.is_some()
        } else {
            false
        };
        let _ = sock.set_ttl(128); // 复位防污染（探测尾声，防御性复位）
        reached
    };

    // ⑧ 汇编（分类真值表 + CGNAT 比对 + 多层启发，全部走纯函数——真值可单测）
    let mapping = mapping_dim(&samples);
    let nat_type = classify(public_iface, udp_ok, mapping, filtering);
    let mapped = samples.iter().flatten().next().copied();
    let cgnat = iface_cgnat
        || mapped.is_some_and(|m| matches!(m.ip(), IpAddr::V4(v4) if ifaces::is_cgnat(v4)));
    let multi_nat_heuristic = multi_nat(mapped.map(|m| m.ip()), ttl2);
    let report = LayerAReport {
        ipv4_private,
        ipv6_gua,
        mtu,
        default_route: route_ip.map(|ip| ip.to_string()),
        udp_outbound: udp_ok,
        signaling_rtt_ms: rtt_min,
        nat_type,
        cgnat,
        multi_nat_heuristic,
    };
    Ok((report, bytes_up, bytes_down))
}

/// filtering 维（U-M2-04 §3.1 FILTERING 判定序客户端实现）：同 socket 对主口发
/// CHANGE-PORT（1s×3 次）：兄弟口回包 → NonPortDependent；同口回落 = 服务器不
/// 支持 discovery → Unavailable（R1-B1 判据，禁超时误判）；3 次超时后现发 1 次
/// 普通 Binding 判可达（R2-9）：可达 → PortDependent，不可达 → Unavailable。
/// 无备口（单口部署）直接走 fallback 分支——同口回落语义与重试路径等价。
async fn filtering_dim(
    sock: &tokio::net::UdpSocket,
    main: SocketAddr,
    alt: Option<SocketAddr>,
    cancel: &CancellationToken,
    bytes_up: &mut u64,
    bytes_down: &mut u64,
) -> Result<FilteringDim, CheckupError> {
    if let Some(alt) = alt {
        for _ in 0..3 {
            let txn = stun::new_txn_id();
            let req = stun::build_change_port_request(&txn);
            *bytes_up += req.len() as u64;
            let out = exchange(sock, &req, &txn, main, cancel, Duration::from_secs(1)).await?;
            *bytes_down += out.bytes_down;
            if out.send_err {
                return Ok(FilteringDim::Unavailable);
            }
            let Some(src) = out.src else {
                continue; // 超时：重试（共 3 次）
            };
            if src.port() == alt.port() {
                return Ok(FilteringDim::NonPortDependent);
            }
            if src.port() == main.port() {
                return Ok(FilteringDim::Unavailable);
            }
            // 异常第三方源端口：继续重试（罕见中间件干扰，不轻判）
        }
    }
    // fallback：普通 Binding 可达性判据
    let txn = stun::new_txn_id();
    let req = stun::build_binding_request(&txn);
    *bytes_up += req.len() as u64;
    let out = exchange(sock, &req, &txn, main, cancel, Duration::from_secs(1)).await?;
    *bytes_down += out.bytes_down;
    if out.send_err || out.mapped.is_none() {
        Ok(FilteringDim::Unavailable)
    } else {
        Ok(FilteringDim::PortDependent)
    }
}

// ---------------------------------------------------------------- 探测基元

/// 单次交换结果（send_err/收包配对/映射/RTT/收字节）。
struct ExchangeOutcome {
    send_err: bool,
    src: Option<SocketAddr>,
    mapped: Option<SocketAddr>,
    rtt_ms: Option<u32>,
    bytes_down: u64,
}

/// 发一个已构造好的请求并在窗口内等事务 ID 配对的响应。非连接 socket +
/// 绝对 deadline（串包/迟到包丢弃后继续等到 deadline，不重置窗口）；每个
/// await 点以 cancel.select 包裹——Cancelled 沿 Err 传播，禁静默吞。
async fn exchange(
    sock: &tokio::net::UdpSocket,
    req: &[u8],
    txn: &[u8; 12],
    target: SocketAddr,
    cancel: &CancellationToken,
    window: Duration,
) -> Result<ExchangeOutcome, CheckupError> {
    let t0 = std::time::Instant::now();
    let send = sock.send_to(req, target);
    tokio::select! {
        r = send => {
            if r.is_err() {
                // 出站即错（无路由/被防火墙拒）= UDP 出站不通的最强信号
                return Ok(ExchangeOutcome { send_err: true, src: None, mapped: None, rtt_ms: None, bytes_down: 0 });
            }
        }
        _ = cancel.cancelled() => return Err(CheckupError::Cancelled),
    }
    let deadline = tokio::time::Instant::now() + window;
    let mut buf = [0u8; 1500];
    loop {
        let recv = sock.recv_from(&mut buf);
        tokio::select! {
            r = recv => {
                // src 由 recv_from 直接给出——CHANGE-PORT-lite 判「响应源端口 =
                // 主口 or 备口」的唯一依据（R1-F1：非连接 socket 才收得到兄弟口回包）
                let (n, src) = match r {
                    Ok((n, src)) => (n, src),
                    Err(_) => return Ok(ExchangeOutcome { send_err: false, src: None, mapped: None, rtt_ms: None, bytes_down: 0 }),
                };
                if !is_response_for(&buf[..n], txn) {
                    continue; // 串包/迟到包：丢弃续等（不重置 deadline）
                }
                let mapped = stun::parse_xor_mapped(&buf[..n], txn);
                return Ok(ExchangeOutcome {
                    send_err: false,
                    src: Some(src),
                    mapped,
                    rtt_ms: Some(t0.elapsed().as_millis() as u32),
                    bytes_down: n as u64,
                });
            }
            _ = cancel.cancelled() => return Err(CheckupError::Cancelled),
            _ = tokio::time::sleep_until(deadline) => {
                return Ok(ExchangeOutcome { send_err: false, src: None, mapped: None, rtt_ms: None, bytes_down: 0 });
            }
        }
    }
}

/// 报头级响应配对：类型=0x0101 且事务 ID 回带一致（cookie/属性结构校验在
/// parse_xor_mapped 内做全）。
fn is_response_for(buf: &[u8], txn: &[u8; 12]) -> bool {
    buf.len() >= stun::HEADER_SIZE
        && buf[0] == 0x01
        && buf[1] == 0x01
        && buf[8..stun::HEADER_SIZE] == txn[..]
}

/// 可取消的补眠（发送间隔/重试节流共用）。
async fn wait(d: Duration, cancel: &CancellationToken) -> Result<(), CheckupError> {
    tokio::select! {
        _ = tokio::time::sleep(d) => Ok(()),
        _ = cancel.cancelled() => Err(CheckupError::Cancelled),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{run_checkup, CheckupOptions, NatType};
    use std::sync::Arc;

    /// MTU 解析链三锚（C2 审查 M-3）：出口命中/出口未映射降级首位/全空 None。
    #[test]
    fn resolve_mtu_prefers_route_iface_then_fallback_then_none() {
        let v4 = |o: u8| IpAddr::from([192, 168, 1, o]);
        let ia = |mtu: Option<u32>, addr: IpAddr| ifaces::IfaceAddr {
            name: format!("if{addr}"),
            mtu,
            addr,
        };
        // 出口命中：取出口接口 mtu（非枚举序首位）
        let list = [ia(None, v4(10)), ia(Some(1500), v4(20))];
        assert_eq!(resolve_mtu(Some(v4(20)), &list), Some(1500));
        // 出口未映射（或出口未知）：降级枚举序首位已知 mtu
        assert_eq!(resolve_mtu(None, &list), Some(1500));
        let holes = [ia(None, v4(10)), ia(None, v4(20))];
        assert_eq!(resolve_mtu(Some(v4(99)), &holes), None);
    }

    const S1: SocketAddr = SocketAddr::new(
        std::net::IpAddr::V4(std::net::Ipv4Addr::new(10, 0, 0, 1)),
        1111,
    );

    fn samples3(port: u16, other: u16) -> [Vec<SocketAddr>; 2] {
        [
            vec![
                SocketAddr::new(S1.ip(), port),
                SocketAddr::new(S1.ip(), port),
                SocketAddr::new(S1.ip(), port),
            ],
            vec![
                SocketAddr::new(S1.ip(), other),
                SocketAddr::new(S1.ip(), other),
                SocketAddr::new(S1.ip(), other),
            ],
        ]
    }

    // ---- mapping 维判定序（§3.1 R2-2） ----

    #[test]
    fn mapping_unavailable_when_any_port_under_three_valid() {
        let mut s = samples3(5000, 5000);
        s[1].truncate(2); // 第二口仅 2 个有效样本
        assert_eq!(mapping_dim(&s), MappingDim::Unavailable);
        let empty = [Vec::new(), Vec::new()];
        assert_eq!(mapping_dim(&empty), MappingDim::Unavailable);
    }

    #[test]
    fn mapping_port_dependent_on_any_sample_diff() {
        let mut s = samples3(5000, 5000);
        s[0][2] = SocketAddr::new(S1.ip(), 5001); // 单样本漂移即足够
        assert_eq!(mapping_dim(&s), MappingDim::PortDependent);
        // 地址改写（跨目标不同映射地址）同判——更重的对称信号
        let s2 = samples3(5000, 5000);
        let mut s3 = s2.clone();
        s3[1][0] = SocketAddr::new(
            std::net::IpAddr::V4(std::net::Ipv4Addr::new(10, 9, 9, 9)),
            5000,
        );
        let _ = s2;
        assert_eq!(mapping_dim(&s3), MappingDim::PortDependent);
    }

    #[test]
    fn mapping_stable_when_all_equal() {
        assert_eq!(mapping_dim(&samples3(5000, 5000)), MappingDim::Stable);
    }

    // ---- NAT 分类真值表（U-M2-04 §3.1 判定矩阵镜像，7 行全覆盖） ----

    #[test]
    fn classify_udp_blocked_when_no_outbound() {
        assert_eq!(
            classify(
                false,
                false,
                MappingDim::Unavailable,
                FilteringDim::Unavailable
            ),
            NatType::UdpBlocked
        );
    }

    #[test]
    fn classify_public_iface_wins_over_matrix() {
        assert_eq!(
            classify(
                true,
                true,
                MappingDim::Stable,
                FilteringDim::NonPortDependent
            ),
            NatType::Public
        );
    }

    #[test]
    fn classify_port_dependent_mapping_is_symmetric() {
        // nat4：端口依赖映射，filtering 任意
        assert_eq!(
            classify(
                false,
                true,
                MappingDim::PortDependent,
                FilteringDim::Unavailable
            ),
            NatType::Symmetric
        );
    }

    #[test]
    fn classify_stable_non_port_dependent_conservative_restricted_cone() {
        // nat2（nat1|nat2 单 IP 不可分，保守取 nat2——矩阵原文）
        assert_eq!(
            classify(
                false,
                true,
                MappingDim::Stable,
                FilteringDim::NonPortDependent
            ),
            NatType::RestrictedCone
        );
    }

    #[test]
    fn classify_stable_port_dependent_is_port_restricted() {
        // nat3
        assert_eq!(
            classify(false, true, MappingDim::Stable, FilteringDim::PortDependent),
            NatType::PortRestricted
        );
    }

    #[test]
    fn classify_stable_unavailable_filtering_is_unknown() {
        // 单 IP 观测面不支持 discovery（同口回落）或双失败 → unknown
        assert_eq!(
            classify(false, true, MappingDim::Stable, FilteringDim::Unavailable),
            NatType::Unknown
        );
    }

    #[test]
    fn classify_unavailable_mapping_is_unknown() {
        assert_eq!(
            classify(
                false,
                true,
                MappingDim::Unavailable,
                FilteringDim::PortDependent
            ),
            NatType::Unknown
        );
    }

    // ---- multi_nat 启发表（诚实三态） ----

    #[test]
    fn multi_nat_true_when_mapped_is_rfc1918() {
        assert_eq!(
            multi_nat(Some(IpAddr::from([10, 1, 2, 3])), false),
            Some(true)
        );
        assert_eq!(
            multi_nat(Some(IpAddr::from([192, 168, 1, 1])), true),
            Some(true)
        );
    }

    #[test]
    fn multi_nat_none_when_mapped_is_cgnat() {
        // 运营商 NAT 层由 cgnat 字段承载，上层数不结论
        assert_eq!(multi_nat(Some(IpAddr::from([100, 64, 0, 9])), false), None);
    }

    #[test]
    fn multi_nat_false_when_public_mapping_and_ttl2_missed() {
        assert_eq!(
            multi_nat(Some(IpAddr::from([203, 0, 113, 7])), false),
            Some(false)
        );
    }

    #[test]
    fn multi_nat_none_when_public_mapping_but_ttl2_reached() {
        // 服务器两跳可达 = 疑似同 NAT 部署，映射基线不可信 → 不结论
        assert_eq!(multi_nat(Some(IpAddr::from([203, 0, 113, 7])), true), None);
    }

    #[test]
    fn multi_nat_none_without_mapping_or_loopback() {
        assert_eq!(multi_nat(None, false), None);
        assert_eq!(multi_nat(Some(IpAddr::from([127, 0, 0, 1])), false), None);
    }

    // ---- 默认出口 idiom（strict_direct 同判例；只断言「可判定或显式 None」） ----

    #[test]
    fn default_route_ip_is_some_or_none_without_panic() {
        // 真机面：有默认路由必 Some（字符串形态合法 IP）；无路由环境 None 亦合法
        if let Some(ip) = default_route_ip() {
            assert!(!ip.to_string().is_empty());
        }
    }

    // ---- loopback 端到端：mock 双口 discovery 服务器（stunobs ServeAlt 口径） ----

    /// 仿 stunobs ServeAlt 的 mock 服务器：普通 Binding 本口回包；
    /// CHANGE-PORT 请求由兄弟口回包（内容不变，litmus B2）；change-ip 参与
    /// → decline；单口退化（alt_enabled=false）→ 同口回落（R1-B1 禁 drop）。
    async fn mock_serve(
        sock: Arc<tokio::net::UdpSocket>,
        alt: Option<Arc<tokio::net::UdpSocket>>,
        alt_enabled: bool,
    ) {
        let mut buf = [0u8; 1500];
        loop {
            let (n, src) = match sock.recv_from(&mut buf).await {
                Ok(x) => x,
                Err(_) => return,
            };
            let pkt = &buf[..n];
            let Some(txn) = stun::extract_txn_id(pkt) else {
                continue;
            };
            let resp = stun::build_success_response(src, &txn);
            match stun::change_request_flags(pkt) {
                Some(flags) => {
                    if flags & stun::CHANGE_IP_FLAG != 0 {
                        continue; // change-ip 参与 → decline（单 IP 观测面口径）
                    }
                    if alt_enabled {
                        // viaAlt：内容与普通响应逐字节相同，仅换发送 socket
                        if let Some(alt) = &alt {
                            let _ = alt.send_to(&resp, src).await;
                        }
                    } else {
                        let _ = sock.send_to(&resp, src).await; // 同口回落
                    }
                }
                None => {
                    let _ = sock.send_to(&resp, src).await;
                }
            }
        }
    }

    /// 双口 mock：主口/备口各挂一个 serve 循环（CHANGE-PORT 由备口回包）。
    async fn spawn_mock_pair() -> (SocketAddr, SocketAddr) {
        let a = Arc::new(tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let b = Arc::new(tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let (addr_a, addr_b) = (a.local_addr().unwrap(), b.local_addr().unwrap());
        tokio::spawn(mock_serve(a.clone(), Some(b.clone()), true));
        tokio::spawn(mock_serve(b, None, false));
        (addr_a, addr_b)
    }

    /// 聋哑 mock：只收不回（cancel 传播测试的阻塞面）。
    async fn spawn_mock_deaf() -> SocketAddr {
        let s = Arc::new(tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let addr = s.local_addr().unwrap();
        tokio::spawn(async move {
            let mut buf = [0u8; 64];
            loop {
                if s.recv_from(&mut buf).await.is_err() {
                    return;
                }
            }
        });
        addr
    }

    /// Layer A only 全链（真 UDP 回环 + mock discovery 服务器）：run_checkup
    /// 状态机产出 Layer A 报告 + 空 Layer B + None Layer C + meta 计量。
    /// 分类断言放宽为 {RestrictedCone, Public}——真机若有公网 v4 直挂网卡，
    /// Public 前置闸先于矩阵（真机差异面，非状态机缺陷；纯函数真值表单测
    /// 已逐行钉死矩阵行为）。
    #[tokio::test]
    async fn run_checkup_layer_a_only_loopback_mock() {
        // 串行锚（C4）：冷却单槽为引擎级静态，过 run_checkup 门的测试共用
        // checkup_seq 防并行互踩（lib.rs tests 注）
        let _seq = crate::tests::checkup_seq().await;
        let (main, alt) = spawn_mock_pair().await;
        let opts = CheckupOptions {
            session_tag: [0u8; 16],
            cands: Vec::new(),
            stun_servers: vec![main.to_string(), alt.to_string()],
            relay: None,
            deep: false,
            layer_a_only: true,
        };
        let report = run_checkup(opts, CancellationToken::new())
            .await
            .expect("layer_a_only path must complete");
        let la = &report.layer_a;
        assert!(la.udp_outbound, "回环 UDP 出站必须可达");
        assert!(la.signaling_rtt_ms.is_some(), "回环 RTT 必可测");
        assert!(
            la.nat_type == NatType::RestrictedCone || la.nat_type == NatType::Public,
            "stable+non_port_dependent → nat2（或真机公网直挂 → Public），got {:?}",
            la.nat_type
        );
        assert!(!la.cgnat, "回环映射非 CGNAT");
        assert_eq!(la.multi_nat_heuristic, None, "回环映射不做多层结论");
        assert!(report.layer_b.results.is_empty());
        assert!(report.layer_c.is_none());
        assert_eq!(report.meta.tier, "layer_a_only");
        assert!(report.meta.bytes_up_est > 0);
        assert!(report.meta.bytes_down_est > 0);
    }

    /// 预取消令牌：run_checkup 门前检直接 Cancelled，不触网不建 socket。
    #[tokio::test]
    async fn run_checkup_precancelled_returns_cancelled() {
        let token = CancellationToken::new();
        token.cancel();
        let opts = CheckupOptions {
            session_tag: [0u8; 16],
            cands: Vec::new(),
            stun_servers: vec!["127.0.0.1:1".to_string()],
            relay: None,
            deep: false,
            layer_a_only: true,
        };
        let started = std::time::Instant::now();
        let err = run_checkup(opts, token)
            .await
            .expect_err("must be cancelled");
        assert!(matches!(err, crate::CheckupError::Cancelled), "got {err:?}");
        assert!(started.elapsed() < Duration::from_secs(1), "门前检须即时");
    }

    /// 探测中途取消：聋哑服务器阻塞窗口内 cancel → Err(Cancelled) 快速返回
    /// （不等满 5×1s 超时序列——Cancel 传播穿透每个 await 点的实证锚）。
    #[tokio::test]
    async fn run_checkup_cancel_midflight_propagates() {
        // 串行锚（C4）：同 checkup_seq 判例（冷却门禁并行互踩防）
        let _seq = crate::tests::checkup_seq().await;
        let deaf = spawn_mock_deaf().await;
        let token = CancellationToken::new();
        let opts = CheckupOptions {
            session_tag: [0u8; 16],
            cands: Vec::new(),
            stun_servers: vec![deaf.to_string()],
            relay: None,
            deep: false,
            layer_a_only: true,
        };
        let handle = tokio::spawn(run_checkup(opts, token.clone()));
        tokio::time::sleep(Duration::from_millis(100)).await;
        token.cancel();
        let started = std::time::Instant::now();
        let err = handle
            .await
            .expect("task must not panic")
            .expect_err("must be cancelled");
        assert!(matches!(err, crate::CheckupError::Cancelled), "got {err:?}");
        // 100ms 等待 + 收尾：断言远小于聋哑面满超时（5 发 ×1s + fallback ≥6s）
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "cancel must cut through promptly, took {:?}",
            started.elapsed()
        );
    }
}
