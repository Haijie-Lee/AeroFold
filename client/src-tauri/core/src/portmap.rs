//! 端口映射候选生产者（批 2026-10-18-nat-traversal-two-way T2，K1/K5；K2 分型锚在
//! strict_direct::portmap_candidate）。
//!
//! 映射腿 = one_way_blocked（对端 NAT hairpin 拒绝）死方向的修复路径：本端向网关
//! 申请 external=internal 的 UDP 映射，对端经映射地址直拨本端（T1 对照组实证：
//! MiniUPnPd AddPortMapping 后 5/5 探针穿透）。降级链 IGD→NAT-PMP→PCP→None，
//! 全程预算 2s（K5 钉值 [`PORTMAP_BUDGET`]）。
//!
//! 手卷零新依赖（选型判断入 commit message：igd/rupnp 维护活跃度判据双 FAIL——
//! igd 末次提交 2023-05-02、rupnp 2025-06-30，均超「近 12 个月」门槛；且两件只
//! 覆盖 IGD 腿，NAT-PMP/PCP 腿无论选谁都要手卷）。STUN 手卷先例 =
//! aerofold-checkup/src/stun.rs。
//!
//! SSDP 用未连接 UDP 形态（bind+send_to/recv_from，禁 connect）：connected UDP
//! 被 OS 源过滤吞异源回包（应答器非 1900 端口的单播回包会被内核丢弃）。
//!
//! 测试注记：单元测试经 `acquire_chain` seam 注入回环 mock 目标（零组播、零外网
//! 依赖）；[`acquire_portmap`] 设双层 hermeticity 闸禁触真网——(a) 壳内单测二进制
//!（cfg(test)）恒禁；(b) 其余进程须显式 `AEROFOLD_PORTMAP=1`（生产 app 启动首行
//! 置开 = 映射轨默认可用；src-tauri 集成测试/harness 不置 = 零组播零拨网关）。
//! 真机链路归 T6 活体验证。

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use tokio::net::UdpSocket;

/// K5 钉值：acquire 全程预算（设计值）。
pub(crate) const PORTMAP_BUDGET: Duration = Duration::from_secs(2);
/// 映射租约（brief 钉值：lease=3600s；NAT-PMP/PCP 请求侧同值）。
const LEASE_SECS: u32 = 3600;
/// SSDP 组播端点（UPnP 规范值）。
const SSDP_MULTICAST: SocketAddr =
    SocketAddr::new(IpAddr::V4(Ipv4Addr::new(239, 255, 255, 250)), 1900);
/// M-SEARCH 应答收集窗（客户端侧上界；预算内截断）。
const SSDP_COLLECT_WINDOW: Duration = Duration::from_millis(800);
/// 首应答后的短续收窗：留跨设备到达余量后早收（省预算，等满窗无益）。
const SSDP_DEBOUNCE: Duration = Duration::from_millis(250);
/// IGD 段预算上界（发现收集 + 描述拉取 + 双 SOAP），给降级链留时段。
const IGD_STAGE_WINDOW: Duration = Duration::from_secs(1);
/// NAT-PMP / PCP 段预算上界（两轮 UDP 交换余量）。
const PMP_WINDOW: Duration = Duration::from_millis(400);
const PCP_WINDOW: Duration = Duration::from_millis(400);
/// NAT-PMP/PCP 共用 UDP 端口（RFC 6886/6887 规范值）。
const NAT_PORT: u16 = 5351;
/// M-SEARCH 双 ST：IGD 专用型 + 根设备型（MiniUPnPd 两者皆应答；T1 实测形态）。
const ST_IGD: &str = "urn:schemas-upnp-org:device:InternetGatewayDevice:1";
const ST_ROOT: &str = "upnp:rootdevice";
/// LOCATION 收集上界（预算守护——异源应答洪泛不拖链）。
const MAX_LOCATIONS: usize = 4;
/// 删除窗（独立于 acquire 预算——收尾时刻与 acquire 时刻解耦）。
const DELETE_WINDOW: Duration = Duration::from_secs(2);

/// K1 契约：端口映射租约。公开面 = mapped/lease_secs 两键 + [`PortmapLease::release`]；
/// 私有 `delete` 承载 Drop/release 双路删除上下文，构造仅经 [`acquire_portmap`]
///（模块外不可字面构造——模块公开面最小化）。
#[derive(Debug)]
pub struct PortmapLease {
    pub mapped: std::net::SocketAddr,
    pub lease_secs: u32,
    delete: Option<DeleteCtx>,
}

/// 删除上下文（Drop/release 共用）：三种降级链各自的原生删除语义。
#[derive(Debug)]
enum DeleteCtx {
    /// IGD：SOAP DeletePortMapping 至 controlURL。
    Igd {
        control: reqwest::Url,
        service_type: String,
        external_port: u16,
    },
    /// NAT-PMP：同线形请求 lifetime=0 重发即删（RFC 6886 §3.3）。
    Pmp {
        gw: SocketAddr,
        internal_port: u16,
        external_port: u16,
    },
    /// PCP：MAP 请求 lifetime=0（同 nonce）（RFC 6887 §11）。
    Pcp {
        gw: SocketAddr,
        nonce: [u8; 12],
        internal_port: u16,
    },
}

/// K1 诊断 reason 闭集（四值）。语义 = 链终止级位：no_gateway = 网关未知
///（NAT-PMP/PCP 无从发起）；igd_timeout = 预算在 IGD 段耗尽；natpmp_fail /
/// pcp_fail = 对应段收尾失败（协议拒/应答超时/预算耗尽）。
#[derive(Debug)]
enum AbsentReason {
    IgdTimeout,
    NatpmpFail,
    PcpFail,
    NoGateway,
}

impl AbsentReason {
    fn as_str(&self) -> &'static str {
        match self {
            AbsentReason::IgdTimeout => "igd_timeout",
            AbsentReason::NatpmpFail => "natpmp_fail",
            AbsentReason::PcpFail => "pcp_fail",
            AbsentReason::NoGateway => "no_gateway",
        }
    }
}

