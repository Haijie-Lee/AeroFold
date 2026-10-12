//! 发送会话 file_paths 持久化（RB-02 C3）：sendStart 成功（在册后 spawn 前）把
//! file_paths 落 `{identity_dir}/send-sessions.json`，会话真终态（completed/显式
//! cancel）清除，**send-report err 不清**——失败保留为跨重启续传候选（brief 锁定
//! 裁定，本设计核心）。容错域 = settings 域（缺失/损坏一律静默回退空，禁阻断发送
//! 链；identity 的 Corrupt 显式域刻意不采——续传候选可丢，发送链不可断）。
//! 落盘：tmp+rename 原子写（settings.rs 判例同款）。
//! G4 红线：本文件含本机绝对路径——不出本机；日志只记 sid %.8s 与条数，路径本体
//! 禁入日志。
//! 壳-核分层（plan F12）：内核层 dir 参（单测 tempdir 直调）/ 壳层 app 参一行委托
//! （目录解析失败静默回退空/不写），判例 = settings.rs :59/:83。

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// 持久化文件名（dir = resolve_identity_dir 同目录——identity.json/env 注入通道免费复用）。
pub const SEND_SESSIONS_FILE: &str = "send-sessions.json";

/// 原子写的同目录临时文件名（rename 跨同目录才原子，settings.rs :22 判例）。
const SEND_SESSIONS_TMP: &str = "send-sessions.json.tmp";

/// prune 窗口：7 天（AbandonedRetention 同口径，server/internal/session/state.go:47）。
const PRUNE_SECS: i64 = 7 * 86400;

