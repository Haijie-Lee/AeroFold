//! run_recv 接收引擎（plan §4 C-5 完整环）。
//!
//! 对账段（T3 在案）：读 HELLO → 恢复态判定表 → 每文件恰一帧 BITMAP（C-5 时序，含空
//! 位图）→ SessionStarted。传输环（T4，**单任务 select!** 镜像 send execute 形态）：
//! 读帧（[`FrameReader`] 取消安全状态机）vs ACK 批双触发 timer（`ack_batch_n` 条满在
//! CHUNK 臂内同步冲批 / `ack_flush_interval` 到期定时臂）。
//! 复算保活（§9-0 F3 / 契约 C-8）：VERIFY 前先冲尾部残批；BLAKE3 流式复算按
//! `rehash_segment_bytes` 分段，段间发空 ACK 帧重置对端 VERIFY 等待计时。
//! 转正序（§9-0 F6）：VERIFY ok 帧 → .part rename 最终名 → verified commit →
//! FileVerified；恢复幂等 = verified=1 且 .part 在补 rename（否则跳过）、最终名在且
//! .part 已失（rename-commit 崩溃窗）以最终名事实续判补 commit。
//! 帧读写全经 `aerofold_frameio`（GC-B2：本 crate 零自有编解码，transfer 编解码全经
//! `aerofold_wire`）；读写分离 = `tokio::io::split`（写臂 await 于臂体内不被 select
//! 取消，镜像 send 裁定 2）。引擎超时面本版为零（RecvConfig 无超时字段；
//! `RecvError::Timeout` reserved，U-R-02 消费）。

use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;

