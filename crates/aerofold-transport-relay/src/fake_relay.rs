//! fake relay 测试件（T7 先建；plan 钉形「内存 WS server」）。
//!
//! 形态 = 中继腿 + 对端模拟器合体：本进程既当哑管（授 CREDIT/发数据/发 close code），
//! 又在对端位置完成 Noise 握手（角色 = 客户端 ticket role 的反面——与 connect 侧
//! EG-4 对偶）。TLS 不设（ws:// 回环），升级语义与 wss 同路径（client_async_tls 的
//! Mode::Plain 分支），生产 TLS 面由 T8 ECS 自环覆盖。
//!
//! C4 环回扩展（`start_piped`）：双腿同 sid 环回管道——本进程退化为纯哑管，两腿 WS
//! Binary 消息裸转发（E2E Noise 握手在两腿 RelayConn 之间端到端完成，本进程不解密）。
//!
//! 测试件模块整体 allow(dead_code)：test-util feature 构建（下游 dev-dep 消费面）里
//! 仅 start_piped 管道面被外部使用，单腿脚本面（LegScript/HandshakeBehavior 等）
//! 不进该构建的可达集——逐项 cfg_attr 噪声大于收益（模块本体 cfg 门控已限暴露面）。

#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::{SinkExt, StreamExt};
use std::result::Result as StdResult;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::accept_hdr_async_with_config;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{
    Callback, ErrorResponse, Request, Response,
};
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode as WsCloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame as WsCloseFrame, WebSocketConfig};

use aerofold_wire::transfer::{
    AckBatch, Bitmap, FrameType, Verify, decode_chunk, decode_done, decode_frame_header,
    decode_hello, encode_ack, encode_bitmap, encode_frame, encode_verify,
};
use aerofold_wire::{CREDIT_FRAME_LEN, encode_credit};

use crate::conn::MAX_NOISE_SEGMENT;
use crate::connect::{NOISE_PATTERN, make_prologue};
use crate::jwt::{self, Role};

pub(crate) const MIB: usize = 1024 * 1024;
/// 首灌 = min(BURST, POOL_CAP) = 2MiB（§3.4；credit-initial-2mib 向量同值）
pub(crate) const FIRST_GRANT_2MIB: u64 = 2_097_152;
/// 环回管道腿首灌：u56 域顶格（进程内环回速率无上界，顶格灌防信用闸压扁吞吐）
const PIPE_GRANT: u64 = (1 << 56) - 1;

/// 握手期行为面（可编程故障注入）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HandshakeBehavior {
    /// 正常对端 Noise 握手（角色 = 客户端 role 反面）。
    Normal,
    /// 升级后彻底沉默（R2-RC10 握手超时用例：不授信、不回 Noise 首消息）。
    Never,
    /// 读掉客户端首条消息后回 64B 非法握手消息（R5 明文断言用例）。
    Garbage,
    /// 升级后立即协议关（4003 握手期映射用例）。
    CloseAt(u16),
}

/// 握手完成后对端（=中继另一腿模拟器）执行的动作序列。
pub(crate) enum PeerAction {
    /// 授 CREDIT（encode_credit 组帧——T1 向量同构编码面）。
    Grant(u64),
    /// 对端发数据（自动 Noise 加密；≤60000B/条分段）。
    SendData(Vec<u8>),
    /// 裸 WS 消息（不过 Noise；A① 4MiB 容量处置用例用）。
    SendRaw(Vec<u8>),
    /// §3.6 复刻整形发送（EG-3 爬坡用例；数据 ≥4MiB 使整形真绑定）。
    RampSend { bytes: usize },
    /// 协议关（注册表 code）。
    Close(u16),
    /// KI-021 慢交付 transfer 对端（机理锁定回归面）：接管后续交互跑最小接收协议
    /// （HELLO→逐文件 BITMAP 空集 / CHUNK→等 `ack_delay` 回 ACK / DONE→VERIFY ok），
    /// 每个到达分片（含重传副本）记入 `receipts`——「上 wire 分片数」的断言观测面。
    /// 终态动作：其后的 actions 不再执行，对端断线即正常收场。
    ServeTransfer {
        ack_delay: Duration,
        receipts: Arc<Mutex<Vec<(u8, u32)>>>,
    },
}

