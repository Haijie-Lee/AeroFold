//! Layer C 发起侧测速（plan C4）：QUIC 短会话分时双向 + solo 中继环回 + 每秒分桶。
//!
//! 装配裁定（首跑核实，详见 task-C4-report）：transport-quic 的 endpoint_from_socket
//! 只收 Identity（cert/key 均 pub(crate)、无外部构造面），会话派生身份无法经其注入
//! ——本模块自装 quinn 端点：ring provider/TLS1.3/ALPN/keep_alive/idle_timeout 全部
//! 对齐 transport-quic 的 pub 常量与 pin_verifier pub 面，保持同构。身份 = session_tag
//! 确定性派生（双端同 tag ⇒ 同证书指纹，pin 判据自洽——零 fp 交换信道、零新授权、
//! 零持久化，私钥随会话生灭）。
//!
//! 计数域（契约 Layer C 行逐字）：双方向均在发起侧计数——SendToRecv 按「写入 QUIC
//! 流字节」、RecvToSend 按「从流读出字节」每秒分格；环回腿 host 侧按「回读字节」
//! 计数（环回语义 = host 写 → guest echo 回 → host 回读，回读即环回送达吞吐）。
//! per_second 恒 30 格（30s 上界不足补零）。

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use aerofold_transport::ConnectOpts;
use aerofold_transport_quic::identity::SERVER_NAME;
use aerofold_transport_quic::{controller, identity::ALPN};
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::{sleep_until, Instant as TokioInstant};

use crate::cancel::CancellationToken;
use crate::{Bucketed, CandProbe, CandResult, CheckupError, RelayLeg};

/// Layer C deep 档单腿时长（契约 per_second 30 格 = 30s 上界；时长校准归 R2——plan §35）。
pub const LAYER_C_DUR: Duration = Duration::from_secs(30);

/// Layer C fast 档单向时长（2026-10-03 契约修订：fast = 仅 SendToRecv 10s，
/// 无环回无冷却）。
pub const LAYER_C_FAST_DUR: Duration = Duration::from_secs(10);

/// QUIC 握手截止窗（controller::HANDSHAKE_WINDOW 同值 5s——punch 面同基准）。
const DIRECT_HANDSHAKE: Duration = Duration::from_secs(5);

/// 发起侧读/写块大小（64KiB；分桶秒界精度不受块尺寸影响）。
pub(crate) const CHUNK: usize = 64 * 1024;

/// per_second 格数（契约 30 格）。
const CELLS: usize = 30;

/// 流方向触发字节（应答侧 accept_bi 后首数据定方向——quinn 远端流首数据才对 accept
/// 就绪，transport-quic conn.rs R8⑥ 同实证）：0x00=sink（SendToRecv 对端半侧）、
/// 0x01=持续写（RecvToSend 对端半侧）。
pub(crate) const TRIGGER_SINK: u8 = 0x00;
pub(crate) const TRIGGER_ECHO: u8 = 0x01;

/// 直连测速目标（plan 契约矩阵 Layer C 行：契约只钉 addr；session_tag 为装配细节
/// 字段——会话派生身份材料源，双端同值由壳注入保证）。
#[derive(Debug, Clone, Copy)]
pub struct QuicTarget {
    pub addr: SocketAddr,
    /// 会话 punch tag（= CheckupOptions.session_tag / 应答侧 demux_tag(&sid)）。
    pub session_tag: [u8; 16],
}

/// 流量方向（plan 契约行逐字：相对发起侧；双方向均在发起侧计数）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// 发起侧发送：per_second 按「写入 QUIC 流字节」每秒计数。
    SendToRecv,
    /// 对端发送：per_second 按「从流读出字节」每秒计数。
    RecvToSend,
}

/// 桶聚合（plan 契约行逐字：b1=Σ[0..5]÷5、b2=Σ[5..15]÷10、b3=Σ[15..30]÷15——
/// 半开区间，字节/秒均值整数除；C7 展示消费）。per_second 不足 30 格按 0 补参与
/// （measure 端恒补零到 30 格，本函数对短 vec 容错：缺格求和=0，除数不变）。
pub fn bucketize(b: &Bucketed) -> [u64; 3] {
    let sum = |from: usize, len: usize| -> u64 { b.per_second.iter().skip(from).take(len).sum() };
    [sum(0, 5) / 5, sum(5, 10) / 10, sum(15, 15) / 15]
}

/// QUIC 短会话单向测速（plan 契约矩阵 Layer C 行逐字签名）。Direction 分时执行由
/// 调用方（run_checkup）串行驱动；握手窗 [`DIRECT_HANDSHAKE`] 内未建立 →
/// PeerUnreachable（归因唯一性）；取消在握手/收发每个 await 点穿透 → Cancelled。
pub async fn measure_direct(
    target: &QuicTarget,
    direction: Direction,
    dur: Duration,
    cancel: &CancellationToken,
) -> Result<Bucketed, CheckupError> {
    let identity = derive_session_identity(&target.session_tag)?;
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").map_err(CheckupError::Io)?;
    let endpoint = client_endpoint(sock, identity.point, &identity)?;
    let conn = {
        // SNI 不参与 pin 验（transport-quic identity.rs 同裁定），SERVER_NAME 占 quinn API 位
        let connecting = endpoint
            .connect(target.addr, SERVER_NAME)
            .map_err(|_| CheckupError::PeerUnreachable)?;
        tokio::select! {
            _ = cancel.cancelled() => return Err(CheckupError::Cancelled),
            r = tokio::time::timeout(DIRECT_HANDSHAKE, connecting) => match r {
                Ok(Ok(conn)) => conn,
                // 握手被拒/超时 = 直连腿未确立（含对端应答面缺席）→ PeerUnreachable
                _ => return Err(CheckupError::PeerUnreachable),
            },
        }
    };
    let bucketed = match direction {
        Direction::SendToRecv => pump_send(&conn, dur, cancel).await?,
        Direction::RecvToSend => pump_recv(&conn, dur, cancel).await?,
    };
    // 干净收尾：close 让应答半侧即时收臂（失败不致命——应答臂有错误兜底）
    conn.close(quinn::VarInt::from_u32(0), b"checkup done");
    Ok(bucketed)
}

