//! 会话枚举+位图导出（UC-04 A 档 T1/E2）：扫描 recv root 下一级会话目录，导出
//! 「有续传价值」的残留会话状态——resume-state 上报载荷的原料面（plan §4-T1 逐字）。
//!
//! 副作用纪律（plan §4-T1 硬条款）：[`RecvStore::open`] 带 create_dir_all+建库副作用
//!（store.rs:44-49）——**只对含 recv.db 文件的目录 open**，无库目录一律跳过禁 open，
//! 否则枚举面会凭空造出空库。单目录 open/load 出错 = 跳过该目录继续枚举并留日志，
//! **禁整表 Err**（store.rs:509-528 判例钉死禁静默重建——损坏库必须原样保留，判定
//! 与清理归人，枚举面只让路）。crate 零日志依赖（GC4），跳过留痕走 eprintln 单行。
//!
//! G3 纪律：日志中的目录名/sid 一律截 8 字符（目录名与 session_id 同域，禁全文）。

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use crate::error::RecvError;
use crate::store::RecvStore;

/// 单文件续传状态（plan §4-T1 逐字段；resume-state 请求体原料）。
/// `contiguous_offset` 单位是**字节**（连续分片个数 × chunk_size 换算，store 的
/// contiguous 语义是分片个数）；`bitmap_ranges` = (idx, crc32c) 二元组升序数组，
/// **原样透传禁合并**（合并相邻区间会丢 crc 维，服务端校验面语义不符）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartFileState {
    pub file_id: u8,
    pub name: String,
    pub size: u64,
    pub contiguous_offset: u64,
    pub bitmap_ranges: Vec<(u32, u32)>,
    pub verified_ok: bool,
}

/// 单会话续传状态摘要（plan §4-T1 逐字段）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartSessionSummary {
    pub session_id: String,
    pub files: Vec<PartFileState>,
}

/// 扫描 root 下一级子目录，枚举有续传价值的残留会话（UC-04 T1 逐字签名）。
///
/// 入选条件：目录含 recv.db 且 `load_meta_files()` 出完整三元组，且至少一个文件
/// 未 verified、位图非空。返回 Err 仅限 root 本身不可读（NotFound = 零会话空表——
/// root 尚未建目录时无任何磁盘残留，非错误面）；单目录级错误一律跳过留日志。
pub fn list_part_sessions(root: &Path) -> Result<Vec<PartSessionSummary>, RecvError> {
    let entries = match fs::read_dir(root) {
        Ok(e) => e,
        // root 不存在 = 从未接收过 = 空表合法态（防御条款：pending 列表以磁盘为准）
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(RecvError::Io(e)),
    };
    let mut out = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                eprintln!("list_part_sessions: entry read failed: {e}");
                continue;
            }
        };
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        // 无 recv.db 的目录一律跳过、禁 open（open 有建库副作用，plan §4-T1 硬条款）
        if !path.join("recv.db").is_file() {
            continue;
        }
        // 目录名即写入方 sanitize 产物（store.rs 布局 A12 写死）；open(root, 目录名)
        // 的 sanitize 对 [A-Za-z0-9_-] 串幂等，落点即本目录
        let dir_name = entry.file_name().to_string_lossy().into_owned();
        let store = match RecvStore::open(root, &dir_name) {
            Ok(s) => s,
            Err(e) => {
                // 损坏库/异常目录：跳过继续枚举，禁整表 Err（禁静默重建判例，留痕截 8）
                eprintln!("list_part_sessions: skip dir {}…: {e}", short8(&dir_name));
                continue;
            }
        };
        // 半初始化库（open 后 init 前崩溃）= 无会话元可枚举 = 跳过（非错误，引擎层
        // 三分判定同语义）；load 出错与 open 出错同判：跳过留痕
        let (sid, chunk_size, files) = match store.load_meta_files() {
            Ok(Some(triple)) => triple,
            Ok(None) => continue,
            Err(e) => {
                eprintln!("list_part_sessions: skip dir {}…: {e}", short8(&dir_name));
                continue;
            }
        };
        match part_files(&store, chunk_size, &files) {
            Ok(files) if !files.is_empty() => {
                // session_id 取 meta 权威值（不用目录名反推——plan §4-T1 钉定）
                out.push(PartSessionSummary {
                    session_id: sid,
                    files,
                });
            }
            // 全部文件都无续传价值的会话不返回（plan §4-T1）；查询错=同跳过判
            Ok(_) => {}
            Err(e) => eprintln!("list_part_sessions: skip dir {}…: {e}", short8(&dir_name)),
        }
    }
    Ok(out)
}

