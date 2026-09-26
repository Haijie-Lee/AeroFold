//! 会话核心：HELLO → BITMAP 对账 → diff 待传队列（C-8 阶段序 + C-9/C-10 恢复语义）。
//!
//! T6 交付「准备 + 对账」段；推送/ACK 环在 T7 合入（见 [`run_send`] 步骤⑦占位）。
//!
//! 报备（编排者预裁定）：FileEntry 不承载 session_id（清单 = 纯文件快照），故 [`run_send`]
//! 以独立入参接收 session_id——plan T6 签名缺此参的缺口按此补齐，U-C-03 按名接线。
//!
//! 事件先后（两种合法顺序钉死后者）：[`SendEvent::SessionStarted`] 于 HELLO 写出后即发
//! （C-12 语义锚）；[`SendEvent::ResumedFromState`] 于 BITMAP 收齐后发——skipped_chunks =
//! |acked ∩ 对端 BITMAP| 须位图到齐才可计，先发只能报 0 初值再回填，本实现直接后发带真值。

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use aerofold_wire::transfer::{decode_bitmap, encode_hello, Bitmap, FrameType, Hello, HelloFile};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::cache::MirrorCache;
use crate::config::SendConfig;
use crate::error::SendError;
use crate::event::{EventSink, SendEvent};
use crate::frame_io::{codec_err, read_frame, write_frame};
use crate::manifest::FileEntry;
use crate::report::SendReport;
use crate::state::{hex_lower, SessionState};

/// 发送会话状态承载（plan T6：持有 manifest/state/cache/config/sink；状态全在本体，
/// T7 推送环以单任务 select! 驱动本体的方法，不 spawn 共享态任务）。
pub struct SendSession {
    manifest: Vec<FileEntry>,
    prior: Option<SessionState>,
    cache: MirrorCache,
    config: SendConfig,
    sink: Box<dyn EventSink>,
}

