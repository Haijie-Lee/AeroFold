//! 会话核心：HELLO → BITMAP 对账 → 窗口化推送 → 写穿透 ACK → 指数退避重传 → DONE/VERIFY
//! 全环（C-8 阶段序 + C-9/C-10 恢复语义 + C-11 错误面 / C-12 事件面）。
//!
//! 并发形态（T7 钉死）：**单任务 select!**——读帧 / 发送 / 超时 tick 三臂 + VERIFY 等待与
//! 刷新位图两根死线臂，状态全在 [`SendSession`] 本体，禁 spawn 多任务共享态（确定性可测，
//! 虚拟时钟直驱）。两处取消安全裁定：
//! 1. `read_frame` 多段 await 不可取消——读 fut 跨循环 `Box::pin` 复用，仅在完整收帧后重建。
//!    若把 read_frame 直接塞进 select!，其他臂先就绪时未完成 fut 被丢弃，已消费的头字节
//!    随之丢失，帧界被撕裂；
//! 2. 流经 [`tokio::io::split`] 分半——分片 1MiB ≫ duplex 64KiB 缓冲，`write_all` 必然
//!    多轮 poll，若被 select! 取消则线上残留半截帧（后续重发会拼接成乱码帧）；放臂体内
//!    await 后 select 选中臂完整执行不被取消，且读写借用分离使读 fut 得以跨 select 存活。
//!
//! 文件推进策略：**串行按 file_id**（当前文件 verify 通过才推进下一个）= C-8「低 file_id
//! 优先」的确定性落法；窗口计数控每文件 in-flight ≤ window（多文件窗口独立账）。
//!
//! 报备（编排者预裁定）：FileEntry 不承载 session_id（清单 = 纯文件快照），故 [`run_send`]
//! 以独立入参接收 session_id——U-C-03 按名接线。
//!
//! 事件先后（T6 钉死）：[`SendEvent::SessionStarted`] 于 HELLO 写出后即发；
//! [`SendEvent::ResumedFromState`] 于 BITMAP 收齐后发——skipped = |acked ∩ 对端 BITMAP|
//! 须位图到齐才可计，本实现直接后发带真值。

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::ready;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

use aerofold_frameio::{read_frame, write_frame, FrameReader};
use aerofold_wire::transfer::{
    decode_ack, decode_bitmap, decode_verify, encode_chunk, encode_done, encode_hello, AckBatch,
    Bitmap, ChunkHeader, Done, FrameType, Hello, HelloFile, Verify,
};
use crc::{Crc, CRC_32_ISCSI};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::Instant;

use crate::cache::MirrorCache;
use crate::config::SendConfig;
// codec_err = U-R-01 收编后自 frame_io.rs 迁址 error.rs；FrameError→SendError 映射集中
// 走 error.rs 的 From impl（plan §4 C-2），本文件 `?`/`into()` 调用点零散映射禁新增。
use crate::error::{codec_err, SendError};
use crate::event::{EventSink, SendEvent};
use crate::manifest::FileEntry;
use crate::report::SendReport;
use crate::state::{hex_lower, FileState, SessionState};

/// 超时扫描周期（plan T7 逐字 250ms）。
const SCAN_TICK: Duration = Duration::from_millis(250);

/// CRC-32/Castagnoli（C-4：crc crate CRC_32_ISCSI；禁 crc32fast=IEEE 多项式静默分叉，彩排 F2）。
fn crc32c(bytes: &[u8]) -> u32 {
    Crc::<u32>::new(&CRC_32_ISCSI).checksum(bytes)
}

/// C-8 退避：第 n 次重试前等待 min(2^(n-1), 30) 秒（n 从 1 起，序列 1/2/4/8/16/30/30/30）。
/// checked_shl 兜 n 域上溢（调用方 n ≤ retry_max+1，此处仍防御性封顶）。
fn backoff_delay(n: u32) -> Duration {
    let secs = 1u64
        .checked_shl(n.saturating_sub(1))
        .unwrap_or(u64::MAX)
        .min(30);
    Duration::from_secs(secs)
}

/// mtime → unix 毫秒（早于纪元/不可读 = None → 判「源不新鲜」，与 manifest 快照口径同源）。
fn mtime_ms(m: &std::fs::Metadata) -> Option<u64> {
    m.modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as u64)
}

/// 分片总数 = ceil(size / chunk_size)（C-4 越界判定的上界；size ≥ 1 由清单层校验保证）。
fn chunk_count(size: u64, chunk_size: u32) -> u64 {
    size.div_ceil(u64::from(chunk_size))
}

/// 第 chunk_index 分片的字节长（末分片可短，C-4）。
fn chunk_len(size: u64, chunk_index: u32, chunk_size: u32) -> u64 {
    (size - u64::from(chunk_index) * u64::from(chunk_size)).min(u64::from(chunk_size))
}

/// 从源文件读指定分片区间（调用方已复核源新鲜度；short read 视为源失格上抛 io 错）。
fn read_source_chunk(
    source: &Path,
    size: u64,
    chunk_index: u32,
    chunk_size: u32,
) -> std::io::Result<Vec<u8>> {
    let offset = u64::from(chunk_index) * u64::from(chunk_size);
    let mut f = std::fs::File::open(source)?;
    f.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0u8; chunk_len(size, chunk_index, chunk_size) as usize];
    f.read_exact(&mut buf)?;
    Ok(buf)
}

/// 单文件传输态（下标 = file_id；build_manifest 保证 file_id == 数组下标）。
#[derive(Default)]
struct FileXfer {
    /// 待传队列（chunk_index 升序；VERIFY-fail 刷新时整体重建）。
    pending: VecDeque<u32>,
    /// 已发未 ACK（值含发送时刻/已重试次数/退避到期点——C-8 计时面）。
    inflight: HashMap<u32, Inflight>,
    /// 本轮已确认分片（含 prior 预填；刷新位图到达时按对端权威重置）。
    acked: HashSet<u32>,
    /// DONE 已发、等 VERIFY（防重复 DONE；刷新后复位）。
    done_sent: bool,
    /// VERIFY-fail 周期数（C-7：> retry_max = VerifyFailed）。
    verify_fails: u32,
}

/// 在途分片计时体（C-8）。**不含重试计数**——计数挂 [`SendSession::retries`]（按
/// (file_id, chunk_index) 独立），本表可被 VERIFY 刷新周期整表清空而不伤计数（C-8：
/// VERIFY 周期不改变分片级计数）。
#[derive(Debug, Clone, Copy)]
struct Inflight {
    /// 最近一次发出时刻（虚拟时钟面；超时与退避全以此推算）。
    sent_at: Instant,
    /// 退避等待到期点（Some = 超时已判、等退避到点重发）。
    backoff_until: Option<Instant>,
}

/// 会话阶段（推送环主循环的臂开关面）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// 推送/ACK 交织（发送臂开放）。
    Pushing,
    /// DONE 已发等 VERIFY：任何合法帧重置计时（C-8 空 ACK 保活语义）。
    VerifyWait { deadline: Instant },
    /// VERIFY ok=false 后等刷新 BITMAP：复用 bitmap_wait_timeout 死线，不重置。
    BitmapRefresh { deadline: Instant },
}

/// 发送会话状态承载（状态全在本体：推送环以单任务 select! 驱动本体方法，不 spawn 共享态）。
pub struct SendSession {
    session_id: String,
    manifest: Vec<FileEntry>,
    prior: Option<SessionState>,
    cache: MirrorCache,
    config: SendConfig,
    sink: Box<dyn EventSink>,
    /// C-10 工作态（prior 克隆或全新）；每次 ACK 帧处理与状态变迁后 store_atomic。
    state: SessionState,
    /// 每文件传输态（对账完成后填充；下标 = file_id）。
    xfer: Vec<FileXfer>,
    /// 当前推进文件下标（串行按 file_id，见模块 doc）。
    current: usize,
    phase: Phase,
    /// 分片级重试计数（C-8）：(file_id, chunk_index) → 已重发次数。独立于 in-flight 表
    /// 存活——inflight 会被刷新位图周期整表清空，计数只在分片确认（ACK 或位图并入确认集）
    /// 时清零（终审 Fix-1：计数迁出 inflight，防 push_chunk 覆盖归零 / apply_bitmap 整表清空）。
    retries: HashMap<(u8, u32), u32>,
    /// 进程内已镜像分片（C-9 首读镜像判重——重传期同一分片不反复重写镜像）。
    mirrored: HashSet<(u8, u32)>,
    report: SendReport,
}

