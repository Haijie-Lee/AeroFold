//! 出站连接装配：TCP 拨号（可钉 IP）→ WS over rustls（webpki-roots）→ CREDIT 闸门就绪 →
//! snow Noise_XX E2E 握手 → 任务组装配（conn.rs）。
//!
//! T0 附录 A 处置锚点：A① `max_message_size` 显式 4MiB（默认 64MiB 超中继 SetReadLimit；
//! 超限 tungstenite 不自动关，读侧按 Io 终结——conn.rs reader）；A② tungstenite 0.30 无
//! permessage-deflate（无 feature、无协商代码），「deflate 关」零配置恒成立。

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{client_async_tls_with_config, WebSocketStream};

use aerofold_transport::{ConnectOpts, TransportError};
use aerofold_wire::{decode_credit, CREDIT_FRAME_LEN, CloseCode};

use crate::conn::{self, Shared};
use crate::jwt::{self, Role};
use crate::report::UsageReporter;

/// Noise_XX 契约（§3.9/C.9 唯一真源）：25519 + ChaChaPoly + SHA256。
pub(crate) const NOISE_PATTERN: &str = "Noise_XX_25519_ChaChaPoly_SHA256";

/// prologue = `b"aerofold-relay-v1"` + sid 32 字符 hex 的 **ASCII 原文**
/// （litmus#12 钉形：不做 hex 解码为 16 字节）。
pub(crate) fn make_prologue(sid: &str) -> Vec<u8> {
    let mut prologue = b"aerofold-relay-v1".to_vec();
    prologue.extend_from_slice(sid.as_bytes());
    prologue
}

/// 连接参数（出厂默认 = 契约值；测试经字段覆盖缩短时窗）。
/// C-B：`usage_reporter` 为 dyn trait 字段（非 Copy 非 Debug）——derive 移除 Copy/Debug
/// 保留 Clone；按值复制/格式化点已按编译器指路处置为 clone()/借用（T4 实证）。
#[derive(Clone)]
pub struct Params {
    /// TCP 拨号超时。
    pub dial_timeout: Duration,
    /// E2E 握手超时（契约 10s，R2-RC10）。基准取 max(连接起点, RELAYED 起点)——
    /// host 先挂、guest 未到时握手消息不可能在 RELAYED 前到达（litmus#1 同源时序）。
    pub handshake_timeout: Duration,
    /// 发送信用等待上界：耗尽且无授予到账 → `TransportError::Credit`（本地先拒，
    /// 字节永不上线，杜绝服务端 4000 烧 max_attach——R2 前置防线）。
    pub credit_wait: Duration,
    /// 空闲看门狗阈值（契约 45s，R1-RA16）：credit==0 且无入站数据 ≥ 阈值 → 主动断。
    pub watchdog_idle: Duration,
    /// 看门狗巡检周期。
    pub watchdog_tick: Duration,
    /// relay-usage 收尾上报钩子（C-B/C-A）：None = 不上报。同步 trait（dyn 兼容），
    /// HTTP 实现面 = aerofold-report::ReportClient；收尾调用点 = conn.rs poll_shutdown
    /// （close 交换终结后 sent 终值已定——「会话字节确定后」时点）。装配台账：本单元
    /// 仅 relaypair host 腿装配（T3 面），guest 腿/生产客户端装配 = T3/T9 消费。
    pub usage_reporter: Option<Arc<dyn UsageReporter>>,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            dial_timeout: Duration::from_secs(10),
            handshake_timeout: Duration::from_secs(10),
            credit_wait: Duration::from_secs(10),
            watchdog_idle: Duration::from_secs(45),
            watchdog_tick: Duration::from_secs(1),
            usage_reporter: None,
        }
    }
}

type Ws = WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;

