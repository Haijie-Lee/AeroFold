//! run_recv 接收引擎（plan §4 C-5）。
//!
//! T3 交付**对账段**：读 HELLO → 恢复态判定表 → 每文件恰一帧 BITMAP（C-5 时序，含
//! 空位图）→ SessionStarted 事件。CHUNK/ACK 批/DONE/VERIFY 重收环 = T4 接管。
//! 帧读写全经 `aerofold_frameio`（GC-B2：本 crate 零自有编解码，transfer 编解码全经
//! `aerofold_wire`）；对账段用 [`read_frame`] await 直驱——frameio 分工钉定：read_frame
//! 供对账段（不可取消、无 select 臂），FrameReader 取消安全状态机供 T4 推送环 select 臂。
//! 引擎超时面本版为零（RecvConfig 无超时字段；`RecvError::Timeout` reserved，U-R-02 消费）。

use std::path::PathBuf;

use aerofold_frameio::{read_frame, write_frame, FrameError};
use aerofold_wire::transfer::{
    decode_hello, encode_bitmap, Bitmap, FrameType, Hello, HelloFile, TransferError,
};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::config::RecvConfig;
use crate::error::RecvError;
use crate::event::{RecvEvent, RecvEventSink};
use crate::report::RecvReport;
use crate::store::{sanitize_session, FileRow, RecvStore};

/// 接收引擎主循环（plan §4 C-5 逐字签名；本任务对账段完成后即返回占位报告，T4 删）。
pub async fn run_recv<S>(
    mut stream: S,
    root: PathBuf,
    session_hint: Option<&str>,
    _config: RecvConfig,
    mut sink: impl RecvEventSink,
) -> Result<RecvReport, RecvError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    // 首帧必为 HELLO（C-8 阶段序）。clean EOF 于首帧前 = 对端未开口即合法收尾，会话
    // 不可成立，按 Protocol 终局（镜像 send collect_bitmaps 的 clean-EOF 口径）；
    // codec/IO 错经 From<FrameError> 透传不吞不改写。
    let mut buf = Vec::new();
    let (frame_type, payload) = match read_frame(&mut stream, &mut buf).await? {
        Some(f) => f,
        None => return Err(RecvError::Protocol("stream closed before HELLO")),
    };
    if frame_type != FrameType::Hello {
        return Err(RecvError::Protocol("first frame must be HELLO"));
    }
    let hello = decode_hello(&payload).map_err(|e| RecvError::Protocol(protocol_str(&e)))?;
    // 调用方会话期望校验先于一切落盘动作（hint 不符 = Protocol，不建库不碰状态面）
    if let Some(hint) = session_hint {
        if hint != hello.session_id {
            return Err(RecvError::Protocol("session_id mismatch with hint"));
        }
    }
    // 恢复判定表（C-5 彩排 F5）：db 存在 → 载 meta+files 与 HELLO 三元组比对（全符 =
    // 恢复态，任一不符 = StateCorrupt）；否则（db 不存在，或 db 在而 meta 不全的半初始化
    // 库）一律 init_files 新态——init_files 单事务全清，脏行无叠加面。
    // store 依 HELLO 自带 session_id 定位（接收端无先验身份，目录键只能锚对端宣称值）。
    let db_path = root
        .join(sanitize_session(&hello.session_id)?)
        .join("recv.db");
    let mut store = RecvStore::open(&root, &hello.session_id)?;
    let resumed = db_path.exists() && reconcile(&hello, &store)?;
    if !resumed {
        store.init_files(&hello.files, hello.chunk_size)?;
    }
    // 每文件恰一帧 BITMAP（C-5 时序「收到 HELLO 后」，顺序 = file_id 升序；恢复态从
    // chunks 表出（位图权威方语义：重启后位图即真相，FR-6.10），新态空位图 = 全新传）。
    for f in &hello.files {
        let (chunks, contiguous) = if resumed {
            (store.bitmap(f.file_id)?, store.contiguous(f.file_id)?)
        } else {
            (Vec::new(), 0)
        };
        write_frame(
            &mut stream,
            FrameType::Bitmap,
            &encode_bitmap(&Bitmap {
                file_id: f.file_id,
                contiguous,
                chunks,
            }),
        )
        .await?;
    }
    sink.on_event(RecvEvent::SessionStarted {
        files: hello.files.len(),
        total_bytes: hello.files.iter().map(|f| f.size).sum(),
    });
    // T4 占位（plan §5 T3 钉定）：对账段只承诺零值；CHUNK/ACK/DONE/VERIFY 环 T4 接管后删除
    Ok(RecvReport::stub())
}

