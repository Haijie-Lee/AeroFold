//! RecvStore 接收端位图 SQLite 持久化（plan §4 C-3 逐字段 DDL；位图权威方语义的物理承载）。
//!
//! 库文件 = `<root>/<session_san>/recv.db`（与 .part 同目录的会话域，C-4 对偶）。
//! session_san = 契约 C-9 同源规则：剔除 `[A-Za-z0-9_-]` 外字符（session_id 来自 HELLO =
//! 外部输入，禁原样拼路径——F9 路径穿越面；净化后空串 = StateCorrupt 禁静默）。
//!
//! pragma 钉死 journal_mode=WAL + synchronous=FULL，**这是写穿透语义的一部分而非调优项**：
//! C-5 落盘序 = .part flush → 位图 commit → ACK，synchronous=FULL 保证 commit 返回时
//! WAL 已 fsync，断电窗口内「ACK 了没写」不可达。损坏拒（禁静默重建）：open 阶段建表
//! 失败 = StoreError 上抛——恢复态三分判定（新态/恢复/StateCorrupt）归引擎层（C-5 判定表），
//! store 层不擅自清库重建。

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use aerofold_wire::transfer::HelloFile;
use rusqlite::{params, Connection, OptionalExtension};

use crate::error::RecvError;

/// files 表单行镜像（C-3 DDL 逐字段；file_id 沿线格式 u8 域，done/verified 为 0/1 位）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRow {
    pub file_id: u8,
    pub name: String,
    pub size: u64,
    pub blake3: String,
    pub done: bool,
    pub verified: bool,
}

/// 接收端位图库（单连接；会话域 = `<root>/<session_san>/recv.db`）。
/// rusqlite `Connection` 为 Send 非 Sync——单 run_recv 单会话（C-8 非目标：多会话并发
/// 由壳层多开承载），无跨线程共享面。
pub struct RecvStore {
    conn: Connection,
}

