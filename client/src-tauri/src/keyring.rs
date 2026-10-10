//! 临时密钥轮换器（U-R-03 T1，C-2）：FR-3.6a 倒计时自动轮换 + FR-3.6c 手动刷新。
//!
//! 服务端契约面（keys.go/rotate.go 实文 2026-09-27 核对，三问钉死）：
//! 1. **rotate 响应**：`{"key":{key_id,type,prefix,plaintext,expires_at},"old_key":{key_id,state}}`
//!    ——新钥明文在 rotate 响应**一次性回显**（keys.go:214 `row.Plaintext = plaintext`），
//!    旧钥明文永不回显；故 key-rotated 事件可带明文，密钥卡复制**无需降级**。
//! 2. **TTL 语义**：rotate body 恰 `{immediate:bool}`，**无 TTL 参数**；新钥 TTL
//!    **继承旧行 ttl_seconds**（rotate.go:71 `newTTL = ttlSeconds`）——settings 的
//!    key_ttl_minutes 只在 create 面生效（T4 已接线：[`ttl_target_from_settings`]
//!    单源，后台循环与 key_rotate_now 自举 create 同消费；None=DEFAULT_TTL_TARGET）。
//! 3. **明文回显**：仅 create/rotate 响应各一次（列表/old_key 无）；G4 明文只入
//!    内存缓存 + 事件 payload，禁日志禁磁盘。
//!
//! 结构（plan F12 可测 seam）：`decide` 纯函数（显式收 `now: Instant`——虚拟时钟
//! seam，单测手动流逝，无 tokio 时钟耦合）；HTTP 腿 fetch/rotate/create 走 rest.rs
//! authed 统一层（2026-09-28 hotfix 七段：401 死 token 重签回写就地自愈——后台轮换
//! 与 key_rotate_now 手动刷新同享，原「token 从 identity 现读但死后全链 401」病灶
//! 收敛单点；src/testutil.rs `spawn_server` 手卷应答器）；`KeyRing::start` 薄壳循环（setup
//! 启动，壳不测——「薄壳不测」裁定见 commands.rs `server_base_from` 注）。暂停桥：`AtomicBool` 静态单源（Rust 读不到
//! TS store，彩排 F2——TS 侧 App.tsx 桥接 invoke keyring_set_paused）。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use aerofold_core::bridge::EventBridge;
use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::commands::{to_cmd_error, CmdError, DirFn};
use crate::rest::{RestClient, RestError};

/// 提前轮换窗上界（FR-3.6a：剩余 ≤ 窗生成新钥，旧钥入 120s grace——与 server
/// keys.GracePeriod=120s 对表，codec.go:21，两侧口径必须同值否则 grace 空窗）。
/// decide 实际窗 = min(本值, ttl_at_fetch/2)——短 TTL 钥（下限档 60s）直用本值会
/// 拉取即入窗 → 热轮换（终审 P1 修，见 decide 内注）。
pub const RENEW_AHEAD: Duration = Duration::from_secs(120);
/// token 缺失退避（注册未完成时恒 60s 重试，不密打）。
pub const TOKEN_BACKOFF: Duration = Duration::from_secs(60);
/// 暂停/失败/非轮换对象的再查间隔（退避统一面，防密打循环）。
pub const POLL_IDLE: Duration = Duration::from_secs(60);
/// Wait 下限：防剩余恰在窗沿时忙转（1s 级 poll 密打服务端）。
pub const POLL_MIN: Duration = Duration::from_secs(5);
/// TTL 目标（T1 常量缺省 = server TempKeyTTLDefault 600s，codec.go:18；T4 起
/// settings.key_ttl_minutes 接线，本常量退为 None 档的缺省回退面）。
pub const DEFAULT_TTL_TARGET: Duration = Duration::from_secs(600);
/// 列表单页拉取量（server 上限 200，keys.go 钳制面；temp 钥无槽限但量级远小，
/// 单页足够，不追 cursor 分页——报备）。
const LIST_LIMIT: u32 = 200;

/// 当前钥快照：契约五字段（keys.go keyListItem 子集，serde 键名逐字）+ 客户端
/// 换算面（serde skip，fetch/rotate 时换算填入；Deserialize 走独立 KeyWire）。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KeyState {
    pub key_id: String,
    pub r#type: String,
    pub prefix: String,
    pub expires_at: String,
    pub state: String,
    /// 拉取时刻锚（剩余 TTL 的流逝基准；fetch/rotate 后手填 Instant::now()）
    #[serde(skip)]
    pub fetched_at: Instant,
    /// 拉取时刻的剩余 TTL（expires_at - 拉取时刻本机钟；decide 据此扣流逝）
    #[serde(skip)]
    pub ttl_at_fetch: Duration,
    /// 新钥明文（仅 rotate/create 响应携带；G4：只入本字段与内存缓存，禁日志）
    #[serde(skip)]
    pub plaintext: Option<String>,
}

