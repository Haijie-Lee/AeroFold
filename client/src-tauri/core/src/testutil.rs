//! 测试专用 HTTP/1.1 mock 应答器（PC-01 T4：mock_http 三份收敛单源）——**生产路径禁用**。
//!
//! 前身三份（strict_direct_loop.rs / answer_interop.rs 壳外 mod mock_http + commands.rs
//! #[cfg(test)] mod test_http）：pub(crate) 面对集成测试不可见，被迫逐份复刻；收敛为
//! 无条件 pub（先例 transport-quic::testutil）。两个入口：
//! - [`spawn_ok`]：循环 accept，每连接收一请求恒回 200 `{}`（集成测试 REST mock 面）；
//! - [`spawn_server`]：按 responses 序逐连接回一响应，耗尽即停收；recorded.len() =
//!   已 accept 连接数（accept 即计数占位，零出站负向断言的计数面）。
//!
//! [`Recorded`] 取超集三字段（含 head）：既有 path/body 消费点零涟漪，head 供发起链
//! Idempotency-Key/Bearer 头断言。
//!
//! K7 迁移单源（批 2026-10-18-nat-traversal-two-way T4）：T2 mock IGD 应答器全套
//!（SSDP/描述 XML/SOAP/NAT-PMP/PCP/静默端点，原宿主 portmap.rs 测试模块）与 T3
//! 单向丢包仿真（spawn_one_way_mock+MockAction，原宿主 strict_direct.rs 测试模块）
//! 一并迁入本文件——迁移判据=原宿主文件内无副本、本文件内恰一份；T2/T3 测试改引
//! 不改断言语义，本 harness（tests/strict_direct_loop.rs）与 core 单测同源消费。

use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aerofold_transport::TransportConn;
use aerofold_transport_quic::conn::{accept_or_open, endpoint_from_socket};
use aerofold_transport_quic::controller::{fpx_decode, fpx_encode};
use aerofold_transport_quic::identity::{Identity, SERVER_NAME};
use aerofold_transport_quic::punch::{encode_packet, PunchPacket, Role};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Debug, Clone)]
pub struct Recorded {
    pub path: String,
    pub body: String,
    /// 原始请求头块（含请求行）：发起链 Idempotency-Key/Bearer 头断言面
    ///（pair 发起测试新增；既有测试只读 path/body 零涟漪）。
    pub head: String,
}

pub type Log = Arc<Mutex<Vec<Recorded>>>;

/// AN-06 T3（R-A8）：运行表计数断言串行锁——send_engine/recv_answer 运行表是全局
/// 静态表（并行测试共表），`active_send_count/active_answer_count` 的精确计数断言
/// 必须独占测量窗口；触表测试统一持锁（生产路径禁用，与本模块其余件同纪律）。
/// 中毒→into_inner 续用（相邻测试 panic 不连锁放大）。
pub static RUN_TABLE_SERIAL: Mutex<()> = Mutex::new(());

/// 循环 accept 应答器：每连接收一请求恒回 200 `{}`，记录 path+body 供断言与
/// guest 侧「对端候选发现」消费（strict_direct_loop 判例语义原样）。
pub async fn spawn_ok() -> (String, Log) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    let log_task = log.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let log = log_task.clone();
            tokio::spawn(async move {
                if let Some(rec) = read_request(&mut stream).await {
                    log.lock().unwrap().push(rec);
                }
                let _ = stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
                    )
                    .await;
            });
        }
    });
    (format!("http://{addr}"), log)
}

/// 按序耗尽应答器：responses 逐连接回一响应，耗尽即停收（commands.rs test_http
/// 判例语义原样；T8 presence 测试复用 challenge 腿同源）。
pub async fn spawn_server(responses: Vec<(u16, String)>) -> (String, Log) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    tokio::spawn(serve(listener, responses, log.clone()));
    (format!("http://{addr}"), log)
}

async fn serve(listener: TcpListener, responses: Vec<(u16, String)>, log: Log) {
    for (status, body) in responses {
        let (mut stream, _) = match listener.accept().await {
            Ok(x) => x,
            Err(_) => return,
        };
        // accept 即计数（连接本身即「出站」证据；读失败时占位保留）
        log.lock().unwrap().push(Recorded {
            path: "<connect>".to_string(),
            body: String::new(),
            head: String::new(),
        });
        if let Some(req) = read_request(&mut stream).await {
            let mut guard = log.lock().unwrap();
            *guard.last_mut().unwrap() = req;
        }
        write_response(&mut stream, status, &body).await;
    }
}

