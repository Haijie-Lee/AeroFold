//! 镜像缓存生命周期治理（T3 件②，契约矩阵 cache_gov 行逐字）。
//!
//! 三个入口共用同一候选面：root 一级子目录中**有 `state.json`（确为文件）的会话目录**；
//! 无 `state.json` 的垃圾目录任何路径零触碰（防误删非引擎目录，`missing_state_json_dir_ignored`
//! 钉死）。动作面只覆盖发送镜像会话目录布局（`state.json` + `f*`），接收侧目录与本模块
//! 零可达——函数面单 root 注入 + 签名静态断言（用例五）双钉。
//!
//! 空间判定单一权威：`evict_for_space` 永不报空间不足（零候选或驱逐后仍不足一律
//! `Ok(驱逐数)`），`CacheLowSpace` 由引擎 ensure_space 既有路径照常触发 = C12「暂停并
//! 提示不降级」语义原样保留（彩排-F2 裁定）。

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::cache::{bin_bytes_in, sanitize_session_id, MirrorCache};
use crate::error::SendError;

/// 镜像过期 TTL（策略常量）：离线 7 天同族（SRS :294 接收侧 abandoned 会话同款约定——
/// 镜像同为断线资产语义，生命周期对齐）。
pub const MIRROR_TTL: Duration = Duration::from_secs(7 * 24 * 3600);

/// 镜像缓存容量上界（策略常量）：单会话在途上界 32 文件×4×8MiB≈1GiB + 4× 多会话残留
/// 余量（SEC-05 breaker 出厂值先例形态）。
pub const MIRROR_CAP_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// 一次清扫的结算（契约矩阵三字段逐字）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SweepReport {
    /// sweep_ttl：删掉 `f*` 数据子目录的会话目录数（state.json 保留）。
    pub ttl_removed_data_dirs: usize,
    /// enforce_cap：整目录驱逐（连 state.json，失去续传能力 = LRU 驱逐语义）的会话数。
    pub evicted_sessions: usize,
    /// 两次路径累计释放的 `*.bin` 字节（与 mirrored_bytes 同口径，cache.rs:59）。
    pub bytes_freed: u64,
}

/// TTL 扫描（契约矩阵逐字）：候选 = root 下 `state.json` mtime < now-ttl 的会话目录；
/// 动作 = 删 `f*` 子目录保 `state.json`——对齐 cleanup_terminal 语义（FR-6.17 位图
/// 元数据存活，断点恢复骨架不丢）。
pub fn sweep_ttl(root: &Path, ttl: Duration, now: SystemTime) -> Result<SweepReport, SendError> {
    let mut report = SweepReport {
        ttl_removed_data_dirs: 0,
        evicted_sessions: 0,
        bytes_freed: 0,
    };
    for v in scan_sessions(root)? {
        if !expired(v.mtime, ttl, now) {
            continue;
        }
        let mut removed_any = false;
        for fdir in MirrorCache::f_dirs(&v.dir)? {
            let freed = bin_bytes_in(&fdir)?;
            match remove_dir_tolerant(&fdir)? {
                RemoveOutcome::Removed => {
                    // 只记本方实际删除的释放字节：并发方已删者记在并发方时点，禁双计
                    report.bytes_freed += freed;
                    removed_any = true;
                }
                // 并发方已删 = 数据确实消失，计入本会话摘除
                RemoveOutcome::Gone => removed_any = true,
                // delete-pending/占用中间态：本会话不计数，留给下一轮治理周期重试
                RemoveOutcome::Busy => {}
            }
        }
        // 只计真删了数据目录的会话：纯 state.json 残壳重复扫不虚增计数
        if removed_any {
            report.ttl_removed_data_dirs += 1;
        }
    }
    Ok(report)
}