pub(crate) struct LegScript {
    /// 升级后、握手前发出的授信序列（RELAYED 首灌语义——客户端握手读循环旁路入账）。
    pub grants_first: Vec<u64>,
    pub handshake: HandshakeBehavior,
    pub actions: Vec<PeerAction>,
    /// 客户端→服务端方向全部 Binary 载荷记录（R5 明文断言 / 记账守恒核对面）。
    pub record: Option<Arc<Mutex<Vec<u8>>>>,
    /// 同方向逐条解密记录面（解密消息序观测面——控制帧排序断言需要帧界，密文拼接的
    /// `record` 给不了；WS 到达序=Noise nonce 序=解密序，逐条落 Vec。None=不启用）。
    pub record_plain: Option<Arc<Mutex<Vec<Vec<u8>>>>>,
}

impl Default for LegScript {
    fn default() -> Self {
        LegScript {
            grants_first: vec![FIRST_GRANT_2MIB],
            handshake: HandshakeBehavior::Normal,
            actions: Vec::new(),
            record: None,
            record_plain: None,
        }
    }
}

pub struct FakeRelay {
    port: u16,
    accept_task: JoinHandle<()>,
    /// 各腿升级请求 URI（到达序）；T8 回归断言 connect 自动拼 ticket query 的捕获面
    uris: Arc<Mutex<Vec<String>>>,
}

