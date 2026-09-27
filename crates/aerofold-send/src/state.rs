//! state.json 发送端会话态（契约 C-10 逐字段）。
//!
//! 时间戳口径（钉死，plan T4 二选一裁定）：**手写 civil-date 换算产出 RFC 3339 UTC
//! 秒级字符串**。取此支的原因 = 判据「零新 dep + 可解析回读」双满足——C-10 JSON 逐字段
//! 钉 RFC 3339 字符串形态（整数形态会破坏契约页逐字段一致性），且禁引 chrono/time 新
//! 依赖，故由 `std::time` 转 unix 秒后本地换算（Howard Hinnant civil_from_days 算法，
//! 闰年/世纪规则内建，见 [`rfc3339_utc`]）。格式恒 `YYYY-MM-DDTHH:MM:SSZ`，可确定性解析回读。

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::SendError;
use crate::manifest::FileEntry;

/// state.json 版本（C-10：`v` 必须恰为 1，否则 StateCorrupt）。
const STATE_VERSION: u8 = 1;

/// 单文件会话态（C-10 files[] 逐字段；字段声明序 = JSON 键序）。
/// `blake3` 为 64 字符小写 hex（与线上 HELLO 同构）；`acked` = 已写穿透确认的 chunk_index 集。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileState {
    pub file_id: u8,
    pub name: String,
    pub size: u64,
    pub blake3: String,
    pub source_size: u64,
    pub source_mtime_ms: u64,
    pub acked: Vec<u32>,
    pub done: bool,
}

impl FileState {
    /// 由清单条目派生初始文件态（acked 空/done false——T6 会话层组装恢复快照的入口）。
    /// source_size 与 size 同源（建清单时对同一元数据快照，C-10 示例两值相等）。
    pub fn from_entry(e: &FileEntry) -> Self {
        FileState {
            file_id: e.file_id,
            name: e.name.clone(),
            size: e.size,
            blake3: hex_lower(&e.blake3),
            source_size: e.size,
            source_mtime_ms: e.source_mtime_ms,
            acked: Vec::new(),
            done: false,
        }
    }
}

/// 会话态（C-10 JSON 逐字段；`v` 为版本哑字段恒 1，经 [`SessionState::new`] 置定不入公共面）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionState {
    v: u8,
    pub session_id: String,
    pub chunk_size: u32,
    pub files: Vec<FileState>,
    pub created_at: String,
    pub updated_at: String,
}

impl SessionState {
    /// 新会话态：created_at/updated_at 同置当下（RFC 3339 UTC 秒级，见模块 doc 口径钉死）。
    pub fn new(session_id: impl Into<String>, chunk_size: u32, files: Vec<FileState>) -> Self {
        let now = rfc3339_utc(unix_now_secs());
        SessionState {
            v: STATE_VERSION,
            session_id: session_id.into(),
            chunk_size,
            files,
            created_at: now.clone(),
            updated_at: now,
        }
    }

    /// 载入会话态（plan T4 逐字签名）。
    /// 不存在 = `Ok(None)`（全新会话）；JSON 解析失败 / `v≠1` = `StateCorrupt`（C-10 禁静默丢弃）。
    pub fn load(path: &Path) -> Result<Option<SessionState>, SendError> {
        // 以 NotFound 错误码判存在性而非先 exists()：消除「检查后文件消失」的 TOCTOU 窗口
        let raw = match fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let st: SessionState = serde_json::from_str(&raw)
            .map_err(|_| SendError::StateCorrupt("state.json: JSON parse failed"))?;
        if st.v != STATE_VERSION {
            return Err(SendError::StateCorrupt("state.json: unsupported version"));
        }
        Ok(Some(st))
    }

    /// 原子写（C-10）：先刷新 `updated_at`（C-10 生命周期字段——`created_at` 钉首建时刻，
    /// `updated_at` 随每次落盘推进；终审 Fix-5 以 `&mut self` 落地，防死字段恒等
    /// `created_at`），后 `<name>.tmp` 写闭（句柄 drop）再 rename 覆盖；rename 在同目录保证
    /// 原子性（Windows/NTFS 与 POSIX 同语义面——std::fs::rename 走 MOVEFILE_REPLACE_EXISTING）。
    pub fn store_atomic(&mut self, path: &Path) -> Result<(), SendError> {
        self.updated_at = rfc3339_utc(unix_now_secs());
        let json = serde_json::to_string(self)
            .map_err(|e| SendError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))?;
        let tmp = tmp_sibling(path)?;
        let written: std::io::Result<()> = (|| {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(json.as_bytes())
        })();
        if let Err(e) = written {
            // 写失败不留半截 tmp（best-effort 清理；失败静默——主错优先上报）
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        fs::rename(&tmp, path)?;
        Ok(())
    }