/// K1 契约签名：acquire 映射租约（内部降级链 IGD→NAT-PMP→PCP→None，全部失败
/// 返 None + warn 一行；acquire 结果必落一行诊断，K10 同通道 = stderr）。
pub async fn acquire_portmap(local_port: u16, budget: Duration) -> Option<PortmapLease> {
    // hermeticity 闸（T2 fix-4）：portmap 自身单测经 acquire_chain seam 走回环 mock，
    // 不经本闸
    if !portmap_enabled() {
        return None;
    }
    let deadline = Instant::now() + budget;
    let gateway = discover_gateway().map(|ip| SocketAddr::from((ip, NAT_PORT)));
    let http = reqwest::Client::builder().build().ok();
    let reason = match http {
        // HTTP 客户端构建失败归 IGD 段（唯 IGD 段消费 HTTP）
        None => AbsentReason::IgdTimeout,
        Some(ref http) => {
            match acquire_chain(local_port, deadline, SSDP_MULTICAST, gateway, http).await {
                Ok(lease) => {
                    // K1：acquire 结果必落一行诊断
                    eprintln!(
                        "[portmap] mapped={} lease={}",
                        lease.mapped, lease.lease_secs
                    );
                    return Some(lease);
                }
                Err(reason) => reason,
            }
        }
    };
    eprintln!("[portmap] absent reason={}", reason.as_str());
    None
}

/// 显式启用读数（唯一 env 读点；生产 run() 置开）。防回归断言面 =
/// portmap_env_gate_requires_explicit_opt_in。
fn portmap_env_gate_open() -> bool {
    std::env::var_os("AEROFOLD_PORTMAP").is_some()
}

/// 闸总判：单测二进制（cfg(test)）恒禁——env 误置也不放行；其余进程显式置
/// AEROFOLD_PORTMAP=1 才开（测试/harness 进程默认关 = hermeticity）。
fn portmap_enabled() -> bool {
    !cfg!(test) && portmap_env_gate_open()
}

/// 降级链编排（seam：ssdp_target/gateway 可注入——单测回环 mock 面；生产侧由
/// [`acquire_portmap`] 供组播端点与 route 表网关）。reason = 链终止级位（见
/// [`AbsentReason`]）。
async fn acquire_chain(
    local_port: u16,
    deadline: Instant,
    ssdp_target: SocketAddr,
    gateway: Option<SocketAddr>,
    http: &reqwest::Client,
) -> Result<PortmapLease, AbsentReason> {
    let igd_dl = (Instant::now() + IGD_STAGE_WINDOW).min(deadline);
    if let Some(lease) = igd_acquire(local_port, igd_dl, ssdp_target, http).await {
        return Ok(lease);
    }
    if Instant::now() >= deadline {
        return Err(AbsentReason::IgdTimeout);
    }
    let Some(gw) = gateway else {
        return Err(AbsentReason::NoGateway);
    };
    let pmp_dl = (Instant::now() + PMP_WINDOW).min(deadline);
    if let Some(lease) = natpmp_acquire(gw, local_port, pmp_dl).await {
        return Ok(lease);
    }
    if Instant::now() >= deadline {
        return Err(AbsentReason::NatpmpFail);
    }
    let pcp_dl = (Instant::now() + PCP_WINDOW).min(deadline);
    pcp_acquire(gw, local_port, pcp_dl)
        .await
        .ok_or(AbsentReason::PcpFail)
}

/// IGD 腿：SSDP 发现 → 设备描述 XML → controlURL → AddPortMapping →
/// GetExternalIPAddress（映射应答不带外 IP/端口，外 IP 唯一来源 = 此动作——
/// T1 实测 MiniUPnPd 可用）。多设备逐个尝试，单设备失败不拖链。
async fn igd_acquire(
    local_port: u16,
    dl: Instant,
    ssdp_target: SocketAddr,
    http: &reqwest::Client,
) -> Option<PortmapLease> {
    let disc_dl = (Instant::now() + SSDP_COLLECT_WINDOW).min(dl);
    for loc in ssdp_discover(ssdp_target, disc_dl).await {
        let Ok(base) = reqwest::Url::parse(&loc) else {
            continue;
        };
        // 内网 IP = 对 IGD 主机的路由探测结果（connect 只做选路不出包）——SOAP
        // NewInternalClient 必需（网关按它转发映射）；探测失败 = 本设备跳过
        let Some(host) = base.host_str().and_then(|h| h.parse::<IpAddr>().ok()) else {
            continue;
        };
        let host_addr = SocketAddr::new(host, base.port_or_known_default().unwrap_or(80));
        let Some(internal) = lan_ip_towards(host_addr) else {
            continue;
        };
        let Some(desc) = http_get(http, base.clone(), dl).await else {
            continue;
        };
        let Some((st, cu)) = extract_control_url(&desc) else {
            continue;
        };
        let Ok(control) = base.join(&cu) else {
            continue;
        };
        // 外部端口请求值 = internal（非通配——端口被占路由器报错拒，链降级续走；
        // 应答不回显端口，成功即视为按请求值生效）
        let add_body = format!(
            "<u:AddPortMapping xmlns:u=\"{st}\"><NewRemoteHost></NewRemoteHost>\
             <NewExternalPort>{local_port}</NewExternalPort><NewProtocol>UDP</NewProtocol>\
             <NewInternalPort>{local_port}</NewInternalPort>\
             <NewInternalClient>{internal}</NewInternalClient><NewEnabled>1</NewEnabled>\
             <NewPortMappingDescription>AeroFold</NewPortMappingDescription>\
             <NewLeaseDuration>{LEASE_SECS}</NewLeaseDuration></u:AddPortMapping>"
        );
        let add_ok = matches!(
            soap_post(http, &control, &st, "AddPortMapping", &add_body, dl).await,
            Some(b) if b.contains("AddPortMappingResponse")
        );
        if !add_ok {
            continue;
        }
        let ext_ip = soap_post(
            http,
            &control,
            &st,
            "GetExternalIPAddress",
            &format!("<u:GetExternalIPAddress xmlns:u=\"{st}\"/>"),
            dl,
        )
        .await
        .as_deref()
        .and_then(|b| between(b, "<NewExternalIPAddress>", "</NewExternalIPAddress>"))
        .and_then(|s| s.parse::<IpAddr>().ok())
        .filter(|ip| !ip.is_unspecified());
        match ext_ip {
            Some(ip) => {
                return Some(PortmapLease {
                    mapped: SocketAddr::new(ip, local_port),
                    lease_secs: LEASE_SECS,
                    delete: Some(DeleteCtx::Igd {
                        control,
                        service_type: st,
                        external_port: local_port,
                    }),
                })
            }
            // 映射已建但外 IP 未知 = 对端无从拨的废映射 → 尽力删后试下一设备
            None => igd_delete(http, &control, &st, local_port, dl).await,
        }
    }
    None
}