impl FakeRelay {
    /// 每条腿弹出一个脚本（耗尽后回 Default）；Drop 即停听并 abort 在途腿。
    /// pub(crate)：LegScript 为 crate 内测试件类型，不进 test-util 外部面。
    pub(crate) async fn start(scripts: Vec<LegScript>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let port = listener.local_addr().expect("local addr").port();
        let scripts = Arc::new(Mutex::new(VecDeque::from(scripts)));
        let uris = Arc::new(Mutex::new(Vec::new()));
        let uris_task = Arc::clone(&uris);
        let accept_task = tokio::spawn(async move {
            loop {
                let Ok((tcp, _)) = listener.accept().await else {
                    break;
                };
                let script = scripts.lock().unwrap().pop_front().unwrap_or_default();
                let uris = uris_task.clone(); // 每腿一份句柄；外层副本留给 FakeRelay 结构体
                tokio::spawn(run_leg(tcp, script, uris));
            }
        });
        FakeRelay {
            port,
            accept_task,
            uris,
        }
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// 双腿同 sid 环回管道（PC-02 C4 体检环回用例）：**TCP 层字节拼接**——中继
    /// 哑管语义的本职形态：完成 WS 升级握手（101 + Sec-WebSocket-Accept）后，两腿
    /// socket 裸字节互拷（WS 帧对字节中继透明，E2E Noise 在两腿 RelayConn 间端到端
    /// 完成）。每腿升级后注入一条 WS binary 帧（u56 顶格 CREDIT，server→client
    /// 未掩码，RELAYED 语义标记）。双方向各一个 copy 任务，互不阻塞。
    ///
    /// 不走 tungstenite 转发的缘由（首跑核实记录）：单任务同步转发会被一个方向的
    /// TCP 背压卡死泵体、饿死另一方向（环回洪流 b→a 仅转发 1 条后停摆实证，详见
    /// task-C4-report）。
    pub async fn start_piped() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let port = listener.local_addr().expect("local addr").port();
        // sid → 首腿 socket 交付口；次腿到达即取走合流（仅 accept 任务访问，锁零竞争）
        let pending: Arc<Mutex<HashMap<String, oneshot::Sender<TcpStream>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let accept_task = tokio::spawn(async move {
            loop {
                let Ok((mut tcp, _)) = listener.accept().await else {
                    break;
                };
                let pending = Arc::clone(&pending);
                tokio::spawn(async move {
                    // 读 HTTP 升级请求头（至 \r\n\r\n）
                    let mut head = Vec::new();
                    let mut buf = [0u8; 1024];
                    loop {
                        let n = tcp.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        head.extend_from_slice(&buf[..n]);
                        if head.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    let head = String::from_utf8_lossy(&head);
                    // sid ← 请求行 path 的 ticket query
                    let path = head.split_whitespace().nth(1).unwrap_or("");
                    let Some(sid) = path
                        .split("ticket=")
                        .nth(1)
                        .and_then(|t| t.split('&').next())
                        .and_then(|t| jwt::parse_ticket(t).ok())
                        .map(|info| info.sid)
                    else {
                        return;
                    };
                    // 101 响应（Sec-WebSocket-Accept = derive_accept_key(Key)）
                    let key = head
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            k.eq_ignore_ascii_case("sec-websocket-key")
                                .then(|| v.trim().to_string())
                        })
                        .unwrap_or_default();
                    let accept = tokio_tungstenite::tungstenite::handshake::derive_accept_key(
                        key.as_bytes(),
                    );
                    let resp = format!(
                        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
                    );
                    let mut tcp = tcp;
                    if tcp.write_all(resp.as_bytes()).await.is_err() {
                        return;
                    }
                    // 首灌 CREDIT 注入（裸 WS binary 帧：FIN|opcode2 = 0x82 + 8B payload，
                    // server→client 未掩码；RELAYED 语义标记——客户端握手读循环旁路入账）
                    let frame = encode_credit(PIPE_GRANT).expect("grant fits u56 domain");
                    let mut wire = vec![0x82, 0x08];
                    wire.extend_from_slice(&frame);
                    if tcp.write_all(&wire).await.is_err() {
                        return;
                    }
                    // 配对：首腿挂起等待次腿，到达即双 copy（两条腿向互不阻塞）
                    enum Leg {
                        First(oneshot::Receiver<TcpStream>),
                        Second(oneshot::Sender<TcpStream>),
                    }
                    let leg = {
                        let mut map = pending.lock().unwrap();
                        if let Some(tx) = map.remove(&sid) {
                            Leg::Second(tx)
                        } else {
                            let (tx, rx) = oneshot::channel();
                            map.insert(sid, tx);
                            Leg::First(rx)
                        }
                    };
                    match leg {
                        Leg::Second(tx) => {
                            let _ = tx.send(tcp);
                        }
                        Leg::First(rx) => {
                            let Ok(peer) = rx.await else {
                                return;
                            };
                            let (mut a_r, mut a_w) = tokio::io::split(tcp);
                            let (mut b_r, mut b_w) = tokio::io::split(peer);
                            // 帧级拼接（非裸字节）：WS 规定 client→server 帧必掩码，
                            // 两腿都是客户端——裸字节互投会被对端以 masked-frame 拒收，
                            // 须解掩码重组（与真实中继的 unmask-forward 等价）
                            let ab = tokio::spawn(async move {
                                let _ = splice_ws_frames(&mut a_r, &mut b_w).await;
                            });
                            let ba = tokio::spawn(async move {
                                let _ = splice_ws_frames(&mut b_r, &mut a_w).await;
                            });
                            let _ = ab.await;
                            let _ = ba.await;
                        }
                    }
                });
            }
        });
        FakeRelay {
            port,
            accept_task,
            uris: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// 已捕获的升级请求 URI 快照（每腿一条；CaptureUri 在读入请求头时写槽，
    /// 早于客户端 E2E 握手完成，connect 返回后读取无竞态）。
    pub(crate) fn upgrade_uris(&self) -> Vec<String> {
        self.uris.lock().unwrap().clone()
    }

    /// ws:// URL（query 携带 ticket；JWT = base64url unpadded，URL-safe 无需转义——litmus#5）
    pub(crate) fn url_with_ticket(&self, ticket: &str) -> String {
        format!(
            "ws://127.0.0.1:{}/m2relay/pair?ticket={}",
            self.port, ticket
        )
    }
}

impl Drop for FakeRelay {
    fn drop(&mut self) {
        self.accept_task.abort();
    }
}

struct CaptureUri(Arc<Mutex<Option<String>>>);

impl Callback for CaptureUri {
    fn on_request(
        self,
        request: &Request,
        response: Response,
    ) -> StdResult<Response, ErrorResponse> {
        *self.0.lock().unwrap() = Some(request.uri().to_string());
        Ok(response)
    }
}

/// WS 帧级拼接：读一帧（解析头/掩码）→ 解掩码 → 去掩码位重组 → 写对侧。
/// 长度域 7bit/16bit/64bit 全支持；64bit 域做 16MiB 上界守卫（A① 单消息 ≤4MiB，
/// 留 4 倍余量防畸形帧耗内存）。控制帧（ping/pong/close）同变换透传。
async fn splice_ws_frames(
    from: &mut (impl tokio::io::AsyncRead + Unpin),
    to: &mut (impl tokio::io::AsyncWrite + Unpin),
) -> std::io::Result<()> {
    use tokio::io::AsyncReadExt;
    const MAX_FRAME: u64 = 16 << 20;
    loop {
        let mut head = [0u8; 2];
        from.read_exact(&mut head).await?;
        let (b0, b1) = (head[0], head[1]);
        let masked = b1 & 0x80 != 0;
        let len7 = (b1 & 0x7F) as u64;
        let plen: u64 = match len7 {
            126 => {
                let mut l = [0u8; 2];
                from.read_exact(&mut l).await?;
                u16::from_be_bytes(l) as u64
            }
            127 => {
                let mut l = [0u8; 8];
                from.read_exact(&mut l).await?;
                u64::from_be_bytes(l)
            }
            n => n,
        };
        if plen > MAX_FRAME {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "frame over splice guard",
            ));
        }
        let mask = if masked {
            let mut k = [0u8; 4];
            from.read_exact(&mut k).await?;
            Some(k)
        } else {
            None
        };
        let mut payload = vec![0u8; plen as usize];
        from.read_exact(&mut payload).await?;
        if let Some(k) = &mask {
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= k[i % 4];
            }
        }
        // 重组头：去掩码位，长度域取最短合法形
        let mut out = vec![b0];
        if plen < 126 {
            out.push(plen as u8);
        } else if plen <= 0xFFFF {
            out.push(126);
            out.extend_from_slice(&(plen as u16).to_be_bytes());
        } else {
            out.push(127);
            out.extend_from_slice(&plen.to_be_bytes());
        }
        to.write_all(&out).await?;
        to.write_all(&payload).await?;
        // 每帧让位：#[tokio::test] 默认单线程运行时，恒 Ready 的转发循环不还
        // Pending 就永不调度对向帧拼接任务（洪流饿死回向——环回零回读实证）
        tokio::task::yield_now().await;
    }
}