    /// 与本次 manifest 比对（C-10：chunk_size + files 逐字段三元组）。
    /// `session_id` 不在本方法核——清单（FileEntry）不承载 session_id，由 T6 会话层先行比对。
    pub fn matches_manifest(&self, manifest: &[FileEntry], chunk_size: u32) -> bool {
        self.chunk_size == chunk_size
            && self.files.len() == manifest.len()
            && self.files.iter().zip(manifest).all(|(st, e)| {
                st.file_id == e.file_id
                    && st.name == e.name
                    && st.size == e.size
                    && st.blake3 == hex_lower(&e.blake3)
            })
    }
}

/// `<path>.tmp` 同目录兄弟路径（C-10 的 `state.json.tmp`）。
fn tmp_sibling(path: &Path) -> Result<PathBuf, SendError> {
    let name = path.file_name().ok_or_else(|| {
        SendError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "state path has no file name",
        ))
    })?;
    let mut n = name.to_os_string();
    n.push(".tmp");
    Ok(path.with_file_name(n))
}

/// 字节 → 小写 hex（GC12 禁 hex crate；镜像 wire 侧 decode_hex 的手写模式，反向编码）。
/// crate 内公共（T6/T7 组装 HELLO 的 blake3 字段同用此编码器，防散落实现漂移）。
pub(crate) fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0f) as usize] as char);
    }
    s
}

