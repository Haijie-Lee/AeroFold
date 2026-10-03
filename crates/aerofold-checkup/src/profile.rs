//! path profile 持久化（PC-02 C5）：`path_profile.json` 独立文件（独立于身份域
//! identity.json——损坏语义两域相反：身份域显式报错禁静默重建，本域=选路先验缓存，
//! 损坏静默弃即可，下次体检 Ok 重写自愈）。exit_ip 语义钉死（跨 plan 复审 F4 裁定）：
//! =Layer A `default_route`（本地路由侧出口，非公网映射）——变更检测语义=本地路由/
//! NIC 切换，不为它新开探测面。保存时机=run_checkup Ok 归来壳调 save（C6 步骤⑥，
//! 本模块只出原语，root 由壳传入——identity.rs:17-19 判例，crate 只收 &Path）。

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// 文件名（root 直下；root = app_data_dir/aerofold，由壳注入）。
pub const PATH_PROFILE_FILE: &str = "path_profile.json";

/// 有效窗常量（契约：TTL 30min）。判弃以此为准（见 load_valid 注）。
pub const PATH_PROFILE_TTL_MS: u64 = 30 * 60 * 1000;

/// 时钟跳变容差（契约：created_at_ms > now_ms+60s 判跳变弃用；60s 内前漂视为
/// 保存/加载两刻间的正常行程不判跳变）。
const CLOCK_JUMP_SLACK_MS: u64 = 60_000;

/// 选路先验（plan 契约矩阵 path profile 行逐字落位）。字段语义：
/// - `created_at_ms`：保存时刻（epoch ms，unix_ms 同源）；
/// - `report_digest`：产出该 profile 的 CheckupReport 摘要（opaque 透传，C6 计算注入）；
/// - `exit_ip`：Layer A default_route 快照（None=无默认出口）；
/// - `ttl_ms`：保存时记录的有效窗（记录值，判弃不读它——load_valid 钉常量窗，
///   防被篡改终件自延寿；C6 保存时传 PATH_PROFILE_TTL_MS 保持两值一致）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathProfile {
    pub created_at_ms: u64,
    pub report_digest: String,
    pub exit_ip: Option<String>,
    pub ttl_ms: u64,
}

/// 持久化（契约签名逐字：无 Result 面——save 失败静默吞）。profile 是廉价可再生
/// 缓存：写失败的代价仅是下次选路先验缺席，run_checkup 重跑即重写；直写不套
/// identity.rs SEC-C4 原子 rename 重械（身份域特例）——撕裂终件的归宿是 load_valid
/// 损坏静默弃，自愈闭环。
pub fn save(root: &Path, p: &PathProfile) {
    let Ok(json) = serde_json::to_string_pretty(p) else {
        return; // 全 String/u64/Option<String> 字段下实际不可达，防御面
    };
    let _ = fs::create_dir_all(root);
    let _ = fs::write(root.join(PATH_PROFILE_FILE), json);
}

