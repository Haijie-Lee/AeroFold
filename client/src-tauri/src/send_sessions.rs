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

use std::collections::HashMap;
use std::path::{Path, PathBuf};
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

// ---- 内核层（dir 参，pub(crate)：单测 tempdir 直调）----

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
pub(crate) fn upsert_from(dir: &Path, session_id: &str, file_paths: &[String]) {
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

/// clear 核：真终态（completed/显式 cancel）摘除条目；档中无此条目时不重写（幂等）。
pub(crate) fn clear_from(dir: &Path, session_id: &str) {
    let mut f = read_file(dir);
    if f.sessions.remove(session_id).is_some() {
        write_file(dir, &f);
    }
}

/// paths 核：跨重启取 file_paths；缺档/空 Vec 一律 None（空 Vec=无续传物理基础，
/// 与「无档」同语义——brief「无档不渲染」同口径）。
pub(crate) fn paths_from(dir: &Path, session_id: &str) -> Option<Vec<String>> {
    match read_file(dir).sessions.get(session_id) {
        Some(e) if !e.file_paths.is_empty() => Some(e.file_paths.clone()),
        _ => None,
    }
}

/// list 核：全部条目（含惰性 prune——有剔则重写档）按 updated_at 倒序返回。
pub(crate) fn list_from(dir: &Path) -> Vec<(String, i64)> {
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

// ---- 壳层（app 参）：目录解析失败静默回退空/不写，一行委托内核（settings.rs 判例）----

fn identity_dir(app: &tauri::AppHandle) -> Option<PathBuf> {
    crate::commands::resolve_identity_dir(app).ok()
}

/// upsert 壳：调用点（send_engine.rs start_send）不再判错——内部全容错。
pub(crate) fn upsert(app: &tauri::AppHandle, session_id: &str, file_paths: &[String]) {
    if let Some(dir) = identity_dir(app) {
        upsert_from(&dir, session_id, file_paths);
    }
}

/// clear 壳：send_engine 终态 Ok 臂 / send_cancel 成功臂消费（err 臂不调，见 plan §2 B）。
pub(crate) fn clear(app: &tauri::AppHandle, session_id: &str) {
    if let Some(dir) = identity_dir(app) {
        clear_from(&dir, session_id);
    }
}

/// paths 壳：send_session_paths 命令读面（恒 Ok，None 透传）。
pub(crate) fn paths(app: &tauri::AppHandle, session_id: &str) -> Option<Vec<String>> {
    identity_dir(app).and_then(|dir| paths_from(&dir, session_id))
}

/// list 壳：send_session_list 命令读面（恒 Ok，失败回退空表）。
pub(crate) fn list(app: &tauri::AppHandle) -> Vec<(String, i64)> {
    match identity_dir(app) {
        Some(dir) => list_from(&dir),
        None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
