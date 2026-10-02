//! T7 推送/ACK 环集成测试（plan 场景 1-7 逐字清单）。
//!
//! 形态：`tokio::io::duplex(64KiB)` + 脚本化 fake receiver（测试内 async fn）——HELLO/BITMAP/
//! CHUNK/ACK/DONE/VERIFY 全走真 aerofold-wire codec（decode_hello/decode_chunk/encode_ack/
//! encode_verify…），按脚本表驱动（位图预置 / 丢帧 / 丢首 ack / VERIFY 应答脚本 / 写穿透
//! 延迟）。时间面：全部 `start_paused` 虚拟时钟 + 100ms 步进 advance 驱动超时与退避
//! （禁真实长睡）；duplex I/O 为真实执行面，advance 的 yield 点即任务调度点。
//!
//! 与真接收端的既知差异（fake 边界，不构成自欺）：crc32c 复算与整文件 blake3 复算属接收端
//! 程序职责面（C-4/C-7），本 fake 以「内容逐字节对公式」替代（真值源与引擎取源路径解耦）；
//! dev-dependencies 恰一行约束下不引 crc/blake3 测试面。写穿透延迟以脚本化 sleep 模拟
//! （plan T7「写延迟用 advance」）。

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aerofold_send::{
    build_manifest, read_frame, run_send, write_frame, EventSink, FileEntry, MirrorCache,
    SendConfig, SendError, SendEvent, SendReport, SessionState,
};
use aerofold_wire::transfer::{
    decode_chunk, decode_done, decode_hello, encode_ack, encode_bitmap, encode_verify, AckBatch,
    Bitmap, FrameType, Verify,
};
use tokio::io::{duplex, AsyncReadExt, DuplexStream};

const CHUNK_SZ: u32 = 1_048_576; // C-3 下界（彩排 F7 口径，decode_hello 校验不撞）
const MIB: u64 = 1_048_576;

/// 集成测试配置：ack_timeout 2s（虚拟时钟下等效瞬时）；verify/bitmap 死线 15s 远大于
/// 握手/回帧步数，防误伤；window 4 = 默认（窗口化可观测）。
fn test_cfg() -> SendConfig {
    SendConfig {
        window: 4,
        ack_timeout: Duration::from_secs(2),
        retry_max: 8,
        chunk_size: CHUNK_SZ,
        bitmap_wait_timeout: Duration::from_secs(15),
        verify_wait_timeout: Duration::from_secs(15),
    }
}

/// 隔离临时目录（进程 id + 用例 tag 防并行互踩）；首调先清残留。
fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("afsend-t7-it-{}-{}", std::process::id(), tag));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// 源文件生成（b[i] = (i % 251)，plan 场景 1 逐字公式）。
fn make_source(dir: &Path, name: &str, size: u64) -> PathBuf {
    let p = dir.join(name);
    let bytes: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
    std::fs::write(&p, bytes).unwrap();
    p
}

/// 期望分片字节（与文件同公式按区间推导——测试真值与引擎取源路径解耦）。
fn expected_chunk(total: u64, chunk_size: u64, idx: u32) -> Vec<u8> {
    let start = u64::from(idx) * chunk_size;
    let end = (start + chunk_size).min(total);
    (start..end).map(|i| (i % 251) as u8).collect()
}

/// 跨任务采集事件面（Arc<Mutex> 保 EventSink::Send 上界；直调序 = Vec 序）。
#[derive(Clone, Default)]
struct SharedSink(Arc<Mutex<Vec<SendEvent>>>);

impl EventSink for SharedSink {
    fn on_event(&mut self, ev: SendEvent) {
        self.0.lock().unwrap().push(ev);
    }
}

/// fake receiver 共享面（测试主线程断言消费）。
#[derive(Default)]
struct RxShared {
    /// (file_id, chunk_index) → (首写内容, 写盘次数)；FR-6.8 幂等去重 = 已存在不重写不计数。
    chunks: HashMap<(u8, u32), (Vec<u8>, u32)>,
    /// 帧序日志（"chunk f:i" / "done f" / "verify f ok=bool"）——file_id 序与 DONE/VERIFY 时序断言面。
    log: Vec<String>,
}

/// VERIFY 应答脚本步（C-7）：Ok = 终局通过；FailRefresh = ok=false + 紧跟刷新 BITMAP。
#[derive(Debug)]
enum VerifyStep {
    Ok,
    FailRefresh(Vec<u32>),
}

/// receiver 行为脚本（表驱动面）。
#[derive(Default)]
struct RxScript {
    /// C-5 预置位图（对端已有集合，声明面）；缺省按 store 存量推导（续跑场景）。
    preset: Vec<(u8, Vec<u32>)>,
    /// 收到即弃（不写盘不 ack——对端丢帧面）。
    discard: Vec<(u8, u32)>,
    /// 首到不回 ack（触发 C-8 退避重传），重到正常回。
    drop_first_ack: Vec<(u8, u32)>,
    /// 永不回 ack（黑洞分片——写盘照常、ack 永缺；C-8 退避耗尽 → RetriesExhausted 终局面，
    /// 终审 Fix-1 回归面：流保持开直至发送端自判终局）。
    never_ack: Vec<(u8, u32)>,
    /// DONE 应答脚本（按 file_id 队列消费；缺省 = Ok）。
    verify: HashMap<u8, VecDeque<VerifyStep>>,
    /// 每次写穿透 ack 前的虚拟睡眠（写穿透延迟模拟，paused 时钟驱动）。
    ack_delay_ms: Option<u64>,
    /// 观察到该分片帧即置 abort 标志（主线程据此取消 sender，造「首发中断」）。
    abort_after: Option<(u8, u32)>,
}

