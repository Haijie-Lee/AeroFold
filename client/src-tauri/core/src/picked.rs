//! GC-A7 移动副本生命周期（picked 副本域，零平台）。
//!
//! AN-06 定案：发送文件于移动侧先拷入 `picked/` 副本根（与身份档/治理缓存不同目录——
//! R-A2/F12 不相交），再走既有 fs 管道。副本生命周期三臂：
//! - 真终态（completed/显式 cancel）= 摘档时顺手清该会话副本（`send_sessions::clear_from` 收口）；
//! - abandoned/崩溃 = 副本**保留**（续传权威）；
//! - 启动孤儿清扫 = `picked/` 中不被任何会话档案引用的条目删除（壳启动点调）。
//!
//! GC-A7 红线：清扫只碰 picked 根下副本（`starts_with` 分量前缀匹配），**绝不**碰用户原件
//! （桌面 identity 直通臂的 file_paths 是原路径，必不入 picked 根→不删）。
//!
//! 本文件零 tauri / 零 Kotlin；不出现 SAF URI 协议字面量（core 侧该验证门恒 0 命中）。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// FNV-1a 64 的低 32 位 8 位 hex——uri 短哈希前缀（CTR-A2 `{uri-hash8}-{name}`）。
/// 选 FNV 而非 DefaultHasher：跨版本/跨平台**稳定**（DefaultHasher 哈希不承诺稳定，
/// 版本更新后同 uri 换名→旧副本全变孤儿），文件名用途必须永续可复算。
pub fn uri_hash8(uri: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in uri.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:08x}", h & 0xffff_ffff)
}

/// 展示名 → 文件名安全形：路径分隔/非法控制字符→`_`，首尾去空白与尾点（Windows 惯例），
/// 截 80 字符（char 边界），空→`file` 兜底。
pub fn sanitize_display_name(name: &str) -> String {
    let mapped: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "\\/:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = mapped.trim().trim_end_matches(['.', ' ']).to_string();
    let capped: String = trimmed.chars().take(80).collect();
    let out = capped.trim().trim_end_matches(['.', ' ']).to_string();
    if out.is_empty() {
        "file".to_string()
    } else {
        out
    }
}

/// CTR-A2 副本文件名形：`{uri-hash8}-{sanitized-display-name}`（flat，C1 定案）。
/// hash8 前缀防同名不同 uri 撞名；首部 hex 使 readdir 按 uri 聚簇（可读性副产）。
pub fn picked_file_name(uri: &str, display_name: &str) -> String {
    format!("{}-{}", uri_hash8(uri), sanitize_display_name(display_name))
}