type FakeWs = WebSocketStream<TcpStream>;

async fn run_leg(tcp: TcpStream, script: LegScript, uris: Arc<Mutex<Vec<String>>>) {
    // 中继读上限同值（§3.1：/pair 腿单消息 ≤4MiB）
    let cfg = WebSocketConfig::default().max_message_size(Some(4 << 20));
    let uri_slot = Arc::new(Mutex::new(None));
    let ws = accept_hdr_async_with_config(tcp, CaptureUri(Arc::clone(&uri_slot)), Some(cfg)).await;
    // URI 出槽即外泄（CaptureUri 在读入请求头时已写槽，升级失败场景也可见）
    let uri = uri_slot.lock().unwrap().clone().unwrap_or_default();
    uris.lock().unwrap().push(uri.clone());
    let mut ws: FakeWs = match ws {
        Ok(w) => w,
        Err(_) => return, // 客户端主动断等场景
    };
    // 客户端 role ← query ticket（不验签同客户端口径）；对端角色 = 反面
    let client_role = uri
        .split("ticket=")
        .nth(1)
        .and_then(|t| jwt::parse_ticket(t).ok())
        .map(|t| t.role);

    // 首灌授信先发（RELAYED 起灌语义）：到达在客户端握手读循环内，8B 帧不计其 stats/看门狗
    for g in script.grants_first {
        let frame = encode_credit(g).expect("grant fits u56 domain");
        if ws.send(Message::binary(frame.to_vec())).await.is_err() {
            return;
        }
    }

    match script.handshake {
        HandshakeBehavior::Never => {
            // 只读不回（防 TCP 缓冲塞死），直至客户端 10s 超时弃连
            while let Some(Ok(_)) = ws.next().await {}
            return;
        }
        HandshakeBehavior::CloseAt(code) => {
            let frame = WsCloseFrame {
                code: WsCloseCode::from(code),
                reason: "".into(),
            };
            let _ = ws.send(Message::Close(Some(frame))).await;
            let _ = tokio::time::timeout(Duration::from_secs(2), async {
                while let Some(Ok(_)) = ws.next().await {}
            })
            .await;
            return;
        }
        HandshakeBehavior::Garbage => {
            // R5：回非法握手消息 → 客户端必须 Err(Handshake) 且不再发明文
            let first = tokio::time::timeout(Duration::from_secs(5), ws.next()).await;
            if let Ok(Some(Ok(m))) = first {
                record_msg(&script.record, &m);
            }
            let _ = ws.send(Message::binary(vec![0xEEu8; 64])).await;
            drain_recording(&mut ws, None, &script.record, &script.record_plain).await;
            return;
        }
        HandshakeBehavior::Normal => {}
    }

    let Some(client_role) = client_role else {
        panic!("fake relay: no parsable ticket in uri: {uri}");
    };
    let mut noise = match peer_noise_handshake(&mut ws, client_role.opposite(), &uri).await {
        Ok(st) => st,
        Err(e) => panic!("fake relay noise handshake: {e}"),
    };

    for action in script.actions {
        match action {
            PeerAction::Grant(v) => {
                let frame = encode_credit(v).expect("grant fits u56 domain");
                if ws.send(Message::binary(frame.to_vec())).await.is_err() {
                    return;
                }
            }
            PeerAction::SendData(data) => {
                if send_encrypted(&mut ws, &mut noise, &data).await.is_err() {
                    return;
                }
            }
            PeerAction::SendRaw(raw) => {
                if ws.send(Message::binary(raw)).await.is_err() {
                    return;
                }
            }
            PeerAction::RampSend { bytes } => {
                if ramp_send(&mut ws, &mut noise, bytes).await.is_err() {
                    return;
                }
            }
            PeerAction::Close(code) => {
                let frame = WsCloseFrame {
                    code: WsCloseCode::from(code),
                    reason: "".into(),
                };
                let _ = ws.send(Message::Close(Some(frame))).await;
                let _ = ws.flush().await;
                drain_recording(
                    &mut ws,
                    Some(&mut noise),
                    &script.record,
                    &script.record_plain,
                )
                .await;
                return;
            }
            PeerAction::ServeTransfer {
                ack_delay,
                receipts,
            } => {
                // 终态动作：transfer 会话跑到客户端收场为止；Err 只退出不 panic——
                // 对端侧故障不该伪装成 panic 噪声，引擎终局由测试断言面裁决
                if let Err(e) = serve_transfer(&mut ws, &mut noise, ack_delay, &receipts).await {
                    eprintln!("serve_transfer: {e}");
                }
                return;
            }
        }
    }
    drain_recording(
        &mut ws,
        Some(&mut noise),
        &script.record,
        &script.record_plain,
    )
    .await;
}

