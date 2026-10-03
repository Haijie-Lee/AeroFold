//! STUN 编解码（RFC5389 Binding 子集 + RFC5780 CHANGE-REQUEST 属性，零外部依赖
//! crate 内自实现）。协议参照 = server/internal/stunobs/codec.go / decode.go /
//! discovery.go（Go 侧只参照线形与常量值域，不抄实现语言面）；值域冻结于
//! wire-contract-relay.md C.12；金样向量 = wire/vectors/stun_binding.json 与
//! wire/vectors/nat_discovery.json（T0 冻结，单测逐字节镜像）。
//!
//! 子集面（与 stunobs 冻结口径一致）：Binding 请求 0x0001 / 成功响应 0x0101 /
//! magic cookie 0x2112A442 / XOR-MAPPED-ADDRESS 0x0020（仅 IPv4 family=0x01）/
//! CHANGE-REQUEST 0x0003（change-port=0x02、change-ip=0x04，读值先按 0x06 掩码）。

use std::net::{IpAddr, SocketAddr};

/// STUN 报头：2B 类型 + 2B 消息长 + 4B magic cookie + 12B 事务 ID（RFC 5389 §6）。
pub(crate) const HEADER_SIZE: usize = 20;
/// magic cookie（RFC 5389 §6，值域冻结于 C.12）。
pub(crate) const MAGIC_COOKIE: u32 = 0x2112_A442;

const BINDING_REQUEST: u16 = 0x0001;
const BINDING_SUCCESS: u16 = 0x0101;
const ATTR_XOR_MAPPED_ADDRESS: u16 = 0x0020;
const ATTR_CHANGE_REQUEST: u16 = 0x0003;
pub(crate) const CHANGE_PORT_FLAG: u32 = 0x02;
/// change-ip 位（RFC5780 §7.2）：客户端线形只置 change-port 位（换地址请求会被
/// 单公网 IP 观测面 decline），本常量仅 mock 服务器分流面消费——cfg(test) 防死码。
#[cfg(test)]
pub(crate) const CHANGE_IP_FLAG: u32 = 0x04;
/// XOR-MAPPED-ADDRESS IPv4 值域：1B 保留 + 1B family + 2B X-Port + 4B X-Address。
const XOR_MAPPED_V4_VALUE_LEN: u16 = 8;

