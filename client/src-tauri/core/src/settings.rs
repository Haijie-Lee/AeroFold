//! 设置持久化（U-C-04 T1，C-1）：settings.json = 严格直连开关等用户偏好单一源。
//! 容错语义（与 identity.json 的三分支**刻意不同**）：缺失/损坏一律静默回退
//! Default——理由：设置是用户偏好而非事实态，读不出时取安全默认（strict_direct
//! =false=中继兜底可用）零身份/数据损失，且禁因读配置失败阻断发送链（SendBridge
//! 每次触发都读）；identity 静默重建会换 device_id（对端视角换机、白名单失联），
//! 那边必须显式报错——两侧语义不可互串。
//! 落盘：`{strict_direct, prefer_direct, recv_dir, key_ttl_minutes, autostart, auto_resume}`；tmp+rename 原子写（防半写态）。
//! 写路径（U-R-03 T4/F5）恒走 load-modify-save（[`update_with`] 单源）：先读现文件再
//! 覆写传入字段——全量覆写会抹掉未传入字段（实害形态：翻 strict_direct 开关把 recv_dir
//! 写回 None）。

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// 设置文件名（dir = app_data_dir 根，C-1 逐字；与 identity.json 的 aerofold
/// 子目录不同层——设置是壳级偏好，不随身份目录 env 注入通道走）。
pub const SETTINGS_FILE: &str = "settings.json";

/// 原子写的同目录临时文件名：rename 跨同目录才原子（不同盘符 rename 会退化复制）。
const SETTINGS_TMP: &str = "settings.json.tmp";

/// 用户设置（C-1 逐字形态）。serde 键名默认 snake_case = JSON `strict_direct`。
/// Default 改手写 impl（RB-02 F7）：auto_resume 默认 true 而 bool 派生默认 false
/// ——derive(Default) 与手写 impl 冲突，故摘 derive 逐字段手写；其余字段值 =
/// 原 derive 语义原值（strict_direct=false=非严格，GC-A：默认路径必须走既有
/// relay 链，安全侧兜底可用）。
/// 去 Copy derive（U-R-03 T4/F10：String 字段面——Copy 语义会让 `s2 = s1` 后仍用
/// `s1` 的旧代码静默通过，双 Option 落地后全量克隆必须显式可见）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// 严格直连（FR-8.8/FR-10.9）：true=发送端禁中继兜底，直连失败明确报错；
    /// 文件缺该字段时按 Default 补 false（部分损坏也算「读不出」）。
    #[serde(default)]
    pub strict_direct: bool,
    /// 机会式直连（局域网直传优化批 T3/C2）：true=非严格档先试局域网直连、失败回中继
    ///（F 回退，T4 接线）；false=纯中继。**缺字段→true**（Ruling-5 默认能走就走）——
    /// serde 必须用 default-fn 形态：`#[serde(default)]` 对 bool 缺字段补 false，字面
    /// 执行陷阱（上方 strict_direct 的形态**不可效仿**）。消费侧优先级（C2 表）：
    /// strict_direct=true 时本字段不参与解析（FR-8.8 仅直连语义胜出，GC1）。
    #[serde(default = "default_prefer_direct")]
    pub prefer_direct: bool,
    /// 接收目录（U-R-03 T4/C-5，FR-5.3）：None=默认 `%USERPROFILE%\Downloads\AeroFold`；
    /// 生效值经优先级链解析 **env AEROFOLD_RECV_DIR > 本字段 > 默认**（钉序在
    /// recv_answer.rs recv_root_from，env 仍最高=单测/live 注入通道）。
    #[serde(default)]
    pub recv_dir: Option<String>,
    /// 临时密钥 TTL 分钟档（U-R-03 T4/C-5，FR-3.6）：None=默认 10 分钟
    /// （keyring DEFAULT_TTL_TARGET 600s）；server create 校验面 60–3600s → 分钟域
    /// 恰 [1,60]（set_key_ttl 命令侧钳制，本字段只存档）。
    #[serde(default)]
    pub key_ttl_minutes: Option<u32>,
    /// 开机自启（U-P-03 T1）：None=未开启（Default）；**UI 态镜像，真源=OS 自启
    /// 注册项**（tauri-plugin-autostart）——本字段只供设置屏回读，翻转唯一通道=
    /// toggle_autostart 命令（OS 注册项成功后才落镜像；注册失败整令上抛不落档）。
    #[serde(default)]
    pub autostart: Option<bool>,
    /// 自动续传（RB-02 C/FR-6.15）：true=断链重连后收发双侧自动扫未完成会话续传；
    /// **默认 true=SRS :293 逐字「默认开启」**（GC-A 安全默认判例此处让位 spec
    /// 明文凭据，plan §5 裁定登记）；关闭路径=SettingsScreen 一键。旧档缺字段
    /// 经 serde default fn 补 true（零迁移）。
    #[serde(default = "default_auto_resume")]
    pub auto_resume: bool,
}

