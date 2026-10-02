//! fake relay 测试件（T7 先建；plan 钉形「内存 WS server」）。
//!
//! 形态 = 中继腿 + 对端模拟器合体：本进程既当哑管（授 CREDIT/发数据/发 close code），
//! 又在对端位置完成 Noise 握手（角色 = 客户端 ticket role 的反面——与 connect 侧
//! EG-4 对偶）。TLS 不设（ws:// 回环），升级语义与 wss 同路径（client_async_tls 的
//! Mode::Plain 分支），生产 TLS 面由 T8 ECS 自环覆盖。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::{SinkExt, StreamExt};
use std::result::Result as StdResult;
use tokio::net::{TcpListener, TcpStream};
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

pub(crate) struct FakeRelay {
    port: u16,
    accept_task: JoinHandle<()>,
    /// 各腿升级请求 URI（到达序）；T8 回归断言 connect 自动拼 ticket query 的捕获面
    uris: Arc<Mutex<Vec<String>>>,
}

impl FakeRelay {
    /// 每条腿弹出一个脚本（耗尽后回 Default）；Drop 即停听并 abort 在途腿。
    pub async fn start(scripts: Vec<LegScript>) -> Self {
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

    /// 已捕获的升级请求 URI 快照（每腿一条；CaptureUri 在读入请求头时写槽，
    /// 早于客户端 E2E 握手完成，connect 返回后读取无竞态）。
    pub fn upgrade_uris(&self) -> Vec<String> {
        self.uris.lock().unwrap().clone()
    }

    /// ws:// URL（query 携带 ticket；JWT = base64url unpadded，URL-safe 无需转义——litmus#5）
    pub fn url_with_ticket(&self, ticket: &str) -> String {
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
