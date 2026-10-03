//! T5 集成测试（plan §4 C-9 ①-⑧ 八场景逐字清单）。
//!
//! 互喂组装形态（**禁 mock codec**）：真 [`run_send`]（aerofold-send，dev-dep 仅 tests 消费）
//! ↔ 真 [`run_recv`]（本 crate），HELLO/BITMAP/CHUNK/ACK/DONE/VERIFY 全走真 aerofold-wire
//! codec + aerofold-frameio 信封——契约活体互证面（C-9 ①「跨 crate 互喂」）。组装 helper
//! 形态只读参照 `crates/aerofold-send/tests/push_ack_loop.rs`（temp_dir/make_source/drive
//! 三件套），按互喂所需改写：duplex 4MiB（容下 1MiB 级整帧）、双 abort 触发面。场景④⑤⑧
//! 为 recv 单侧 + 脚本 sender（镜像本 crate session.rs 单测的手工对端最小形态）。
//!
//! 时间面：互喂场景全 `start_paused` 虚拟时钟——**双引擎单时钟共享**：两引擎定时器（recv
//! ACK 批 1s 间隔臂 / send ack_timeout 2s、VERIFY 与刷新位图死线）同挂本 runtime 的同一
//! paused 时轴；[`drive2`] 以 100ms 小步 advance 轮询双方推进至双收场（预算耗尽即失败，
//! 禁真实长睡）。接收引擎本版无自有超时面（Timeout reserved），虚拟时钟实际只承载 recv
//! ACK 间隔臂与 send 退避/死线面的推进。定时裕度设计：recv 1s 冲批恒先于 send 2s ack
//! 超时 → 互喂零退避重传（退避面已由 send 侧测试覆盖）。
//!
//! 场景 ↔ plan C-9 映射：①happy 互喂 ②断点续传互喂 ③VERIFY 失败环互喂 ④crc 错拒+
//! 重传过 ⑤重复分片幂等 ⑥.part 崩溃窗口互喂 ⑦向量双吃 inventory 锚 ⑧越界拒收。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aerofold_frameio::read_frame;
use aerofold_recv::{
    run_recv, PartFile, RecvConfig, RecvError, RecvEvent, RecvEventSink, RecvReport, RecvStore,
};
use aerofold_send::{
    build_manifest, run_send, EventSink, FileEntry, MirrorCache, SendConfig, SendError, SendEvent,
    SendReport, SessionState,
};
use aerofold_wire::transfer::{
    decode_ack, decode_verify, encode_chunk, encode_done, encode_frame, encode_hello, ChunkHeader,
    Done, FrameType, Hello, HelloFile,
};
use crc::{Crc, CRC_32_ISCSI};
use tokio::io::{duplex, AsyncWriteExt, DuplexStream};
use tokio::task::JoinHandle;

const CHUNK_SZ: u32 = 1_048_576; // C-3 下界（decode_hello 校验不撞）
const MIB: u64 = 1_048_576;
/// 场景①与 send T7 场景 1 同参数：单文件 10MiB+13B = 10 满片 + 13B 尾包 = 11 分片。
const TOTAL: u64 = 10 * MIB + 13;
const CHUNKS: u64 = 11;

// 会话 id 常量：全部 [A-Za-z0-9_-]（sanitize_session 恒等，C-9 同源规则下目录名 = 本值）。
const SID_HAPPY: &str = "sess-t5-happy";
const SID_RESUME: &str = "sess-t5-resume";
const SID_VFAIL: &str = "sess-t5-vfail";
const SID_CRC: &str = "sess-t5-crc";
const SID_DUP: &str = "sess-t5-dup";
const SID_CRASH: &str = "sess-t5-crash";
const SID_OOR: &str = "sess-t5-oor";

/// 互喂测试发送配置：window 4（FR-6.5 默认）；ack_timeout 2s 被 recv 1s 冲批臂恒先到——
/// 零退避裕度；verify/bitmap 死线 15s 远大于回帧步数。
fn send_cfg() -> SendConfig {
    SendConfig {
        window: 4,
        ack_timeout: Duration::from_secs(2),
        retry_max: 8,
        chunk_size: CHUNK_SZ,
        bitmap_wait_timeout: Duration::from_secs(15),
        verify_wait_timeout: Duration::from_secs(15),
    }
}

/// 隔离临时目录（进程 id + 用例 tag 防并行互踩）；首调先清残留（镜像 send 测试形态）。
fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("afrecv-t5-it-{}-{}", std::process::id(), tag));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// 源文件生成（b[i] = (i % 251)，plan 场景①逐字公式）。
fn make_source(dir: &Path, name: &str, size: u64) -> PathBuf {
    let p = dir.join(name);
    let bytes: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
    std::fs::write(&p, bytes).unwrap();
    p
}