impl RecvStore {
    /// 打开（或首建）会话位图库（plan T1 逐字签名）。
    /// 净化失败（空串）= StateCorrupt；目录/库文件创建、pragma、建表任一失败按
    /// Io/StoreError 上抛——**禁静默重建**（垃圾库文件必须炸出来，判定归引擎层）。
    pub fn open(root: &Path, session_id: &str) -> Result<Self, RecvError> {
        let san = sanitize_session(session_id)?;
        let dir = root.join(&san);
        // mkdir 先于 Connection::open：SQLite 不会自建缺失的父目录
        fs::create_dir_all(&dir)?;
        let conn = Connection::open(dir.join("recv.db"))?;
        // pragma+DDL 单批执行；垃圾库文件在此炸出（SQLITE_NOTADB → StoreError）。
        // execute_batch 对返回行的 PRAGMA（journal_mode）安全：0.37 实现对行静默步过
        // （ExecuteReturnedResults 分支 `if false` 编译剔除，registry 源实证）。
        // DDL 与 plan C-3 逐字段一致（不追加 NOT NULL——列集/型/键序为冻结面）。
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;\n\
             PRAGMA synchronous=FULL;\n\
             CREATE TABLE IF NOT EXISTS files (\n\
                 file_id INTEGER PRIMARY KEY,\n\
                 name TEXT,\n\
                 size INTEGER,\n\
                 blake3 TEXT,\n\
                 done INTEGER,\n\
                 verified INTEGER\n\
             );\n\
             CREATE TABLE IF NOT EXISTS chunks (\n\
                 file_id INTEGER,\n\
                 idx INTEGER,\n\
                 crc INTEGER,\n\
                 PRIMARY KEY (file_id, idx)\n\
             );\n\
             CREATE TABLE IF NOT EXISTS meta (\n\
                 key TEXT PRIMARY KEY,\n\
                 value TEXT\n\
             );",
        )?;
        // 会话身份两键随建库写定：session_id REPLACE 幂等（恢复重开同值无效果，存原值
        // 供引擎与 HELLO 逐字比对）；created_at OR IGNORE = 首建钉死，恢复态重开不得
        // 改写首建时刻（C-10 对偶）。chunk_size 随 HELLO 才可知，由 init_files 补写。
        conn.execute(
            "INSERT OR REPLACE INTO meta(key, value) VALUES ('session_id', ?1)",
            params![session_id],
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO meta(key, value) VALUES ('created_at', ?1)",
            params![rfc3339_utc(unix_now_secs())],
        )?;
        Ok(RecvStore { conn })
    }

    /// 新态建 files 行（plan T1 逐字签名）：清单全量入库 + chunk_size 落 meta。
    /// 单事务含数据表全清：半初始化库（open 后 init 前崩溃）重入时旧 files/chunks 行
    /// 不得与新清单叠加——位图权威方语义下，脏行 = 凭空「已收」分片，属最危失步形态。
    pub fn init_files(&mut self, files: &[HelloFile], chunk_size: u32) -> Result<(), RecvError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM files", [])?;
        tx.execute("DELETE FROM chunks", [])?;
        tx.execute(
            "INSERT OR REPLACE INTO meta(key, value) VALUES ('chunk_size', ?1)",
            params![chunk_size.to_string()],
        )?;
        for f in files {
            tx.execute(
                "INSERT INTO files(file_id, name, size, blake3, done, verified) \
                 VALUES (?1, ?2, ?3, ?4, 0, 0)",
                params![f.file_id, f.name, f.size as i64, f.blake3],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// 恢复态载入（C-10 对偶）：meta 两键 + files 全表（按 file_id 升序）。
    /// 返 `Ok(None)` = 库中无完整会话元（全新态 / open 后 init 前崩溃的半初始化态）——
    /// 不是错，三分判定归引擎层；chunk_size 值损坏（非 u32 文本）= StateCorrupt 禁静默。
    pub fn load_meta_files(&self) -> Result<Option<(String, u32, Vec<FileRow>)>, RecvError> {
        let sid: Option<String> = self
            .conn
            .query_row("SELECT value FROM meta WHERE key = 'session_id'", [], |r| {
                r.get(0)
            })
            .optional()?;
        let cs_raw: Option<String> = self
            .conn
            .query_row("SELECT value FROM meta WHERE key = 'chunk_size'", [], |r| {
                r.get(0)
            })
            .optional()?;
        let (sid, cs_raw) = match (sid, cs_raw) {
            (Some(s), Some(c)) => (s, c),
            _ => return Ok(None),
        };
        let chunk_size: u32 = cs_raw
            .parse()
            .map_err(|_| RecvError::StateCorrupt("meta chunk_size is not u32"))?;
        let mut stmt = self.conn.prepare(
            "SELECT file_id, name, size, blake3, done, verified FROM files ORDER BY file_id",
        )?;
        let rows = stmt.query_map([], map_file_row)?;
        let mut files = Vec::new();
        for row in rows {
            files.push(row?);
        }
        Ok(Some((sid, chunk_size, files)))
    }

    /// 写穿透记账（C-5 落盘序第三步：.part 已 flush 后才可调，commit 返回即可 ACK）。
    /// INSERT OR IGNORE = 重复分片幂等（C-9 场景⑤：重传/重放不炸不增，首记 crc 保留）；
    /// 显式事务使 commit 点在代码可寻址（T4 ACK 时序审查锚，§3 Review Focus #1）。
    pub fn record_chunk(&mut self, file_id: u8, idx: u32, crc: u32) -> Result<(), RecvError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO chunks(file_id, idx, crc) VALUES (?1, ?2, ?3)",
            params![file_id, idx, crc],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// 稀疏位图导出（C-5 BITMAP 帧载荷）：该文件 chunks 全列 (idx, crc)，按 idx 升序。
    pub fn bitmap(&self, file_id: u8) -> Result<Vec<(u32, u32)>, RecvError> {
        let mut stmt = self
            .conn
            .prepare("SELECT idx, crc FROM chunks WHERE file_id = ?1 ORDER BY idx")?;
        let rows = stmt.query_map(params![file_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// 从 0 起连续分片计数（C-5 contiguous 语义：洞即断）。
    /// 用位图前缀步进而非「min missing」类 SQL：洞在头部的形态 {1,2,3} 会令后者误判
    /// （无 0 锚即错），步进零歧义且位图本就有序，规模 ≤ 分片总数。
    pub fn contiguous(&self, file_id: u8) -> Result<u32, RecvError> {
        let mut n = 0u32;
        for (idx, _) in self.bitmap(file_id)? {
            if idx != n {
                break;
            }
            n += 1;
        }
        Ok(n)
    }

    /// 单分片是否已记（重传分片的幂等快道：已记则连 .part 写都可免，T4 对账用）。
    pub fn has_chunk(&self, file_id: u8, idx: u32) -> Result<bool, RecvError> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM chunks WHERE file_id = ?1 AND idx = ?2",
            params![file_id, idx],
            |r| r.get(0),
        )?;
        Ok(n > 0)
    }

    /// 置 done 位（DONE 帧消费后；行不存在 = 静默无操作，界判定归引擎层）。
    pub fn set_done(&mut self, file_id: u8) -> Result<(), RecvError> {
        self.conn.execute(
            "UPDATE files SET done = 1 WHERE file_id = ?1",
            params![file_id],
        )?;
        Ok(())
    }

    /// 置 verified 位（C-5 转正序：先 .part rename 后本调用 commit——T4 对账）。
    pub fn set_verified(&mut self, file_id: u8) -> Result<(), RecvError> {
        self.conn.execute(
            "UPDATE files SET verified = 1 WHERE file_id = ?1",
            params![file_id],
        )?;
        Ok(())
    }

    /// verified 位查询（行不存在 = false；与 file_row 的 None 同义，调用方免双查）。
    pub fn verified(&self, file_id: u8) -> Result<bool, RecvError> {
        let v: Option<i64> = self
            .conn
            .query_row(
                "SELECT verified FROM files WHERE file_id = ?1",
                params![file_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(v == Some(1))
    }

    /// VERIFY-fail 刷新（C-5 重收环）：只清该文件 chunks 表，files 行保留。
    /// done/verified 位不在本方法归零——重收环内 DONE/VERIFY 事件由引擎重置（T4 对账），
    /// 本方法语义钉死为「位图回空」单一职责。
    pub fn clear_chunks(&mut self, file_id: u8) -> Result<(), RecvError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM chunks WHERE file_id = ?1", params![file_id])?;
        tx.commit()?;
        Ok(())
    }

    /// 单文件行读取（无此行 = None；file_id 越界的存储侧回声，界判定主责在引擎层）。
    pub fn file_row(&self, file_id: u8) -> Result<Option<FileRow>, RecvError> {
        let mut stmt = self.conn.prepare(
            "SELECT file_id, name, size, blake3, done, verified FROM files WHERE file_id = ?1",
        )?;
        let mut rows = stmt.query_map(params![file_id], map_file_row)?;
        match rows.next() {
            Some(row) => Ok(Some(row?)),
            None => Ok(None),
        }
    }
}

/// query_map 行映射唯一落位点（load_meta_files/file_row 共用，防两处字段序漂移）。
/// file_id/size 按 i64 读回后窄化：库内值只由本 crate 从 u8/u64 写入，域内安全。
fn map_file_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<FileRow> {
    Ok(FileRow {
        file_id: r.get::<_, i64>(0)? as u8,
        name: r.get(1)?,
        size: r.get::<_, i64>(2)? as u64,
        blake3: r.get(3)?,
        done: r.get::<_, i64>(4)? != 0,
        verified: r.get::<_, i64>(5)? != 0,
    })
}

/// 契约 C-9 同源净化（与 send cache 的 session_id_san 同规则，§9-0 F9）：剔除
/// `[A-Za-z0-9_-]` 外字符。T2 的 .part 路径同用本函数，禁两处各写一份防漂移。
/// 净化后空串 = StateCorrupt（全非法字符的 session_id 无法落盘，禁静默）。
pub(crate) fn sanitize_session(session_id: &str) -> Result<String, RecvError> {
    let san: String = session_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if san.is_empty() {
        return Err(RecvError::StateCorrupt(
            "session_id empty after [A-Za-z0-9_-] sanitize",
        ));
    }
    Ok(san)
}

// ---- RFC 3339 时间戳（同 send state.rs 的手写 civil_from_days 形态，plan T1 钉定可复制）----
// 同源注明：零 chrono/time 依赖（C-1 恰七件），由 std::time 转 unix 秒后本地换算；
// 两侧各持私有副本，防漂移锚 = 本文件 rfc3339_known_vectors 与 send 侧同向量测试。

/// 当前 unix 秒（时钟早于纪元的异常环境防御性归零，不 panic——镜像 send unix_now_secs）。
fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// unix 秒 → RFC 3339 UTC 秒级字符串 `YYYY-MM-DDTHH:MM:SSZ`（同 send state.rs 口径）。
fn rfc3339_utc(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let secs_of_day = unix_secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    let h = secs_of_day / 3_600;
    let mi = (secs_of_day % 3_600) / 60;
    let s = secs_of_day % 60;
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

/// 自 1970-01-01 起的天数 → (年, 月, 日)（Howard Hinnant chrono 公历算法逐字移植，
/// 与 send state.rs 同源副本）。
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468; // 平移至 0000-03-01 起的纪元（把闰日挪到年末简化处理）
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096] era 内日偏移
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11] 三月起算的月偏移
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("afrecv-t1-store-{}-{}", std::process::id(), tag));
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

    /// san 化（含路径穿越串，F9 面）：`/`、`\`、`.` 全剔除，产物落回 root 内；
    /// 穿越目标一侧不得出现同名目录。
    #[test]
    fn san_strips_traversal_and_stays_under_root() {
        let root = temp_dir("san");
        RecvStore::open(&root, "../../evil/..\\x").unwrap();
        assert!(
            root.join("evilx").join("recv.db").exists(),
            "sanitized dir must be root/evilx"
        );
        assert!(
            !root.parent().unwrap().join("evilx").exists(),
            "no escape above root"
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// 净化后空串 = StateCorrupt（禁静默）：空串/纯穿越串/纯反斜杠全拒，
    /// 且 root 下零残留（净化失败不落任何会话目录）。
    #[test]
    fn san_empty_after_sanitize_is_state_corrupt() {
        let root = temp_dir("san-empty");
        for bad in ["", "../..", "\\"] {
            assert!(
                matches!(RecvStore::open(&root, bad), Err(RecvError::StateCorrupt(_))),
                "bad = {bad:?}"
            );
        }
        assert_eq!(
            fs::read_dir(&root).unwrap().count(),
            0,
            "no session dir may be created on rejected session_id"
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// 建库+meta round-trip：init 后 load 三元组逐字段相等；WAL pragma 生效；
    /// created_at = RFC 3339 UTC 秒级形态；恢复态重开 meta/files 原样且 created_at
    /// 不被改写（INSERT OR IGNORE 首建钉死）、synchronous=FULL 每次重开必再钉
    /// （per-connection pragma 不持久，写穿透语义依赖 open 即重设）。
    #[test]
    fn open_init_meta_round_trip_and_reopen() {
        let root = temp_dir("round-trip");
        let files = vec![
            hello_file(0, "a.bin", 3, &"0".repeat(64)),
            hello_file(1, "b.bin", 9, &"a".repeat(64)),
        ];
        let mut store = RecvStore::open(&root, "sess-abcd1234").unwrap();
        store.init_files(&files, 1_048_576).unwrap();

        let (sid, cs, rows) = store.load_meta_files().unwrap().expect("meta must exist");
        assert_eq!(sid, "sess-abcd1234");
        assert_eq!(cs, 1_048_576);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0],
            FileRow {
                file_id: 0,
                name: "a.bin".into(),
                size: 3,
                blake3: "0".repeat(64),
                done: false,
                verified: false,
            }
        );
        assert_eq!(rows[1].file_id, 1);

        let mode: String = store
            .conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode, "wal", "journal_mode=WAL (C-3 钉死)");
        let created: String = store
            .conn
            .query_row("SELECT value FROM meta WHERE key = 'created_at'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(created.len(), 20, "RFC 3339 UTC 秒级定宽");
        assert!(created.ends_with('Z'));

        drop(store);
        let store2 = RecvStore::open(&root, "sess-abcd1234").unwrap();
        let (sid2, cs2, rows2) = store2.load_meta_files().unwrap().unwrap();
        assert_eq!(sid2, "sess-abcd1234");
        assert_eq!(cs2, 1_048_576);
        assert_eq!(rows2, rows);
        let created2: String = store2
            .conn
            .query_row("SELECT value FROM meta WHERE key = 'created_at'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(created2, created, "created_at 首建钉死");
        let sync: i64 = store2
            .conn
            .query_row("PRAGMA synchronous", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sync, 2, "synchronous=FULL 每次重开必再钉（2 = FULL）");
        let _ = fs::remove_dir_all(&root);
    }

    /// record_chunk 幂等（C-9 场景⑤）：同键二次不炸不增，首记 crc 保留；
    /// has_chunk 正负两向。
    #[test]
    fn record_chunk_idempotent_on_duplicate() {
        let root = temp_dir("idem");
        let mut store = RecvStore::open(&root, "sess-idem").unwrap();
        store
            .init_files(&[hello_file(0, "a.bin", 100, &"0".repeat(64))], 1_048_576)
            .unwrap();
        store.record_chunk(0, 0, 0xdead_beef).unwrap();
        store.record_chunk(0, 0, 0x1234_5678).unwrap();
        assert_eq!(store.bitmap(0).unwrap(), vec![(0, 0xdead_beef)]);
        assert!(store.has_chunk(0, 0).unwrap());
        assert!(!store.has_chunk(0, 1).unwrap());
        let _ = fs::remove_dir_all(&root);
    }

    /// bitmap+contiguous 洞形态：乱序写入导出必升序；中部洞截断连续计数；
    /// 洞在头部（无 0 号）= contiguous 0；空位图 = 空 + 0。
    #[test]
    fn bitmap_and_contiguous_hole_form() {
        let root = temp_dir("holes");
        let mut store = RecvStore::open(&root, "sess-holes").unwrap();
        store
            .init_files(
                &[
                    hello_file(0, "a.bin", 400, &"0".repeat(64)),
                    hello_file(1, "b.bin", 400, &"1".repeat(64)),
                ],
                1_048_576,
            )
            .unwrap();
        store.record_chunk(0, 3, 33).unwrap();
        store.record_chunk(0, 0, 0).unwrap();
        store.record_chunk(0, 0, 99).unwrap(); // 重复混入不影响形态
        store.record_chunk(0, 1, 11).unwrap();
        assert_eq!(store.bitmap(0).unwrap(), vec![(0, 0), (1, 11), (3, 33)]);
        assert_eq!(store.contiguous(0).unwrap(), 2, "洞在 idx=2");
        store.record_chunk(1, 2, 22).unwrap();
        assert_eq!(store.bitmap(1).unwrap(), vec![(2, 22)]);
        assert_eq!(store.contiguous(1).unwrap(), 0, "洞在头部（无 0 号）");
        let _ = fs::remove_dir_all(&root);
    }

    /// clear_chunks（VERIFY-fail 刷新）：位图回空/连续归零/has_chunk 反转，
    /// files 行原样保留（done 位不随位图刷新清除——单一职责钉定）。
    #[test]
    fn clear_chunks_resets_bitmap_keeps_file_row() {
        let root = temp_dir("clear");
        let mut store = RecvStore::open(&root, "sess-clear").unwrap();
        store
            .init_files(&[hello_file(0, "a.bin", 100, &"0".repeat(64))], 1_048_576)
            .unwrap();
        store.record_chunk(0, 0, 1).unwrap();
        store.record_chunk(0, 1, 2).unwrap();
        store.set_done(0).unwrap();
        store.clear_chunks(0).unwrap();
        assert!(store.bitmap(0).unwrap().is_empty());
        assert_eq!(store.contiguous(0).unwrap(), 0);
        assert!(!store.has_chunk(0, 1).unwrap());
        let row = store.file_row(0).unwrap().expect("files 行必须保留");
        assert!(row.done);
        assert!(!row.verified);
        let _ = fs::remove_dir_all(&root);
    }

    /// 损坏 db 文件：垃圾字节 → open 阶段建表失败 = StoreError 上抛（禁静默重建——
    /// 恢复态三分判定归引擎层，store 不擅自清库），垃圾文件原样保留。
    #[test]
    fn corrupt_db_open_raises_store_error_no_silent_rebuild() {
        let root = temp_dir("corrupt");
        let dir = root.join("sess-garbage"); // 净化恒等串，落点可预知
        fs::create_dir_all(&dir).unwrap();
        let db = dir.join("recv.db");
        fs::write(&db, b"definitely not a sqlite database, just garbage bytes").unwrap();
        // 手工解构而非 unwrap_err：RecvStore 不派生 Debug（Connection 无Debug 面）
        let Err(err) = RecvStore::open(&root, "sess-garbage") else {
            panic!("corrupt db must fail open");
        };
        assert!(matches!(err, RecvError::StoreError(_)), "got {err:?}");
        assert!(
            fs::read(&db)
                .unwrap()
                .starts_with(b"definitely not a sqlite"),
            "垃圾文件必须原样保留（禁静默重建）"
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// 标志位生命周期 + file_row：verified 初值 false；set_done/set_verified 后行内
    /// 两位置位；越界 file_id = None（存储侧回声）；set_verified 幂等。
    #[test]
    fn flag_lifecycle_and_file_row() {
        let root = temp_dir("flags");
        let mut store = RecvStore::open(&root, "sess-flags").unwrap();
        store
            .init_files(&[hello_file(0, "a.bin", 3, &"0".repeat(64))], 1_048_576)
            .unwrap();
        assert!(!store.verified(0).unwrap());
        assert!(store.file_row(5).unwrap().is_none(), "越界 file_id = None");
        store.record_chunk(0, 0, 7).unwrap();
        store.set_done(0).unwrap();
        store.set_verified(0).unwrap();
        store.set_verified(0).unwrap(); // 幂等
        assert!(store.verified(0).unwrap());
        let row = store.file_row(0).unwrap().unwrap();
        assert_eq!(row.name, "a.bin");
        assert_eq!(row.size, 3);
        assert!(row.done && row.verified);
        let _ = fs::remove_dir_all(&root);
    }

    /// rfc3339_utc 同源副本防漂移锚（与 send state.rs 同向量：纪元/常规闰年/plan 锚定日）。
    #[test]
    fn rfc3339_known_vectors() {
        assert_eq!(rfc3339_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339_utc(1_709_164_800), "2024-02-29T00:00:00Z");
        assert_eq!(rfc3339_utc(1_790_380_800), "2026-09-26T00:00:00Z");
    }
}