/// 容量 LRU（契约矩阵逐字）：镜像字节总和（口径 = Σ f*/*.bin，cache.rs:59，不含
/// state.json）> cap 时，按 (state.json mtime, 目录名字典序) 双键升序整目录驱逐 TTL 外
/// 候选至达标。整目录 = 连 state.json——被驱者失去续传能力，LRU 驱逐语义。
pub fn enforce_cap(
    root: &Path,
    cap: u64,
    ttl: Duration,
    now: SystemTime,
) -> Result<SweepReport, SendError> {
    let mut report = SweepReport {
        ttl_removed_data_dirs: 0,
        evicted_sessions: 0,
        bytes_freed: 0,
    };
    let all = scan_sessions(root)?;
    // 口径 = 全部会话目录（含 TTL 内）的 .bin 和：容量约束看全量，驱逐只动 TTL 外候选
    let mut total: u64 = all.iter().map(|v| v.bytes).sum();
    let mut candidates: Vec<Victim> = all
        .into_iter()
        .filter(|v| expired(v.mtime, ttl, now))
        .collect();
    candidates.sort_by(|a, b| a.mtime.cmp(&b.mtime).then_with(|| a.name.cmp(&b.name)));
    for v in candidates {
        if total <= cap {
            break;
        }
        match remove_dir_tolerant(&v.dir)? {
            // NotFound = 已被并发方删除：按契约「可计为已驱逐」（终态一致），释放字节
            // 仅记在本方实际删除时点防双计
            RemoveOutcome::Removed => {
                report.bytes_freed += v.bytes;
                report.evicted_sessions += 1;
                total -= v.bytes;
            }
            RemoveOutcome::Gone => {
                report.evicted_sessions += 1;
                total -= v.bytes;
            }
            // delete-pending/占用：目录仍在——不计数不扣总，下轮重试
            RemoveOutcome::Busy => {}
        }
    }
    Ok(report)
}

/// 空间压力驱逐（契约矩阵逐字）：候选 = ≠self_san ∧ TTL 外，按 (state.json mtime,
/// 目录名字典序) 双键升序逐个整目录删除并复测 `fs2::available_space(root) ≥ need`
/// （fs2 = 既有依赖，cache.rs:48 在用），返回驱逐数。**空间最终判定不在本函数**：零
/// 候选或驱逐后仍不足一律 Ok(驱逐数)，CacheLowSpace 由引擎 ensure_space 既有路径
/// 照常触发（本函数零空间判错出口）；壳吞错的仅 evict 自身执行错误。
pub fn evict_for_space(
    root: &Path,
    self_san: &str,
    need: u64,
    ttl: Duration,
    now: SystemTime,
) -> Result<usize, SendError> {
    // 调用方可传原始或已 san 化的会话 id：内部再 san 化一次（过滤幂等，两次同值），
    // 与 MirrorCache::new 对 session_id 的处理单源（sanitize_session_id 复用点之二）
    let self_san = sanitize_session_id(self_san);
    let mut candidates: Vec<Victim> = scan_sessions(root)?
        .into_iter()
        .filter(|v| v.name != self_san && expired(v.mtime, ttl, now))
        .collect();
    candidates.sort_by(|a, b| a.mtime.cmp(&b.mtime).then_with(|| a.name.cmp(&b.name)));
    let mut evicted = 0usize;
    // 先测后删：空间已达标则零驱逐（尽力而为面不做多余破坏）
    if available_space_ok(root, need)? {
        return Ok(0);
    }
    for v in candidates {
        // Gone = 并发方已删：同样计入驱逐数（契约「可计为已驱逐」；本面无 bytes 报表）；
        // Busy = delete-pending/占用：跳过不计，继续下一候选
        match remove_dir_tolerant(&v.dir)? {
            RemoveOutcome::Removed | RemoveOutcome::Gone => evicted += 1,
            RemoveOutcome::Busy => {}
        }
        // 逐个复测：达标即停（契约矩阵「删除并复测」逐字）
        if available_space_ok(root, need)? {
            break;
        }
    }
    Ok(evicted)
}

/// 候选目录画像：扫描产物（bytes 供 cap 口径与 freed 统计；name 供双键排序与 self 排除）。
struct Victim {
    dir: PathBuf,
    name: String,
    mtime: SystemTime,
    bytes: u64,
}

use std::path::PathBuf;