/// 期望全文件字节（与源同公式——测试真值与引擎取源路径解耦）。
fn expected_content(size: u64) -> Vec<u8> {
    (0..size).map(|i| (i % 251) as u8).collect()
}

/// 期望分片字节（按区间推导）。
fn expected_chunk(total: u64, idx: u32) -> Vec<u8> {
    let start = u64::from(idx) * u64::from(CHUNK_SZ);
    let end = (start + u64::from(CHUNK_SZ)).min(total);
    (start..end).map(|i| (i % 251) as u8).collect()
}

/// 分片字节长（尾包短于 CHUNK_SZ）。
fn chunk_len(total: u64, idx: u32) -> u64 {
    let start = u64::from(idx) * u64::from(CHUNK_SZ);
    (start + u64::from(CHUNK_SZ)).min(total) - start
}

/// 容得下 1MiB 级 CHUNK 整帧的 duplex 对（4MiB 缓冲，镜像 recv 单测形态）。
fn duplex_pair() -> (DuplexStream, DuplexStream) {
    duplex(4 * 1024 * 1024)
}

/// 发送侧事件采集 sink（跨任务 Arc 共享）+ 可选 abort 触发：观察到指定 ChunkConfirmed
/// 即置位 fired，drive2 据此取消 sender（「发至中途 cancel」造点）。
#[derive(Clone, Default)]
struct SendSink {
    events: Arc<Mutex<Vec<SendEvent>>>,
    abort_on: Option<(u8, u32)>,
    fired: Arc<AtomicBool>,
}

impl SendSink {
    fn events(&self) -> std::sync::MutexGuard<'_, Vec<SendEvent>> {
        self.events.lock().unwrap()
    }
}

impl EventSink for SendSink {
    fn on_event(&mut self, ev: SendEvent) {
        if let (
            Some((fid, idx)),
            SendEvent::ChunkConfirmed {
                file_id,
                chunk_index,
                ..
            },
        ) = (self.abort_on, &ev)
        {
            if *file_id == fid && *chunk_index == idx {
                self.fired.store(true, Ordering::SeqCst);
            }
        }
        self.events.lock().unwrap().push(ev);
    }
}

/// 接收侧事件采集 sink + 可选 abort 触发：FileProgress.acked_in_file 达阈值即置位
/// fired，drive2 据此取消 receiver（「收至中途 abort」造点）。
#[derive(Clone, Default)]
struct RecvSink {
    events: Arc<Mutex<Vec<RecvEvent>>>,
    abort_at_progress: Option<u64>,
    fired: Arc<AtomicBool>,
}

impl RecvSink {
    fn events(&self) -> std::sync::MutexGuard<'_, Vec<RecvEvent>> {
        self.events.lock().unwrap()
    }

    fn note_count(&self) -> usize {
        self.events()
            .iter()
            .filter(|ev| matches!(ev, RecvEvent::ProtocolNote(_)))
            .count()
    }
}

impl RecvEventSink for RecvSink {
    fn on_event(&mut self, ev: RecvEvent) {
        if let (Some(threshold), RecvEvent::FileProgress { acked_in_file, .. }) =
            (self.abort_at_progress, &ev)
        {
            if *acked_in_file >= threshold {
                self.fired.store(true, Ordering::SeqCst);
            }
        }
        self.events.lock().unwrap().push(ev);
    }
}

/// 互喂双引擎任务句柄（send/recv 会话结果面；type alias 仅为 clippy type_complexity 出口）。
type InteropHandles = (
    JoinHandle<Result<SendReport, SendError>>,
    JoinHandle<Result<RecvReport, RecvError>>,
);

/// 互喂组装唯一落位点：一 duplex 对，真 run_send ↔ 真 run_recv 各 spawn 于同一 runtime
///（单时钟共享）；线上半管全归双引擎所有（测试不触帧面——无 mock 纪律）。session_id 取
/// &'static（本文件常量），sink 加 'static 上界以满足 tokio::spawn 的 future 约束。
fn spawn_interop(
    session_id: &'static str,
    manifest: Vec<FileEntry>,
    cache: MirrorCache,
    prior: Option<SessionState>,
    root: PathBuf,
    s_sink: impl EventSink + 'static,
    r_sink: impl RecvEventSink + 'static,
) -> InteropHandles {
    let (a, b) = duplex_pair();
    let tx = tokio::spawn(run_send(
        a,
        None::<tokio::io::DuplexStream>,
        session_id,
        manifest,
        cache,
        prior,
        send_cfg(),
        s_sink,
    ));
    let rx = tokio::spawn(run_recv(b, root, None, RecvConfig::default(), r_sink));
    (tx, rx)
}