impl SendSession {
    /// 组装会话（sink 装箱：run_send 吃 `impl EventSink`，本体统一持 trait 对象）。
    pub fn new(
        session_id: &str,
        manifest: Vec<FileEntry>,
        cache: MirrorCache,
        prior: Option<SessionState>,
        config: SendConfig,
        sink: Box<dyn EventSink>,
    ) -> Self {
        // C-10 工作态：prior 克隆即续跑（acked 预填随之），否则全新会话态
        let state = match &prior {
            Some(p) => p.clone(),
            None => SessionState::new(
                session_id,
                config.chunk_size,
                manifest.iter().map(FileState::from_entry).collect(),
            ),
        };
        let report = SendReport {
            files: manifest.len(),
            chunks_confirmed: 0,
            bytes_confirmed: 0,
            retransmits: 0,
            from_cache: 0,
            events_dropped: 0,
        };
        SendSession {
            session_id: session_id.to_string(),
            manifest,
            prior,
            cache,
            config,
            sink,
            state,
            xfer: Vec::new(),
            current: 0,
            phase: Phase::Pushing,
            retries: HashMap::new(),
            mirrored: HashSet::new(),
            report,
        }
    }

    /// 清单总字节（C-9 需求基项）。
    fn total_bytes(&self) -> u64 {
        self.manifest.iter().map(|e| e.size).sum()
    }

    /// ① 准备段空间守门（C-9 核减公式）：need = 清单总字节 − 已镜像字节。
    /// 核减防断点恢复双计（CacheLowSpace 恰是不清理例外——双计会越恢复越死锁）。
    fn prepare_space(&self) -> Result<(), SendError> {
        let need = self
            .total_bytes()
            .saturating_sub(self.cache.mirrored_bytes()?);
        self.cache.ensure_space(need)
    }

    /// ② 恢复一致性（C-10）：prior 有值时先核 session_id（matches_manifest 刻意不含此键，
    /// state.rs 钉明由会话层先行比对）再核 manifest 三元组；任一不符 = StateCorrupt。
    fn check_prior(&self) -> Result<(), SendError> {
        let Some(prior) = &self.prior else {
            return Ok(());
        };
        if prior.session_id != self.session_id {
            return Err(SendError::StateCorrupt("state.json: session_id mismatch"));
        }
        if !prior.matches_manifest(&self.manifest, self.config.chunk_size) {
            return Err(SendError::StateCorrupt("state.json: manifest mismatch"));
        }
        Ok(())
    }

    /// ③ HELLO 组装（C-3）：blake3 = FileEntry 的 [u8;32] → 64 小写 hex
    /// （复用 state::hex_lower 手写编码器，防散落实现漂移；GC12 禁 hex crate）。
    fn hello(&self) -> Hello {
        Hello {
            session_id: self.session_id.clone(),
            chunk_size: self.config.chunk_size,
            files: self
                .manifest
                .iter()
                .map(|e| HelloFile {
                    file_id: e.file_id,
                    name: e.name.clone(),
                    size: e.size,
                    blake3: hex_lower(&e.blake3),
                })
                .collect(),
        }
    }

    /// ③ HELLO 写出（C-8 阶段序第一步）。ctrl 面在位时 Hello 走 ctrl（T2 件③路由；
    /// 缺位 = ctrl_dst 兜底 bulk，既有 FIFO 行为逐字保留）。
    /// &mut self 理由同 collect_bitmaps：await 跨持有本体引用，保证 run_send future: Send。
    async fn send_hello<W: AsyncWrite + Send + Unpin, C: AsyncWrite + Send + Unpin>(
        &mut self,
        w: &mut W,
        ctrl: &mut Option<C>,
    ) -> Result<(), SendError> {
        // 外层再借 &mut：令 write_frame 的 W = &mut (dyn AsyncWrite + Unpin)（恒 Sized），
        // 直传胖指针会让 W 推断为 dyn 本体而撞隐式 Sized（write_frame 签名零改动的落点）
        write_frame(
            &mut ctrl_dst(w, ctrl),
            FrameType::Hello,
            &encode_hello(&self.hello()),
        )
        .await?;
        Ok(())
    }

    /// C-12：SessionStarted 于 HELLO 发出后即发（files = 清单文件数，total_bytes = 总字节）。
    fn announce_started(&mut self) {
        self.sink.on_event(SendEvent::SessionStarted {
            files: self.manifest.len(),
            total_bytes: self.total_bytes(),
        });
    }

    /// ④ 位图收齐循环：整体受单一死线约束（bitmap_wait_timeout，越线 = Timeout("bitmap wait")）。
    /// 非 BITMAP 帧与重复 BITMAP 按 C-5 非致命注记忽略（首帧为准）；会话层校验 file_id 在
    /// 清单域 + 每条 chunk_index < ceil(size/chunk_size)（越界 = Protocol，codec 层无上下文判不了）；
    /// codec 错经 codec_err 透传不吞。流在收齐前干净收尾 = 会话不可完成（C-5：对端必须对每
    /// 文件恰发一帧 BITMAP），按 Protocol 终局。
    // &mut self 而非 &self：await 跨持有本体引用，&mut T: Send 即可 spawn（Box<dyn EventSink>
    // 仅 Send 非 Sync，&self 会把 future 变非 Send）；事件面本就要可变借用 sink。
    async fn collect_bitmaps<R: AsyncRead + Unpin>(
        &mut self,
        r: &mut R,
    ) -> Result<HashMap<u8, Bitmap>, SendError> {
        let mut peer: HashMap<u8, Bitmap> = HashMap::new();
        let deadline = Instant::now() + self.config.bitmap_wait_timeout;
        let mut buf = Vec::new();
        while peer.len() < self.manifest.len() {
            let frame = tokio::time::timeout_at(deadline, read_frame(r, &mut buf))
                .await
                .map_err(|_| SendError::Timeout("bitmap wait"))?;
            let (frame_type, payload) = match frame {
                Ok(Some(f)) => f,
                Ok(None) => {
                    return Err(SendError::Protocol(
                        "stream closed before all bitmaps received",
                    ));
                }
                // codec/IO 错透传（FrameError 经 error.rs From 映射为 SendError；不吞不改写）
                Err(e) => return Err(e.into()),
            };
            if frame_type != FrameType::Bitmap {
                self.sink.on_event(SendEvent::ProtocolNote(
                    "non-bitmap frame during bitmap wait",
                ));
                continue;
            }
            let bitmap = decode_bitmap(&payload).map_err(|e| codec_err(&e))?;
            let entry = self
                .manifest
                .get(bitmap.file_id as usize)
                .ok_or(SendError::Protocol("bitmap file_id out of range"))?;
            let chunk_total = chunk_count(entry.size, self.config.chunk_size);
            if bitmap
                .chunks
                .iter()
                .any(|(idx, _)| u64::from(*idx) >= chunk_total)
            {
                return Err(SendError::Protocol("bitmap index out of range"));
            }
            // Entry API（clippy::map_entry）：Vacant 才落表 = C-5「首帧为准」，重复只注记
            match peer.entry(bitmap.file_id) {
                Entry::Vacant(slot) => {
                    slot.insert(bitmap);
                }
                Entry::Occupied(_) => self
                    .sink
                    .on_event(SendEvent::ProtocolNote("duplicate bitmap ignored")),
            }
        }
        Ok(peer)
    }

    /// ResumedFromState 计数（C-10）：skipped_chunks = |acked ∩ 对端 BITMAP|。
    /// BITMAP.chunks 稀疏无序且恢复路径一次性，O(条目×acked) 直查即可，不值得换数据结构。
    fn skipped_chunks(&self, peer: &HashMap<u8, Bitmap>) -> u64 {
        let Some(prior) = &self.prior else {
            return 0;
        };
        let mut n = 0u64;
        for st in &prior.files {
            let Some(bitmap) = peer.get(&st.file_id) else {
                continue;
            };
            let acked: HashSet<u32> = st.acked.iter().copied().collect();
            n += bitmap
                .chunks
                .iter()
                .filter(|(idx, _)| acked.contains(idx))
                .count() as u64;
        }
        n
    }

