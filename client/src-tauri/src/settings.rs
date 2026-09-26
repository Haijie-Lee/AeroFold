//! 设置持久化（U-C-04 T1，C-1）：settings.json = 严格直连开关等用户偏好单一源。
//! 容错语义（与 identity.json 的三分支**刻意不同**）：缺失/损坏一律静默回退
//! Default——理由：设置是用户偏好而非事实态，读不出时取安全默认（strict_direct
//! =false=中继兜底可用）零身份/数据损失，且禁因读配置失败阻断发送链（SendBridge
//! 每次触发都读）；identity 静默重建会换 device_id（对端视角换机、白名单失联），
//! 那边必须显式报错——两侧语义不可互串。
//! 落盘（C-1 逐字）：`{strict_direct: bool}`；tmp+rename 原子写（防半写态）。

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 设置文件名（dir = app_data_dir 根，C-1 逐字；与 identity.json 的 aerofold
/// 子目录不同层——设置是壳级偏好，不随身份目录 env 注入通道走）。
pub const SETTINGS_FILE: &str = "settings.json";

/// 原子写的同目录临时文件名：rename 跨同目录才原子（不同盘符 rename 会退化复制）。
const SETTINGS_TMP: &str = "settings.json.tmp";

/// 用户设置（C-1 逐字形态）。serde 键名默认 snake_case = JSON `strict_direct`。
/// Default 派生即安全默认：bool 默认 false = 非严格（GC-A：默认路径必须走既有
/// relay 链，安全侧兜底可用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Settings {
    /// 严格直连（FR-8.8/FR-10.9）：true=发送端禁中继兜底，直连失败明确报错；
    /// 文件缺该字段时按 Default 补 false（部分损坏也算「读不出」）。
    #[serde(default)]
    pub strict_direct: bool,
}

/// serde_json 错误折进 io 域（写路径唯一错误面；全 bool 字段实际不可达，防御面）。
fn serde_to_io(e: serde_json::Error) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, e)
}

/// 读核（恒成功）：缺失=Default；JSON 损坏/字段缺失=Default（静默重建，模块头理由）。
/// 读失败（权限等）同回退——设置读取禁产生错误分支阻断调用方。
pub fn load_from(dir: &Path) -> Settings {
    match fs::read_to_string(dir.join(SETTINGS_FILE)) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => Settings::default(),
    }
}

/// 写核（tmp+rename 原子写）：同目录 tmp 全量写 → rename 替换（Windows std rename
/// = MOVEFILE_REPLACE_EXISTING，覆盖已存在目标）；半写态只会出现在 tmp 上，
/// settings.json 恒完整。残留 tmp 仅进程崩溃窗口可见，下次 save 同路径覆盖收口。
pub fn save_to(dir: &Path, s: &Settings) -> Result<(), std::io::Error> {
    fs::create_dir_all(dir)?;
    let tmp = dir.join(SETTINGS_TMP);
    fs::write(&tmp, serde_json::to_string_pretty(s).map_err(serde_to_io)?)?;
    fs::rename(&tmp, dir.join(SETTINGS_FILE))
}

/// dir 解析（壳层专用）：app_data_dir 根（C-1 逐字）。错误折进 io 域统一返回面。
fn settings_dir(app: &tauri::AppHandle) -> Result<PathBuf, std::io::Error> {
    use tauri::Manager;
    app.path().app_data_dir().map_err(std::io::Error::other)
}

/// 读壳（C-1）：恒成功——dir 解析失败也回退 Default（读配置失败不阻断发送链）。
pub fn load(app: &tauri::AppHandle) -> Settings {
    match settings_dir(app) {
        Ok(dir) => load_from(&dir),
        Err(_) => Settings::default(),
    }
}

/// 写壳（C-1）：失败上抛（写失败 = 磁盘/权限问题，调用方必须能让前端感知没存上）。
pub fn save(app: &tauri::AppHandle, s: &Settings) -> Result<(), std::io::Error> {
    save_to(&settings_dir(app)?, s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "aerofold-settings-test-{tag}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// ① round-trip：true/false 各写读一致；落盘键名 = strict_direct（C-1 逐字）。
    #[test]
    fn round_trip_persists_strict_direct() {
        let dir = temp_dir("roundtrip");
        save_to(
            &dir,
            &Settings {
                strict_direct: true,
            },
        )
        .unwrap();
        let raw = fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap();
        assert!(
            raw.contains("\"strict_direct\": true"),
            "落盘键名必须逐字 strict_direct：{raw}"
        );
        assert!(load_from(&dir).strict_direct, "true 可回读");
        save_to(
            &dir,
            &Settings {
                strict_direct: false,
            },
        )
        .unwrap();
        assert!(!load_from(&dir).strict_direct, "false 覆写可回读");
        fs::remove_dir_all(&dir).ok();
    }

    /// ② 原子写收口：save 后 settings.json 在档且无 .tmp 残留（tmp 只存在于
    /// 崩溃窗口，正常路径必须 rename 走净——半写态永不落在正式文件名上）。
    #[test]
    fn atomic_write_leaves_no_tmp_leftover() {
        let dir = temp_dir("atomic");
        save_to(
            &dir,
            &Settings {
                strict_direct: true,
            },
        )
        .unwrap();
        assert!(dir.join(SETTINGS_FILE).is_file(), "正式文件在档");
        assert!(
            !dir.join(SETTINGS_TMP).exists(),
            "tmp 必须已被 rename 消费，禁残留"
        );
        fs::remove_dir_all(&dir).ok();
    }

    /// ③ 损坏容错：乱字节/空文件/部分字段 {} 均静默回退 Default——与 identity
    /// 的 Corrupt 显式报错刻意分域（模块头理由：偏好可重建，身份不可换主）。
    #[test]
    fn corrupt_file_falls_back_to_default() {
        let dir = temp_dir("corrupt");
        fs::write(dir.join(SETTINGS_FILE), "{{{not json").unwrap();
        assert_eq!(load_from(&dir), Settings::default(), "乱 JSON → Default");
        fs::write(dir.join(SETTINGS_FILE), "").unwrap();
        assert_eq!(load_from(&dir), Settings::default(), "空文件 → Default");
        fs::write(dir.join(SETTINGS_FILE), "{}").unwrap();
        assert!(
            !load_from(&dir).strict_direct,
            "缺 strict_direct 字段 → serde(default) 补 false"
        );
        fs::remove_dir_all(&dir).ok();
    }

    /// ④ 默认值：缺失文件 → Default 且 strict_direct=false（GC-A 安全侧：默认
    /// 路径恒走 relay 兜底，新装用户零配置即用）。
    #[test]
    fn missing_file_defaults_to_false() {
        let dir = temp_dir("missing");
        let s = load_from(&dir);
        assert_eq!(s, Settings::default());
        assert!(!s.strict_direct, "默认必须 false=非严格");
        assert!(
            !dir.join(SETTINGS_FILE).exists(),
            "读禁产生文件（惰性落盘）"
        );
        fs::remove_dir_all(&dir).ok();
    }
}
