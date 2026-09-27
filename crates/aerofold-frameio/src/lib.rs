//! 帧信封异步 I/O 助手（契约 C-1 的流读写面）。
//!
//! **U-R-01 收编自 aerofold-send（2026-09-26），双 crate 共用（U-C-02 TODO 触发）**：
//! send/recv 两引擎同吃本 crate 的帧读写面；收编时做错误型重构——原 read_frame/FrameReader
//! 返 `SendError`（frameio 禁依赖 send，逐字平移编译不可能），改返本 crate 自有
//! [`FrameError`]（`Io`/`Protocol(TransferError)`），会话层静态串映射归各引擎（send 侧落
//! aerofold-send error.rs 的 `From<FrameError>`）。
//! EOF 判定口径：帧头前 0 字节干净收尾 = 会话正常终结（`Ok(None)`）；头/body 中途断 =
//! `FrameError::Io(UnexpectedEof)`——两义必须分开，前者是对端合法收尾，后者是线被掐断。

use std::io;

use aerofold_wire::transfer::{self, FrameType, TransferError};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// 帧信封 I/O 错误集（U-R-01 收编重构新设；send 侧 SendError 经 From 集中映射）。
/// 不派生 PartialEq：`Io` 内嵌的 `std::io::Error` 无 PartialEq——测试断言用 `matches!`。
#[derive(Debug)]
pub enum FrameError {
    /// 流 I/O 错（含头/body 中途断的 UnexpectedEof）。
    Io(io::Error),
    /// 帧层协议违例，携带类型化 codec 错（TransferError 透传不吞，新增变体编译期兜底）。
    Protocol(TransferError),
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Display 委托源错：本层只透传一字面（上下文归会话层映射后补充）
        match self {
            FrameError::Io(e) => e.fmt(f),
            FrameError::Protocol(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for FrameError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        // 两变体皆透传源错：Display 只一行，定位细节靠 source 链
        match self {
            FrameError::Io(e) => Some(e),
            FrameError::Protocol(e) => Some(e),
        }
    }
}

impl From<io::Error> for FrameError {
    fn from(e: io::Error) -> Self {
        FrameError::Io(e)
    }
}

/// 信封头长（C-1：`[len:u32 BE][type:u8]` 恰 5 字节）。
const HEADER_LEN: usize = 5;

/// 写一帧：encode_frame + write_all + flush。
/// encode 失败属协议面（收编重构：原折成 InvalidInput io 错，现直接携带类型化
/// TransferError——错误分类更准，行为等价仍为 Err 不吞）。
pub async fn write_frame<W: AsyncWrite + Unpin>(
    w: &mut W,
    frame_type: FrameType,
    payload: &[u8],
) -> Result<(), FrameError> {
    let frame = transfer::encode_frame(frame_type, payload).map_err(FrameError::Protocol)?;
    w.write_all(&frame).await?;
    w.flush().await?;
    Ok(())
}

/// 读一帧：5 字节头 + len−1 body。
///
/// `buf` = 调用方跨帧复用的载荷暂存：调用后内容恰为本帧 payload（len−1 字节），可与返回值
/// 互为借用解码面（读环每帧复用同一 buf 免反复扩容）；返回 Vec 为载荷所有权副本。
/// EOF 于头前 = `Ok(None)`；头/body 中途 EOF = `FrameError::Io(UnexpectedEof)`（read_exact
/// 语义）；len=0 / len>MAX_FRAME_LEN / 表外 type = `FrameError::Protocol` 类型化变体
/// （收编重构：原为 send 侧 Protocol 静态串，现携带 TransferError 原始变体）。
pub async fn read_frame<R: AsyncRead + Unpin>(
    r: &mut R,
    buf: &mut Vec<u8>,
) -> Result<Option<(FrameType, Vec<u8>)>, FrameError> {
    let mut header = [0u8; HEADER_LEN];
    // 首字节独立读以分叉 EOF 两义：整头 read_exact 无法区分「头前干净收尾」与「头中途断」
    let first = r.read(&mut header[..1]).await?;
    if first == 0 {
        return Ok(None);
    }
    r.read_exact(&mut header[1..]).await?;
    let (len, frame_type) = transfer::decode_frame_header(&header).map_err(FrameError::Protocol)?;
    let body_len = (len - 1) as usize;
    buf.clear();
    buf.resize(body_len, 0);
    r.read_exact(&mut buf[..]).await?;
    Ok(Some((frame_type, buf.clone())))
}

/// 帧读取状态机（取消安全读面）：半截帧进度驻本体——单任务 select! 每轮重建的
/// [`FrameReader::next_frame`] fut 被其他臂抢先取消时，已消费字节安全留存于内部缓冲，
/// 下次调用自断点续读。与 [`read_frame`] 的分工：read_frame 不可取消（多段 await 被丢
/// 即丢字节撕裂帧界），供对账段 await 直驱；next_frame 供推送环 select 臂。
/// EOF 口径与 read_frame 一致：帧头前干净收尾 = `Ok(None)`；头/body 中途断 = UnexpectedEof。
pub struct FrameReader<R> {
    r: R,
    hdr: [u8; HEADER_LEN],
    hdr_pos: usize,
    body: Vec<u8>,
    body_pos: usize,
    header: Option<FrameType>,
}

impl<R: AsyncRead + Unpin> FrameReader<R> {
    pub fn new(r: R) -> Self {
        FrameReader {
            r,
            hdr: [0u8; HEADER_LEN],
            hdr_pos: 0,
            body: Vec::new(),
            body_pos: 0,
            header: None,
        }
    }