impl SendSession {
    /// 组装会话（sink 装箱：run_send 吃 `impl EventSink`，本体统一持 trait 对象）。
    pub fn new(
        manifest: Vec<FileEntry>,
        cache: MirrorCache,
        prior: Option<SessionState>,
        config: SendConfig,
        sink: Box<dyn EventSink>,
    ) -> Self {
        SendSession {
            manifest,
            cache,
            prior,
            config,
            sink,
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
    fn check_prior(&self, session_id: &str) -> Result<(), SendError> {
        let Some(prior) = &self.prior else {
            return Ok(());
        };
        if prior.session_id != session_id {
            return Err(SendError::StateCorrupt("state.json: session_id mismatch"));
        }
        if !prior.matches_manifest(&self.manifest, self.config.chunk_size) {
            return Err(SendError::StateCorrupt("state.json: manifest mismatch"));
        }
        Ok(())
    }

    /// ③ HELLO 组装（C-3）：blake3 = FileEntry 的 [u8;32] → 64 小写 hex
    /// （复用 state::hex_lower 手写编码器，防散落实现漂移；GC12 禁 hex crate）。
    fn hello(&self, session_id: &str) -> Hello {
        Hello {
            session_id: session_id.to_string(),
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

    /// ③ HELLO 写出（C-8 阶段序第一步）。
    /// &mut self 理由同 collect_bitmaps：await 跨持有本体引用，保证 run_send future: Send。
    async fn send_hello<W: AsyncWrite + Unpin>(
        &mut self,
        session_id: &str,
        w: &mut W,
    ) -> Result<(), SendError> {
        write_frame(w, FrameType::Hello, &encode_hello(&self.hello(session_id))).await?;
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
        let deadline = tokio::time::Instant::now() + self.config.bitmap_wait_timeout;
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
                // codec/IO 错透传（read_frame 已映射；不吞不改写）
                Err(e) => return Err(e),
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
}

/// 发送会话入口（U-C-03 按名接线；契约页 C-10/C-11 以此符号指称）。
///
/// T6 交付段流程：①C-9 核减守门 → ②恢复一致性 → ③HELLO → SessionStarted → ④收齐位图
/// （超时/注记/越界校验）→ ResumedFromState（恢复会话时）→ ⑤⑥diff 入队 → ⑦占位返回。
/// 推送/ACK 环 T7 合入（步骤⑦注释为接管点）。
pub async fn run_send<S>(
    stream: S,
    session_id: &str,
    manifest: Vec<FileEntry>,
    cache: MirrorCache,
    prior: Option<SessionState>,
    config: SendConfig,
    // 'static 上界：本体以 Box<dyn EventSink> 持 sink（trait 对象默认 'static）
    sink: impl EventSink + 'static,
) -> Result<SendReport, SendError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut session = SendSession::new(manifest, cache, prior, config, Box::new(sink));
    session.prepare_space()?; // ① C-9 核减公式守门（先于任何写盘/写流）
    session.check_prior(session_id)?; // ② C-10 恢复一致性
    let mut stream = stream;
    session.send_hello(session_id, &mut stream).await?; // ③ C-8 阶段序第一步
    session.announce_started();
    let peer = session.collect_bitmaps(&mut stream).await?; // ④
    if session.prior.is_some() {
        // 钉在位图收齐后（见模块 doc：skipped = |acked ∩ BITMAP| 此时才可计）
        let skipped = session.skipped_chunks(&peer);
        session.sink.on_event(SendEvent::ResumedFromState {
            skipped_chunks: skipped,
        });
    }
    let queue = session.diff_queue(&peer); // ⑤⑥
                                           // ⑦ T7 接管点：推送/ACK 环在此消费 queue（窗口化 + 写穿透确认 + 退避重传 + DONE/VERIFY），
                                           // 随 SendReport::stub 一并删除本注释（plan R-8 防字面执行者遗留）；T6 以全零 stub 占位。
    let _ = queue;
    Ok(SendReport::stub())
}

/// 分片总数 = ceil(size / chunk_size)（C-4 越界判定的上界；size ≥ 1 由清单层校验保证）。
fn chunk_count(size: u64, chunk_size: u32) -> u64 {
    size.div_ceil(u64::from(chunk_size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::VecSink;
    use crate::state::FileState;
    use aerofold_wire::transfer::{decode_hello, encode_bitmap, encode_done, Done};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tokio::io::duplex;

    const MIB: u64 = 1_048_576;

    /// 隔离临时 cache root（进程 id + 用例 tag 防并行互踩）；首调先清残留（镜像 T5 模式）。
    fn temp_root(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("afsend-t6-sess-{}-{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// 测试清单条目（不经 build_manifest——T6 只消费清单，blake3 用可推断占位字节）。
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

    /// 测试配置：chunk_size 钉 C-3 下界 1MiB（与 T7 集成同一口径）；位图死线用例自定。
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

    /// 对账段端到端：HELLO 下行 → 非 BITMAP 帧注记忽略 → 双文件位图收齐 → Ok(stub)；
    /// 恢复会话 skipped_chunks = |acked ∩ BITMAP| = 2；事件序 = 模块 doc 钉定
    /// （SessionStarted → ProtocolNote → ResumedFromState）。
    #[tokio::test]
    async fn bitmap_round_trip_notes_and_resume() {
        let root = temp_root("resume");
        let cache = MirrorCache::new(&root, "sess-resume").unwrap();
        let manifest = vec![entry(0, "a.bin", 3 * MIB), entry(1, "b.bin", MIB)];
        let prior = prior_with_acked("sess-resume", &manifest, vec![0, 2]);
        let (a, mut peer) = duplex(64 * 1024);
        let sink = SharedSink::default();
        let task = tokio::spawn(run_send(
            a,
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

        let report = task.await.unwrap().unwrap();
        assert_eq!(report, SendReport::stub(), "T6 占位结算必须全零");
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
}