/// 档案形状（brief §① 逐字）：session_id → {file_paths, updated_at_unix}。
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct SendSessionsFile {
    sessions: HashMap<String, SendSessionEntry>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct SendSessionEntry {
    file_paths: Vec<String>,
    updated_at_unix: i64,
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// ---- 内核层（dir 参，pub：壳层跨 crate 一行委托 + 单测 tempdir 直调）----

/// 读核（恒成功）：缺失/损坏/空文件一律静默回退空档（容错域=settings 域，模块头理由）。
fn read_file(dir: &Path) -> SendSessionsFile {
    match std::fs::read_to_string(dir.join(SEND_SESSIONS_FILE)) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => SendSessionsFile::default(),
    }
}

/// 写核（tmp+rename 原子写）：写失败静默吞——续传候选丢档可接受（重新起跑即重建），
/// 禁因持久化失败阻断发送链；返回是否落盘成功（prune 重写面判定用）。
fn write_file(dir: &Path, f: &SendSessionsFile) -> bool {
    let Ok(text) = serde_json::to_string_pretty(f) else {
        return false;
    };
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let tmp = dir.join(SEND_SESSIONS_TMP);
    if std::fs::write(&tmp, text).is_err() {
        return false;
    }
    std::fs::rename(&tmp, dir.join(SEND_SESSIONS_FILE)).is_ok()
}

/// upsert 核：session_id → file_paths 落档（sendStart 在册后 spawn 前调用点，plan F3）。
pub fn upsert_from(dir: &Path, session_id: &str, file_paths: &[String]) {
    let mut f = read_file(dir);
    f.sessions.insert(
        session_id.to_string(),
        SendSessionEntry {
            file_paths: file_paths.to_vec(),
            updated_at_unix: now_unix(),
        },
    );
    if write_file(dir, &f) {
        // G4：只记 sid %.8s 与条数，路径本体/档案路径禁入日志
        eprintln!(
            "send_sessions: upsert {}…: {} file(s)",
            session_id.chars().take(8).collect::<String>(),
            file_paths.len()
        );
    }
}

/// 全档引用并集（GC-A7 启动孤儿清扫的 referenced 面）：所有存活会话 file_paths 并集。
/// 缺档/空档 = 空集。壳启动清扫点消费。
pub fn referenced_paths(dir: &Path) -> HashSet<String> {
    read_file(dir)
        .sessions
        .values()
        .flat_map(|e| e.file_paths.iter().cloned())
        .collect()
}

/// clear 核：真终态（completed/显式 cancel）摘除条目 + GC-A7 副本清理；档中无此条目时
/// 不重写（幂等）。摘档后该会话 picked 副本中「不被存活会话引用」者删除（picked 根外
/// 候选恒跳过——桌面原件路径不入 picked 根→永不动，GC-A7 红线；同副本被两会话引用时
/// 保留防误删他会话源）；abandoned/崩溃不走本函数→副本保留（续传权威）。
/// G4：禁 log 路径。返回副本删除数（测试观测面，壳侧无视）。
pub fn clear_from(dir: &Path, session_id: &str) -> usize {
    let mut f = read_file(dir);
    let Some(removed) = f.sessions.remove(session_id) else {
        return 0;
    };
    write_file(dir, &f);
    // T1-T2 审查 MEDIUM-1 修：删除决策以**落盘后重读**的档为准（read-modify-write
    // 窗内他线程 upsert 的新引用不得被内存旧快照漏判——防共享副本误删）
    let referenced = referenced_paths(dir);
    crate::picked::delete_unreferenced(
        &crate::picked::picked_root_from_identity_dir(dir),
        &removed.file_paths,
        &referenced,
    )
}

/// paths 核：跨重启取 file_paths；缺档/空 Vec 一律 None（空 Vec=无续传物理基础，
/// 与「无档」同语义——brief「无档不渲染」同口径）。
pub fn paths_from(dir: &Path, session_id: &str) -> Option<Vec<String>> {
    match read_file(dir).sessions.get(session_id) {
        Some(e) if !e.file_paths.is_empty() => Some(e.file_paths.clone()),
        _ => None,
    }
}

/// list 核：全部条目（含惰性 prune——有剔则重写档）按 updated_at 倒序返回。
pub fn list_from(dir: &Path) -> Vec<(String, i64)> {
    let mut f = read_file(dir);
    let before = f.sessions.len();
    // prune 窗：updated_at < now-7*86400 剔除（AbandonedRetention 同口径）；写路径
    // 每次全量重读，读路径顺手惰性清理——brief §①「惰性清理」单点收口在 list
    let cutoff = now_unix() - PRUNE_SECS;
    f.sessions.retain(|_, e| e.updated_at_unix >= cutoff);
    if f.sessions.len() != before {
        write_file(dir, &f);
    }
    let mut out: Vec<(String, i64)> = f
        .sessions
        .into_iter()
        .map(|(k, e)| (k, e.updated_at_unix))
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    // PathBuf 仅测试消费（temp_dir 返回面）——identity_dir 留壳后主体不再引用
    //（T3「RestError 移入 tests mod」判例）
    use std::path::PathBuf;

    /// tempdir 判例照抄 settings.rs :118-128（std temp_dir + 纳秒后缀，零新依赖）。
    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "aerofold-send-sessions-test-{tag}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// ① roundtrip：upsert_from → paths_from 原样回读（两路径逐字一致）。
    #[test]
    fn roundtrip_upsert_then_paths() {
        let dir = temp_dir("roundtrip");
        let paths = vec!["C:\\a\\x.bin".to_string(), "C:\\a\\y.bin".to_string()];
        upsert_from(&dir, "sess-1", &paths);
        assert_eq!(
            paths_from(&dir, "sess-1"),
            Some(paths),
            "upsert 后必须原样回读"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// ② 损坏容错：乱 JSON → paths_from=None 且不 panic（禁阻断发送链，模块头理由）。
    #[test]
    fn corrupt_json_paths_none_no_panic() {
        let dir = temp_dir("corrupt");
        std::fs::write(dir.join(SEND_SESSIONS_FILE), "{{{not json").unwrap();
        assert_eq!(
            paths_from(&dir, "sess-1"),
            None,
            "损坏档 → None（静默回退空）"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// ③ clear：clear_from 后再读 = None（真终态清除语义）。
    #[test]
    fn clear_then_read_none() {
        let dir = temp_dir("clear");
        upsert_from(&dir, "sess-1", &["C:\\a.bin".to_string()]);
        assert!(paths_from(&dir, "sess-1").is_some(), "clear 前在档");
        clear_from(&dir, "sess-1");
        assert_eq!(paths_from(&dir, "sess-1"), None, "clear 后必须读空");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// ④ prune：8 天旧条目 → list_from 空且文件被重写（惰性清理落档，非只在内存剔）。
    #[test]
    fn prune_eight_day_old_entry() {
        let dir = temp_dir("prune");
        let mut f = SendSessionsFile::default();
        f.sessions.insert(
            "sid-old".to_string(),
            SendSessionEntry {
                file_paths: vec!["C:\\old.bin".to_string()],
                updated_at_unix: now_unix() - 8 * 86400,
            },
        );
        assert!(write_file(&dir, &f), "构造旧条目落档");
        assert!(
            list_from(&dir).is_empty(),
            "超 7 天 prune 窗的条目不得出 list"
        );
        assert!(
            read_file(&dir).sessions.is_empty(),
            "prune 有剔必须重写档（惰性清理落盘）"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// ⑤ 空 Vec 边界：空 file_paths upsert → paths_from=None（与「无档」同语义）。
    #[test]
    fn empty_file_paths_reads_none() {
        let dir = temp_dir("empty");
        upsert_from(&dir, "sess-1", &[]);
        assert_eq!(
            paths_from(&dir, "sess-1"),
            None,
            "空 Vec 视为 None（无续传物理基础）"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// ⑥ GC-A7 真终态收口：clear_from = 摘档 + 该会话 picked 副本清理。双会话共享副本
    /// 保留（A 终止不得连删 B 的源）、根外原件恒不动、无共享者删净（GC-A7 三臂全表）。
    /// 布局仿生产双子目录（base/aerofold + base/picked）——picked 根由身份根父推导。
    #[test]
    fn clear_from_purges_copies_keeps_shared_and_originals() {
        let base = temp_dir("gc7-clear");
        let dir = base.join("aerofold");
        let picked = base.join("picked");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&picked).unwrap();
        let a = picked.join("a.bin");
        let b = picked.join("b.bin");
        let original = base.join("original.bin");
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(&b, b"b").unwrap();
        std::fs::write(&original, b"o").unwrap();
        let a_s = a.to_string_lossy().into_owned();
        let b_s = b.to_string_lossy().into_owned();
        let o_s = original.to_string_lossy().into_owned();
        upsert_from(&dir, "sess-1", &[a_s.clone(), o_s.clone()]);
        upsert_from(&dir, "sess-2", &[a_s.clone(), b_s.clone()]);
        let removed = clear_from(&dir, "sess-1");
        assert_eq!(removed, 0, "a 被 sess-2 共享→留；o 根外→不删（红线）");
        assert!(a.exists(), "共享副本必须留（防连删他会话源）");
        assert!(original.exists(), "根外原件恒不动（GC-A7 红线）");
        let removed = clear_from(&dir, "sess-2");
        assert_eq!(removed, 2, "无共享后 a+b 副本删净");
        assert!(
            !a.exists() && !b.exists(),
            "sess-2 副本必须删（真终态清理）"
        );
        assert!(original.exists(), "原件二轮仍不动");
        std::fs::remove_dir_all(&base).ok();
    }

    /// ⑦ GC-A7 abandoned 判例：err 臂不 clear（send-engine 语义）→ 副本自然保留；
    /// referenced_paths 并集给启动清扫当 referenced 面。
    #[test]
    fn abandoned_keeps_copies_via_referenced_paths() {
        let base = temp_dir("gc7-abandoned");
        let dir = base.join("aerofold");
        let picked = base.join("picked");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&picked).unwrap();
        let a = picked.join("a.bin");
        std::fs::write(&a, b"a").unwrap();
        let a_s = a.to_string_lossy().into_owned();
        upsert_from(&dir, "sess-1", std::slice::from_ref(&a_s));
        upsert_from(&dir, "sess-2", std::slice::from_ref(&a_s));
        // 不 clear（abandoned/崩溃臂）→ referenced 集含 a → 启动清扫留
        let referenced = referenced_paths(&dir);
        assert!(referenced.contains(&a_s), "存活会话引用并集必须含副本");
        crate::picked::sweep_unreferenced(&picked, &referenced);
        assert!(a.exists(), "被引用副本清扫必须留（abandoned=续传权威）");
        std::fs::remove_dir_all(&base).ok();
    }
}
