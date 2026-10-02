//! `RelayConn`：WS 任务组 ↔ `AsyncRead + AsyncWrite` 裸字节流的适配层（hexagonal 适配器）。
//!
//! 结构：connect() 完成 WS 升级与 E2E 握手后，`split()` 出读写两任务（A.2⑤ 官方双任务模式）：
//! - reader task：WS 消息分类（8B CREDIT 记账 / 数据解密入读管道 / close 映射）
//! - writer task：明文分段（≤65519）加密 → 信用闸门 → WS 发送；1s 周期 flush 驱动自动 pong
//! - watchdog task：credit==0 且无入站数据 ≥45s → 主动断（R1-RA16 / R2-RB13）
//!
//! close 语义（A.2③ / A③）：close 帧仅入队、无内建超时——被动收 close 由读侧 drain
//! （封顶 5s）完成交换；主动 close（poll_shutdown）发 1000 后同样 5s 封顶等待终结。

use std::future::Future;
use std::io::{self, ErrorKind};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use futures::stream::{SplitSink, SplitStream};
use futures::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::error::Error as WsError;
use tokio_tungstenite::tungstenite::protocol::CloseFrame as WsCloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode as WsCloseCode;

use aerofold_transport::{ConnStats, TransportConn, TransportError};
use aerofold_wire::{CREDIT_FRAME_LEN, CloseCode, decode_credit};

use crate::connect::Params;
use crate::jwt::Role;
use crate::pipe::{self, PipeRx, PipeTx};
use crate::report::UsageReporter;

/// split 后的写半（futures 把两半都放 stream 模块——0.3 系命名惯例）
type WsSink = SplitSink<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    Message,
>;
/// split 后的读半
type WsStreamHalf = SplitStream<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
>;

/// snow 传输态单消息明文上限：MAXMSGLEN(65535) - TAGLEN(16)。
/// 超长写入报 Encrypt(InputTooLong)——写侧按此分段（64KiB 应用块 → [65519, 17] 两段）。
pub(crate) const MAX_NOISE_SEGMENT: usize = 65535 - 16;

/// A③：tungstenite close 无内建超时——close 交换的自驱动等待统一封顶 5s。
pub(crate) const CLOSE_DRAIN: Duration = Duration::from_secs(5);

/// 写侧空闲 flush 周期：驱动自动 pong 与 close 回执离站（A.2⑥——tungstenite 无同步 ping，
/// pong 由读循环入队、写侧 flush 发出；服务端 30s 入站断流判死因此要求空闲期也周期 flush）。
const KEEPALIVE_FLUSH_TICK: Duration = Duration::from_secs(1);

/// 管道容量（消息条数）：读写各 ≈8MiB 上界的背压闸——慢消费者的内存界由此承担。
const PIPE_CAP: usize = 128;

#[derive(Debug)]
pub(crate) enum Ctrl {
    /// 主动协议关（client→relay 仅允许 1000/1001——§3.5）
    Close(u16),
}

/// 连接共享终态：credit/统计原子量 + 单槽终错 + 唤醒面（writer/watchdog 消费）。
pub(crate) struct Shared {
    started: Instant,
    /// watch 持权威累计授予值（状态式通道：writer 的 changed() 无丢通知窗口）。
    credit_tx: watch::Sender<u64>,
    credit_rx: watch::Receiver<u64>,
    /// 已发送密文字节（= 服务端记账域，§3.4——信用扣减必须同域，否则 4000）。
    sent: AtomicU64,
    /// 最近一次入站「数据」时刻（相对 started 的 ms）。只由 >8B 非 CREDIT 消息推进
    /// （R2-RB13：8B CREDIT 帧不喂狗，否则 1s 授予泵使看门狗永不触发）。
    last_data_ms: AtomicU64,
    stats_in: AtomicU64,
    stats_out: AtomicU64,
    we_closed: AtomicBool, // 我方主动发过 close（干净关判定）
    error: Mutex<Option<TransportError>>,
    closed_notify: tokio::sync::Notify,
    abort_tx: watch::Sender<bool>,
    abort_rx: watch::Receiver<bool>,
}