/// 脚本化 fake receiver：HELLO → 逐文件恰一帧 BITMAP → CHUNK（去重/写穿透 ack）/DONE
/// （按脚本应答 VERIFY）循环，EOF 收场。断言失败即 panic（测试任务 panic 由主线程收口）。
async fn fake_receiver(
    mut stream: DuplexStream,
    mut script: RxScript,
    shared: Arc<Mutex<RxShared>>,
    abort: Arc<AtomicBool>,
) {
    let mut buf = Vec::new();
    let (_, payload) = read_frame(&mut stream, &mut buf)
        .await
        .unwrap()
        .expect("hello frame");
    let hello = decode_hello(&payload).unwrap();
    shared
        .lock()
        .unwrap()
        .log
        // G4 脱敏口径：session_id 只出前 8 字符
        .push(format!(
            "hello sid8={}",
            &hello.session_id[..hello.session_id.len().min(8)]
        ));
    // C-5：收 HELLO 后对每文件恰发一帧 BITMAP（file_id 升序；crc 条目 0 占位——信息面透传）
    for f in &hello.files {
        let chunks: Vec<(u32, u32)> = match script.preset.iter().find(|(id, _)| *id == f.file_id) {
            Some((_, c)) => c.iter().map(|i| (*i, 0)).collect(),
            // 未声明预置 → 按 store 存量推导（续跑场景：对端存量即位图，FR-6.3/FR-6.13）
            None => {
                let sh = shared.lock().unwrap();
                let mut v: Vec<(u32, u32)> = sh
                    .chunks
                    .keys()
                    .filter(|(fid, _)| *fid == f.file_id)
                    .map(|(_, i)| (*i, 0))
                    .collect();
                v.sort_unstable();
                v
            }
        };
        let bm = Bitmap {
            file_id: f.file_id,
            contiguous: 0,
            chunks,
        };
        write_frame(&mut stream, FrameType::Bitmap, &encode_bitmap(&bm))
            .await
            .unwrap();
    }
    let mut ack_dropped: Vec<(u8, u32)> = Vec::new();
    loop {
        let Some((t, payload)) = read_frame(&mut stream, &mut buf).await.unwrap() else {
            break; // 对端收场（终态后 drop 半管）= 正常终结
        };
        match t {
            FrameType::Chunk => {
                let (hdr, data) = decode_chunk(&payload).unwrap();
                let key = (hdr.file_id, hdr.chunk_index);
                shared
                    .lock()
                    .unwrap()
                    .log
                    .push(format!("chunk {}:{}", hdr.file_id, hdr.chunk_index));
                if script.abort_after == Some(key) {
                    abort.store(true, Ordering::SeqCst);
                }
                if script.discard.contains(&key) {
                    continue; // 对端丢帧面：不写盘不 ack
                }
                // FR-6.8 幂等去重：已确认分片直接重 ack 不重写（写盘计数不增）
                {
                    let mut sh = shared.lock().unwrap();
                    if let Entry::Vacant(e) = sh.chunks.entry(key) {
                        e.insert((data.to_vec(), 1));
                    }
                }
                if script.drop_first_ack.contains(&key) && !ack_dropped.contains(&key) {
                    ack_dropped.push(key);
                    continue; // 首到丢 ack → 触发 C-8 退避重传
                }
                if script.never_ack.contains(&key) {
                    continue; // 黑洞分片：已写盘但永不回 ack（重发同样不回）
                }
                if let Some(ms) = script.ack_delay_ms {
                    tokio::time::sleep(Duration::from_millis(ms)).await; // 写穿透延迟
                }
                write_frame(
                    &mut stream,
                    FrameType::Ack,
                    &encode_ack(&AckBatch { acks: vec![key] }),
                )
                .await
                .unwrap();
            }
            FrameType::Done => {
                let done = decode_done(&payload).unwrap();
                shared
                    .lock()
                    .unwrap()
                    .log
                    .push(format!("done {}", done.file_id));
                let step = script
                    .verify
                    .entry(done.file_id)
                    .or_default()
                    .pop_front()
                    .unwrap_or(VerifyStep::Ok);
                match step {
                    VerifyStep::Ok => {
                        shared
                            .lock()
                            .unwrap()
                            .log
                            .push(format!("verify {} ok=true", done.file_id));
                        write_frame(
                            &mut stream,
                            FrameType::Verify,
                            &encode_verify(&Verify {
                                file_id: done.file_id,
                                ok: true,
                            }),
                        )
                        .await
                        .unwrap();
                    }
                    VerifyStep::FailRefresh(chunks) => {
                        shared
                            .lock()
                            .unwrap()
                            .log
                            .push(format!("verify {} ok=false", done.file_id));
                        write_frame(
                            &mut stream,
                            FrameType::Verify,
                            &encode_verify(&Verify {
                                file_id: done.file_id,
                                ok: false,
                            }),
                        )
                        .await
                        .unwrap();
                        // C-7：ok=false 后必须紧跟刷新 BITMAP（最小形态 = 清空 chunks）
                        let refreshed: Vec<(u32, u32)> = chunks.iter().map(|i| (*i, 0)).collect();
                        write_frame(
                            &mut stream,
                            FrameType::Bitmap,
                            &encode_bitmap(&Bitmap {
                                file_id: done.file_id,
                                contiguous: 0,
                                chunks: refreshed,
                            }),
                        )
                        .await
                        .unwrap();
                    }
                }
            }
            _ => panic!("receiver got unexpected frame {t:?}"),
        }
    }
}