/// SSDP M-SEARCH（未连接形 send_to/recv_from）+ 应答 LOCATION 收集。
/// 单测 seam：target 为回环单播端点（零组播、不惊动真网）；生产为组播端点。
async fn ssdp_discover(target: SocketAddr, dl: Instant) -> Vec<String> {
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0").await else {
        return Vec::new();
    };
    // HOST 头恒组播规范形（单播 mock 不校验 HOST；真实应答器按 ST 应答）
    for st in [ST_IGD, ST_ROOT] {
        let msearch = format!(
            "M-SEARCH * HTTP/1.1\r\nHOST: {SSDP_MULTICAST}\r\nMAN: \"ssdp:discover\"\r\n\
             MX: 1\r\nST: {st}\r\n\r\n"
        );
        if sock.send_to(msearch.as_bytes(), target).await.is_err() {
            return Vec::new();
        }
    }
    let mut out: Vec<String> = Vec::new();
    let mut first_at: Option<Instant> = None;
    let mut buf = [0u8; 2048];
    while Instant::now() < dl && out.len() < MAX_LOCATIONS {
        // 首应答后续收一个 shake 窗（多设备同窗去重），即闭早收
        if first_at.is_some_and(|t| t.elapsed() >= SSDP_DEBOUNCE) {
            break;
        }
        match tokio::time::timeout(remaining(dl), sock.recv_from(&mut buf)).await {
            Ok(Ok((n, _src))) => {
                let msg = String::from_utf8_lossy(&buf[..n]);
                if let Some(loc) = header_value(&msg, "LOCATION") {
                    if !out.contains(&loc) {
                        out.push(loc);
                    }
                    if first_at.is_none() {
                        first_at = Some(Instant::now());
                    }
                }
            }
            // recv 错（Windows ICMP 反噬 WSAECONNRESET 等）= socket 态不可靠，
            // 应答收集即止（零应答 = 本级失败，链降级续走）
            Ok(Err(_)) => break,
            Err(_) => break, // 窗闭
        }
    }
    out
}

async fn http_get(http: &reqwest::Client, url: reqwest::Url, dl: Instant) -> Option<String> {
    let resp = tokio::time::timeout(remaining(dl), http.get(url).send())
        .await
        .ok()?
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    tokio::time::timeout(remaining(dl), resp.text())
        .await
        .ok()?
        .ok()
}

/// SOAP POST（HTTP/TCP 至 controlURL；UPnP Fault 也在 200 体内——调用方按动作
/// 回应标签判成败，非仅状态码）。
async fn soap_post(
    http: &reqwest::Client,
    control: &reqwest::Url,
    service_type: &str,
    action: &str,
    inner: &str,
    dl: Instant,
) -> Option<String> {
    let envelope = format!(
        "<?xml version=\"1.0\"?>\r\n<s:Envelope \
         xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>{inner}</s:Body>\
         </s:Envelope>"
    );
    let fut = http
        .post(control.clone())
        .header("Content-Type", "text/xml; charset=\"utf-8\"")
        .header("SOAPAction", format!("\"{service_type}#{action}\""))
        .body(envelope)
        .send();
    let resp = tokio::time::timeout(remaining(dl), fut).await.ok()?.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    tokio::time::timeout(remaining(dl), resp.text())
        .await
        .ok()?
        .ok()
}

/// 设备描述 XML → (serviceType, controlURL)：按 </service> 块切分后标签字面夹取
///（禁正则——贪婪跨 service 块误捕）；服务闭集 = WANIPConnection（v1/v2）与
/// WANPPPConnection（均承载 PortMapping 动作）。
fn extract_control_url(desc: &str) -> Option<(String, String)> {
    for block in desc.split("</service>") {
        let Some(st) = between(block, "<serviceType>", "</serviceType>") else {
            continue;
        };
        if !(st.contains("WANIPConnection") || st.contains("WANPPPConnection")) {
            continue;
        }
        let Some(cu) = between(block, "<controlURL>", "</controlURL>") else {
            continue;
        };
        return Some((st.to_string(), decode_xml_entities(cu)));
    }
    None
}

/// XML 标签夹取：首开标签与紧随首个闭标签之间（非贪婪），两端 trim。
fn between<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = s.find(open)? + open.len();
    let end = start + s[start..].find(close)?;
    Some(s[start..end].trim())
}

/// controlURL 常见 XML 实体还原（&amp; 最后替换防二次解码）。
fn decode_xml_entities(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// 报文头取值（SSDP 应答/HTTP 头共用；大小写不敏感）。
fn header_value(msg: &str, name: &str) -> Option<String> {
    msg.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        if k.trim().eq_ignore_ascii_case(name) {
            Some(v.trim().to_string())
        } else {
            None
        }
    })
}

/// IGD 删除（尽力而为，失败仅 warn——K1 删除面不传播错误）。
async fn igd_delete(
    http: &reqwest::Client,
    control: &reqwest::Url,
    service_type: &str,
    external_port: u16,
    dl: Instant,
) {
    let body = format!(
        "<u:DeletePortMapping xmlns:u=\"{service_type}\"><NewRemoteHost></NewRemoteHost>\
         <NewExternalPort>{external_port}</NewExternalPort>\
         <NewProtocol>UDP</NewProtocol></u:DeletePortMapping>"
    );
    let ok = matches!(
        soap_post(http, control, service_type, "DeletePortMapping", &body, dl).await,
        Some(b) if b.contains("DeletePortMappingResponse")
    );
    if !ok {
        eprintln!("[portmap] delete warn: igd DeletePortMapping not confirmed");
    }
}

/// NAT-PMP 腿（RFC 6886）：先公网地址轮（opcode 0）再 UDP 映射轮（opcode 1）。
/// 注：映射应答不带外 IP，无地址轮则 mapped 无从构造——opcode 语义 = §3.2 一手
/// 核验「0=地址 1=Map UDP 2=Map TCP」（T2 fix-2 审查裁定：上轮 2=UDP 系纠反）；
/// brief 所记「protocol 字段=17」为 PCP MAP 形混入（NAT-PMP 无该字段）。
async fn natpmp_acquire(gw: SocketAddr, local_port: u16, dl: Instant) -> Option<PortmapLease> {
    let sock = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    let addr = pmp_round(&sock, gw, &pmp_addr_request(), 128, dl).await?;
    if addr.len() < 12 {
        return None;
    }
    let ext = Ipv4Addr::new(addr[8], addr[9], addr[10], addr[11]);
    if ext.is_unspecified() {
        return None;
    }
    let req = pmp_map_request(local_port, local_port, LEASE_SECS);
    let resp = pmp_round(&sock, gw, &req, 129, dl).await?;
    if resp.len() < 16 {
        return None;
    }
    // 回带校验：private port 回显 = 请求值（防陈旧应答串对）
    if u16::from_be_bytes([resp[8], resp[9]]) != local_port {
        return None;
    }
    let assigned = u16::from_be_bytes([resp[10], resp[11]]);
    let lifetime = u32::from_be_bytes([resp[12], resp[13], resp[14], resp[15]]);
    if assigned == 0 || lifetime == 0 {
        return None;
    }
    Some(PortmapLease {
        mapped: SocketAddr::new(IpAddr::V4(ext), assigned),
        lease_secs: lifetime,
        delete: Some(DeleteCtx::Pmp {
            gw,
            internal_port: local_port,
            external_port: assigned,
        }),
    })
}