/// SendToRecv 发起侧半程：写零块至 dur（每秒分格 = 写入 QUIC 流字节），FIN 收尾。
async fn pump_send(
    conn: &quinn::Connection,
    dur: Duration,
    cancel: &CancellationToken,
) -> Result<Bucketed, CheckupError> {
    let (mut send, _recv) = conn.open_bi().await.map_err(CheckupError::QuicFailed)?;
    // 触发字节 = 方向请求（sink），兼作流公告（quinn 远端流首数据才对 accept 就绪——R8⑥）
    send.write_all(&[TRIGGER_SINK]).await.map_err(write_err)?;
    let chunk = vec![0u8; CHUNK];
    let start = TokioInstant::now();
    let deadline = start + dur;
    let mut meter = Meter::new(start);
    while start.elapsed() < dur {
        tokio::select! {
            _ = cancel.cancelled() => return Err(CheckupError::Cancelled),
            _ = sleep_until(deadline) => break,
            r = send.write(&chunk) => match r {
                Ok(n) => meter.add(n as u64),
                Err(e) => return Err(write_err(e)),
            },
        }
    }
    // FIN：应答半侧 sink 读到 EOF 收臂；shutdown 错误（对端已关）不致命
    let _ = tokio::io::AsyncWriteExt::shutdown(&mut send).await;
    Ok(meter.finish())
}

/// RecvToSend 发起侧半程：触发字节请求对端写，读至 dur（每秒分格 = 读出流字节）。
async fn pump_recv(
    conn: &quinn::Connection,
    dur: Duration,
    cancel: &CancellationToken,
) -> Result<Bucketed, CheckupError> {
    let (mut send, mut recv) = conn.open_bi().await.map_err(CheckupError::QuicFailed)?;
    send.write_all(&[TRIGGER_ECHO]).await.map_err(write_err)?;
    let mut buf = vec![0u8; CHUNK];
    let start = TokioInstant::now();
    let deadline = start + dur;
    let mut meter = Meter::new(start);
    loop {
        tokio::select! {
            _ = cancel.cancelled() => return Err(CheckupError::Cancelled),
            _ = sleep_until(deadline) => break,
            r = recv.read(&mut buf) => match r {
                Ok(Some(n)) => meter.add(n as u64),
                // EOF = 对端写半收场；错误 = 连接断——有计数即诚实呈现，零计数才归因
                Ok(None) => break,
                Err(e) => {
                    if meter.total == 0 {
                        return Err(read_err(e));
                    }
                    break;
                }
            },
        }
    }
    Ok(meter.finish())
}

/// quinn WriteError 归因：连接级关闭携带 ConnectionError → QuicFailed（FR-9.3 位），
/// 其余（流停/未知流）→ Io 包装。
fn write_err(e: quinn::WriteError) -> CheckupError {
    match e {
        quinn::WriteError::ConnectionLost(ce) => CheckupError::QuicFailed(ce),
        other => CheckupError::Io(std::io::Error::other(other.to_string())),
    }
}

/// quinn ReadError 归因：ConnectionClosed 携带 ConnectionError → QuicFailed。
fn read_err(e: quinn::ReadError) -> CheckupError {
    match e {
        quinn::ReadError::ConnectionLost(ce) => CheckupError::QuicFailed(ce),
        other => CheckupError::Io(std::io::Error::other(other.to_string())),
    }
}

/// 每秒分格计量器：恒 CELLS 格（30s 上界不足补零——契约），秒槽由绝对锚推导。
struct Meter {
    start: TokioInstant,
    cells: Vec<u64>,
    total: u64,
}

impl Meter {
    fn new(start: TokioInstant) -> Self {
        Self {
            start,
            cells: vec![0; CELLS],
            total: 0,
        }
    }

    fn add(&mut self, n: u64) {
        // 秒槽 = 绝对锚 elapsed 秒序；dur > 30s 的尾秒并入末格（30 格上界契约）
        let idx = ((TokioInstant::now() - self.start).as_secs() as usize).min(CELLS - 1);
        self.cells[idx] += n;
        self.total += n;
    }

    fn finish(self) -> Bucketed {
        Bucketed {
            per_second: self.cells,
            bytes_total: self.total,
        }
    }
}

/// 空桶（30 格全零——fast 档不跑的腿占位面，诚实零值非缺测伪造）。
pub(crate) fn empty_bucketed() -> Bucketed {
    Bucketed {
        per_second: vec![0; CELLS],
        bytes_total: 0,
    }
}

/// solo 中继环回测速（plan 契约矩阵 Layer C 行）：host+guest 双 RelayConn 经中继
/// 环回（host 写 → guest echo 回 → host 回读），host 侧全程计数（回读 = 环回送达
/// 吞吐）。票对由壳注入 RelayLeg——引擎零 HTTP。
pub async fn measure_relay_loop(
    relay: &RelayLeg,
    dur: Duration,
    cancel: &CancellationToken,
) -> Result<Bucketed, CheckupError> {
    // 双腿并发建连（逐 URL 首达；串行双握手会双倍吃进 Layer C 时长）
    let (host, guest) = tokio::try_join!(
        connect_leg(
            &relay.relay_urls,
            &relay.host_ticket,
            relay.rate_hint,
            cancel
        ),
        connect_leg(
            &relay.relay_urls,
            &relay.guest_ticket,
            relay.rate_hint,
            cancel
        ),
    )?;
    // guest echo 半环：读出即写回（环回语义）；测量收场 abort 保确定性退场
    let echo = tokio::spawn(echo_loop(guest));
    let (mut rh, mut wh) = tokio::io::split(host);
    // 发送泵独立任务（tokio::io::split = BiLock——读臂与写臂放同一 select 时
    // 恒 Ready 的写臂独占锁饿死读臂，环回零字节实证）：任务粒度交错给读臂让位
    let pump = tokio::spawn(async move {
        let chunk = vec![0u8; CHUNK];
        let end = TokioInstant::now() + dur;
        while TokioInstant::now() < end {
            tokio::select! {
                w = wh.write(&chunk) => {
                    if w.is_err() {
                        return; // 发半失效（信用耗尽/中继断）：收向计数照跑
                    }
                }
                _ = sleep_until(end) => return,
            }
            // 单线程运行时下恒 Ready 的写泵须让位（读臂饿死防——环回洪流实证）
            tokio::task::yield_now().await;
        }
    });
    let mut buf = vec![0u8; CHUNK];
    let start = TokioInstant::now();
    let deadline = start + dur;
    let mut meter = Meter::new(start);
    loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                echo.abort();
                pump.abort();
                return Err(CheckupError::Cancelled);
            }
            _ = sleep_until(deadline) => break,
            r = rh.read(&mut buf) => match r {
                Ok(0) => break,
                Ok(n) => meter.add(n as u64),
                Err(_) => break, // 环回断：已有回读即诚实呈现
            },
        }
    }
    echo.abort();
    pump.abort();
    if meter.total == 0 {
        // 零回读 = 环回未建立（EOF/断链/信用枯竭）——与建连失败同归因域
        return Err(CheckupError::RelayUnreachable);
    }
    Ok(meter.finish())
}