impl Shared {
    pub(crate) fn new() -> Arc<Shared> {
        let (credit_tx, credit_rx) = watch::channel(0u64);
        let (abort_tx, abort_rx) = watch::channel(false);
        Arc::new(Shared {
            started: Instant::now(),
            credit_tx,
            credit_rx,
            sent: AtomicU64::new(0),
            last_data_ms: AtomicU64::new(0),
            stats_in: AtomicU64::new(0),
            stats_out: AtomicU64::new(0),
            we_closed: AtomicBool::new(false),
            error: Mutex::new(None),
            closed_notify: tokio::sync::Notify::new(),
            abort_tx,
            abort_rx,
        })
    }

    /// 授信入账（8B CREDIT 帧到达；语义=本次新增可发送字节数，非累计——§3.4）。
    pub(crate) fn grant(&self, credit: u64) {
        self.credit_tx
            .send_modify(|v| *v = v.saturating_add(credit));
    }

    pub(crate) fn credit_total(&self) -> u64 {
        *self.credit_rx.borrow()
    }

    pub(crate) fn sent_total(&self) -> u64 {
        self.sent.load(Ordering::Relaxed)
    }

    /// 信用闸门：granted - sent ≥ need 才放行（writer 任务串行调用，无并发扣减竞态）。
    pub(crate) fn credit_available(&self, need: u64) -> bool {
        self.credit_total() >= self.sent_total() + need
    }

    pub(crate) fn record_sent(&self, n: u64) {
        self.sent.fetch_add(n, Ordering::Relaxed);
        self.stats_out.fetch_add(n, Ordering::Relaxed);
    }

    /// 入站数据消息：stats_in 计密文字节（ConnStats 口径）+ 喂看门狗（仅 >8B 非 CREDIT 调用）。
    pub(crate) fn record_inbound_data(&self, wire_len: u64) {
        self.stats_in.fetch_add(wire_len, Ordering::Relaxed);
        let ms = self.started.elapsed().as_millis() as u64;
        self.last_data_ms.store(ms, Ordering::Relaxed);
    }

    /// 距最近一次入站「数据」的时长（R2-RB13 口径：只由 >8B 非 CREDIT 消息推进）。
    pub(crate) fn idle_duration(&self) -> Duration {
        let last = self.last_data_ms.load(Ordering::Relaxed);
        Duration::from_millis(self.started.elapsed().as_millis() as u64 - last)
    }

    pub(crate) fn abort_rx_clone(&self) -> watch::Receiver<bool> {
        self.abort_rx.clone()
    }

    pub(crate) fn credit_rx_clone(&self) -> watch::Receiver<u64> {
        self.credit_rx.clone()
    }

    pub(crate) fn set_we_closed(&self) {
        self.we_closed.store(true, Ordering::Relaxed);
    }

    pub(crate) fn we_closed(&self) -> bool {
        self.we_closed.load(Ordering::Relaxed)
    }

    /// 终错单槽：首个终态错误定生死（后续终态不覆盖）。
    pub(crate) fn set_error(&self, e: TransportError) {
        let mut g = self.error.lock().unwrap();
        if g.is_none() {
            *g = Some(e);
        }
    }

    pub(crate) fn has_error(&self) -> bool {
        self.error.lock().unwrap().is_some()
    }

    pub(crate) fn take_error(&self) -> Option<TransportError> {
        self.error.lock().unwrap().take()
    }

    pub(crate) fn is_aborted(&self) -> bool {
        *self.abort_rx.borrow()
    }

    /// 任务组/看门狗统一自杀面：watch 状态位，读/写/看门狗 select 感知后退出 →
    /// split 两半 drop → TCP 关闭。
    pub(crate) fn abort(&self) {
        let _ = self.abort_tx.send(true);
    }

    pub(crate) fn notify_closed(&self) {
        self.closed_notify.notify_waiters();
    }

    pub(crate) async fn until_closed(&self) {
        loop {
            if self.has_error() || self.is_aborted() {
                return;
            }
            self.closed_notify.notified().await;
        }
    }
}