/// NAT-PMP 公网地址请求（RFC 6886 §3.1：2B）。
fn pmp_addr_request() -> [u8; 2] {
    [0, 0]
}

/// NAT-PMP UDP 映射请求（RFC 6886 §3.2：12B）。
fn pmp_map_request(internal: u16, external_suggest: u16, lifetime: u32) -> [u8; 12] {
    let mut m = [0u8; 12];
    m[1] = 1; // opcode = Map UDP（RFC 6886 §3.2：0=地址 1=UDP 2=TCP；fix-2 审查裁定）
    m[4..6].copy_from_slice(&internal.to_be_bytes());
    m[6..8].copy_from_slice(&external_suggest.to_be_bytes());
    m[8..12].copy_from_slice(&lifetime.to_be_bytes());
    m
}

/// NAT-PMP 单轮交换：同源 + 回带 opcode（请求位 | 128）+ result=0 才算有效应答；
/// recv 错按 socket 不可靠处理（本级失败，链降级）。
async fn pmp_round(
    sock: &UdpSocket,
    gw: SocketAddr,
    req: &[u8],
    expect_opcode: u8,
    dl: Instant,
) -> Option<Vec<u8>> {
    sock.send_to(req, gw).await.ok()?;
    let mut buf = [0u8; 64];
    while Instant::now() < dl {
        match tokio::time::timeout(remaining(dl), sock.recv_from(&mut buf)).await {
            Ok(Ok((n, src)))
                if src == gw
                    && n >= 4
                    && buf[0] == 0
                    && buf[1] == expect_opcode
                    && u16::from_be_bytes([buf[2], buf[3]]) == 0 =>
            {
                return Some(buf[..n].to_vec());
            }
            Ok(Ok(_)) => continue, // 异源/异 opcode/报错应答：续收至窗闭
            Ok(Err(_)) => return None,
            Err(_) => return None, // 窗闭
        }
    }
    None
}

/// PCP 腿（RFC 6887）：MAP opcode=1、protocol=17（UDP）；帧形 = §11.1 Figure 9/10
/// 一手核验（T2 fix-3 审查裁定）：24B 公共头 + 36B MAP 载荷 = 60B，Mapping Nonce
/// 96 bits @24-35、protocol@36、internal port@40-41、assigned ext port@42-43、
/// ext IP@44-59。
async fn pcp_acquire(gw: SocketAddr, local_port: u16, dl: Instant) -> Option<PortmapLease> {
    use rand::RngCore;
    let sock = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    // 客户端地址字段须与本端出口 IP 一致（服务端校验源地址一致性，§8.1）
    let client = lan_ip_towards(gw)?;
    // Nonce 96 bits：前 4B 随机 + 后 8B 零填（§11.1 零是合法 nonce；回带校验按全 12B）
    let mut nonce = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce[..4]);
    let req = pcp_map_request(local_port, local_port, LEASE_SECS, &nonce, client);
    let resp = pcp_round(&sock, gw, &req, &nonce, dl).await?;
    if resp.len() < 60 {
        return None;
    }
    let assigned = u16::from_be_bytes([resp[42], resp[43]]);
    let lifetime = u32::from_be_bytes([resp[4], resp[5], resp[6], resp[7]]);
    if assigned == 0 || lifetime == 0 {
        return None;
    }
    // 分配外 IP = 指派地址 @44-59（IPv4 映射形；纯 v6 视图对本端 v4 punch socket
    // 无用 → 失败）
    let seg = [
        u16::from_be_bytes([resp[44], resp[45]]),
        u16::from_be_bytes([resp[46], resp[47]]),
        u16::from_be_bytes([resp[48], resp[49]]),
        u16::from_be_bytes([resp[50], resp[51]]),
        u16::from_be_bytes([resp[52], resp[53]]),
        u16::from_be_bytes([resp[54], resp[55]]),
        u16::from_be_bytes([resp[56], resp[57]]),
        u16::from_be_bytes([resp[58], resp[59]]),
    ];
    let ext_ip = if seg[..5].iter().all(|&s| s == 0) && seg[5] == 0xffff {
        IpAddr::V4(Ipv4Addr::new(
            (seg[6] >> 8) as u8,
            (seg[6] & 0xff) as u8,
            (seg[7] >> 8) as u8,
            (seg[7] & 0xff) as u8,
        ))
    } else {
        return None;
    };
    Some(PortmapLease {
        mapped: SocketAddr::new(ext_ip, assigned),
        lease_secs: lifetime,
        delete: Some(DeleteCtx::Pcp {
            gw,
            nonce,
            internal_port: local_port,
        }),
    })
}

/// PCP MAP 请求（RFC 6887 §11.1 Figure 9：24B 公共头 + 36B MAP 载荷 = 60B）。
fn pcp_map_request(
    internal: u16,
    external_suggest: u16,
    lifetime: u32,
    nonce: &[u8; 12],
    client: IpAddr,
) -> [u8; 60] {
    let mut m = [0u8; 60];
    m[0] = 2; // version
    m[1] = 1; // opcode = MAP
    m[4..8].copy_from_slice(&lifetime.to_be_bytes());
    let client_v6 = match client {
        IpAddr::V4(v4) => v4.to_ipv6_mapped(),
        IpAddr::V6(v6) => v6,
    };
    m[8..24].copy_from_slice(&client_v6.octets());
    m[24..36].copy_from_slice(nonce); // Mapping Nonce 96 bits
    m[36] = 17; // protocol = UDP（IANA 17）
    m[40..42].copy_from_slice(&internal.to_be_bytes());
    m[42..44].copy_from_slice(&external_suggest.to_be_bytes());
    // m[44..60] 建议外 IP :: = 服务端指派（已清零）
    m
}

/// PCP 单轮交换：同源 + version=2 + opcode=MAP|128 + result=0 + 12B nonce 全量回带。
async fn pcp_round(
    sock: &UdpSocket,
    gw: SocketAddr,
    req: &[u8; 60],
    nonce: &[u8; 12],
    dl: Instant,
) -> Option<Vec<u8>> {
    sock.send_to(req, gw).await.ok()?;
    let mut buf = [0u8; 128];
    while Instant::now() < dl {
        match tokio::time::timeout(remaining(dl), sock.recv_from(&mut buf)).await {
            Ok(Ok((n, src)))
                if src == gw
                    && n >= 60
                    && buf[0] == 2
                    && buf[1] == 129
                    && buf[3] == 0
                    && buf[24..36] == *nonce =>
            {
                return Some(buf[..n].to_vec());
            }
            Ok(Ok(_)) => continue,
            Ok(Err(_)) => return None,
            Err(_) => return None,
        }
    }
    None
}