/// 加载并四门校验（契约签名逐字）。失效四件任一命中即 None：①TTL 过期 ②损坏
/// （缺文件/坏 JSON 同判静默弃）③时钟跳变 ④路由变更。None=无先验（诚实缺席），
/// 非故障态，调用方无需区分。
pub fn load_valid(root: &Path, now_ms: u64, cur_exit_ip: Option<&str>) -> Option<PathProfile> {
    // ②损坏静默弃：缺文件与坏 JSON 同 None——契约钉死（身份域「禁静默重建」判例的
    // 反面语义，两域损坏处置相反是有意设计，见模块注）
    let text = fs::read_to_string(root.join(PATH_PROFILE_FILE)).ok()?;
    let p: PathProfile = serde_json::from_str(&text).ok()?;
    // ③时钟跳变：created_at_ms > now+60s = 保存于未来（时钟回拨后又前跳的产物），
    // 年龄计算不可信，弃用；saturating_add 防 now_ms 病态大值溢出 panic
    if p.created_at_ms > now_ms.saturating_add(CLOCK_JUMP_SLACK_MS) {
        return None;
    }
    // ①TTL 过期：年龄钉常量窗（p.ttl_ms 记录值不参与判弃——防被篡改终件自延寿）；
    // 严格 >，恰满窗未过期
    if now_ms.saturating_sub(p.created_at_ms) > PATH_PROFILE_TTL_MS {
        return None;
    }
    // ④路由变更：exit_ip=Layer A default_route 快照，与当前出口不等即弃（本地路由/
    // NIC 切换）；None 对 None 视为相等（两端都无默认出口 = 环境未变）
    if p.exit_ip.as_deref() != cur_exit_ip {
        return None;
    }
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// 测试根（cache_gov.rs:305 判例：temp_dir+pid+tag 手建，无 tempfile 依赖——
    /// workspace 钉版表零 tempfile，零新外部依赖纪律）。先清残留保幂等。
    fn temp_root(tag: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("afcheck-c5-profile-{}-{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// NOW 锚：真实 epoch ms（只做时间轴原点，不 sleep——各用例以偏移量构造时刻）。
    fn now_ms() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    fn fixture(created_at_ms: u64, exit_ip: Option<&str>) -> PathProfile {
        PathProfile {
            created_at_ms,
            report_digest: "deadbeef".to_string(),
            exit_ip: exit_ip.map(String::from),
            ttl_ms: PATH_PROFILE_TTL_MS,
        }
    }

    /// 用例①round-trip：save→load_valid 全字段原样归还；附带钉常量值与缺文件 None。
    #[test]
    fn round_trip_preserves_fields() {
        // 契约 30min 钉值（常量被误改则此处红——防 TTL 静默漂移）
        assert_eq!(PATH_PROFILE_TTL_MS, 30 * 60 * 1000);
        let root = temp_root("rt");
        // 缺文件（从未体检/被清）= None 静默缺席，非故障
        assert_eq!(load_valid(&root, now_ms(), None), None);
        let t = now_ms();
        let p = fixture(t, Some("203.0.113.7"));
        save(&root, &p);
        assert_eq!(
            load_valid(&root, t, Some("203.0.113.7")),
            Some(p),
            "有效期内同出口 round-trip 必须全字段归还"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 用例②TTL 过期弃：年龄超常量窗即弃；恰满窗（age==ttl，严格 >）未过期。
    #[test]
    fn ttl_expired_profile_discarded() {
        let root = temp_root("ttl");
        let t = now_ms();
        save(&root, &fixture(t, None));
        // 恰满窗：边界内放行（契约「TTL 过期」= 超窗才弃）
        assert!(
            load_valid(&root, t + PATH_PROFILE_TTL_MS, None).is_some(),
            "age==ttl 恰满窗必须仍有效（严格 >）"
        );
        assert_eq!(
            load_valid(&root, t + PATH_PROFILE_TTL_MS + 1, None),
            None,
            "age>ttl 必须判过期弃用"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 用例③损坏静默弃：坏 JSON 与合法 JSON 但缺字段同判 None，全程不 panic 不上抛。
    #[test]
    fn corrupt_file_silently_discarded() {
        let root = temp_root("corrupt");
        save(&root, &fixture(now_ms(), None));
        std::fs::write(root.join(PATH_PROFILE_FILE), b"{{{not-json").unwrap();
        assert_eq!(
            load_valid(&root, now_ms(), None),
            None,
            "坏 JSON 必须静默弃"
        );
        // JSON 合法但字段缺失（撕裂/降版写面）同走静默弃
        std::fs::write(root.join(PATH_PROFILE_FILE), b"{}").unwrap();
        assert_eq!(load_valid(&root, now_ms(), None), None, "缺字段必须静默弃");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 用例④时钟跳变弃：created_at_ms > now+60s 判跳变弃用；恰 +60s 容差内放行。
    #[test]
    fn clock_jump_profile_discarded() {
        let root = temp_root("jump");
        let t = now_ms();
        save(&root, &fixture(t + CLOCK_JUMP_SLACK_MS, None));
        assert!(
            load_valid(&root, t, None).is_some(),
            "created_at=now+60s 恰在容差内必须放行（严格 >）"
        );
        save(&root, &fixture(t + CLOCK_JUMP_SLACK_MS + 1, None));
        assert_eq!(
            load_valid(&root, t, None),
            None,
            "created_at>now+60s 必须判时钟跳变弃用"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 用例⑤出口 IP 变更弃：与当前 Layer A 出口比对不等即弃；None 对 None 相等，
    /// 单向缺席（Some↔None）不等。
    #[test]
    fn exit_ip_change_discarded() {
        let root = temp_root("exit");
        let t = now_ms();
        save(&root, &fixture(t, Some("203.0.113.7")));
        assert_eq!(
            load_valid(&root, t, Some("198.51.100.9")),
            None,
            "出口 IP 变更必须弃用"
        );
        assert!(
            load_valid(&root, t, Some("203.0.113.7")).is_some(),
            "同出口必须放行（对照面）"
        );
        // None 对 None 视为相等（两端都无默认出口 = 环境未变）
        save(&root, &fixture(t, None));
        assert!(
            load_valid(&root, t, None).is_some(),
            "None 对 None 必须相等放行"
        );
        assert_eq!(
            load_valid(&root, t, Some("203.0.113.7")),
            None,
            "None→Some 单向缺席必须判不等弃用"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