/// 真终态清理核心：候选串中，位于 picked 根下、且不再被任何存活会话引用的文件删除。
/// - 候选=死会话的 file_paths（收窄面，不整目录扫）；
/// - referenced=存活会话引用并集——同副本被两会话引用（同 uri 两次入会话）时**保留**，
///   防 A 会话完成连删 B 会话的源（GC-A7「丢失→不可续传」属降级，能免则免）；
/// - picked 根外候选恒跳过（R-A2 红线：用户原件永不动）。
///
/// 返回删除数。
pub fn delete_unreferenced(
    picked_root: &Path,
    candidates: &[String],
    referenced: &HashSet<String>,
) -> usize {
    let mut removed = 0usize;
    for c in candidates {
        let p = Path::new(c);
        if !p.starts_with(picked_root) {
            continue;
        }
        if referenced.contains(c) {
            continue;
        }
        if std::fs::remove_file(p).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// 启动孤儿清扫：枚举 picked 根下全部文件，删除不被 referenced 引用者。
/// 仅启动点调（此时无运行中选件暂存态，孤儿=上一进程 abandoned 且已不在档案的残件；
/// 运行中禁用此全扫——用户已选未发送的暂存副本也会命中，真终态清理走
/// `delete_unreferenced` 的收窄候选面）。返回删除数。
pub fn sweep_unreferenced(picked_root: &Path, referenced: &HashSet<String>) -> usize {
    let Ok(rd) = std::fs::read_dir(picked_root) else {
        return 0;
    };
    let candidates: Vec<String> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path().to_string_lossy().into_owned())
        .collect();
    delete_unreferenced(picked_root, &candidates, referenced)
}

/// GC-A7 排布不变式：picked 根 = 身份档根（`{app_data_dir}/aerofold`）同级 `picked`。
/// 引擎终态臂只有 `dir_of()`（身份根），由父目录推 picked 根——生产与壳侧
/// `picked_root()`（app_data_dir/picked）同值；AEROFOLD_IDENTITY_DIR 测试覆写下指向
/// 覆写目录同级（temp 内，测试副本本来就在那儿→行为仍对）。
pub fn picked_root_from_identity_dir(identity_dir: &Path) -> PathBuf {
    identity_dir.parent().unwrap_or(identity_dir).join("picked")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    /// tempdir 判例同 send_sessions.rs（std temp_dir + 纳秒后缀，零新依赖）。
    /// 布局仿生产双子目录（base/aerofold + base/picked）——picked_root_from_identity_dir
    /// 的父目录推导挂同 base，禁用扁平 temp_dir 直测（父=全局 temp 会跨测试互踩）。
    fn temp_base(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "aerofold-picked-test-{tag}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(d.join("picked")).unwrap();
        d
    }

    /// ① hash8：8 位小写 hex、同 uri 稳定复算（跨版本永续——DefaultHasher 不可担此任）。
    /// 测试用合成 uri 形（本文件禁出现 SAF URI 字面量——core 零命中验证门）。
    #[test]
    fn hash8_stable_eight_hex() {
        let h = uri_hash8("media://external/123");
        assert_eq!(h.len(), 8, "hash8 = 8 位 hex");
        assert!(h.chars().all(|c| c.is_ascii_hexdigit()), "只含 hex 字符");
        assert_eq!(h, uri_hash8("media://external/123"), "同 uri 必须稳定复算");
        assert_ne!(h, uri_hash8("media://external/124"), "异 uri 应分离");
    }

    /// ② sanitize：非法字符→_、尾点/空白剥除、空→file 兜底、80 字符截断（char 边界）。
    #[test]
    fn sanitize_maps_illegal_and_bounds() {
        assert_eq!(
            sanitize_display_name("a/b\\c:d*e?f\"g<h>i|j"),
            "a_b_c_d_e_f_g_h_i_j"
        );
        assert_eq!(sanitize_display_name("photo.png...  "), "photo.png");
        assert_eq!(sanitize_display_name("   "), "file", "全空白→file 兜底");
        assert_eq!(sanitize_display_name(".."), "file", "全尾点→file 兜底");
        let long = "x".repeat(100);
        assert_eq!(sanitize_display_name(&long).len(), 80, "截 80 字符");
        let emoji = "文件".repeat(50); // 100 字符（多字节）→ 截 80
        assert_eq!(
            sanitize_display_name(&emoji).chars().count(),
            80,
            "char 边界截断（多字节不劈半）"
        );
    }

    /// ③ 命名形（CTR-A2）：`{hash8}-{sanitized}` flat；同名异 uri 不撞名。
    #[test]
    fn picked_name_form_and_collision_free() {
        let a = picked_file_name("uri-a", "photo.png");
        let b = picked_file_name("uri-b", "photo.png");
        assert!(a.ends_with("-photo.png"), "尾段= sanitized 展示名");
        assert!(a.starts_with(&uri_hash8("uri-a")), "首段= uri hash8");
        assert_ne!(a, b, "同名不同 uri 必须分离（hash 前缀的存续理由）");
    }

    /// ④ delete_unreferenced 三臂：根外恒跳过（GC-A7 红线）/ 引用中保留 / 无引用删。
    #[test]
    fn delete_unreferenced_three_arms() {
        let base = temp_base("delete");
        let picked = base.join("picked");
        let inside_keep = picked.join("keep.bin");
        let inside_drop = picked.join("drop.bin");
        let outside = base.join("original.bin");
        std::fs::write(&inside_keep, b"k").unwrap();
        std::fs::write(&inside_drop, b"d").unwrap();
        std::fs::write(&outside, b"o").unwrap();
        let referenced = HashSet::from([inside_keep.to_string_lossy().into_owned()]);
        let removed = delete_unreferenced(
            &picked,
            &[
                inside_keep.to_string_lossy().into_owned(),
                inside_drop.to_string_lossy().into_owned(),
                outside.to_string_lossy().into_owned(),
            ],
            &referenced,
        );
        assert_eq!(removed, 1, "只删根内无引用者一件");
        assert!(inside_keep.exists(), "引用中副本必须保留（两会话共享判例）");
        assert!(!inside_drop.exists(), "根内无引用副本必须删");
        assert!(outside.exists(), "根外原件恒不动（GC-A7 红线）");
        std::fs::remove_dir_all(&base).ok();
    }

    /// ⑤ sweep_unreferenced（启动孤儿清扫）：目录孤儿删、引用中留、缺目录 0 不 panic。
    #[test]
    fn sweep_removes_orphans_only() {
        let base = temp_base("sweep");
        let picked = base.join("picked");
        let orphan = picked.join("orphan.bin");
        let referenced_file = picked.join("live.bin");
        std::fs::write(&orphan, b"o").unwrap();
        std::fs::write(&referenced_file, b"l").unwrap();
        let referenced = HashSet::from([referenced_file.to_string_lossy().into_owned()]);
        assert_eq!(sweep_unreferenced(&picked, &referenced), 1, "删孤儿一件");
        assert!(!orphan.exists(), "孤儿必须删");
        assert!(referenced_file.exists(), "引用中必须留");
        let missing = base.join("no-such-dir");
        assert_eq!(
            sweep_unreferenced(&missing, &referenced),
            0,
            "缺目录 0 不 panic"
        );
        std::fs::remove_dir_all(&base).ok();
    }

    /// ⑥ picked_root 推导：身份档根同级 picked（生产 {app_data_dir}/aerofold ↔ picked 不变式）。
    #[test]
    fn picked_root_sibling_of_identity_dir() {
        let root = picked_root_from_identity_dir(Path::new("/data/app/aerofold"));
        assert_eq!(
            root,
            PathBuf::from("/data/app/picked"),
            "同级 picked（非子目录）"
        );
    }
}