/// 虚拟时钟驱动：100ms 步进推进直至双任务收场（预算耗尽即失败——禁真实长睡）；
/// abort = Some 时观察到置位标志即取消 sender（「首发中断」造点）。
async fn drive<T, U>(
    sender: &tokio::task::JoinHandle<T>,
    rx: &tokio::task::JoinHandle<U>,
    abort: Option<&AtomicBool>,
    budget_steps: usize,
) {
    for _ in 0..budget_steps {
        if let Some(flag) = abort {
            if flag.load(Ordering::SeqCst) {
                sender.abort();
            }
        }
        if sender.is_finished() && rx.is_finished() {
            return;
        }
        tokio::time::advance(Duration::from_millis(100)).await;
    }
    panic!("virtual-time budget exhausted before settle");
}

/// 场景 1 happy-path：单文件 11 分片（10MiB+13B = 10 满 + 13B 尾包，b[i]=(i%251)）——全
/// ack；report 计数逐字段精确；事件序 = SessionStarted → 11×ChunkConfirmed → FileDone →
/// TerminalCleaned；接收端 done 收到后才回 verify；终态清理删 f0 保 state.json；分片内容
/// 逐字节对公式、写盘计数恰 1。
#[tokio::test(start_paused = true)]
async fn scenario1_happy_path_single_file_11_chunks() {
    let src_dir = temp_dir("s1-src");
    let cache_root = temp_dir("s1-cache");
    let total = 10 * MIB + 13;
    let src = make_source(&src_dir, "a.bin", total);
    let manifest = build_manifest(&[src], CHUNK_SZ).unwrap();
    let cache = MirrorCache::new(&cache_root, "sess-happy").unwrap();
    let sink = SharedSink::default();
    let shared = Arc::new(Mutex::new(RxShared::default()));
    let (a, b) = duplex(64 * 1024);
    // 写穿透延迟 20ms/ack：窗口化流水线可见（4 在途 → ack 回灌）
    let script = RxScript {
        ack_delay_ms: Some(20),
        ..RxScript::default()
    };
    let sender = tokio::spawn(run_send(
        a,
        None::<tokio::io::DuplexStream>,
        "sess-happy",
        manifest,
        cache.clone(),
        None,
        test_cfg(),
        sink.clone(),
    ));
    let rx = tokio::spawn(fake_receiver(
        b,
        script,
        shared.clone(),
        Arc::new(AtomicBool::new(false)),
    ));
    drive(&sender, &rx, None, 600).await;
    let report = sender.await.unwrap().unwrap();
    rx.await.unwrap();

    // report 精确计数（逐字段）
    assert_eq!(
        report,
        SendReport {
            files: 1,
            chunks_confirmed: 11,
            bytes_confirmed: total,
            retransmits: 0,
            from_cache: 0,
            events_dropped: 0,
        }
    );
    // 分片内容逐字节对公式 + 幂等写盘计数恰 1
    let sh = shared.lock().unwrap();
    assert_eq!(sh.chunks.len(), 11);
    for idx in 0..11u32 {
        let (data, writes) = &sh.chunks[&(0, idx)];
        assert_eq!(*writes, 1, "chunk {idx} write count");
        assert_eq!(*data, expected_chunk(total, u64::from(CHUNK_SZ), idx));
    }
    // 事件序：首条 SessionStarted → 最后一条 ChunkConfirmed < FileDone < TerminalCleaned
    let ev = sink.0.lock().unwrap();
    assert!(matches!(
        ev.first(),
        Some(SendEvent::SessionStarted { files: 1, .. })
    ));
    let last_confirm = ev
        .iter()
        .rposition(|e| matches!(e, SendEvent::ChunkConfirmed { .. }))
        .unwrap();
    let p_done = ev
        .iter()
        .position(|e| matches!(e, SendEvent::FileDone { file_id: 0 }))
        .unwrap();
    let p_clean = ev
        .iter()
        .position(|e| matches!(e, SendEvent::TerminalCleaned { kept_state: true }))
        .unwrap();
    assert!(last_confirm < p_done && p_done < p_clean);
    assert_eq!(
        ev.iter()
            .filter(|e| matches!(e, SendEvent::ChunkConfirmed { .. }))
            .count(),
        11
    );
    // 接收端时序：done 收到后才回 verify
    let log = &sh.log;
    let d = log.iter().position(|l| l == "done 0").unwrap();
    let v = log.iter().position(|l| l == "verify 0 ok=true").unwrap();
    assert!(d < v, "DONE must precede the receiver's VERIFY reply");
    drop(sh);
    drop(ev);
    // 终态清理（C-9）：f0 镜像删、state.json 保
    assert!(!cache_root.join("sess-happy/f0").exists());
    assert!(cache_root.join("sess-happy/state.json").exists());
    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&cache_root);
}