    /// ⑤⑥ diff + 待传队列：全分片 − 对端 BITMAP.chunks。跳过集唯一权威 = 对端 BITMAP
    /// （C-10 现行文本/彩排 F3 裁定）——本地 acked 只用于 skipped 计数，**不参与剔除**；
    /// acked 有而对端 BITMAP 无（对端丢盘）照常入队重传，对端幂等去重兜底（FR-6.8）。
    /// 序 = 低 file_id 优先、同文件 index 升序（C-8 确定性序；显式排序不依赖清单构建序）。
    fn diff_queue(&self, peer: &HashMap<u8, Bitmap>) -> Vec<(u8, u32)> {
        let mut files: Vec<&FileEntry> = self.manifest.iter().collect();
        files.sort_by_key(|e| e.file_id);
        let mut queue = Vec::new();
        for entry in files {
            let chunk_total = chunk_count(entry.size, self.config.chunk_size);
            let mut done = HashSet::new();
            if let Some(bitmap) = peer.get(&entry.file_id) {
                done.extend(bitmap.chunks.iter().map(|(idx, _)| *idx));
            }
            for idx in 0..chunk_total {
                let idx = idx as u32;
                if !done.contains(&idx) {
                    queue.push((entry.file_id, idx));
                }
            }
        }
        queue
    }

    /// per-file 传输态初始化：diff 全集按 file_id 装袋（pending 升序）；prior acked 预填
    /// 确认集（进度面——ChunkConfirmed.acked_in_file 含预填，report.chunks_confirmed 只计本轮）。
    fn init_xfers(&mut self, peer: &HashMap<u8, Bitmap>) {
        let queue = self.diff_queue(peer);
        self.xfer = self.manifest.iter().map(|_| FileXfer::default()).collect();
        if let Some(prior) = &self.prior {
            for st in &prior.files {
                if let Some(x) = self.xfer.get_mut(st.file_id as usize) {
                    x.acked.extend(st.acked.iter().copied());
                }
            }
        }
        // 对端 BITMAP 条目并入确认集（FR-6.13：发送端信任位图 = 对端已写盘确认）。位图跳过
        // 的分片本轮不发送、永无 ACK——不并入则 DONE 门（确认集 == 全分片）在预置/恢复会话
        // 上永不满足（空转死锁面，场景 2 实证）。
        for (fid, bm) in peer {
            if let Some(x) = self.xfer.get_mut(*fid as usize) {
                x.acked.extend(bm.chunks.iter().map(|(idx, _)| *idx));
            }
        }
        for (fid, idx) in queue {
            self.xfer[fid as usize].pending.push_back(idx);
        }
    }

    /// 会话终局判定：全部文件 verify 通过（串行推进面 = current 走完清单）。
    fn finished(&self) -> bool {
        self.current >= self.manifest.len()
    }

    fn verify_deadline(&self) -> Option<Instant> {
        match self.phase {
            Phase::VerifyWait { deadline } => Some(deadline),
            _ => None,
        }
    }

    fn bitmap_deadline(&self) -> Option<Instant> {
        match self.phase {
            Phase::BitmapRefresh { deadline } => Some(deadline),
            _ => None,
        }
    }

    /// 发送臂守卫：Pushing 相 +（队首可发：pending 非空且该文件窗口有空位）或（有退避到期的重发）。
    fn can_send_now(&self) -> bool {
        if self.phase != Phase::Pushing || self.current >= self.xfer.len() {
            return false;
        }
        let x = &self.xfer[self.current];
        (!x.pending.is_empty() && x.inflight.len() < self.config.window)
            || self.due_retransmit().is_some()
    }

    /// 退避到期、待重发的最低 chunk_index（None = 无）；只扫当前文件（串行推进面）。
    fn due_retransmit(&self) -> Option<u32> {
        let now = Instant::now();
        let x = self.xfer.get(self.current)?;
        x.inflight
            .iter()
            .filter(|(_, inf)| inf.backoff_until.is_some_and(|until| now >= until))
            .map(|(idx, _)| *idx)
            .min()
    }

    /// 发送臂一步：优先重发到期分片（降陈旧度），否则推 pending 队首。
    async fn send_step<W: AsyncWrite + Unpin>(&mut self, w: &mut W) -> Result<(), SendError> {
        if let Some(idx) = self.due_retransmit() {
            return self.retransmit(w, idx).await;
        }
        let file_id = self.manifest[self.current].file_id;
        let Some(chunk_index) = self.xfer[self.current].pending.pop_front() else {
            return Ok(());
        };
        self.push_chunk(w, file_id, chunk_index).await
    }

    /// 发前取源（C-9）：源新鲜度双键复核 → 一致读源（首读先入镜像再上线）；不一致（含源
    /// 不可读/已删）弃源读镜像（ServedFromCache）；镜像亦无 = SourceLost（该分片从未发送
    /// 且源已变——暂停语义：恢复源后同 session_id 重跑）。重发同走本逻辑（T7 节逐字）。
    fn acquire_chunk(&mut self, file_id: u8, chunk_index: u32) -> Result<Vec<u8>, SendError> {
        // 判定字段先拷出：后续 cache/sink/mirrored 均借 &mut self，避免跨借用冲突
        let (source, size, snapshot_mtime) = {
            let e = &self.manifest[file_id as usize];
            (e.source.clone(), e.size, e.source_mtime_ms)
        };
        let fresh = std::fs::metadata(&source)
            .is_ok_and(|m| m.len() == size && mtime_ms(&m) == Some(snapshot_mtime));
        if fresh {
            if let Ok(bytes) = read_source_chunk(&source, size, chunk_index, self.config.chunk_size)
            {
                // C-9 首读镜像：首次自源读出的分片先入镜像再发送；进程内判重防重传反复重写
                if self.mirrored.insert((file_id, chunk_index)) {
                    self.cache.mirror_chunk(file_id, chunk_index, &bytes)?;
                }
                return Ok(bytes);
            }
        }
        match self.cache.read_chunk(file_id, chunk_index)? {
            Some(bytes) => {
                self.report.from_cache += 1;
                self.sink.on_event(SendEvent::ServedFromCache {
                    file_id,
                    chunk_index,
                });
                Ok(bytes)
            }
            None => Err(SendError::SourceLost {
                file_id,
                chunk_index,
            }),
        }
    }

    /// 组帧上线 + 入 in-flight（发后计时起点 = write 成功返回时）。
    async fn push_chunk<W: AsyncWrite + Unpin>(
        &mut self,
        w: &mut W,
        file_id: u8,
        chunk_index: u32,
    ) -> Result<(), SendError> {
        let bytes = self.acquire_chunk(file_id, chunk_index)?;
        let frame = encode_chunk(
            &ChunkHeader {
                file_id,
                chunk_index,
                crc32c: crc32c(&bytes),
            },
            &bytes,
        );
        write_frame(w, FrameType::Chunk, &frame).await?;
        // entry() 而非无条件 insert（终审 Fix-1①）：重发路径（Occupied）仅刷新计时面，
        // 不重建条目——重试计数已迁 self.retries，此处任何整条覆盖都无从伤及计数
        let now = Instant::now();
        match self.xfer[file_id as usize].inflight.entry(chunk_index) {
            Entry::Occupied(mut slot) => {
                let inf = slot.get_mut();
                inf.sent_at = now;
                inf.backoff_until = None;
            }
            Entry::Vacant(slot) => {
                slot.insert(Inflight {
                    sent_at: now,
                    backoff_until: None,
                });
            }
        }
        Ok(())
    }