/// 12 字节随机事务 ID（RFC 5389 §6 要求全局唯一且不可预测）。随机源 = ring
/// SystemRandom（仓内既有直接依赖，T1 先例；零新外部依赖）。熵源故障（实践中
/// 仅系统级致命）回退时间纳秒填充——探测用途非密钥面，可用性优先于完美随机。
pub(crate) fn new_txn_id() -> [u8; 12] {
    let mut txn = [0u8; 12];
    let rng = ring::rand::SystemRandom::new();
    use ring::rand::SecureRandom;
    if rng.fill(&mut txn).is_ok() {
        return txn;
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    txn[..8].copy_from_slice(&nanos.to_le_bytes());
    txn
}

/// 构造 Binding 请求：恰 20B 报头、零属性（stunobs BuildBindingRequest 线形镜像；
/// 金样 binding-ok-txn-a 请求逐字节锚）。
pub(crate) fn build_binding_request(txn_id: &[u8; 12]) -> [u8; HEADER_SIZE] {
    let mut req = [0u8; HEADER_SIZE];
    req[0..2].copy_from_slice(&BINDING_REQUEST.to_be_bytes());
    // msgLen = 0（零属性）
    req[4..8].copy_from_slice(&MAGIC_COOKIE.to_be_bytes());
    req[8..HEADER_SIZE].copy_from_slice(txn_id);
    req
}

/// 构造 CHANGE-PORT 请求：20B 报头（msgLen=8）+ 单 CHANGE-REQUEST 属性（4B 值 =
/// change-port 位）。change-IP 位不置——CHANGE-PORT-lite 口径只请求换端口，换地址
/// 请求会被单公网 IP 观测面 decline（stunobs BuildChangePortRequest §3.3 逐字）。
pub(crate) fn build_change_port_request(txn_id: &[u8; 12]) -> [u8; 28] {
    let mut req = [0u8; HEADER_SIZE + 4 + 4];
    req[0..2].copy_from_slice(&BINDING_REQUEST.to_be_bytes());
    req[2..4].copy_from_slice(&(4u16 + 4).to_be_bytes()); // 消息长 = 单 CHANGE-REQUEST 属性
    req[4..8].copy_from_slice(&MAGIC_COOKIE.to_be_bytes());
    req[8..HEADER_SIZE].copy_from_slice(txn_id);
    req[HEADER_SIZE..HEADER_SIZE + 2].copy_from_slice(&ATTR_CHANGE_REQUEST.to_be_bytes());
    req[HEADER_SIZE + 2..HEADER_SIZE + 4].copy_from_slice(&4u16.to_be_bytes());
    req[HEADER_SIZE + 4..HEADER_SIZE + 8].copy_from_slice(&CHANGE_PORT_FLAG.to_be_bytes());
    req
}

/// 解析 Binding 成功响应中的 XOR-MAPPED-ADDRESS（IPv4）。校验序 = 类型/cookie/
/// 事务回带一致 → msgLen 边界 → TLV 4B 对齐走查（未知属性按 RFC 5389 §15 跳过）
/// → XOR-MAPPED（attrLen==8 且 family==0x01）解码。None = 非成功响应/事务不匹配/
/// 家族非 IPv4/属性缺失或截断——调用方一律视为该次交换失败（与观测面静默丢同
/// 口径，decode.go ParseXORMappedAddress 镜像）。
pub(crate) fn parse_xor_mapped(resp: &[u8], txn_id: &[u8; 12]) -> Option<SocketAddr> {
    if resp.len() < HEADER_SIZE
        || u16::from_be_bytes([resp[0], resp[1]]) != BINDING_SUCCESS
        || u32::from_be_bytes([resp[4], resp[5], resp[6], resp[7]]) != MAGIC_COOKIE
        || resp[8..HEADER_SIZE] != txn_id[..]
    {
        return None;
    }
    let msg_len = u16::from_be_bytes([resp[2], resp[3]]) as usize;
    if HEADER_SIZE + msg_len > resp.len() {
        return None; // 消息长越出数据报边界：畸形响应
    }
    let end = HEADER_SIZE + msg_len;
    let mut off = HEADER_SIZE;
    while off + 4 <= end {
        let attr_type = u16::from_be_bytes([resp[off], resp[off + 1]]);
        let attr_len = u16::from_be_bytes([resp[off + 2], resp[off + 3]]) as usize;
        let val_off = off + 4;
        if val_off + attr_len > end {
            return None; // 值域越出消息边界：畸形响应
        }
        if attr_type == ATTR_XOR_MAPPED_ADDRESS && attr_len as u16 == XOR_MAPPED_V4_VALUE_LEN {
            let v = &resp[val_off..val_off + attr_len];
            if v[1] != 0x01 {
                return None; // family 非 IPv4（子集冻结口径）
            }
            let port = u16::from_be_bytes([v[2], v[3]]) ^ (MAGIC_COOKIE >> 16) as u16;
            let mut octets = [0u8; 4];
            for (i, o) in octets.iter_mut().enumerate() {
                *o = v[4 + i] ^ (MAGIC_COOKIE >> (8 * (3 - i as u32))) as u8;
            }
            return Some(SocketAddr::new(IpAddr::from(octets), port));
        }
        // TLV 头 4B + 值域补齐到 4B 边界（未知属性跳过；stunobs codec 同式
        // `off += 4 + (attrLen+3)&^3`——括号显式钉死「先补齐再加 val_off」，
        // clippy precedence 的另一种括法会改语义）
        off = val_off + ((attr_len + 3) & !3);
    }
    None
}

/// 读出请求内的 CHANGE-REQUEST 位标志（按 0x06 掩码；属性缺失/attrLen≠4 → None）。
/// 测试面 mock 服务器仿 stunobs ProcessRequestDiscovery 分流用；生产面客户端不消费。
#[cfg(test)]
pub(crate) fn change_request_flags(packet: &[u8]) -> Option<u32> {
    if packet.len() < HEADER_SIZE {
        return None;
    }
    let msg_len = u16::from_be_bytes([packet[2], packet[3]]) as usize;
    let end = HEADER_SIZE + msg_len;
    let mut off = HEADER_SIZE;
    while off + 4 <= end && end <= packet.len() {
        let attr_type = u16::from_be_bytes([packet[off], packet[off + 1]]);
        let attr_len = u16::from_be_bytes([packet[off + 2], packet[off + 3]]) as usize;
        let val_off = off + 4;
        if val_off + attr_len > end {
            return None;
        }
        if attr_type == ATTR_CHANGE_REQUEST && attr_len == 4 {
            let raw = u32::from_be_bytes([
                packet[val_off],
                packet[val_off + 1],
                packet[val_off + 2],
                packet[val_off + 3],
            ]);
            return Some(raw & (CHANGE_PORT_FLAG | CHANGE_IP_FLAG));
        }
        off = val_off + ((attr_len + 3) & !3); // 同上：stunobs codec 同式
    }
    None
}

/// 从请求报文提取事务 ID（mock 服务器回带校验用）。
#[cfg(test)]
pub(crate) fn extract_txn_id(packet: &[u8]) -> Option<[u8; 12]> {
    if packet.len() < HEADER_SIZE {
        return None;
    }
    let mut txn = [0u8; 12];
    txn.copy_from_slice(&packet[8..HEADER_SIZE]);
    Some(txn)
}

/// 构造 Binding 成功响应（mock 服务器用，codec.go MappedAddress 线形镜像）：
/// 单 XOR-MAPPED-ADDRESS 属性、事务 ID 原样回带、观测到的源地址 XOR 编码。
/// 布局 = [0..20 报头][20..24 TLV 头][24..32 值域]——TLV 头与值域分段写，禁止
/// 从值域切片倒写属性头（首版缺陷：值域只有 8B，写 TLV 头即越界/破头）。
#[cfg(test)]
pub(crate) fn build_success_response(src: SocketAddr, txn_id: &[u8; 12]) -> Vec<u8> {
    let mut resp = vec![0u8; HEADER_SIZE + 4 + XOR_MAPPED_V4_VALUE_LEN as usize];
    resp[0..2].copy_from_slice(&BINDING_SUCCESS.to_be_bytes());
    resp[2..4].copy_from_slice(&(4u16 + XOR_MAPPED_V4_VALUE_LEN).to_be_bytes());
    resp[4..8].copy_from_slice(&MAGIC_COOKIE.to_be_bytes());
    resp[8..HEADER_SIZE].copy_from_slice(txn_id);
    let a = &mut resp[HEADER_SIZE..]; // 属性整段（TLV 头 4B + 值域 8B）
    a[0..2].copy_from_slice(&ATTR_XOR_MAPPED_ADDRESS.to_be_bytes());
    a[2..4].copy_from_slice(&XOR_MAPPED_V4_VALUE_LEN.to_be_bytes());
    let ip4 = match src.ip() {
        IpAddr::V4(ip4) => ip4,
        // 非 IPv4 源按 0.0.0.0 编码（codec.go 同口径：纯函数保持全值域可用）
        IpAddr::V6(_) => std::net::Ipv4Addr::UNSPECIFIED,
    };
    let v = &mut a[4..]; // 值域：v[0] 保留（已清零）、v[1] family、v[2..4] X-Port、v[4..8] X-Address
    v[1] = 0x01; // family = IPv4
    let x_port = src.port() ^ (MAGIC_COOKIE >> 16) as u16;
    v[2..4].copy_from_slice(&x_port.to_be_bytes());
    let octets = ip4.octets();
    for (i, o) in octets.iter().enumerate() {
        v[4 + i] = o ^ (MAGIC_COOKIE >> (8 * (3 - i as u32))) as u8;
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 金样镜像：wire/vectors/stun_binding.json「binding-ok-txn-a」——构造请求
    /// 逐字节等向量 request_hex（000100002112a442a1a2a3a4a5a6a7a8a9aaabac）。
    #[test]
    fn binding_request_matches_golden_txn_a() {
        let txn: [u8; 12] = [
            0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xab, 0xac,
        ];
        let req = build_binding_request(&txn);
        let want: [u8; 20] = [
            0x00, 0x01, 0x00, 0x00, 0x21, 0x12, 0xa4, 0x42, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6,
            0xa7, 0xa8, 0xa9, 0xaa, 0xab, 0xac,
        ];
        assert_eq!(req, want);
    }

    /// 金样镜像：binding-ok-txn-a 响应 → 192.168.1.10:54321（XOR 逆变换锚）。
    #[test]
    fn parse_golden_response_txn_a() {
        let txn: [u8; 12] = [
            0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xab, 0xac,
        ];
        let resp: Vec<u8> = [
            0x01, 0x01, 0x00, 0x0c, 0x21, 0x12, 0xa4, 0x42, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6,
            0xa7, 0xa8, 0xa9, 0xaa, 0xab, 0xac, 0x00, 0x20, 0x00, 0x08, 0x00, 0x01, 0xf5, 0x23,
            0xe1, 0xba, 0xa5, 0x48,
        ]
        .into_iter()
        .collect();
        let mapped = parse_xor_mapped(&resp, &txn).expect("golden response must parse");
        assert_eq!(mapped, SocketAddr::from(([192, 168, 1, 10], 54321)));
    }

    /// 金样镜像：binding-ok-txn-b-diff-src 响应 → 203.0.113.7:34780。
    #[test]
    fn parse_golden_response_txn_b() {
        let txn: [u8; 12] = [
            0xb7, 0xe0, 0xc1, 0xd2, 0xe3, 0xf4, 0x05, 0x16, 0x27, 0x3a, 0x4b, 0x5c,
        ];
        let resp: Vec<u8> = [
            0x01, 0x01, 0x00, 0x0c, 0x21, 0x12, 0xa4, 0x42, 0xb7, 0xe0, 0xc1, 0xd2, 0xe3, 0xf4,
            0x05, 0x16, 0x27, 0x3a, 0x4b, 0x5c, 0x00, 0x20, 0x00, 0x08, 0x00, 0x01, 0xa6, 0xce,
            0xea, 0x12, 0xd5, 0x45,
        ]
        .into_iter()
        .collect();
        let mapped = parse_xor_mapped(&resp, &txn).expect("golden response must parse");
        assert_eq!(mapped, SocketAddr::from(([203, 0, 113, 7], 34780)));
    }

    /// 金样镜像：wire/vectors/nat_discovery.json「change-port-ok」——CHANGE-PORT
    /// 请求逐字节等向量（msgLen=8 + 0x0003/len4/值 0x00000002）。
    #[test]
    fn change_port_request_matches_golden() {
        let txn: [u8; 12] = [
            0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xab, 0xad,
        ];
        let req = build_change_port_request(&txn);
        let want: Vec<u8> = [
            0x00, 0x01, 0x00, 0x08, 0x21, 0x12, 0xa4, 0x42, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6,
            0xa7, 0xa8, 0xa9, 0xaa, 0xab, 0xad, 0x00, 0x03, 0x00, 0x04, 0x00, 0x00, 0x00, 0x02,
        ]
        .into_iter()
        .collect();
        assert_eq!(req.to_vec(), want);
        // 位标志读回 = change-port（0x06 掩码后）
        assert_eq!(change_request_flags(&req), Some(CHANGE_PORT_FLAG));
    }

    /// 非成功响应类型（0x0102 失败态）→ None。
    #[test]
    fn parse_rejects_non_success_type() {
        let txn = [0u8; 12];
        let mut resp = build_success_response(SocketAddr::from(([10, 0, 0, 1], 5)), &txn);
        resp[1] = 0x02; // 0x0102 Binding Error Response
        assert_eq!(parse_xor_mapped(&resp, &txn), None);
    }

    /// magic cookie 不符 → None（金样 drop-bad-cookie 同因）。
    #[test]
    fn parse_rejects_bad_cookie() {
        let txn: [u8; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        let mut resp = build_success_response(SocketAddr::from(([10, 0, 0, 1], 5)), &txn);
        resp[4] = 0xde;
        assert_eq!(parse_xor_mapped(&resp, &txn), None);
    }

    /// 事务 ID 回带不一致 → None（防串包——多请求并发时唯一配对键）。
    #[test]
    fn parse_rejects_txn_mismatch() {
        let txn = [1u8; 12];
        let resp = build_success_response(SocketAddr::from(([10, 0, 0, 1], 5)), &txn);
        assert_eq!(parse_xor_mapped(&resp, &[2u8; 12]), None);
    }

    /// 响应短于报头 → None（金样 drop-short-packet 同因）。
    #[test]
    fn parse_rejects_short_packet() {
        assert_eq!(parse_xor_mapped(&[0u8; 10], &[0u8; 12]), None);
    }

    /// family 非 IPv4（0x02=v6，子集冻结口径）→ None。
    #[test]
    fn parse_rejects_non_ipv4_family() {
        let txn = [7u8; 12];
        let mut resp = build_success_response(SocketAddr::from(([10, 0, 0, 1], 5)), &txn);
        resp[HEADER_SIZE + 4 + 1] = 0x02;
        assert_eq!(parse_xor_mapped(&resp, &txn), None);
    }

    /// 属性值域越出 msgLen 边界（attrLen 撒谎）→ None（防越界读）。
    #[test]
    fn parse_rejects_truncated_attr() {
        let txn = [9u8; 12];
        let mut resp = build_success_response(SocketAddr::from(([10, 0, 0, 1], 5)), &txn);
        let n = resp.len();
        resp[2..4].copy_from_slice(&((n - HEADER_SIZE + 4) as u16).to_be_bytes()); // msgLen 拉大
        resp.truncate(n); // 实际数据不变 → 值域越界
        assert_eq!(parse_xor_mapped(&resp, &txn), None);
    }

    /// 未知属性在前 → 走查跳过后仍能取到 XOR-MAPPED（RFC 5389 §15 扩展容忍；
    /// 含 attrLen=3 的 4B 对齐补齐路径）。
    #[test]
    fn parse_skips_unknown_attr_with_padding() {
        let txn = [3u8; 12];
        let resp = build_success_response(SocketAddr::from(([172, 16, 1, 2], 1000)), &txn);
        // 前插一个 attrLen=3 的未知属性（type 0xdead）：TLV 头 4B + 值 3B + 补齐 1B
        let mut padded: Vec<u8> = Vec::new();
        padded.extend_from_slice(&0xdeadu16.to_be_bytes());
        padded.extend_from_slice(&3u16.to_be_bytes());
        padded.extend_from_slice(&[0xaa, 0xbb, 0xcc, 0x00]); // 3B 值 + 1B 填充
        let msg = resp[HEADER_SIZE..].to_vec();
        padded.extend_from_slice(&msg);
        let new_msg_len = padded.len() as u16;
        let mut full = resp[..HEADER_SIZE].to_vec();
        full[2..4].copy_from_slice(&new_msg_len.to_be_bytes());
        full.extend_from_slice(&padded);
        let parsed = parse_xor_mapped(&full, &txn).expect("unknown attr must be skipped");
        assert_eq!(parsed, SocketAddr::from(([172, 16, 1, 2], 1000)));
    }

    /// mock 响应构造器与解析器互为逆变换（编解码闭环——真机服务器产码另行由
    /// 金样向量锚定，此处只锚「自产自销」一致性）。
    #[test]
    fn build_response_roundtrips_through_parse() {
        let txn: [u8; 12] = [
            0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc,
        ];
        let src = SocketAddr::from(([192, 168, 7, 9], 55555));
        assert_eq!(
            parse_xor_mapped(&build_success_response(src, &txn), &txn),
            Some(src)
        );
    }

    /// 事务 ID 随机性烟测：连续 2 构造不重复（SystemRandom 生效的弱断言——
    /// 12B 随机碰撞概率工程零）。
    #[test]
    fn new_txn_id_non_deterministic() {
        let a = new_txn_id();
        let b = new_txn_id();
        assert_ne!(a, b, "two fresh txn ids must differ");
    }
}