/// 建立一条 relay 连接（升级 + E2E 后返回可用字节流）。
pub(crate) async fn connect_relay(
    opts: &ConnectOpts,
    params: &Params,
) -> Result<crate::conn::RelayConn, TransportError> {
    // ticket 形态先验（失败属 E2E 材料错 → Handshake，不发任何字节）
    let ticket = jwt::parse_ticket(&opts.ticket)?;

    // T8 部署验证缺陷修复：服务端 /pair 硬性要求 query ticket（缺→400），而本函数此前
    // 只把 ticket 消费作 E2E 材料、从不拼入升级 URL。ConnectOpts.url 语义自此钉死为
    // 基础端点，ticket 由 connect 自动拼 query。幂等守卫：URL 已含 `ticket=` 不二次
    // 追加（T7 既有调用方经 url_with_ticket 预拼的形态保持兼容）；JWT 为 base64url
    // unpadded（URL-safe 字符集），无需百分号编码。
    let url = if opts.url.contains("ticket=") {
        opts.url.clone()
    } else {
        // 分隔符按是否已有 query 取 ?/&；无 query 的基础端点是生产形态
        let sep = if opts.url.contains('?') { '&' } else { '?' };
        format!("{}{}ticket={}", opts.url, sep, opts.ticket)
    };

    // IntoClientRequest 保留完整 Uri（含 query 的 ticket）并按 authority 设 Host——
    // 因此 resolve 钉 IP 只改 TCP 对端，SNI/Host 仍为 url 域名
    let request = url
        .into_client_request()
        .map_err(|e| TransportError::Upgrade(format!("url -> request: {e}")))?;
    let uri = request.uri();
    let secure = match uri.scheme_str() {
        Some("ws") => false,
        Some("wss") => true,
        other => {
            return Err(TransportError::Upgrade(format!(
                "unsupported scheme {other:?} (ws|wss only)"
            )))
        }
    };
    let host = uri
        .host()
        .ok_or_else(|| TransportError::Upgrade("url missing host".into()))?
        .to_string();
    let port = uri
        .port_u16()
        .unwrap_or(if secure { 443 } else { 80 });

    // TCP 拨号：resolve=Some(ip) 直拨钉 IP；否则按域名解析首址
    let dial = async {
        match opts.resolve {
            Some(ip) => TcpStream::connect(SocketAddr::new(ip, port)).await,
            None => TcpStream::connect((host.as_str(), port)).await,
        }
    };
    let tcp = tokio::time::timeout(params.dial_timeout, dial)
        .await
        .map_err(|_| TransportError::Timeout)?
        .map_err(TransportError::Io)?;
    let _ = tcp.set_nodelay(true); // 时延敏感字节流；失败不致命

    // A①：显式 4MiB（与中继 SetReadLimit 同值——§3.1）；A②：无 deflate 零配置。
    // connector=None：rustls-tls-webpki-roots feature 下由 tokio-tungstenite 内建
    // webpki-roots 根的 rustls 配置（tls.rs:None 分支实证）；SNI 取 request URI 域名。
    let ws_config = WebSocketConfig::default().max_message_size(Some(4 << 20));
    let (mut ws, _resp) = client_async_tls_with_config(request, tcp, Some(ws_config), None)
        .await
        .map_err(|e| TransportError::Upgrade(format!("ws upgrade: {e}")))?;

    // Shared 先于握手建立：握手期到达的首灌 CREDIT 直接入账（writer 任务起动时不丢窗口）
    let shared = Shared::new();
    // E2E：Noise_XX + prologue 绑 sid（litmus#12）；initiator=host / responder=guest（EG-4）
    let prologue = make_prologue(&ticket.sid);
    let noise_state = e2e_handshake(&mut ws, ticket.role, &prologue, params, &shared).await?;

    // 收尾上报实参自 ticket 解出（sid/role 单源）；spawn_tasks 持sid+role 到 conn，
    // 由 poll_shutdown 在会话字节确定后上报（conn.rs 注释）。
    let conn = conn::spawn_tasks(
        ws,
        Arc::new(Mutex::new(noise_state)),
        shared,
        params.clone(),
        ticket.sid,
        ticket.role,
    );
    Ok(conn)
}