/// 本端出口 IP：throwaway UDP connect 只做路由选路（不出数据包）——lan IP 发现
/// 手法与 strict_direct::lan_ip_via_connect 同式（portmap 自包含，不反向依赖策略层）。
fn lan_ip_towards(dst: SocketAddr) -> Option<IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect(dst).ok()?;
    Some(s.local_addr().ok()?.ip())
}

/// 默认网关发现（NAT-PMP/PCP 目标）。Windows route print -4 数据行全数字形态
///（表头本地化不影响数据行）；macOS route -n get default；Linux /proc/net/route
///（网关小端十六进制，swap_bytes 还原网络序）。失败 → None → 链以 no_gateway 收口。
#[cfg(windows)]
fn discover_gateway() -> Option<IpAddr> {
    let out = std::process::Command::new("route")
        .args(["print", "-4", "0.0.0.0"])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).lines().find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.first() == Some(&"0.0.0.0") && f.get(1) == Some(&"0.0.0.0") {
            f.get(2).and_then(|g| g.parse().ok())
        } else {
            None
        }
    })
}

#[cfg(target_os = "macos")]
fn discover_gateway() -> Option<IpAddr> {
    let out = std::process::Command::new("route")
        .args(["-n", "get", "default"])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).lines().find_map(|l| {
        l.trim()
            .strip_prefix("gateway:")
            .and_then(|g| g.trim().parse().ok())
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
fn discover_gateway() -> Option<IpAddr> {
    let s = std::fs::read_to_string("/proc/net/route").ok()?;
    s.lines().skip(1).find_map(|l| {
        let f: Vec<&str> = l.split('\t').collect();
        if f.get(1) == Some(&"00000000") {
            u32::from_str_radix(f.get(2)?.trim(), 16)
                .ok()
                .map(|v| IpAddr::V4(Ipv4Addr::from(v.swap_bytes())))
        } else {
            None
        }
    })
}

#[cfg(not(any(windows, unix)))]
fn discover_gateway() -> Option<IpAddr> {
    None
}

impl PortmapLease {
    /// K5：显式释放（会话收尾调用，优先于 Drop 路径——同步 await 结果可观测）。
    /// take 后 delete=None，随后的 Drop 不再二次删除。
    pub async fn release(mut self) {
        if let Some(ctx) = self.delete.take() {
            release_delete(ctx).await;
        }
    }
}

impl Drop for PortmapLease {
    fn drop(&mut self) {
        let Some(ctx) = self.delete.take() else {
            return;
        };
        // K5：Drop = fire-and-forget 删除（进程异常退出路径）；无 runtime 时跳过仅
        // warn；runtime 关闭期 spawn 会 panic——catch 兜底（防抖，Note① fix-1）
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    handle.spawn(release_delete(ctx))
                }));
            }
            Err(_) => eprintln!("[portmap] delete skipped (no runtime)"),
        }
    }
}

/// 三链原生删除（尽力而为；IGD 核对回应标签，UDP 腿发后即弃）。
async fn release_delete(ctx: DeleteCtx) {
    match ctx {
        DeleteCtx::Igd {
            control,
            service_type,
            external_port,
        } => {
            let dl = Instant::now() + DELETE_WINDOW;
            let Ok(http) = reqwest::Client::builder().build() else {
                eprintln!("[portmap] delete warn: http client build failed");
                return;
            };
            igd_delete(&http, &control, &service_type, external_port, dl).await;
        }
        DeleteCtx::Pmp {
            gw,
            internal_port,
            external_port,
        } => {
            let Ok(sock) = UdpSocket::bind("0.0.0.0:0").await else {
                eprintln!("[portmap] delete warn: natpmp socket bind failed");
                return;
            };
            let req = pmp_map_request(internal_port, external_port, 0);
            if sock.send_to(&req, gw).await.is_err() {
                eprintln!("[portmap] delete warn: natpmp delete send failed");
            }
        }
        DeleteCtx::Pcp {
            gw,
            nonce,
            internal_port,
        } => {
            let Some(client) = lan_ip_towards(gw) else {
                eprintln!("[portmap] delete warn: pcp route probe failed");
                return;
            };
            let Ok(sock) = UdpSocket::bind("0.0.0.0:0").await else {
                eprintln!("[portmap] delete warn: pcp socket bind failed");
                return;
            };
            let req = pcp_map_request(internal_port, internal_port, 0, &nonce, client);
            if sock.send_to(&req, gw).await.is_err() {
                eprintln!("[portmap] delete warn: pcp delete send failed");
            }
        }
    }
}

