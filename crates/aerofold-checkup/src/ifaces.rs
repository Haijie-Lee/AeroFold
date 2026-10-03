//! 网卡枚举 + 地址过滤表（Layer A 前半）。枚举 API 面首跑核实结论（2026-10-02，
//! 本机 Windows SDK 10.0.26100.0 头文件实文比对）：
//! - 选 GetAdaptersAddresses（iphlpapi 族）单 API 同时取 单播地址(v4+v6) + Mtu +
//!   FriendlyName + OperStatus + IfType——brief 备选 GetIfEntry 需另建 MIB_IFROW
//!   表再按 IfIndex 关联地址，双 API 面冗余；Mtu 字段自 XP 版即有（iptypes.h:320）。
//! - 结构布局逐字段对齐 SDK 实文：IP_ADAPTER_ADDRESSES_LH（iptypes.h:286-350，
//!   头部 union{Alignment|{Length,IfIndex}} 8B + Next@8 + FirstUnicastAddress@24 +
//!   FriendlyName@72 + Mtu@96 + IfType@100 + OperStatus@104 + ZoneIndices 至 176）
//!   与 IP_ADAPTER_UNICAST_ADDRESS_LH（iptypes.h:113-133，union 8B + Next@8 +
//!   SOCKET_ADDRESS Address@16）。LH 独有尾段（TransmitLinkSpeed 起）不声明——
//!   缓冲按 API 回报 Size 分配，尾截字段不读即无害（读面全在版本稳定前缀内）。
//! - 常量：IfOperStatusUp=1（shared/ifdef.h:333）、IF_TYPE_SOFTWARE_LOOPBACK=24
//!   （shared/ipifcons.h:67）、GAA_FLAG_SKIP_*=0x2|0x4|0x8（um/iptypes.h:403-405）、
//!   ERROR_BUFFER_OVERFLOW=111（shared/winerror.h:964）。
//!
//! 非 Windows 降级：std 无网卡枚举 API，枚举返回空 + MTU None（brief 钦定降级
//! 形态）；default_route 不受影响（connect idiom 跨平台）。

use std::net::IpAddr;

/// 单网卡单地址条目（一卡多址 = 多条目，同 name/mtu）。
#[derive(Debug, Clone)]
pub(crate) struct IfaceAddr {
    /// 适配器友好名：lib 面仅作首跑核实留痕（enumerate_first_run_on_host 打印
    /// 供人审布局），报告字段族无承载位——沿 transport-relay jwt.rs:31 判例
    /// cfg_attr 放行非测试构建的未读。
    #[cfg_attr(not(test), allow(dead_code))]
    pub name: String,
    pub mtu: Option<u32>,
    pub addr: IpAddr,
}