/// guest 侧 echo 泵：读出即写回，EOF/错误退场。
async fn echo_loop(mut guest: aerofold_transport_relay::RelayConn) {
    let mut buf = vec![0u8; CHUNK];
    loop {
        match guest.read(&mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(n) => {
                if guest.write_all(&buf[..n]).await.is_err() {
                    return;
                }
            }
        }
    }
}

/// 单腿建连：relay_urls 逐试首达（recv_answer connect_first_available 同形——尾错
/// 不外泄：CheckupError 无中继细分域，统一 RelayUnreachable 归因，禁拼字符串）。
async fn connect_leg(
    urls: &[String],
    ticket: &str,
    hint: Option<u16>,
    cancel: &CancellationToken,
) -> Result<aerofold_transport_relay::RelayConn, CheckupError> {
    for url in urls {
        let opts = ConnectOpts {
            url: url.clone(),
            ticket: ticket.to_string(),
            hint_mbps: hint,
            resolve: None,
        };
        tokio::select! {
            _ = cancel.cancelled() => return Err(CheckupError::Cancelled),
            r = aerofold_transport_relay::connect_with_params(
                opts,
                aerofold_transport_relay::Params::default(),
            ) => {
                if let Ok(conn) = r {
                    return Ok(conn);
                }
            }
        }
    }
    Err(CheckupError::RelayUnreachable)
}

/// Layer C 直连目标选择：Layer B 已证可达且有探针口的首候选（IP + probe_port——
/// probe_port 公告位 = 对端统一应答器口：punch 29B 探测帧回显与 QUIC 握手同口
/// 分诊（C4B 裁定一），直连腿目标即此口，无第二口推断）。无可达候选 → None
/// （对照腿缺席降级域）。
pub(crate) fn direct_target(
    results: &[CandResult],
    cands: &[CandProbe],
    session_tag: [u8; 16],
) -> Option<QuicTarget> {
    results
        .iter()
        .zip(cands.iter())
        .find(|(r, c)| r.reachable == Some(true) && c.probe_port.is_some())
        .map(|(_, c)| QuicTarget {
            addr: SocketAddr::new(c.addr.ip(), c.probe_port.expect("filtered")),
            session_tag,
        })
}

// ---- 会话派生身份（双端同 tag ⇒ 同指纹；responder 与发起侧共用单源） ----

/// P-256 群阶 n（SECP256R1，big-endian；EC 私钥标量值域 [1, n-1]）。
const P256_ORDER: [u8; 32] = [
    0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
    0xBC, 0xE6, 0xFA, 0xAD, 0xA7, 0x17, 0x9E, 0x84, 0xF3, 0xB9, 0xCA, 0xC2, 0xFC, 0x63, 0x25, 0x51,
];

/// 会话派生标量：sha256(tag ‖ counter) 拒绝采样——非零且 < n（定长 32B 字典序=数值序）。
fn session_scalar(tag: &[u8; 16]) -> [u8; 32] {
    for counter in 0u8..=255 {
        let mut input = [0u8; 17];
        input[..16].copy_from_slice(tag);
        input[16] = counter;
        let h = sha256(&input);
        if h != [0u8; 32] && h.as_slice() < P256_ORDER.as_slice() {
            return h;
        }
    }
    unreachable!("256 次采样必命中（单次 h≥n 概率≈2^-32）");
}

/// ring SHA-256 单次摘要（transport-quic identity.rs 同 idiom；输出恒 32B）。
fn sha256(data: &[u8]) -> [u8; 32] {
    ring::digest::digest(&ring::digest::SHA256, data)
        .as_ref()
        .try_into()
        .expect("SHA-256 output is always 32 bytes")
}

/// 确定性 P-256 PKCS#8 DER（RFC 5958 v1 + RFC 5915，**含 publicKey 段**——ring
/// key_pair_from_pkcs8 实文「RFC says it is optional, but we require it to be
/// present」且校验公私钥一致性）：
/// SEQUENCE{ INTEGER 0, SEQUENCE{OID ecPublicKey, OID secp256r1},
///   OCTET STRING{ SEQUENCE{ INTEGER 1, OCTET STRING(32B 标量),
///                           [1] BIT STRING(0x00 ‖ 65B 非压缩公钥) } } }。
fn pkcs8_p256(scalar: &[u8; 32], public: &[u8; 65]) -> Vec<u8> {
    fn tlv(out: &mut Vec<u8>, tag: u8, content: &[u8]) {
        out.push(tag);
        // 全模板各段 ≤ 135B——短形长度域（单字节）恒成立（外层 135 < 128 不成立，
        // 需 0x81 长形；其余段全部单字节长度域）
        assert!(content.len() < 0x80, "short-form DER length only");
        out.push(content.len() as u8);
        out.extend_from_slice(content);
    }
    // ECPrivateKey（RFC 5915）：version 1 + privateKey + [1] publicKey（BIT STRING，
    // 首字节 0x00 = 无未用位）
    let mut ec_key = Vec::new();
    tlv(&mut ec_key, 0x02, &[0x01]);
    tlv(&mut ec_key, 0x04, scalar);
    let mut bitstr = Vec::with_capacity(67);
    bitstr.push(0x00);
    bitstr.extend_from_slice(public);
    tlv(&mut ec_key, 0xA1, &{
        let mut bs = Vec::new();
        tlv(&mut bs, 0x03, &bitstr);
        bs
    });
    // AlgorithmIdentifier：OID id-ecPublicKey(1.2.840.10045.2.1) + OID secp256r1(1.2.840.10045.3.1.7)
    let mut alg = Vec::new();
    tlv(&mut alg, 0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01]);
    tlv(
        &mut alg,
        0x06,
        &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07],
    );
    // PrivateKeyInfo（RFC 5958）：version 0 + algid + privateKey（OCTET STRING 包**完整**
    // ECPrivateKey TLV——SEQUENCE 头在内，content = 109B < 128 → 短形，ring 模板
    // 04 6d 30 6b 同形）；外层 content = 3 + 21 + (2 + 109) = 135 > 0x80 → 长形 0x81
    let ec_seq = {
        let mut s = Vec::new();
        tlv(&mut s, 0x30, &ec_key);
        s
    };
    let mut out = vec![0x02, 0x01, 0x00];
    tlv(&mut out, 0x30, &alg);
    tlv(&mut out, 0x04, &ec_seq);
    let mut full = Vec::with_capacity(out.len() + 3);
    full.push(0x30);
    assert!(out.len() < 0x100, "long-form single-byte length only");
    full.push(0x81);
    full.push(out.len() as u8);
    full.extend_from_slice(&out);
    full
}

// ---- P-256 算术（会话派生身份专用：教科书 Jacobian 公式 + 慢取模——正确性优先， ----
// ---- 每会话一次性派生非热路径）。正确性 oracle = ring 解析时的公私钥一致性校验： ----
// ---- 点乘/取模任一出错 ⇒ key 被 ring 拒 ⇒ derive_session_identity 报错 ⇒ 测试必炸。 ----