    /// 退避到点重发：Retrying 事件（attempt = 重试序号，delay_ms = 刚等完的退避时长）→
    /// 计数推进 + 计时重置 → 走与首发相同的取源逻辑。重试预算在 timeout_scan 处判。
    async fn retransmit<W: AsyncWrite + Unpin>(
        &mut self,
        w: &mut W,
        chunk_index: u32,
    ) -> Result<(), SendError> {
        let file_id = self.manifest[self.current].file_id;
        // C-8 分片级计数推进（终审 Fix-1②）：计数挂独立表，attempt = 原计数+1；
        // push_chunk 重建 in-flight 计时条目时不再覆盖此值
        let retries = self.retries.entry((file_id, chunk_index)).or_insert(0);
        *retries += 1;
        let (attempt, delay_ms) = (*retries, backoff_delay(*retries).as_millis() as u64);
        {
            let inf = self.xfer[self.current]
                .inflight
                .get_mut(&chunk_index)
                .expect("due retransmit must be in-flight");
            inf.sent_at = Instant::now();
            inf.backoff_until = None;
        }
        self.report.retransmits += 1;
        self.sink.on_event(SendEvent::Retrying {
            file_id,
            chunk_index,
            attempt,
            delay_ms,
        });
        self.push_chunk(w, file_id, chunk_index).await
    }

    /// 250ms tick：扫当前文件 in-flight——超 ack_timeout 未确认即进退避等待（C-8
    /// delay_n = min(2^(n-1), 30) 秒，n = 已重试次数+1）；下一次重试序号 > retry_max =
    /// RetriesExhausted 会话错。重试计数按 (file_id, chunk_index) 挂 [`SendSession::retries`]
    /// 独立表（终审 Fix-1），分片确认（ACK 或位图并入确认集）时才清零。
    fn timeout_scan(&mut self) -> Result<(), SendError> {
        if self.phase != Phase::Pushing || self.current >= self.xfer.len() {
            return Ok(());
        }
        let now = Instant::now();
        let (ack_timeout, retry_max) = (self.config.ack_timeout, self.config.retry_max);
        let file_id = self.manifest[self.current].file_id;
        let x = &mut self.xfer[self.current];
        let expired: Vec<u32> = x
            .inflight
            .iter()
            .filter(|(_, inf)| {
                inf.backoff_until.is_none() && now.duration_since(inf.sent_at) >= ack_timeout
            })
            .map(|(idx, _)| *idx)
            .collect();
        for idx in expired {
            let inf = x.inflight.get_mut(&idx).expect("expired entry must exist");
            // 计数读独立表：缺项 = 尚未重发过（首发），n = retries+1
            let retries = self.retries.get(&(file_id, idx)).copied().unwrap_or(0);
            if retries + 1 > retry_max {
                return Err(SendError::RetriesExhausted {
                    file_id,
                    chunk_index: idx,
                });
            }
            inf.backoff_until = Some(now + backoff_delay(retries + 1));
        }
        Ok(())
    }

    /// 推送环帧分发（对账完成后的每帧入口）。
    fn on_frame(&mut self, frame_type: FrameType, payload: Vec<u8>) -> Result<(), SendError> {
        // C-8：VERIFY 等待期收到任何合法帧即重置计时（对端复算整文件期间以空 ACK 保活）
        if let Phase::VerifyWait { deadline } = &mut self.phase {
            *deadline = Instant::now() + self.config.verify_wait_timeout;
        }
        match frame_type {
            FrameType::Ack => {
                let batch = decode_ack(&payload).map_err(|e| codec_err(&e))?;
                self.apply_acks(batch)
            }
            FrameType::Bitmap => {
                let bm = decode_bitmap(&payload).map_err(|e| codec_err(&e))?;
                self.apply_bitmap(bm)
            }
            FrameType::Verify => {
                let v = decode_verify(&payload).map_err(|e| codec_err(&e))?;
                self.apply_verify(v)
            }
            // 方向/时序外帧（Chunk/Done/Hello 上行）非致命：注记忽略（致命违例走 Protocol）
            FrameType::Chunk | FrameType::Done | FrameType::Hello => {
                self.sink
                    .on_event(SendEvent::ProtocolNote("unexpected frame type ignored"));
                Ok(())
            }
        }
    }

    /// ACK 处理（C-6）：出 in-flight / 入 acked / state.json 持久化 / ChunkConfirmed /
    /// 窗口放行。**越界条目（file_id 越清单域或 chunk_index ≥ 分片总数）= Protocol 会话错，
    /// 优先于未知/重复忽略规则**；未知/重复条目 = 忽略 + ProtocolNote（容忍重连前在途 ack）。
    fn apply_acks(&mut self, batch: AckBatch) -> Result<(), SendError> {
        let non_empty = !batch.acks.is_empty();
        for (file_id, chunk_index) in batch.acks {
            let size = self
                .manifest
                .get(file_id as usize)
                .map(|e| e.size)
                .ok_or(SendError::Protocol("ack file_id out of range"))?;
            let total = chunk_count(size, self.config.chunk_size);
            if u64::from(chunk_index) >= total {
                return Err(SendError::Protocol("ack index out of range"));
            }
            let x = &mut self.xfer[file_id as usize];
            if x.inflight.remove(&chunk_index).is_none() {
                // 未知/重复：忽略规则（C-6）；越界判定已在上位先行
                self.sink.on_event(SendEvent::ProtocolNote(
                    "ack for unknown or duplicate chunk ignored",
                ));
                continue;
            }
            x.acked.insert(chunk_index);
            // C-8 计数清零点（终审 Fix-1②）：仅分片确认清；VERIFY 刷新周期不清
            self.retries.remove(&(file_id, chunk_index));
            // state.acked 保持升序（C-10 恢复比对与调试可读面）
            let st = &mut self.state.files[file_id as usize];
            let pos = st.acked.partition_point(|&v| v < chunk_index);
            st.acked.insert(pos, chunk_index);
            self.report.chunks_confirmed += 1;
            self.report.bytes_confirmed += chunk_len(size, chunk_index, self.config.chunk_size);
            let acked_in_file = self.xfer[file_id as usize].acked.len() as u64;
            self.sink.on_event(SendEvent::ChunkConfirmed {
                file_id,
                chunk_index,
                acked_in_file,
                total_in_file: total,
            });
        }
        // C-10：每次 ACK 处理后持久化（按帧计一次；状态含本帧全部条目）
        if non_empty {
            self.state.store_atomic(&self.cache.state_path())?;
        }
        Ok(())
    }

    /// VERIFY 应答处理（C-7）：ok=true → 该文件终局、推进下一文件；ok=false → 周期计数，
    /// ≤ retry_max 则转等刷新 BITMAP（复用 bitmap_wait_timeout 死线臂），超限 = VerifyFailed。
    fn apply_verify(&mut self, v: Verify) -> Result<(), SendError> {
        let expected = self.manifest.get(self.current).map(|e| e.file_id);
        if !matches!(self.phase, Phase::VerifyWait { .. }) || Some(v.file_id) != expected {
            self.sink.on_event(SendEvent::ProtocolNote(
                "verify for unexpected file or phase ignored",
            ));
            return Ok(());
        }
        if v.ok {
            // 终局落盘（done 标志已在 DONE 发出时置位，此处幂等兜底）后推进
            self.state.files[v.file_id as usize].done = true;
            self.state.store_atomic(&self.cache.state_path())?;
            self.current += 1;
            self.phase = Phase::Pushing;
            return Ok(());
        }
        self.xfer[v.file_id as usize].verify_fails += 1;
        if self.xfer[v.file_id as usize].verify_fails > self.config.retry_max {
            return Err(SendError::VerifyFailed { file_id: v.file_id });
        }
        self.phase = Phase::BitmapRefresh {
            deadline: Instant::now() + self.config.bitmap_wait_timeout,
        };
        Ok(())
    }