/// 虚拟时钟驱动（单时钟共享双引擎）：100ms 步 advance 轮询双方；步进前查 abort 触发面
///（置位即取消对应引擎——中断造点），双收场即返回，预算耗尽 = 失败（禁真实长睡）。
async fn drive2<T, U>(
    tx: &JoinHandle<T>,
    rx: &JoinHandle<U>,
    abort_tx: Option<&AtomicBool>,
    abort_rx: Option<&AtomicBool>,
    budget_steps: usize,
) {
    for _ in 0..budget_steps {
        if abort_tx.is_some_and(|f| f.load(Ordering::SeqCst)) {
            tx.abort();
        }
        if abort_rx.is_some_and(|f| f.load(Ordering::SeqCst)) {
            rx.abort();
        }
        if tx.is_finished() && rx.is_finished() {
            return;
        }
        tokio::time::advance(Duration::from_millis(100)).await;
    }
    panic!("virtual-time budget exhausted before settle");
}

// ---- 场景④⑤⑧脚本 sender 的帧构造件（镜像 session.rs 单测手工对端最小形态）----

fn crc32c(bytes: &[u8]) -> u32 {
    Crc::<u32>::new(&CRC_32_ISCSI).checksum(bytes)
}

fn blake3_hex(bytes: &[u8]) -> String {
    blake3::Hasher::new()
        .update(bytes)
        .finalize()
        .to_hex()
        .to_string()
}

/// 按内容清单构造 HELLO 整帧（size/blake3 自洽使全环 verify 可过）。
fn hello_frame(sid: &str, contents: &[&[u8]], chunk_size: u32) -> Vec<u8> {
    let h = Hello {
        session_id: sid.to_owned(),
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
    };
    encode_frame(FrameType::Hello, &encode_hello(&h)).unwrap()
}

fn chunk_frame(fid: u8, idx: u32, bytes: &[u8]) -> Vec<u8> {
    chunk_frame_crc(fid, idx, crc32c(bytes), bytes)
}

/// crc 手工指定版（坏 crc 用例：载荷如实、头部 crc 篡改 = 线上位翻转形态）。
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

/// 消费引擎写出的下一帧（run_recv 返回后 server 半端 drop，读帧后终至 EOF）。
async fn next_frame(client: &mut DuplexStream) -> (FrameType, Vec<u8>) {
    let mut buf = Vec::new();
    read_frame(client, &mut buf)
        .await
        .unwrap()
        .expect("frame expected before EOF")
}

/// 场景①（C-9 ①）互喂 happy：真 run_send ↔ 真 run_recv 单文件 11 分片全环——双 Ok；
/// send report 恰 11 确认零重传；recv report files_verified=1/口径全对；最终文件逐字节
/// 对 b[i]=(i%251) 公式；recv 事件序 = SessionStarted → FileProgress×11（acked 严格递增）
/// → FileVerified → SessionDone。
#[tokio::test(start_paused = true)]
async fn scenario1_interop_happy_full_transfer_matches_formula() {
    let src_dir = temp_dir("s1-src");
    let cache_root = temp_dir("s1-cache");
    let root = temp_dir("s1-recv");
    let src = make_source(&src_dir, "a.bin", TOTAL);
    let manifest = build_manifest(&[src], CHUNK_SZ).unwrap();
    let cache = MirrorCache::new(&cache_root, SID_HAPPY).unwrap();
    let s_sink = SendSink::default();
    let r_sink = RecvSink::default();
    let (tx, rx) = spawn_interop(
        SID_HAPPY,
        manifest,
        cache,
        None,
        root.clone(),
        s_sink.clone(),
        r_sink.clone(),
    );
    drive2(&tx, &rx, None, None, 400).await;
    let s_report = tx.await.unwrap().unwrap();
    let r_report = rx.await.unwrap().unwrap();

    // 双 Ok：send report 11 确认逐字段精确（零重传零缓存取用）
    assert_eq!(
        s_report,
        SendReport {
            files: 1,
            chunks_confirmed: 11,
            bytes_confirmed: TOTAL,
            retransmits: 0,
            from_cache: 0,
            events_dropped: 0,
        }
    );
    // recv report：口径全对（生命周期累计 = 全量；无重传面）
    assert_eq!(
        r_report,
        RecvReport {
            files_verified: 1,
            bytes_total: TOTAL,
            chunks_acked: 11,
            retransmits_seen: 0,
        }
    );
    // 最终文件逐字节对公式（转正序后 .part 消失）
    assert_eq!(
        std::fs::read(root.join(SID_HAPPY).join("a.bin")).unwrap(),
        expected_content(TOTAL),
        "最终文件必须逐字节对 b[i]=(i%251) 公式"
    );
    assert!(!root.join(SID_HAPPY).join("f0.part").exists());
    // recv 事件序：SessionStarted → FileProgress×11（分片到达序 = acked 严格递增）→
    // FileVerified → SessionDone（C-6 事件面全序）
    let mut want = vec![RecvEvent::SessionStarted {
        files: 1,
        total_bytes: TOTAL,
    }];
    for k in 1..=CHUNKS {
        want.push(RecvEvent::FileProgress {
            file_id: 0,
            acked_in_file: k,
            total_in_file: CHUNKS,
        });
    }
    want.push(RecvEvent::FileVerified { file_id: 0 });
    want.push(RecvEvent::SessionDone {
        files_verified: 1,
        bytes_total: TOTAL,
    });
    assert_eq!(
        *r_sink.events(),
        want,
        "recv 事件序 SessionStarted→FileProgress×11→FileVerified→SessionDone"
    );
    drop(r_sink.events());
    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&cache_root);
    let _ = std::fs::remove_dir_all(&root);
}