/// 逐文件导出续传状态（plan §4-T1 换算公式逐字）：
/// `contiguous_offset = contiguous(file_id) as u64 * chunk_size as u64`（contiguous
/// 是分片个数不是字节）；跳过 verified_ok=true 或零分片的文件。
fn part_files(
    store: &RecvStore,
    chunk_size: u32,
    files: &[crate::store::FileRow],
) -> Result<Vec<PartFileState>, RecvError> {
    let mut out = Vec::new();
    for f in files {
        if store.verified(f.file_id)? {
            continue;
        }
        let bitmap_ranges = store.bitmap(f.file_id)?;
        if bitmap_ranges.is_empty() {
            continue;
        }
        let contiguous = store.contiguous(f.file_id)?;
        out.push(PartFileState {
            file_id: f.file_id,
            name: f.name.clone(),
            size: f.size,
            contiguous_offset: u64::from(contiguous) * u64::from(chunk_size),
            bitmap_ranges,
            verified_ok: false,
        });
    }
    Ok(out)
}

/// G3 日志截断（sid/目录名只出前 8 字符；chars 取样防非 ASCII 边界 panic）。
fn short8(s: &str) -> String {
    s.chars().take(8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::RecvStore;
    use aerofold_wire::transfer::HelloFile;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "afrecv-t1-enum-{}-{}",
            std::process::id(),
            tag
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn hello_file(id: u8, name: &str, size: u64, hash: &str) -> HelloFile {
        HelloFile {
            file_id: id,
            name: name.to_string(),
            size,
            blake3: hash.to_string(),
        }
    }

    /// plan §4-T1 断言逐字：种两会话——甲 record_chunk(0,0,11)+(0,1,22)、乙
    /// set_verified(0)；只枚举出甲；甲 files==1；bitmap_ranges==(0,11),(1,22)；
    /// contiguous_offset == 2 × chunk_size（init_files 实值 1_048_576 → 2_097_152 写死）。
    #[test]
    fn lists_only_sessions_with_resumable_files() {
        let root = temp_dir("two-sessions");
        // 会话甲：两分片已收，有续传价值
        let mut a = RecvStore::open(&root, "sess-aaaa").unwrap();
        a.init_files(
            &[hello_file(0, "a.bin", 4096, &"0".repeat(64))],
            1_048_576,
        )
        .unwrap();
        a.record_chunk(0, 0, 11).unwrap();
        a.record_chunk(0, 1, 22).unwrap();
        drop(a);
        // 会话乙：唯一文件已 verified，无续传价值 → 不返回
        let mut b = RecvStore::open(&root, "sess-bbbb").unwrap();
        b.init_files(
            &[hello_file(0, "b.bin", 4096, &"1".repeat(64))],
            1_048_576,
        )
        .unwrap();
        b.set_verified(0).unwrap();
        drop(b);

        let sessions = list_part_sessions(&root).unwrap();
        assert_eq!(sessions.len(), 1, "只枚举出甲（乙全 verified 不返回）");
        let s = &sessions[0];
        assert_eq!(s.session_id, "sess-aaaa", "session_id 取 meta 权威值");
        assert_eq!(s.files.len(), 1);
        let f = &s.files[0];
        assert_eq!(f.file_id, 0);
        assert_eq!(f.name, "a.bin");
        assert_eq!(f.size, 4096);
        assert_eq!(f.bitmap_ranges, vec![(0, 11), (1, 22)]);
        assert_eq!(f.contiguous_offset, 2_097_152, "2 片 × 1_048_576 字节");
        assert!(!f.verified_ok);
        let _ = fs::remove_dir_all(&root);
    }

    /// 硬条款两臂：无 recv.db 的目录跳过且不被建库（枚举零副作用）；垃圾库目录
    /// 跳过不炸整表（禁整表 Err——甲仍枚举得出）。
    #[test]
    fn skips_dir_without_db_and_corrupt_db_keeps_listing() {
        let root = temp_dir("skip-arms");
        // 无 recv.db 的杂目录：禁 open → 枚举后不得凭空出现 recv.db
        fs::create_dir_all(root.join("junk-dir")).unwrap();
        fs::write(root.join("junk-dir").join("other.bin"), b"x").unwrap();
        // 损坏库目录
        let bad = root.join("sess-bad");
        fs::create_dir_all(&bad).unwrap();
        fs::write(bad.join("recv.db"), b"not a sqlite database at all").unwrap();
        // 健全会话甲
        let mut a = RecvStore::open(&root, "sess-aaaa").unwrap();
        a.init_files(
            &[hello_file(0, "a.bin", 4096, &"0".repeat(64))],
            1_048_576,
        )
        .unwrap();
        a.record_chunk(0, 0, 11).unwrap();
        drop(a);

        let sessions = list_part_sessions(&root).unwrap();
        assert_eq!(sessions.len(), 1, "损坏目录跳过，甲仍枚举得出");
        assert_eq!(sessions[0].session_id, "sess-aaaa");
        assert!(
            !root.join("junk-dir").join("recv.db").exists(),
            "无库目录禁 open（open 有建库副作用）"
        );
        // 空表臂：root 不存在 = 零会话（NotFound → Ok(vec![])）
        let missing = list_part_sessions(&root.join("no-such-root")).unwrap();
        assert!(missing.is_empty());
        let _ = fs::remove_dir_all(&root);
    }
}