/// 列表响应 wire 形态（keys.go keyListResponse：keys/cursor；rotated_from/created_at
/// 本模块不消费，serde 默认忽略未知字段）。
#[derive(Deserialize)]
struct KeyListWire {
    #[serde(default)]
    keys: Vec<KeyWire>,
}

#[derive(Deserialize)]
struct KeyWire {
    key_id: String,
    r#type: String,
    #[serde(default)]
    prefix: String,
    expires_at: String,
    #[serde(default)]
    state: String,
}

/// rotate 响应 wire（keys.go keyRotateResponse：key 内层同 keyCreateResponse 形状，
/// old_key 不消费）。
#[derive(Deserialize)]
struct RotateWire {
    key: RotateKeyWire,
}

#[derive(Deserialize)]
struct RotateKeyWire {
    key_id: String,
    r#type: String,
    prefix: String,
    plaintext: String,
    expires_at: String,
}

/// TTL 配置换算（T4/F5 注入点单源）：settings.key_ttl_minutes（分钟档）→ decide 的
/// poll 上界与自举 create 的 ttl_seconds；None = DEFAULT_TTL_TARGET（600s 缺省）。
/// 后台循环与 key_rotate_now 两处消费同一换算（轮换/手动刷新 TTL 同源，禁漂移）。
pub fn ttl_target_from_settings(minutes: Option<u32>) -> Duration {
    minutes
        .map(|m| Duration::from_secs(u64::from(m) * 60))
        .unwrap_or(DEFAULT_TTL_TARGET)
}

/// decide 决策（纯函数）：paused 优先（FR-3.6b 暂停面压倒一切轮换）；无当前钥 →
/// 宽限轮换（循环层映射为 create 自举——rotate 端点需 key_id，无钥只能建）；剩余
/// TTL ≤ min(renew_ahead, ttl/2) → 宽限轮换（新钥上旧钥入 grace 120s，FR-3.6a）；
/// 否则 Wait 到窗沿（钳 [POLL_MIN, ttl_target]：下限防窗沿忙转，上限防 ttl_target
/// 调大后睡过一个完整周期失联）。非 temp/非 active（fixed 永不轮换/grace 等 server
/// 派生态）恒 Wait 不动。
pub fn decide(
    now: Instant,
    current: Option<&KeyState>,
    ttl_target: Duration,
    paused: bool,
) -> Action {
    if paused {
        return Action::Wait {
            poll_after: POLL_IDLE,
        };
    }
    let Some(k) = current else {
        return Action::Rotate { immediate: false };
    };
    if k.r#type != "temp" || k.state != "active" {
        return Action::Wait {
            poll_after: POLL_IDLE,
        };
    }
    // 轮换窗 = min(RENEW_AHEAD, ttl_at_fetch/2)（终审 P1 修）：短 TTL 钥（settings
    // 下限档 60s）若直用 120s 窗，拉取即入窗 → rotate → 新钥继承 60s TTL（rotate.go:71）
    // → 拉取又入窗，成功臂无 sleep → 热轮换循环打爆服务端。ttl/2 档使首轮先 Wait 半个
    // TTL；FR-3.6a 语义不变——仍在到期前换（提前量收窄到 ttl/2），旧钥 grace 120s
    // 全覆盖（server 侧宽限与窗长解耦）。
    let renew = RENEW_AHEAD.min(k.ttl_at_fetch / 2);
    let remaining = k
        .ttl_at_fetch
        .saturating_sub(now.saturating_duration_since(k.fetched_at));
    if remaining <= renew {
        return Action::Rotate { immediate: false };
    }
    Action::Wait {
        poll_after: (remaining - renew).min(ttl_target).max(POLL_MIN),
    }
}

/// decide 决策枚举：Rotate（immediate=false 宽限/true 立即失效）或 Wait。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Rotate { immediate: bool },
    Wait { poll_after: Duration },
}

/// 剩余 TTL 换算（fetch/rotate 共用腿）：RFC3339 解析（server 出口恒 UTC 归一，
/// keys.go:156 实文）− 本机钟。解析失败 = 契约面坏 → Transport（循环层退避）；
/// 差值负值饱和到 0（已过期钥 → 剩余 0 → decide 即入轮换窗，语义正确）。
fn ttl_remaining(expires_at: &str, now: SystemTime) -> Result<Duration, RestError> {
    let exp = OffsetDateTime::parse(expires_at, &Rfc3339)
        .map_err(|e| RestError::Transport(format!("bad expires_at: {e}")))?;
    // time 0.3.36+ 减法回 SignedDuration；转 std Duration 时负值（已过期）→
    // unwrap_or_default 落 ZERO——decide 即入轮换窗，语义正确（禁 abs：过去时刻
    // 取绝对值会伪装成大剩余）
    Ok((exp - OffsetDateTime::from(now))
        .try_into()
        .unwrap_or_default())
}