async fn read_request(stream: &mut TcpStream) -> Option<Recorded> {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end;
    loop {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos;
            break;
        }
    }
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let path = head.lines().next()?.split_whitespace().nth(1)?.to_string();
    let content_len: usize = head
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())?
        })
        .unwrap_or(0);
    let want = header_end + 4 + content_len;
    while buf.len() < want {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body = String::from_utf8_lossy(&buf[header_end + 4..]).to_string();
    Some(Recorded { path, body, head })
}

async fn write_response(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        _ => "Error",
    };
    let out = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(out.as_bytes()).await;
    let _ = stream.shutdown().await;
}

// ---------- mock IGD 应答器全套（K7 迁移单源；原宿主 portmap.rs 测试模块） ----------

/// SOAP 动作请求体日志（AddPortMapping internal 端口 / DeletePortMapping 断言面）。
pub type SoapLog = Arc<Mutex<Vec<String>>>;

/// 设备描述 mock：controlURL 取 T1 实测 MiniUPnPd 形态（/ctl/IPConn）；前置一个
/// 非映射服务（Layer3Forwarding）验证服务闭集过滤不误捕。
pub const MOCK_DESC_XML: &str = "<?xml version=\"1.0\"?>\n\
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

/// 最小 IGD HTTP mock（T2 钉归属迁此单源，T4 回环 harness 二次消费）：
/// GET desc → 描述 XML；POST controlURL → SOAP 动作分发应答；请求体逐条入日志
///（AddPortMapping internal 端口 / DeletePortMapping 断言面）。
pub async fn spawn_mock_igd_http() -> (SocketAddr, SoapLog) {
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
                // 复用本模块 read_request（Recorded.head 含请求行 → GET/POST 判别同形，
                // body 即 SOAP 请求体——与原宿主 read_http_request 功能等价）
                let Some(rec) = read_request(&mut stream).await else {
                    return;
                };
                log.lock()
                    .expect("soap log poisoned")
                    .push(rec.body.clone());
                let resp_body = if rec.head.starts_with("GET ") {
                    MOCK_DESC_XML.to_string()
                } else {
                    mock_soap_response(&rec.body)
                };
                write_xml_response(&mut stream, &resp_body).await;
            });
        }
    });
    (addr, log)
}