pub struct RelayConn {
    shared: Arc<Shared>,
    read_rx: PipeRx<Vec<u8>>,
    write_tx: PipeTx<Vec<u8>>,
    ctrl_tx: PipeTx<Ctrl>,
    /// 控制帧优先通道入队口（件③ KI-021 根治修法③）：生产装配=Some（spawn_tasks）；
    /// None=测试/降级装配，control_writer() 返 None（引擎兜底 bulk=FIFO 现行为）。
    ctrl_frame_tx: Option<PipeTx<Vec<u8>>>,
    /// 收尾上报钩子（C-B）：None = 装配未启用（Params::default 形态/未接 reporter）。
    usage_reporter: Option<Arc<dyn UsageReporter>>,
    /// 上报实参（connect_relay 自 ticket 解出；G3：日志面只出 sid 前 8 hex）。
    session_id: String,
    /// ticket.role → `"host"/"guest"`（Role::as_str 单源映射，禁硬编码——契约 :143）。
    reporter_role: &'static str,
    /// poll_read 的跨 poll 残余（解密后整条消息 > ReadBuf 余量时）
    remainder: Vec<u8>,
    remainder_off: usize,
    shutdown: Option<Pin<Box<dyn Future<Output = io::Result<()>> + Send>>>,
}

impl RelayConn {
    #[allow(clippy::too_many_arguments)] // 装配面八参=T2a 增 ctrl_frame_tx（件③契约字段），禁为 lint 凑结构体改签名
    pub(crate) fn new(
        shared: Arc<Shared>,
        read_rx: PipeRx<Vec<u8>>,
        write_tx: PipeTx<Vec<u8>>,
        ctrl_tx: PipeTx<Ctrl>,
        ctrl_frame_tx: Option<PipeTx<Vec<u8>>>,
        usage_reporter: Option<Arc<dyn UsageReporter>>,
        session_id: String,
        reporter_role: &'static str,
    ) -> Self {
        RelayConn {
            shared,
            read_rx,
            write_tx,
            ctrl_tx,
            ctrl_frame_tx,
            usage_reporter,
            session_id,
            reporter_role,
            remainder: Vec::new(),
            remainder_off: 0,
            shutdown: None,
        }
    }

    /// 取回精确终态错误（尤其 `TransportError::Closed(CloseCode)`）。
    /// AsyncRead/AsyncWrite 面只能呈现 io::Error（经 [`TransportError::to_io`] 降维）；
    /// 本方法为具体类型面——Box<dyn TransportConn> 消费方拿到的 io::Error 文案含 close 名。
    /// crate 内消费面 = fake-relay 测试断言（生产侧经 reattach 的具体类型面取）。
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn take_error(&mut self) -> Option<TransportError> {
        self.shared.take_error()
    }

    fn terminal_io(&self) -> io::Error {
        match self.shared.take_error() {
            Some(e) => e.to_io(),
            None => io::Error::new(ErrorKind::BrokenPipe, "relay connection closed"),
        }
    }

    /// 控制帧写面获取（件③ KI-021 根治修法③；T2b engine relay 腿消费）：
    /// Hello/Done/Bitmap 终局帧经此旁路 bulk 管道排队（writer biased 臂先排 cframe）。
    /// None = 降级/测试装配（`ctrl_frame_tx` 未接）——引擎按契约兜底 bulk=FIFO 现行为，
    /// Option 直传禁 unwrap。
    pub fn control_writer(&self) -> Option<ControlWriter> {
        // PipeTx 内含 Arc 天然共享：克隆入队口而不夺取 conn 的所有权
        self.ctrl_frame_tx
            .as_ref()
            .map(|tx| ControlWriter { tx: tx.clone() })
    }
}

impl Drop for RelayConn {
    fn drop(&mut self) {
        // 连接被调用方丢弃 → 终止任务组（读/写/看门狗经 watch 感知退出，socket 随之关闭）
        self.shared.abort();
    }
}