/// 场景②（C-9 ②）互喂断点续传：run 1 观察到 ChunkConfirmed{0,2} 即 abort send future →
/// recv 落盘部分（.part+store 在）后死于会话中途 clean EOF；run 2 同 session_id + prior
/// state（C-10 state.json 恢复）+ 新 run_recv 同 root（恢复态位图从 store 出）→ 完成。
/// 断言「只补缺」双向口径：recv run2 chunks_acked/bytes_total = 缺口、send run2 确认面 =
/// 缺口且 retransmits=0；终盘逐字节对公式。
#[tokio::test(start_paused = true)]
async fn scenario2_interop_resume_fills_only_missing() {
    let src_dir = temp_dir("s2-src");
    let cache_root = temp_dir("s2-cache");
    let root = temp_dir("s2-recv");
    let src = make_source(&src_dir, "a.bin", TOTAL);
    let manifest = build_manifest(&[src], CHUNK_SZ).unwrap();
    let cache = MirrorCache::new(&cache_root, SID_RESUME).unwrap();
    let s_sink = SendSink {
        abort_on: Some((0, 2)),
        ..SendSink::default()
    };
    let r_sink = RecvSink::default();
    let (tx, rx) = spawn_interop(
        SID_RESUME,
        manifest.clone(),
        cache.clone(),
        None,
        root.clone(),
        s_sink.clone(),
        r_sink,
    );
    drive2(&tx, &rx, Some(&s_sink.fired), None, 300).await;
    // run 1 终局面：send 被中途 cancel；recv 死于会话中途 clean EOF（协议面弃会话）
    let join_err = tx.await.unwrap_err();
    assert!(join_err.is_cancelled(), "sender must be aborted mid-flight");
    let r1 = rx.await.unwrap().unwrap_err();
    assert!(
        matches!(
            r1,
            RecvError::Protocol("stream closed before session complete")
        ),
        "recv must die of mid-session clean EOF, got {r1:?}"
    );
    // 断点材料落地面：store 位图 = 已 commit 分片（必含首批 4 片、必留缺口）；.part 在；
    // state.json 已随 ACK 持久化（C-10）
    let b1: HashSet<u32> = {
        let store = RecvStore::open(&root, SID_RESUME).unwrap();
        store
            .bitmap(0)
            .unwrap()
            .into_iter()
            .map(|(i, _)| i)
            .collect()
    };
    assert!(
        (0..4u32).all(|i| b1.contains(&i)),
        "首批已 commit 分片必在位图，got {b1:?}"
    );
    assert!(
        b1.len() < 11,
        "中断必须留缺口（否则恢复场景退化），got {b1:?}"
    );
    assert!(root.join(SID_RESUME).join("f0.part").exists(), ".part 在");
    let prior = SessionState::load(&cache.state_path())
        .unwrap()
        .expect("state.json persisted before abort (C-10)");
    assert!(!prior.files[0].acked.is_empty());

    // run 2：同 session_id + prior state + 新 run_recv 同 root（恢复态）——只补缺
    let missing: Vec<u32> = (0..CHUNKS as u32).filter(|i| !b1.contains(i)).collect();
    let missing_bytes: u64 = missing.iter().map(|i| chunk_len(TOTAL, *i)).sum();
    let skipped = prior.files[0]
        .acked
        .iter()
        .filter(|i| b1.contains(i))
        .count() as u64;
    let s_sink2 = SendSink::default();
    let r_sink2 = RecvSink::default();
    let (tx2, rx2) = spawn_interop(
        SID_RESUME,
        manifest,
        cache,
        Some(prior),
        root.clone(),
        s_sink2.clone(),
        r_sink2,
    );
    drive2(&tx2, &rx2, None, None, 400).await;
    let s2 = tx2.await.unwrap().unwrap();
    let r2 = rx2.await.unwrap().unwrap();

    // 「只补缺」双向口径对账：send 确认面 = 缺口（retransmits=0 = 恢复路径零退避浪费）
    assert_eq!(
        s2,
        SendReport {
            files: 1,
            chunks_confirmed: missing.len() as u64,
            bytes_confirmed: missing_bytes,
            retransmits: 0,
            from_cache: 0,
            events_dropped: 0,
        },
        "missing = {missing:?}"
    );
    // recv chunks_acked 总口径 = 缺口（恢复位图外的分片恰补齐）
    assert_eq!(
        r2,
        RecvReport {
            files_verified: 1,
            bytes_total: missing_bytes,
            chunks_acked: missing.len() as u64,
            retransmits_seen: 0,
        },
        "missing = {missing:?}"
    );
    // send 恢复事件：skipped = |prior.acked ∩ 对端位图|（C-10 预填计数）
    assert!(s_sink2.events().contains(&SendEvent::ResumedFromState {
        skipped_chunks: skipped
    }));
    // 终盘合成逐字节对公式 + verified 位已 commit
    assert_eq!(
        std::fs::read(root.join(SID_RESUME).join("a.bin")).unwrap(),
        expected_content(TOTAL)
    );
    let verified = {
        let store = RecvStore::open(&root, SID_RESUME).unwrap();
        (store.verified(0).unwrap(), store.bitmap(0).unwrap().len())
    };
    assert_eq!(verified, (true, 11));
    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&cache_root);
    let _ = std::fs::remove_dir_all(&root);
}