    /// 刷新 BITMAP（C-7 重传周期入口）：仅 VERIFY ok=false 后、且 file_id = 当前文件有效，
    /// 其余时点注记忽略。按新位图重建待传队列（对端权威），确认集同步对齐（保持
    /// ChunkConfirmed.acked_in_file 语义保真），复位 done_sent 后回到 Pushing。
    fn apply_bitmap(&mut self, bm: Bitmap) -> Result<(), SendError> {
        let expected = self.manifest.get(self.current).map(|e| e.file_id);
        if !matches!(self.phase, Phase::BitmapRefresh { .. }) || Some(bm.file_id) != expected {
            self.sink.on_event(SendEvent::ProtocolNote(
                "bitmap outside refresh window ignored",
            ));
            return Ok(());
        }
        // 会话层越界校验（C-5：codec 无上下文判不了）
        let size = self.manifest[self.current].size;
        let total = chunk_count(size, self.config.chunk_size);
        if bm.chunks.iter().any(|(idx, _)| u64::from(*idx) >= total) {
            return Err(SendError::Protocol("bitmap index out of range"));
        }
        let have: HashSet<u32> = bm.chunks.iter().map(|(idx, _)| *idx).collect();
        let x = &mut self.xfer[self.current];
        x.pending = (0..total)
            .filter(|i| !have.contains(&(*i as u32)))
            .map(|i| i as u32)
            .collect();
        x.acked = have;
        // 防御性清空（等待相内 in-flight 本应为空）——只清计时面，不伤重试计数
        //（计数挂独立表，见 FileXfer::inflight doc）
        x.inflight.clear();
        x.done_sent = false;
        // C-8 计数清零点（终审 Fix-1②）：位图并入确认集的分片 = 本轮已确认，计数清零；
        // 回队重传的分片计数保留——VERIFY 周期不改变分片级计数，退避序列跨周期连续升级
        for idx in self.xfer[self.current].acked.iter() {
            self.retries.remove(&(bm.file_id, *idx));
        }
        let mut st_acked: Vec<u32> = self.xfer[self.current].acked.iter().copied().collect();
        st_acked.sort_unstable();
        let st = &mut self.state.files[bm.file_id as usize];
        st.acked = st_acked;
        st.done = false;
        self.state.store_atomic(&self.cache.state_path())?;
        self.phase = Phase::Pushing;
        Ok(())
    }

    /// 文件完成判定（C-7/C-8）：队列空 + in-flight 空 + 全部分片已确认 → DONE → FileDone
    /// → 进 VERIFY 等待相。每轮循环顶检查——覆盖末 ACK 到达与「刷新位图恰满」的退化边。
    /// DONE 走 ctrl 面（T2 件③路由；缺位兜底 bulk，同 send_hello）。
    async fn maybe_complete_file<W: AsyncWrite + Send + Unpin, C: AsyncWrite + Send + Unpin>(
        &mut self,
        w: &mut W,
        ctrl: &mut Option<C>,
    ) -> Result<(), SendError> {
        if self.phase != Phase::Pushing || self.current >= self.xfer.len() {
            return Ok(());
        }
        let size = self.manifest[self.current].size;
        let total = chunk_count(size, self.config.chunk_size);
        let ready = {
            let x = &self.xfer[self.current];
            !x.done_sent
                && x.pending.is_empty()
                && x.inflight.is_empty()
                && x.acked.len() as u64 == total
        };
        if !ready {
            return Ok(());
        }
        let file_id = self.manifest[self.current].file_id;
        write_frame(
            &mut ctrl_dst(w, ctrl),
            FrameType::Done,
            &encode_done(&Done { file_id }),
        )
        .await?;
        self.xfer[self.current].done_sent = true;
        self.state.files[file_id as usize].done = true;
        self.state.store_atomic(&self.cache.state_path())?;
        self.sink.on_event(SendEvent::FileDone { file_id });
        self.phase = Phase::VerifyWait {
            deadline: Instant::now() + self.config.verify_wait_timeout,
        };
        Ok(())
    }

    /// 会话完成收尾：cleanup_terminal（删 f* 保 state.json）+ TerminalCleaned{kept_state:true}。
    fn finish_terminal(&mut self) -> Result<SendReport, SendError> {
        self.cache.cleanup_terminal()?;
        self.sink
            .on_event(SendEvent::TerminalCleaned { kept_state: true });
        Ok(self.report)
    }

    /// ⑦ 主循环（单任务 select!，见模块 doc 取消安全裁定）：读帧 / 发送 / 250ms 超时扫描
    /// / VERIFY 死线 / 刷新位图死线。全文件 verify 通过即出口结算。
    /// ctrl = 可选控制帧写面（SendSession 零类型参数化：作 execute 局部变量经方法参数
    /// 下传 send_hello/maybe_complete_file；push_chunk/retransmit 不经此——Chunk 恒 bulk）。
    async fn execute<S, C>(
        &mut self,
        stream: S,
        ctrl: &mut Option<C>,
    ) -> Result<SendReport, SendError>
    where
        S: AsyncRead + AsyncWrite + Send + Unpin,
        C: AsyncWrite + Send + Unpin,
    {
        self.prepare_space()?; // ① C-9 核减守门（先于任何写盘/写流）
        self.check_prior()?; // ② C-10 恢复一致性
        let (mut rd, mut wr) = tokio::io::split(stream);
        self.send_hello(&mut wr, ctrl).await?; // ③ C-8 阶段序第一步
        self.announce_started();
        let peer = self.collect_bitmaps(&mut rd).await?; // ④ 收齐位图
        if self.prior.is_some() {
            // 钉在位图收齐后（见模块 doc：skipped = |acked ∩ BITMAP| 此时才可计）
            let skipped = self.skipped_chunks(&peer);
            self.sink.on_event(SendEvent::ResumedFromState {
                skipped_chunks: skipped,
            });
        }
        self.init_xfers(&peer); // ⑤⑥ diff 入队（per-file）
                                // 推送环读面 = FrameReader 状态机（取消安全裁定 1 的落地形态）：半截帧进度驻
                                // reader 本体，select! 每轮重建的 next_frame fut 被读帧/发送/死线臂抢先取消时
                                // 不损帧界；rd 所有权移入 reader，与发送臂 wr 借用彻底分离（裁定 2）。
        let mut reader = FrameReader::new(rd);
        let mut tick = tokio::time::interval(SCAN_TICK);
        while !self.finished() {
            // 文件完成（含刷新位图恰满的退化边）→ DONE → VERIFY 等待
            self.maybe_complete_file(&mut wr, ctrl).await?;
            let verify_dl = self.verify_deadline();
            let bitmap_dl = self.bitmap_deadline();
            tokio::select! {
                biased;
                frame = reader.next_frame() => {
                    match frame? {
                        None => {
                            return Err(SendError::Protocol("stream closed before session complete"));
                        }
                        Some((t, payload)) => self.on_frame(t, payload)?,
                    }
                }
                // ready 守卫臂：条件真才被轮询；write_all 在臂体内 await，不被 select 取消（裁定 2）
                _ = ready(()), if self.can_send_now() => self.send_step(&mut wr).await?,
                _ = tokio::time::sleep_until(verify_dl.unwrap_or_else(Instant::now)), if verify_dl.is_some() => {
                    return Err(SendError::Timeout("verify wait"));
                }
                _ = tokio::time::sleep_until(bitmap_dl.unwrap_or_else(Instant::now)), if bitmap_dl.is_some() => {
                    return Err(SendError::Timeout("bitmap wait"));
                }
                _ = tick.tick() => self.timeout_scan()?,
            }
        }
        self.finish_terminal()
    }

    /// C-9 错误路径清理纪律：错误返回前尽力清理镜像，不掩盖原错；清理成功补发
    /// [`SendEvent::TerminalCleaned`]`{kept_state:true}`（GC4 零日志下事件面是错误路径的
    /// 唯一可观测性，终审 Fix-4）；例外三变体（SourceLost / CacheLowSpace / StateCorrupt）
    /// 与 abandoned 全留（镜像与 state 供恢复），不清理亦不发本事件。
    fn fail_cleanup(&mut self, err: &SendError) {
        if matches!(
            err,
            SendError::SourceLost { .. }
                | SendError::CacheLowSpace { .. }
                | SendError::StateCorrupt(_)
        ) {
            return;
        }
        if self.cache.cleanup_terminal().is_ok() {
            self.sink
                .on_event(SendEvent::TerminalCleaned { kept_state: true });
        }
    }
}