impl AsyncRead for RelayConn {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        loop {
            if this.remainder_off < this.remainder.len() {
                let n = buf
                    .remaining()
                    .min(this.remainder.len() - this.remainder_off);
                buf.put_slice(&this.remainder[this.remainder_off..this.remainder_off + n]);
                this.remainder_off += n;
                if this.remainder_off == this.remainder.len() {
                    this.remainder.clear();
                    this.remainder_off = 0;
                }
                return Poll::Ready(Ok(()));
            }
            match this.read_rx.poll_recv(cx) {
                Poll::Ready(Some(plaintext)) => {
                    this.remainder = plaintext;
                    this.remainder_off = 0;
                }
                // 读管道 EOF：干净关 → Ok(0)；带终错 → 该错误
                Poll::Ready(None) => {
                    return match this.shared.take_error() {
                        Some(e) => Poll::Ready(Err(e.to_io())),
                        None => Poll::Ready(Ok(())),
                    };
                }
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

impl AsyncWrite for RelayConn {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        if this.shared.has_error() || this.shared.is_aborted() {
            return Poll::Ready(Err(this.terminal_io()));
        }
        // 信用闸门在 writer 任务（异步等待授予），poll_write 只做入队背压：
        // Ok(len) = 已受理（异步投递）；信用耗尽的本地拒绝以终错形态在后续操作浮现。
        match this.write_tx.poll_send(buf.to_vec(), cx) {
            pipe::PollSend::Accepted => Poll::Ready(Ok(buf.len())),
            pipe::PollSend::Full(_) => Poll::Pending,
            pipe::PollSend::Closed(_) => Poll::Ready(Err(this.terminal_io())),
        }
    }

    /// 受理即返回：真实落盘由 writer 任务驱动（异步投递语义，见 poll_write 注释）。
    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    /// 主动干净关：**先关写侧入队口**（写管道残余由 writer 排干上线后）再发 close 1000，
    /// 自驱动等待读侧终结（A.2③ close 需用户驱动；A③ 自加 5s 超时防对端不回执挂死）。
    /// 排干保证（2026-10-01 收尾 Io 误报根因修复）：关入队口 → writer 排空队列后
    /// recv()=None → close 帧由泵末位发出——数据→close 保序，调用方无需再自证
    /// 「对端已收齐」（旧形态：close 超车丢弃写管道残余，收端 VERIFY 丢失）。
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        // 首拍同步关写侧（幂等；此后 poll_write 得 Closed=契约正确的终错形态）
        this.write_tx.close();
        let fut = this.shutdown.get_or_insert_with(|| {
            let shared = std::sync::Arc::clone(&this.shared);
            let ctrl = this.ctrl_tx.clone();
            let usage_reporter = this.usage_reporter.clone();
            let session_id = this.session_id.clone();
            let reporter_role = this.reporter_role;
            Box::pin(async move {
                shared.set_we_closed();
                let _ = ctrl.send(Ctrl::Close(1000)).await;
                let _ = tokio::time::timeout(CLOSE_DRAIN, shared.until_closed()).await;
                // 收尾上报（C-B/C-A）：close 交换终结后 writer 已停发（Ctrl::Close 即退场），
                // Shared.sent 正常路径已定值（与 drain 完成的两有界交错最多差一个在途
                // chunk——配额遥测通知语义可接受，M1 口径）——「会话字节确定后」时点，
                // 与 stats 同源（密文域 §3.4 口径）。
                // 通知语义：失败只记日志不影响连接收尾（:145 fail-closed 属服务端面；
                // 客户端重试 = plan 挂起项，触发 = 生产客户端接入批）。crate 零日志依赖
                // （G1），stderr 直记；G3：sid 只出前 8 hex。0 字节会话不上报——C-A 体域
                // 约束 bytes>0（服务端 400 `bytes must be positive`，relayusage.go 实文）。
                if let Some(reporter) = usage_reporter {
                    let sent = shared.sent_total();
                    if sent > 0
                        && let Err(e) = reporter.report(&session_id, reporter_role, sent) {
                            eprintln!(
                                "aerofold relay-usage report failed (sid {:.8} role {reporter_role} sent {sent}): {e}",
                                session_id
                            );
                        }
                }
                Ok(())
            })
        });
        fut.as_mut().poll(cx)
    }
}

impl TransportConn for RelayConn {
    fn stats(&self) -> ConnStats {
        ConnStats {
            bytes_in: self.shared.stats_in.load(Ordering::Relaxed),
            bytes_out: self.shared.stats_out.load(Ordering::Relaxed),
        }
    }
}

/// 控制帧写面（件③ KI-021 根治修法③）：引擎对终局控制帧（Hello/Done/Bitmap）的
/// `AsyncWrite` 旁路口——与 bulk 写面（`RelayConn` 的 poll_write→write_tx）物理分管道，
/// writer 任务 biased select 先排 cframe，使控制帧跳过 PIPE_CAP 级 bulk 积压。
/// 字段私有，由 conn 内管道克隆构造——PipeTx 内含 Arc 天然共享。
pub struct ControlWriter {
    tx: PipeTx<Vec<u8>>,
}

impl AsyncWrite for ControlWriter {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        // 与 RelayConn::poll_write 同形态：受理即 Ok(len)（异步投递语义，真实离站由
        // writer 任务驱动）；Full=cap16 瞬时满挂起；Closed=入队口已关的契约终错
        match self.tx.poll_send(buf.to_vec(), cx) {
            pipe::PollSend::Accepted => Poll::Ready(Ok(buf.len())),
            pipe::PollSend::Full(_) => Poll::Pending,
            pipe::PollSend::Closed(_) => Poll::Ready(Err(io::Error::new(
                ErrorKind::BrokenPipe,
                "relay control writer closed",
            ))),
        }
    }