/// 场景 2 位图交集：预置 chunks [0,1,5] → 引擎恰发差集 {2,3,4,6..10}（C-5 剔除权威），
/// report 与接收端到账集合双向核对。
#[tokio::test(start_paused = true)]
async fn scenario2_bitmap_intersection_sends_only_missing() {
    let src_dir = temp_dir("s2-src");
    let cache_root = temp_dir("s2-cache");
    let total = 10 * MIB + 13;
    let src = make_source(&src_dir, "a.bin", total);
    let manifest = build_manifest(&[src], CHUNK_SZ).unwrap();
    let cache = MirrorCache::new(&cache_root, "sess-inter").unwrap();
    let sink = SharedSink::default();
    let shared = Arc::new(Mutex::new(RxShared::default()));
    let (a, b) = duplex(64 * 1024);
    let script = RxScript {
        preset: vec![(0, vec![0, 1, 5])],
        ..RxScript::default()
    };
    let sender = tokio::spawn(run_send(
        a,
        None::<tokio::io::DuplexStream>,
        "sess-inter",
        manifest,
        cache,
        None,
        test_cfg(),
        sink,
    ));
    let rx = tokio::spawn(fake_receiver(
        b,
        script,
        shared.clone(),
        Arc::new(AtomicBool::new(false)),
    ));
    drive(&sender, &rx, None, 600).await;
    let report = sender.await.unwrap().unwrap();
    rx.await.unwrap();
    // 7 个满分片（2,3,4,6,7,8,9）+ 13B 尾包（10）
    assert_eq!(
        report,
        SendReport {
            files: 1,
            chunks_confirmed: 8,
            bytes_confirmed: 7 * MIB + 13,
            retransmits: 0,
            from_cache: 0,
            events_dropped: 0,
        }
    );
    let sh = shared.lock().unwrap();
    let got: HashSet<u32> = sh.chunks.keys().map(|(_, i)| *i).collect();
    let want: HashSet<u32> = [2u32, 3, 4, 6, 7, 8, 9, 10].into();
    assert_eq!(got, want, "到账集合必须恰为对端位图差集");
    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&cache_root);
}

/// 场景 3 丢 ack 重传：receiver 丢 chunk 3 首次 ack → advance 过 ack_timeout(2s)+
/// delay_1(1s) → Retrying{attempt=1, delay_ms=1000} 事件 → 重发到账且恰重发一次；接收端
/// 幂等去重（写盘计数不增）；report.retransmits = 1。
#[tokio::test(start_paused = true)]
async fn scenario3_lost_ack_triggers_backoff_retransmit() {
    let src_dir = temp_dir("s3-src");
    let cache_root = temp_dir("s3-cache");
    let total = 10 * MIB + 13;
    let src = make_source(&src_dir, "a.bin", total);
    let manifest = build_manifest(&[src], CHUNK_SZ).unwrap();
    let cache = MirrorCache::new(&cache_root, "sess-retry").unwrap();
    let sink = SharedSink::default();
    let shared = Arc::new(Mutex::new(RxShared::default()));
    let (a, b) = duplex(64 * 1024);
    let script = RxScript {
        drop_first_ack: vec![(0, 3)],
        ..RxScript::default()
    };
    let sender = tokio::spawn(run_send(
        a,
        None::<tokio::io::DuplexStream>,
        "sess-retry",
        manifest,
        cache,
        None,
        test_cfg(),
        sink.clone(),
    ));
    let rx = tokio::spawn(fake_receiver(
        b,
        script,
        shared.clone(),
        Arc::new(AtomicBool::new(false)),
    ));
    drive(&sender, &rx, None, 600).await;
    let report = sender.await.unwrap().unwrap();
    rx.await.unwrap();

    // Retrying 事件：恰 1 条，attempt=1、delay_ms=1000（C-8 退避序列首项）
    let ev = sink.0.lock().unwrap();
    let retrying: Vec<&SendEvent> = ev
        .iter()
        .filter(|e| matches!(e, SendEvent::Retrying { .. }))
        .collect();
    assert_eq!(retrying.len(), 1, "恰一次退避重传");
    assert!(matches!(
        retrying[0],
        SendEvent::Retrying {
            file_id: 0,
            chunk_index: 3,
            attempt: 1,
            delay_ms: 1000
        }
    ));
    drop(ev);
    assert_eq!(
        report,
        SendReport {
            files: 1,
            chunks_confirmed: 11,
            bytes_confirmed: total,
            retransmits: 1,
            from_cache: 0,
            events_dropped: 0,
        }
    );
    // 接收端幂等去重：重发不重写盘（写盘计数不增），内容保真
    let sh = shared.lock().unwrap();
    let (data, writes) = &sh.chunks[&(0, 3)];
    assert_eq!(*writes, 1, "重发不得重写盘（FR-6.8 幂等去重）");
    assert_eq!(*data, expected_chunk(total, u64::from(CHUNK_SZ), 3));
    let seen = sh.log.iter().filter(|l| l.as_str() == "chunk 0:3").count();
    assert_eq!(seen, 2, "chunk 3 首到 + 重发恰 2 帧");
    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&cache_root);
}