/// 恢复判定表（C-5 彩排 F5；镜像契约 C-10 三元组比对）。返 true = 恢复态（BITMAP 从
/// chunks 表出）；false = 新态。任一身份不符 = StateCorrupt 禁静默（处置权在调用方：
/// 清库重开或放弃，C-10 对偶）。meta 不全（load 返 None = open 后 init 前崩溃的半初始化
/// 库）非错，按新态重 init——init_files 单事务全清脏行，store 层已钉定无叠加面。
/// session_id 分支在本 crate 写入面下不可达（db 路径即按 san(session_id) 键控 + open
/// 幂等回写同值），保留为防御分支：open 回写语义若变更，此处先炸而非静默错配。
fn reconcile(hello: &Hello, store: &RecvStore) -> Result<bool, RecvError> {
    let Some((sid, chunk_size, files)) = store.load_meta_files()? else {
        return Ok(false);
    };
    if sid != hello.session_id {
        return Err(RecvError::StateCorrupt(
            "meta session_id mismatch with HELLO",
        ));
    }
    if chunk_size != hello.chunk_size {
        return Err(RecvError::StateCorrupt(
            "meta chunk_size mismatch with HELLO",
        ));
    }
    if !files_match(&files, &hello.files) {
        return Err(RecvError::StateCorrupt(
            "files manifest mismatch with HELLO",
        ));
    }
    Ok(true)
}

/// files 三元组逐字段比对（file_id/name/size/blake3 = 身份；done/verified 是状态位
/// 非身份，恢复态允许半收文件，不入比对——镜像 C-10 files 三元组口径）。
fn files_match(rows: &[FileRow], files: &[HelloFile]) -> bool {
    rows.len() == files.len()
        && rows.iter().zip(files).all(|(r, f)| {
            r.file_id == f.file_id && r.name == f.name && r.size == f.size && r.blake3 == f.blake3
        })
}

/// codec 层 `TransferError` → 会话层 `Protocol` 静态串（串表与 send error.rs
/// protocol_str 同源逐行一致——同一 codec 错两 crate 必须报同一描述，防漂移锚 =
/// 本注释；穷尽总映射，新增变体由 match 穷尽性编译期兜底）。
fn protocol_str(e: &TransferError) -> &'static str {
    match e {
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
    }
}

/// FrameError → RecvError 的映射唯一落位点（镜像 send error.rs From<FrameError> 形态）：
/// Io→Io 直传；Protocol(t) → Protocol(protocol_str(&t)) 静态串。frameio 调用点经 `?` 自动走此 impl。
impl From<FrameError> for RecvError {
    fn from(e: FrameError) -> Self {
        match e {
            FrameError::Io(io) => RecvError::Io(io),
            FrameError::Protocol(t) => RecvError::Protocol(protocol_str(&t)),
        }
    }
}