async fn write_xml_response(s: &mut TcpStream, body: &str) {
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
/// ST 恒 IGD 专用型字面（原宿主 ST_IGD 常量值——mock 只应答 IGD 形足覆盖收集面）。
pub async fn spawn_mock_ssdp(location: &str) -> SocketAddr {
    let sock = tokio::net::UdpSocket::bind("127.0.0.1:0")
        .await
        .expect("mock ssdp bind");
    let addr = sock.local_addr().expect("mock ssdp local addr");
    let st_igd = "urn:schemas-upnp-org:device:InternetGatewayDevice:1";
    let reply = format!(
        "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nST: {st_igd}\r\n\
         LOCATION: {location}\r\nUSN: uuid:mock::{st_igd}\r\n\r\n"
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
pub async fn spawn_silent() -> SocketAddr {
    let sock = tokio::net::UdpSocket::bind("127.0.0.1:0")
        .await
        .expect("silent bind");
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
pub async fn spawn_mock_natpmp() -> (SocketAddr, Arc<Mutex<Vec<u8>>>) {
    let sock = tokio::net::UdpSocket::bind("127.0.0.1:0")
        .await
        .expect("mock pmp bind");
    let addr = sock.local_addr().expect("mock pmp local addr");
    let log: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
    let log_task = log.clone();
    // 租约钉值 3600s（原宿主 LEASE_SECS 常量值——K5 brief 钉值，mock 应答同源）
    const LEASE_SECS: u32 = 3600;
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
/// protocol=17@36 / **resv@37-39==0 / suggested ext port@42-43 = internal 请求值**
///（T4 顺手项：RFC 6887 Figure 9/10 布局 nonce@24-35/protocol@36/resv@37-39/
/// int port@40-41/ext port@42-43/ext IP@44-59 的请求侧子字段断言补缺——帧形错位
/// 或子字段违形一律拒答，客户端映射轮必超时红）/ internal port@40-41 / nonce 12B
/// @24-35 回带；应答按 Figure 10 形（60B，assigned ext port@42-43 = internal，
/// ext IP@44-59 = ::ffff:203.0.113.8）。实收帧长入日志（52B 旧帧形 = 错位实现 →
/// 无应答必红）。version≠2（NAT-PMP v0 请求）不理——portmap_fallback_pcp 借此
/// 天然覆盖 NAT-PMP 超时降级 PCP 链。
pub async fn spawn_mock_pcp() -> (SocketAddr, Arc<Mutex<Vec<usize>>>) {
    let sock = tokio::net::UdpSocket::bind("127.0.0.1:0")
        .await
        .expect("mock pcp bind");
    let addr = sock.local_addr().expect("mock pcp local addr");
    let log: Arc<Mutex<Vec<usize>>> = Arc::new(Mutex::new(Vec::new()));
    let log_task = log.clone();
    // 租约钉值 3600s（同 spawn_mock_natpmp——K5 brief 钉值）
    const LEASE_SECS: u32 = 3600;
    tokio::spawn(async move {
        let mut buf = [0u8; 128];
        loop {
            let Ok((n, src)) = sock.recv_from(&mut buf).await else {
                return;
            };
            log_task.lock().expect("pcp log poisoned").push(n);
            // 帧形闸：60B + v2 + MAP + protocol=17（UDP）+ resv@37-39 零 + 建议
            // 外端口@42-43 = internal（客户端请求形 external_suggest=internal）——
            // 任一不符不理（请求侧断言缺口补齐：验协议帧形，不验代码自己）
            if n != 60 || buf[0] != 2 || buf[1] != 1 || buf[36] != 17 {
                continue;
            }
            let internal = u16::from_be_bytes([buf[40], buf[41]]);
            if buf[37..40] != [0, 0, 0] || u16::from_be_bytes([buf[42], buf[43]]) != internal {
                continue;
            }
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

/// 测试 HTTP 客户端（原宿主 test_http_client 判例语义原样——禁超时/代理环境面）。
pub async fn test_http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .build()
        .expect("test http client")
}

// ---------- 单向丢包仿真（K7 迁移单源；原宿主 strict_direct.rs 测试模块） ----------

/// 单向 mock 对端的 QUIC 收场动作（裁定 3 互镜面）。
pub enum MockAction {
    /// 对端为 guest：dial 本端 punch 地址并 open_bi（host serve 臂的互镜）
    Dial(SocketAddr),
    /// 对端为 host：自身 socket 上 accept + accept_bi（guest observed-dial 臂的互镜）
    Serve,
    /// 只做 FPX、建链面不动（Partial 建链失败路径——本端 serve/dial 必超时）
    Idle,
    /// FPX **写先**（host Partial 臂 race 出口即写 FPX 的真实序——K4 dial-known
    /// 读探针的对偶互镜）+ accept（dial-known 成功腿的接受端；轰击时长传零 =
    /// 对本端方向零发送 = 单向丢包仿真，本端 race 必 Timeout）
    ServeDialKnown,
    /// FPX 写先互镜完成后建链面不动（dial-known 全灭档——本端拨号窗必整窗超时）
    IdleDialKnown,
    /// 对端彻底缺席：不写 FPX、弃 relay 半（dial-known 读探针 EOF/缺席出口）
    Absent,
}

/// 单向 mock 对端（裁定 6 fixture 口径；K4 dial_known_oneway_loss / T4 harness
/// oneway_loss_dial_known 同源仿真件）：从自身 punch socket 以相反 role 轰击
/// PUNCH（只发不收、恒不回 ACK——「本端 ACK 不达」的单向形态模拟；轰击时长传零
/// = 方向性 drop 注入 A→B 丢、B→A 通），轰击时长结束后读对端 FPX 帧、回本端帧，
/// 再按 action 完成 QUIC 对端动作。返回 mock 源地址（= 本端 race 应观察到的唯一
/// 合法源；PUNCH 与 QUIC dial 同 socket——remote ∈ observed 集的断言前提）。
pub fn spawn_one_way_mock(
    tag: [u8; 16],
    mock_role: Role,
    target: SocketAddr,
    bombard: Duration,
    mut relay_half: Pin<Box<dyn TransportConn + Send>>,
    action: MockAction,
) -> SocketAddr {
    let sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("mock bind");
    let addr = sock.local_addr().expect("mock addr");
    let bomb = sock.try_clone().expect("mock clone");
    bomb.set_nonblocking(true).expect("mock nonblocking");
    let bomb = tokio::net::UdpSocket::from_std(bomb).expect("mock tokio bomb");
    tokio::spawn(async move {
        // ① 单向形态：只发 PUNCH（role 相反）不收不回 ACK
        let frame = encode_packet(&PunchPacket {
            tag,
            role: mock_role,
            nonce: 1,
        });
        let t0 = Instant::now();
        while t0.elapsed() < bombard {
            let _ = bomb.send_to(&frame, target).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        drop(bomb);
        // ② FPX：缺省读对端帧（本端先写序——R3-F1 双端对称）→ 回本端帧；dial-known
        // 两变体写先（host Partial 臂 race 出口即写 FPX 的真实序——读探针对偶互镜，
        // 序推导见 dial_known_after_timeout fn 注）；Absent 全跳（缺席 = 零 FPX 面）
        let mock_id = Identity::generate().expect("mock identity");
        let frame_len = fpx_encode(&[0u8; 32]).len();
        let mut frame = vec![0u8; frame_len];
        let peer_fp = if matches!(action, MockAction::Absent) {
            [0u8; 32]
        } else if matches!(
            action,
            MockAction::ServeDialKnown | MockAction::IdleDialKnown
        ) {
            AsyncWriteExt::write_all(&mut relay_half, &fpx_encode(&mock_id.fingerprint()))
                .await
                .expect("mock fpx write-first");
            AsyncReadExt::read_exact(&mut relay_half, &mut frame)
                .await
                .expect("mock fpx read");
            fpx_decode(&frame).expect("mock fpx decode")
        } else {
            AsyncReadExt::read_exact(&mut relay_half, &mut frame)
                .await
                .expect("mock fpx read");
            let peer_fp = fpx_decode(&frame).expect("mock fpx decode");
            AsyncWriteExt::write_all(&mut relay_half, &fpx_encode(&mock_id.fingerprint()))
                .await
                .expect("mock fpx write");
            peer_fp
        };
        // ③ QUIC 对端动作（与本端步⑥臂互镜；连接在场保持至测试收尾——QuicConn
        // drop 即断，测试断言前置）
        match action {
            MockAction::Dial(peer_addr) => {
                let ep =
                    endpoint_from_socket(sock, false, peer_fp, &mock_id).expect("mock endpoint");
                let conn = ep
                    .connect(peer_addr, SERVER_NAME)
                    .expect("mock connect call")
                    .await
                    .expect("mock handshake");
                let _q = accept_or_open(conn, true).await.expect("mock open_bi");
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
            MockAction::ServeDialKnown => {
                // dial-known 接受端 = Serve 臂同形（无 pin 面——pin 过滤是 run_strict
                // host 臂语义，mock 为纯对端；guest 拨 known 候选直握手）
                let ep =
                    endpoint_from_socket(sock, true, peer_fp, &mock_id).expect("mock endpoint");
                let conn = tokio::time::timeout(Duration::from_secs(5), async {
                    ep.accept()
                        .await
                        .expect("mock incoming")
                        .await
                        .expect("mock handshake")
                })
                .await
                .expect("mock accept guard");
                let _q = accept_or_open(conn, false).await.expect("mock accept_bi");
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
            MockAction::Serve => {
                let ep =
                    endpoint_from_socket(sock, true, peer_fp, &mock_id).expect("mock endpoint");
                let conn = tokio::time::timeout(Duration::from_secs(5), async {
                    ep.accept()
                        .await
                        .expect("mock incoming")
                        .await
                        .expect("mock handshake")
                })
                .await
                .expect("mock accept guard");
                let _q = accept_or_open(conn, false).await.expect("mock accept_bi");
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
            MockAction::Idle => {
                // 建链面不动：持有 relay 半防 premature close，连接永不建立
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
            MockAction::IdleDialKnown => {
                // FPX 互镜已毕（写先）、建链面不动：socket 持活（dial 可达但永不
                // 应答）→ 本端拨号窗整窗超时
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
            MockAction::Absent => {
                // 对端缺席：弃 relay 半（本端读探针 EOF/缺席）+ 弃 socket（dial 不可达）
                drop(relay_half);
                drop(sock);
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
        }
    });
    addr
}