/// 扫 root 一级子目录：有 `state.json`（确为文件）者 = 会话目录，取 mtime 与 Σ f*/*.bin。
/// 无 state.json 的目录（垃圾/异构）静默跳过零触碰；root 不存在 = 空集（cache.rs f_dirs
/// NotFound 幂等边同判——启动清扫先于任何 send，root 可能尚未 mkdir）。
fn scan_sessions(root: &Path) -> Result<Vec<Victim>, SendError> {
    let rd = match fs::read_dir(root) {
        Ok(rd) => rd,
        // NotFound = 缺失根（启动先于首次 mkdir）；PermissionDenied = delete-pending
        // 窗口：同按空集处理（审查修复 1/2 同面）
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
            ) =>
        {
            return Ok(Vec::new());
        }
        Err(e) => return Err(SendError::CacheIo(e)),
    };
    let mut out = Vec::new();
    for entry in rd {
        // 迭代/取类型两步之间目录项被并发方整目录删走（Unix fstatat 即 ENOENT；
        // Windows delete-pending 即 ACCESS_DENIED）= 跳过该项而非上抛（审查修复 1
        // 同面：删除方已计数，终态一致）
        let entry = match entry {
            Ok(e) => e,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                ) =>
            {
                break;
            }
            Err(e) => return Err(SendError::CacheIo(e)),
        };
        let ft = match entry.file_type() {
            Ok(ft) => ft,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                ) =>
            {
                continue;
            }
            Err(e) => return Err(SendError::CacheIo(e)),
        };
        if !ft.is_dir() {
            continue;
        }
        let p = entry.path();
        let meta = match fs::metadata(p.join("state.json")) {
            // state.json 非常规文件（目录/符号链接残骸）：视同无，不触碰防误删
            Ok(m) if m.is_file() => m,
            Ok(_) => continue,
            // NotFound = 目录刚被并发方删走；PermissionDenied = delete-pending 窗口：
            // 本轮视作不可扫描（stat 不了 = 不触碰），下轮重扫
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                ) =>
            {
                continue;
            }
            Err(e) => return Err(SendError::CacheIo(e)),
        };
        // mtime 取 fs::metadata().modified()（brief 逐字：候选判定唯一时钟源）
        let mtime = meta.modified().map_err(SendError::CacheIo)?;
        let mut bytes = 0u64;
        for fdir in MirrorCache::f_dirs(&p)? {
            bytes += bin_bytes_in(&fdir)?;
        }
        out.push(Victim {
            dir: p,
            name: entry.file_name().to_string_lossy().into_owned(),
            mtime,
            bytes,
        });
    }
    Ok(out)
}

/// TTL 过期判定：mtime < now-ttl。now < ttl（截止点早于纪元）= 无候选——时钟异常
/// 环境防御性收窄，禁回绕成巨值误删。
fn expired(mtime: SystemTime, ttl: Duration, now: SystemTime) -> bool {
    match now.checked_sub(ttl) {
        Some(cutoff) => mtime < cutoff,
        None => false,
    }
}

/// fs2 可用空间复测（R-6 跨平台实证面，ensure_space 同源依赖）。root 不存在（
/// default_cache_root 纯派生不 mkdir，MirrorCache::new 在 evict 之后才建目录）=
/// 无候选可驱逐 → 短路 false，evict_for_space 走空候选集提前 Ok(0)——全新环境首送
/// 零噪声（审查修复 2：禁打 "pre-send evict failed" 假警）。
fn available_space_ok(root: &Path, need: u64) -> Result<bool, SendError> {
    match fs2::available_space(root) {
        Ok(avail) => Ok(avail >= need),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(SendError::CacheIo(e)),
    }
}

/// 整目录删除的并发容错边（审查修复 1）三态：NotFound = 已被并发清扫线程/首送 evict
/// 删除（双写同一 TTL 外目录的后到方），按契约「可计为已驱逐」继续而非上抛停摆；
/// PermissionDenied = Windows delete-pending 句柄窗口（并发方 RemoveDirectory 后句柄
/// 未落，后到方 open 即 ACCESS_DENIED，回归用例实测）——同为并发清理中间态，跳过
/// 留待下轮治理周期；真 ACL 拒绝与 delete-pending 在 ErrorKind 面不可区分
/// 同入 Busy，治理对该目录不推进；兜底=写路径 MirrorCache::new/mirror_chunk
/// CacheIo 大声失败（evict 只让路不拦截写）；其余错误仍上抛。
enum RemoveOutcome {
    /// 本方实际删除（计驱逐 + 记释放字节）。
    Removed,
    /// 并发方已删，终态消失（计驱逐；释放字节记在并发方时点防双计）。
    Gone,
    /// delete-pending/瞬时占用（跳过不计数，目录若仍在由下轮重试）。
    Busy,
}