type U256 = [u64; 4];

/// 定长 BE 字节转小端 limb（本节常量全部以 BE hex 誊写，防手转 limb 誊写错；
/// 与 u256_to_be 互逆——limb i ↔ be[(3−i)·8..(4−i)·8]）。
const fn u256_from_be(be: &[u8; 32]) -> U256 {
    let mut l = [0u64; 4];
    let mut i = 0;
    while i < 4 {
        let mut v = 0u64;
        let mut j = 0;
        while j < 8 {
            v = (v << 8) | (be[(3 - i) * 8 + j] as u64);
            j += 1;
        }
        l[i] = v;
        i += 1;
    }
    l
}

/// p 的小端 limb 形态（u256_from_be(P_BE) 常量求值）。
const P: U256 = u256_from_be(&P_BE);

/// 2^256 − p（mod_add 进位路径补数；< 2^224，加后必 < p）。
const P_NEG: U256 = u256_from_be(&[
    0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFE, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
    0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
]);

fn u256_to_be(v: &U256) -> [u8; 32] {
    let mut be = [0u8; 32];
    for i in 0..4 {
        be[(3 - i) * 8..(4 - i) * 8].copy_from_slice(&v[i].to_be_bytes());
    }
    be
}

/// 素数 p = 2^256 − 2^224 + 2^192 + 2^96 − 1（SECP256R1，FIPS 186-4）。
const P_BE: [u8; 32] = [
    0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
];
/// 基点 G 坐标（SECP256R1，FIPS 186-4）。
const G_X_BE: [u8; 32] = [
    0x6B, 0x17, 0xD1, 0xF2, 0xE1, 0x2C, 0x42, 0x47, 0xF8, 0xBC, 0xE6, 0xE5, 0x63, 0xA4, 0x40, 0xF2,
    0x77, 0x03, 0x7D, 0x81, 0x2D, 0xEB, 0x33, 0xA0, 0xF4, 0xA1, 0x39, 0x45, 0xD8, 0x98, 0xC2, 0x96,
];
const G_Y_BE: [u8; 32] = [
    0x4F, 0xE3, 0x42, 0xE2, 0xFE, 0x1A, 0x7F, 0x9B, 0x8E, 0xE7, 0xEB, 0x4A, 0x7C, 0x0F, 0x9E, 0x16,
    0x2B, 0xCE, 0x33, 0x57, 0x6B, 0x31, 0x5E, 0xCE, 0xCB, 0xB6, 0x40, 0x68, 0x37, 0xBF, 0x51, 0xF5,
];

fn mod_add(a: &U256, b: &U256) -> U256 {
    let mut r = [0u64; 4];
    let mut carry = 0u64;
    for i in 0..4 {
        let t = (a[i] as u128) + (b[i] as u128) + (carry as u128);
        r[i] = t as u64;
        carry = (t >> 64) as u64;
    }
    // a,b < p ⇒ a+b+carry < 2p ⇒ 至多一次归约。
    // carry=1（和 ≥ 2^256）：真值 = r + 2^256，减 p = r + (2^256 − p)——禁用 r−p
    // （丢掉 2^256 位 ≡ 错 +2^256−p，2G 曲线方程 oracle 实证）
    if carry == 1 {
        r = {
            let mut s = [0u64; 4];
            let mut c = 0u64;
            for i in 0..4 {
                let t = (r[i] as u128) + (P_NEG[i] as u128) + (c as u128);
                s[i] = t as u64;
                c = (t >> 64) as u64;
            }
            debug_assert!(c == 0, "r + (2^256−p) < p 恒成立，无进位");
            s
        };
    } else if ge_p(&r) {
        let (d, _) = sub_abs(&r, &P);
        r = d;
    }
    r
}

fn mod_sub(a: &U256, b: &U256) -> U256 {
    let (d, borrow) = sub_abs(a, b);
    if borrow == 1 {
        // a<b：真值 = a−b+p = d − (2^256−p)（d = a−b+2^256 ≥ 2^256−p+1 > P_NEG，
        // 无借位；禁 mod_add(d,P)——d 可 ≥ p 违反其前置条件，pm1 全一值实证）
        let (v, nb) = sub_abs(&d, &P_NEG);
        debug_assert!(nb == 0, "d − P_NEG 恒无借位");
        return v;
    }
    d
}

fn mod_mul(a: &U256, b: &U256) -> U256 {
    // 512 位 schoolbook 展宽 + 二进制长除法慢取模（rem < 2p 不变量，正确性直观可审）
    let mut prod = [0u64; 8];
    for i in 0..4 {
        let mut carry = 0u64;
        for j in 0..4 {
            let t = (a[i] as u128) * (b[j] as u128) + (prod[i + j] as u128) + (carry as u128);
            prod[i + j] = t as u64;
            carry = (t >> 64) as u64;
        }
        let mut k = i + 4;
        while carry != 0 {
            let t = (prod[k] as u128) + (carry as u128);
            prod[k] = t as u64;
            carry = (t >> 64) as u64;
            k += 1;
        }
    }
    let mut rem = [0u64; 5];
    for i in (0..512).rev() {
        let bit = (prod[i / 64] >> (i % 64)) & 1;
        let mut carry = bit;
        for limb in rem.iter_mut() {
            let next = *limb >> 63;
            *limb = (*limb << 1) | carry;
            carry = next;
        }
        // rem 进位 ≤ 1（rem < 2p < 2^257）
        if carry == 1 || ge_p5(&rem) {
            let p5 = [P[0], P[1], P[2], P[3], 0];
            let mut borrow = false;
            for l in 0..5 {
                let (d, b) = rem[l].borrowing_sub(p5[l], borrow);
                rem[l] = d;
                borrow = b;
            }
        }
    }
    [rem[0], rem[1], rem[2], rem[3]]
}

fn mod_pow(a: &U256, e: &U256) -> U256 {
    let mut result: U256 = [1, 0, 0, 0];
    for i in (0..256).rev() {
        result = mod_mul(&result, &result);
        if (e[i / 64] >> (i % 64)) & 1 == 1 {
            result = mod_mul(&result, a);
        }
    }
    result
}

/// Fermat 小定理逆：a^(p−2) mod p（p 素数）。
fn mod_inv(a: &U256) -> U256 {
    let mut pm2 = P;
    pm2[0] -= 2;
    mod_pow(a, &pm2)
}

fn ge_p(v: &U256) -> bool {
    for i in (0..4).rev() {
        match v[i].cmp(&P[i]) {
            std::cmp::Ordering::Greater => return true,
            std::cmp::Ordering::Less => return false,
            std::cmp::Ordering::Equal => {}
        }
    }
    true // v == p
}