/// wire → 领域态（rotate/create 响应共用；明文只随新钥响应走，入 skip 字段）。
fn key_state_from(w: RotateKeyWire) -> Result<KeyState, RestError> {
    let ttl = ttl_remaining(&w.expires_at, SystemTime::now())?;
    Ok(KeyState {
        key_id: w.key_id,
        r#type: w.r#type,
        prefix: w.prefix,
        expires_at: w.expires_at,
        state: "active".to_string(),
        fetched_at: Instant::now(),
        ttl_at_fetch: ttl,
        plaintext: Some(w.plaintext),
    })
}

/// fetch_current：GET /api/v1/receive/keys?limit=200（authed 统一层——token 取自
/// with_identity 目录，401 重签自愈）→ 客户端过滤 type=="temp" && state=="active"
/// 取首条（server 无 type 过滤参数、created_at DESC 序，plan C-2 彩排 F1 回填；
/// 首条即当前钥）。
pub async fn fetch_current(rest: &RestClient) -> Result<Option<KeyState>, CmdError> {
    let list: KeyListWire = rest
        .authed_get_json(&format!("/api/v1/receive/keys?limit={LIST_LIMIT}"))
        .await?;
    let now = SystemTime::now();
    for w in list.keys {
        if w.r#type == "temp" && w.state == "active" {
            let ttl = ttl_remaining(&w.expires_at, now).map_err(to_cmd_error)?;
            return Ok(Some(KeyState {
                key_id: w.key_id,
                r#type: w.r#type,
                prefix: w.prefix,
                expires_at: w.expires_at,
                state: w.state,
                fetched_at: Instant::now(),
                ttl_at_fetch: ttl,
                plaintext: None, // 列表永不回显明文（keys.go:33 实文）
            }));
        }
    }
    Ok(None)
}

/// rotate_key：POST /api/v1/receive/keys/{id}/rotate body `{"immediate":bool}`
/// （keys.go:190 须 JSON body，空语义也必发字段——decodeJSON 面）。宽限轮换
/// immediate=false（FR-3.6a：旧钥 grace 120s）；手动刷新 immediate=true（FR-3.6c：
/// 旧钥即刻 revoked）。
pub async fn rotate_key(
    rest: &RestClient,
    key_id: &str,
    immediate: bool,
) -> Result<KeyState, CmdError> {
    let resp: RotateWire = rest
        .authed_post_json(
            &format!("/api/v1/receive/keys/{key_id}/rotate"),
            &serde_json::json!({ "immediate": immediate }),
        )
        .await?;
    key_state_from(resp.key).map_err(to_cmd_error)
}

/// create_key（自举腿）：无当前钥时 decide→Rotate 在循环层映射为本调用（rotate 端点
/// 需 key_id，无钥只能建；server temp 无槽限——ErrSlotLimit 仅约束 fixed，service.go:31
/// 实文）。ttl_seconds = ttl_target 钳 [60,3600]（server 校验面逐字，keys.go:70）。
pub async fn create_key(rest: &RestClient, ttl_target: Duration) -> Result<KeyState, CmdError> {
    let ttl = (ttl_target.as_secs() as i64).clamp(60, 3600);
    let resp: RotateKeyWire = rest
        .authed_post_json(
            "/api/v1/receive/keys",
            &serde_json::json!({ "type": "temp", "ttl_seconds": ttl }),
        )
        .await?;
    key_state_from(resp).map_err(to_cmd_error)
}

// ---- 暂停桥（彩排 F2：AtomicBool 静态单源）+ 明文缓存（G4 内存面） ----

static PAUSED: AtomicBool = AtomicBool::new(false);

/// 暂停置位（keyring_set_paused 命令壳消费；App.tsx 在 incomingRequest/transferring
/// 时 invoke true——FR-3.6b 待确认/进行中会话不打断）。
pub fn set_paused(paused: bool) {
    PAUSED.store(paused, Ordering::SeqCst);
}

pub fn paused() -> bool {
    PAUSED.load(Ordering::SeqCst)
}

/// 明文内存缓存单源（G4：仅此一处常驻；key_copy_current 命令消费，复制后仍保留
/// ——密钥卡多次复制同钥；进程退出即失，禁落盘禁日志）。
fn plaintext_cache() -> &'static Mutex<Option<String>> {
    static CACHE: std::sync::OnceLock<Mutex<Option<String>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn cache_plaintext(p: &str) {
    *plaintext_cache().lock().unwrap() = Some(p.to_string());
}

/// key_copy_current 内核：无钥 None（前端密钥卡按无钥态呈现）。
pub fn current_plaintext() -> Option<String> {
    plaintext_cache().lock().unwrap().clone()
}

/// key-rotated 事件 payload（前端 T3 密钥卡 listen 消费；字段 = FR-3.6 展示三面）。
#[derive(Serialize, Clone)]
pub struct RotatedPayload {
    pub plaintext: String,
    pub prefix: String,
    pub expires_at: String,
}