/// XX 三消息握手（负载恒空）；握手期 8B CREDIT 帧旁路入账（首灌在此到达）。
/// 任何失败 → `TransportError::Handshake` 硬失败（R5：无明文降级路径，函数体内不存在
/// 任何「失败后继续用明文」分支）。
async fn e2e_handshake(
    ws: &mut Ws,
    role: Role,
    prologue: &[u8],
    params: &Params,
    shared: &Arc<Shared>,
) -> Result<snow::TransportState, TransportError> {
    let pattern: snow::params::NoiseParams = NOISE_PATTERN
        .parse()
        .expect("static pattern string parses");
    let builder = snow::Builder::new(pattern)
        .prologue(prologue)
        .map_err(|e| TransportError::Handshake(format!("prologue: {e}")))?;
    // XX 两端都携带本地静态（initiator M3 / responder M2）：builder 不自动生成——
    // 连接级一次性生成即可（XX 无外部身份绑定语义，s 仅作密钥交换输入，随连接生灭）
    let keypair = builder
        .generate_keypair()
        .map_err(|e| TransportError::Handshake(format!("keypair: {e}")))?;
    let builder = builder
        .local_private_key(&keypair.private)
        .map_err(|e| TransportError::Handshake(format!("local key: {e}")))?;
    // EG-4 角色契约唯一实现点：initiator=host、responder=guest（由 ticket role claim 推导）
    let mut hs = match role {
        Role::Host => builder.build_initiator(),
        Role::Guest => builder.build_responder(),
    }
    .map_err(|e| {
        TransportError::Handshake(format!("build {} state: {e}", role.as_str()))
    })?;

    let started = Instant::now();
    // RELAYED 时刻（首 CREDIT 到达）：既是握手窗口基准，也是 initiator 首消息的放行闸
    let mut relayed_at: Option<Instant> = None;
    let mut msg = vec![0u8; 65535];

    loop {
        // §3.3「客户端此时（RELAYED）开始 E2E 握手」：initiator 首消息必须等首 CREDIT——
        // 否则 host 的 M1 在服务端首灌入账前入池，按服务端记账（累计发送>累计授予）
        // 会 4000 烧掉会话。对端同样等 RELAYED，故 RELAYED 前不可能有握手密文到达。
        if hs.is_my_turn() && relayed_at.is_some() {
            let n = hs
                .write_message(&[], &mut msg)
                .map_err(|e| TransportError::Handshake(format!("noise write: {e}")))?;
            ws.send(Message::binary(msg[..n].to_vec()))
                .await
                .map_err(|e| {
                    TransportError::Handshake(format!("ws send during handshake: {e}"))
                })?;
            // initiator 发完 M3 即完成——必须先于读检查（否则 M3 后再读会永久阻塞）
            if hs.is_handshake_finished() {
                break;
            }
        }
        // 超时基准裁定：RELAYED 已知 → 从 RELAYED 起 10s；未知（等对端 attach）→ 从连接起 10s
        let deadline = match relayed_at {
            Some(t) => t + params.handshake_timeout,
            None => started + params.handshake_timeout,
        };
        let frame = tokio::time::timeout_at(deadline.into(), ws.next())
            .await
            .map_err(|_| {
                TransportError::Handshake(format!(
                    "E2E handshake timeout ({:?})",
                    params.handshake_timeout
                ))
            })?
            .ok_or_else(|| {
                TransportError::Handshake("connection closed during handshake".into())
            })?
            .map_err(|e| TransportError::Io(std::io::Error::other(format!("ws read: {e}"))))?;
        match frame {
            Message::Binary(b) if b.len() == CREDIT_FRAME_LEN => {
                // G5：恰 8 字节 ⇔ CREDIT。首帧即 RELAYED 标记（litmus#1 时序锚）
                let credit = decode_credit(&b).map_err(|e| {
                    TransportError::Io(std::io::Error::other(format!(
                        "bad credit frame: {e}"
                    )))
                })?;
                if relayed_at.is_none() {
                    relayed_at = Some(Instant::now());
                }
                // 授信旁路入账：writer 任务起动前到达的首灌不丢
                shared.grant(credit);
            }
            Message::Binary(b) => {
                hs.read_message(&b, &mut msg)
                    .map_err(|e| TransportError::Handshake(format!("noise read: {e}")))?;
            }
            // 协议关直通（4003 未知 sid / 4005 slot 冲突等生产形态发生在握手期）
            Message::Close(cf) => {
                return Err(close_frame_error(cf.as_ref().map(|f| u16::from(f.code))))
            }
            Message::Text(_) => {
                return Err(TransportError::Handshake(
                    "text message during handshake".into(),
                ))
            }
            Message::Ping(_) | Message::Pong(_) => {}
            Message::Frame(_) => unreachable!("raw frames not surfaced by Stream"),
        }
        if hs.is_handshake_finished() {
            break;
        }
    }
    hs.into_transport_mode()
        .map_err(|e| TransportError::Handshake(format!("into transport mode: {e}")))
}

/// close 帧映射（握手期）：注册表 4000-4008 → `Closed(cc)`；干净码/无码 → 异常 EOF
/// （握手期干净关对「建立一条可用连接」而言就是失败）；表外码 → Io。
pub(crate) fn close_frame_error(code: Option<u16>) -> TransportError {
    match code {
        Some(c) => match CloseCode::try_from(c) {
            Ok(cc) => TransportError::Closed(cc),
            Err(_) => TransportError::Io(std::io::Error::other(format!(
                "unregistered close code {c}"
            ))),
        },
        None => TransportError::Io(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "closed during handshake",
        )),
    }
}