    /// 受理即返回（与 RelayConn::poll_flush 同语义）
    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    /// 关管道入队口（既有队列仍由 writer 排空后 EOF；不触碰连接本体——ctrl 面关闭
    /// 不终结连接）
    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.get_mut().tx.close();
        Poll::Ready(Ok(()))
    }
}

/// 建立后装配任务组（connect.rs 调用；ws 已升级、Noise 已入传输态）。
/// `session_id`/`role` 由调用方自 ticket 解出（收尾上报实参，见 poll_shutdown）。
pub(crate) fn spawn_tasks(
    ws: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    noise: Arc<Mutex<snow::TransportState>>,
    shared: Arc<Shared>,
    params: Params,
    session_id: String,
    role: Role,
) -> RelayConn {
    let (read_tx, read_rx) = pipe::pipe(PIPE_CAP);
    let (write_tx, write_rx) = pipe::pipe(PIPE_CAP);
    let (ctrl_tx, ctrl_rx) = pipe::pipe::<Ctrl>(8);
    // 容量 16：终局控制帧每会话个位数，16 > 并发文件级 Done/Bitmap 突发（PIPE_CAP=128 先例同族）
    let (cframe_tx, cframe_rx) = pipe::pipe::<Vec<u8>>(16);
    let (sink, stream) = ws.split(); // A.2⑤：读/写分别在两个任务（官方模式）

    // reporter/sid/role 留在 conn（poll_shutdown 收尾消费），任务组不感知上报面
    let usage_reporter = params.usage_reporter.clone();

    // noise 是 Arc：读写两任务共享同一传输态（snow 0.10 无公开 split——消息级锁，
    // 收/发 nonce 各向独立自增，锁竞争仅每消息一次微秒级）
    tokio::spawn(reader_task(
        stream,
        Arc::clone(&noise),
        Arc::clone(&shared),
        read_tx,
    ));
    // Params 非 Copy（C-B usage_reporter 字段）：两任务各持一份 Clone
    tokio::spawn(writer_task(
        sink,
        noise,
        Arc::clone(&shared),
        write_rx,
        ctrl_rx,
        cframe_rx,
        params.clone(),
    ));
    tokio::spawn(watchdog_task(Arc::clone(&shared), params));

    RelayConn::new(
        shared,
        read_rx,
        write_tx,
        ctrl_tx,
        Some(cframe_tx),
        usage_reporter,
        session_id,
        role.as_str(),
    )
}