/// 场景 4 源移走补发：首发全程读源（对端丢 chunk 10 = 不写不 ack），观察 chunk 10 到账即
/// 取消 sender（首发中断，abandoned 不清理）→ 删源文件 → 同 session 重跑（prior state 恢复）：
/// chunk 10 走镜像 ServedFromCache → 全量完成（缓存字节保真 + 终态清理）。
#[tokio::test(start_paused = true)]
async fn scenario4_source_moved_resumes_from_mirror_cache() {
    let src_dir = temp_dir("s4-src");
    let cache_root = temp_dir("s4-cache");
    let total = 10 * MIB + 13;
    let src = make_source(&src_dir, "a.bin", total);
    let manifest = build_manifest(std::slice::from_ref(&src), CHUNK_SZ).unwrap();
    let cache = MirrorCache::new(&cache_root, "sess-resume").unwrap();
    let sink1 = SharedSink::default();
    let shared1 = Arc::new(Mutex::new(RxShared::default()));
    let abort = Arc::new(AtomicBool::new(false));
    let (a, b) = duplex(64 * 1024);
    let script1 = RxScript {
        discard: vec![(0, 10)],
        abort_after: Some((0, 10)),
        ..RxScript::default()
    };
    let sender = tokio::spawn(run_send(
        a,
        None::<tokio::io::DuplexStream>,
        "sess-resume",
        manifest.clone(),
        cache.clone(),
        None,
        test_cfg(),
        sink1,
    ));
    let rx1 = tokio::spawn(fake_receiver(b, script1, shared1.clone(), abort.clone()));
    drive(&sender, &rx1, Some(&abort), 600).await;
    let join_err = sender.await.unwrap_err();
    assert!(join_err.is_cancelled(), "sender must be aborted mid-flight");
    rx1.await.unwrap();
    // 首发中断面：对端恰持 0..9（10 被对端丢弃）；chunk 10 已上线（C-9 首读镜像在发送前）
    let run1 = std::mem::take(&mut *shared1.lock().unwrap());
    assert_eq!(run1.chunks.len(), 10, "对端恰持 0..9");
    assert!(
        run1.log.iter().any(|l| l == "chunk 0:10"),
        "chunk 10 首发必须已上线（镜像前提）"
    );
    // 断点前 state.json 已随 ACK 落盘（C-10：每次 ACK 处理后持久化）
    let prior = SessionState::load(&cache.state_path())
        .unwrap()
        .expect("state.json persisted by run 1 acks");
    assert_eq!(prior.files[0].acked, (0u32..10).collect::<Vec<u32>>());
    // 删源文件（源移走）
    std::fs::remove_file(&src).unwrap();

    // 同 session 重跑：对端 store 原样带来（同一接收端），位图按存量推导 {0..9}
    let sink2 = SharedSink::default();
    let shared2 = Arc::new(Mutex::new(RxShared {
        chunks: run1.chunks,
        ..RxShared::default()
    }));
    let (a2, b2) = duplex(64 * 1024);
    let sender2 = tokio::spawn(run_send(
        a2,
        None::<tokio::io::DuplexStream>,
        "sess-resume",
        manifest,
        cache.clone(),
        Some(prior),
        test_cfg(),
        sink2.clone(),
    ));
    let rx2 = tokio::spawn(fake_receiver(
        b2,
        RxScript::default(),
        shared2.clone(),
        Arc::new(AtomicBool::new(false)),
    ));
    drive(&sender2, &rx2, None, 600).await;
    let report = sender2.await.unwrap().unwrap();
    rx2.await.unwrap();
    // 恢复 + 缓存补发计数：本轮只确认 chunk 10（13B），且恰从缓存取 1 次
    assert_eq!(
        report,
        SendReport {
            files: 1,
            chunks_confirmed: 1,
            bytes_confirmed: 13,
            retransmits: 0,
            from_cache: 1,
            events_dropped: 0,
        }
    );
    let ev = sink2.0.lock().unwrap();
    assert!(ev.contains(&SendEvent::ResumedFromState { skipped_chunks: 10 }));
    assert!(ev.contains(&SendEvent::ServedFromCache {
        file_id: 0,
        chunk_index: 10
    }));
    assert!(ev.contains(&SendEvent::ChunkConfirmed {
        file_id: 0,
        chunk_index: 10,
        acked_in_file: 11,
        total_in_file: 11
    }));
    assert!(ev.contains(&SendEvent::TerminalCleaned { kept_state: true }));
    drop(ev);
    // 缓存补发数据保真（镜像字节 == 源公式字节）+ 全量集齐 + 终态清理
    let sh = shared2.lock().unwrap();
    assert_eq!(sh.chunks.len(), 11);
    let (data, writes) = &sh.chunks[&(0, 10)];
    assert_eq!(*writes, 1);
    assert_eq!(*data, expected_chunk(total, u64::from(CHUNK_SZ), 10));
    drop(sh);
    assert!(!cache_root.join("sess-resume/f0").exists());
    assert!(cache_root.join("sess-resume/state.json").exists());
    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&cache_root);
}