fn ge_p5(v: &[u64; 5]) -> bool {
    if v[4] != 0 {
        return true; // v ≥ 2^256 > p
    }
    ge_p(&[v[0], v[1], v[2], v[3]])
}

fn sub_abs(a: &U256, b: &U256) -> (U256, u64) {
    let mut r = [0u64; 4];
    let mut borrow = false;
    for i in 0..4 {
        let (d, b) = a[i].borrowing_sub(b[i], borrow);
        r[i] = d;
        borrow = b;
    }
    (r, u64::from(borrow))
}

/// Jacobian 坐标点（z = 0 即无穷远点）。
#[derive(Clone, Copy)]
struct Jac {
    x: U256,
    y: U256,
    z: U256,
}

/// 倍点（一般式，a = −3：M = 3(X² − Z⁴)）。
fn jac_double(p: &Jac) -> Jac {
    if p.z == [0, 0, 0, 0] {
        return *p;
    }
    let yy = mod_mul(&p.y, &p.y);
    let s = {
        let xy2 = mod_mul(&p.x, &yy);
        // 4XY² = 两次翻倍（连加三倍是错值——2G 曲线方程 oracle 实证）
        let two_xy2 = mod_add(&xy2, &xy2);
        mod_add(&two_xy2, &two_xy2)
    };
    let zz = mod_mul(&p.z, &p.z);
    let m = {
        let x2 = mod_mul(&p.x, &p.x);
        let z4 = mod_mul(&zz, &zz);
        let d = mod_sub(&x2, &z4); // X² − Z⁴
        mod_add(&d, &mod_add(&d, &d)) // 3·(X² − Z⁴)
    };
    let x3 = mod_sub(&mod_mul(&m, &m), &mod_add(&s, &s));
    let y3 = {
        let y4 = mod_mul(&yy, &yy);
        // 8Y⁴ = 三次翻倍（连加易错倍数——2G 一致性炸点实证）
        let two_y4 = mod_add(&y4, &y4);
        let four_y4 = mod_add(&two_y4, &two_y4);
        mod_sub(
            &mod_mul(&m, &mod_sub(&s, &x3)),
            &mod_add(&four_y4, &four_y4),
        )
    };
    let z3 = {
        let yz = mod_mul(&p.y, &p.z);
        mod_add(&yz, &yz) // 2YZ
    };
    Jac {
        x: x3,
        y: y3,
        z: z3,
    }
}

/// 加点（一般式）。调用面保证 p ≠ ±q 且均非无穷远（固定基点 double-and-add 中
/// acc = i·G（i ≥ 2）恒 ≠ G，无穷远已在调用侧特判）。
fn jac_add(p: &Jac, q: &Jac) -> Jac {
    let z1z1 = mod_mul(&p.z, &p.z);
    let z2z2 = mod_mul(&q.z, &q.z);
    let u1 = mod_mul(&p.x, &z2z2);
    let u2 = mod_mul(&q.x, &z1z1);
    let s1 = mod_mul(&p.y, &mod_mul(&z2z2, &q.z)); // Y1·Z2³
    let s2 = mod_mul(&q.y, &mod_mul(&z1z1, &p.z)); // Y2·Z1³
    let h = mod_sub(&u2, &u1);
    let r = mod_sub(&s2, &s1);
    let h2 = mod_mul(&h, &h);
    let h3 = mod_mul(&h2, &h);
    let u1h2 = mod_mul(&u1, &h2);
    let x3 = mod_sub(&mod_mul(&r, &r), &mod_add(&h3, &mod_add(&u1h2, &u1h2)));
    let y3 = mod_sub(&mod_mul(&r, &mod_sub(&u1h2, &x3)), &mod_mul(&s1, &h3));
    let z3 = mod_mul(&h, &mod_mul(&p.z, &q.z));
    Jac {
        x: x3,
        y: y3,
        z: z3,
    }
}

/// 标量 × 基点，输出 65B 非压缩公钥（0x04 ‖ BE(x) ‖ BE(y)）。
fn point_mul_base(scalar: &U256) -> [u8; 65] {
    let g = Jac {
        x: u256_from_be(&G_X_BE),
        y: u256_from_be(&G_Y_BE),
        z: [1, 0, 0, 0],
    };
    let inf = Jac {
        x: [0; 4],
        y: [0; 4],
        z: [0; 4],
    };
    let mut acc = inf;
    for i in (0..256).rev() {
        acc = jac_double(&acc);
        if (scalar[i / 64] >> (i % 64)) & 1 == 1 {
            // acc = i·G（i ≥ 2）恒 ≠ G 且非无穷远——jac_add 前置条件成立
            acc = if acc.z == [0, 0, 0, 0] {
                g
            } else {
                jac_add(&acc, &g)
            };
        }
    }
    let zinv = mod_inv(&acc.z);
    let zinv2 = mod_mul(&zinv, &zinv);
    let zinv3 = mod_mul(&zinv2, &zinv);
    let x = mod_mul(&acc.x, &zinv2);
    let y = mod_mul(&acc.y, &zinv3);
    let mut out = [0u8; 65];
    out[0] = 0x04;
    out[1..33].copy_from_slice(&u256_to_be(&x));
    out[33..65].copy_from_slice(&u256_to_be(&y));
    out
}

/// 会话派生身份（pub(crate)：checkup_responder 与发起侧单源）。
pub(crate) struct SessionIdentity {
    cert: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
    /// 派生公钥点（65B 非压缩）——pin 判据锚（pub(crate)：统一应答器装配与裁定二
    /// 双向 pin 负例共用）。
    pub(crate) point: [u8; 65],
}