/// 对端 Noise XX 握手（prologue 与客户端同构 = "aerofold-relay-v1"+sid ASCII；
/// 角色取客户端反面——EG-4 对偶面）。
async fn peer_noise_handshake(
    ws: &mut FakeWs,
    peer_role: Role,
    uri: &str,
) -> Result<snow::TransportState, String> {
    let ticket_str = uri.split("ticket=").nth(1).unwrap_or("");
    let info = jwt::parse_ticket(ticket_str).map_err(|e| e.to_string())?;
    let mut hs = {
        let pattern: snow::params::NoiseParams =
            NOISE_PATTERN.parse().expect("static pattern parses");
        let prologue = make_prologue(&info.sid);
        let builder = snow::Builder::new(pattern)
            .prologue(&prologue)
            .map_err(|e| e.to_string())?;
        // XX 两端连接级一次性静态密钥（与 connect.rs 同语义）
        let keypair = builder.generate_keypair().map_err(|e| e.to_string())?;
        let builder = builder
            .local_private_key(&keypair.private)
            .map_err(|e| e.to_string())?;
        match peer_role {
            Role::Host => builder.build_initiator(),
            Role::Guest => builder.build_responder(),
        }
        .map_err(|e| e.to_string())?
    };
    let mut buf = vec![0u8; 65535];
    loop {
        if hs.is_my_turn() {
            let n = hs.write_message(&[], &mut buf).map_err(|e| e.to_string())?;
            ws.send(Message::binary(buf[..n].to_vec()))
                .await
                .map_err(|e| e.to_string())?;
            // initiator 发完末条即完成（先于读检查，防 M3 后阻塞）
            if hs.is_handshake_finished() {
                break;
            }
        }
        let msg = ws
            .next()
            .await
            .ok_or("closed during handshake")?
            .map_err(|e| e.to_string())?;
        match msg {
            Message::Binary(b) if b.len() != CREDIT_FRAME_LEN => {
                hs.read_message(&b, &mut buf).map_err(|e| e.to_string())?;
            }
            _ => {} // 8B CREDIT / ping / pong 旁路
        }
        if hs.is_handshake_finished() {
            break;
        }
    }
    hs.into_transport_mode().map_err(|e| e.to_string())
}