async fn reader_task(
    mut stream: WsStreamHalf,
    noise: Arc<Mutex<snow::TransportState>>,
    shared: Arc<Shared>,
    read_tx: PipeTx<Vec<u8>>,
) {
    let mut abort_rx = shared.abort_rx_clone();
    let mut decrypt_buf = vec![0u8; 65535];
    // peer_close_seen：收到过对端 Close 帧（干净关判定用；此后 ConnectionClosed 属正常终结）
    let mut peer_close_seen = false;

    'outer: loop {
        // 读是 cancel-safe（A.2④ 文档化承诺）——select! 中断读不丢帧、不错位
        tokio::select! {
            biased;
            _ = abort_rx.changed() => break 'outer,
            msg = stream.next() => match msg {
                Some(Ok(Message::Binary(b))) => {
                    if b.len() == CREDIT_FRAME_LEN {
                        // G5：恰 8 字节 ⇔ CREDIT。入账但**不**计 stats、**不**喂看门狗（R2-RB13）
                        match decode_credit(&b) {
                            Ok(credit) => shared.grant(credit),
                            Err(e) => {
                                shared.set_error(TransportError::Io(io::Error::other(
                                    format!("bad credit frame: {e}"),
                                )));
                                shared.abort();
                                break 'outer;
                            }
                        }
                        continue;
                    }
                    // 数据消息：传输态解密（Noise nonce 依 WS 到达序自增——中继保序转发）
                    let plain_len = {
                        let mut st = noise.lock().unwrap();
                        st.read_message(&b, &mut decrypt_buf)
                    };
                    match plain_len {
                        Ok(len) => {
                            // ConnStats 口径：WS 数据消息字节（密文域，含 tag——§3.4 同口径）
                            shared.record_inbound_data(b.len() as u64);
                            if read_tx.send(decrypt_buf[..len].to_vec()).await.is_err() {
                                break 'outer; // 调用方已丢弃连接
                            }
                        }
                        Err(e) => {
                            // 解密失败 = 密文失步/篡改：硬失败（R5 姿态，无降级）
                            shared.set_error(TransportError::Io(io::Error::other(
                                format!("noise decrypt failed: {e}"),
                            )));
                            shared.abort();
                            break 'outer;
                        }
                    }
                }
                Some(Ok(Message::Text(_))) => {
                    // G3：带内唯一消息 = CREDIT；数据面只应出现 BINARY——TEXT 即协议破坏
                    shared.set_error(TransportError::Io(io::Error::other(
                        "text message on relay data plane",
                    )));
                    shared.abort();
                    break 'outer;
                }
                // ping 自动入队 pong（A.2⑥），由写侧 1s tick flush 发出；读循环不内联 ping
                // Frame(_) 仅写侧构造路径出现（message.rs 文档），读侧防穷尽兜底忽略
                Some(Ok(Message::Ping(_)))
                | Some(Ok(Message::Pong(_)))
                | Some(Ok(Message::Frame(_))) => {}
                Some(Ok(Message::Close(cf))) => {
                    peer_close_seen = true;
                    let code = cf.as_ref().map(|f| u16::from(f.code));
                    match code {
                        // §3.3：client→relay 仅 1000/1001；服务端干净关 = EOF 语义（不设终错）
                        None | Some(1000) | Some(1001) => {}
                        Some(c) => match CloseCode::try_from(c) {
                            Ok(cc) => shared.set_error(TransportError::Closed(cc)),
                            Err(_) => shared.set_error(TransportError::Io(io::Error::other(
                                format!("unregistered close code {c}"),
                            ))),
                        },
                    }
                    // 对端发起的 close：tungstenite do_close 已自动入队回执（A.2③），
                    // 由写侧 1s tick flush 驱动发出；client 角色须等 server 关 TCP——
                    // drain 封顶 CLOSE_DRAIN（A③ 自加超时防永久挂起）
                    let _ = tokio::time::timeout(CLOSE_DRAIN, async {
                        while let Some(m) = stream.next().await {
                            if m.is_err() {
                                break;
                            }
                        }
                    })
                    .await;
                    break 'outer;
                }
                // close 交换完成（我方 close 后对端关 TCP）/ socket 已关：正常终结，
                // 干净与否由 peer_close_seen/we_closed 在循环外兜底判定
                Some(Err(WsError::ConnectionClosed)) | Some(Err(WsError::AlreadyClosed)) => {
                    break 'outer
                }
                Some(Err(e)) => {
                    // 含 tungstenite Capacity（>4MiB 消息——A.2①「超限不自动关，调用方处置」
                    // 的处置点：读侧终结连接，io 错误上浮）
                    shared.set_error(TransportError::Io(io::Error::other(format!(
                        "ws read: {e}"
                    ))));
                    shared.abort();
                    break 'outer;
                }
                None => break 'outer, // 底层 TCP EOF（无 close 帧）
            }
        }
    }

    // 终态兜底：非干净关、非我方 close、无显式错误、非看门狗自杀 → 异常断（Io）
    if !peer_close_seen && !shared.we_closed() && !shared.has_error() && !shared.is_aborted() {
        shared.set_error(TransportError::Io(io::Error::new(
            ErrorKind::UnexpectedEof,
            "connection closed without close frame",
        )));
        shared.abort();
    }
    drop(read_tx); // EOF 语义：poll_recv → None
    shared.notify_closed();
}