fn remove_dir_tolerant(dir: &Path) -> Result<RemoveOutcome, SendError> {
    match fs::remove_dir_all(dir) {
        Ok(()) => Ok(RemoveOutcome::Removed),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(RemoveOutcome::Gone),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Ok(RemoveOutcome::Busy),
        Err(e) => Err(SendError::CacheIo(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// 隔离临时 cache root（判例 = cache.rs:153：进程 id + 用例 tag 防并行互踩）。
    fn temp_root(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("afsend-t3-gov-{}-{}", std::process::id(), tag));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// 造一个合法会话目录：state.json（"{}"）+ f0/00000000.bin（size 字节 0xAA）。
    /// 返回 f0 分片路径（断言用）。零新依赖造目录，禁改文件 mtime——龄差全靠 now 平移。
    fn make_session(root: &Path, name: &str, size: usize) -> PathBuf {
        let dir = root.join(name);
        fs::create_dir_all(dir.join("f0")).unwrap();
        fs::write(dir.join("state.json"), b"{}").unwrap();
        let bin = dir.join("f0").join("00000000.bin");
        fs::write(&bin, vec![0xAAu8; size]).unwrap();
        bin
    }

    fn state_mtime(root: &Path, name: &str) -> SystemTime {
        fs::metadata(root.join(name).join("state.json"))
            .unwrap()
            .modified()
            .unwrap()
    }

    /// 用例一（brief 逐字）：一次 sweep_ttl 调用内，TTL 外会话删 f* 保 state.json
    /// （目录仍在），TTL 内会话零触碰。
    ///
    /// 龄差构造机制（brief「now 参数注入伪造」）：禁改文件 mtime 且单 now 调用下
    /// 8d/6d/1d 天级龄差无法由全新真实 mtime 张成（三者 mtime 只差毫秒级）——本用例
    /// 以 300ms 真实 sleep 张开 mtime 序，过期判定实为 `mtime < now-ttl` 的时点比较，
    /// 故将 cutoff = now-ttl 直接钉在 old/mid 的毫秒缝中点（由实测 mtime 推导，brief
    /// 「先读真实 mtime 再算传参」），绝对标度无关边界逻辑、零执行延迟敏感。
    #[test]
    fn ttl_sweep_removes_old_keeps_fresh() {
        let root = temp_root("ttl-sweep");
        let old_bin = make_session(&root, "sess-old", 80);
        std::thread::sleep(Duration::from_millis(300));
        let mid_bin = make_session(&root, "sess-mid", 80);
        std::thread::sleep(Duration::from_millis(300));
        let fresh_bin = make_session(&root, "sess-fresh", 80);

        let m_old = state_mtime(&root, "sess-old");
        let m_mid = state_mtime(&root, "sess-mid");
        let gap = m_mid.duration_since(m_old).unwrap();
        // now = 真实时刻 +8d（brief「mtime_max+8d 等平移值」）；ttl = now - cutoff 使
        // cutoff 落在缝中点：> m_old（old 出界）且 < m_mid（mid/fresh 界内）
        let now = SystemTime::now() + Duration::from_secs(8 * 24 * 3600);
        let ttl = now.duration_since(m_old + gap / 2).unwrap();
        let report = sweep_ttl(&root, ttl, now).unwrap();

        // old：f* 删、state.json 留、目录存在断言（brief 逐字）
        assert!(!old_bin.exists(), "expired session f* data must be removed");
        assert!(
            root.join("sess-old").join("state.json").is_file(),
            "state.json must survive ttl sweep"
        );
        assert!(root.join("sess-old").is_dir(), "session dir must survive");
        // mid/fresh：零触碰（f* 与 state.json 双全）
        for (name, bin) in [("sess-mid", &mid_bin), ("sess-fresh", &fresh_bin)] {
            assert!(bin.exists(), "{name} is inside TTL, data must be intact");
            assert!(root.join(name).join("state.json").is_file());
            assert_eq!(fs::read(bin).unwrap(), vec![0xAAu8; 80]);
        }
        assert_eq!(report.ttl_removed_data_dirs, 1);
        assert_eq!(report.evicted_sessions, 0);
        assert_eq!(report.bytes_freed, 80);
        let _ = fs::remove_dir_all(&root);
    }

    /// 用例二（brief 逐字）：cap=100B、两会话各 80B，驱逐 (mtime, 目录名字典序) 第一者
    /// 整目录（含 state.json），另一者留，evicted_sessions==1。mtime 同毫秒也稳定——
    /// 双键 tie-break 目录名字典序（sess-a 先建：mtime 更早与字典序在前两键同指，
    /// 任一键获胜断言同值，排序验证不受 fs mtime 粒度影响）。
    #[test]
    fn cap_eviction_lru_order() {
        let root = temp_root("cap-lru");
        make_session(&root, "sess-a", 80);
        let b_bin = make_session(&root, "sess-b", 80);

        // 绝对 mtime 全新真实值；均 TTL 外由 now 平移保证（brief 逐字）
        let m_max = state_mtime(&root, "sess-a").max(state_mtime(&root, "sess-b"));
        let now = m_max + Duration::from_secs(8 * 24 * 3600);
        let report = enforce_cap(&root, 100, MIRROR_TTL, now).unwrap();

        assert!(
            !root.join("sess-a").exists(),
            "lexicographic-first (oldest-or-equal mtime) session must be evicted whole"
        );
        assert!(b_bin.exists(), "survivor data must be intact");
        assert!(
            root.join("sess-b").join("state.json").is_file(),
            "survivor keeps resumable state"
        );
        assert_eq!(fs::read(&b_bin).unwrap(), vec![0xAAu8; 80]);
        assert_eq!(report.evicted_sessions, 1);
        assert_eq!(report.bytes_freed, 80);
        let _ = fs::remove_dir_all(&root);
    }

    /// 用例三（brief 逐字）：驱逐候选排除自身（self 目录零触碰）；全 fresh 时 Ok(0)；
    /// 空间永不判错——候选耗尽仍不足也 Ok（空间最终判定不在本函数）。
    ///
    /// 驱逐臂 need 用 u64::MAX 而非 brief 的 avail+40：并行测试套件中其他用例创建/
    /// 清理 temp 会让可用空间毫秒级上抬超 40B 余量，evict 首测即达标 → Ok(0) 假绿/
    /// 假红抖动（实测复现）；u64::MAX 恒不可满足 → 恰驱逐全部非 self 候选（此处=1），
    /// 断言集与 brief 同值且零空间测量依赖。
    #[test]
    fn space_eviction_excludes_self_and_ttl_fresh() {
        let root = temp_root("space-evict");
        let self_bin = make_session(&root, "zz-self", 80);
        let other_bin = make_session(&root, "aa-other", 80);

        // now 平移后两目录同为 8d 龄：self 被名字排除（排除键 = self_san，与龄无关——
        // 同龄同被排除恰证明名字排除优先成立）
        let m_max = state_mtime(&root, "zz-self").max(state_mtime(&root, "aa-other"));
        let now = m_max + Duration::from_secs(8 * 24 * 3600);
        let evicted = evict_for_space(&root, "zz-self", u64::MAX, MIRROR_TTL, now).unwrap();

        assert_eq!(evicted, 1, "exactly the non-self expired dir is evicted");
        assert!(!other_bin.exists());
        assert!(self_bin.exists(), "self dir data must never be touched");
        assert!(root.join("zz-self").join("state.json").is_file());
        assert_eq!(fs::read(&self_bin).unwrap(), vec![0xAAu8; 80]);

        // 全 fresh（now 不平移）→ 零候选 → Ok(0)，现存目录零触碰（brief 逐字）
        let evicted =
            evict_for_space(&root, "zz-self", u64::MAX, MIRROR_TTL, SystemTime::now()).unwrap();
        assert_eq!(evicted, 0, "all-fresh root must evict nothing");

        // 候选耗尽仍不足（need=u64::MAX）→ Ok 而非 Err：空间判定归引擎 ensure_space
        let evicted = evict_for_space(
            &root,
            "zz-self",
            u64::MAX,
            MIRROR_TTL,
            m_max + Duration::from_secs(8 * 24 * 3600),
        )
        .unwrap();
        assert_eq!(evicted, 0, "no candidates left: Ok(0), never a space error");
        let _ = fs::remove_dir_all(&root);
    }

    /// 用例四（brief 逐字）：无 state.json 的垃圾目录不被任何路径触碰（防误删非引擎
    /// 目录）；其 f* 字节也不进 cap 口径（否则会驱赶合法会话为垃圾腾位）。
    #[test]
    fn missing_state_json_dir_ignored() {
        let root = temp_root("no-state");
        let garbage_bin = make_session(&root, "garbage", 100);
        fs::remove_file(root.join("garbage").join("state.json")).unwrap();
        make_session(&root, "sess-ok", 80);
        let payload = vec![0x55u8; 100];
        fs::write(&garbage_bin, &payload).unwrap();

        let now = state_mtime(&root, "sess-ok") + Duration::from_secs(8 * 24 * 3600);

        // 路径一：TTL 扫描——合法会话删 f* 保 state，垃圾零触碰
        let report = sweep_ttl(&root, MIRROR_TTL, now).unwrap();
        assert_eq!(report.ttl_removed_data_dirs, 1);
        assert_eq!(
            fs::read(&garbage_bin).unwrap(),
            payload,
            "garbage untouched by sweep"
        );

        // 路径二：cap 收紧到 1B——垃圾字节不进口径（合法会话已无数据，总和 0≤1 零驱逐）
        let report = enforce_cap(&root, 1, MIRROR_TTL, now).unwrap();
        assert_eq!(
            report.evicted_sessions, 0,
            "garbage bytes must not count into cap"
        );
        assert_eq!(fs::read(&garbage_bin).unwrap(), payload);

        // 路径三：空间压力（need 永不满足）——只整目录驱逐合法候选，垃圾原地
        let evicted = evict_for_space(&root, "none", u64::MAX, MIRROR_TTL, now).unwrap();
        assert_eq!(
            evicted, 1,
            "only the state.json-bearing session is a candidate"
        );
        assert!(
            root.join("garbage").is_dir(),
            "garbage dir survives all paths"
        );
        assert!(root.join("garbage").join("f0").is_dir());
        assert!(
            !root.join("garbage").join("state.json").exists(),
            "precondition"
        );
        assert_eq!(fs::read(&garbage_bin).unwrap(), payload);
        assert!(
            !root.join("sess-ok").exists(),
            "legal candidate evicted whole"
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// 用例五（brief 逐字）：函数面静态断言——cache_gov 全模块无接收侧路径常量；
    /// evict_for_space/sweep_ttl/enforce_cap 签名不含第二根参数（接收面不可达的
    /// 编译期证明：若加第二根参数，下列 fn 指针赋值即编译失败）。
    #[test]
    fn recv_part_tree_never_touched() {
        // 常量契约（契约矩阵逐字）：TTL 7 天、容量 4GiB
        assert_eq!(MIRROR_TTL, Duration::from_secs(7 * 24 * 3600));
        assert_eq!(MIRROR_CAP_BYTES, 4 * 1024 * 1024 * 1024);
        // 签名钉死（单 root 注入；参数序 root/ttl/now 与 root/self_san/need/ttl/now）
        let _sweep: fn(&Path, Duration, SystemTime) -> Result<SweepReport, SendError> = sweep_ttl;
        let _cap: fn(&Path, u64, Duration, SystemTime) -> Result<SweepReport, SendError> =
            enforce_cap;
        let _evict: fn(&Path, &str, u64, Duration, SystemTime) -> Result<usize, SendError> =
            evict_for_space;
        // 源码 grep 断言（needle 拼接构造：字面量进实现半部会使断言自指永假）。
        // 只扫 #[cfg(test)] 之前的实现半部：本测试名含被禁词是 brief 逐字命名，
        // 契约本体 = 实现零出现
        let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/cache_gov.rs"));
        let impl_src = src.split("#[cfg(test)]").next().unwrap_or(src);
        let needle_a = ["r", "e", "c", "v"].concat();
        let needle_b = [".", "p", "a", "r", "t"].concat();
        assert!(
            !impl_src.contains(&needle_a),
            "cache_gov impl must not reference the receive-side tree anywhere"
        );
        assert!(
            !impl_src.contains(&needle_b),
            "cache_gov impl must not reference in-flight chunk files anywhere"
        );
    }

    /// 修复轮 MEDIUM（审查 1）：启动清扫线程与首送 evict 并发删同一 TTL 外目录——
    /// 后到方对已消失目录曾按 CacheIo 上抛停摆。回归形态：双线程并发 evict 同一 root
    /// （need=u64::MAX 逼双方走完全部候选），断言双方 Ok、合计驱逐 ≥ 目录数（每目录
    /// 至少被「先列出它的扫描方」计 1——删除只由列出方发起，故每目录最少计一次）、
    /// root 下会话目录清零。
    #[test]
    fn concurrent_eviction_double_delete_tolerated() {
        let root = temp_root("concurrent-evict");
        const N: usize = 4;
        for name in ["cc-a", "cc-b", "cc-c", "cc-d"] {
            make_session(&root, name, 80);
        }
        let m_max = ["cc-a", "cc-b", "cc-c", "cc-d"]
            .iter()
            .map(|n| state_mtime(&root, n))
            .max()
            .unwrap();
        let now = m_max + Duration::from_secs(8 * 24 * 3600);

        let r0 = root.clone();
        let r1 = root.clone();
        let h0 =
            std::thread::spawn(move || evict_for_space(&r0, "none", u64::MAX, MIRROR_TTL, now));
        let h1 =
            std::thread::spawn(move || evict_for_space(&r1, "none", u64::MAX, MIRROR_TTL, now));
        let mut total = h0.join().unwrap().expect("thread 0 must be Ok");
        total += h1.join().unwrap().expect("thread 1 must be Ok");
        assert!(
            total >= N,
            "each dir counted at least by its first scanner, got {total}"
        );
        for name in ["cc-a", "cc-b", "cc-c", "cc-d"] {
            assert!(!root.join(name).exists(), "{name} must be gone");
        }
        assert!(root.is_dir(), "root itself must survive");
        let _ = fs::remove_dir_all(&root);
    }

    /// 修复轮 LOW（审查 3）：用例二双键同指零判别——反向构造：zz 先建（mtime 老）、
    /// aa 后建（mtime 新），mtime 主键必须压过字典序（aa < zz）驱逐 zz。
    #[test]
    fn cap_eviction_mtime_primary_key_beats_name_order() {
        let root = temp_root("cap-mtime-key");
        make_session(&root, "zz", 80);
        // 300ms ≈ 20× NTFS 时间戳粒度：保证 mtime 严格递增（前提断言守门，非静默）
        std::thread::sleep(Duration::from_millis(300));
        make_session(&root, "aa", 80);
        let m_zz = state_mtime(&root, "zz");
        let m_aa = state_mtime(&root, "aa");
        assert!(
            m_aa > m_zz,
            "precondition: later creation must have later mtime"
        );

        let now = m_aa.max(m_zz) + Duration::from_secs(8 * 24 * 3600);
        let report = enforce_cap(&root, 100, MIRROR_TTL, now).unwrap();

        assert!(
            !root.join("zz").exists(),
            "mtime primary key: older dir wins over lexicographically-first dir"
        );
        assert!(root.join("aa").is_dir(), "newer dir survives at cap");
        assert_eq!(report.evicted_sessions, 1);
        let _ = fs::remove_dir_all(&root);
    }

    /// 修复轮 LOW（审查 2）：cache_root 不存在（default_cache_root 纯派生不 mkdir，
    /// MirrorCache::new 在 evict 之后才建目录）——三入口全 Ok 空结果、evict Ok(0)、
    /// 零副作用（根不得被顺手创建），全新环境首送零噪声路径。
    #[test]
    fn missing_cache_root_evicts_nothing_quietly() {
        // 不经 temp_root：本用例前提就是根不存在（进程 id 命名防并行互踩）
        let root =
            std::env::temp_dir().join(format!("afsend-t3-gov-{}-missing", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        assert!(!root.exists(), "precondition: root must be absent");

        let now = SystemTime::now();
        let report = sweep_ttl(&root, MIRROR_TTL, now).unwrap();
        assert_eq!(
            report,
            SweepReport {
                ttl_removed_data_dirs: 0,
                evicted_sessions: 0,
                bytes_freed: 0
            }
        );
        let report = enforce_cap(&root, 1, MIRROR_TTL, now).unwrap();
        assert_eq!(report.evicted_sessions, 0);
        let evicted = evict_for_space(&root, "any", u64::MAX, MIRROR_TTL, now).unwrap();
        assert_eq!(evicted, 0, "missing root = no candidates, quiet Ok(0)");
        assert!(!root.exists(), "evict must not create the missing root");
    }
}