/// 场景 5 多文件：2 件（2MiB+7B / 1MiB+5B）——file_id 序断言（file0 全部分片先于 file1、
/// file1 在 file0 DONE 后才起推 = C-8 低 file_id 优先）；每文件窗口独立账（各自推完各自
/// 确认）；FileDone 序 [0,1]；report files=2。
#[tokio::test(start_paused = true)]
async fn scenario5_multi_file_window_independent_and_id_order() {
    let src_dir = temp_dir("s5-src");
    let cache_root = temp_dir("s5-cache");
    let size0 = 2 * MIB + 7;
    let size1 = MIB + 5;
    let s0 = make_source(&src_dir, "a.bin", size0);
    let s1 = make_source(&src_dir, "b.bin", size1);
    let manifest = build_manifest(&[s0, s1], CHUNK_SZ).unwrap();
    let cache = MirrorCache::new(&cache_root, "sess-multi").unwrap();
    let sink = SharedSink::default();
    let shared = Arc::new(Mutex::new(RxShared::default()));
    let (a, b) = duplex(64 * 1024);
    let sender = tokio::spawn(run_send(
        a,
        None::<tokio::io::DuplexStream>,
        "sess-multi",
        manifest,
        cache,
        None,
        test_cfg(),
        sink.clone(),
    ));
    let rx = tokio::spawn(fake_receiver(
        b,
        RxScript::default(),
        shared.clone(),
        Arc::new(AtomicBool::new(false)),
    ));
    drive(&sender, &rx, None, 600).await;
    let report = sender.await.unwrap().unwrap();
    rx.await.unwrap();

    assert_eq!(
        report,
        SendReport {
            files: 2,
            chunks_confirmed: 5,
            bytes_confirmed: size0 + size1,
            retransmits: 0,
            from_cache: 0,
            events_dropped: 0,
        }
    );
    // 内容逐字节对公式（两文件、全部分片）
    let sh = shared.lock().unwrap();
    assert_eq!(sh.chunks.len(), 5);
    for (fid, size, n) in [(0u8, size0, 3u32), (1u8, size1, 2)] {
        for idx in 0..n {
            let (data, writes) = &sh.chunks[&(fid, idx)];
            assert_eq!(*writes, 1);
            assert_eq!(*data, expected_chunk(size, u64::from(CHUNK_SZ), idx));
        }
    }
    // file_id 序：file0 全部分片先于 file1 首片；file1 在 file0 DONE 之后才起推
    let log = &sh.log;
    let last0 = log.iter().rposition(|l| l.starts_with("chunk 0:")).unwrap();
    let first1 = log.iter().position(|l| l.starts_with("chunk 1:")).unwrap();
    assert!(
        last0 < first1,
        "C-8 低 file_id 优先：file0 全部分片先于 file1"
    );
    let d0 = log.iter().position(|l| l == "done 0").unwrap();
    assert!(
        d0 < first1,
        "file1 必须在 file0 DONE 之后才起推（确定性序）"
    );
    drop(sh);
    // FileDone 序 [0, 1]
    let ev = sink.0.lock().unwrap();
    let dones: Vec<u8> = ev
        .iter()
        .filter_map(|e| match e {
            SendEvent::FileDone { file_id } => Some(*file_id),
            _ => None,
        })
        .collect();
    assert_eq!(dones, vec![0, 1]);
    drop(ev);
    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&cache_root);
}

/// 场景 6 VERIFY 失败环：receiver 首轮回 ok=false + 清空位图（C-7 最小刷新形态）→ 全量
/// 11 分片重传 → 二轮 ok=true；断言 VerifyFailed 未触发（Ok 收场）、二轮重传不重写盘、
/// retransmits = 0（VERIFY 周期不是 C-8 退避重传）、确认计数含二轮再确认（事件语义累计）。
#[tokio::test(start_paused = true)]
async fn scenario6_verify_fail_cycle_refills_from_refreshed_bitmap() {
    let src_dir = temp_dir("s6-src");
    let cache_root = temp_dir("s6-cache");
    let total = 10 * MIB + 13;
    let src = make_source(&src_dir, "a.bin", total);
    let manifest = build_manifest(&[src], CHUNK_SZ).unwrap();
    let cache = MirrorCache::new(&cache_root, "sess-verify").unwrap();
    let sink = SharedSink::default();
    let shared = Arc::new(Mutex::new(RxShared::default()));
    let (a, b) = duplex(64 * 1024);
    let script = RxScript {
        verify: [(0u8, VecDeque::from(vec![VerifyStep::FailRefresh(vec![])]))].into(),
        ..RxScript::default()
    };
    let sender = tokio::spawn(run_send(
        a,
        None::<tokio::io::DuplexStream>,
        "sess-verify",
        manifest,
        cache,
        None,
        test_cfg(),
        sink.clone(),
    ));
    let rx = tokio::spawn(fake_receiver(
        b,
        script,
        shared.clone(),
        Arc::new(AtomicBool::new(false)),
    ));
    drive(&sender, &rx, None, 600).await;
    // VerifyFailed 未触发：会话 Ok 收场（1 个失败周期 ≤ retry_max=8）
    let report = sender.await.unwrap().unwrap();
    rx.await.unwrap();

    assert_eq!(
        report,
        SendReport {
            files: 1,
            chunks_confirmed: 22, // 事件语义累计：11 首轮 + 11 二轮再确认
            bytes_confirmed: 2 * total,
            retransmits: 0, // VERIFY 周期不计 C-8 退避重传
            from_cache: 0,
            events_dropped: 0,
        }
    );
    let sh = shared.lock().unwrap();
    assert_eq!(sh.chunks.len(), 11);
    assert!(
        sh.chunks.values().all(|(_, w)| *w == 1),
        "二轮全量重传不得重写盘（FR-6.8）"
    );
    let chunk_frames = sh.log.iter().filter(|l| l.starts_with("chunk 0:")).count();
    assert_eq!(chunk_frames, 22, "两轮各 11 帧");
    // DONE → VERIFY(false) → 重传 → DONE → VERIFY(true) 时序
    let log = &sh.log;
    let d_first = log.iter().position(|l| l == "done 0").unwrap();
    let vf = log.iter().position(|l| l == "verify 0 ok=false").unwrap();
    let d_second = log.iter().rposition(|l| l == "done 0").unwrap();
    let vt = log.iter().position(|l| l == "verify 0 ok=true").unwrap();
    assert!(d_first < vf && vf < d_second && d_second < vt);
    // FileDone 恰 2 次（每轮一次）
    let ev = sink.0.lock().unwrap();
    assert_eq!(
        ev.iter()
            .filter(|e| matches!(e, SendEvent::FileDone { file_id: 0 }))
            .count(),
        2
    );
    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&cache_root);
}