/// 剩余预算（deadline 夹取；恒 ≥ 0）。
fn remaining(dl: Instant) -> Duration {
    dl.saturating_duration_since(Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    type SoapLog = Arc<Mutex<Vec<String>>>;

    /// 设备描述 mock：controlURL 取 T1 实测 MiniUPnPd 形态（/ctl/IPConn）；前置一个
    /// 非映射服务（Layer3Forwarding）验证服务闭集过滤不误捕。
    const MOCK_DESC_XML: &str = "<?xml version=\"1.0\"?>\n\
        <root xmlns=\"urn:schemas-upnp-org:device-1-0\">\n\
        <device>\n\
        <deviceType>urn:schemas-upnp-org:device:InternetGatewayDevice:1</deviceType>\n\
        <serviceList>\n\
        <service>\n\
        <serviceType>urn:schemas-upnp-org:service:Layer3Forwarding:1</serviceType>\n\
        <serviceId>urn:upnp-org:serviceId:L3Forwarding1</serviceId>\n\
        <controlURL>/ctl/L3F</controlURL>\n\
        </service>\n\
        <service>\n\
        <serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType>\n\
        <serviceId>urn:upnp-org:serviceId:WANIPConn1</serviceId>\n\
        <controlURL>/ctl/IPConn</controlURL>\n\
        <eventSubURL>/evt/IPConn</eventSubURL>\n\
        <SCPDURL>/ipconn.xml</SCPDURL>\n\
        </service>\n\
        </serviceList>\n\
        </device>\n\
        </root>\n";

    /// SOAP 动作分发应答（mock 面）：外 IP 用 TEST-NET-3 锚定值。
    fn mock_soap_response(body: &str) -> String {
        let st = "urn:schemas-upnp-org:service:WANIPConnection:1";
        if body.contains("GetExternalIPAddress") {
            format!(
                "<u:GetExternalIPAddressResponse xmlns:u=\"{st}\">\
                 <NewExternalIPAddress>203.0.113.9</NewExternalIPAddress>\
                 </u:GetExternalIPAddressResponse>"
            )
        } else if body.contains("DeletePortMapping") {
            format!("<u:DeletePortMappingResponse xmlns:u=\"{st}\"></u:DeletePortMappingResponse>")
        } else if body.contains("AddPortMapping") {
            format!("<u:AddPortMappingResponse xmlns:u=\"{st}\"></u:AddPortMappingResponse>")
        } else {
            String::new()
        }
    }

    /// 最小 IGD HTTP mock（派单钉归属：in-module mock，T4 迁 testutil 单源）：
    /// GET desc → 描述 XML；POST controlURL → SOAP 动作分发应答；请求体逐条入日志
    ///（AddPortMapping internal 端口 / DeletePortMapping 断言面）。
    async fn spawn_mock_igd_http() -> (SocketAddr, SoapLog) {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("mock igd bind");
        let addr = listener.local_addr().expect("mock igd local addr");
        let log: SoapLog = Arc::new(Mutex::new(Vec::new()));
        let log_task = log.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let log = log_task.clone();
                tokio::spawn(async move {
                    let Some((head, body)) = read_http_request(&mut stream).await else {
                        return;
                    };
                    log.lock().expect("soap log poisoned").push(body.clone());
                    let resp_body = if head.starts_with("GET ") {
                        MOCK_DESC_XML.to_string()
                    } else {
                        mock_soap_response(&body)
                    };
                    write_http_response(&mut stream, &resp_body).await;
                });
            }
        });
        (addr, log)
    }

    async fn read_http_request(s: &mut TcpStream) -> Option<(String, String)> {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            let n = s.read(&mut chunk).await.ok()?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
            if let Some(hs) = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4) {
                let head = String::from_utf8_lossy(&buf[..hs]).to_string();
                let cl = header_value(&head, "Content-Length")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                if buf.len() >= hs + cl {
                    let body = String::from_utf8_lossy(&buf[hs..hs + cl]).to_string();
                    return Some((head, body));
                }
            }
        }
        None
    }

    async fn write_http_response(s: &mut TcpStream, body: &str) {
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/xml; charset=\"utf-8\"\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = s.write_all(resp.as_bytes()).await;
        let _ = s.shutdown().await;
    }

    /// SSDP mock：回环单播端点收 M-SEARCH 回 200 OK + LOCATION（零组播）。
    async fn spawn_mock_ssdp(location: &str) -> SocketAddr {
        let sock = UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("mock ssdp bind");
        let addr = sock.local_addr().expect("mock ssdp local addr");
        let reply = format!(
            "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nST: {ST_IGD}\r\n\
             LOCATION: {location}\r\nUSN: uuid:mock::{ST_IGD}\r\n\r\n"
        );
        tokio::spawn(async move {
            let mut buf = [0u8; 1024];
            loop {
                let Ok((n, src)) = sock.recv_from(&mut buf).await else {
                    return;
                };
                if n > 8 && &buf[..8] == b"M-SEARCH" {
                    let _ = sock.send_to(reply.as_bytes(), src).await;
                }
            }
        });
        addr
    }

    /// 静默 UDP 端点（持活不回包）：IGD/网关超时路径的确定性载体——bind-then-drop
    /// 空端口会引 ICMP 反噬使时序不确定，持活端点窗闭即超时，全平台同判。
    async fn spawn_silent() -> SocketAddr {
        let sock = UdpSocket::bind("127.0.0.1:0").await.expect("silent bind");
        let addr = sock.local_addr().expect("silent local addr");
        tokio::spawn(async move {
            let mut buf = [0u8; 64];
            loop {
                if sock.recv(&mut buf).await.is_err() {
                    return;
                }
            }
        });
        addr
    }

    /// NAT-PMP mock：地址轮（opcode 0 → 128）回 TEST-NET-3 IP；映射轮（**opcode 1 →
    /// 129**，RFC 6886 §3.2 fix-2 裁定值）回显请求端口、lifetime 钉 3600。实收 opcode
    /// 逐条入日志（fix-2 防镜像 bug 断言面：验协议，不验代码自己）；opcode 2 = Map
    /// TCP 语义 → 拒答不回（客户端若发出 2，映射轮必超时红）。
    async fn spawn_mock_natpmp() -> (SocketAddr, Arc<Mutex<Vec<u8>>>) {
        let sock = UdpSocket::bind("127.0.0.1:0").await.expect("mock pmp bind");
        let addr = sock.local_addr().expect("mock pmp local addr");
        let log: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
        let log_task = log.clone();
        tokio::spawn(async move {
            let mut buf = [0u8; 64];
            loop {
                let Ok((n, src)) = sock.recv_from(&mut buf).await else {
                    return;
                };
                if n < 2 || buf[0] != 0 {
                    continue;
                }
                log_task.lock().expect("pmp log poisoned").push(buf[1]);
                let mut resp = [0u8; 16];
                let internal = u16::from_be_bytes([buf[4], buf[5]]);
                match buf[1] {
                    // 地址轮请求恰 2B（RFC 6886 §3.1）——12B 过滤会把它误吞
                    0 => {
                        resp[..12].copy_from_slice(&[0, 128, 0, 0, 0, 0, 0, 0, 203, 0, 113, 7]);
                    }
                    // 映射轮请求 12B（§3.2，opcode=1 = Map UDP）
                    1 if n >= 12 => {
                        resp[1] = 129; // 应答 opcode = 请求 | 128
                        resp[8..10].copy_from_slice(&internal.to_be_bytes());
                        resp[10..12].copy_from_slice(&internal.to_be_bytes());
                        resp[12..16].copy_from_slice(&LEASE_SECS.to_be_bytes());
                    }
                    // 2 = Map TCP：UDP mock 按 TCP 语义拒答（不回包）
                    _ => continue,
                }
                let _ = sock.send_to(&resp, src).await;
            }
        });
        (addr, log)
    }

    /// PCP mock（fix-3）：校验帧形才应答——60B / version=2 / opcode=MAP /
    /// protocol=17@36 / internal port@40-41 / nonce 12B@24-35 回带；应答按 Figure 10
    /// 形（60B，assigned ext port@42-43 = internal，ext IP@44-59 = ::ffff:203.0.113.8）。
    /// 实收帧长入日志（52B 旧帧形 = 错位实现 → 无应答必红）。version≠2（NAT-PMP v0
    /// 请求）不理——portmap_fallback_pcp 借此天然覆盖 NAT-PMP 超时降级 PCP 链。
    async fn spawn_mock_pcp() -> (SocketAddr, Arc<Mutex<Vec<usize>>>) {
        let sock = UdpSocket::bind("127.0.0.1:0").await.expect("mock pcp bind");
        let addr = sock.local_addr().expect("mock pcp local addr");
        let log: Arc<Mutex<Vec<usize>>> = Arc::new(Mutex::new(Vec::new()));
        let log_task = log.clone();
        tokio::spawn(async move {
            let mut buf = [0u8; 128];
            loop {
                let Ok((n, src)) = sock.recv_from(&mut buf).await else {
                    return;
                };
                log_task.lock().expect("pcp log poisoned").push(n);
                // 帧形闸：60B + v2 + MAP + protocol=17（UDP）——任一不符不理
                if n != 60 || buf[0] != 2 || buf[1] != 1 || buf[36] != 17 {
                    continue;
                }
                let internal = u16::from_be_bytes([buf[40], buf[41]]);
                let mut resp = [0u8; 60];
                resp[0] = 2;
                resp[1] = 129; // opcode = MAP | 128（R 位）
                resp[3] = 0; // result code = 0（成功）
                resp[4..8].copy_from_slice(&LEASE_SECS.to_be_bytes());
                resp[24..36].copy_from_slice(&buf[24..36]); // nonce 回带（12B）
                resp[36] = 17;
                resp[40..42].copy_from_slice(&internal.to_be_bytes());
                resp[42..44].copy_from_slice(&internal.to_be_bytes()); // assigned = 请求值
                                                                       // resp[44..60] = ::ffff:203.0.113.8（IPv4-mapped TEST-NET-3）
                resp[54] = 0xff;
                resp[55] = 0xff;
                resp[56..60].copy_from_slice(&[203, 0, 113, 8]);
                let _ = sock.send_to(&resp, src).await;
            }
        });
        (addr, log)
    }

    async fn test_http_client() -> reqwest::Client {
        reqwest::Client::builder()
            .build()
            .expect("test http client")
    }

    /// K1 成功路径：mock IGD 全链（SSDP → desc → controlURL → Add → GetExternalIP）；
    /// 断言 mapped 与 SOAP 请求 internal 端口一致（派单测试要求）+ lease 钉值。
    #[tokio::test]
    async fn portmap_acquire_success() {
        let (http_addr, log) = spawn_mock_igd_http().await;
        let location = format!("http://{http_addr}/desc.xml");
        let ssdp = spawn_mock_ssdp(&location).await;
        let http = test_http_client().await;
        let lease = acquire_chain(
            44444,
            Instant::now() + Duration::from_secs(5),
            ssdp,
            None,
            &http,
        )
        .await
        .expect("mock IGD must produce lease");
        assert_eq!(
            lease.mapped,
            SocketAddr::from(([203, 0, 113, 9], 44444)),
            "mapped = 外 IP:请求外部端口（=internal）"
        );
        assert_eq!(lease.lease_secs, LEASE_SECS);
        let bodies = log.lock().expect("soap log poisoned").clone();
        let add = bodies
            .iter()
            .find(|b| b.contains("<u:AddPortMapping "))
            .expect("AddPortMapping captured");
        assert!(
            add.contains("<NewInternalPort>44444</NewInternalPort>"),
            "SOAP internal 端口须与 mapped 一致: {add}"
        );
        assert!(
            add.contains("<NewProtocol>UDP</NewProtocol>"),
            "映射传输协议 = UDP 语义: {add}"
        );
        assert!(
            add.contains("<NewExternalPort>44444</NewExternalPort>"),
            "外部端口请求值 = internal（非通配）: {add}"
        );
        assert!(
            add.contains("<NewLeaseDuration>3600</NewLeaseDuration>"),
            "租约钉值 3600s: {add}"
        );
        lease.release().await; // 显式释放（断言后清理，防测试尾 Drop spawn 与断言竞速）
    }

    /// 降级链：IGD 静默超时 → NAT-PMP 成功。
    #[tokio::test]
    async fn portmap_fallback_natpmp() {
        let igd_silent = spawn_silent().await;
        let (gw, pmp_log) = spawn_mock_natpmp().await;
        let http = test_http_client().await;
        let lease = acquire_chain(
            44445,
            Instant::now() + Duration::from_secs(5),
            igd_silent,
            Some(gw),
            &http,
        )
        .await
        .expect("natpmp leg must produce lease");
        assert_eq!(
            lease.mapped,
            SocketAddr::from(([203, 0, 113, 7], 44445)),
            "NAT-PMP 腿 mapped = 地址轮 IP:映射轮端口"
        );
        assert_eq!(lease.lease_secs, LEASE_SECS);
        // fix-2 防镜像 bug：mock 实收 opcode 断言——验协议（RFC 6886 §3.2 一手原文
        // 「1 - Map UDP / 2 - Map TCP」），不验代码自己
        let opcodes = pmp_log.lock().expect("pmp log poisoned").clone();
        assert!(
            opcodes.contains(&0),
            "公网地址轮 opcode=0 必发: {opcodes:?}"
        );
        assert!(
            opcodes.contains(&1),
            "UDP 映射轮 opcode=1 必发（RFC 6886 §3.2）: {opcodes:?}"
        );
        assert!(
            !opcodes.contains(&2),
            "禁发 opcode=2（=Map TCP——协议错即映射轮无应答必红）: {opcodes:?}"
        );
        lease.release().await;
    }

    /// 降级链末级（fix-3）：IGD 静默 + NAT-PMP 静默（v0 请求被 PCP mock 的 v2 帧形
    /// 闸拒答 → 400ms 窗闭降级）→ PCP MAP 成功；mock 校验帧形（60B/version/opcode/
    /// protocol@36/端口@40-41/nonce@24-35）才应答——帧形错位即全程无应答必红。
    #[tokio::test]
    async fn portmap_fallback_pcp() {
        let igd_silent = spawn_silent().await;
        // 网关单端点 = PCP mock：NAT-PMP 与 PCP 同端口（RFC 双协议共用 5351 语义）
        let (gw, pcp_log) = spawn_mock_pcp().await;
        let http = test_http_client().await;
        let lease = acquire_chain(
            44449,
            Instant::now() + Duration::from_secs(10),
            igd_silent,
            Some(gw),
            &http,
        )
        .await
        .expect("pcp leg must produce lease");
        assert_eq!(
            lease.mapped,
            SocketAddr::from(([203, 0, 113, 8], 44449)),
            "PCP 腿 mapped = 指派外 IP(v4-mapped 还原):指派端口(=internal)"
        );
        assert_eq!(lease.lease_secs, LEASE_SECS, "租约 = 应答 lifetime 字段");
        let frames = pcp_log.lock().expect("pcp log poisoned").clone();
        assert!(
            frames.contains(&60),
            "mock 必实收 60B 合规帧（Figure 9 帧形）: {frames:?}"
        );
        assert!(
            !frames.contains(&52),
            "禁发 52B 旧帧形（nonce 4B 错位实现防回归）: {frames:?}"
        );
        lease.release().await;
    }

    /// K5 会话收尾（fix-1）：会话闭包收口行调用形态（send_engine/recv_answer 同形
    /// `if let Some(l) = lease.take() { l.release().await }`）→ mock 在收尾点收到
    /// DeletePortMapping；release 后 take 置 None，Drop 兜底不重复删除（恰一帧）。
    #[tokio::test]
    async fn portmap_release_on_session_end() {
        let (http_addr, log) = spawn_mock_igd_http().await;
        let location = format!("http://{http_addr}/desc.xml");
        let ssdp = spawn_mock_ssdp(&location).await;
        let http = test_http_client().await;
        // 引擎侧持有形态 = Option（Direct 臂装入；Relay/无映射臂 None）
        let mut session_lease: Option<PortmapLease> = acquire_chain(
            44450,
            Instant::now() + Duration::from_secs(5),
            ssdp,
            None,
            &http,
        )
        .await
        .ok();
        assert!(session_lease.is_some(), "lease 随会话出壳");
        // —— 会话收尾收口行（引擎闭包同形）——
        if let Some(l) = session_lease.take() {
            l.release().await;
        }
        // release 是同步 await：删除应答落账后恰一帧（Drop 双发 = 泄漏二次删除，红）
        let deadline = Instant::now() + Duration::from_secs(3);
        let deletes = loop {
            let n = {
                log.lock()
                    .expect("soap log poisoned")
                    .iter()
                    .filter(|b| b.contains("DeletePortMapping"))
                    .count()
            };
            if n > 0 {
                break n;
            }
            assert!(
                Instant::now() < deadline,
                "会话收尾 DeletePortMapping 必须在 3s 内抵达 mock"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        assert_eq!(deletes, 1, "收尾释放恰一删除帧——Drop 兜底不得重复");
        // session_lease 已 take=None：此处 scope 结束 Drop 为 no-op（不产生第二帧）
    }

    /// 防回归（fix-4 hermeticity 闸）：env 须显式置 AEROFOLD_PORTMAP 才开；单测
    /// 二进制 cfg(test) 恒禁——env 误置也不放行（core 单测 + ui 集成测试全 hermetic
    /// 的闸层不变量）。
    #[test]
    fn portmap_env_gate_requires_explicit_opt_in() {
        // AEROFOLD_PORTMAP 全仓唯一读点 = portmap_env_gate_open——并行测试零竞争
        std::env::remove_var("AEROFOLD_PORTMAP");
        assert!(!portmap_env_gate_open(), "未显式置开 = 闸关");
        assert!(
            !portmap_enabled(),
            "单测二进制 cfg(test) 恒禁（闸总判第一优先级）"
        );
        std::env::set_var("AEROFOLD_PORTMAP", "1");
        assert!(portmap_env_gate_open(), "显式置开后 env 读数开");
        assert!(
            !portmap_enabled(),
            "cfg(test) 优先于 env：单测二进制 env 已置仍不放行"
        );
        std::env::remove_var("AEROFOLD_PORTMAP");
    }

    /// 全败：IGD 静默 + 网关静默（NAT-PMP/PCP 双轮超时）→ None；完成即零 panic。
    #[tokio::test]
    async fn portmap_all_fail_none() {
        let igd_silent = spawn_silent().await;
        let gw_silent = spawn_silent().await;
        let http = test_http_client().await;
        let r = acquire_chain(
            44446,
            Instant::now() + Duration::from_secs(10),
            igd_silent,
            Some(gw_silent),
            &http,
        )
        .await;
        assert!(r.is_err(), "全链失败必须 Err");
    }

    /// 预算超时：mock 全静默 + 300ms 预算 → None 且耗时 ≤ budget+500ms（K5 钉值
    /// 2s 的等比缩水验证——段窗全部夹 Deadline，无静默悬挂）。
    #[tokio::test]
    async fn portmap_budget_timeout() {
        let igd_silent = spawn_silent().await;
        let gw_silent = spawn_silent().await;
        let http = test_http_client().await;
        let budget = Duration::from_millis(300);
        let t0 = Instant::now();
        let r = acquire_chain(44447, t0 + budget, igd_silent, Some(gw_silent), &http).await;
        let elapsed = t0.elapsed();
        assert!(r.is_err(), "预算耗尽必须 None/Err");
        assert!(
            elapsed <= budget + Duration::from_millis(500),
            "耗时 {elapsed:?} 必须落在 budget+500ms 内"
        );
    }

    /// Drop 删除路径：租约 drop → fire-and-forget DeletePortMapping 落 mock 日志
    ///（外部端口 + UDP 语义断言）。
    #[tokio::test]
    async fn portmap_drop_delete() {
        let (http_addr, log) = spawn_mock_igd_http().await;
        let location = format!("http://{http_addr}/desc.xml");
        let ssdp = spawn_mock_ssdp(&location).await;
        let http = test_http_client().await;
        let lease = acquire_chain(
            44448,
            Instant::now() + Duration::from_secs(5),
            ssdp,
            None,
            &http,
        )
        .await
        .expect("lease for drop");
        drop(lease);
        // spawn fire-and-forget 异步落账：轮询 mock 日志至 DeletePortMapping 出现
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let captured = {
                let bodies = log.lock().expect("soap log poisoned");
                bodies
                    .iter()
                    .find(|b| b.contains("DeletePortMapping"))
                    .cloned()
            };
            match captured {
                Some(del) => {
                    assert!(
                        del.contains("<NewExternalPort>44448</NewExternalPort>"),
                        "删除须指外部端口: {del}"
                    );
                    assert!(
                        del.contains("<NewProtocol>UDP</NewProtocol>"),
                        "删除协议 = UDP: {del}"
                    );
                    break;
                }
                None => {
                    assert!(
                        Instant::now() < deadline,
                        "DeletePortMapping 必须在 3s 内抵达 mock"
                    );
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            }
        }
    }

    /// XML 夹取面：非贪婪首标签语义 + 服务闭集过滤（Layer3Forwarding 不误捕）+ 实体还原。
    #[test]
    fn extract_control_url_picks_portmapping_service() {
        let (st, cu) = extract_control_url(MOCK_DESC_XML).expect("controlURL");
        assert_eq!(st, "urn:schemas-upnp-org:service:WANIPConnection:1");
        assert_eq!(cu, "/ctl/IPConn");
        let escaped = "<service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1\
             </serviceType><controlURL>/ctl?a=1&amp;b=2</controlURL></service>";
        assert_eq!(
            extract_control_url(escaped).expect("escaped").1,
            "/ctl?a=1&b=2"
        );
        assert_eq!(extract_control_url("<root></root>"), None);
    }
}
