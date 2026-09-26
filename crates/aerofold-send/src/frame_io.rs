//! 帧信封异步 I/O 助手（契约 C-1 的流读写面）。
//!
//! C-13 边界：本版驻 aerofold-send，aerofold-recv 收编时提取共用（挂起项，禁现在抽 crate）。
//! EOF 判定口径：帧头前 0 字节干净收尾 = 会话正常终结（`Ok(None)`）；头/body 中途断 =
//! `SendError::Io(UnexpectedEof)`——两义必须分开，前者是对端合法收尾，后者是线被掐断。

use std::io;

use aerofold_wire::transfer::{self, FrameType, TransferError};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::error::SendError;

/// 信封头长（C-1：`[len:u32 BE][type:u8]` 恰 5 字节）。
const HEADER_LEN: usize = 5;

/// 写一帧（plan T6 逐字签名）：encode_frame + write_all + flush。
/// encode 失败属编程错误面（len 上界由调用方载荷决定），折成 `InvalidInput` io 错上抛。
pub async fn write_frame<W: AsyncWrite + Unpin>(
    w: &mut W,
    frame_type: FrameType,
    payload: &[u8],
) -> io::Result<()> {
    let frame = transfer::encode_frame(frame_type, payload)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.to_string()))?;
    w.write_all(&frame).await?;
    w.flush().await
}

/// 读一帧（plan T6 逐字签名）：5 字节头 + len−1 body。
///
/// `buf` = 调用方跨帧复用的载荷暂存：调用后内容恰为本帧 payload（len−1 字节），可与返回值
/// 互为借用解码面（T7 读环每帧复用同一 buf 免反复扩容）；返回 Vec 为载荷所有权副本。
/// EOF 于头前 = `Ok(None)`；头/body 中途 EOF = `SendError::Io(UnexpectedEof)`（read_exact 语义）；
/// len=0 / len>MAX_FRAME_LEN / 表外 type = `SendError::Protocol` 静态串（SendError 无
/// LenZero 变体，C-1 双下上界映射进 Protocol，串值钉死 `len=0` / `frame too large`）。
pub async fn read_frame<R: AsyncRead + Unpin>(
    r: &mut R,
    buf: &mut Vec<u8>,
) -> Result<Option<(FrameType, Vec<u8>)>, SendError> {
    let mut header = [0u8; HEADER_LEN];
    // 首字节独立读以分叉 EOF 两义：整头 read_exact 无法区分「头前干净收尾」与「头中途断」
    let first = r.read(&mut header[..1]).await?;
    if first == 0 {
        return Ok(None);
    }
    r.read_exact(&mut header[1..]).await?;
    let (len, frame_type) = transfer::decode_frame_header(&header).map_err(header_codec_err)?;
    let body_len = (len - 1) as usize;
    buf.clear();
    buf.resize(body_len, 0);
    r.read_exact(&mut buf[..]).await?;
    Ok(Some((frame_type, buf.clone())))
}

/// 帧头解码错的引擎层映射：C-1 两界按 coordinator 钉死串直译，其余落总映射。
fn header_codec_err(e: TransferError) -> SendError {
    match &e {
        // SendError 无 LenZero 变体（C-11），len=0 / len>MAX 一律 Protocol 静态串
        TransferError::LenZero => SendError::Protocol("len=0"),
        TransferError::FrameTooLarge { .. } => SendError::Protocol("frame too large"),
        _ => codec_err(&e),
    }
}

/// codec 层 `TransferError` → 会话层 `Protocol` 静态串（穷尽总映射；codec 错透传不吞，
/// 新增变体由 match 穷尽性在编译期兜底）。
pub(crate) fn codec_err(e: &TransferError) -> SendError {
    let why: &'static str = match e {
        TransferError::FrameTooLarge { .. } => "frame too large",
        TransferError::LenZero => "len=0",
        TransferError::UnknownType(_) => "unknown frame type",
        TransferError::BadVersion(_) => "bad version",
        TransferError::Json(_) => "control frame json error",
        TransferError::BadChunkHeader => "bad chunk header",
        TransferError::BadManifest(_) => "bad manifest",
        TransferError::IndexOutOfRange => "index out of range",
        TransferError::DuplicateIndex => "duplicate bitmap index",
        TransferError::MissingField(_) => "missing field",
    };
    SendError::Protocol(why)
}

/// 帧读取状态机（T7 取消安全读面）：半截帧进度驻本体——单任务 select! 每轮重建的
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
    pub async fn next_frame(&mut self) -> Result<Option<(FrameType, Vec<u8>)>, SendError> {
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
                transfer::decode_frame_header(&self.hdr).map_err(header_codec_err)?;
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
    #[tokio::test]
    async fn truncated_header_is_io_unexpected_eof() {
        let (mut a, mut b) = duplex(64);
        a.write_all(&[0x00, 0x00, 0x05]).await.unwrap();
        drop(a);
        let mut buf = Vec::new();
        match read_frame(&mut b, &mut buf).await {
            Err(SendError::Io(e)) => {
                assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof);
            }
            other => panic!("want Io(UnexpectedEof), got {other:?}"),
        }
    }

    /// body 中途断 = Io UnexpectedEof（头合法声明 4 字节 body，只到 2 字节即收尾）。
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
            Err(SendError::Io(e)) => {
                assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof);
            }
            other => panic!("want Io(UnexpectedEof), got {other:?}"),
        }
    }

    /// len=0 → Protocol("len=0")（C-1 下界；头 5 字节即判，body 不读）。
    #[tokio::test]
    async fn len_zero_is_protocol_len_zero() {
        let (mut a, mut b) = duplex(64);
        a.write_all(&[0x00, 0x00, 0x00, 0x00, 0x01]).await.unwrap();
        let mut buf = Vec::new();
        assert!(matches!(
            read_frame(&mut b, &mut buf).await,
            Err(SendError::Protocol("len=0"))
        ));
    }

    /// len = MAX+1 → Protocol("frame too large")（C-1 上界恰等合法/+1 拒的读侧形态）。
    #[tokio::test]
    async fn len_over_max_is_protocol_too_large() {
        let (mut a, mut b) = duplex(64);
        let over = MAX_FRAME_LEN + 1; // 0x0201_0001
        a.write_all(&over.to_be_bytes()).await.unwrap();
        a.write_all(&[0x01]).await.unwrap();
        let mut buf = Vec::new();
        assert!(matches!(
            read_frame(&mut b, &mut buf).await,
            Err(SendError::Protocol("frame too large"))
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

    /// 取消安全（T7 select! 依赖面）：next_frame 消费 2 字节头后被取消，进度必须驻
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
        assert!(matches!(err, SendError::Io(e) if e.kind() == io::ErrorKind::UnexpectedEof));
        // body 中途断（len=10 声明 9B body，只到 1B 即收尾）
        let (mut a, b) = duplex(8);
        a.write_all(&[0x00, 0x00, 0x00, 0x0A, 0x03, 0x01])
            .await
            .unwrap();
        drop(a);
        let mut r = FrameReader::new(b);
        let err = r.next_frame().await.unwrap_err();
        assert!(matches!(err, SendError::Io(e) if e.kind() == io::ErrorKind::UnexpectedEof));
    }
}