/// 场景 7 CacheLowSpace：巨型清单（两个 8TiB 条目，不经 build_manifest——真实文件不可造，
/// 手工 FileEntry）触发 C-9 空间守门 → 首帧未发即错（HELLO 都未写出 = duplex 对端零字节）；
/// 例外三变体之一：不清理、不发 TerminalCleaned。
#[tokio::test]
async fn scenario7_cache_low_space_fails_before_first_frame() {
    let cache_root = temp_dir("s7-cache");
    let cache = MirrorCache::new(&cache_root, "sess-low").unwrap();
    let tib = 1u64 << 40;
    let entry = |id: u8| FileEntry {
        file_id: id,
        name: format!("huge{id}.bin"),
        size: 8 * tib,
        blake3: [id + 1; 32],
        source: PathBuf::from(format!("Z:/definitely-not-here-{id}.bin")),
        source_mtime_ms: 0,
    };
    let manifest = vec![entry(0), entry(1)];
    let sink = SharedSink::default();
    let (a, mut peer) = duplex(64 * 1024);
    let err = run_send(
        a,
        None::<tokio::io::DuplexStream>,
        "sess-low",
        manifest,
        cache,
        None,
        test_cfg(),
        sink.clone(),
    )
    .await
    .unwrap_err();
    let need = match err {
        SendError::CacheLowSpace { need, .. } => need,
        other => panic!("want CacheLowSpace, got {other:?}"),
    };
    assert_eq!(
        need,
        16 * tib,
        "need = 清单总字节 − 已镜像(0)（C-9 核减公式）"
    );
    // 首帧未发即错：对端零字节（HELLO 都未写出）
    let mut buf = [0u8; 16];
    let n = peer.read(&mut buf).await.unwrap();
    assert_eq!(n, 0, "no byte may reach the wire before the space gate");
    // 例外三变体之一：不清理、不发 TerminalCleaned
    assert!(sink
        .0
        .lock()
        .unwrap()
        .iter()
        .all(|e| !matches!(e, SendEvent::TerminalCleaned { .. })));
    let _ = std::fs::remove_dir_all(&cache_root);
}