pub(crate) fn cache_and_payload(k: &KeyState) -> Option<RotatedPayload> {
    let p = k.plaintext.clone()?;
    cache_plaintext(&p);
    Some(RotatedPayload {
        plaintext: p,
        prefix: k.prefix.clone(),
        expires_at: k.expires_at.clone(),
    })
}

/// 后台轮换内核（CTR-N2 注入缝三件）：decide → 执行 → sleep；token 缺失 60s
/// 退避（注册链未完成时静默等待）；传输/契约失败同 POLL_IDLE 退避（只记错误码，
/// G4：明文/token 禁入任何日志）。成功轮换后补 POLL_MIN 下限 sleep——正常面下一轮
/// fetch 即见新钥按剩余重定时，此 sleep 只兜「服务端连发短 TTL 钥」的异常面。
pub async fn rotation_loop(
    dir_of: DirFn,
    settings_of: Arc<dyn Fn() -> crate::settings::Settings + Send + Sync>,
    bridge: Arc<dyn EventBridge>,
) {
    let base = crate::commands::server_base();
    let client = match crate::rest::http_client() {
        Ok(c) => c,
        Err(_) => return, // Client 构造失败（极罕见）无退避意义，终止循环
    };
    loop {
        if paused() {
            tokio::time::sleep(POLL_IDLE).await;
            continue;
        }
        // dir 上下文每轮现解（authed 统一层的 401 重签回写落点；token 面已由
        // authed_send 现取——原 device_token 显式预取臂收编）。解析失败 = 壳态
        // 异常（极罕见），原 token 缺失同族 TOKEN_BACKOFF 退避
        let rest = match dir_of() {
            Ok(dir) => RestClient::with_identity(client.clone(), &base, &dir),
            Err(_) => {
                tokio::time::sleep(TOKEN_BACKOFF).await;
                continue;
            }
        };
        let current = match fetch_current(&rest).await {
            Ok(c) => c,
            Err(e) => {
                // G4：只记错误码族，token/明文禁入日志（Debug 面仅 code+message）
                eprintln!("keyring fetch backoff: {e:?}");
                tokio::time::sleep(POLL_IDLE).await;
                continue;
            }
        };
        // T4 接线（F5）：ttl 配置单源 settings.key_ttl_minutes（None=600s 缺省）；
        // 每轮重读——设置变更下一轮 decide 即生效，零重启
        let ttl_target = ttl_target_from_settings(settings_of().key_ttl_minutes);
        match decide(Instant::now(), current.as_ref(), ttl_target, paused()) {
            Action::Wait { poll_after } => tokio::time::sleep(poll_after).await,
            Action::Rotate { immediate } => {
                // 有钥 rotate（手动 immediate=true 同腿）/无钥 create 自举
                let result = match &current {
                    Some(k) => rotate_key(&rest, &k.key_id, immediate).await,
                    None => create_key(&rest, ttl_target).await,
                };
                match result {
                    Ok(k) => {
                        if let Some(payload) = cache_and_payload(&k) {
                            // emit 失败/序列化失败同吞（通知语义禁拖慢轮换环）
                            if let Ok(v) = serde_json::to_value(&payload) {
                                bridge.emit("key-rotated", v);
                            }
                        }
                        // 成功臂也补 POLL_MIN 下限 sleep（终审 P1 双保险）：decide
                        // 窗已按 ttl/2 收敛，但若服务端异常连发短/零 TTL 新钥，
                        // 无 sleep 的成功路径退化为密打循环
                        tokio::time::sleep(POLL_MIN).await;
                    }
                    Err(e) => {
                        // KEY_INVALID（旧钥已 used/revoked/expired）等：退避后下一轮
                        // fetch 刷新 current 自愈，不在此重试旋转
                        eprintln!("keyring rotate backoff: {e:?}");
                        tokio::time::sleep(POLL_IDLE).await;
                    }
                }
            }
        }
    }
}