/// 场景③（C-9 ③）互喂 VERIFY 失败环：send manifest 手造错 blake3（与实际文件恒不符）→
/// recv 每轮复算 fail + 刷新空位图 → send 按位图全量重传 → …… 计数口径：recv 在第
/// retry_max+1=9 次 fail 终错（retries 8≥8 先发裁决帧再 Err）；send 在第 9 个 ok=false
/// 帧终错（verify_fails 9>8）——两侧同轮收敛，终态一致 = 双 VerifyFailed + 未转正。
#[tokio::test(start_paused = true)]
async fn scenario3_interop_verify_fail_loop_ends_verify_failed_on_both_sides() {
    let src_dir = temp_dir("s3-src");
    let cache_root = temp_dir("s3-cache");
    let root = temp_dir("s3-recv");
    let src = make_source(&src_dir, "a.bin", TOTAL);
    let mut manifest = build_manifest(&[src], CHUNK_SZ).unwrap();
    manifest[0].blake3 = [0xAA; 32]; // 手造错 hash：与真实内容 blake3 恒异 → 每轮复算必败
    let cache = MirrorCache::new(&cache_root, SID_VFAIL).unwrap();
    let s_sink = SendSink::default();
    let r_sink = RecvSink::default();
    let (tx, rx) = spawn_interop(
        SID_VFAIL,
        manifest,
        cache,
        None,
        root.clone(),
        s_sink,
        r_sink.clone(),
    );
    drive2(&tx, &rx, None, None, 1500).await;
    // 两侧终错一致（≤ retry_max=8 耗尽即终局）
    let s_err = tx.await.unwrap().unwrap_err();
    assert!(
        matches!(s_err, SendError::VerifyFailed { file_id: 0 }),
        "got {s_err:?}"
    );
    let r_err = rx.await.unwrap().unwrap_err();
    assert!(
        matches!(r_err, RecvError::VerifyFailed { file_id: 0 }),
        "got {r_err:?}"
    );
    // 终态一致面：零转正（最终名不在、.part 保留、verified 位未 commit）
    assert!(!root.join(SID_VFAIL).join("a.bin").exists());
    assert!(root.join(SID_VFAIL).join("f0.part").exists());
    let verified = {
        let store = RecvStore::open(&root, SID_VFAIL).unwrap();
        store.verified(0).unwrap()
    };
    assert!(!verified);
    // recv 事件面：重收环内零 FileVerified（转正只在 ok 路径）、零 SessionDone（错误路径
    // 不经 finish 结算）
    let ev = r_sink.events();
    assert!(
        ev.iter().all(|e| !matches!(
            e,
            RecvEvent::FileVerified { .. } | RecvEvent::SessionDone { .. }
        )),
        "got {ev:?}"
    );
    drop(ev);
    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&cache_root);
    let _ = std::fs::remove_dir_all(&root);
}