/// 控制帧路由助手（契约矩阵「路由助手」行）：ctrl 面在位写 ctrl、缺位兜底 bulk——
/// 返回 dyn 胖指针抹平二型分支。编译依据：tokio
/// `impl<W: AsyncWrite + Unpin + ?Sized> AsyncWrite for &mut W` 且 `&mut T: Unpin` 恒立；
/// 调用点以 `&mut ctrl_dst(..)` 再借一层令 write_frame 的 W = `&mut (dyn ..)`（恒 Sized，
/// 满足隐式 Sized 界），write_frame 签名零改动（直传胖指针会撞 E0277，见调用点注）。
/// Send 上界（对矩阵签名的必要增益，plan 漏项）：`&mut T: Send ⇔ T: Send`，trait 对象
/// 不带 `+ Send` 即整体 !Send，run_send future 过不了调用方 tokio::spawn 的 Send 界；
/// 增益后沿 ctrl_dst → send_hello/maybe_complete_file → execute → run_send 全链传导，
/// bulk 臂 W 同受染（None 臂同样产出 Send 胖指针）→ S 亦加 Send（WriteHalf<S>: Send
/// ⇔ S: Send，tokio 1.53 io/split.rs:152；DuplexStream/RelayConn/QuicConn 均已证）。
fn ctrl_dst<'a, W: AsyncWrite + Send + Unpin, C: AsyncWrite + Send + Unpin>(
    w: &'a mut W,
    c: &'a mut Option<C>,
) -> &'a mut (dyn AsyncWrite + Send + Unpin) {
    match c.as_mut() {
        Some(x) => x as &mut (dyn AsyncWrite + Send + Unpin),
        None => w as &mut (dyn AsyncWrite + Send + Unpin),
    }
}