async fn writer_task(
    mut sink: WsSink,
    noise: Arc<Mutex<snow::TransportState>>,
    shared: Arc<Shared>,
    write_rx: PipeRx<Vec<u8>>,
    ctrl_rx: PipeRx<Ctrl>,
    cframe_rx: PipeRx<Vec<u8>>,
    params: Params,
) {
    let mut abort_rx = shared.abort_rx_clone();
    let mut flush_tick = tokio::time::interval(KEEPALIVE_FLUSH_TICK);
    flush_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    flush_tick.tick().await; // 消费立即触发的首 tick
    // cframe 熔断闩：ctrl 面入队口关闭后本臂永久退出选择（见下方臂注释）
    let mut cframe_closed = false;

    'outer: loop {
        if shared.is_aborted() {
            break 'outer;
        }
        tokio::select! {
            biased;
            _ = abort_rx.changed() => break 'outer,
            ctrl = ctrl_rx.recv() => match ctrl {
                Some(Ctrl::Close(code)) => {
                    // 排干写管道残余后再发 close（poll_shutdown 已关入队口 → 排空后
                    // recv()=None）：数据→close 保序（收端 VERIFY 丢失形态的根治点）。
                    // 发送失败=出口已断，残余无从投递，按既有失败纪律终错退场。
                    while let Some(chunk) = write_rx.recv().await {
                        send_chunk(&mut sink, &noise, &shared, chunk, &params).await;
                        if shared.has_error() {
                            break 'outer;
                        }
                    }
                    // close 仅入队+flush（A.2③）；回执/终结由读侧 drain 驱动
                    shared.set_we_closed();
                    let frame = WsCloseFrame { code: WsCloseCode::from(code), reason: "".into() };
                    let _ = sink.send(Message::Close(Some(frame))).await;
                    let _ = sink.flush().await;
                    break 'outer;
                }
                None => break 'outer,
            },
            // 跳队安全性前提：引擎侧 Done(file N) 仅在 file N 全部分片已确认
            // （aerofold-send maybe_complete_file C-7/C-8）后发出，故其后排队的 bulk
            // 必属其他文件；recv 侧 per-file 终局处理互不依赖（session.rs 方向/时序外
            // 帧注记）。若未来引擎放宽此不变量，本优先通道必须同步收紧。
            //
            // 熔断即结构保证（A/B 审查 Important 1 根治）：pipe 的 tx_open 为单向闩且
            // 无引用计数——ControlWriter 在连接存活期 drop/shutdown 即永久关共享管道，
            // cframe_rx.recv() 此后常时 Ready(None)；裸 continue 会忙旋并经 biased 序
            // 饿死 write_rx/flush_tick。首见 None 置闩后本臂 future 永久 Pending：
            // 「忽略该面、不终结连接」语义不变，但臂不再 Ready，biased 序自动让位。
            chunk = async {
                if cframe_closed {
                    std::future::pending::<Option<Vec<u8>>>().await
                } else {
                    cframe_rx.recv().await
                }
            } => match chunk {
                Some(chunk) => {
                    // 臂体与 bulk 臂同体（send_chunk 单源，plan-reviewer P3 收拢纪律）
                    send_chunk(&mut sink, &noise, &shared, chunk, &params).await;
                    if shared.has_error() {
                        break 'outer;
                    }
                }
                // ctrl 面 Option 语义：None=控制面入队口关闭（ControlWriter shutdown/drop），
                // 仅忽略该面、不终结连接——与 write_rx None→break（数据面 EOF=连接终结）
                // 刻意不同。熔断后本臂不可二次进入 None（结构不可能，非约定）；入队口
                // 存续纪律归消费方：ControlWriter 须持会话全生命周期（T2b 装配纪律）。
                None => {
                    cframe_closed = true;
                    continue;
                }
            },
            chunk = write_rx.recv() => match chunk {
                Some(chunk) => {
                    send_chunk(&mut sink, &noise, &shared, chunk, &params).await;
                    if shared.has_error() {
                        break 'outer;
                    }
                }
                None => break 'outer,
            },
            _ = flush_tick.tick() => {
                // 空闲期 flush：驱动自动 pong / close 回执离站（A.2⑥；服务端 30s
                // 入站断流判死口径下，静默连接也必须让 pong 出门）
                let _ = sink.flush().await;
            }
        }
    }
    shared.notify_closed();
}