    /// 读下一完整帧；中途任意 await 点被取消均安全（进度在 self，重入即续）。
    pub async fn next_frame(&mut self) -> Result<Option<(FrameType, Vec<u8>)>, FrameError> {
        if self.header.is_none() {
            while self.hdr_pos < HEADER_LEN {
                let n = self.r.read(&mut self.hdr[self.hdr_pos..]).await?;
                if n == 0 {
                    // 头前干净收尾 = 对端合法收尾；头中途断 = 线被掐断（两义分叉）
                    return if self.hdr_pos == 0 {
                        Ok(None)
                    } else {
                        Err(std::io::Error::new(
                            std::io::ErrorKind::UnexpectedEof,
                            "frame header truncated",
                        )
                        .into())
                    };
                }
                self.hdr_pos += n;
            }
            let (len, frame_type) =
                transfer::decode_frame_header(&self.hdr).map_err(FrameError::Protocol)?;
            self.header = Some(frame_type);
            self.body = vec![0u8; (len - 1) as usize];
            self.body_pos = 0;
        }
        while self.body_pos < self.body.len() {
            let n = self.r.read(&mut self.body[self.body_pos..]).await?;
            if n == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "frame body truncated",
                )
                .into());
            }
            self.body_pos += n;
        }
        let frame_type = self.header.take().expect("header parsed before body");
        self.hdr_pos = 0;
        Ok(Some((frame_type, std::mem::take(&mut self.body))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aerofold_wire::transfer::MAX_FRAME_LEN;
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
    use tokio::io::{duplex, ReadBuf};

    const CHUNK_PAYLOAD: &[u8] = b"payload-bytes";

    /// round-trip：duplex 两半 write→read 逐字节复原（type + payload），且暂存 buf 与返回载荷恒等。
    #[tokio::test]
    async fn write_read_round_trip() {
        let (mut a, mut b) = duplex(64 * 1024);
        write_frame(&mut a, FrameType::Chunk, CHUNK_PAYLOAD)
            .await
            .unwrap();
        let mut buf = Vec::new();
        let (t, payload) = read_frame(&mut b, &mut buf).await.unwrap().unwrap();
        assert_eq!(t, FrameType::Chunk);
        assert_eq!(payload, CHUNK_PAYLOAD);
        assert_eq!(buf, CHUNK_PAYLOAD, "buf must hold the same payload");
        // 空 payload 控制帧（C-1：len=1 最小合法帧）也复原
        write_frame(&mut a, FrameType::Done, b"").await.unwrap();
        let (t, payload) = read_frame(&mut b, &mut buf).await.unwrap().unwrap();
        assert_eq!(t, FrameType::Done);
        assert!(payload.is_empty());
    }

    /// 头前干净收尾 = Ok(None)（对端合法收尾，非错误）。
    #[tokio::test]
    async fn eof_before_header_returns_none() {
        let (mut a, mut b) = duplex(64);
        drop(a.write_all(b"").await);
        drop(a);
        let mut buf = Vec::new();
        assert!(matches!(read_frame(&mut b, &mut buf).await, Ok(None)));
    }

    /// 头中途断（3/5 字节）= Io UnexpectedEof。
    // 断言语义等价改写（U-R-01）：原 SendError::Io(e) → FrameError::Io(e)，变体形状与
    // ErrorKind 判定不变，仅错误宿主换 crate 自有型。
    #[tokio::test]
    async fn truncated_header_is_io_unexpected_eof() {
        let (mut a, mut b) = duplex(64);
        a.write_all(&[0x00, 0x00, 0x05]).await.unwrap();
        drop(a);
        let mut buf = Vec::new();
        match read_frame(&mut b, &mut buf).await {
            Err(FrameError::Io(e)) => {
                assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof);
            }
            other => panic!("want Io(UnexpectedEof), got {other:?}"),
        }
    }

    /// body 中途断 = Io UnexpectedEof（头合法声明 4 字节 body，只到 2 字节即收尾）。
    // 断言语义等价改写（U-R-01）：SendError::Io(e) → FrameError::Io(e)，同上。
    #[tokio::test]
    async fn truncated_body_is_io_unexpected_eof() {
        let (mut a, mut b) = duplex(64);
        // len=5（type + 4B body）、type=Hello
        a.write_all(&[0x00, 0x00, 0x00, 0x05, 0x01, 0xaa, 0xbb])
            .await
            .unwrap();
        drop(a);
        let mut buf = Vec::new();
        match read_frame(&mut b, &mut buf).await {
            Err(FrameError::Io(e)) => {
                assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof);
            }
            other => panic!("want Io(UnexpectedEof), got {other:?}"),
        }
    }

    /// len=0 → Protocol(LenZero)（C-1 下界；头 5 字节即判，body 不读）。
    // 断言语义等价改写（U-R-01）：原 SendError::Protocol("len=0") 静态串 →
    // FrameError::Protocol(TransferError::LenZero) 类型化变体；"len=0" 串即 LenZero 的
    // send 侧映射（见 error.rs codec_err），两侧同源 C-1 语义。
    #[tokio::test]
    async fn len_zero_is_protocol_len_zero() {
        let (mut a, mut b) = duplex(64);
        a.write_all(&[0x00, 0x00, 0x00, 0x00, 0x01]).await.unwrap();
        let mut buf = Vec::new();
        assert!(matches!(
            read_frame(&mut b, &mut buf).await,
            Err(FrameError::Protocol(TransferError::LenZero))
        ));
    }

    /// len = MAX+1 → Protocol(FrameTooLarge)（C-1 上界恰等合法/+1 拒的读侧形态）。
    // 断言语义等价改写（U-R-01）：原 SendError::Protocol("frame too large") 静态串 →
    // FrameError::Protocol(TransferError::FrameTooLarge { .. })；"frame too large" 串即
    // FrameTooLarge 的 send 侧映射（error.rs codec_err），越界值语义由 len 字段承载。
    #[tokio::test]
    async fn len_over_max_is_protocol_too_large() {
        let (mut a, mut b) = duplex(64);
        let over = MAX_FRAME_LEN + 1; // 0x0201_0001
        a.write_all(&over.to_be_bytes()).await.unwrap();
        a.write_all(&[0x01]).await.unwrap();
        let mut buf = Vec::new();
        assert!(matches!(
            read_frame(&mut b, &mut buf).await,
            Err(FrameError::Protocol(TransferError::FrameTooLarge { .. }))
        ));
    }

    /// 慢读者：每次 poll 恰吐 1 字节（逼出状态机跨多次 await 的半截重组路径）。
    struct SlowReader {
        bytes: Vec<u8>,
        pos: usize,
    }

    impl AsyncRead for SlowReader {
        fn poll_read(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            let this = self.get_mut();
            if this.pos >= this.bytes.len() {
                return Poll::Ready(Ok(()));
            }
            let n = 1.min(buf.remaining());
            buf.put_slice(&this.bytes[this.pos..this.pos + n]);
            this.pos += n;
            Poll::Ready(Ok(()))
        }
    }

    /// 逐字节喂入：FrameReader 半截头/半截 body 断点重组出完整帧；帧后 EOF = Ok(None)。
    #[tokio::test]
    async fn frame_reader_reassembles_across_one_byte_reads() {
        let frame = transfer::encode_frame(FrameType::Chunk, CHUNK_PAYLOAD).unwrap();
        let mut r = FrameReader::new(SlowReader {
            bytes: frame,
            pos: 0,
        });
        let (t, payload) = r.next_frame().await.unwrap().unwrap();
        assert_eq!(t, FrameType::Chunk);
        assert_eq!(payload, CHUNK_PAYLOAD);
        assert!(matches!(r.next_frame().await, Ok(None)), "clean EOF");
    }

    /// 取消安全（select! 依赖面）：next_frame 消费 2 字节头后被取消，进度必须驻
    /// 状态机——重入自断点续读，同帧完整复原而非撕裂。
    #[tokio::test]
    async fn next_frame_survives_cancelled_poll() {
        // 手动 poll 用无操作 waker（零依赖手写，wake 不重排）
        fn noop_waker() -> Waker {
            fn raw() -> RawWaker {
                fn clone(_: *const ()) -> RawWaker {
                    raw()
                }
                static VT: RawWakerVTable = RawWakerVTable::new(clone, |_| {}, |_| {}, |_| {});
                RawWaker::new(std::ptr::null(), &VT)
            }
            unsafe { Waker::from_raw(raw()) }
        }
        let (mut a, b) = duplex(64);
        let mut reader = FrameReader::new(b);
        let frame = transfer::encode_frame(FrameType::Chunk, CHUNK_PAYLOAD).unwrap();
        a.write_all(&frame[..2]).await.unwrap();
        {
            let mut fut = Box::pin(reader.next_frame());
            let waker = noop_waker();
            let mut cx = Context::from_waker(&waker);
            assert!(
                matches!(fut.as_mut().poll(&mut cx), Poll::Pending),
                "half header must not complete"
            );
        } // fut 在此被取消
        a.write_all(&frame[2..]).await.unwrap();
        let (t, payload) = reader.next_frame().await.unwrap().unwrap();
        assert_eq!(t, FrameType::Chunk);
        assert_eq!(payload, CHUNK_PAYLOAD, "resumed read must yield same frame");
    }

    /// FrameReader EOF 双义与 read_frame 同口径：头前干净收尾 = Ok(None)；头/body 中途断 =
    /// Io(UnexpectedEof)。
    // 断言语义等价改写（U-R-01）：SendError::Io(e) → FrameError::Io(e)，ErrorKind 判定不变。
    #[tokio::test]
    async fn frame_reader_eof_semantics_match_read_frame() {
        // 头前干净收尾
        let (a, b) = duplex(8);
        drop(a);
        let mut r = FrameReader::new(b);
        assert!(matches!(r.next_frame().await, Ok(None)));
        // 头中途断
        let (mut a, b) = duplex(8);
        a.write_all(&[0x00, 0x00]).await.unwrap();
        drop(a);
        let mut r = FrameReader::new(b);
        let err = r.next_frame().await.unwrap_err();
        assert!(matches!(err, FrameError::Io(e) if e.kind() == io::ErrorKind::UnexpectedEof));
        // body 中途断（len=10 声明 9B body，只到 1B 即收尾）
        let (mut a, b) = duplex(8);
        a.write_all(&[0x00, 0x00, 0x00, 0x0A, 0x03, 0x01])
            .await
            .unwrap();
        drop(a);
        let mut r = FrameReader::new(b);
        let err = r.next_frame().await.unwrap_err();
        assert!(matches!(err, FrameError::Io(e) if e.kind() == io::ErrorKind::UnexpectedEof));
    }
}