/// 发送会话入口（U-C-03 按名接线；契约页 C-10/C-11 以此符号指称）。
///
/// 全环流程：①C-9 核减守门 → ②C-10 恢复一致性 → ③HELLO → SessionStarted → ④收齐位图 →
/// ResumedFromState（恢复会话）→ ⑤⑥diff 入队 → ⑦单任务 select! 推送环（窗口化推送 +
/// 写穿透 ACK + 指数退避重传 + DONE/VERIFY 终局环）→ cleanup_terminal + TerminalCleaned →
/// Ok(report)。错误路径见 `SendSession::fail_cleanup`（C-9 例外三变体不清理）。
///
/// `ctrl_stream`（T2 件③）：可选控制帧写面（relay 腿传 `RelayConn::control_writer()` 的
/// Option 直传，禁 unwrap；None = 兜底 bulk FIFO 现行为）。路由规则 = 仅 Chunk 走 bulk，
/// Hello/Done 走 ctrl，CLOSE 保持既有 Ctrl 枚举路径不进优先面。生命周期契约（T2a 审查
/// 裁定携带）：ctrl 句柄须与 stream 同存亡——本函数以局部变量持至 execute 终局（同作用
/// 域），调用方若提前 drop ctrl 句柄 = 优先通道失效，优雅回退 FIFO（非饿死）但收益归零。
/// C 的 Send 上界为路由链必要增益（ctrl_dst 的 dyn 胖指针 Send 传导，见 ctrl_dst doc）；
/// S 同加 Send（同传导链，WriteHalf<S>: Send ⇔ S: Send）。
#[allow(clippy::too_many_arguments)] // 八参=T2 件③增 ctrl_stream（契约矩阵钉定位置序），禁为 lint 凑结构体改签名
pub async fn run_send<S, C>(
    stream: S,
    ctrl_stream: Option<C>,
    session_id: &str,
    manifest: Vec<FileEntry>,
    cache: MirrorCache,
    prior: Option<SessionState>,
    config: SendConfig,
    // 'static 上界：本体以 Box<dyn EventSink> 持 sink（trait 对象默认 'static）
    sink: impl EventSink + 'static,
) -> Result<SendReport, SendError>
where
    S: AsyncRead + AsyncWrite + Send + Unpin,
    C: AsyncWrite + Send + Unpin,
{
    let mut session = SendSession::new(session_id, manifest, cache, prior, config, Box::new(sink));
    // ctrl 句柄与 stream 同一函数作用域持有（生命周期契约，见上 doc）
    let mut ctrl = ctrl_stream;
    match session.execute(stream, &mut ctrl).await {
        Ok(report) => Ok(report),
        Err(e) => {
            session.fail_cleanup(&e);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::VecSink;
    use aerofold_wire::transfer::{
        decode_chunk, decode_hello, encode_ack, encode_bitmap, encode_done, encode_verify, Done,
    };
    use std::path::PathBuf;
    use std::pin::Pin;
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Poll};
    use std::time::Duration;
    use tokio::io::duplex;

    const MIB: u64 = 1_048_576;

    /// 隔离临时 cache root（进程 id + 用例 tag 防并行互踩）；首调先清残留（镜像 T5 模式）。
    fn temp_root(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("afsend-t7-sess-{}-{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// 测试清单条目（不经 build_manifest——对账/清理类用例只消费清单结构，blake3 用可推断占位字节）。
    fn entry(file_id: u8, name: &str, size: u64) -> FileEntry {
        FileEntry {
            file_id,
            name: name.to_string(),
            size,
            blake3: [file_id + 1; 32],
            source: PathBuf::from(format!("/data/{name}")),
            source_mtime_ms: 1_724_700_000_000,
        }
    }

    /// 测试配置：chunk_size 钉 C-3 下界 1MiB（与集成测试同一口径）；位图死线用例自定。
    fn cfg(bitmap_wait: Duration) -> SendConfig {
        SendConfig {
            window: 4,
            ack_timeout: Duration::from_secs(10),
            retry_max: 8,
            chunk_size: 1_048_576,
            bitmap_wait_timeout: bitmap_wait,
            verify_wait_timeout: Duration::from_secs(15),
        }
    }

    /// 带 acked 预填的恢复态（C-10 形态；其余字段由 SessionState::new 钉默认）。
    fn prior_with_acked(sid: &str, m: &[FileEntry], acked0: Vec<u32>) -> SessionState {
        let mut st = SessionState::new(
            sid,
            1_048_576,
            m.iter().map(FileState::from_entry).collect(),
        );
        st.files[0].acked = acked0;
        st
    }

    /// 跨 run_send 所有权边界采集事件的 sink（Arc<Mutex> 保 EventSink::Send 上界）。
    #[derive(Clone, Default)]
    struct SharedSink(Arc<Mutex<Vec<SendEvent>>>);

    impl EventSink for SharedSink {
        fn on_event(&mut self, ev: SendEvent) {
            self.0.lock().unwrap().push(ev);
        }
    }

    /// C-8 退避序列表驱动：n=1..=8 → 1/2/4/8/16/30/30/30 秒（16 后封顶 30）。
    #[test]
    fn backoff_delay_sequence_matches_c8() {
        let want = [1u64, 2, 4, 8, 16, 30, 30, 30];
        for (n, secs) in want.iter().enumerate() {
            assert_eq!(
                backoff_delay(n as u32 + 1).as_secs(),
                *secs,
                "n = {}",
                n + 1
            );
        }
    }

    /// CRC-32/Castagnoli 已知向量（iSCSI 标准值：空串 = 0、`123456789` = 0xE3069283）——
    /// 锁 CRC_32_ISCSI 常量未被 IEEE 实现静默替换（彩排 F2 的回归面）。
    #[test]
    fn crc32c_known_vectors() {
        assert_eq!(crc32c(b""), 0x0000_0000);
        assert_eq!(crc32c(b"123456789"), 0xE306_9283);
    }

    /// diff 权威公式表驱动四用例（C-10/彩排 F3）：剔除只看对端 BITMAP；本地 acked 有而
    /// 对端位图无的条目必须回队重传；单文件 3 分片使期望队列逐项可枚举。
    #[test]
    fn diff_queue_peer_bitmap_is_sole_authority() {
        struct Case {
            name: &'static str,
            acked: Vec<u32>,
            peer: Vec<(u32, u32)>,
            want: Vec<(u8, u32)>,
        }
        let manifest = vec![entry(0, "a.bin", 3 * MIB)];
        let cases = vec![
            Case {
                name: "empty peer bitmap sends all",
                acked: vec![],
                peer: vec![],
                want: vec![(0, 0), (0, 1), (0, 2)],
            },
            Case {
                name: "half peer bitmap sends complement",
                acked: vec![],
                peer: vec![(0, 7), (2, 9)],
                want: vec![(0, 1)],
            },
            Case {
                name: "full peer bitmap sends none",
                acked: vec![],
                peer: vec![(0, 1), (1, 2), (2, 3)],
                want: vec![],
            },
            Case {
                name: "local acked absent from peer bitmap is retransmitted",
                acked: vec![0, 2],
                peer: vec![(1, 5)],
                want: vec![(0, 0), (0, 2)],
            },
        ];
        for case in &cases {
            let root = temp_root("diff");
            let cache = MirrorCache::new(&root, "sess-diff").unwrap();
            let prior = if case.acked.is_empty() {
                None
            } else {
                Some(prior_with_acked("sess-diff", &manifest, case.acked.clone()))
            };
            let session = SendSession::new(
                "sess-diff",
                manifest.clone(),
                cache,
                prior,
                cfg(Duration::from_secs(5)),
                Box::new(VecSink::new()),
            );
            let mut peer = HashMap::new();
            peer.insert(
                0u8,
                Bitmap {
                    file_id: 0,
                    contiguous: 0,
                    chunks: case.peer.clone(),
                },
            );
            assert_eq!(session.diff_queue(&peer), case.want, "case = {}", case.name);
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    /// BITMAP 迟到超时（C-8）：死线 = bitmap_wait_timeout 单死线，越线 = Timeout("bitmap wait")。
    /// 虚拟时钟 pause+advance 驱动（禁真实长睡）；对端半程持在不写，逼出读挂起 + 定时器裁决。
    #[tokio::test(start_paused = true)]
    async fn bitmap_wait_times_out() {
        let root = temp_root("timeout");
        let cache = MirrorCache::new(&root, "sess-timeout").unwrap();
        let manifest = vec![entry(0, "a.bin", 3 * MIB)];
        let (a, _peer_alive) = duplex(64 * 1024);
        let task = tokio::spawn(run_send(
            a,
            None::<tokio::io::DuplexStream>,
            "sess-timeout",
            manifest,
            cache,
            None,
            cfg(Duration::from_secs(5)),
            VecSink::new(),
        ));
        for _ in 0..200 {
            tokio::time::advance(Duration::from_millis(100)).await;
            if task.is_finished() {
                break;
            }
        }
        assert!(task.is_finished(), "bitmap wait must time out at deadline");
        let err = task.await.unwrap().unwrap_err();
        assert!(matches!(err, SendError::Timeout("bitmap wait")));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 位图越界双拒（C-5 会话层职责）：chunk_index ≥ ceil(size/chunk_size) 与 file_id 越
    /// 清单域各自 = Protocol 静态串；顺带核 HELLO 下行 wire round-trip（session_id/chunk_size/
    /// blake3 hex 逐项）。
    #[tokio::test]
    async fn bitmap_index_and_file_id_out_of_range_rejected() {
        let root = temp_root("oor");
        let cache = MirrorCache::new(&root, "sess-oor").unwrap();
        let manifest = || vec![entry(0, "a.bin", 2 * MIB)]; // chunk_total = 2
        let mut buf = Vec::new();

        // 用例 1：chunk_index 2 越出 chunk_total=2
        let (a, mut peer) = duplex(64 * 1024);
        let task = tokio::spawn(run_send(
            a,
            None::<tokio::io::DuplexStream>,
            "sess-oor",
            manifest(),
            cache.clone(),
            None,
            cfg(Duration::from_secs(5)),
            VecSink::new(),
        ));
        let (t, payload) = read_frame(&mut peer, &mut buf).await.unwrap().unwrap();
        assert_eq!(t, FrameType::Hello);
        let hello = decode_hello(&payload).unwrap();
        assert_eq!(hello.session_id, "sess-oor");
        assert_eq!(hello.chunk_size, 1_048_576);
        assert_eq!(hello.files[0].name, "a.bin");
        assert_eq!(hello.files[0].blake3, hex_lower(&[1u8; 32]));
        let bm = Bitmap {
            file_id: 0,
            contiguous: 0,
            chunks: vec![(0, 1), (2, 3)],
        };
        write_frame(&mut peer, FrameType::Bitmap, &encode_bitmap(&bm))
            .await
            .unwrap();
        let err = match task.await.unwrap() {
            Err(e) => e,
            Ok(_) => panic!("out-of-range bitmap must fail the session"),
        };
        assert!(matches!(
            err,
            SendError::Protocol("bitmap index out of range")
        ));

        // 用例 2：file_id 5 越出清单域（清单长 1）
        let (a, mut peer) = duplex(64 * 1024);
        let task = tokio::spawn(run_send(
            a,
            None::<tokio::io::DuplexStream>,
            "sess-oor",
            manifest(),
            cache,
            None,
            cfg(Duration::from_secs(5)),
            VecSink::new(),
        ));
        let _ = read_frame(&mut peer, &mut buf).await.unwrap().unwrap();
        let bm = Bitmap {
            file_id: 5,
            contiguous: 0,
            chunks: vec![],
        };
        write_frame(&mut peer, FrameType::Bitmap, &encode_bitmap(&bm))
            .await
            .unwrap();
        let err = match task.await.unwrap() {
            Err(e) => e,
            Ok(_) => panic!("out-of-manifest file_id must fail the session"),
        };
        assert!(matches!(
            err,
            SendError::Protocol("bitmap file_id out of range")
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// C-9 核减公式经 run_send 端到端核验：清单总字节 16TiB 必超真实盘 → CacheLowSpace；
    /// need 基线 = 总字节，预置 350B 镜像后 need 恰减 350（已镜像不双计）。
    #[tokio::test]
    async fn ensure_space_need_reduced_by_mirrored_bytes() {
        let root = temp_root("coreduce");
        let cache = MirrorCache::new(&root, "sess-space").unwrap();
        let total = 1u64 << 44;
        let manifest = vec![entry(0, "huge.bin", total)];
        let config = cfg(Duration::from_secs(5));

        // 基线：零镜像
        let (a, _peer) = duplex(64 * 1024);
        let err = run_send(
            a,
            None::<tokio::io::DuplexStream>,
            "sess-space",
            manifest.clone(),
            cache.clone(),
            None,
            config,
            VecSink::new(),
        )
        .await
        .unwrap_err();
        let need = match err {
            SendError::CacheLowSpace { need, .. } => need,
            other => panic!("want CacheLowSpace, got {other:?}"),
        };
        assert_eq!(need, total);

        // 预置镜像 350B 后核减
        cache.mirror_chunk(0, 0, &[0u8; 100]).unwrap();
        cache.mirror_chunk(0, 1, &[0u8; 250]).unwrap();
        let mirrored = cache.mirrored_bytes().unwrap();
        let (a, _peer) = duplex(64 * 1024);
        let err = run_send(
            a,
            None::<tokio::io::DuplexStream>,
            "sess-space",
            manifest,
            cache,
            None,
            config,
            VecSink::new(),
        )
        .await
        .unwrap_err();
        let need = match err {
            SendError::CacheLowSpace { need, .. } => need,
            other => panic!("want CacheLowSpace, got {other:?}"),
        };
        assert_eq!(need, total - mirrored);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 对账段端到端 + 推送环起跑：HELLO 下行 → 非 BITMAP 帧注记忽略 → 双文件位图收齐 →
    /// ResumedFromState（恢复会话 skipped=2，事件序 = 模块 doc 钉定：SessionStarted →
    /// ProtocolNote → ResumedFromState）→ 推送环首分片取源：源不存在且缓存空 → SourceLost
    /// （C-9 暂停语义；例外变体不走错误路径清理，镜像与 state 全留）。
    #[tokio::test]
    async fn bitmap_round_trip_notes_then_source_lost() {
        let root = temp_root("resume");
        let cache = MirrorCache::new(&root, "sess-resume").unwrap();
        let manifest = vec![entry(0, "a.bin", 3 * MIB), entry(1, "b.bin", MIB)];
        let prior = prior_with_acked("sess-resume", &manifest, vec![0, 2]);
        let (a, mut peer) = duplex(64 * 1024);
        let sink = SharedSink::default();
        let task = tokio::spawn(run_send(
            a,
            None::<tokio::io::DuplexStream>,
            "sess-resume",
            manifest.clone(),
            cache,
            Some(prior),
            cfg(Duration::from_secs(5)),
            sink.clone(),
        ));

        // HELLO 下行核对（两文件 blake3 hex 与清单逐项同源）
        let mut buf = Vec::new();
        let (t, payload) = read_frame(&mut peer, &mut buf).await.unwrap().unwrap();
        assert_eq!(t, FrameType::Hello);
        let hello = decode_hello(&payload).unwrap();
        assert_eq!(hello.files.len(), 2);
        assert_eq!(
            hello.files[1].blake3,
            hex_lower(&entry(1, "b.bin", 0).blake3)
        );

        // 非 BITMAP 帧先行（C-5：注记忽略继续）
        write_frame(
            &mut peer,
            FrameType::Done,
            &encode_done(&Done { file_id: 0 }),
        )
        .await
        .unwrap();
        // file0 位图：chunks {0,2} 与 acked {0,2} 全交 → skipped = 2
        write_frame(
            &mut peer,
            FrameType::Bitmap,
            &encode_bitmap(&Bitmap {
                file_id: 0,
                contiguous: 0,
                chunks: vec![(0, 11), (2, 22)],
            }),
        )
        .await
        .unwrap();
        // file1 空位图（全新传，C-5 合法形态）
        write_frame(
            &mut peer,
            FrameType::Bitmap,
            &encode_bitmap(&Bitmap {
                file_id: 1,
                contiguous: 0,
                chunks: vec![],
            }),
        )
        .await
        .unwrap();

        // 推送环起跑即 SourceLost：源 /data/a.bin 不存在、缓存无镜像（暂停语义不清理）；
        // 对端位图 {0,2} 剔除后队首 = chunk 1（diff 权威公式在端到端面的又一次兑现）
        let err = task.await.unwrap().unwrap_err();
        assert!(
            matches!(
                err,
                SendError::SourceLost {
                    file_id: 0,
                    chunk_index: 1
                }
            ),
            "got {err:?}"
        );
        assert!(
            !root.join("sess-resume/f0").exists(),
            "SourceLost 不清理镜像"
        );
        let ev = sink.0.lock().unwrap().clone();
        assert!(ev.contains(&SendEvent::SessionStarted {
            files: 2,
            total_bytes: 4 * MIB
        }));
        assert!(ev.contains(&SendEvent::ResumedFromState { skipped_chunks: 2 }));
        assert!(ev.iter().any(|e| matches!(e, SendEvent::ProtocolNote(_))));
        let pos = |pred: &dyn Fn(&SendEvent) -> bool| ev.iter().position(pred).unwrap();
        let p_started = pos(&|e| matches!(e, SendEvent::SessionStarted { .. }));
        let p_note = pos(&|e| matches!(e, SendEvent::ProtocolNote(_)));
        let p_resumed = pos(&|e| matches!(e, SendEvent::ResumedFromState { .. }));
        assert!(p_started < p_note && p_note < p_resumed);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 恢复一致性双拒（C-10）：session_id 不一致与 manifest 三元组不一致各自 = StateCorrupt，
    /// 且都发生在 HELLO 写出之前（对端半程零流量即错）。
    #[tokio::test]
    async fn prior_mismatch_is_state_corrupt() {
        let root = temp_root("mismatch");
        let manifest = vec![entry(0, "a.bin", MIB)];

        // session_id 不一致（比对键之一，matches_manifest 刻意不含）
        let prior = prior_with_acked("other-sid", &manifest, vec![]);
        let (a, _peer) = duplex(64 * 1024);
        let cache = MirrorCache::new(&root, "sess-m1").unwrap();
        let err = run_send(
            a,
            None::<tokio::io::DuplexStream>,
            "sess-x",
            manifest.clone(),
            cache,
            Some(prior),
            cfg(Duration::from_secs(1)),
            VecSink::new(),
        )
        .await
        .unwrap_err();
        assert!(matches!(
            err,
            SendError::StateCorrupt("state.json: session_id mismatch")
        ));

        // manifest 三元组不一致（chunk_size 漂移）
        let mut prior = prior_with_acked("sess-x", &manifest, vec![]);
        prior.chunk_size = 2 * 1_048_576;
        let (a, _peer) = duplex(64 * 1024);
        let cache = MirrorCache::new(&root, "sess-m2").unwrap();
        let err = run_send(
            a,
            None::<tokio::io::DuplexStream>,
            "sess-x",
            manifest,
            cache,
            Some(prior),
            cfg(Duration::from_secs(1)),
            VecSink::new(),
        )
        .await
        .unwrap_err();
        assert!(matches!(
            err,
            SendError::StateCorrupt("state.json: manifest mismatch")
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ctrl 写面 recorder（brief 步骤 1 钉定形态）：Arc<Mutex<Vec<u8>>> 包 AsyncWrite，
    /// append 语义；Clone 共享同一收集面（Arc 克隆），断言侧事后整段解码帧序列。
    #[derive(Clone, Default)]
    struct CtrlRec(Arc<Mutex<Vec<u8>>>);

    impl AsyncWrite for CtrlRec {
        fn poll_write(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<std::io::Result<usize>> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Poll::Ready(Ok(buf.len()))
        }
        fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Poll::Ready(Ok(()))
        }
        fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    /// 路由契约端到端（T2 件③核心断言）：ctrl 面在位时 Hello/Done 走 ctrl 写面、Chunk 留
    /// bulk——ctrl_rec 帧序恰 [Hello, Done]（FrameType 解码）且 bulk 半程恰 1 帧 Chunk 后
    /// EOF；None 缺位兜底路径由既有全部用例（写面恒 = w）持续回归。最小会话 = 1 文件×1 分
    /// 片，分片预入镜像取源（C-9 镜像优先，绕开源文件面）。mock peer 立即 Bitmap → 收
    /// Chunk → ACK+VERIFY：ACK 先于 VERIFY 入流，引擎循环顶 maybe_complete_file 先于下一
    /// 读帧（C-8 阶段序），Done 必先落 ctrl 且 phase=VerifyWait 后 VERIFY 才被消费，无竞态。
    #[tokio::test]
    async fn done_routes_to_ctrl_writer() {
        let root = temp_root("ctrl-route");
        let cache = MirrorCache::new(&root, "sess-ctrl").unwrap();
        let manifest = vec![entry(0, "a.bin", 1024)];
        cache.mirror_chunk(0, 0, &[7u8; 1024]).unwrap();
        let (a, mut peer) = duplex(64 * 1024);
        let ctrl_rec = CtrlRec::default();
        let task = tokio::spawn(run_send(
            a,
            Some(ctrl_rec.clone()),
            "sess-ctrl",
            manifest,
            cache,
            None,
            cfg(Duration::from_secs(5)),
            VecSink::new(),
        ));

        let mut buf = Vec::new();
        write_frame(
            &mut peer,
            FrameType::Bitmap,
            &encode_bitmap(&Bitmap {
                file_id: 0,
                contiguous: 0,
                chunks: vec![],
            }),
        )
        .await
        .unwrap();
        let (t, payload) = read_frame(&mut peer, &mut buf).await.unwrap().unwrap();
        assert_eq!(
            t,
            FrameType::Chunk,
            "bulk 面必须仍是 Chunk（Chunk 恒走 bulk）"
        );
        let (hdr, _) = decode_chunk(&payload).unwrap();
        assert_eq!((hdr.file_id, hdr.chunk_index), (0, 0));
        write_frame(
            &mut peer,
            FrameType::Ack,
            &encode_ack(&AckBatch { acks: vec![(0, 0)] }),
        )
        .await
        .unwrap();
        write_frame(
            &mut peer,
            FrameType::Verify,
            &encode_verify(&Verify {
                file_id: 0,
                ok: true,
            }),
        )
        .await
        .unwrap();

        let report = task.await.unwrap().unwrap();
        assert_eq!(report.chunks_confirmed, 1);
        assert_eq!(report.bytes_confirmed, 1024);
        // 会话终局 drop stream → bulk 半程 EOF：Done 未走 bulk 的顺序面证据
        assert!(
            read_frame(&mut peer, &mut buf).await.unwrap().is_none(),
            "bulk 面 Chunk 后必须 EOF（Done 已走 ctrl）"
        );

        // ctrl 面帧序解码：恰 Hello + Done，验收核心「不含 Chunk」
        let rec = ctrl_rec.0.lock().unwrap().clone();
        let mut ctrl_frames = Vec::new();
        let mut rbuf = Vec::new();
        let mut cur: &[u8] = &rec;
        while let Some((t, _)) = read_frame(&mut cur, &mut rbuf).await.unwrap() {
            ctrl_frames.push(t);
        }
        assert_eq!(
            ctrl_frames,
            vec![FrameType::Hello, FrameType::Done],
            "ctrl 面帧序必须恰 Hello→Done 且零 Chunk"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