/// auto_resume 的 serde 缺字段默认（FR-6.15「默认开启」逐字单源；Default impl
/// 同消费此值——两处禁各写一份字面量）。
fn default_auto_resume() -> bool {
    true
}

/// prefer_direct 的 serde 缺字段默认（局域网直传优化批 Ruling-5「默认能走就走」；
/// Default impl 同消费此值——两处禁各写一份字面量，default_auto_resume 同判例）。
fn default_prefer_direct() -> bool {
    true
}

impl Default for Settings {
    /// 手写 Default（RB-02 F7）：非 derive 语义差异两处 = auto_resume: true
    ///（FR-6.15）+ prefer_direct: true（C2/Ruling-5），其余字段 = 原 derive 值。
    fn default() -> Self {
        Self {
            strict_direct: false,
            prefer_direct: default_prefer_direct(),
            recv_dir: None,
            key_ttl_minutes: None,
            autostart: None,
            auto_resume: default_auto_resume(),
        }
    }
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

/// 改核（U-R-03 T4/F5 load-modify-save 三命令单源）：读现文件 → 闭包覆写触碰字段 →
/// 原子落盘 → 回新值。唯一写入口——settings.json 的字段只在调用方闭包里被动过，
/// 其余字段原样保留（set_settings 只碰 strict_direct 也不抹 recv_dir）。
pub fn update_with(dir: &Path, f: impl FnOnce(&mut Settings)) -> Result<Settings, std::io::Error> {
    let mut s = load_from(dir);
    f(&mut s);
    save_to(dir, &s)?;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    // PathBuf 仅测试消费（temp_dir 返回面）——主体迁移后自 tests mod 导入
    //（T3「RestError 移入 tests mod」判例）
    use std::path::PathBuf;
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

    /// ① round-trip：true/false 各写读一致；落盘键名 = strict_direct（C-1 逐字）；
    /// 双 Option 字段（T4/C-5）同面回读一致。
    #[test]
    fn round_trip_persists_strict_direct() {
        let dir = temp_dir("roundtrip");
        save_to(
            &dir,
            &Settings {
                strict_direct: true,
                prefer_direct: true,
                recv_dir: Some("C:\\recv".to_string()),
                key_ttl_minutes: Some(15),
                autostart: None,
                auto_resume: true,
            },
        )
        .unwrap();
        let raw = fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap();
        assert!(
            raw.contains("\"strict_direct\": true"),
            "落盘键名必须逐字 strict_direct：{raw}"
        );
        let loaded = load_from(&dir);
        assert!(loaded.strict_direct, "true 可回读");
        assert_eq!(
            loaded.recv_dir.as_deref(),
            Some("C:\\recv"),
            "recv_dir 回读"
        );
        assert_eq!(loaded.key_ttl_minutes, Some(15), "ttl 档回读");
        save_to(
            &dir,
            &Settings {
                strict_direct: false,
                prefer_direct: true,
                recv_dir: None,
                key_ttl_minutes: None,
                autostart: None,
                auto_resume: true,
            },
        )
        .unwrap();
        let reset = load_from(&dir);
        assert!(!reset.strict_direct, "false 覆写可回读");
        assert_eq!(reset.recv_dir, None, "None 覆写可回读");
        fs::remove_dir_all(&dir).ok();
    }

    /// ①b 新字段缺省（T4/C-5）：旧形态 JSON（仅 strict_direct）读出 None=默认面——
    /// serde(default) 对 Option 补 None，存量 settings.json 升级零迁移。
    #[test]
    fn legacy_json_new_fields_default_none() {
        let dir = temp_dir("legacy");
        fs::write(dir.join(SETTINGS_FILE), r#"{"strict_direct":true}"#).unwrap();
        let s = load_from(&dir);
        assert!(s.strict_direct);
        assert_eq!(s.recv_dir, None, "缺 recv_dir → None=默认目录面");
        assert_eq!(
            s.key_ttl_minutes, None,
            "缺 key_ttl_minutes → None=10min 默认档"
        );
        assert_eq!(s.autostart, None, "缺 autostart → None=未开启镜像");
        fs::remove_dir_all(&dir).ok();
    }

    /// ①c load-modify-save 保字段（T4/F5 实害锁）：全量三字段在档，只改 strict_direct
    /// 落盘——recv_dir/key_ttl_minutes 必须原样存活（全量覆写回归即在此翻车）。
    #[test]
    fn update_with_preserves_untouched_fields() {
        let dir = temp_dir("lms");
        save_to(
            &dir,
            &Settings {
                strict_direct: false,
                prefer_direct: true,
                recv_dir: Some("D:\\aerofold-in".to_string()),
                key_ttl_minutes: Some(30),
                autostart: None,
                auto_resume: true,
            },
        )
        .unwrap();
        let out = update_with(&dir, |s| s.strict_direct = true).unwrap();
        assert!(out.strict_direct, "闭包触碰字段已改");
        assert_eq!(
            out.recv_dir.as_deref(),
            Some("D:\\aerofold-in"),
            "recv_dir 保字段"
        );
        assert_eq!(out.key_ttl_minutes, Some(30), "ttl 保字段");
        // 落盘面同样保字段（回读核，防只对内存值断言）
        let reloaded = load_from(&dir);
        assert_eq!(reloaded.recv_dir.as_deref(), Some("D:\\aerofold-in"));
        assert_eq!(reloaded.key_ttl_minutes, Some(30));
        fs::remove_dir_all(&dir).ok();
    }

    /// ①d autostart round-trip（U-P-03 T1/F9）：Some(true)/Some(false) 写读一致；
    /// 落盘键名 = autostart（serde 默认 snake_case 逐字）；None 覆写可回读。
    #[test]
    fn autostart_round_trip() {
        let dir = temp_dir("autostart");
        save_to(
            &dir,
            &Settings {
                strict_direct: false,
                prefer_direct: true,
                recv_dir: None,
                key_ttl_minutes: None,
                autostart: Some(true),
                auto_resume: true,
            },
        )
        .unwrap();
        let raw = fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap();
        assert!(
            raw.contains("\"autostart\": true"),
            "落盘键名必须逐字 autostart：{raw}"
        );
        assert_eq!(load_from(&dir).autostart, Some(true), "true 可回读");
        save_to(
            &dir,
            &Settings {
                strict_direct: false,
                prefer_direct: true,
                recv_dir: None,
                key_ttl_minutes: None,
                autostart: Some(false),
                auto_resume: true,
            },
        )
        .unwrap();
        assert_eq!(load_from(&dir).autostart, Some(false), "false 覆写可回读");
        fs::remove_dir_all(&dir).ok();
    }

    /// ①e update_with 透传 autostart 且不抹旧字段（U-P-03 T1/F9，复用 ①c 形态）：
    /// 全字段在档只翻 autostart——strict_direct/recv_dir/key_ttl_minutes 原样存活
    /// （load-modify-save 单源回归锁：全量覆写即在此翻车）。
    #[test]
    fn update_with_toggles_autostart_keeps_older_fields() {
        let dir = temp_dir("lms-autostart");
        save_to(
            &dir,
            &Settings {
                strict_direct: true,
                prefer_direct: true,
                recv_dir: Some("E:\\aerofold-in".to_string()),
                key_ttl_minutes: Some(45),
                autostart: None,
                auto_resume: true,
            },
        )
        .unwrap();
        let out = update_with(&dir, |s| s.autostart = Some(true)).unwrap();
        assert_eq!(out.autostart, Some(true), "闭包触碰字段已改");
        assert!(out.strict_direct, "strict_direct 保字段");
        assert_eq!(
            out.recv_dir.as_deref(),
            Some("E:\\aerofold-in"),
            "recv_dir 保字段"
        );
        assert_eq!(out.key_ttl_minutes, Some(45), "ttl 保字段");
        // 落盘面同样透传+保字段（回读核，防只对内存值断言）
        let reloaded = load_from(&dir);
        assert_eq!(reloaded.autostart, Some(true));
        assert!(reloaded.strict_direct);
        assert_eq!(reloaded.recv_dir.as_deref(), Some("E:\\aerofold-in"));
        assert_eq!(reloaded.key_ttl_minutes, Some(45));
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
                prefer_direct: true,
                recv_dir: None,
                key_ttl_minutes: None,
                autostart: None,
                auto_resume: true,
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

    /// ⑤ auto_resume 默认 true（RB-02 C/FR-6.15：SRS :293 逐字「默认开启」——
    /// GC-A 安全默认判例让位 spec 明文凭据，plan §5 裁定登记）。
    #[test]
    fn auto_resume_defaults_true() {
        assert!(
            Settings::default().auto_resume,
            "Default 必须 true=自动续传开启"
        );
        let dir = temp_dir("auto-resume-default");
        assert!(
            load_from(&dir).auto_resume,
            "缺失文件回退 Default 同面（读禁产生文件）"
        );
        fs::remove_dir_all(&dir).ok();
    }

    /// ⑤b 旧档缺字段零迁移（RB-02 C）：存量 settings.json 无 auto_resume 键 →
    /// serde(default = "default_auto_resume") 补 true（升级零迁移，①b 同判例）。
    #[test]
    fn legacy_json_missing_auto_resume_defaults_true() {
        let dir = temp_dir("auto-resume-legacy");
        fs::write(dir.join(SETTINGS_FILE), r#"{"strict_direct":true}"#).unwrap();
        let s = load_from(&dir);
        assert!(s.strict_direct);
        assert!(s.auto_resume, "缺 auto_resume 字段必须补 true（零迁移）");
        fs::remove_dir_all(&dir).ok();
    }

    // ---- 直连模式优先级单测（局域网直传优化批 T3/C2，Ruling-3 三名）----
    // 断言全用精确 bool 值；消费侧优先级表达式与 T4 引擎接线同款（GC1：回退条件 =
    // !strict_direct && prefer_direct，strict 档恒 false → 仅直连语义胜出）。

    /// ⑥a strict∧prefer 同真：仅直连语义解析——strict_direct 保持 true（FR-8.8 档），
    /// prefer 独立存档不清除（UI 仅直连档写 (true,true)，Ruling-2：显示映射 (true,*)
    /// 恒显示仅直连故往返稳定）。
    #[test]
    fn mode_precedence_strict_wins() {
        let dir = temp_dir("mode-strict-wins");
        fs::write(
            dir.join(SETTINGS_FILE),
            r#"{"strict_direct":true,"prefer_direct":true}"#,
        )
        .unwrap();
        let s = load_from(&dir);
        assert_eq!(s.strict_direct, true, "strict 档精确值 true");
        assert_eq!(s.prefer_direct, true, "prefer 独立存档精确值 true");
        assert_eq!(
            !s.strict_direct && s.prefer_direct,
            false,
            "strict∧prefer 同真 → 机会回退条件为假 = strict 赢（GC1）"
        );
        fs::remove_dir_all(&dir).ok();
    }

    /// ⑥b 全 false：纯中继档——双侧直连解析均为假（不尝试直连，中继兜底唯一路径）。
    #[test]
    fn mode_all_false_is_relay() {
        let dir = temp_dir("mode-all-false");
        fs::write(
            dir.join(SETTINGS_FILE),
            r#"{"strict_direct":false,"prefer_direct":false}"#,
        )
        .unwrap();
        let s = load_from(&dir);
        assert_eq!(s.strict_direct, false, "strict 精确值 false");
        assert_eq!(s.prefer_direct, false, "prefer 精确值 false");
        assert_eq!(
            s.strict_direct || s.prefer_direct,
            false,
            "全 false → 无直连解析面 = 纯中继"
        );
        fs::remove_dir_all(&dir).ok();
    }

    /// ⑥c 缺字段 → prefer=true（C2 陷阱注记：必须 default-fn 形态——`#[serde(default)]`
    /// 对 bool 补 false 即字面执行陷阱；default_auto_resume 同判例）+ 落盘键名钉
    ///（C2 逐字 prefer_direct，serde 默认 snake_case）。
    #[test]
    fn prefer_defaults_true_when_missing() {
        let dir = temp_dir("prefer-missing");
        fs::write(dir.join(SETTINGS_FILE), r#"{"strict_direct":true}"#).unwrap();
        let s = load_from(&dir);
        assert_eq!(
            s.prefer_direct, true,
            "缺 prefer_direct 字段必须补 true（Ruling-5 默认能走就走）"
        );
        // 键名回写核：改值落盘后 JSON 键必须逐字 prefer_direct（防改名/别名漂移）
        let mut s2 = s;
        s2.prefer_direct = false;
        save_to(&dir, &s2).unwrap();
        let raw = fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap();
        assert!(
            raw.contains("\"prefer_direct\": false"),
            "落盘键名必须逐字 prefer_direct：{raw}"
        );
        fs::remove_dir_all(&dir).ok();
    }
}