use aerofold_frameio::{read_frame, write_frame, FrameError, FrameReader};
use aerofold_wire::transfer::{
    decode_chunk, decode_done, decode_hello, encode_ack, encode_bitmap, encode_verify, AckBatch,
    Bitmap, FrameType, Hello, HelloFile, TransferError, Verify,
};
use crc::{Crc, CRC_32_ISCSI};
use tokio::io::{split, AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::time::Instant;

use crate::config::RecvConfig;
use crate::error::RecvError;
use crate::event::{RecvEvent, RecvEventSink};
use crate::partfile::PartFile;
use crate::report::RecvReport;
use crate::store::{FileRow, RecvStore};

/// CRC-32/Castagnoli（契约 C-4：crc crate CRC_32_ISCSI；镜像 send crc32c 单源——禁
/// crc32fast IEEE 多项式静默分叉）。
fn crc32c(bytes: &[u8]) -> u32 {
    Crc::<u32>::new(&CRC_32_ISCSI).checksum(bytes)
}

/// 分片总数 = ceil(size/chunk_size)（契约 C-4 chunk_index 上界判据单源；镜像 send 算式）。
fn chunk_total(size: u64, chunk_size: u32) -> u64 {
    size.div_ceil(u64::from(chunk_size))
}

/// 接收引擎主循环（plan §4 C-5 逐字签名）。
pub async fn run_recv<S>(
    mut stream: S,
    root: PathBuf,
    session_hint: Option<&str>,
    config: RecvConfig,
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
    // 会话内部件冲突名拒则（SEC-01）：先于 hint 校验与一切落盘动作（不建库不碰状态面）
    validate_hello_names(&hello.files)?;
    // 调用方会话期望校验先于一切落盘动作（hint 不符 = Protocol，不建库不碰状态面）
    if let Some(hint) = session_hint {
        if hint != hello.session_id {
            return Err(RecvError::Protocol("session_id mismatch with hint"));
        }
    }
    // 恢复判定表（C-5 彩排 F5）：载 meta+files 与 HELLO 三元组比对（全符 = 恢复态，
    // 任一不符 = StateCorrupt）；meta 缺一律 init_files 新态——open 即建库（Connection::open
    // 建文件），db 文件存在性不构成分支（U-R-01 终审删恒真守卫），分支面 = meta 有无：
    // 首会话库 / init 前崩溃的半初始化库均走 init_files 单事务全清，脏行无叠加面。
    // store 依 HELLO 自带 session_id 定位（接收端无先验身份，目录键只能锚对端宣称值）。
    let mut store = RecvStore::open(&root, &hello.session_id)?;
    let resumed = reconcile(&hello, &store)?;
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
    // 传输环预填（恢复态从 store 出）：done 位与已收计数都是重启后真相（FR-6.10）——
    // 乱序 DONE 容忍要求 done 位不依赖本会话帧序，恢复态半收文件必须带着历史位进环。
    let n = hello.files.len();
    let mut done = Vec::with_capacity(n);
    let mut acked = Vec::with_capacity(n);
    for f in &hello.files {
        done.push(store.file_row(f.file_id)?.map(|r| r.done).unwrap_or(false));
        acked.push(store.bitmap(f.file_id)?.len() as u64);
    }
    let mut core = RecvCore {
        files: hello.files.clone(),
        chunk_size: hello.chunk_size,
        root,
        sid: hello.session_id.clone(),
        store,
        // PartFile 懒开：verified 文件禁在会话起点 create .part——空 .part 会给 F6
        // 「补 rename」分支造出假材料，转正覆盖最终文件即毁已收面
        parts: (0..n).map(|_| None).collect(),
        done,
        verified: vec![false; n],
        acked,
        retries: vec![0; n],
        crc_failed: HashSet::new(),
        batch: Vec::new(),
        next_flush: Instant::now() + config.ack_flush_interval,
        chunks_acked: 0,
        retransmits_seen: 0,
        bytes_total: 0,
        remaining: n,
        config,
        sink,
    };
    // 传输环（单任务 select!）：读面移交 FrameReader 状态机（取消安全裁定——半截帧进度
    // 驻 reader 本体，select! 每轮重建的 next_frame fut 被定时臂抢先取消不损帧界）；
    // 写面 split 出独立半端，写全部发生在臂体内 await（臂体执行不被 select 取消）。
    let (rd, mut wr) = split(stream);
    let mut reader = FrameReader::new(rd);
    while core.remaining > 0 {
        tokio::select! {
            biased;
            frame = reader.next_frame() => {
                match frame? {
                    // 会话中途 clean EOF = 对端弃会话（镜像 send "stream closed before
                    // session complete" 口径）；头/body 中途断经 FrameError→Io 上抛
                    None => return Err(RecvError::Protocol("stream closed before session complete")),
                    Some((t, payload)) => core.on_frame(t, payload, &mut wr).await?,
                }
            }
            // ACK 批双触发的间隔臂：到期即冲残批（空批只重置死线，见 on_flush_tick）
            _ = tokio::time::sleep_until(core.next_flush) => core.on_flush_tick(&mut wr).await?,
        }
    }
    // 收尾 graceful shutdown（2026-10-01 收尾 Io 误报根因修复）：末个 VERIFY 已入写管道
    // 而未上线时直接 drop 会令 RelayConn 写泵被 abort、帧被 close 超车丢弃（conn.rs
    // poll_shutdown 旧注记自证形态）→ 发端 VerifyWait 收 4002 → SendError::Io 误报。
    // shutdown=排干写管道再 close；失败不改写 recv 终态（传输已完整，关闭尽力而为）。
    let _ = wr.shutdown().await;
    Ok(core.finish())
}

/// 传输环状态本体（send SendSession 同构：状态全驻本体，select! 臂方法驱动，禁 spawn
/// 共享态——确定性可测、虚拟时钟直驱）。对账段后的全部会话态在此闭环。
struct RecvCore<K: RecvEventSink> {
    files: Vec<HelloFile>,
    chunk_size: u32,
    root: PathBuf,
    sid: String,
    store: RecvStore,
    /// 每文件 .part 句柄（懒开：首个新分片落盘时才 open；finalize 消费后归 None）
    parts: Vec<Option<PartFile>>,
    /// done 位本地镜像（引擎侧可回清——store.clear_chunks 单一职责不回清 done，T1 对账）
    done: Vec<bool>,
    /// 本会话已完结文件镜像（与 store.verified 同向，作循环出口）
    verified: Vec<bool>,
    /// 每文件已记分片数（位图满判定缓存；clear_chunks 时归零，免逐片全表 COUNT）
    acked: Vec<u64>,
    /// 每文件 VERIFY-fail 重收环已用周期数（≤ retry_max，超限 = VerifyFailed）
    retries: Vec<u32>,
    /// crc 错被丢弃的 (file_id, idx)（等重传；补齐到达时计 retransmits_seen——report.rs 口径）
    crc_failed: HashSet<(u8, u32)>,
    /// 待发 ACK 批（写穿透：只收 commit 后分片；双触发满 N 条/到期冲线）
    batch: Vec<(u8, u32)>,
    /// 间隔臂死线（每次 flush 无条件重置——空批重置防 sleep_until(过去) 忙旋）
    next_flush: Instant,
    chunks_acked: u64,
    retransmits_seen: u64,
    bytes_total: u64,
    remaining: usize,
    config: RecvConfig,
    sink: K,
}

impl<K: RecvEventSink> RecvCore<K> {
    /// 帧分发（C-8 阶段序：传输期对端合法帧仅 CHUNK/DONE；BITMAP 下行方向仅本端发出，
    /// HELLO/ACK/VERIFY 均非对端帧——严格拒绝关闭会话）。
    async fn on_frame<W: AsyncWrite + Unpin>(
        &mut self,
        t: FrameType,
        payload: Vec<u8>,
        wr: &mut W,
    ) -> Result<(), RecvError> {
        match t {
            FrameType::Chunk => self.on_chunk(&payload, wr).await,
            FrameType::Done => self.on_done(&payload, wr).await,
            _ => Err(RecvError::Protocol(
                "unexpected frame type in transfer phase",
            )),
        }
    }

    /// 收 CHUNK（C-5 顺序钉死）：界判定先行 → 重复快道 → crc 复算 → 写穿透三步。
    async fn on_chunk<W: AsyncWrite + Unpin>(
        &mut self,
        payload: &[u8],
        wr: &mut W,
    ) -> Result<(), RecvError> {
        let (hdr, bytes) =
            decode_chunk(payload).map_err(|e| RecvError::Protocol(protocol_str(&e)))?;
        // §9-0 F4 会话层界判定先于一切（先于 crc/落盘）：file_id 越清单域或 chunk_index
        // 越分片总数 = Protocol 关闭会话——防稀疏文件磁盘炸弹（防 idx 巨值偏移写穿盘面）
        let fid = hdr.file_id as usize;
        if fid >= self.files.len() {
            return Err(RecvError::Protocol("chunk file_id out of range"));
        }
        let total = chunk_total(self.files[fid].size, self.chunk_size);
        if u64::from(hdr.chunk_index) >= total {
            return Err(RecvError::Protocol("chunk_index beyond chunk count"));
        }
        // 幂等快道先于 crc（C-4「已确认者直接重ack不重写」）：位图已列 = 盘上副本已写盘
        // 确认，线上副本即使损坏也须补 ACK——拒发将令发端等不到回执直至重试耗尽。
        // 补 ACK 计入 chunks_acked/bytes_total（report.rs 口径「含再确认」），到达形态
        // 计入 retransmits_seen
        if self.store.has_chunk(hdr.file_id, hdr.chunk_index)? {
            self.retransmits_seen += 1;
            self.chunks_acked += 1;
            self.bytes_total += bytes.len() as u64;
            self.push_ack(hdr.file_id, hdr.chunk_index, wr).await?;
            return Ok(());
        }
        // crc32c 复算：错 = ProtocolNote + 丢弃，不入位图不发 ACK（等发端超时重传）
        if crc32c(bytes) != hdr.crc32c {
            self.crc_failed.insert((hdr.file_id, hdr.chunk_index));
            self.sink.on_event(RecvEvent::ProtocolNote(
                "chunk crc32c mismatch; dropped, awaiting retransmit",
            ));
            return Ok(());
        }
        // 新分片写穿透三步（C-4 落盘序，ACK 前置 = .part sync_data + SQLite commit 双落）：
        // commit 返回才可入批——崩溃窗口任一点断电，失步方向单向安全（FR-6.8 对偶）
        let part =
            self.parts[fid].get_or_insert(PartFile::open(&self.root, &self.sid, hdr.file_id)?);
        part.write_chunk(hdr.chunk_index, u64::from(self.chunk_size), bytes)?;
        self.store
            .record_chunk(hdr.file_id, hdr.chunk_index, hdr.crc32c)?;
        // crc 错后重传补齐 = retransmits_seen 第二形态（report.rs 口径「crc 错后重传补齐」）
        if self.crc_failed.remove(&(hdr.file_id, hdr.chunk_index)) {
            self.retransmits_seen += 1;
        }
        self.chunks_acked += 1;
        self.bytes_total += bytes.len() as u64;
        self.acked[fid] += 1;
        self.push_ack(hdr.file_id, hdr.chunk_index, wr).await?;
        self.sink.on_event(RecvEvent::FileProgress {
            file_id: hdr.file_id,
            acked_in_file: self.acked[fid],
            total_in_file: total,
        });
        // 乱序 DONE 已在且位图满 → 复算触发（合取条件顺序无关：DONE 先到由本处收口）
        if self.done[fid] && self.acked[fid] == total {
            self.verify_file(hdr.file_id, wr).await?;
        }
        Ok(())
    }

    /// 收 DONE（C-7）：记 done 位；位图满 → 立即复算，未满 → 挂起等 CHUNK 补齐（乱序
    /// DONE 容忍——合取条件顺序无关，尾片到齐时由 on_chunk 收口）。
    async fn on_done<W: AsyncWrite + Unpin>(
        &mut self,
        payload: &[u8],
        wr: &mut W,
    ) -> Result<(), RecvError> {
        let d = decode_done(payload).map_err(|e| RecvError::Protocol(protocol_str(&e)))?;
        if d.file_id as usize >= self.files.len() {
            return Err(RecvError::Protocol("done file_id out of range"));
        }
        self.store.set_done(d.file_id)?;
        let fid = d.file_id as usize;
        self.done[fid] = true;
        let total = chunk_total(self.files[fid].size, self.chunk_size);
        if self.acked[fid] == total {
            self.verify_file(d.file_id, wr).await?;
        }
        Ok(())
    }

    /// 单文件复算+VERIFY 全分支（§9-0 F3/F6）。触发前提：位图满 + done 位在。
    async fn verify_file<W: AsyncWrite + Unpin>(
        &mut self,
        fid: u8,
        wr: &mut W,
    ) -> Result<(), RecvError> {
        // verified 幂等卫（U-R-01 终审 P3）：非合规对端对已完结文件重发 DONE 时不得二次
        // complete_file——双扣 remaining 会令环提前收口漏收余件、Finish 计数失真；
        // 已 verified 者静默吞帧（对端重发本身违 C-8 恰一对，容错不扩权、零帧回）
        if self.verified[fid as usize] {
            return Ok(());
        }
        // F3：VERIFY 前先冲尾部残批（<batch_n 的积累必须先于裁决落线——ACK 是分片事实，
        // VERIFY 是整文件裁决，裁决不得先于事实）
        self.flush_acks(wr).await?;
        let final_name = self.files[fid as usize].name.clone();
        let part_path = PartFile::path_of(&self.root, &self.sid, fid)?;
        let final_path = part_path
            .parent()
            .expect(".part path always has a parent directory")
            .join(&final_name);
        // 恢复幂等分支一（F6）：verified=1 → .part 在则补 rename；最终名在且 verified=1
        // → 跳过。对端 C-8 每文件恰等一对 DONE→VERIFY → 补发 ok 裁决帧（复算可免——
        // verified 位即上一次会话的整文件复算结论）
        if self.store.verified(fid)? {
            if part_path.exists() {
                PartFile::open(&self.root, &self.sid, fid)?.finalize(&final_name)?;
            }
            self.send_verify(fid, true, wr).await?;
            self.complete_file(fid);
            return Ok(());
        }
        // 恢复幂等分支二（partfile.rs T2 崩溃窗对偶）：rename 已消费 .part 而 verified
        // commit 未及崩溃 → 最终名在且 .part 已失 = 以最终名事实续判，补 commit 不复算
        if !part_path.exists() && final_path.exists() {
            self.store.set_verified(fid)?;
            self.send_verify(fid, true, wr).await?;
            self.complete_file(fid);
            return Ok(());
        }
        // BLAKE3 流式复算（分段保活，F3/C-8）→ 比对 HELLO blake3 → VERIFY 裁决帧
        let ok = self.rehash_matches(fid, wr).await?;
        self.send_verify(fid, ok, wr).await?;
        if ok {
            // 转正序（F6 钉死）：先 .part rename 最终名，后 verified commit，末发事件——
            // rename 后 commit 前崩溃由分支二续判，单向安全
            let part = match self.parts[fid as usize].take() {
                Some(p) => p,
                None => PartFile::open(&self.root, &self.sid, fid)?,
            };
            part.finalize(&final_name)?;
            self.store.set_verified(fid)?;
            self.complete_file(fid);
        } else {
            // 重收环（C-7）：清位图 + done 位引擎侧归位（要求对端按契约再发 DONE）+
            // .part 保留不 truncate（裁定：位图清空 = send 全量重传覆盖写，幂等已由
            // T2 乱序测证）；ok=false 后必须紧跟一帧刷新 BITMAP（C-7 最小形态 = 空 chunks）
            if self.retries[fid as usize] >= self.config.retry_max {
                return Err(RecvError::VerifyFailed { file_id: fid });
            }
            self.retries[fid as usize] += 1;
            self.store.clear_chunks(fid)?;
            self.acked[fid as usize] = 0;
            self.done[fid as usize] = false;
            // 句柄废弃（.part 文件保留），下次写按需重开——open 的 create 不 truncate
            self.parts[fid as usize] = None;
            write_frame(
                wr,
                FrameType::Bitmap,
                &encode_bitmap(&Bitmap {
                    file_id: fid,
                    contiguous: 0,
                    chunks: Vec::new(),
                }),
            )
            .await?;
        }
        Ok(())
    }

    /// VERIFY 裁决帧（ok/fail 同出口）。
    async fn send_verify<W: AsyncWrite + Unpin>(
        &mut self,
        fid: u8,
        ok: bool,
        wr: &mut W,
    ) -> Result<(), RecvError> {
        write_frame(
            wr,
            FrameType::Verify,
            &encode_verify(&Verify { file_id: fid, ok }),
        )
        .await?;
        Ok(())
    }

    /// BLAKE3 流式复算 .part（§9-0 F3 保活形态）：按 rehash_segment_bytes 分段读入
    /// （末段短），**段间发空 ACK 帧**——空批量合法（C-6 保活形），对端 VERIFY 等待
    /// 计时被合法帧重置，大文件复算不触假超时；末段短（n < 段长）不发——VERIFY 帧随即
    /// 出任保活。&mut self 而非 &self：await 持共享借用会令 run_recv future 需 Sync，
    /// 而 rusqlite Connection 仅 Send（spawn 面）——&mut T: Send 即可。
    async fn rehash_matches<W: AsyncWrite + Unpin>(
        &mut self,
        fid: u8,
        wr: &mut W,
    ) -> Result<bool, RecvError> {
        let part_path = PartFile::path_of(&self.root, &self.sid, fid)?;
        // 读句柄独立 open（PartFile 本体持写句柄；std open 默认 share read/write，
        // Windows 同开安全）。同步阻塞读镜像 PartFile::write_chunk 的盘面风格
        let mut file = File::open(&part_path)?;
        let mut hasher = blake3::Hasher::new();
        // 分段缓冲 = 可注入参数（默认 64MiB 一次分配；测试缩值驱动段边界）
        let seg_len = self.config.rehash_segment_bytes as usize;
        let mut seg = vec![0u8; seg_len];
        loop {
            let mut n = 0usize;
            while n < seg.len() {
                let k = file.read(&mut seg[n..])?;
                if k == 0 {
                    break;
                }
                n += k;
            }
            if n == 0 {
                break; // EOF：复算终了
            }
            hasher.update(&seg[..n]);
            if n == seg.len() {
                // 段边界 = 保活点：空 ACK 帧出线
                write_frame(
                    wr,
                    FrameType::Ack,
                    &encode_ack(&AckBatch { acks: Vec::new() }),
                )
                .await?;
            }
        }
        Ok(hasher.finalize().to_hex().to_string() == self.files[fid as usize].blake3)
    }

    /// 入批 + 批量触发臂（双触发之一）：攒满 ack_batch_n 即冲（间隔触发在 select 定时臂）。
    async fn push_ack<W: AsyncWrite + Unpin>(
        &mut self,
        fid: u8,
        idx: u32,
        wr: &mut W,
    ) -> Result<(), RecvError> {
        self.batch.push((fid, idx));
        if self.batch.len() >= self.config.ack_batch_n {
            self.flush_acks(wr).await?;
        }
        Ok(())
    }

    /// 冲 ACK 批（写穿透回执落线）：空批不发帧（零线噪）；死线无条件重置。
    async fn flush_acks<W: AsyncWrite + Unpin>(&mut self, wr: &mut W) -> Result<(), RecvError> {
        if !self.batch.is_empty() {
            let batch = std::mem::take(&mut self.batch);
            write_frame(wr, FrameType::Ack, &encode_ack(&AckBatch { acks: batch })).await?;
        }
        self.next_flush = Instant::now() + self.config.ack_flush_interval;
        Ok(())
    }

    /// 间隔臂（双触发之二）：残批落线；空批只重置死线（低速率会话的保活上界是对积累
    /// 而言，空转不发帧）。
    async fn on_flush_tick<W: AsyncWrite + Unpin>(&mut self, wr: &mut W) -> Result<(), RecvError> {
        if !self.batch.is_empty() {
            self.flush_acks(wr).await?;
        } else {
            self.next_flush = Instant::now() + self.config.ack_flush_interval;
        }
        Ok(())
    }

    /// 单文件完结（转正/恢复幂等共用出口）：事件在 verified commit 之后（F6 末位）。
    fn complete_file(&mut self, fid: u8) {
        self.verified[fid as usize] = true;
        self.remaining -= 1;
        self.sink.on_event(RecvEvent::FileVerified { file_id: fid });
    }

    /// 会话结算（C-6 SessionDone + F10 report 口径）：计数全按本 run_recv 生命周期累计。
    fn finish(mut self) -> RecvReport {
        // verified 位实数而非 files.len() 硬编码——硬编码会把「环提前收口/少收」伪装成
        // 全成，报告必须如实反映本会话完结面（U-R-01 终审 P3 钉死）
        let files_verified = self.verified.iter().filter(|v| **v).count();
        let bytes_total = self.bytes_total;
        self.sink.on_event(RecvEvent::SessionDone {
            files_verified,
            bytes_total,
        });
        RecvReport {
            files_verified,
            bytes_total,
            chunks_acked: self.chunks_acked,
            retransmits_seen: self.retransmits_seen,
        }
    }
}

/// 恢复判定表（C-5 彩排 F5；镜像契约 C-10 三元组比对）。返 true = 恢复态（BITMAP 从
/// chunks 表出）；false = 新态。任一身份不符 = StateCorrupt 禁静默（处置权在调用方：
/// 清库重开或放弃，C-10 对偶）。meta 缺（load 返 None = 首会话库——open 即建文件而无
/// meta，或 init 前崩溃的半初始化库）非错，按新态重 init——init_files 单事务全清脏行，
/// store 层已钉定无叠加面。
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

/// 会话内部件冲突名拒则（SEC-01）：HELLO name 不得命中 recv 会话目录内部件——
/// store.rs 的 recv.db 及其 `-` 后缀家族（-wal/-shm/-journal）、partfile.rs 的
/// f{file_id}.part——命中即转正覆盖内部件（毁恢复态/毁在写分片）。ASCII 大小写不
/// 敏感（Windows 文件名语义：F0.PART 与 f0.part 同物）。
fn is_session_internal_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower == "recv.db" || lower.starts_with("recv.db-") {
        return true;
    }
    let Some(rest) = lower.strip_prefix('f') else {
        return false;
    };
    let Some(digits) = rest.strip_suffix(".part") else {
        return false;
    };
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// HELLO 文件名校验（先于一切落盘动作，与 session_hint 校验同优先级类；SEC-01）。
fn validate_hello_names(files: &[HelloFile]) -> Result<(), RecvError> {
    if files.iter().any(|f| is_session_internal_name(&f.name)) {
        return Err(RecvError::Protocol(
            "hello name collides with recv session internals (recv.db / f*.part)",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::VecSink;
    use aerofold_wire::transfer::{
        decode_ack, decode_bitmap, decode_verify, encode_chunk, encode_done, encode_frame,
        encode_hello, ChunkHeader, Done,
    };
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tokio::io::duplex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("afrecv-t4-sess-{}-{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    // ---- 测试驱动件（对端 = send 侧职责的手工最小实现；真互喂全集归 T5）----
    // chunk_size 域钉死 [1MiB, 32MiB]（decode_hello C-3 校验）——多分片场景以 MiB 级
    // size 构造；duplex 缓冲给到 4MiB 容下整帧 CHUNK（小缓冲会令 write_all 阻塞死锁）。

    const CS: u32 = 1_048_576;
    const MIB: u64 = 1_048_576;

    /// 确定性伪随机内容（u8 域铺满非平凡模式；MiB 级多分片场景用）。
    fn pseudo_bytes(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    /// 容得下 1MiB 级 CHUNK 整帧的 duplex 对。
    fn duplex_pair() -> (tokio::io::DuplexStream, tokio::io::DuplexStream) {
        duplex(4 * 1024 * 1024)
    }

    fn blake3_hex(bytes: &[u8]) -> String {
        blake3::Hasher::new()
            .update(bytes)
            .finalize()
            .to_hex()
            .to_string()
    }

    /// 按内容清单构造 HELLO（size/blake3 自洽使全环 verify 可过；session_id 定值供
    /// 预置恢复面（store/.part）按名对齐）。
    fn hello_for(contents: &[&[u8]], chunk_size: u32) -> Hello {
        Hello {
            session_id: "sess-t4loop".to_owned(),
            chunk_size,
            files: contents
                .iter()
                .enumerate()
                .map(|(i, c)| HelloFile {
                    file_id: i as u8,
                    name: format!("f{i}.bin"),
                    size: c.len() as u64,
                    blake3: blake3_hex(c),
                })
                .collect(),
        }
    }

    fn hello_frame(h: &Hello) -> Vec<u8> {
        encode_frame(FrameType::Hello, &encode_hello(h)).unwrap()
    }

    fn chunk_frame(fid: u8, idx: u32, bytes: &[u8]) -> Vec<u8> {
        chunk_frame_crc(fid, idx, crc32c(bytes), bytes)
    }

    /// crc 手工指定版（坏 crc 用例）。
    fn chunk_frame_crc(fid: u8, idx: u32, crc: u32, bytes: &[u8]) -> Vec<u8> {
        encode_frame(
            FrameType::Chunk,
            &encode_chunk(
                &ChunkHeader {
                    file_id: fid,
                    chunk_index: idx,
                    crc32c: crc,
                },
                bytes,
            ),
        )
        .unwrap()
    }

    fn done_frame(fid: u8) -> Vec<u8> {
        encode_frame(FrameType::Done, &encode_done(&Done { file_id: fid })).unwrap()
    }

    fn session_dir(root: &std::path::Path) -> PathBuf {
        root.join("sess-t4loop")
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// 消费引擎写出的下一帧（run_recv 返回时 server 半端已 drop，客户端读到帧后终至 EOF）。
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

    /// 新态全环（双文件各 1 分片）：空 BITMAP 序 → 每文件「DONE 触发的尾批 ACK →
    /// VERIFY ok」→ clean EOF；事件全序（SessionStarted…SessionDone）；转正序落地面
    /// （最终名在、.part 消失、verified 位已 commit）。
    #[tokio::test]
    async fn fresh_state_full_loop_promotes_both_files() {
        let root = temp_dir("fresh");
        let c0: Vec<u8> = (0..100u8).collect();
        let c1: Vec<u8> = (0..200u8).collect();
        let h = hello_for(&[&c0, &c1], CS);
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        client.write_all(&chunk_frame(0, 0, &c0)).await.unwrap();
        client.write_all(&done_frame(0)).await.unwrap();
        client.write_all(&chunk_frame(1, 0, &c1)).await.unwrap();
        client.write_all(&done_frame(1)).await.unwrap();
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
                files_verified: 2,
                bytes_total: 300,
                chunks_acked: 2,
                retransmits_seen: 0,
            }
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
        // 每文件恰一对：尾批 ACK（DONE 触发 flush）→ VERIFY(ok)
        for fid in [0u8, 1] {
            let (t, p) = next_frame(&mut client).await;
            assert_eq!(t, FrameType::Ack);
            assert_eq!(decode_ack(&p).unwrap().acks, vec![(fid, 0)]);
            let (t, p) = next_frame(&mut client).await;
            assert_eq!(t, FrameType::Verify);
            assert_eq!(
                decode_verify(&p).unwrap(),
                Verify {
                    file_id: fid,
                    ok: true
                }
            );
        }
        assert!(
            matches!(read_frame(&mut client, &mut Vec::new()).await, Ok(None)),
            "会话完成即对端干净收尾"
        );
        assert_eq!(
            *sink.0.lock().unwrap(),
            vec![
                RecvEvent::SessionStarted {
                    files: 2,
                    total_bytes: 300,
                },
                RecvEvent::FileProgress {
                    file_id: 0,
                    acked_in_file: 1,
                    total_in_file: 1,
                },
                RecvEvent::FileVerified { file_id: 0 },
                RecvEvent::FileProgress {
                    file_id: 1,
                    acked_in_file: 1,
                    total_in_file: 1,
                },
                RecvEvent::FileVerified { file_id: 1 },
                RecvEvent::SessionDone {
                    files_verified: 2,
                    bytes_total: 300,
                },
            ]
        );
        // 转正序（F6）落地面：最终名在、.part 消失、store verified 位已 commit
        let dir = session_dir(&root);
        assert_eq!(std::fs::read(dir.join("f0.bin")).unwrap(), c0);
        assert_eq!(std::fs::read(dir.join("f1.bin")).unwrap(), c1);
        assert!(!dir.join("f0.part").exists() && !dir.join("f1.part").exists());
        let store = RecvStore::open(&root, "sess-t4loop").unwrap();
        assert!(store.verified(0).unwrap() && store.verified(1).unwrap());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// BITMAP 帧 bytes 断言（任务钉定：encode 后 hex 比对——新态空位图形态）：
    /// 线上整帧（信封 [len BE][0x02] + payload）与本地构造 encode_frame∘encode_bitmap
    /// 逐字节 hex 恒等，钉死信封 len 语义/帧型字节/payload 字段集与键序全链路；
    /// 位图对账后全环照常收口（全环化适配：引擎不再在对账段后即返）。
    #[tokio::test]
    async fn bitmap_frame_bytes_exact_hex_new_state() {
        let root = temp_dir("hex");
        let c0: Vec<u8> = (0..100u8).collect();
        let h = hello_for(&[&c0], 1_048_576);
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        client.write_all(&chunk_frame(0, 0, &c0)).await.unwrap();
        client.write_all(&done_frame(0)).await.unwrap();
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

    /// 恢复态：预置位图库+对应 .part（等价上次会话断电前的 chunks 表/盘面）→ 同 HELLO
    /// 重入 → BITMAP 从 store 出（稀疏条目原样、contiguous 洞截断，FR-6.10）→ 对端只补
    /// 缺 → 全环收口（乱序 DONE：file1 位图已满先行 VERIFY）。
    #[tokio::test]
    async fn resume_state_bitmaps_from_store() {
        let root = temp_dir("resume");
        // file0：3 片（2 整片 + 100B 尾片），位图 {0,2} 洞在 1；file1：1 整片全收
        let c0 = pseudo_bytes(2 * MIB as usize + 100);
        let c1 = pseudo_bytes(MIB as usize);
        let h = hello_for(&[&c0, &c1], CS);
        {
            let mut store = RecvStore::open(&root, "sess-t4loop").unwrap();
            store.init_files(&h.files, CS).unwrap();
            store
                .record_chunk(0, 0, crc32c(&c0[0..MIB as usize]))
                .unwrap();
            store
                .record_chunk(0, 2, crc32c(&c0[2 * MIB as usize..]))
                .unwrap();
            store.record_chunk(1, 0, crc32c(&c1)).unwrap();
            let mut pf0 = PartFile::open(&root, "sess-t4loop", 0).unwrap();
            pf0.write_chunk(0, CS as u64, &c0[0..MIB as usize]).unwrap();
            pf0.write_chunk(2, CS as u64, &c0[2 * MIB as usize..])
                .unwrap();
            let mut pf1 = PartFile::open(&root, "sess-t4loop", 1).unwrap();
            pf1.write_chunk(0, CS as u64, &c1).unwrap();
        }
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        client.write_all(&done_frame(1)).await.unwrap();
        client
            .write_all(&chunk_frame(0, 1, &c0[MIB as usize..2 * MIB as usize]))
            .await
            .unwrap();
        client.write_all(&done_frame(0)).await.unwrap();
        let report = run_recv(
            server,
            root.clone(),
            None,
            RecvConfig::default(),
            VecSink::new(),
        )
        .await
        .unwrap();
        assert_eq!(
            report,
            RecvReport {
                files_verified: 2,
                bytes_total: MIB, // 只计本会话补传分片（口径：生命周期累计）
                chunks_acked: 1,
                retransmits_seen: 0,
            }
        );
        let bm0 = decode_bitmap(&next_frame(&mut client).await.1).unwrap();
        assert_eq!(
            bm0,
            Bitmap {
                file_id: 0,
                contiguous: 1,
                chunks: vec![
                    (0, crc32c(&c0[0..MIB as usize])),
                    (2, crc32c(&c0[2 * MIB as usize..]))
                ]
            },
            "恢复位图原样（0 号在而 idx1 洞 → contiguous=1，洞即断）"
        );
        let bm1 = decode_bitmap(&next_frame(&mut client).await.1).unwrap();
        assert_eq!(
            bm1,
            Bitmap {
                file_id: 1,
                contiguous: 1,
                chunks: vec![(0, crc32c(&c1))]
            },
            "连续区 contiguous=1"
        );
        // 乱序 DONE：file1 位图满 + DONE → 立即 VERIFY(1)；file0 补齐后尾批 ACK → VERIFY(0)
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert_eq!(
            decode_verify(&p).unwrap(),
            Verify {
                file_id: 1,
                ok: true
            }
        );
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Ack);
        assert_eq!(decode_ack(&p).unwrap().acks, vec![(0, 1)]);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert_eq!(
            decode_verify(&p).unwrap(),
            Verify {
                file_id: 0,
                ok: true
            }
        );
        assert_eq!(
            std::fs::read(session_dir(&root).join("f0.bin")).unwrap(),
            c0,
            "恢复面 + 补传合成原内容"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 半初始化库（open 后 init 前崩溃：db 在而 meta chunk_size 缺）= 新态重 init
    /// （判定表 None → Fresh 分支），init 后 files 表与 HELLO 清单一致，全环可收口。
    #[tokio::test]
    async fn half_initialized_db_without_meta_is_fresh() {
        let root = temp_dir("half-init");
        drop(RecvStore::open(&root, "sess-t4loop").unwrap()); // 只建库不 init
        let c0: Vec<u8> = (0..100u8).collect();
        let h = hello_for(&[&c0], 1_048_576);
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        client.write_all(&chunk_frame(0, 0, &c0)).await.unwrap();
        client.write_all(&done_frame(0)).await.unwrap();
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
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Ack, "DONE 触发的尾批 ACK 先于裁决");
        assert_eq!(decode_ack(&p).unwrap().acks, vec![(0, 0)]);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert_eq!(
            decode_verify(&p).unwrap(),
            Verify {
                file_id: 0,
                ok: true
            }
        );
        let store = RecvStore::open(&root, "sess-t4loop").unwrap();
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
            let mut store = RecvStore::open(&root, "sess-t4loop").unwrap();
            store
                .init_files(&hello_for(&[&[0u8; 100]], 1_048_576).files, 1_048_576)
                .unwrap();
        }
        let mut other = hello_for(&[&[0u8; 100]], 1_048_576);
        other.chunk_size = 2_097_152;
        let (mut client, server) = duplex_pair();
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
            let mut store = RecvStore::open(&root, "sess-t4loop").unwrap();
            store
                .init_files(&hello_for(&[&[0u8; 100]], 1_048_576).files, 1_048_576)
                .unwrap();
        }
        let mut other = hello_for(&[&[0u8; 100]], 1_048_576);
        other.files[0].size = 101;
        let (mut client, server) = duplex_pair();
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
            let mut store = RecvStore::open(&root, "sess-t4loop").unwrap();
            store
                .init_files(
                    &hello_for(&[&[0u8; 100], &[1u8; 100]], 1_048_576).files,
                    1_048_576,
                )
                .unwrap();
        }
        let other = hello_for(&[&[0u8; 100]], 1_048_576);
        let (mut client, server) = duplex_pair();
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
        let h = hello_for(&[&[0u8; 8]], 1_048_576);
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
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
            !root.join("sess-t4loop").exists(),
            "hint 校验先于落盘：不得建会话目录"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// HELLO 文件名撞 recv 会话内部件（recv.db / f*.part）= Protocol，且先于建库
    /// （validate 先于 RecvStore::open，open 即建库——root 零条目即证接线次序）。
    /// "recv.db" 过 wire C-3 全部拒则，ingest 层是该类名唯一拦截层：端到端经 run_recv
    /// 钉死接线，删 validate 调用行此用例必红（补单测直调盲区）。
    #[tokio::test]
    async fn conflicting_name_hello_rejected_before_db_creation() {
        let root = temp_dir("conflict-name");
        let mut h = hello_for(&[&[0u8; 100], &[1u8; 100]], CS);
        h.files[1].name = "recv.db".into();
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        let err = run_recv(
            server,
            root.clone(),
            None,
            RecvConfig::default(),
            VecSink::new(),
        )
        .await
        .unwrap_err();
        assert!(
            matches!(
                err,
                RecvError::Protocol(
                    "hello name collides with recv session internals (recv.db / f*.part)"
                )
            ),
            "got {err:?}"
        );
        assert_eq!(
            std::fs::read_dir(&root).unwrap().count(),
            0,
            "冲突名拒则先于建库：root 不得有任何落盘条目"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 首帧非 HELLO = Protocol；首帧前 clean EOF = Protocol（C-8 阶段序两面）。
    #[tokio::test]
    async fn first_frame_must_be_hello() {
        // 非 HELLO 帧起头
        let root = temp_dir("not-hello");
        let chunk = chunk_frame(0, 0, b"xx");
        let (mut client, server) = duplex_pair();
        client.write_all(&chunk).await.unwrap();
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
        let h = hello_for(&[&[0u8; 100], &[1u8; 200]], 1_048_576);
        let rows = vec![
            FileRow {
                file_id: 0,
                name: "f0.bin".into(),
                size: 100,
                blake3: blake3_hex(&[0u8; 100]),
                done: true,
                verified: false,
            },
            FileRow {
                file_id: 1,
                name: "f1.bin".into(),
                size: 200,
                blake3: blake3_hex(&[1u8; 200]),
                done: false,
                verified: true,
            },
        ];
        assert!(files_match(&rows, &h.files), "状态位漂移不得影响身份比对");
        assert!(!files_match(&rows[..1], &h.files), "文件数不符判不符");
    }

    // ---- T4 核心面单测（场景全集归 T5）----

    /// CRC 错拒（C-4 校验责任在接收端写入前）：坏 crc 分片 = ProtocolNote + 丢弃
    /// （不入位图不发 ACK）→ 重传补齐过 → retransmits_seen 计「crc 错后重传补齐」
    /// （report.rs 口径第二形态），位图仅一条。
    #[tokio::test]
    async fn crc_mismatch_dropped_then_retransmit_completes() {
        let root = temp_dir("crc");
        let good: Vec<u8> = (0..16u8).collect();
        let h = hello_for(&[&good], CS);
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        // 坏 crc：载荷如实、头部 crc 篡改（镜像线上位翻转形态）
        client
            .write_all(&chunk_frame_crc(0, 0, 0xdead_beef, &good))
            .await
            .unwrap();
        client.write_all(&chunk_frame(0, 0, &good)).await.unwrap();
        client.write_all(&done_frame(0)).await.unwrap();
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
                files_verified: 1,
                bytes_total: 16,
                chunks_acked: 1,
                retransmits_seen: 1,
            },
            "重传补齐计 retransmits_seen（不计 chunks_acked 二次——首片从未入账）"
        );
        let (t, _) = next_frame(&mut client).await; // BITMAP
        assert_eq!(t, FrameType::Bitmap);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Ack);
        assert_eq!(
            decode_ack(&p).unwrap().acks,
            vec![(0, 0)],
            "恰一条 ACK：坏 crc 分片从未入批"
        );
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert_eq!(
            decode_verify(&p).unwrap(),
            Verify {
                file_id: 0,
                ok: true
            }
        );
        let notes = sink
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|ev| matches!(ev, RecvEvent::ProtocolNote(_)))
            .count();
        assert_eq!(notes, 1, "坏 crc 恰一条 ProtocolNote");
        let store = RecvStore::open(&root, "sess-t4loop").unwrap();
        assert_eq!(
            store.bitmap(0).unwrap(),
            vec![(0, crc32c(&good))],
            "位图仅含通过复算的分片"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 界判定拒（§9-0 F4 两形态 + DONE 面）：file_id 越清单域 / chunk_index 越分片总数
    /// / DONE file_id 越域，各自 = Protocol 关闭会话（会话层判定先于 crc/落盘）。
    #[tokio::test]
    async fn out_of_bounds_frames_close_session() {
        // 形态一：file_id ≥ files.len()
        let root = temp_dir("oor-fid");
        let h = hello_for(&[&[0u8; 100]], 1_048_576);
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        client
            .write_all(&chunk_frame(5, 0, &[0u8; 16]))
            .await
            .unwrap();
        let err = run_recv(server, root, None, RecvConfig::default(), VecSink::new())
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            RecvError::Protocol("chunk file_id out of range")
        ));

        // 形态二：chunk_index ≥ ceil(size/chunk_size) = 1
        let root = temp_dir("oor-idx");
        let h = hello_for(&[&[0u8; 100]], 1_048_576);
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        client
            .write_all(&chunk_frame(0, 1, &[0u8; 16]))
            .await
            .unwrap();
        let err = run_recv(server, root, None, RecvConfig::default(), VecSink::new())
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            RecvError::Protocol("chunk_index beyond chunk count")
        ));

        // DONE 面：file_id 越域同判 Protocol
        let root = temp_dir("oor-done");
        let h = hello_for(&[&[0u8; 100]], 1_048_576);
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        client.write_all(&done_frame(9)).await.unwrap();
        let err = run_recv(server, root, None, RecvConfig::default(), VecSink::new())
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            RecvError::Protocol("done file_id out of range")
        ));

        // C-8 阶段序：传输期对端发非 CHUNK/DONE 帧（BITMAP 下行方向仅本端发出）= Protocol
        let root = temp_dir("bad-type");
        let h = hello_for(&[&[0u8; 100]], 1_048_576);
        let stray = encode_frame(
            FrameType::Bitmap,
            &aerofold_wire::transfer::encode_bitmap(&Bitmap {
                file_id: 0,
                contiguous: 0,
                chunks: vec![],
            }),
        )
        .unwrap();
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        client.write_all(&stray).await.unwrap();
        let err = run_recv(server, root, None, RecvConfig::default(), VecSink::new())
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            RecvError::Protocol("unexpected frame type in transfer phase")
        ));
    }

    /// 重复分片幂等（C-4「已确认者直接重ack不重写」/ C-9 场景⑤）：第二条计
    /// retransmits_seen（位图已列分片再到达）+ 补 ACK，.part 只写一次、位图一条。
    #[tokio::test]
    async fn duplicate_chunk_reacked_not_rewritten() {
        let root = temp_dir("dup");
        let good: Vec<u8> = (0..16u8).collect();
        let h = hello_for(&[&good], CS);
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        client.write_all(&chunk_frame(0, 0, &good)).await.unwrap();
        client.write_all(&chunk_frame(0, 0, &good)).await.unwrap();
        client.write_all(&done_frame(0)).await.unwrap();
        let report = run_recv(
            server,
            root.clone(),
            None,
            RecvConfig::default(),
            VecSink::new(),
        )
        .await
        .unwrap();
        assert_eq!(
            report,
            RecvReport {
                files_verified: 1,
                bytes_total: 32, // 再确认与 chunks_acked 同账（report.rs 口径）
                chunks_acked: 2,
                retransmits_seen: 1,
            }
        );
        let (t, _) = next_frame(&mut client).await; // BITMAP
        assert_eq!(t, FrameType::Bitmap);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Ack);
        assert_eq!(
            decode_ack(&p).unwrap().acks,
            vec![(0, 0), (0, 0)],
            "重复分片逐条补 ACK（C-6 发端重复条目容忍面）"
        );
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert!(decode_verify(&p).unwrap().ok);
        assert_eq!(
            std::fs::read(session_dir(&root).join("f0.bin")).unwrap(),
            good,
            "盘面只写一次：文件长 = 单分片（重复到达不重写）"
        );
        let store = RecvStore::open(&root, "sess-t4loop").unwrap();
        assert_eq!(store.bitmap(0).unwrap().len(), 1, "位图仅一条");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 残批 flush（<16 条到 DONE，F3）：攒 3 条（远小于 ack_batch_n=16）后 DONE 触发
    /// VERIFY 前尾批冲线——恰一帧 ACK 携全部 3 条。
    #[tokio::test]
    async fn partial_batch_flushed_before_verify() {
        let root = temp_dir("tail");
        let good = pseudo_bytes(2 * MIB as usize + 48); // 3 片：2 整片 + 48B 尾片
        let h = hello_for(&[&good], CS);
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        let cuts = [0usize, MIB as usize, 2 * MIB as usize, good.len()];
        for i in 0..3u32 {
            client
                .write_all(&chunk_frame(
                    0,
                    i,
                    &good[cuts[i as usize]..cuts[i as usize + 1]],
                ))
                .await
                .unwrap();
        }
        client.write_all(&done_frame(0)).await.unwrap();
        let report = run_recv(
            server,
            root.clone(),
            None,
            RecvConfig::default(),
            VecSink::new(),
        )
        .await
        .unwrap();
        assert_eq!(report.chunks_acked, 3);
        let (t, _) = next_frame(&mut client).await; // BITMAP
        assert_eq!(t, FrameType::Bitmap);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Ack);
        assert_eq!(
            decode_ack(&p).unwrap().acks,
            vec![(0, 0), (0, 1), (0, 2)],
            "尾批残批随 VERIFY 前冲线，单帧携 3 条"
        );
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert!(decode_verify(&p).unwrap().ok);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 批量触发（双触发之一）：ack_batch_n=2，攒满即冲——ACK(2) 在第 2/第 4 片后各出
    /// 一帧，DONE 时尾批已空不再出帧。
    #[tokio::test]
    async fn batch_full_flushes_at_threshold() {
        let root = temp_dir("batch");
        let good = pseudo_bytes(3 * MIB as usize + 64); // 4 片：3 整片 + 64B 尾片
        let h = hello_for(&[&good], CS);
        let cfg = RecvConfig {
            ack_batch_n: 2,
            ..RecvConfig::default()
        };
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        let cuts = [
            0usize,
            MIB as usize,
            2 * MIB as usize,
            3 * MIB as usize,
            good.len(),
        ];
        for i in 0..4u32 {
            client
                .write_all(&chunk_frame(
                    0,
                    i,
                    &good[cuts[i as usize]..cuts[i as usize + 1]],
                ))
                .await
                .unwrap();
        }
        client.write_all(&done_frame(0)).await.unwrap();
        run_recv(server, root.clone(), None, cfg, VecSink::new())
            .await
            .unwrap();
        let (t, _) = next_frame(&mut client).await; // BITMAP
        assert_eq!(t, FrameType::Bitmap);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Ack);
        assert_eq!(decode_ack(&p).unwrap().acks, vec![(0, 0), (0, 1)]);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Ack);
        assert_eq!(decode_ack(&p).unwrap().acks, vec![(0, 2), (0, 3)]);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert!(decode_verify(&p).unwrap().ok);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 间隔触发（双触发之二，虚拟时钟 pause+advance 驱动，禁真实长睡）：批内 1 条
    /// （<16）且无 DONE，ACK 只能来自 ack_flush_interval 到期臂。
    #[tokio::test(start_paused = true)]
    async fn ack_timer_flushes_partial_batch() {
        let root = temp_dir("timer");
        let good: Vec<u8> = (0..16u8).collect();
        let h = hello_for(&[&good], CS);
        let (mut client, server) = duplex_pair();
        let task = tokio::spawn(run_recv(
            server,
            root.clone(),
            None,
            RecvConfig::default(),
            VecSink::new(),
        ));
        client.write_all(&hello_frame(&h)).await.unwrap();
        let (t, _) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Bitmap);
        client.write_all(&chunk_frame(0, 0, &good)).await.unwrap();
        // 步进虚拟时钟直到 ACK 出线（引擎 1s 死线在虚拟时轴上到点）：零长虚拟超时包
        // read_frame——有帧即读回，无帧即 Elapsed 续步（paused 时钟下 try_read 不可用，
        // 超时面同吃虚拟时轴）
        let mut buf = Vec::new();
        let mut steps = 0;
        let (ft, payload) = loop {
            tokio::time::advance(Duration::from_millis(100)).await;
            match tokio::time::timeout(Duration::from_millis(1), read_frame(&mut client, &mut buf))
                .await
            {
                Ok(Ok(Some(frame))) => break frame,
                Ok(Ok(None)) => panic!("unexpected EOF"),
                Ok(Err(e)) => panic!("{e}"),
                Err(_) => {
                    steps += 1;
                    assert!(steps < 200, "ack timer never fired");
                }
            }
        };
        assert_eq!(ft, FrameType::Ack);
        assert_eq!(
            decode_ack(&payload).unwrap().acks,
            vec![(0, 0)],
            "间隔臂冲出残批（批未满、无 DONE——唯一触发源 = 定时臂）"
        );
        client.write_all(&done_frame(0)).await.unwrap();
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert!(decode_verify(&p).unwrap().ok);
        let report = task.await.unwrap().unwrap();
        assert_eq!(report.chunks_acked, 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 复算保活分段（§9-0 F3 / C-8）：rehash_segment_bytes 缩值至 4，10 字节 .part =
    /// 3 段（4+4+2）→ 段间恰 2 帧空 ACK（末段短不发——VERIFY 帧随即出任保活）。
    #[tokio::test]
    async fn rehash_keepalive_empty_acks_between_segments() {
        let root = temp_dir("keepalive");
        let good: Vec<u8> = (0..10u8).collect(); // 1 片 10 字节
        let h = hello_for(&[&good], CS);
        let cfg = RecvConfig {
            rehash_segment_bytes: 4,
            ..RecvConfig::default()
        };
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        client.write_all(&chunk_frame(0, 0, &good)).await.unwrap();
        client.write_all(&done_frame(0)).await.unwrap();
        run_recv(server, root.clone(), None, cfg, VecSink::new())
            .await
            .unwrap();
        let (t, _) = next_frame(&mut client).await; // BITMAP
        assert_eq!(t, FrameType::Bitmap);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Ack);
        assert_eq!(decode_ack(&p).unwrap().acks, vec![(0, 0)], "尾批残批先行");
        // 段间空 ACK ×2（段边界保活，空批量合法 C-6）
        for _ in 0..2 {
            let (t, p) = next_frame(&mut client).await;
            assert_eq!(t, FrameType::Ack);
            assert!(
                decode_ack(&p).unwrap().acks.is_empty(),
                "复算段间保活 = 空 ACK 帧"
            );
        }
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert!(decode_verify(&p).unwrap().ok);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// VERIFY 失败环（C-7 重传周期）：首轮内容错 → VERIFY(false) + 紧跟刷新 BITMAP
    /// （空 chunks）→ 对端按位图全量补传 → 再 DONE → VERIFY(true)，终盘内容为真。
    #[tokio::test]
    async fn verify_fail_refreshes_bitmap_then_second_pass_ok() {
        let root = temp_dir("vfail");
        let good = pseudo_bytes(MIB as usize + 32); // 2 片：整片 + 32B 尾片
        let bad = vec![0u8; good.len()]; // HELLO blake3 锚 good，首轮发 bad = 必然复算失败
        let h = hello_for(&[&good], CS);
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        client
            .write_all(&chunk_frame(0, 0, &bad[0..MIB as usize]))
            .await
            .unwrap();
        client
            .write_all(&chunk_frame(0, 1, &bad[MIB as usize..]))
            .await
            .unwrap();
        client.write_all(&done_frame(0)).await.unwrap();
        let sink = SharedSink::default();
        let run = tokio::spawn(run_recv(
            server,
            root.clone(),
            None,
            RecvConfig::default(),
            sink.clone(),
        ));
        let (t, _) = next_frame(&mut client).await; // BITMAP（空）
        assert_eq!(t, FrameType::Bitmap);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Ack);
        assert_eq!(
            decode_ack(&p).unwrap().acks,
            vec![(0, 0), (0, 1)],
            "尾批先冲"
        );
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert_eq!(
            decode_verify(&p).unwrap(),
            Verify {
                file_id: 0,
                ok: false
            },
            "内容错 = 复算失败裁决"
        );
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Bitmap);
        let refreshed = decode_bitmap(&p).unwrap();
        assert_eq!(
            refreshed,
            Bitmap {
                file_id: 0,
                contiguous: 0,
                chunks: vec![]
            },
            "ok=false 后必须紧跟刷新 BITMAP（C-7 最小形态 = 空 chunks）"
        );
        client
            .write_all(&chunk_frame(0, 0, &good[0..MIB as usize]))
            .await
            .unwrap();
        client
            .write_all(&chunk_frame(0, 1, &good[MIB as usize..]))
            .await
            .unwrap();
        client.write_all(&done_frame(0)).await.unwrap();
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Ack);
        assert_eq!(decode_ack(&p).unwrap().acks, vec![(0, 0), (0, 1)]);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert!(decode_verify(&p).unwrap().ok);
        let report = run.await.unwrap().unwrap();
        assert_eq!(
            report,
            RecvReport {
                files_verified: 1,
                bytes_total: 2 * good.len() as u64, // 两轮各全量（重收环内再确认计入）
                chunks_acked: 4,
                retransmits_seen: 0,
            }
        );
        assert_eq!(
            std::fs::read(session_dir(&root).join("f0.bin")).unwrap(),
            good,
            "重收环后终盘内容为真"
        );
        let events = sink.0.lock().unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|ev| matches!(ev, RecvEvent::FileVerified { file_id: 0 }))
                .count(),
            1,
            "恰一次 FileVerified（转正只在 ok 路径）"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 重收环周期上界：retry_max=1，两轮均复算失败 → 第二轮裁决帧后 VerifyFailed{file_id}
    /// （刷新 BITMAP 只在继续周期时发——终错即关会话）。
    #[tokio::test]
    async fn verify_retry_exhausted_is_verify_failed() {
        let root = temp_dir("vfail-max");
        let good_anchor = vec![1u8; MIB as usize + 32]; // HELLO 锚全 1；两轮全发全 0 = 必败
        let bad = vec![0u8; good_anchor.len()];
        let h = hello_for(&[&good_anchor], CS);
        let cfg = RecvConfig {
            retry_max: 1,
            ..RecvConfig::default()
        };
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        client
            .write_all(&chunk_frame(0, 0, &bad[0..MIB as usize]))
            .await
            .unwrap();
        client
            .write_all(&chunk_frame(0, 1, &bad[MIB as usize..]))
            .await
            .unwrap();
        client.write_all(&done_frame(0)).await.unwrap();
        let run = tokio::spawn(run_recv(server, root, None, cfg, VecSink::new()));
        let (t, _) = next_frame(&mut client).await; // BITMAP
        assert_eq!(t, FrameType::Bitmap);
        let (t, _) = next_frame(&mut client).await; // 尾批 ACK
        assert_eq!(t, FrameType::Ack);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert!(!decode_verify(&p).unwrap().ok);
        let (t, _) = next_frame(&mut client).await; // 刷新 BITMAP（周期 1 继续）
        assert_eq!(t, FrameType::Bitmap);
        client
            .write_all(&chunk_frame(0, 0, &bad[0..MIB as usize]))
            .await
            .unwrap();
        client
            .write_all(&chunk_frame(0, 1, &bad[MIB as usize..]))
            .await
            .unwrap();
        client.write_all(&done_frame(0)).await.unwrap();
        let (t, _) = next_frame(&mut client).await; // 尾批 ACK
        assert_eq!(t, FrameType::Ack);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert!(!decode_verify(&p).unwrap().ok);
        let err = run.await.unwrap().unwrap_err();
        assert!(
            matches!(err, RecvError::VerifyFailed { file_id: 0 }),
            "got {err:?}"
        );
    }

    /// 恢复幂等分支二（partfile.rs T2 崩溃窗对偶）：rename 已消费 .part 而 verified
    /// commit 未及 → 最终名在且 .part 已失 → 以最终名事实续判补 commit + 补发 ok 裁决。
    #[tokio::test]
    async fn recovery_final_present_part_missing_commits_verified() {
        let root = temp_dir("rec-final");
        let good: Vec<u8> = (0..16u8).collect();
        let h = hello_for(&[&good], CS);
        {
            // 断电面：位图满 + done=1 + verified=0；.part 已被 rename 消费，最终名在
            let mut store = RecvStore::open(&root, "sess-t4loop").unwrap();
            store.init_files(&h.files, CS).unwrap();
            store.record_chunk(0, 0, crc32c(&good)).unwrap();
            store.set_done(0).unwrap();
            std::fs::write(session_dir(&root).join("f0.bin"), &good).unwrap();
        }
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        client.write_all(&done_frame(0)).await.unwrap();
        run_recv(
            server,
            root.clone(),
            None,
            RecvConfig::default(),
            VecSink::new(),
        )
        .await
        .unwrap();
        let (t, p) = next_frame(&mut client).await; // BITMAP（满，从 store 出）
        assert_eq!(t, FrameType::Bitmap);
        assert_eq!(decode_bitmap(&p).unwrap().chunks.len(), 1);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert!(decode_verify(&p).unwrap().ok);
        let store = RecvStore::open(&root, "sess-t4loop").unwrap();
        assert!(store.verified(0).unwrap(), "事实续判补 commit");
        assert_eq!(
            std::fs::read(session_dir(&root).join("f0.bin")).unwrap(),
            good,
            "最终文件原样（未复算未重写）"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 恢复幂等分支一（F6）：verified=1 且 .part 在 → 补 rename；verified=1 且 .part 已
    /// 失（最终名在）→ 跳过。两形态各补发 ok 裁决帧（对端恰等一对 DONE→VERIFY）。
    #[tokio::test]
    async fn recovery_verified_idempotent_rename_and_skip() {
        let good: Vec<u8> = (0..16u8).collect();

        // 形态一：verified=1 + .part 在 → 补 rename（.part 内容转正）
        let root = temp_dir("rec-part");
        let h = hello_for(&[&good], CS);
        {
            let mut store = RecvStore::open(&root, "sess-t4loop").unwrap();
            store.init_files(&h.files, CS).unwrap();
            store.record_chunk(0, 0, crc32c(&good)).unwrap();
            store.set_done(0).unwrap();
            store.set_verified(0).unwrap();
            std::fs::write(session_dir(&root).join("f0.part"), &good).unwrap();
        }
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        client.write_all(&done_frame(0)).await.unwrap();
        run_recv(
            server,
            root.clone(),
            None,
            RecvConfig::default(),
            VecSink::new(),
        )
        .await
        .unwrap();
        let (t, _) = next_frame(&mut client).await; // BITMAP
        assert_eq!(t, FrameType::Bitmap);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert!(decode_verify(&p).unwrap().ok);
        assert!(
            !session_dir(&root).join("f0.part").exists(),
            "补 rename 消费 .part"
        );
        assert_eq!(
            std::fs::read(session_dir(&root).join("f0.bin")).unwrap(),
            good
        );
        let _ = std::fs::remove_dir_all(&root);

        // 形态二：verified=1 + .part 已失 + 最终名在 → 跳过（终盘不动）
        let root = temp_dir("rec-skip");
        let h = hello_for(&[&good], CS);
        {
            let mut store = RecvStore::open(&root, "sess-t4loop").unwrap();
            store.init_files(&h.files, CS).unwrap();
            store.record_chunk(0, 0, crc32c(&good)).unwrap();
            store.set_done(0).unwrap();
            store.set_verified(0).unwrap();
            std::fs::write(session_dir(&root).join("f0.bin"), &good).unwrap();
        }
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        client.write_all(&done_frame(0)).await.unwrap();
        run_recv(
            server,
            root.clone(),
            None,
            RecvConfig::default(),
            VecSink::new(),
        )
        .await
        .unwrap();
        let (t, _) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Bitmap);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert!(decode_verify(&p).unwrap().ok);
        assert_eq!(
            std::fs::read(session_dir(&root).join("f0.bin")).unwrap(),
            good,
            "verified=1 且 .part 已失：跳过 rename，终盘原样"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// verified 幂等卫（U-R-01 终审 P3，脚本 sender 形态）：file0 verified 后、file1
    /// 未完时（remaining>0 环仍在读帧）非合规对端重发 DONE{0}——不二次 complete_file
    /// （双扣 remaining 会令环提前收口漏收 file1）、恰一对 ACK→VERIFY 零多余裁决帧、
    /// 报告 files_verified 按 verified 位实数。
    #[tokio::test]
    async fn resend_done_after_verified_is_idempotent() {
        let root = temp_dir("done-dup");
        let c0: Vec<u8> = (0..100u8).collect();
        let c1: Vec<u8> = (100..200u8).collect();
        let h = hello_for(&[&c0, &c1], CS);
        let (mut client, server) = duplex_pair();
        client.write_all(&hello_frame(&h)).await.unwrap();
        client.write_all(&chunk_frame(0, 0, &c0)).await.unwrap();
        client.write_all(&done_frame(0)).await.unwrap();
        // 重发 DONE{0} 必须此刻入队：file0 已 verified 而 file1 未到——卫缺席时此帧
        // 触发二次 complete_file，remaining 提前归零、file1 数据被弃
        client.write_all(&done_frame(0)).await.unwrap();
        client.write_all(&chunk_frame(1, 0, &c1)).await.unwrap();
        client.write_all(&done_frame(1)).await.unwrap();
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
                files_verified: 2,
                bytes_total: 200,
                chunks_acked: 2,
                retransmits_seen: 0,
            },
            "remaining 不双扣：file1 照常收口，files_verified 按 verified 位实数"
        );
        let (t, _) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Bitmap);
        let (t, _) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Bitmap);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Ack);
        assert_eq!(decode_ack(&p).unwrap().acks, vec![(0, 0)]);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert_eq!(decode_verify(&p).unwrap().file_id, 0);
        // 卫缺席时此处 = 第二帧 VERIFY(0)（分支一补裁决）而非 file1 的尾批 ACK
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Ack);
        assert_eq!(decode_ack(&p).unwrap().acks, vec![(1, 0)]);
        let (t, p) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Verify);
        assert_eq!(decode_verify(&p).unwrap().file_id, 1);
        assert!(
            matches!(read_frame(&mut client, &mut Vec::new()).await, Ok(None)),
            "重发 DONE 零帧回（静默吞），线上无多余裁决帧"
        );
        assert_eq!(
            sink.0
                .lock()
                .unwrap()
                .iter()
                .filter(|ev| matches!(ev, RecvEvent::FileVerified { file_id: 0 }))
                .count(),
            1,
            "重发 DONE 不得二次 complete_file（FileVerified{{0}} 恰一次）"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 会话中途对端 clean EOF = Protocol（非首帧前的合法收尾——会话已成立，弃会话即违例）。
    #[tokio::test]
    async fn clean_eof_mid_session_is_protocol() {
        let root = temp_dir("eof-mid");
        let h = hello_for(&[&[1u8, 2, 3]], 1_048_576);
        let (mut client, server) = duplex_pair();
        let task = tokio::spawn(run_recv(
            server,
            root,
            None,
            RecvConfig::default(),
            VecSink::new(),
        ));
        client.write_all(&hello_frame(&h)).await.unwrap();
        let (t, _) = next_frame(&mut client).await;
        assert_eq!(t, FrameType::Bitmap);
        drop(client);
        let err = task.await.unwrap().unwrap_err();
        assert!(matches!(
            err,
            RecvError::Protocol("stream closed before session complete")
        ));
    }

    /// SEC-01 冲突名拒则：HELLO name 命中会话目录内部件（recv.db 家族 / f{数字}.part，
    /// ASCII 大小写不敏感）= Protocol 会话错；近界合法名不误伤。
    #[test]
    fn validate_hello_names_rejects_session_internal_names() {
        let mk = |name: &str| HelloFile {
            file_id: 0,
            name: name.to_owned(),
            size: 1,
            blake3: "0".repeat(64),
        };
        for bad in [
            "recv.db",
            "RECV.DB",
            "recv.db-wal",
            "recv.db-shm",
            "f0.part",
            "F9.PART",
            "f123.part",
        ] {
            assert!(
                matches!(
                    validate_hello_names(&[mk(bad)]),
                    Err(RecvError::Protocol(_))
                ),
                "{bad} 应拒"
            );
        }
        for good in [
            "a.bin",
            "f.part",
            "f0.part.bak",
            "报告.txt",
            "recvdb",
            "recv.dbx",
        ] {
            assert!(validate_hello_names(&[mk(good)]).is_ok(), "{good} 应合法");
        }
    }
}