/// 枚举本机非环回、OperStatus=Up 的适配器地址。失败态（API 异常/缓冲涨不动）
/// 返回空表并由调用面降级（地址/MTU 留空，nat 分类照常走 connect idiom）。
#[cfg(windows)]
pub(crate) fn enumerate() -> Vec<IfaceAddr> {
    use std::ffi::c_void;

    // 值全部出自本机 SDK 10.0.26100.0 实文（见文件头注）——禁凭记忆写协议常量。
    const AF_UNSPEC: u32 = 0;
    const GAA_FLAG_SKIP_ANYCAST: u32 = 0x0002;
    const GAA_FLAG_SKIP_MULTICAST: u32 = 0x0004;
    const GAA_FLAG_SKIP_DNS_SERVER: u32 = 0x0008;
    const ERROR_BUFFER_OVERFLOW: u32 = 111;
    const ERROR_NO_DATA: u32 = 232;
    const IF_OPER_STATUS_UP: u32 = 1;
    const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;

    #[repr(C)]
    struct SocketAddress {
        lp_sockaddr: *mut Sockaddr,
        i_sockaddr_length: i32,
        // repr(C) 尾部自动补齐到指针对齐 → x64 恰 16B（SDK SOCKET_ADDRESS 同形）
    }

    /// IP_ADAPTER_UNICAST_ADDRESS_LH 读面子集（iptypes.h:113-133 实文布局）：
    /// 头部 union（Alignment|{Length,Flags}）内容不读、只承载 8B 对齐；
    /// PrefixOrigin 起尾段不读——缓冲按 API 回报 Size 分配，尾截字段不触即无害。
    #[repr(C)]
    struct IpAdapterUnicastAddress {
        _align: u64,
        next: *mut IpAdapterUnicastAddress,
        address: SocketAddress, // @16
    }

    /// IP_ADAPTER_ADDRESSES_LH 读面子集（iptypes.h:286-350 实文布局；偏移经
    /// 逐字段对齐核算：Next@8 / FirstUnicastAddress@24 / FriendlyName@72 /
    /// Mtu@96 / IfType@100 / OperStatus@104 / ZoneIndices 止于 176）。LH 尾段
    /// （TransmitLinkSpeed 起的 Vista+ 字段）不声明——读面全在版本稳定前缀内。
    #[repr(C)]
    struct IpAdapterAddresses {
        _align: u64,
        next: *mut IpAdapterAddresses,
        adapter_name: *const u8,
        first_unicast: *mut IpAdapterUnicastAddress,
        first_anycast: *mut c_void,
        first_multicast: *mut c_void,
        first_dns_server: *mut c_void,
        dns_suffix: *const u16,
        description: *const u16,
        friendly_name: *const u16,
        physical_address: [u8; 8], // MAX_ADAPTER_ADDRESS_LENGTH=8（iptypes.h:38）
        physical_address_length: u32,
        flags: u32,
        mtu: u32,
        if_type: u32,
        oper_status: u32,
        ipv6_if_index: u32,
        zone_indices: [u32; 16],
    }

    #[link(name = "iphlpapi")]
    extern "system" {
        fn GetAdaptersAddresses(
            family: u32,
            flags: u32,
            reserved: *mut c_void,
            addresses: *mut u8,
            size_pointer: *mut u32,
        ) -> u32;
    }

    // 缓冲涨径：ERROR_BUFFER_OVERFLOW 时 size 已被 API 更新为所需值，翻倍重试；
    // 4 轮涨不动 = 病态环境，降级空表（不 panic——体检面禁把宿主机拖崩）。
    let mut size: u32 = 16 * 1024;
    let mut outcome: Option<(u32, Vec<u64>)> = None;
    for _ in 0..4 {
        // 8 字节对齐缓冲（Vec<u8> 为 1 对齐，转 IpAdapterAddresses 指针属理论
        // UB——C2 审查 M-4；u64 数组满足 Win32 结构体指针对齐要求）
        let mut buf = vec![0u64; size.div_ceil(8) as usize];
        let rc = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC,
                GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if rc == 0 || rc != ERROR_BUFFER_OVERFLOW {
            outcome = Some((rc, buf));
            break;
        }
        size = size.saturating_mul(2);
    }
    let Some((rc, buf)) = outcome else {
        eprintln!("checkup: GetAdaptersAddresses buffer kept overflowing, degraded to empty");
        return Vec::new();
    };
    if rc != 0 {
        // ERROR_NO_DATA（无地址适配器）= 合法空态不算故障；其余记弃因降级
        if rc != ERROR_NO_DATA {
            eprintln!("checkup: GetAdaptersAddresses rc={rc}, degraded to empty");
        }
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut node = buf.as_ptr() as *const IpAdapterAddresses;
    while !node.is_null() {
        let ad = unsafe { &*node };
        if ad.oper_status == IF_OPER_STATUS_UP && ad.if_type != IF_TYPE_SOFTWARE_LOOPBACK {
            let name = unsafe { wchar_to_string(ad.friendly_name) };
            let mtu = (ad.mtu > 0).then_some(ad.mtu);
            let mut ua = ad.first_unicast;
            while !ua.is_null() {
                let u = unsafe { &*ua };
                if let Some(addr) =
                    unsafe { parse_sockaddr(u.address.lp_sockaddr, u.address.i_sockaddr_length) }
                {
                    out.push(IfaceAddr {
                        name: name.clone(),
                        mtu,
                        addr,
                    });
                }
                ua = u.next;
            }
        }
        node = ad.next;
    }
    out
}

/// Winsock sockaddr 最小形（family + 14B 载荷）；IP 解析按 family 分支
/// 直接偏移取字节，不建 sockaddr_in/in6 全形。
#[cfg(windows)]
#[repr(C)]
struct Sockaddr {
    family: u16,
    data: [u8; 14],
}

/// UTF-16 → String（到 NUL 截断；非严格解码 lossy——FriendlyName 只作观测名）。
#[cfg(windows)]
unsafe fn wchar_to_string(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *p.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
}

/// sockaddr 字节面解析：v4 = family@0 + port@2(BE) + addr@4；v6 = family@0 +
/// port@2(BE) + flowinfo@4 + addr@8。family 为 USHORT 主机序（from_ne_bytes）。
#[cfg(windows)]
unsafe fn parse_sockaddr(sa: *mut Sockaddr, len: i32) -> Option<IpAddr> {
    const AF_INET: u16 = 2;
    const AF_INET6: u16 = 23;
    if sa.is_null() || len < 8 {
        return None;
    }
    let raw = sa.cast::<u8>();
    let family = u16::from_ne_bytes([*raw, *raw.add(1)]);
    match family {
        AF_INET => Some(IpAddr::V4(std::net::Ipv4Addr::new(
            *raw.add(4),
            *raw.add(5),
            *raw.add(6),
            *raw.add(7),
        ))),
        AF_INET6 if len as usize >= 24 => {
            let mut octets = [0u8; 16];
            for (i, b) in octets.iter_mut().enumerate() {
                *b = *raw.add(8 + i);
            }
            Some(IpAddr::V6(std::net::Ipv6Addr::from(octets)))
        }
        _ => None,
    }
}

/// 非 Windows 降级面（std 无枚举 API；live/真机验证面 = 本仓部署目标 Windows）。
#[cfg(not(windows))]
pub(crate) fn enumerate() -> Vec<IfaceAddr> {
    Vec::new()
}

/// v6 过滤表（plan C2 ④ 逐字：滤 fe80::/10 链路本地 / fc00::/7 ULA /
/// 2001::/32 Teredo / 2002::/16 6to4）——(网络前缀, 前缀长) 对，u128 位比较。
const FILTERED_V6_NETS: [([u8; 16], u8); 4] = [
    ([0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 10), // 链路本地
    ([0xfc, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 7),  // ULA（fd00::/8 含于 /7）
    ([0x20, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 32), // Teredo
    ([0x20, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 16), // 6to4
];

/// v6 地址过滤判定：过滤表命中或结构位（回环 ::1 / 组播 ff00::/8 / 未指定 ::）
/// 命中即滤；GUA（2000::/3 减表）保留为 ipv6_gua。
pub(crate) fn is_filtered_v6(ip: std::net::Ipv6Addr) -> bool {
    if ip.is_loopback() || ip.is_multicast() || ip.is_unspecified() {
        return true;
    }
    let v = u128::from_be_bytes(ip.octets());
    FILTERED_V6_NETS.iter().any(|(net, prefix)| {
        let n = u128::from_be_bytes(*net);
        // prefix=0 表项不存在（表全为非零前缀），守卫移位下溢仅为全值域纯函数稳态
        let mask = if *prefix == 0 {
            0
        } else {
            u128::MAX << (128 - *prefix as u32)
        };
        v & mask == n & mask
    })
}

/// RFC1918 私网（10/8、172.16/12、192.168/16）——语义= strictly RFC1918，
/// 100.64/10（RFC6598 共享面）不算，另走 is_cgnat。
pub(crate) fn is_rfc1918(ip: std::net::Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 10 || (o[0] == 172 && (16..=31).contains(&o[1])) || (o[0] == 192 && o[1] == 168)
}

/// RFC6598 运营商级 NAT 共享地址（100.64/10）。
pub(crate) fn is_cgnat(ip: std::net::Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 100 && (64..=127).contains(&o[1])
}

/// 公网 v4（非回环/私网/CGNAT/链路本地/未指定/广播）——NAT 分类 Public 前提与
/// multi_nat 启发输入。
pub(crate) fn is_public_v4(ip: std::net::Ipv4Addr) -> bool {
    !ip.is_loopback()
        && !ip.is_unspecified()
        && !ip.is_broadcast()
        && !ip.is_link_local()
        && !is_rfc1918(ip)
        && !is_cgnat(ip)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv6Addr;

    // ---- v6 过滤表全分支（plan ④：过滤表常量+单测） ----

    #[test]
    fn v6_link_local_filtered() {
        assert!(is_filtered_v6("fe80::1".parse::<Ipv6Addr>().unwrap()));
        assert!(is_filtered_v6("febf:ffff::1".parse::<Ipv6Addr>().unwrap())); // /10 上界内
    }

    #[test]
    fn v6_ula_filtered() {
        assert!(is_filtered_v6("fc00::1".parse::<Ipv6Addr>().unwrap()));
        assert!(is_filtered_v6("fd12:3456::1".parse::<Ipv6Addr>().unwrap())); // fd00::/8 ⊂ fc00::/7
    }

    #[test]
    fn v6_teredo_filtered() {
        assert!(is_filtered_v6("2001::1".parse::<Ipv6Addr>().unwrap()));
        assert!(is_filtered_v6(
            "2001:0:ffff:ffff::1".parse::<Ipv6Addr>().unwrap()
        ));
    }

    #[test]
    fn v6_6to4_filtered() {
        assert!(is_filtered_v6("2002::1".parse::<Ipv6Addr>().unwrap()));
        assert!(is_filtered_v6(
            "2002:c0a8:0101::1".parse::<Ipv6Addr>().unwrap()
        ));
    }

    #[test]
    fn v6_gua_kept() {
        // GUA 且不在任何过滤表段（2001:4860::/32 ≠ 2001::/32——Teredo 判定按 /32）
        assert!(!is_filtered_v6(
            "2001:4860:4860::8888".parse::<Ipv6Addr>().unwrap()
        ));
        assert!(!is_filtered_v6(
            "2606:4700::1111".parse::<Ipv6Addr>().unwrap()
        ));
        assert!(!is_filtered_v6("2400:cb00::1".parse::<Ipv6Addr>().unwrap()));
    }

    #[test]
    fn v6_structural_filtered() {
        assert!(is_filtered_v6(Ipv6Addr::LOCALHOST)); // ::1
        assert!(is_filtered_v6("ff02::1".parse::<Ipv6Addr>().unwrap())); // 组播
        assert!(is_filtered_v6(Ipv6Addr::UNSPECIFIED)); // ::
    }

    // ---- v4 过滤表全分支（含边界） ----

    #[test]
    fn v4_rfc1918_ranges_and_boundaries() {
        assert!(is_rfc1918("10.1.2.3".parse().unwrap()));
        assert!(is_rfc1918("172.16.0.0".parse().unwrap()));
        assert!(is_rfc1918("172.31.255.255".parse().unwrap()));
        assert!(is_rfc1918("192.168.1.1".parse().unwrap()));
        // /12 边界外两例
        assert!(!is_rfc1918("172.15.255.255".parse().unwrap()));
        assert!(!is_rfc1918("172.32.0.0".parse().unwrap()));
    }

    #[test]
    fn v4_cgnat_range_and_boundaries() {
        assert!(is_cgnat("100.64.0.0".parse().unwrap()));
        assert!(is_cgnat("100.127.255.255".parse().unwrap()));
        assert!(!is_cgnat("100.63.255.255".parse().unwrap()));
        assert!(!is_cgnat("100.128.0.0".parse().unwrap()));
    }

    #[test]
    fn v4_public_disposition() {
        assert!(is_public_v4("8.8.8.8".parse().unwrap()));
        assert!(!is_public_v4("10.0.0.1".parse().unwrap())); // 私网
        assert!(!is_public_v4("100.64.0.1".parse().unwrap())); // CGNAT
        assert!(!is_public_v4("127.0.0.1".parse().unwrap())); // 回环
        assert!(!is_public_v4("169.254.1.1".parse().unwrap())); // 链路本地
        assert!(!is_public_v4("0.0.0.0".parse().unwrap())); // 未指定
    }

    // ---- 枚举首跑核实（本地系统调用，无网络出站；真机 Windows 预期非空） ----

    #[test]
    fn enumerate_first_run_on_host() {
        let ifaces = enumerate();
        // 结构性断言：条目名非空（FriendlyName 面可用）；mtu 只能是 None 或 >0
        // （0 值必须折叠为 None——MTU 未知字段的降级形态，brief 钦定）
        for ia in &ifaces {
            assert!(
                !ia.name.is_empty(),
                "adapter friendly name must be non-empty"
            );
            if let Some(mtu) = ia.mtu {
                assert!(mtu > 0, "zero mtu must fold to None");
            }
        }
        // 首跑核实留痕（report 引用面）：真机枚举原值打印，非空 = GAA 读面子集布局成立
        println!("enumerate_first_run_on_host: {} entries", ifaces.len());
        for ia in &ifaces {
            println!("  {} mtu={:?} addr={}", ia.name, ia.mtu, ia.addr);
        }
        if cfg!(windows) && ifaces.is_empty() {
            // Windows 真机空枚举不炸测（虚拟机/极简容器边角），但必须显式留痕供人审
            println!("WARN: windows host produced empty adapter list (review layout)");
        }
    }
}