/// tag → 确定性 P-256 密钥对 + 自签证书（自签参数与 transport-quic Identity::generate
/// 同面：ECDSA P-256、ring 后端）。派生失败 = 本端环境故障 → Io（材料组装域，非对端
/// 可达性——归因唯一性）。
pub(crate) fn derive_session_identity(tag: &[u8; 16]) -> Result<SessionIdentity, CheckupError> {
    let bad = |m: String| CheckupError::Io(std::io::Error::other(format!("session identity: {m}")));
    let scalar_be = session_scalar(tag);
    let scalar = u256_from_be(&scalar_be);
    let public = point_mul_base(&scalar);
    let der = pkcs8_p256(&scalar_be, &public);
    let key_pair = rcgen::KeyPair::from_pkcs8_der_and_sign_algo(
        // rcgen 0.13 签名收 rustls pki_types 的 PrivatePkcs8KeyDer（非自有类型）
        &PrivatePkcs8KeyDer::from(der.as_slice()),
        &rcgen::PKCS_ECDSA_P256_SHA256,
    )
    .map_err(|e| bad(format!("key derive: {e}")))?;
    // 序列号确定性钉死：rcgen 缺省随机序列号会毁掉「同 tag ⇒ 同证书 ⇒ 同指纹」
    // （fp = sha256(cert DER)）——序列号 = sha256(tag‖"ser") 前 16B，首位置 1 保正非零
    let mut params = rcgen::CertificateParams::new(Vec::<String>::new())
        .map_err(|e| bad(format!("cert params: {e}")))?;
    let mut serial_input = [0u8; 20];
    serial_input[..16].copy_from_slice(tag);
    serial_input[16..].copy_from_slice(b"chk4");
    let mut serial = sha256(&serial_input);
    serial[0] |= 0x80;
    params.serial_number = Some(rcgen::SerialNumber::from_slice(&serial[..16]));
    let cert = params
        .self_signed(&key_pair)
        .map_err(|e| bad(format!("self-sign: {e}")))?;
    let cert = cert.der().clone();
    // pin 锚 = 公钥点本身（非证书哈希——ring ECDSA 签名带随机 nonce，证书 DER 每次
    // 自签必不同，sha256(cert) 无确定性可言；SPKI 公钥是全 DER 中唯一需要钉的
    // 确定性材料，校验器见 CheckupPinVerifier）
    Ok(SessionIdentity {
        cert,
        key: PrivatePkcs8KeyDer::from(der).into(),
        point: public,
    })
}

// ---- pin 校验（SPKI 公钥点判据） ----

/// 单层 TLV 切片：(tag, content, 余下字节)。支持 0x81/0x82 长形长度域——证书
/// 外层 Certificate 与 TBS 内层段均可能超 127B。
fn der_tlv(input: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = input.split_first()?;
    let (&len0, rest) = rest.split_first()?;
    let (len, hdr) = match len0 {
        v if v < 0x80 => (v as usize, 0usize),
        0x81 => (*rest.first()? as usize, 1usize),
        0x82 => (
            u16::from_be_bytes([*rest.first()?, *rest.get(1)?]) as usize,
            2usize,
        ),
        _ => return None, // 三字节以上长度域：X.509 面不出现
    };
    let content = rest.get(hdr..hdr + len)?;
    Some((tag, content, &rest[hdr + len..]))
}

/// 从证书 DER 提取 SPKI 公钥点（65B 非压缩）。走读路径（RFC 5280 固定序）：
/// Certificate→tbsCertificate→依次跳过 [0]version/serial/sigAlg/issuer/validity/
/// subject→SubjectPublicKeyInfo→BIT STRING 剥 0x00 未用位字节。rcgen 自签证书
/// 结构固定（本 crate 单一产出面），非该结构 → None → pin 拒。
fn cert_public_point(cert: &[u8]) -> Option<[u8; 65]> {
    let (_, cert_content, _) = der_tlv(cert)?;
    let (_, mut tbs, _) = der_tlv(cert_content)?;
    // 跳过 SPKI 前的六个定序字段：[0]version/serial/signature/issuer/validity/subject
    for _ in 0..6 {
        let (_, _, rest) = der_tlv(tbs)?;
        tbs = rest;
    }
    let (_, spki, _) = der_tlv(tbs)?;
    // SPKI = SEQUENCE{ AlgorithmIdentifier, BIT STRING }——跳 algid 取 BIT STRING
    let (_, _, rest) = der_tlv(spki)?;
    let (_, bitstr, _) = der_tlv(rest)?;
    if bitstr.first() != Some(&0x00) || bitstr.len() != 66 || bitstr[1] != 0x04 {
        return None;
    }
    let mut point = [0u8; 65];
    point.copy_from_slice(&bitstr[1..]);
    Some(point)
}

/// 会话派生身份 pin 校验器（判据 = SPKI 公钥点字节相等；签名面透传 ring provider
/// ——transport-quic PinnedCertVerifier 同构，锚从证书哈希换公钥点，缘由见
/// SessionIdentity::point 注：ring ECDSA 签名带随机 nonce，证书哈希无确定性）。
#[derive(Debug)]
struct CheckupPinVerifier {
    expected_point: [u8; 65],
    provider: rustls::crypto::CryptoProvider,
}

impl rustls::client::danger::ServerCertVerifier for CheckupPinVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        use rustls::client::danger::ServerCertVerified;
        if cert_public_point(end_entity.as_ref()) == Some(self.expected_point) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General(
                "checkup pinned point mismatch".into(),
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .mapping
            .iter()
            .map(|(scheme, _)| *scheme)
            .collect()
    }
}

// ---- 端点装配（transport-quic conn.rs 同构：ring provider + TLS1.3 + ALPN + 同参传输配置） ----

/// 共用 TransportConfig：keep_alive(12s)/idle_timeout(30s)——transport-quic
/// conn.rs new_transport_config 同参（pub 常量复用，禁参数漂移）。
fn checkup_transport_config() -> quinn::TransportConfig {
    let mut tc = quinn::TransportConfig::default();
    tc.keep_alive_interval(Some(controller::QUIC_KEEP_ALIVE));
    tc.max_idle_timeout(Some(
        quinn::IdleTimeout::try_from(controller::QUIC_IDLE_TIMEOUT)
            .expect("30s fits VarInt millis"),
    ));
    tc
}

/// 发起侧端点：std socket 上自装；pin 校验器复用 transport-quic pub 面（同判据）；
/// `client` = 本端会话派生身份出证（裁定二双向 pin：responder 侧将验其 SPKI 点，
/// 错 tag 身份握手即拒）。pub(crate)：裁定二负例测试从 responder 侧装配错证客户端。
pub(crate) fn client_endpoint(
    sock: std::net::UdpSocket,
    expected_point: [u8; 65],
    client: &SessionIdentity,
) -> Result<quinn::Endpoint, CheckupError> {
    let runtime = quinn::default_runtime().ok_or_else(|| {
        CheckupError::Io(std::io::Error::other(
            "no async runtime available for quinn",
        ))
    })?;
    let provider = rustls::crypto::ring::default_provider();
    let mut client_rustls = rustls::ClientConfig::builder_with_provider(provider.into())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("ring provider supports TLS 1.3")
        .dangerous()
        .with_custom_certificate_verifier(std::sync::Arc::new(CheckupPinVerifier {
            expected_point,
            provider: rustls::crypto::ring::default_provider(),
        }))
        // 裁定二双向 pin（发起侧半边）：出证会话派生身份证书——对端验 SPKI 点；
        // 与服务端强制客户端证书配对，反射器滥用面关闭
        .with_client_auth_cert(vec![client.cert.clone()], client.key.clone_key())
        .map_err(|e| CheckupError::Io(std::io::Error::other(format!("client auth cert: {e}"))))?;
    client_rustls.alpn_protocols = vec![ALPN.as_bytes().to_vec()];
    let mut client_config = quinn::ClientConfig::new(Arc::new(
        QuicClientConfig::try_from(client_rustls).map_err(|e| {
            CheckupError::Io(std::io::Error::other(format!("quic client config: {e}")))
        })?,
    ));
    client_config.transport_config(Arc::new(checkup_transport_config()));
    let mut endpoint = quinn::Endpoint::new(quinn::EndpointConfig::default(), None, sock, runtime)
        .map_err(|e| CheckupError::Io(std::io::Error::other(format!("client endpoint: {e}"))))?;
    endpoint.set_default_client_config(client_config);
    Ok(endpoint)
}