/// 后台循环薄壳（lib.rs setup 启动；F15）：注入缝接线（事件桥 + 目录/设置闭包）
/// 后驱动 [`rotation_loop`]；runtime 归宿主（GC-N8）。
pub fn start(app: tauri::AppHandle) {
    let bridge: Arc<dyn EventBridge> = Arc::new(crate::bridge::TauriEventBridge(app.clone()));
    let dir_app = app.clone();
    let dir_of: DirFn = Arc::new(move || crate::commands::resolve_identity_dir(&dir_app));
    let settings_app = app.clone();
    let settings_of: Arc<dyn Fn() -> crate::settings::Settings + Send + Sync> =
        Arc::new(move || crate::settings::load(&settings_app));
    tauri::async_runtime::spawn(rotation_loop(dir_of, settings_of, bridge));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rest::http_client_test;
    use crate::testutil::spawn_server;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    /// KeyState 构造辅助：fetched_at=Instant::now()，剩余 TTL 手填（虚拟时钟 seam）
    fn key(remaining: Duration, typ: &str, state: &str) -> KeyState {
        KeyState {
            key_id: format!("key_{typ}_{state}"),
            r#type: typ.to_string(),
            prefix: "AbCd".to_string(),
            expires_at: "2026-12-31T00:00:00Z".to_string(),
            state: state.to_string(),
            fetched_at: Instant::now(),
            ttl_at_fetch: remaining,
            plaintext: None,
        }
    }

    /// 隔离身份目录（七段起 HTTP 腿走 authed 统一层，token 供给源=identity.json）：
    /// 落盘带指定 token 的合法身份，返回目录供 with_identity 构造。
    fn identity_dir(tag: &str, token: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "aerofold-keyring-test-{tag}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut id = crate::identity::generate();
        id.device_id = format!("dev_keyring{tag}00000000");
        id.token = token.to_string();
        id.save(&dir).unwrap();
        dir
    }

    /// with_identity 便捷构造（测试面）
    fn rest_for(dir: &Path, base: &str) -> RestClient {
        RestClient::with_identity(http_client_test(), base, dir)
    }

    /// decide 暂停面（FR-3.6b）：paused 压倒轮换窗——即使剩余 0 也 Wait 不转
    #[test]
    fn decide_paused_wins_over_rotation_window() {
        let k = key(Duration::ZERO, "temp", "active");
        assert_eq!(
            decide(Instant::now(), Some(&k), DEFAULT_TTL_TARGET, true),
            Action::Wait {
                poll_after: POLL_IDLE
            }
        );
        assert_eq!(
            decide(Instant::now(), None, DEFAULT_TTL_TARGET, true),
            Action::Wait {
                poll_after: POLL_IDLE
            }
        );
    }

    /// 无当前钥 → 宽限轮换（循环层映射 create 自举；immediate=false 恒——自举无旧钥可言）
    #[test]
    fn decide_no_key_rotates_with_grace() {
        assert_eq!(
            decide(Instant::now(), None, DEFAULT_TTL_TARGET, false),
            Action::Rotate { immediate: false }
        );
    }

    /// 轮换窗边界（FR-3.6a 回归锚，长 TTL 档）：ttl_at_fetch ≥ 240 时 renew 仍 =
    /// RENEW_AHEAD（ttl/2 ≥ 120，min 取前支）——剩余恰 120s → Rotate（窗沿含）；
    /// 剩余 121s → Wait 1s（钳到 5s）。回拨 fetched_at 使剩余精确落窗沿（共用 t0，
    /// Instant 减法无抖动——判例见 decide_wait_clamped_and_elapsed_deducted）。
    #[test]
    fn decide_renew_window_boundary_and_clamp_min() {
        let t0 = Instant::now();
        // ttl=240 → renew=min(120,120)=120；已流逝 120s → 剩余恰 120 = 窗沿 → Rotate
        let mut at_window = key(RENEW_AHEAD * 2, "temp", "active");
        at_window.fetched_at = t0 - RENEW_AHEAD;
        assert_eq!(
            decide(t0, Some(&at_window), DEFAULT_TTL_TARGET, false),
            Action::Rotate { immediate: false }
        );
        // ttl=241 → renew=120；已流逝 120s → 剩余 121 恰出窗 → Wait 1s 钳 POLL_MIN
        let mut just_outside = key(RENEW_AHEAD * 2 + Duration::from_secs(1), "temp", "active");
        just_outside.fetched_at = t0 - RENEW_AHEAD;
        assert_eq!(
            decide(t0, Some(&just_outside), DEFAULT_TTL_TARGET, false),
            Action::Wait {
                poll_after: POLL_MIN
            }
        );
    }

    /// 终审 P1 修复锚：短 TTL 钥（settings 下限档 60s）decide 返 Wait 非 Rotate——
    /// 旧逻辑剩余 60 ≤ RENEW_AHEAD 120 拉取即 Rotate，成功臂无 sleep → 热轮换循环。
    /// 新逻辑 renew=30s：首轮 Wait 30s；流逝 30s 后剩余 30 ≤ renew → 窗沿含 Rotate
    ///（到期前 30s 换，旧钥 grace 120s 全覆盖，FR-3.6a 语义保持）。
    #[test]
    fn decide_short_ttl_key_waits_half_ttl() {
        let t0 = Instant::now();
        let mut fresh = key(Duration::from_secs(60), "temp", "active");
        fresh.fetched_at = t0;
        assert_eq!(
            decide(t0, Some(&fresh), Duration::from_secs(60), false),
            Action::Wait {
                poll_after: Duration::from_secs(30)
            },
            "60s 钥首轮必 Wait 30s（= ttl/2），不立入轮换窗"
        );
        // 流逝半程后窗沿含 Rotate（与长 TTL 档同语义）
        let mut aged = key(Duration::from_secs(60), "temp", "active");
        aged.fetched_at = t0 - Duration::from_secs(30);
        assert_eq!(
            decide(t0, Some(&aged), Duration::from_secs(60), false),
            Action::Rotate { immediate: false }
        );
    }

    /// renew 窗 = min 边界锚：ttl/2 ≥ 120 取 RENEW_AHEAD（长 TTL 行为零漂移）；
    /// ttl/2 < 120 取 ttl/2（短 TTL 档收敛面）。
    #[test]
    fn decide_renew_window_is_min_of_ahead_and_half_ttl() {
        let t0 = Instant::now();
        // ttl=242 → ttl/2=121 ≥ 120 → renew=120：剩余 242 → Wait 122
        let mut long_side = key(Duration::from_secs(242), "temp", "active");
        long_side.fetched_at = t0;
        assert_eq!(
            decide(t0, Some(&long_side), DEFAULT_TTL_TARGET, false),
            Action::Wait {
                poll_after: Duration::from_secs(122)
            }
        );
        // ttl=240 → ttl/2=120 = RENEW_AHEAD，两支相等仍 120：剩余 240 → Wait 120
        let mut exact = key(RENEW_AHEAD * 2, "temp", "active");
        exact.fetched_at = t0;
        assert_eq!(
            decide(t0, Some(&exact), DEFAULT_TTL_TARGET, false),
            Action::Wait {
                poll_after: RENEW_AHEAD
            }
        );
        // ttl=100 → ttl/2=50 < 120 → renew=50：剩余 100 → Wait 50（旧逻辑此处 Rotate）
        let mut short_side = key(Duration::from_secs(100), "temp", "active");
        short_side.fetched_at = t0;
        assert_eq!(
            decide(t0, Some(&short_side), DEFAULT_TTL_TARGET, false),
            Action::Wait {
                poll_after: Duration::from_secs(50)
            }
        );
    }

    /// Wait 时长双钳：上界 ttl_target（600s 剩余 → 480s；ttl_target=60 → 60）、
    /// 下界 POLL_MIN；流逝扣减（fetched_at 200s 前拉取，剩余按流逝折算）。
    /// 构造与 decide 共用同一 t0——两次 Instant::now() 之间的亚纳秒流逝会让
    /// 精确断言抖动（实测 479.9999999s，2026-09-27 首跑即翻）。
    #[test]
    fn decide_wait_clamped_and_elapsed_deducted() {
        let t0 = Instant::now();
        let mut fresh = key(DEFAULT_TTL_TARGET, "temp", "active");
        fresh.fetched_at = t0;
        assert_eq!(
            decide(t0, Some(&fresh), DEFAULT_TTL_TARGET, false),
            Action::Wait {
                poll_after: DEFAULT_TTL_TARGET - RENEW_AHEAD
            }
        );
        assert_eq!(
            decide(t0, Some(&fresh), Duration::from_secs(60), false),
            Action::Wait {
                poll_after: Duration::from_secs(60)
            }
        );
        // 流逝折算：拉取时剩 280s、已流逝 200s → 剩 80s ≤ 120s → 窗内 Rotate
        let mut aged = key(RENEW_AHEAD + Duration::from_secs(160), "temp", "active");
        aged.fetched_at = t0 - Duration::from_secs(200);
        assert_eq!(
            decide(t0, Some(&aged), DEFAULT_TTL_TARGET, false),
            Action::Rotate { immediate: false }
        );
        // 流逝后仍在窗外：拉取时剩 480s、流逝 200s → 剩 280s → Wait 160s
        let mut mid = key(
            DEFAULT_TTL_TARGET - Duration::from_secs(120),
            "temp",
            "active",
        );
        mid.fetched_at = t0 - Duration::from_secs(200);
        assert_eq!(
            decide(t0, Some(&mid), DEFAULT_TTL_TARGET, false),
            Action::Wait {
                poll_after: Duration::from_secs(160)
            }
        );
    }

    /// 非 temp/非 active 恒 Wait（fixed 永不轮换；grace 态等 server 派生刷新）
    #[test]
    fn decide_fixed_and_non_active_wait() {
        assert_eq!(
            decide(
                Instant::now(),
                Some(&key(Duration::ZERO, "fixed", "active")),
                DEFAULT_TTL_TARGET,
                false
            ),
            Action::Wait {
                poll_after: POLL_IDLE
            }
        );
        assert_eq!(
            decide(
                Instant::now(),
                Some(&key(Duration::ZERO, "temp", "grace")),
                DEFAULT_TTL_TARGET,
                false
            ),
            Action::Wait {
                poll_after: POLL_IDLE
            }
        );
    }

    /// fetch 过滤（彩排 F1）：混合列表（fixed active + temp grace + temp revoked +
    /// temp active ×2）只取 temp+active 首条；请求 path 带 limit=200（单页口径）+
    /// Bearer 取自身份档（七段起 authed 面）。
    #[tokio::test]
    async fn fetch_current_filters_mixed_list() {
        let body = r#"{"keys":[
            {"key_id":"k_fixed","type":"fixed","prefix":"Fix1","created_at":"2026-09-26T00:00:00Z","expires_at":"9999-12-31T00:00:00Z","state":"active","rotated_from":null},
            {"key_id":"k_grace","type":"temp","prefix":"Grac","created_at":"2026-09-26T01:00:00Z","expires_at":"2026-09-27T00:00:00Z","state":"grace","rotated_from":null},
            {"key_id":"k_revoked","type":"temp","prefix":"Revo","created_at":"2026-09-26T02:00:00Z","expires_at":"2026-09-27T00:00:00Z","state":"revoked","rotated_from":null},
            {"key_id":"k_cur","type":"temp","prefix":"Curr","created_at":"2026-09-27T09:00:00Z","expires_at":"2099-01-01T00:00:00Z","state":"active","rotated_from":null},
            {"key_id":"k_old","type":"temp","prefix":"OldA","created_at":"2026-09-27T08:00:00Z","expires_at":"2099-01-01T00:00:00Z","state":"active","rotated_from":"k_cur"}
        ],"cursor":""}"#;
        let (base, log) = spawn_server(vec![(200, body.to_string())]).await;
        let dir = identity_dir("fetch", "tok-1");
        let k = fetch_current(&rest_for(&dir, &base))
            .await
            .unwrap()
            .expect("恰一条 temp+active 可选中（DESC 首条 k_cur）");
        assert_eq!(k.key_id, "k_cur");
        assert_eq!(k.prefix, "Curr");
        assert!(k.plaintext.is_none(), "列表永不回显明文（G4 面）");
        assert!(k.ttl_at_fetch > RENEW_AHEAD, "远期 expires_at → 剩余充足");
        let rec = log.lock().unwrap();
        assert_eq!(rec.len(), 1);
        assert_eq!(rec[0].path, "/api/v1/receive/keys?limit=200");
        assert!(rec[0].head.contains("Bearer tok-1"));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// fetch 空列表 → None（自举触发面）
    #[tokio::test]
    async fn fetch_current_empty_list_returns_none() {
        let (base, _log) =
            spawn_server(vec![(200, r#"{"keys":[],"cursor":""}"#.to_string())]).await;
        let dir = identity_dir("fetchempty", "tok");
        assert!(fetch_current(&rest_for(&dir, &base))
            .await
            .unwrap()
            .is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// fetch 死 token 401 自愈（七段：keyring 链复活锚）——首击 401 DEVICE_AUTH_FAILED
    /// → 统一层 challenge/token 重签回写 → 重试取列表成功（恰四请求），「立即刷新」
    /// 按钮与后台轮换自此免疫死令牌。
    #[tokio::test]
    async fn fetch_current_401_refreshes_and_retries() {
        let (base, log) = spawn_server(vec![
            (
                401,
                r#"{"error":"DEVICE_AUTH_FAILED","message":"token expired"}"#.to_string(),
            ),
            (200, r#"{"nonce":"kn1"}"#.to_string()),
            (200, r#"{"device_token":"tok-fresh"}"#.to_string()),
            (
                200,
                r#"{"keys":[{"key_id":"k_cur","type":"temp","prefix":"Curr","created_at":"2026-09-27T09:00:00Z","expires_at":"2099-01-01T00:00:00Z","state":"active","rotated_from":null}],"cursor":""}"#
                    .to_string(),
            ),
        ])
        .await;
        let dir = identity_dir("fetch401", "tok-dead");
        let k = fetch_current(&rest_for(&dir, &base))
            .await
            .unwrap()
            .expect("401 自愈后取到当前钥");
        assert_eq!(k.key_id, "k_cur");
        assert_eq!(
            crate::identity::load_or_none(&dir).unwrap().unwrap().token,
            "tok-fresh",
            "重签 token 已回写"
        );
        let rec = log.lock().unwrap();
        assert_eq!(rec.len(), 4, "list/挑战/换票/list 恰四请求");
        assert!(rec[3].head.contains("Bearer tok-fresh"), "重试新 token");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// rotate body 两形态（FR-3.6a/c）+ 响应换算：path 逐字、body 恰 {"immediate":…}、
    /// 新钥明文随 KeyState、剩余 TTL 换算 > 0
    #[tokio::test]
    async fn rotate_key_body_shapes_and_response_parse() {
        let resp = r#"{"key":{"key_id":"k_new","type":"temp","prefix":"NewP","plaintext":"NewPlaintext1234","expires_at":"2099-01-01T00:00:00Z"},"old_key":{"key_id":"k_old","state":"grace"}}"#;
        for immediate in [true, false] {
            let (base, log) = spawn_server(vec![(200, resp.to_string())]).await;
            let dir = identity_dir("rotate", "tok-2");
            let k = rotate_key(&rest_for(&dir, &base), "k_old", immediate)
                .await
                .unwrap();
            assert_eq!(k.key_id, "k_new");
            assert_eq!(k.plaintext.as_deref(), Some("NewPlaintext1234"));
            assert_eq!(k.state, "active");
            assert!(k.ttl_at_fetch > RENEW_AHEAD);
            let rec = log.lock().unwrap();
            assert_eq!(rec[0].path, "/api/v1/receive/keys/k_old/rotate");
            let body: serde_json::Value = serde_json::from_str(&rec[0].body).unwrap();
            assert_eq!(
                body,
                serde_json::json!({ "immediate": immediate }),
                "body 恰 immediate 单字段（keys.go:190 形态）"
            );
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    /// create 自举腿：body {"type":"temp","ttl_seconds":600}（钳面内）；201 响应明文随行
    #[tokio::test]
    async fn create_key_bootstrap_body_and_parse() {
        let (base, log) = spawn_server(vec![(
            201,
            r#"{"key_id":"k_boot","type":"temp","prefix":"Boot","plaintext":"BootPlaintext99","expires_at":"2099-01-01T00:00:00Z"}"#.to_string(),
        )])
        .await;
        let dir = identity_dir("create", "tok-3");
        let k = create_key(&rest_for(&dir, &base), DEFAULT_TTL_TARGET)
            .await
            .unwrap();
        assert_eq!(k.key_id, "k_boot");
        assert_eq!(k.plaintext.as_deref(), Some("BootPlaintext99"));
        let rec = log.lock().unwrap();
        assert_eq!(rec[0].path, "/api/v1/receive/keys");
        let body: serde_json::Value = serde_json::from_str(&rec[0].body).unwrap();
        assert_eq!(
            body,
            serde_json::json!({ "type": "temp", "ttl_seconds": 600 })
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// ttl 钳面：ttl_target 30s（低于下限）→ 发 60；7200s → 发 3600（server 校验
    /// 60–3600，keys.go:70 逐字）
    #[tokio::test]
    async fn create_key_ttl_clamped_to_server_range() {
        for (target, expect) in [
            (Duration::from_secs(30), 60),
            (Duration::from_secs(7200), 3600),
        ] {
            let (base, log) = spawn_server(vec![(
                201,
                r#"{"key_id":"k","type":"temp","prefix":"P","plaintext":"Plain0000","expires_at":"2099-01-01T00:00:00Z"}"#.to_string(),
            )])
            .await;
            let dir = identity_dir("clmp", "tok");
            create_key(&rest_for(&dir, &base), target).await.unwrap();
            let rec = log.lock().unwrap();
            let body: serde_json::Value = serde_json::from_str(&rec[0].body).unwrap();
            assert_eq!(body["ttl_seconds"], expect);
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    /// 暂停桥静态面 + 明文缓存（G4 内存面）round-trip：带明文才产 payload 并入缓存；
    /// fetch 面（无明文）不覆写缓存
    #[test]
    fn pause_flag_and_plaintext_cache_round_trip() {
        assert!(!paused(), "缺省不暂停");
        set_paused(true);
        assert!(paused());
        set_paused(false);
        assert!(!paused());

        assert!(current_plaintext().is_none());
        let mut rotated = key(Duration::from_secs(600), "temp", "active");
        rotated.plaintext = Some("Plain".to_string());
        let payload = cache_and_payload(&rotated).expect("带明文 KeyState → payload");
        assert_eq!(payload.plaintext, "Plain");
        assert_eq!(payload.prefix, "AbCd");
        assert_eq!(current_plaintext().as_deref(), Some("Plain"));
        assert!(
            cache_and_payload(&key(Duration::ZERO, "temp", "active")).is_none(),
            "无明文 KeyState（fetch 面）不产 payload 不覆写缓存"
        );
        assert_eq!(current_plaintext().as_deref(), Some("Plain"));
    }

    /// ttl_remaining：过期时刻 → 零饱和（decide 即入窗）；坏 RFC3339 → Transport
    #[test]
    fn ttl_remaining_parse_and_saturation() {
        let past = "2020-01-01T00:00:00Z";
        assert_eq!(
            ttl_remaining(past, SystemTime::now()).unwrap(),
            Duration::ZERO
        );
        assert!(ttl_remaining("not-a-time", SystemTime::now()).is_err());
    }

    /// TTL 档换算（T4/F5 注入点）：None=DEFAULT_TTL_TARGET（600s 缺省）；分钟档×60
    ///（10min 档 = 600s 与旧 T1 常量同值——缺省行为零漂移的锚）
    #[test]
    fn ttl_target_from_settings_minutes_scale() {
        assert_eq!(
            ttl_target_from_settings(None),
            DEFAULT_TTL_TARGET,
            "None 档 = 600s 缺省（T1 行为零漂移）"
        );
        assert_eq!(
            ttl_target_from_settings(Some(10)),
            Duration::from_secs(600),
            "默认档 10min = 600s"
        );
        assert_eq!(
            ttl_target_from_settings(Some(1)),
            Duration::from_secs(60),
            "下限档 1min"
        );
        assert_eq!(
            ttl_target_from_settings(Some(60)),
            Duration::from_secs(3600),
            "上限档 60min（server create 校验面边缘，keys.go:70）"
        );
    }
}