/// 单 chunk 发送（MAX_NOISE_SEGMENT 分段逐段 send_segment）；失败=本地先拒
/// （R5/R2 前置防线）：终错 + 自杀，绝不把超授予字节发上线——错误经 shared 单槽
/// 浮现，调用方以 has_error() 判定退场。Ctrl::Close 排干臂与常规写臂共用
/// （plan-reviewer P3 收拢，防双份漂移）。
async fn send_chunk(
    sink: &mut WsSink,
    noise: &Arc<Mutex<snow::TransportState>>,
    shared: &Arc<Shared>,
    chunk: Vec<u8>,
    params: &Params,
) {
    for seg in chunk.chunks(MAX_NOISE_SEGMENT) {
        if let Err(e) = send_segment(sink, noise, shared, seg, params).await {
            shared.set_error(e);
            shared.abort();
            return;
        }
    }
}

/// 单段发送：加密 → 信用等待（上界 credit_wait，超时 = 本地先拒 Credit）→ WS 发送 → 记账。
/// 信用域 = 密文字节（服务端按 WS 数据消息字节扣信用——§3.4；按明文记账必 4000）。
/// params 借用：writer 循环逐段调用，Params 非 Copy 后不再按值复制（T4 编译器指路处置）。
async fn send_segment(
    sink: &mut WsSink,
    noise: &Arc<Mutex<snow::TransportState>>,
    shared: &Arc<Shared>,
    segment: &[u8],
    params: &Params,
) -> Result<(), TransportError> {
    let mut cipher = vec![0u8; segment.len() + 16];
    let n = {
        let mut st = noise.lock().unwrap();
        st.write_message(segment, &mut cipher)
    }
    .map_err(|e| TransportError::Io(io::Error::other(format!("noise encrypt failed: {e}"))))?;
    cipher.truncate(n);
    let need = n as u64;

    let deadline = tokio::time::Instant::now() + params.credit_wait;
    loop {
        if shared.credit_available(need) {
            break;
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(TransportError::Credit);
        }
        // watch 状态式等待：授予落账在 check 前后都不丢（changed() 见最新值）
        let mut credit_rx = shared.credit_rx_clone();
        tokio::select! {
            _ = credit_rx.changed() => {}
            _ = tokio::time::sleep_until(deadline) => return Err(TransportError::Credit),
        }
    }

    sink.send(Message::binary(cipher))
        .await
        .map_err(|e| TransportError::Io(io::Error::other(format!("ws send: {e}"))))?;
    shared.record_sent(need);
    Ok(())
}

async fn watchdog_task(shared: std::sync::Arc<Shared>, params: Params) {
    let mut abort_rx = shared.abort_rx_clone();
    let mut tick = tokio::time::interval(params.watchdog_tick);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    tick.tick().await;
    loop {
        tokio::select! {
            biased;
            _ = abort_rx.changed() => return,
            _ = tick.tick() => {}
        }
        // R1-RA16/R2：空池饿死兜底——credit 耗尽且 ≥idle 无「数据」入站 → 主动断开重挂
        let credit_left = shared.credit_total().saturating_sub(shared.sent_total());
        let idle = shared.idle_duration();
        if credit_left == 0 && idle >= params.watchdog_idle {
            // 契约变体无载荷（§3.9）；量化细节仅此处注释留痕：idle 实测值不外泄
            shared.set_error(TransportError::Timeout);
            shared.abort();
            return;
        }
    }
}