/// 会话派生身份服务端侧客户端证校验器（裁定二双向 pin）：判据 = 客户端证书 SPKI
/// 公钥点字节相等（与 [`SessionIdentity`] 同一派生点——不知 session tag 者无合法
/// 材料）。`client_auth_mandatory` 缺省 true = 无证书连接同拒；pin 失败连接握手即
/// 拒，零字节回灌。签名面透传 ring provider——CheckupPinVerifier 同构镜像。
#[derive(Debug)]
struct CheckupClientVerifier {
    expected_point: [u8; 65],
    provider: rustls::crypto::CryptoProvider,
}

impl rustls::server::danger::ClientCertVerifier for CheckupClientVerifier {
    fn root_hint_subjects(&self) -> &[rustls::DistinguishedName] {
        // 无 CA 信任锚：pin 判据是点字节相等，非链式验证——空 hints 即「无下发名单」
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::server::danger::ClientCertVerified, rustls::Error> {
        use rustls::server::danger::ClientCertVerified;
        if cert_public_point(end_entity.as_ref()) == Some(self.expected_point) {
            Ok(ClientCertVerified::assertion())
        } else {
            Err(rustls::Error::General(
                "checkup client pinned point mismatch".into(),
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .mapping
            .iter()
            .map(|(scheme, _)| *scheme)
            .collect()
    }
}

/// 应答侧 ServerConfig 装配：会话派生身份出证 + 双向 pin（`client_pin` = 期望的
/// 发起方公钥点——双端同 tag ⇒ 同派生点，裁定二）。
fn server_config(
    identity: &SessionIdentity,
    client_pin: [u8; 65],
) -> Result<quinn::ServerConfig, CheckupError> {
    let provider = rustls::crypto::ring::default_provider();
    let mut server_rustls = rustls::ServerConfig::builder_with_provider(provider.into())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("ring provider supports TLS 1.3")
        // 裁定二双向 pin（应答侧半边）：强制客户端证书 + SPKI 点匹配——不知 session
        // tag 者无法完成握手，反射器滥用面关闭；pin 失败连接零字节回灌
        .with_client_cert_verifier(std::sync::Arc::new(CheckupClientVerifier {
            expected_point: client_pin,
            provider: rustls::crypto::ring::default_provider(),
        }))
        .with_single_cert(vec![identity.cert.clone()], identity.key.clone_key())
        .map_err(|e| {
            CheckupError::Io(std::io::Error::other(format!(
                "server cert load failed: {e}"
            )))
        })?;
    server_rustls.alpn_protocols = vec![ALPN.as_bytes().to_vec()];
    let mut server_config = quinn::ServerConfig::with_crypto(Arc::new(
        QuicServerConfig::try_from(server_rustls).map_err(|e| {
            CheckupError::Io(std::io::Error::other(format!("quic server config: {e}")))
        })?,
    ));
    server_config.transport_config(Arc::new(checkup_transport_config()));
    Ok(server_config)
}

/// 统一应答器端点（responder.rs 消费）：socket = 分诊壳自装的抽象 socket（punch
/// 回显已在壳内分流，本端点只见 QUIC 面）；ALPN 声明（漏设 = 握手
/// NoApplicationProtocol——transport-quic conn.rs R3-F3 同裁定）。
pub(crate) fn unified_server_endpoint(
    socket: std::sync::Arc<dyn quinn::AsyncUdpSocket>,
    identity: &SessionIdentity,
) -> Result<quinn::Endpoint, CheckupError> {
    let runtime = quinn::default_runtime().ok_or_else(|| {
        CheckupError::Io(std::io::Error::other(
            "no async runtime available for quinn",
        ))
    })?;
    // 期望发起方点 = 本端同源派生点（双端同 tag ⇒ 同指纹——模块 doc 装配裁定）
    let server_config = server_config(identity, identity.point)?;
    quinn::Endpoint::new_with_abstract_socket(
        quinn::EndpointConfig::default(),
        Some(server_config),
        socket,
        runtime,
    )
    .map_err(|e| CheckupError::Io(std::io::Error::other(format!("server endpoint: {e}"))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};

    /// 会话派生身份：同 tag 同指纹（pin 判据自洽的根基）、异 tag 异指纹、
    /// 派生即得合法自签材料（rcgen 全链不 panic 不 Err——ring 侧公私钥一致性
    /// 校验即 P-256 算术的 oracle：点乘/取模任一出错此处必炸）。
    #[test]
    fn session_identity_deterministic_per_tag() {
        let a = derive_session_identity(&[1u8; 16]).expect("derive a");
        let b = derive_session_identity(&[1u8; 16]).expect("derive a again");
        assert_eq!(a.point, b.point, "同 tag 必同公钥点（双端 pin 判据自洽）");
        let c = derive_session_identity(&[2u8; 16]).expect("derive c");
        assert_ne!(a.point, c.point, "异 tag 必异公钥点");
    }

    /// P-256 算术锚 1：1·G = 基点字节（FIPS 186-4 常量自证，与任何实现无关）。
    #[test]
    fn p256_point_mul_base_one_is_generator() {
        let one: U256 = [1, 0, 0, 0];
        let pub1 = point_mul_base(&one);
        assert_eq!(pub1[0], 0x04, "非压缩形前缀");
        assert_eq!(&pub1[1..33], &G_X_BE, "1·G x = 基点 x");
        assert_eq!(&pub1[33..65], &G_Y_BE, "1·G y = 基点 y");
    }

    /// P-256 算术锚 2：模逆往返（a·a⁻¹ ≡ 1 mod p）。
    #[test]
    fn p256_mod_inv_roundtrip() {
        let a = u256_from_be(&session_scalar(&[7u8; 16]));
        let inv = mod_inv(&a);
        assert_eq!(mod_mul(&a, &inv), [1, 0, 0, 0], "a·a⁻¹ ≡ 1 (mod p)");
    }

    /// P-256 算术锚 3：倍点自洽 oracle——k·G（k=2..5）逐点满足曲线方程
    /// y² ≡ x³ − 3x + b (mod p)（不依赖外部向量记忆；ring 一致性校验为第二道 oracle）。
    #[test]
    fn p256_doublings_satisfy_curve_equation() {
        // b（SECP256R1 曲线参数，FIPS 186-4）
        let b = u256_from_be(&[
            0x5A, 0xC6, 0x35, 0xD8, 0xAA, 0x3A, 0x93, 0xE7, 0xB3, 0xEB, 0xBD, 0x55, 0x76, 0x98,
            0x86, 0xBC, 0x65, 0x1D, 0x06, 0xB0, 0xCC, 0x53, 0xB0, 0xF6, 0x3B, 0xCE, 0x3C, 0x3E,
            0x27, 0xD2, 0x60, 0x4B,
        ]);
        let three: U256 = [3, 0, 0, 0];
        for k in 2u64..=5 {
            let scalar: U256 = [k, 0, 0, 0];
            let pubk = point_mul_base(&scalar);
            let x = u256_from_be(&pubk[1..33].try_into().expect("32B x"));
            let y = u256_from_be(&pubk[33..65].try_into().expect("32B y"));
            let lhs = mod_mul(&y, &y);
            let rhs = {
                let x2 = mod_mul(&x, &x);
                let x3 = mod_mul(&x2, &x);
                let ax = mod_mul(&three, &x);
                mod_add(&mod_sub(&x3, &ax), &b)
            };
            assert_eq!(lhs, rhs, "{k}·G 必须满足曲线方程");
        }
    }

    /// ⑤ RED：分桶聚合 30 格 → 3 桶半开边界（契约口径逐值断言）。
    #[test]
    fn bucketize_thirty_cells_half_open() {
        let cells: Vec<u64> = (0..30).map(|i| (i as u64 + 1) * 10).collect();
        let b = Bucketed {
            per_second: cells,
            bytes_total: 4650,
        };
        let [b1, b2, b3] = bucketize(&b);
        // b1 = Σ[0..5]÷5 = 10×(1+2+3+4+5)/5 = 30（index 5 不入 b1——半开）
        assert_eq!(b1, 30);
        // b2 = Σ[5..15]÷10 = 10×(6+…+15)/10 = 105
        assert_eq!(b2, 105);
        // b3 = Σ[15..30]÷15 = 10×(16+…+30)/15 = 230
        assert_eq!(b3, 230);
    }

    /// 分桶短 vec 容错：缺格按 0 补参与、除数不变（30 格不足补零口径的对偶面）；
    /// index 5 落 b2 的半开边界在此再证（50,50,50,50,50,100 → b2=10）。
    #[test]
    fn bucketize_short_vec_missing_cells_are_zero() {
        let b = Bucketed {
            per_second: vec![50, 50, 50, 50, 50, 100],
            bytes_total: 350,
        };
        let [b1, b2, b3] = bucketize(&b);
        assert_eq!(b1, 50, "Σ[0..5]=250÷5");
        assert_eq!(b2, 10, "index5=100÷10（半开边界：index5 ∈ b2）");
        assert_eq!(b3, 0, "[15..30] 全缺 = 0");
    }

    /// C4B 裁定一真目标断言（原 :347 虚假断言「探针应答面 = 对端 QUIC 端点所在口」
    /// 删除后的实证替身）：direct_target 必须取候选 IP + probe_port——统一应答器口
    /// （punch 回显与 QUIC 同口分诊），测速腿目标 = probe_port 公告位逐字。
    #[test]
    fn direct_target_targets_announced_probe_port() {
        let ip: std::net::IpAddr = "203.0.113.7".parse().unwrap();
        let cands = vec![CandProbe {
            addr: SocketAddr::new(ip, 45000),
            probe_port: Some(54321),
        }];
        let results = vec![CandResult {
            addr: cands[0].addr,
            reachable: Some(true),
            rtt_ms: Some(3),
            punch_time_ms: Some(3),
        }];
        let t = direct_target(&results, &cands, [9u8; 16]).expect("可达且有探针口");
        assert_eq!(t.addr.ip(), ip, "直连腿目标 IP = 候选 IP");
        assert_eq!(
            t.addr.port(),
            54321,
            "直连腿目标口 = probe_port 公告位（真断言）"
        );
        assert_eq!(t.session_tag, [9u8; 16]);
        // 无可达候选 → None（对照腿缺席降级域）
        let dead = vec![CandResult {
            addr: cands[0].addr,
            reachable: Some(false),
            rtt_ms: None,
            punch_time_ms: None,
        }];
        assert!(direct_target(&dead, &cands, [9u8; 16]).is_none());
    }

    /// 票对铸造（transport-relay tests.rs fake_ticket 同构：R1-RA13 客户端不验签，
    /// 只解 payload）；sid 须 32 hex。
    fn mint_ticket(sid_hex: &str, role: &str) -> String {
        let payload = format!(
            r#"{{"v":1,"sid":"{sid_hex}","role":"{role}","fp":"fp","iat":1,"exp":9999999999,"jti":"j","max_attach":16}}"#
        );
        format!(
            "{}.{}.sig",
            URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#),
            URL_SAFE_NO_PAD.encode(payload)
        )
    }

    /// 32 hex 测试 sid（纳秒 hex 左补零；并行用例互异）。
    fn unique_sid() -> String {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        format!("{nanos:032x}")
    }

    /// ⑤ RED：环回吞吐非零（fake_relay::start_piped 双腿管道——本机无 docker，
    /// m2relay 容器不可用；brief 钦定优先 fake_relay 扩展）。
    #[tokio::test]
    async fn relay_loop_throughput_nonzero_over_fake_relay() {
        let relay = aerofold_transport_relay::fake_relay::FakeRelay::start_piped().await;
        let sid = unique_sid();
        let leg = RelayLeg {
            relay_urls: vec![format!("ws://127.0.0.1:{}/m2relay/pair", relay.port())],
            host_ticket: mint_ticket(&sid, "host"),
            guest_ticket: mint_ticket(&sid, "guest"),
            rate_hint: None,
        };
        let cancel = CancellationToken::new();
        // 测试快拍 1s（生产 30s 走 LAYER_C_DUR）；20s 上界 = 双腿默认握手窗的两倍余
        let bucketed = tokio::time::timeout(
            Duration::from_secs(20),
            measure_relay_loop(&leg, Duration::from_secs(1), &cancel),
        )
        .await
        .expect("环回测量必须在窗口内完成")
        .expect("环回测量必须成功");
        assert!(bucketed.bytes_total > 0, "环回吞吐必须非零");
        assert_eq!(bucketed.per_second.len(), 30, "30 格（不足补零）");
    }
}