async fn send_encrypted(
    ws: &mut FakeWs,
    noise: &mut snow::TransportState,
    data: &[u8],
) -> Result<(), String> {
    for chunk in data.chunks(60000) {
        let mut buf = vec![0u8; chunk.len() + 16];
        let n = noise
            .write_message(chunk, &mut buf)
            .map_err(|e| e.to_string())?;
        ws.send(Message::binary(buf[..n].to_vec()))
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// §3.6 复刻整形（EG-3）：R0=750,000 B/s、RAMP=125,000 B/s²（=1000 kbps/s，litmus#4
/// 千比特口径）、初始水位 = R0 首秒额度 750,000（非满桶）、桶容量 BURST=4MiB 封顶。
/// 首秒放行 ≈ 750,000 + ∫₀¹125,000t dt = 1,562,500 ≤ 1_600_000。
async fn ramp_send(
    ws: &mut FakeWs,
    noise: &mut snow::TransportState,
    bytes: usize,
) -> Result<(), String> {
    const R0: f64 = 750_000.0;
    const RAMP: f64 = 125_000.0;
    const BURST: f64 = 4_194_304.0;
    const DT: Duration = Duration::from_millis(10);
    const CHUNK: usize = 1024; // 客户端读粒度上限，爬坡窗口断言的超计余量由此受控

    let mut tokens = R0; // 初始水位 = R0 首秒额度（非满桶）
    let mut sent = 0usize;
    let t0 = Instant::now();
    let chunk = vec![0xABu8; CHUNK];
    while sent < bytes {
        tokio::time::sleep(DT).await;
        let t = t0.elapsed().as_secs_f64();
        // 注入 = rate(t)×dt，桶容量封顶
        tokens = (tokens + (R0 + RAMP * t) * DT.as_secs_f64()).min(BURST);
        while tokens >= CHUNK as f64 && sent < bytes {
            let mut buf = vec![0u8; CHUNK + 16];
            let n = noise
                .write_message(&chunk, &mut buf)
                .map_err(|e| e.to_string())?;
            ws.send(Message::binary(buf[..n].to_vec()))
                .await
                .map_err(|e| e.to_string())?;
            tokens -= CHUNK as f64;
            sent += CHUNK;
        }
    }
    Ok(())
}

async fn drain_recording(
    ws: &mut FakeWs,
    mut noise: Option<&mut snow::TransportState>,
    record: &Option<Arc<Mutex<Vec<u8>>>>,
    plain: &Option<Arc<Mutex<Vec<Vec<u8>>>>>,
) {
    let mut decrypt = vec![0u8; 65535];
    while let Some(Ok(m)) = ws.next().await {
        record_msg(record, &m);
        // 解密消息序观测面：逐条解密落 plain（Garbage 分支传 None——握手未成，传输态不存在）
        if let (Message::Binary(b), Some(st), Some(plog)) =
            (&m, noise.as_deref_mut(), plain.as_ref())
            && b.len() != CREDIT_FRAME_LEN
            && let Ok(len) = st.read_message(b, &mut decrypt)
        {
            plog.lock().unwrap().push(decrypt[..len].to_vec());
        }
    }
}

fn record_msg(record: &Option<Arc<Mutex<Vec<u8>>>>, m: &Message) {
    if let (Message::Binary(b), Some(rec)) = (m, record) {
        rec.lock().unwrap().extend_from_slice(b.as_ref());
    }
}

/// KI-021 慢交付最小 transfer 接收端（ServeTransfer 执行体）：HELLO→逐文件 BITMAP（空集
/// =引擎发全量差集）→ CHUNK 入账 `receipts` 后等 `ack_delay` 再回 ACK（把「中继整形单向
/// 交付 + ACK 回程」折算成一个确定性在途时延）→ DONE→VERIFY(ok)。帧界在 Noise 分段流上
/// 重组：写侧按 MAX_NOISE_SEGMENT 分段，本端逐段解密拼接后按 `[len:u32 BE][type:u8]` 信封
/// 切帧（与 aerofold-frameio 同格式）。对端断线/关闭 = Ok 正常收场（终局归测试断言面）。
async fn serve_transfer(
    ws: &mut FakeWs,
    noise: &mut snow::TransportState,
    ack_delay: Duration,
    receipts: &Mutex<Vec<(u8, u32)>>,
) -> Result<(), String> {
    let mut app = Vec::<u8>::new(); // 跨 WS 消息的应用字节流（Noise 分段重组缓冲）
    let mut decrypt = vec![0u8; 65535];
    loop {
        // 先切尽已缓冲的完整帧（信封头恰 5 字节；len 计数含 type 字节 → 全长 = 4+len，
        // body 未齐则拉下一段密文再切）
        while app.len() >= 5 {
            let mut hdr = [0u8; 5];
            hdr.copy_from_slice(&app[..5]);
            let (len, ftype) = decode_frame_header(&hdr).map_err(|e| e.to_string())?;
            let total = len as usize + 4;
            if app.len() < total {
                break;
            }
            let payload = app[5..total].to_vec();
            app.drain(..total);
            match ftype {
                FrameType::Hello => {
                    let hello = decode_hello(&payload).map_err(|e| e.to_string())?;
                    for f in &hello.files {
                        let bm = encode_bitmap(&Bitmap {
                            file_id: f.file_id,
                            contiguous: 0,
                            chunks: Vec::new(),
                        });
                        send_transfer_frame(ws, noise, FrameType::Bitmap, &bm).await?;
                    }
                }
                FrameType::Chunk => {
                    let (chunk_hdr, _) = decode_chunk(&payload).map_err(|e| e.to_string())?;
                    receipts
                        .lock()
                        .unwrap()
                        .push((chunk_hdr.file_id, chunk_hdr.chunk_index));
                    // 慢交付注入点（KI-021 ②层在途时延）：重传副本同样付全额时延——
                    // 生产 shaper 不区分首发与重传
                    tokio::time::sleep(ack_delay).await;
                    let ack = encode_ack(&AckBatch {
                        acks: vec![(chunk_hdr.file_id, chunk_hdr.chunk_index)],
                    });
                    send_transfer_frame(ws, noise, FrameType::Ack, &ack).await?;
                }
                FrameType::Done => {
                    let done = decode_done(&payload).map_err(|e| e.to_string())?;
                    let v = encode_verify(&Verify {
                        file_id: done.file_id,
                        ok: true,
                    });
                    send_transfer_frame(ws, noise, FrameType::Verify, &v).await?;
                }
                _ => {} // Bitmap/Ack/Verify 属对端→引擎方向，本端不该收到，忽略
            }
        }
        // 再拉下一条密文（每条 WS 消息 = 一段 Noise 密文）
        match ws.next().await {
            Some(Ok(Message::Binary(b))) => {
                let n = noise
                    .read_message(&b, &mut decrypt)
                    .map_err(|e| e.to_string())?;
                app.extend_from_slice(&decrypt[..n]);
            }
            // 客户端收场（会话完成/引擎终态弃连）：正常退出
            Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return Ok(()),
            Some(Ok(_)) => {} // ping/pong 旁路
        }
    }
}

/// 对端→引擎方向发一帧：信封编码 → Noise 分段加密（≤MAX_NOISE_SEGMENT/段）→ WS 发送。
async fn send_transfer_frame(
    ws: &mut FakeWs,
    noise: &mut snow::TransportState,
    frame_type: FrameType,
    payload: &[u8],
) -> Result<(), String> {
    let frame = encode_frame(frame_type, payload).map_err(|e| e.to_string())?;
    for seg in frame.chunks(MAX_NOISE_SEGMENT) {
        let mut cipher = vec![0u8; seg.len() + 16];
        let n = noise
            .write_message(seg, &mut cipher)
            .map_err(|e| e.to_string())?;
        ws.send(Message::binary(cipher[..n].to_vec()))
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