/// 场景 8 重试耗尽终局（终审 Fix-1 回归）：对端对 chunk 3 永不回 ack（分片已写盘、流保持
/// 开），retry_max=2 → 恰 2 轮退避重发后 RetriesExhausted{file_id:0, chunk_index:3} 会话
/// 终局——修复前 push_chunk 无条件重建 Inflight 把已 +=1 的计数覆盖归零，永挂不终局；
/// 错误路径清理后补发 TerminalCleaned{kept_state:true}（终审 Fix-4 事件面）。
#[tokio::test(start_paused = true)]
async fn scenario8_never_acked_chunk_ends_in_retries_exhausted() {
    let src_dir = temp_dir("s8-src");
    let cache_root = temp_dir("s8-cache");
    let total = 10 * MIB + 13;
    let src = make_source(&src_dir, "a.bin", total);
    let manifest = build_manifest(&[src], CHUNK_SZ).unwrap();
    let cache = MirrorCache::new(&cache_root, "sess-exhaust").unwrap();
    let sink = SharedSink::default();
    let shared = Arc::new(Mutex::new(RxShared::default()));
    let (a, b) = duplex(64 * 1024);
    let script = RxScript {
        never_ack: vec![(0, 3)],
        ..RxScript::default()
    };
    let sender = tokio::spawn(run_send(
        a,
        None::<tokio::io::DuplexStream>,
        "sess-exhaust",
        manifest,
        cache,
        None,
        SendConfig {
            retry_max: 2,
            ..test_cfg()
        },
        sink.clone(),
    ));
    let rx = tokio::spawn(fake_receiver(
        b,
        script,
        shared.clone(),
        Arc::new(AtomicBool::new(false)),
    ));
    drive(&sender, &rx, None, 600).await;
    // 终局面：流保持开（receiver 在 sender 半管 drop 后才见 EOF 收场），会话自判耗尽
    let err = sender.await.unwrap().unwrap_err();
    assert!(matches!(
        err,
        SendError::RetriesExhausted {
            file_id: 0,
            chunk_index: 3
        }
    ));
    rx.await.unwrap();

    // 恰 retry_max=2 次退避重传（attempt=1,2；delay 1000/2000——序列升级断言在场景 9 全排）
    let ev = sink.0.lock().unwrap();
    let retrying: Vec<(u32, u64)> = ev
        .iter()
        .filter_map(|e| match e {
            SendEvent::Retrying {
                attempt, delay_ms, ..
            } => Some((*attempt, *delay_ms)),
            _ => None,
        })
        .collect();
    assert_eq!(retrying, vec![(1, 1000), (2, 2000)]);
    // Fix-4：错误路径清理成功后 TerminalCleaned{kept_state:true} 可观测
    assert!(ev.contains(&SendEvent::TerminalCleaned { kept_state: true }));
    drop(ev);
    // 其余 10 分片全部正常到账；chunk 3 已写盘（首发入账）且重发不重写盘（FR-6.8）
    let sh = shared.lock().unwrap();
    assert_eq!(sh.chunks.len(), 11);
    let (data, writes) = &sh.chunks[&(0, 3)];
    assert_eq!(*writes, 1);
    assert_eq!(*data, expected_chunk(total, u64::from(CHUNK_SZ), 3));
    let seen = sh.log.iter().filter(|l| l.as_str() == "chunk 0:3").count();
    assert_eq!(seen, 3, "首发 + retry_max=2 次重发 = 恰 3 帧");
    drop(sh);
    // C-9 错误路径清理：RetriesExhausted 非例外变体 → 镜像删、state.json 保
    assert!(!cache_root.join("sess-exhaust/f0").exists());
    assert!(cache_root.join("sess-exhaust/state.json").exists());
    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&cache_root);
}

/// 场景 9 C-8 退避序列跨重发连续升级（终审 Fix-1 计数保留面）：黑洞 chunk 3，retry_max=3 →
/// Retrying 事件恰 attempt=1,2,3 且 delay_ms=1000,2000,4000（min(2^(n-1),30) 升级）；
/// 耗尽后 RetriesExhausted 终局（延迟由 retransmit 发出时刚等完的退避回填）。
#[tokio::test(start_paused = true)]
async fn scenario9_retry_backoff_sequence_upgrades_per_c8() {
    let src_dir = temp_dir("s9-src");
    let cache_root = temp_dir("s9-cache");
    let total = 10 * MIB + 13;
    let src = make_source(&src_dir, "a.bin", total);
    let manifest = build_manifest(&[src], CHUNK_SZ).unwrap();
    let cache = MirrorCache::new(&cache_root, "sess-backoff").unwrap();
    let sink = SharedSink::default();
    let shared = Arc::new(Mutex::new(RxShared::default()));
    let (a, b) = duplex(64 * 1024);
    let script = RxScript {
        never_ack: vec![(0, 3)],
        ..RxScript::default()
    };
    let sender = tokio::spawn(run_send(
        a,
        None::<tokio::io::DuplexStream>,
        "sess-backoff",
        manifest,
        cache,
        None,
        SendConfig {
            retry_max: 3,
            ..test_cfg()
        },
        sink.clone(),
    ));
    let rx = tokio::spawn(fake_receiver(
        b,
        script,
        shared.clone(),
        Arc::new(AtomicBool::new(false)),
    ));
    drive(&sender, &rx, None, 600).await;
    let err = sender.await.unwrap().unwrap_err();
    assert!(matches!(
        err,
        SendError::RetriesExhausted {
            file_id: 0,
            chunk_index: 3
        }
    ));
    rx.await.unwrap();

    let ev = sink.0.lock().unwrap();
    let retrying: Vec<(u8, u32, u32, u64)> = ev
        .iter()
        .filter_map(|e| match e {
            SendEvent::Retrying {
                file_id,
                chunk_index,
                attempt,
                delay_ms,
            } => Some((*file_id, *chunk_index, *attempt, *delay_ms)),
            _ => None,
        })
        .collect();
    assert_eq!(
        retrying,
        vec![(0, 3, 1, 1000), (0, 3, 2, 2000), (0, 3, 3, 4000)],
        "C-8 退避序列必须跨重发连续升级（计数不得被覆盖归零）"
    );
    drop(ev);
    // ack 永缺：4 帧上线（首发 + 3 重发），写盘恰 1 次
    let sh = shared.lock().unwrap();
    let seen = sh.log.iter().filter(|l| l.as_str() == "chunk 0:3").count();
    assert_eq!(seen, 4);
    assert_eq!(sh.chunks[&(0, 3)].1, 1);
    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&cache_root);
}