/// T3 占位结算构造（对账段只承诺零值计数；CHUNK/ACK/VERIFY 计数 T4 落地后本 impl 随
/// 占位返回一并删除——plan §5 T3 钉定的显式占位面）。
impl RecvReport {
    fn stub() -> Self {
        RecvReport {
            files_verified: 0,
            bytes_total: 0,
            chunks_acked: 0,
            retransmits_seen: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::VecSink;
    use aerofold_wire::transfer::{
        decode_bitmap, encode_chunk, encode_frame, encode_hello, ChunkHeader,
    };
    use std::sync::{Arc, Mutex};
    use tokio::io::duplex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("afrecv-t3-sess-{}-{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// 双文件清单（file_id 0/1；size 100/200 → SessionStarted total_bytes=300）。
    fn hello() -> Hello {
        Hello {
            session_id: "sess-t3abc".to_owned(),
            chunk_size: 1_048_576,
            files: vec![
                HelloFile {
                    file_id: 0,
                    name: "a.bin".to_owned(),
                    size: 100,
                    blake3: "0".repeat(64),
                },
                HelloFile {
                    file_id: 1,
                    name: "b.bin".to_owned(),
                    size: 200,
                    blake3: "1".repeat(64),
                },
            ],
        }
    }

    fn hello_frame(h: &Hello) -> Vec<u8> {
        encode_frame(FrameType::Hello, &encode_hello(h)).unwrap()
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// 消费对账段写出的下一帧（run_recv 返回时 server 半端已 drop，客户端读到帧后终至 EOF）。
    async fn next_frame(client: &mut tokio::io::DuplexStream) -> (FrameType, Vec<u8>) {
        let mut buf = Vec::new();
        read_frame(client, &mut buf)
            .await
            .unwrap()
            .expect("frame expected before EOF")
    }

    /// 跨 run_recv 所有权边界采集事件的 sink（Arc<Mutex> 保 RecvEventSink::Send 上界；
    /// 镜像 send SharedSink 形态——impl 按值吞 sink，Clone 共享内部 Vec 才可回读断言）。
    #[derive(Clone, Default)]
    struct SharedSink(Arc<Mutex<Vec<RecvEvent>>>);

    impl RecvEventSink for SharedSink {
        fn on_event(&mut self, ev: RecvEvent) {
            self.0.lock().unwrap().push(ev);
        }
    }

    /// 新态：db 不存在 → init_files 建库 + 每文件空 BITMAP（chunks 空、contiguous 0）
    /// + SessionStarted 事件；帧序 file_id 升序、帧后 clean EOF；占位零值报告。
    #[tokio::test]
    async fn fresh_state_emits_empty_bitmaps_and_started() {
        let root = temp_dir("fresh");
        let h = hello();
        let (mut client, server) = duplex(64 * 1024);
        client.write_all(&hello_frame(&h)).await.unwrap();
        let sink = SharedSink::default();
        let report = run_recv(
            server,
            root.clone(),
            None,
            RecvConfig::default(),
            sink.clone(),
        )
        .await
        .unwrap();
        assert_eq!(
            report,
            RecvReport {
                files_verified: 0,
                bytes_total: 0,
                chunks_acked: 0,
                retransmits_seen: 0,
            },
            "对账段占位零值"
        );
        let bm0 = decode_bitmap(&next_frame(&mut client).await.1).unwrap();
        assert_eq!(
            bm0,
            Bitmap {
                file_id: 0,
                contiguous: 0,
                chunks: vec![]
            },
            "新态空位图（file 0）"
        );
        let (t1, p1) = next_frame(&mut client).await;
        assert_eq!(t1, FrameType::Bitmap);
        let bm1 = decode_bitmap(&p1).unwrap();
        assert_eq!(bm1.file_id, 1, "帧序 = file_id 升序（C-5 每文件恰一帧）");
        assert!(bm1.chunks.is_empty() && bm1.contiguous == 0);
        assert!(matches!(
            read_frame(&mut client, &mut Vec::new()).await,
            Ok(None)
        ));
        assert_eq!(
            *sink.0.lock().unwrap(),
            vec![RecvEvent::SessionStarted {
                files: 2,
                total_bytes: 300,
            }]
        );
        assert!(root.join("sess-t3abc").join("recv.db").exists(), "新态建库");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// BITMAP 帧 bytes 断言（任务钉定：encode 后 hex 比对——新态空位图形态）：
    /// 线上整帧（信封 [len BE][0x02] + payload）与本地构造 encode_frame∘encode_bitmap
    /// 逐字节 hex 恒等，钉死信封 len 语义/帧型字节/payload 字段集与键序全链路。
    #[tokio::test]
    async fn bitmap_frame_bytes_exact_hex_new_state() {
        let root = temp_dir("hex");
        let mut h = hello();
        h.files.truncate(1); // 单文件 → 恰一帧 BITMAP
        let (mut client, server) = duplex(64 * 1024);
        client.write_all(&hello_frame(&h)).await.unwrap();
        run_recv(
            server,
            root.clone(),
            None,
            RecvConfig::default(),
            VecSink::new(),
        )
        .await
        .unwrap();
        let expect = encode_frame(
            FrameType::Bitmap,
            &encode_bitmap(&Bitmap {
                file_id: 0,
                contiguous: 0,
                chunks: vec![],
            }),
        )
        .unwrap();
        let mut got = vec![0u8; expect.len()];
        client.read_exact(&mut got).await.unwrap();
        assert_eq!(hex(&got), hex(&expect), "新态空位图整帧 hex 逐字节比对");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 恢复态：预置位图库（等价上次会话断电前的 chunks 表）→ 同 HELLO 重入 →
    /// BITMAP 从 store 出（稀疏条目原样、contiguous 洞截断），位图权威方语义（FR-6.10）。
    #[tokio::test]
    async fn resume_state_bitmaps_from_store() {
        let root = temp_dir("resume");
        {
            let mut store = RecvStore::open(&root, "sess-t3abc").unwrap();
            store.init_files(&hello().files, 1_048_576).unwrap();
            store.record_chunk(0, 0, 111).unwrap();
            store.record_chunk(0, 3, 333).unwrap(); // 洞在 idx 1..3
            store.record_chunk(1, 0, 1000).unwrap();
            store.record_chunk(1, 1, 1001).unwrap();
        }
        let (mut client, server) = duplex(64 * 1024);
        client.write_all(&hello_frame(&hello())).await.unwrap();
        run_recv(
            server,
            root.clone(),
            None,
            RecvConfig::default(),
            VecSink::new(),
        )
        .await
        .unwrap();
        let bm0 = decode_bitmap(&next_frame(&mut client).await.1).unwrap();
        assert_eq!(
            bm0,
            Bitmap {
                file_id: 0,
                contiguous: 1,
                chunks: vec![(0, 111), (3, 333)]
            },
            "恢复位图原样（0 号在而 idx1 洞 → contiguous=1，洞即断）"
        );
        let bm1 = decode_bitmap(&next_frame(&mut client).await.1).unwrap();
        assert_eq!(
            bm1,
            Bitmap {
                file_id: 1,
                contiguous: 2,
                chunks: vec![(0, 1000), (1, 1001)]
            },
            "连续区 contiguous=2"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 半初始化库（open 后 init 前崩溃：db 在而 meta chunk_size 缺）= 新态重 init
    /// （判定表 None → Fresh 分支），init 后 files 表与 HELLO 清单一致。
    #[tokio::test]
    async fn half_initialized_db_without_meta_is_fresh() {
        let root = temp_dir("half-init");
        drop(RecvStore::open(&root, "sess-t3abc").unwrap()); // 只建库不 init
        let (mut client, server) = duplex(64 * 1024);
        client.write_all(&hello_frame(&hello())).await.unwrap();
        run_recv(
            server,
            root.clone(),
            None,
            RecvConfig::default(),
            VecSink::new(),
        )
        .await
        .unwrap();
        assert!(
            decode_bitmap(&next_frame(&mut client).await.1)
                .unwrap()
                .chunks
                .is_empty(),
            "半初始化按新态发空位图"
        );
        let store = RecvStore::open(&root, "sess-t3abc").unwrap();
        assert_eq!(
            store.file_row(0).unwrap().unwrap().size,
            100,
            "init_files 已按 HELLO 重建清单"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 判定不符 = StateCorrupt（三元组两可达分支：chunk_size 不符 / files 清单不符——
    /// 含 size 漂移与文件数漂移两形态；session_id 分支经目录键控不可达，见 reconcile doc）。
    #[tokio::test]
    async fn mismatch_triple_is_state_corrupt() {
        // chunk_size 不符
        let root = temp_dir("cs-mismatch");
        {
            let mut store = RecvStore::open(&root, "sess-t3abc").unwrap();
            store.init_files(&hello().files, 1_048_576).unwrap();
        }
        let mut other = hello();
        other.chunk_size = 2_097_152;
        let (mut client, server) = duplex(64 * 1024);
        client.write_all(&hello_frame(&other)).await.unwrap();
        let err = run_recv(server, root, None, RecvConfig::default(), VecSink::new())
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            RecvError::StateCorrupt("meta chunk_size mismatch with HELLO")
        ));

        // files 清单不符：size 漂移
        let root = temp_dir("files-size");
        {
            let mut store = RecvStore::open(&root, "sess-t3abc").unwrap();
            store.init_files(&hello().files, 1_048_576).unwrap();
        }
        let mut other = hello();
        other.files[1].size = 201;
        let (mut client, server) = duplex(64 * 1024);
        client.write_all(&hello_frame(&other)).await.unwrap();
        let err = run_recv(server, root, None, RecvConfig::default(), VecSink::new())
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            RecvError::StateCorrupt("files manifest mismatch with HELLO")
        ));

        // files 清单不符：文件数漂移
        let root = temp_dir("files-count");
        {
            let mut store = RecvStore::open(&root, "sess-t3abc").unwrap();
            store.init_files(&hello().files, 1_048_576).unwrap();
        }
        let mut other = hello();
        other.files.truncate(1);
        let (mut client, server) = duplex(64 * 1024);
        client.write_all(&hello_frame(&other)).await.unwrap();
        let err = run_recv(server, root, None, RecvConfig::default(), VecSink::new())
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            RecvError::StateCorrupt("files manifest mismatch with HELLO")
        ));
    }

    /// session_hint 与 HELLO 宣称值不符 = Protocol，且先于一切落盘（root 零残留）。
    #[tokio::test]
    async fn session_hint_mismatch_is_protocol_before_any_disk_write() {
        let root = temp_dir("hint");
        let (mut client, server) = duplex(64 * 1024);
        client.write_all(&hello_frame(&hello())).await.unwrap();
        let err = run_recv(
            server,
            root.clone(),
            Some("sess-other"),
            RecvConfig::default(),
            VecSink::new(),
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err, RecvError::Protocol("session_id mismatch with hint")),
            "got {err:?}"
        );
        assert!(
            !root.join("sess-t3abc").exists(),
            "hint 校验先于落盘：不得建会话目录"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 首帧非 HELLO = Protocol；首帧前 clean EOF = Protocol（C-8 阶段序两面）。
    #[tokio::test]
    async fn first_frame_must_be_hello() {
        // 非 HELLO 帧起头
        let root = temp_dir("not-hello");
        let chunk_frame = encode_frame(
            FrameType::Chunk,
            &encode_chunk(
                &ChunkHeader {
                    file_id: 0,
                    chunk_index: 0,
                    crc32c: 1,
                },
                b"xx",
            ),
        )
        .unwrap();
        let (mut client, server) = duplex(64 * 1024);
        client.write_all(&chunk_frame).await.unwrap();
        let err = run_recv(server, root, None, RecvConfig::default(), VecSink::new())
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            RecvError::Protocol("first frame must be HELLO")
        ));

        // 未开口即收尾
        let root = temp_dir("eof-first");
        let (client, server) = duplex(64);
        drop(client);
        let err = run_recv(server, root, None, RecvConfig::default(), VecSink::new())
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            RecvError::Protocol("stream closed before HELLO")
        ));
    }

    /// files_match 身份域钉定：done/verified 状态位不入比对（恢复态半收文件必须判符）。
    #[test]
    fn files_match_ignores_state_bits() {
        let h = hello();
        let rows = vec![
            FileRow {
                file_id: 0,
                name: "a.bin".into(),
                size: 100,
                blake3: "0".repeat(64),
                done: true,
                verified: false,
            },
            FileRow {
                file_id: 1,
                name: "b.bin".into(),
                size: 200,
                blake3: "1".repeat(64),
                done: false,
                verified: true,
            },
        ];
        assert!(files_match(&rows, &h.files), "状态位漂移不得影响身份比对");
        assert!(!files_match(&rows[..1], &h.files), "文件数不符判不符");
    }
}