/// 当前 unix 秒（时钟早于纪元的异常环境防御性归零，不 panic）。
fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// unix 秒 → RFC 3339 UTC 秒级字符串 `YYYY-MM-DDTHH:MM:SSZ`（口径见模块 doc）。
/// 日期换算 = Howard Hinnant civil_from_days（《chrono 之外的手写历法》标准算法，
/// 闰年/400 年世纪规则内建；u64 秒域下 z ≥ 0，除法截断安全）。
fn rfc3339_utc(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let secs_of_day = unix_secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    let h = secs_of_day / 3_600;
    let mi = (secs_of_day % 3_600) / 60;
    let s = secs_of_day % 60;
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

/// 自 1970-01-01 起的天数 → (年, 月, 日)（Howard Hinnant chrono 公历算法逐字移植）。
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

    fn entry(id: u8, name: &str, size: u64, hash_byte: u8) -> FileEntry {
        FileEntry {
            file_id: id,
            name: name.to_string(),
            size,
            blake3: [hash_byte; 32],
            source: PathBuf::from(format!("/data/{name}")),
            source_mtime_ms: 1_724_700_000_000,
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("afsend-t4-state-{}-{}", std::process::id(), tag));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// rfc3339_utc 已知向量（表驱动具名）：纪元 / 闰日 ×2 / 日界 / 当年锚点。
    #[test]
    fn rfc3339_known_vectors() {
        let cases: Vec<(u64, &str)> = vec![
            (0, "1970-01-01T00:00:00Z"),
            (86_399, "1970-01-01T23:59:59Z"),
            (86_400, "1970-01-02T00:00:00Z"),
            (951_782_400, "2000-02-29T00:00:00Z"), // 400 年世纪闰
            (1_709_164_800, "2024-02-29T00:00:00Z"), // 常规闰年
            (1_790_380_800, "2026-09-26T00:00:00Z"), // plan 锚定日
        ];
        for (secs, want) in cases {
            assert_eq!(rfc3339_utc(secs), want, "unix secs = {secs}");
        }
    }

    /// hex_lower 已知向量：全 0 / 全 0xab / 空串。
    #[test]
    fn hex_lower_known_vectors() {
        assert_eq!(hex_lower(&[0u8; 4]), "00000000");
        assert_eq!(hex_lower(&[0xab; 2]), "abab");
        assert_eq!(hex_lower(&[]), "");
    }

    /// round-trip：store 前不存在 = Ok(None)（C-10 全新会话语义）；store → load 逐字段相等；
    /// tmp 落地后被 rename 清场；JSON 文本含 "v":1 且时间戳为 Z 结尾 RFC 3339 形态；
    /// updated_at ≥ created_at（终审 Fix-5：store_atomic 刷新 updated_at——同秒内相等亦
    /// 满足 ≥；定宽 RFC 3339 形态下字典序 = 时间序，字符串比较即时间比较）。
    #[test]
    fn state_round_trip_store_load() {
        let dir = temp_dir("round-trip");
        let path = dir.join("state.json");
        assert_eq!(SessionState::load(&path).unwrap(), None);

        let manifest = [entry(0, "a.bin", 3, 0x07), entry(1, "b.bin", 9, 0x42)];
        let files: Vec<FileState> = manifest.iter().map(FileState::from_entry).collect();
        let mut st = SessionState::new("sess-abcdef12", 8_388_608, files);
        st.files[0].acked = vec![0, 1];

        st.store_atomic(&path).unwrap();
        assert!(
            !dir.join("state.json.tmp").exists(),
            "tmp must be renamed away"
        );
        let loaded = SessionState::load(&path)
            .unwrap()
            .expect("state must exist");
        assert_eq!(loaded, st);

        // C-10 文本形态锁：v 恰 1、时间戳 RFC 3339 UTC 秒级（Z 结尾、秒精度）
        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.contains("\"v\":1"), "raw = {raw}");
        assert!(loaded.created_at.ends_with('Z') && loaded.created_at.len() == 20);
        assert!(
            loaded.updated_at >= loaded.created_at,
            "updated_at must advance with store (got created={}, updated={})",
            loaded.created_at,
            loaded.updated_at
        );
        assert!(loaded.files[0].blake3.len() == 64);
        let _ = fs::remove_dir_all(&dir);
    }

    /// updated_at 随每次 store_atomic 推进（终审 Fix-5）：把 created_at 人为拨回过去
    /// （模拟首建在前的恢复会话），再 store → 落盘态 updated_at ≥ created_at 严格成立。
    #[test]
    fn store_atomic_refreshes_updated_at() {
        let dir = temp_dir("refresh");
        let path = dir.join("state.json");
        let files = vec![FileState::from_entry(&entry(0, "a.bin", 1, 1))];
        let mut st = SessionState::new("sess-refresh", 8_388_608, files);
        // 人为把两戳拨回过去（合法 RFC 3339 形态），store 后 updated_at 必须跳回当下
        st.created_at = "2020-01-01T00:00:00Z".to_string();
        st.updated_at = st.created_at.clone();
        st.files[0].acked.push(0);
        st.store_atomic(&path).unwrap();
        let loaded = SessionState::load(&path).unwrap().unwrap();
        assert_eq!(loaded.created_at, "2020-01-01T00:00:00Z");
        assert!(
            loaded.updated_at > loaded.created_at,
            "store must refresh updated_at (got {})",
            loaded.updated_at
        );
        // 现墙钟锚点：刷新值不得早于 plan 锚定日
        assert!(loaded.updated_at.as_str() >= "2026-09-26T00:00:00Z");
        let _ = fs::remove_dir_all(&dir);
    }

    /// 损坏拒（C-10 禁静默丢弃）：非 JSON 文本 → StateCorrupt。
    #[test]
    fn state_rejects_corrupt_json() {
        let dir = temp_dir("corrupt");
        let path = dir.join("state.json");
        fs::write(&path, b"{not json at all").unwrap();
        assert!(matches!(
            SessionState::load(&path),
            Err(SendError::StateCorrupt(_))
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    /// 版本不符拒：v=2 → StateCorrupt（C-10：v 必须恰为 1）。
    #[test]
    fn state_rejects_wrong_version() {
        let dir = temp_dir("wrong-version");
        let path = dir.join("state.json");
        let files = vec![FileState::from_entry(&entry(0, "a.bin", 1, 1))];
        let st = SessionState::new("s", 8_388_608, files);
        fs::write(
            &path,
            serde_json::to_string(&st)
                .unwrap()
                .replace("\"v\":1", "\"v\":2"),
        )
        .unwrap();
        assert!(matches!(
            SessionState::load(&path),
            Err(SendError::StateCorrupt(_))
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    /// matches_manifest 正负（表驱动）：三元组逐字段比对——任一错位即 false，全对才 true。
    #[test]
    fn matches_manifest_positive_and_negative() {
        let manifest = vec![entry(0, "a.bin", 3, 0x07), entry(1, "b.bin", 9, 0x42)];
        let files: Vec<FileState> = manifest.iter().map(FileState::from_entry).collect();
        let st = SessionState::new("sess-abcdef12", 8_388_608, files);

        assert!(st.matches_manifest(&manifest, 8_388_608), "identical");

        let mut m = manifest.clone();
        m[1].name = "renamed.bin".into();
        assert!(!st.matches_manifest(&m, 8_388_608), "name mismatch");

        let mut m = manifest.clone();
        m[0].size = 4;
        assert!(!st.matches_manifest(&m, 8_388_608), "size mismatch");

        let mut m = manifest.clone();
        m[1].blake3 = [0xff; 32];
        assert!(!st.matches_manifest(&m, 8_388_608), "blake3 mismatch");

        let mut m = manifest.clone();
        m[0].file_id = 5;
        assert!(!st.matches_manifest(&m, 8_388_608), "file_id mismatch");

        let m = vec![manifest[0].clone()];
        assert!(!st.matches_manifest(&m, 8_388_608), "length mismatch");

        assert!(
            !st.matches_manifest(&manifest, 1_048_576),
            "chunk_size mismatch"
        );
    }
}