/// 场景④（C-9 ④）crc 错拒+重传过（recv 单侧 + 脚本 sender）：坏 crc 帧 → ProtocolNote +
/// 丢弃不入批不发 ACK（等重传）→ 对帧重传 → commit 入批 → DONE 触发尾批 ACK → VERIFY
/// ok 转正；retransmits_seen 计「crc 错后重传补齐」。
#[tokio::test]
async fn scenario4_bad_crc_frame_rejected_then_retransmit_passes() {
    let root = temp_dir("s4-recv");
    let content: Vec<u8> = (0..64u8).collect();
    let (mut client, server) = duplex_pair();
    client
        .write_all(&hello_frame(SID_CRC, &[&content], CHUNK_SZ))
        .await
        .unwrap();
    client
        .write_all(&chunk_frame_crc(0, 0, 0xdead_beef, &content))
        .await
        .unwrap();
    client
        .write_all(&chunk_frame(0, 0, &content))
        .await
        .unwrap();
    client.write_all(&done_frame(0)).await.unwrap();
    let sink = RecvSink::default();
    let report = run_recv(
        server,
        root.clone(),
        None,
        RecvConfig::default(),
        sink.clone(),
    )
    .await
    .unwrap();
    // 口径：坏 crc 分片从未入账——chunks_acked=1 恰一条；重传补齐计 retransmits_seen
    assert_eq!(
        report,
        RecvReport {
            files_verified: 1,
            bytes_total: 64,
            chunks_acked: 1,
            retransmits_seen: 1,
        }
    );
    let (t, _) = next_frame(&mut client).await; // BITMAP（新态空）
    assert_eq!(t, FrameType::Bitmap);
    let (t, p) = next_frame(&mut client).await;
    assert_eq!(t, FrameType::Ack);
    assert_eq!(
        decode_ack(&p).unwrap().acks,
        vec![(0, 0)],
        "恰一条 ACK：坏 crc 分片从未入批不发 ACK"
    );
    let (t, p) = next_frame(&mut client).await;
    assert_eq!(t, FrameType::Verify);
    assert!(decode_verify(&p).unwrap().ok);
    assert_eq!(sink.note_count(), 1, "坏 crc 恰一条 ProtocolNote");
    // 对帧落盘 → 转正：最终文件内容为真
    assert_eq!(
        std::fs::read(root.join(SID_CRC).join("f0.bin")).unwrap(),
        content
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// 场景⑤（C-9 ⑤）重复分片幂等（recv 单侧 + 脚本 sender）：同帧双发 → has_chunk 快道
/// 补 ACK 不重写——文件内容不变（单分片长）、位图一条、再确认计 retransmits_seen 且与
/// chunks_acked 同账（report.rs 口径「含再确认」）。
#[tokio::test]
async fn scenario5_duplicate_chunk_reacked_not_rewritten() {
    let root = temp_dir("s5-recv");
    let content: Vec<u8> = (0..100u8).collect();
    let (mut client, server) = duplex_pair();
    client
        .write_all(&hello_frame(SID_DUP, &[&content], CHUNK_SZ))
        .await
        .unwrap();
    client
        .write_all(&chunk_frame(0, 0, &content))
        .await
        .unwrap();
    client
        .write_all(&chunk_frame(0, 0, &content))
        .await
        .unwrap(); // 同帧再发
    client.write_all(&done_frame(0)).await.unwrap();
    let report = run_recv(
        server,
        root.clone(),
        None,
        RecvConfig::default(),
        RecvSink::default(),
    )
    .await
    .unwrap();
    assert_eq!(
        report,
        RecvReport {
            files_verified: 1,
            bytes_total: 200, // 再确认与 chunks_acked/bytes_total 同账（含再确认口径）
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
        "重复分片逐条补 ACK（快道直发，不落盘）"
    );
    let (t, p) = next_frame(&mut client).await;
    assert_eq!(t, FrameType::Verify);
    assert!(decode_verify(&p).unwrap().ok);
    // 不重写证据链：位图恰一条（has_chunk 快道未走 record）+ 文件内容不变（单分片长）
    let bitmap_len = {
        let store = RecvStore::open(&root, SID_DUP).unwrap();
        store.bitmap(0).unwrap().len()
    };
    assert_eq!(bitmap_len, 1);
    assert_eq!(
        std::fs::read(root.join(SID_DUP).join("f0.bin")).unwrap(),
        content
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// 场景⑥（C-9 ⑥）.part 崩溃窗口（互喂）：run 1 recv 处理完首批 4 分片即 abort（模拟
/// 断电）→ 手工把 chunk 4 写进 .part 而**不入 SQLite**（构造「.part 有据、位图无」的
/// 崩溃窗失步形态）→ run 2 新 run_recv 同 root 恢复态：位图恰不含未 commit 分片 →
/// send 重传同偏移覆写（FR-6.8 对偶单向安全）→ 完成逐字节对公式。
#[tokio::test(start_paused = true)]
async fn scenario6_interop_part_crash_window_resume_overwrites_safely() {
    let src_dir = temp_dir("s6-src");
    let cache_root = temp_dir("s6-cache");
    let root = temp_dir("s6-recv");
    let src = make_source(&src_dir, "a.bin", TOTAL);
    let manifest = build_manifest(&[src], CHUNK_SZ).unwrap();
    let cache = MirrorCache::new(&cache_root, SID_CRASH).unwrap();
    let s_sink = SendSink::default();
    // 触发面：FileProgress 达 4（首批 0..3 全 commit）即 abort recv——窗口内无第 5 片
    //（window=4，ACK 未回流前 send 不再推），断点确定性地停在 {0,1,2,3}
    let r_sink = RecvSink {
        abort_at_progress: Some(4),
        ..RecvSink::default()
    };
    let (tx, rx) = spawn_interop(
        SID_CRASH,
        manifest,
        cache,
        None,
        root.clone(),
        s_sink,
        r_sink.clone(),
    );
    drive2(&tx, &rx, None, Some(&r_sink.fired), 300).await;
    // run 1 终局面：recv 被中止（模拟断电）；send 死于会话中途 clean EOF
    let join_err = rx.await.unwrap_err();
    assert!(
        join_err.is_cancelled(),
        "receiver must be aborted mid-flight"
    );
    let s1 = tx.await.unwrap().unwrap_err();
    assert!(
        matches!(
            s1,
            SendError::Protocol("stream closed before session complete")
        ),
        "got {s1:?}"
    );
    // 崩溃窗构造：.part 追写 chunk 4（有据），SQLite 不记（位图无）——失步方向 = 单向安全面
    let mut pf = PartFile::open(&root, SID_CRASH, 0).unwrap();
    pf.write_chunk(4, u64::from(CHUNK_SZ), &expected_chunk(TOTAL, 4))
        .unwrap();
    drop(pf);
    let b1: HashSet<u32> = {
        let store = RecvStore::open(&root, SID_CRASH).unwrap();
        store
            .bitmap(0)
            .unwrap()
            .into_iter()
            .map(|(i, _)| i)
            .collect()
    };
    assert_eq!(b1, [0u32, 1, 2, 3].into(), "位图恰含首批已 commit 分片");
    assert!(
        !b1.contains(&4),
        "未 commit 分片必须不在位图（位图权威方语义）"
    );

    // run 2：新 run_recv 同 root（恢复态）+ 全新 send——重传覆盖安全。send 按恢复位图
    // 对账：位图内 0..3 并入确认集不重发，恰推补集 {4..10}（手写未 commit 的 chunk 4 在
    // 补集中 = 覆写验证点）
    let missing: Vec<u32> = (0..CHUNKS as u32).filter(|i| !b1.contains(i)).collect();
    let missing_bytes: u64 = missing.iter().map(|i| chunk_len(TOTAL, *i)).sum();
    let src2 = make_source(&src_dir, "a.bin", TOTAL);
    let manifest2 = build_manifest(&[src2], CHUNK_SZ).unwrap();
    let cache2 = MirrorCache::new(&temp_dir("s6-cache2"), SID_CRASH).unwrap();
    let (tx2, rx2) = spawn_interop(
        SID_CRASH,
        manifest2,
        cache2,
        None,
        root.clone(),
        SendSink::default(),
        RecvSink::default(),
    );
    drive2(&tx2, &rx2, None, None, 400).await;
    let s2 = tx2.await.unwrap().unwrap();
    let r2 = rx2.await.unwrap().unwrap();
    // send 只推位图补集（零重传零缓存取用）；recv 口径 = 补集（快道面不触发：send 不重发
    // 位图内分片，故 retransmits_seen=0）
    assert_eq!(
        s2,
        SendReport {
            files: 1,
            chunks_confirmed: missing.len() as u64,
            bytes_confirmed: missing_bytes,
            retransmits: 0,
            from_cache: 0,
            events_dropped: 0,
        },
        "missing = {missing:?}"
    );
    assert_eq!(
        r2,
        RecvReport {
            files_verified: 1,
            bytes_total: missing_bytes,
            chunks_acked: missing.len() as u64,
            retransmits_seen: 0,
        },
        "missing = {missing:?}"
    );
    // 重传覆写幂等安全：含手写 chunk 4 的 .part 经全量重传后终盘逐字节对公式
    assert_eq!(
        std::fs::read(root.join(SID_CRASH).join("a.bin")).unwrap(),
        expected_content(TOTAL)
    );
    assert!(!root.join(SID_CRASH).join("f0.part").exists());
    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&cache_root);
    let _ = std::fs::remove_dir_all(&root);
}

/// 加载共享向量（镜像 tests/vectors.rs 的 CARGO_MANIFEST_DIR 锚定模式）。
fn load_vectors(file: &str) -> Vec<serde_json::Value> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../wire/vectors/");
    let raw = std::fs::read_to_string(format!("{path}{file}"))
        .expect("vector file missing: wire/vectors/transfer-*.json 落盘必须先于本测试");
    serde_json::from_str(&raw).expect("vector file is valid JSON array")
}

/// 场景⑦（C-9 ⑦）向量双吃回归锚：五件 40 向量在本文件独立再钉一道——向量与 send 引擎
/// 同源（wire/vectors/transfer-*.json 双吃真源），tests/vectors.rs 若与向量文件或 send 侧
/// 漂移即本锚红；值级断言归 vectors.rs，本文件只守 inventory 不重复。
#[test]
fn scenario7_vector_inventory_anchor_same_as_send_source() {
    let counts: Vec<(&str, usize)> = [
        "transfer-hello.json",
        "transfer-bitmap.json",
        "transfer-chunk.json",
        "transfer-ack.json",
        "transfer-verify-done.json",
    ]
    .iter()
    .map(|f| (*f, load_vectors(f).len()))
    .collect();
    assert_eq!(
        counts,
        vec![
            ("transfer-hello.json", 17),
            ("transfer-bitmap.json", 6),
            ("transfer-chunk.json", 6),
            ("transfer-ack.json", 5),
            ("transfer-verify-done.json", 6),
        ],
        "C-14 逐件计数锚"
    );
    assert_eq!(
        counts.iter().map(|(_, n)| n).sum::<usize>(),
        40,
        "C-14 = 40（与 send 同源向量账目）"
    );
}

/// 场景⑧（C-9 ⑧）越界拒收（recv 单侧 + 脚本 sender）：单文件 manifest 下发 file_id=1
/// 与 chunk_index 越分片总数两形态，各自 = Protocol 关闭会话（会话层界判定先于一切，
/// §9-0 F4 防稀疏文件磁盘炸弹）。
#[tokio::test]
async fn scenario8_out_of_bounds_frames_rejected() {
    let content: Vec<u8> = (0..100u8).collect();

    // 形态一：file_id ≥ files.len()（单文件清单发 file_id=1）
    let root = temp_dir("s8-fid");
    let (mut client, server) = duplex_pair();
    client
        .write_all(&hello_frame(SID_OOR, &[&content], CHUNK_SZ))
        .await
        .unwrap();
    client
        .write_all(&chunk_frame(1, 0, &[0u8; 16]))
        .await
        .unwrap();
    let err = run_recv(
        server,
        root,
        None,
        RecvConfig::default(),
        RecvSink::default(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, RecvError::Protocol("chunk file_id out of range")),
        "got {err:?}"
    );

    // 形态二：chunk_index ≥ ceil(size/chunk_size) = 1
    let root = temp_dir("s8-idx");
    let (mut client, server) = duplex_pair();
    client
        .write_all(&hello_frame(SID_OOR, &[&content], CHUNK_SZ))
        .await
        .unwrap();
    client
        .write_all(&chunk_frame(0, 1, &[0u8; 16]))
        .await
        .unwrap();
    let err = run_recv(
        server,
        root,
        None,
        RecvConfig::default(),
        RecvSink::default(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, RecvError::Protocol("chunk_index beyond chunk count")),
        "got {err:?}"
    );
}
