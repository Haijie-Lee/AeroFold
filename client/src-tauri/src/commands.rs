//! Tauri 命令面（U-C-01 T7，C-3）：**壳/核切分**——`*_command` 壳只解 dir（C-10
//! 解析序）+ 调内核；`*_core` 内核为纯逻辑（&reqwest::Client + &Path 注入），单测
//! 与 T10 live smoke 直调内核，不经 tauri 壳。
//!
//! CONVENTIONS（C-4 错误映射落点，集中此处禁散落）：`CmdError.code` 取码优先级——
//! 1. 服务端错误信封 `error` 字段**原样采用**（契约 §2.2 码唯一权威在服务端，禁本地改写）；
//! 2. 信封不可解析时的兜底表（仅传输面降级场景可达）：
//!    400→VALIDATION_FAILED / 401→DEVICE_AUTH_FAILED / 404→SESSION_NOT_FOUND /
//!    429→RATE_LIMITED / 其余（含 5xx 与非标码）→INTERNAL_ERROR。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::identity::{self, IdentityError};
// C-1 换票 wire 面单源 rest.rs（七段下沉 refresh 链时迁出；注册链同消费）
use crate::rest::{
    self, ChallengeRequest, ChallengeResponse, RestClient, RestError, ResumeStateFile,
    TokenRequest, TokenResponse,
};

/// C-4 逐字：`DeviceInfo{device_id, created}`（serde 字段名=JSON 形态）。
#[derive(Serialize, Debug)]
pub struct DeviceInfo {
    pub device_id: String,
    pub created: bool,
}

/// C-4 逐字：`CmdError{code, message}`（Serialize；前端消费 error.code 分支）。
/// 批 0 T2/C-3 扩 `retry_after_seconds`：仅信封携带（429）时序列化（skip_none——
/// 前端 TS 面按键缺席判定「无间隔」，不收 undefined/null 噪声）。
#[derive(Serialize, Debug)]
pub struct CmdError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub retry_after_seconds: Option<u64>,
}

impl CmdError {
    pub fn internal(message: impl Into<String>) -> Self {
        CmdError {
            code: "INTERNAL_ERROR".to_string(),
            message: message.into(),
            retry_after_seconds: None,
        }
    }
}

impl From<IdentityError> for CmdError {
    fn from(e: IdentityError) -> Self {
        // 身份损坏（Corrupt）按 C-10 必须显式上抛为可辨识错误——前端不得静默重注册
        match e {
            IdentityError::Corrupt(why) => CmdError {
                code: "IDENTITY_CORRUPT".to_string(),
                message: format!("identity file corrupt: {why}"),
                retry_after_seconds: None,
            },
            other => CmdError::internal(other.to_string()),
        }
    }
}

// ---- C-1 请求/响应体（端点表逐字键名） ----

#[derive(Serialize)]
struct RegisterRequest {
    public_key: String,
    platform: String,
    name: String,
}

#[derive(Deserialize)]
struct RegisterResponse {
    device_id: String,
    #[serde(default)]
    #[allow(dead_code)]
    // server_nonce 仅注册响应留痕；T7 链用 challenge 换新鲜 nonce（C-1：独立 challenge）
    server_nonce: String,
}

/// 注册链内核（C-3 签名逐字）：已注册短路返回 `created:false`（零出站）；否则走
/// C-1 全链 generate→register→challenge→sign→token→持久化→`created:true`。
/// 持久化 token = C-1 换票所得 device_token（C-10 identity.json 的 token 字段）。
pub async fn register_device_core(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
) -> Result<DeviceInfo, CmdError> {
    if let Some(existing) = identity::load_or_none(dir)? {
        return Ok(DeviceInfo {
            device_id: existing.device_id,
            created: false,
        });
    }
    let rest = RestClient::new(client.clone(), server);
    let mut id = identity::generate();
    // platform/name：OS 常量派生（≤64/≤128 合约内；幂等重注册同值覆盖无害）
    let reg: RegisterResponse = rest
        .post_json(
            "/api/v1/devices/register",
            &RegisterRequest {
                public_key: id.public_key_b64(),
                platform: std::env::consts::OS.to_string(),
                name: format!("aerofold-{}", std::env::consts::OS),
            },
            None,
        )
        .await
        .map_err(to_cmd_error)?;
    let ch: ChallengeResponse = rest
        .post_json(
            "/api/v1/devices/auth/challenge",
            &ChallengeRequest {
                device_id: &reg.device_id,
            },
            None,
        )
        .await
        .map_err(to_cmd_error)?;
    // C-1 字节序：签名串 = prefix + nonce 的 UTF-8（前缀常量单源 rest.rs，nonce.go:26 镜像）
    let signature = rest::sign_nonce(&id.secret_key, &ch.nonce);
    let tok: TokenResponse = rest
        .post_json(
            "/api/v1/devices/auth/token",
            &TokenRequest {
                device_id: &reg.device_id,
                nonce: &ch.nonce,
                signature: &signature,
            },
            None,
        )
        .await
        .map_err(to_cmd_error)?;
    id.device_id = reg.device_id;
    id.token = tok.device_token;
    id.server = server.to_string();
    id.save(dir)?;
    Ok(DeviceInfo {
        device_id: id.device_id,
        created: true,
    })
}

/// C-4 逐字：SessionInfo 字段镜像 server `sessionResponse` json tag
/// （server/internal/httpapi/sessions.go `type sessionResponse struct`，契约锚 C-4）。
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct SessionInfo {
    pub session_id: String,
    pub state: String,
    pub key_type: String,
    pub total_bytes: i64,
    pub transferred_bytes: i64,
    pub pause_reason: Option<String>,
    pub reject_reason: Option<String>,
    pub created_at: String,
    pub accepted_at: Option<String>,
    pub ended_at: Option<String>,
}

/// session_get 内核（T8 步骤 3b）：加载身份取 device_token → REST GET（Bearer）。
pub async fn session_get_core(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
    session_id: &str,
) -> Result<SessionInfo, CmdError> {
    let id = identity_or_missing(dir)?;
    let rest = RestClient::new(client.clone(), server);
    rest.get_json(&format!("/api/v1/sessions/{session_id}"), &id.token)
        .await
        .map_err(to_cmd_error)
}

/// session_get 壳（C-3 签名逐字）：需 app 解 dir 得 device_token。
#[tauri::command]
pub async fn session_get(
    server: String,
    session_id: String,
    app: tauri::AppHandle,
) -> Result<SessionInfo, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    session_get_core(&client, &dir, &server, &session_id).await
}

/// C-10 dir 解析序（壳层专用；keyring::start 后台循环同消费——七段起 authed 面
/// RestClient 需目录上下文）：`AEROFOLD_IDENTITY_DIR` env 优先（单测/T10 live
/// smoke 注入通道）→ `{app_data_dir}/aerofold`。
pub(crate) fn resolve_identity_dir(app: &tauri::AppHandle) -> Result<PathBuf, CmdError> {
    if let Ok(dir) = std::env::var("AEROFOLD_IDENTITY_DIR") {
        if !dir.is_empty() {
            return Ok(PathBuf::from(dir));
        }
    }
    use tauri::Manager;
    let base = app
        .path()
        .app_data_dir()
        .map_err(|e| CmdError::internal(e.to_string()))?;
    Ok(base.join("aerofold"))
}

/// 注册命令壳（C-3 签名逐字；app 为框架注入参）。
#[tauri::command]
pub async fn register_device(
    server: String,
    app: tauri::AppHandle,
) -> Result<DeviceInfo, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    register_device_core(&client, &dir, &server).await
}

/// RestError → CmdError（协议码映射唯一入口，审查 P3 修：presence.rs 复用本函数，
/// 禁他处再建 status→code 表）。批 0 T2/C-3：Status 臂透传信封 retry_after_seconds
///（429 面；None 时 serde skip——前端按缺席判定）。
pub(crate) fn to_cmd_error(e: RestError) -> CmdError {
    match e {
        RestError::Status {
            status,
            code,
            message,
            retry_after_seconds,
        } => CmdError {
            code: code.unwrap_or_else(|| fallback_code(status).to_string()),
            message: message.unwrap_or_else(|| format!("http {status}")),
            retry_after_seconds,
        },
        RestError::Transport(m) => CmdError::internal(m),
    }
}

fn fallback_code(status: u16) -> &'static str {
    match status {
        400 => "VALIDATION_FAILED",
        401 => "DEVICE_AUTH_FAILED",
        404 => "SESSION_NOT_FOUND",
        429 => "RATE_LIMITED",
        _ => "INTERNAL_ERROR",
    }
}

pub(crate) fn identity_or_missing(dir: &Path) -> Result<crate::identity::Identity, CmdError> {
    match identity::load_or_none(dir)? {
        Some(id) => Ok(id),
        None => Err(CmdError {
            // 本地态码（非契约码）：未注册即调 presence/session 的可辨识错误面
            code: "IDENTITY_MISSING".to_string(),
            message: "device not registered; call register_device first".to_string(),
            retry_after_seconds: None,
        }),
    }
}

// ---- U-C-03 T2（C-4）：发送命令三薄壳 + 身份/基址两只读命令 ----

/// 基址单源常量（C-4① 逐字）：Tauri 壳默认服务端；env `AEROFOLD_SERVER_URL` 可覆盖。
/// relay-usage 上报（send_engine C-5）同消费本解析——上报与前端同基址源。
pub const TAURI_DEFAULT_SERVER: &str = "https://203-0-113-10.sslip.io";

/// 基址解析单源（C-4①）：env 非空优先，回退常量。
pub fn server_base() -> String {
    server_base_from(std::env::var("AEROFOLD_SERVER_URL").ok())
}

/// env 输入分离出的纯函数：std::env 是全进程态，并行测试下 set_var 会互踩——
/// 只测纯函数，薄壳不测。
fn server_base_from(env_value: Option<String>) -> String {
    match env_value {
        Some(v) if !v.is_empty() => v,
        _ => TAURI_DEFAULT_SERVER.to_string(),
    }
}

/// get_server_base 壳（C-4①）：前端 rest.ts/ws.ts 基址归一的唯一 invoke 消费点。
#[tauri::command]
pub fn get_server_base() -> String {
    server_base()
}

/// token 读取面（C-4② 归一单源）：identity.json 既有加载（三分支语义，缺失/损坏
/// 显式报错，禁静默重建）。relay-usage 上报（C-5）与 get_device_token 命令同消费。
pub(crate) fn device_token(app: &tauri::AppHandle) -> Result<String, CmdError> {
    let dir = resolve_identity_dir(app)?;
    Ok(identity_or_missing(&dir)?.token)
}

/// get_device_token 壳（C-4②）：未注册 → IDENTITY_MISSING 可辨识错误，禁回退空
/// token——空 Bearer 只会在服务端劣化成 401，排障链断。
#[tauri::command]
pub fn get_device_token(app: tauri::AppHandle) -> Result<String, CmdError> {
    device_token(&app)
}

// ---- 2026-09-28 hotfix（send-gating）：pair/prepare 门控预检命令 ----
// 壳内 webview 跨源 + 服务端零 CORS 头 → TS fetch 对公网 base_url 确定性必挂
// （U-C-01 T9 判例，docs/learnings/2026-09-26），故门控轮询走本命令而非 apiFetch。

/// pair/prepare 请求体（契约端点表逐字单键；server pair.go pairPrepareRequest 同形）。
#[derive(Serialize)]
struct PairPrepareRequest<'a> {
    key: &'a str,
}

/// receiver 三元组（server pair.go pairReceiverIdent json tag 逐字；serde 默认
/// snake_case 同形，TS invoke.ts PairReceiverIdent 镜像）。
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct PairReceiverIdent {
    pub device_id: String,
    pub name: String,
    pub platform: String,
}

/// pair/prepare 响应（server pair.go pairPrepareResponse 六字段逐字；last_seen_at
/// 可空——TS PairPrepareResult 镜像）。
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct PairPrepareInfo {
    pub receiver: PairReceiverIdent,
    pub online: bool,
    pub last_seen_at: Option<String>,
    pub key_type: String,
    pub need_confirm: bool,
    pub allowed: bool,
}

/// pair_prepare 内核（七段切 authed 统一层）：预检只读（不下发凭证/不消耗密钥/
/// 不建会话——server pair.go:165 同口径）；无效/过期密钥 403 KEY_INVALID/KEY_EXPIRED
/// 由信封透传（CONVENTIONS 优先级 1）。401 死 token 的重签回写+单次重试由 rest.rs
/// 统一层承担（原三段手工分支收编，行为等价由单测 ⑭⑯ 锚定）。
pub async fn pair_prepare_core(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
    key: &str,
) -> Result<PairPrepareInfo, CmdError> {
    let rest = RestClient::with_identity(client.clone(), server, dir);
    rest.authed_post_json("/api/v1/pair/prepare", &PairPrepareRequest { key })
        .await
}

/// pair_prepare 壳：SendScreen 门控轮询消费。server 显式入参同 session_get 族判例
///（前端取值唯一源 get_server_base），AppHandle 壳不入单测。
#[tauri::command]
pub async fn pair_prepare(
    server: String,
    key: String,
    app: tauri::AppHandle,
) -> Result<PairPrepareInfo, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    pair_prepare_core(&client, &dir, &server, &key).await
}

// ---- 2026-09-28 hotfix（发起链二段）：pair 发起命令 ----
// onSend 实际发起链原走 TS apiFetch——壳内 webview 跨源 + 服务端零 CORS 头确定性
// 必挂（U-C-01 T9 判例，与一段门控同因），POST /api/v1/pair 整体迁入壳内。

/// pair 发起清单项（TS SenderFile 收窄三键；嵌套对象不经 Tauri 桥大小写映射，
/// serde 直解 snake_case 原形）。
#[derive(Deserialize, Debug)]
pub struct PairFileIn {
    pub rel_path: String,
    pub size: i64,
    pub abs_path: Option<String>,
}

/// /pair 文件项出站形（server pair.go pairFile 三键同形；hash 未算不送——Go 解码
/// 缺省即空串，TS 浏览器线同款两键）。
#[derive(Serialize)]
struct PairFileBody {
    rel_path: String,
    size: i64,
}

/// /pair 请求体（server pair.go pairRequest 键形；device_id 仅审计留痕不送——归属
/// 判定唯一权威是 Bearer 主体，TS 浏览器线同款；ipv6_enabled 照 TS 线送 true）。
#[derive(Serialize)]
struct PairRequest<'a> {
    key: &'a str,
    files: Vec<PairFileBody>,
    ipv6_enabled: bool,
}

/// 发起清单尺寸实测（store.ts「真实字节由 Rust 实测」纪律的发起点落位）：abs_path
/// 在档即 metadata().len 覆盖 TS 占位 0——服务端 validatePairFiles 拒 size≤0
///（pair.go:481），占位直送必 400；stat 失败（拾取后文件被移走）保留 TS 值走服务端
/// 400 同一错误面，不新增本地分支。
fn resolve_pair_files(files: &[PairFileIn]) -> Vec<PairFileBody> {
    files
        .iter()
        .map(|f| PairFileBody {
            rel_path: f.rel_path.clone(),
            size: f
                .abs_path
                .as_deref()
                .and_then(|p| std::fs::metadata(p).ok())
                .map(|m| m.len() as i64)
                .unwrap_or(f.size),
        })
        .collect()
}

/// Idempotency-Key（uuid v4 每击新生成）：幂等键语义 = 重放回放（防重放不防双击），
/// 每次点击新键合法即「新发起」；rand 0.8 已在档不引 uuid crate（热修零新依赖），
/// v4 版本/变体位按 RFC 4122 §4.1 钉位。
fn idempotency_key() -> String {
    use rand::RngCore;
    let mut b = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40; // version 4：高 4 位 = 0100
    b[8] = (b[8] & 0x3f) | 0x80; // variant：高 2 位 = 10
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13],
        b[14], b[15]
    )
}

/// pair 发起响应两态（契约 §3.5；server pair.go pairAcceptedResponse 恰
/// {"session_id"} 一键 / pairPendingResponse 四字段——pending 实文亦带 session_id
/// 且 UI 原 rest 行为两态同回填 sessionId，故两态均携带）。kind 内部 tag 供 TS
/// 联合类型判别。
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PairStartOutcome {
    Session {
        session_id: String,
    },
    Pending {
        session_id: String,
        expires_at: String,
        confirm_timeout_seconds: i64,
    },
}

/// 服务端两态原始形 → PairStartOutcome：判别键 = state，pending 三要素齐备才入
/// Pending 臂（缺任一按 Session 收敛——未知/缺字段形态不臆造）。
#[derive(Deserialize)]
struct PairStartRaw {
    session_id: String,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    expires_at: Option<String>,
    #[serde(default)]
    confirm_timeout_seconds: Option<i64>,
}

impl PairStartRaw {
    fn into_outcome(self) -> PairStartOutcome {
        match (
            self.state.as_deref(),
            self.expires_at,
            self.confirm_timeout_seconds,
        ) {
            (Some("pending"), Some(expires_at), Some(confirm_timeout_seconds)) => {
                PairStartOutcome::Pending {
                    session_id: self.session_id,
                    expires_at,
                    confirm_timeout_seconds,
                }
            }
            _ => PairStartOutcome::Session {
                session_id: self.session_id,
            },
        }
    }
}

/// /pair 单击出站（七段切 authed 统一层）：头值闭包**每击现生成**幂等键——401 重试
/// 按新发起出键（契约 §2.4 防重放不防双击；静态切片会让重试复用同键，单测 ⑮ 锚定）。
async fn pair_once(
    rest: &RestClient,
    key: &str,
    files: &[PairFileIn],
) -> Result<PairStartRaw, CmdError> {
    rest.authed_post_json_with_headers(
        "/api/v1/pair",
        &PairRequest {
            key,
            files: resolve_pair_files(files),
            ipv6_enabled: true,
        },
        || vec![("Idempotency-Key", idempotency_key())],
    )
    .await
}

/// pair 发起内核（七段切 authed 统一层）：REST POST /api/v1/pair；响应两态解析
/// PairStartOutcome。KEY_INVALID/RECEIVER_OFFLINE 等契约信封透传（CONVENTIONS 优先级
/// 1）；401 死 token 的重签回写+单次重试由统一层承担（单测 ⑮⑯ 锚定）。
pub async fn pair_core(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
    key: &str,
    files: &[PairFileIn],
) -> Result<PairStartOutcome, CmdError> {
    let rest = RestClient::with_identity(client.clone(), server, dir);
    let raw = pair_once(&rest, key, files).await?;
    Ok(raw.into_outcome())
}

/// pair 壳：SendScreen onSend 消费。server+key+清单三入参（清单必传——/pair 体
/// files 服务端强制非空且 size>0，占位 0 由壳内实测覆盖）；Bearer 同 pair_prepare
/// 形态，AppHandle 壳不入单测（⑤ 判例）。
#[tauri::command]
pub async fn pair(
    server: String,
    key: String,
    files: Vec<PairFileIn>,
    app: tauri::AppHandle,
) -> Result<PairStartOutcome, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    pair_core(&client, &dir, &server, &key, &files).await
}

// ---- 2026-09-28 hotfix（五段）：GET relay-offer 兜底拉取命令 ----
// WS connect.session_offer 双推间歇丢失（推送时刻连接断线重连中/宽容解析缺键落零值）
// → relayOffer 未就位 → SendBridge 闸不触发（host 引擎不起跑，双机实测两轮一挂）。
// 服务端 GET /api/v1/sessions/{id}/relay-offer 兜底通道（同形载荷、确定性派生重铸同
// sid）补位：onSend pair 成功后主动轮询拉取。

/// relay-offer 八字段载荷（server relayoffer/service.go OfferPayload json tag 逐字；
/// C.12 口径——出站事件与 GET 响应同形，TS invoke.ts RelayOfferInfo / store.ts
/// RelayOffer 同构镜像。expires_at = Go time.Time 默认 RFC3339 编组即字符串）。
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct RelayOfferInfo {
    pub session_id: String,
    pub sid: String,
    pub role: String,
    pub ticket: String,
    pub relay_urls: Vec<String>,
    pub stun_servers: Vec<String>,
    pub expires_at: String,
    pub rate_hint: i64,
}

/// fetch_relay_offer 内核（七段切 authed 统一层）：REST GET。pending/终态 409
/// SESSION_STATE_CONFLICT、非当事方 404、key 未配 503（纯文本面走信封兜底表→
/// INTERNAL_ERROR）均经信封透传（CONVENTIONS 优先级 1）——轮询调用方据 code 分诊
///（409/网络错续试、KEY_INVALID/SESSION_NOT_FOUND 停）；401 死 token 的重签回写+
/// 单次重试由统一层承担（单测 ⑱⑲ 锚定）。
pub async fn fetch_relay_offer_core(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
    session_id: &str,
) -> Result<RelayOfferInfo, CmdError> {
    let rest = RestClient::with_identity(client.clone(), server, dir);
    rest.authed_get_json(&format!("/api/v1/sessions/{session_id}/relay-offer"))
        .await
}

/// fetch_relay_offer 壳：SendScreen onSend 兜底轮询消费。server+session_id 入参同
/// session_get 族判例，AppHandle 壳不入单测（⑤ 判例）。
#[tauri::command]
pub async fn fetch_relay_offer(
    server: String,
    session_id: String,
    app: tauri::AppHandle,
) -> Result<RelayOfferInfo, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    fetch_relay_offer_core(&client, &dir, &server, &session_id).await
}

// ---- 2026-09-28 hotfix（十段）：accept/reject 命令 ----
// AwaitingConsentDialog 真路径（pair.request 开窗=纯壳内面；浏览器 demo 线恒不发
// pair.request）原走 rest.ts acceptSession/rejectSession apiFetch——壳内跨源必挂
//（U-C-01 T9 判例）。WS 鉴权帧修复后弹窗链复活，accept 腿必须同批迁壳内，否则
// 「弹窗弹了、接受必挂」。

/// reject 请求体（契约 §3.6 :130：reason 非空 ≤256——server rejectSessionRequest 同形；
/// accept 无业务 body，POST 空 JSON 对象即面）。
#[derive(Serialize)]
struct SessionRejectRequest<'a> {
    reason: &'a str,
}

/// session_accept 内核：POST /api/v1/sessions/{id}/accept → 200 {}（响应空对象即弃）。
/// 409 SESSION_STATE_CONFLICT（非 pending / 重击）/404/403 KEY_INVALID 信封透传——
/// 弹窗 Fix-1 闸（409=已 accepted 续走 offer 链）靠 code 判别；401 自愈统一层承担。
pub(crate) async fn session_accept_core(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
    session_id: &str,
) -> Result<(), CmdError> {
    let rest = RestClient::with_identity(client.clone(), server, dir);
    rest.authed_post_json::<serde_json::Value>(
        &format!("/api/v1/sessions/{session_id}/accept"),
        &serde_json::json!({}),
    )
    .await?;
    Ok(())
}

/// session_reject 内核：POST /api/v1/sessions/{id}/reject body {reason} → 200 {}。
/// 400 VALIDATION_FAILED（reason 空/超 256）信封透传。
pub(crate) async fn session_reject_core(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
    session_id: &str,
    reason: &str,
) -> Result<(), CmdError> {
    let rest = RestClient::with_identity(client.clone(), server, dir);
    rest.authed_post_json::<serde_json::Value>(
        &format!("/api/v1/sessions/{session_id}/reject"),
        &SessionRejectRequest { reason },
    )
    .await?;
    Ok(())
}

/// session_accept 壳：AwaitingConsentDialog「接受」消费。server+session_id 入参同
/// fetch_relay_offer 判例。
#[tauri::command]
pub async fn session_accept(
    server: String,
    session_id: String,
    app: tauri::AppHandle,
) -> Result<(), CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    session_accept_core(&client, &dir, &server, &session_id).await
}

/// session_reject 壳：AwaitingConsentDialog「拒绝」消费（reason 固定文案由 TS 面供给）。
#[tauri::command]
pub async fn session_reject(
    server: String,
    session_id: String,
    reason: String,
    app: tauri::AppHandle,
) -> Result<(), CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    session_reject_core(&client, &dir, &server, &session_id, &reason).await
}

/// session_complete 内核：POST /api/v1/sessions/{id}/completion body
/// {transferred_bytes} → 200 会话记录（UR-05：响应即弃——幂等面在服务端 D1，收端
/// 钩子失败静默不冒泡）；409 SESSION_STATE_CONFLICT（pending/paused 等门槛外态）/
/// 400 VALIDATION_FAILED 信封透传。
pub(crate) async fn session_complete_core(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
    session_id: &str,
    transferred_bytes: i64,
) -> Result<(), CmdError> {
    let rest = RestClient::with_identity(client.clone(), server, dir);
    rest.authed_post_json::<serde_json::Value>(
        &format!("/api/v1/sessions/{session_id}/completion"),
        &serde_json::json!({ "transferred_bytes": transferred_bytes }),
    )
    .await?;
    Ok(())
}

/// session_complete 壳：App.tsx session-done 臂消费（UR-05 T2；server+session_id+
/// transferred_bytes 入参同 session_reject 三件判例）。AppHandle 壳不入单测（⑤ 判例）。
#[tauri::command]
pub async fn session_complete(
    server: String,
    session_id: String,
    transferred_bytes: i64,
    app: tauri::AppHandle,
) -> Result<(), CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    session_complete_core(&client, &dir, &server, &session_id, transferred_bytes).await
}

// ---- U-P-03 T1：开机自启翻转（OS 注册项真源 + settings 镜像同步） ----

/// toggle_autostart 壳（U-P-03 T1/plan §4）：先翻 OS 自启注册项（tauri-plugin-autostart
/// ManagerExt 面；app 自有命令免 ACL——capabilities 仅管 core:/plugin: 面），成功后才
/// 落 settings.autostart 镜像（复用 settings::update load-modify-save 单源，禁全量覆写）。
/// 真源=OS 注册项：注册失败即整令上抛（CmdError::internal——全仓命令唯一错误落点，
/// 禁 String 面，彩排 F8），镜像不落；UI 侧不回滚翻转（同 strictDirect 判例，重进
/// 设置屏以壳内值归一）。AppHandle 壳不入单测（commands.rs tests ⑤⑥ 判例）。
#[tauri::command]
pub fn toggle_autostart(app: tauri::AppHandle, enabled: bool) -> Result<(), CmdError> {
    use tauri_plugin_autostart::ManagerExt;
    let outcome = if enabled {
        app.autolaunch().enable()
    } else {
        // P3 修（TODO row 39）：HKCU Run 值被外部清理时 delete_value 报 INTERNAL_ERROR
        // 且开关回弹——disable 前以 is_enabled 短路（值不在=已关，幂等 off）；
        // 镜像仍经尾部 settings::update 落 false（状态归一）
        if app
            .autolaunch()
            .is_enabled()
            .map_err(|e| CmdError::internal(e.to_string()))?
        {
            app.autolaunch().disable()
        } else {
            Ok(())
        }
    };
    outcome.map_err(|e| CmdError::internal(e.to_string()))?;
    crate::settings::update(&app, |s| s.autostart = Some(enabled))
        .map_err(|e| CmdError::internal(e.to_string()))?;
    Ok(())
}

// ---- U-C-03 T3（§9-2 裁定①）：WS 鉴权腿闭合 ----

/// WS 鉴权签名内核（§9-2 裁定①）：identity 私钥 ed25519 签名，前缀/编码**逐字复用
/// rest::sign_nonce 单源**——server httpapi/ws.go:186 验签串 = `CanonicalNoncePrefix+nonce`
/// 与 REST token 面同串、:137 base64.StdEncoding 与 B64 带填充同码（实文对照零漂移，
/// rest.rs/presence.rs 零改动；presence.rs challenge 签名本就同源）。
/// device_id 归属核对对齐 ws.go:183（nonceOwner != deviceID 即 4401）：前端误传他端
/// id 时在此显式拒绝，禁出「错主签名」让失败延迟到服务端 4401 才显形。
pub fn sign_ws_nonce_core(dir: &Path, device_id: &str, nonce: &str) -> Result<String, CmdError> {
    let id = identity_or_missing(dir)?;
    if device_id != id.device_id {
        return Err(CmdError {
            // 本地态码（非契约码）：与 IDENTITY_MISSING/IDENTITY_CORRUPT 同族
            code: "IDENTITY_MISMATCH".to_string(),
            message: "device_id does not match local identity".to_string(),
            retry_after_seconds: None,
        });
    }
    Ok(rest::sign_nonce(&id.secret_key, nonce))
}

/// sign_ws_nonce 壳（§9-2 裁定①）：ws.ts Tauri 分支鉴权帧签名唯一入口；浏览器分支
/// 保留 TS crypto.subtle 现状（client-mock 专形，demo 线零改动）。
#[tauri::command]
pub fn sign_ws_nonce(
    device_id: String,
    nonce: String,
    app: tauri::AppHandle,
) -> Result<String, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    sign_ws_nonce_core(&dir, &device_id, &nonce)
}

// ---- 2026-09-28 hotfix（十段）：WS 鉴权帧整帧命令 ----
// 原 ws.ts tauriAuthFrame 走 TS apiFetch POST challenge——壳内 webview 对公网 base 跨源
// 且服务端零 CORS 头，确定性必挂（U-C-01 T9 判例）→ WS 鉴权帧材料永远拿不到 → TS WS
// 永不完成鉴权 → pair.request/connect.session_offer 全收不到（弹窗不弹/引擎不起跑的
// 根因）。challenge 本就免鉴权（rest.rs post_json None 形态），签名材料在壳内
// identity——registerDevice 的注册职责与 WS 鉴权无关，整帧收编为单命令。

/// WS 鉴权帧三键（server httpapi/ws.go wsAuthFrame 实形：无 type/payload 信封的扁平
/// JSON；TS invoke.wsAuthFrame 逐字镜像）。G3：nonce/signature 只随本值走 Tauri 桥，
/// 禁日志。
#[derive(Serialize, Debug)]
pub struct WsAuthFrame {
    pub device_id: String,
    pub nonce: String,
    pub signature: String,
}

/// ws_auth_frame 内核：identity load（未注册 IDENTITY_MISSING——原 connectWS 的
/// ensureDevice 语义由本错误面承担，未注册用户应走引导，错误冒泡 ws.ts onerror 链）→
/// challenge 免鉴权取新鲜 nonce（服务端 nonce 单次消费，注册期 server_nonce 不可复用
/// ——presence.rs 同判例）→ sign_nonce 前缀/编码 rest.rs 单源。server 显式入参（单测
/// 注入面，壳用 server_base() 单源）。
pub(crate) async fn ws_auth_frame_core(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
) -> Result<WsAuthFrame, CmdError> {
    let id = identity_or_missing(dir)?;
    let rest = RestClient::new(client.clone(), server);
    let ch: ChallengeResponse = rest
        .post_json(
            "/api/v1/devices/auth/challenge",
            &ChallengeRequest {
                device_id: &id.device_id,
            },
            None,
        )
        .await
        .map_err(to_cmd_error)?;
    Ok(WsAuthFrame {
        device_id: id.device_id,
        signature: rest::sign_nonce(&id.secret_key, &ch.nonce),
        nonce: ch.nonce,
    })
}

/// ws_auth_frame 壳：ws.ts Tauri 分支鉴权帧唯一入口（原 registerDevice+apiFetch
/// challenge+sign_ws_nonce 三步收编为此单命令）。
#[tauri::command]
pub async fn ws_auth_frame(app: tauri::AppHandle) -> Result<WsAuthFrame, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    ws_auth_frame_core(&client, &dir, &server_base()).await
}

/// send_start 薄壳（C-4 逐字段 + C-5 T4 增 strict/stun_servers；参数经 Tauri 桥
/// camelCase↔snake_case）：cache_root 用 C-9 default_cache_root（与身份目录同 base
/// 派生）；组装逻辑全在 send_engine（壳/核切分同 U-C-01 判例，本壳零逻辑）。
#[allow(clippy::too_many_arguments)] // C-4 命令面参数逐字 + C-5 T4 增两参，禁为 lint 凑结构体改签名
#[tauri::command]
pub async fn send_start(
    app: tauri::AppHandle,
    session_id: String,
    ticket: String,
    relay_urls: Vec<String>,
    sid: String,
    rate_hint: Option<u16>,
    file_paths: Vec<String>,
    strict: bool,
    stun_servers: Vec<String>,
) -> Result<(), CmdError> {
    let cache_root = crate::send_engine::default_cache_root(&app);
    crate::send_engine::start_send(
        app,
        session_id,
        ticket,
        relay_urls,
        sid,
        rate_hint,
        file_paths,
        cache_root,
        strict,
        stun_servers,
    )
    .await
}

/// send_cancel 薄壳（C-4）：返回是否确有运行中会话被取消（幂等，无在册 false）。
/// RB-02 C3：显式取消=真终态——成功臂清 send-sessions 档（false=无在册不清）；
/// app 为框架注入参（F2：TS 调用面零改动）。
#[tauri::command]
pub fn send_cancel(app: tauri::AppHandle, session_id: String) -> bool {
    let cancelled = crate::send_engine::cancel_send(&session_id);
    if cancelled {
        crate::send_sessions::clear(&app, &session_id);
    }
    cancelled
}

/// send_status 薄壳（C-4）：idle|running|done——C-4 触发闸幂等判据，T3 消费。
#[tauri::command]
pub fn send_status(session_id: String) -> String {
    crate::send_engine::send_status(&session_id).to_string()
}

// ---- U-R-02 T1（C-2/C-4）：接收应答命令两薄壳 ----

/// answer_start 薄壳（C-2/C-4 逐字段）：recv_root 用 C-2 default_recv_root（优先级
/// 链 env AEROFOLD_RECV_DIR > settings.recv_dir > 默认，T4/C-5 钉序）；组装逻辑全在
/// recv_answer（壳/核切分同 send_start 判例，本壳零逻辑）。
#[allow(clippy::too_many_arguments)] // C-4 命令面参数逐字，禁为 lint 凑结构体改签名
#[tauri::command]
pub async fn answer_start(
    app: tauri::AppHandle,
    session_id: String,
    ticket: String,
    relay_urls: Vec<String>,
    sid: String,
    rate_hint: Option<u16>,
    strict: bool,
    stun_servers: Vec<String>,
) -> Result<(), CmdError> {
    let recv_root = crate::recv_answer::default_recv_root(&app);
    crate::recv_answer::answer_start(
        app,
        session_id,
        ticket,
        relay_urls,
        sid,
        rate_hint,
        strict,
        stun_servers,
        recv_root,
    )
    .await
}

/// answer_cancel 薄壳（C-4）：返回是否确有运行中会话被取消（幂等，无在册 false）。
#[tauri::command]
pub fn answer_cancel(session_id: String) -> bool {
    crate::recv_answer::cancel_answer(&session_id)
}

/// probe_counts 薄壳（U-R-02 T2，C-4）：探针接收器全局计数表读取（无会话/未登记 0；
/// shutdown 后条目保留——会话终态后仍可查终值，见 probe_responder registry 注）。
#[tauri::command]
pub fn probe_counts(session_id: String) -> u64 {
    crate::probe_responder::counts(&session_id)
}

// ---- presence 命令（T8）：状态镜像 + presence://status 事件广播 ----

/// T8 壳：AppHandle 适配 EventSink（C-3 切分的壳侧半）——镜像状态供
/// presence_status 读取 + 广播 `presence://status`（payload = PresenceInfo，
/// 前端 listen 同名；事件名字面量唯一出处在此适配壳）。
struct StatusSink {
    status: Arc<std::sync::Mutex<crate::presence::PresenceInfo>>,
    app: tauri::AppHandle,
}

impl crate::presence::EventSink for StatusSink {
    fn emit_status(&self, p: crate::presence::PresenceInfo) {
        *self.status.lock().unwrap() = p.clone();
        use tauri::Emitter;
        let _ = self.app.emit("presence://status", &p);
    }
}

struct PresenceHandle {
    server: String,
    abort: tokio::task::AbortHandle,
    status: Arc<std::sync::Mutex<crate::presence::PresenceInfo>>,
}

fn presence_state() -> &'static tokio::sync::Mutex<Option<PresenceHandle>> {
    static STATE: std::sync::OnceLock<tokio::sync::Mutex<Option<PresenceHandle>>> =
        std::sync::OnceLock::new();
    STATE.get_or_init(|| tokio::sync::Mutex::new(None))
}

/// presence_start 壳（C-3 签名逐字）：幂等——同 server 重入 Ok；异 server 换连接
/// （abort 旧循环再启新）。循环体错误只记录不上抛（伴生循环口径，sweeper 同判例）。
#[tauri::command]
pub async fn presence_start(server: String, app: tauri::AppHandle) -> Result<(), CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    let state = presence_state();
    let mut guard = state.lock().await;
    if let Some(h) = guard.as_ref() {
        if h.server == server {
            return Ok(());
        }
        h.abort.abort();
    }
    let status = Arc::new(std::sync::Mutex::new(crate::presence::PresenceInfo {
        online: false,
        since_unix: 0,
    }));
    let sink = Arc::new(StatusSink {
        status: status.clone(),
        app,
    });
    let core = crate::presence::PresenceCore::new(sink, crate::presence::HEARTBEAT_PROD);
    let server_for_task = server.clone();
    let task = tokio::spawn(async move {
        if let Err(e) = core.run(&client, &dir, &server_for_task).await {
            eprintln!("presence loop ended: {e:?}");
        }
    });
    *guard = Some(PresenceHandle {
        server,
        abort: task.abort_handle(),
        status,
    });
    Ok(())
}

/// presence_status 壳（C-3 签名逐字）：纯内存态，无需 app；未启动 = 恒离线
/// （since_unix 0 标记从未在线，区别于「曾在线后离线」）。
#[tauri::command]
pub async fn presence_status() -> Result<crate::presence::PresenceInfo, CmdError> {
    let state = presence_state();
    let guard = state.lock().await;
    Ok(match guard.as_ref() {
        Some(h) => h.status.lock().unwrap().clone(),
        None => crate::presence::PresenceInfo {
            online: false,
            since_unix: 0,
        },
    })
}

// ---- U-C-04 T1（C-1）设置读写 + U-R-03 T4（C-5/F5）接收目录/TTL 扩容 ----
// 写路径统一 load-modify-save（settings::update 单源）：每命令只覆写自己管的那一个
// 字段，其余字段原样保档（彩排 F5 实害形态 = 全量覆写抹 recv_dir，已在核侧堵死）。

/// get_settings 壳（C-1）：恒成功——settings 缺失/损坏静默回退 Default（容错语义
/// 与 identity 显式报错分域，理由注记在 settings.rs 模块头，禁互串）。
#[tauri::command]
pub fn get_settings(app: tauri::AppHandle) -> crate::settings::Settings {
    crate::settings::load(&app)
}

/// set_settings 壳（C-1 + T4/F5；RB-02 F7 改对象形 Option 双字段）：每个 Some 字段
/// 各走 update_with 单源覆写，**None 不覆写**（调用方只传自己管的字段——翻
/// auto_resume 不碰 strict_direct，不写「传当前值防覆写」冗余逻辑）；写失败 internal 上抛。
#[tauri::command]
pub fn set_settings(
    app: tauri::AppHandle,
    strict_direct: Option<bool>,
    auto_resume: Option<bool>,
) -> Result<crate::settings::Settings, CmdError> {
    crate::settings::update(&app, |s| {
        if let Some(v) = strict_direct {
            s.strict_direct = v;
        }
        if let Some(v) = auto_resume {
            s.auto_resume = v;
        }
    })
    .map_err(|e| CmdError::internal(e.to_string()))
}

/// get_recv_dir 壳（T4/C-5）：生效接收目录 = 优先级链解析（recv_answer
/// default_recv_root 单源：env AEROFOLD_RECV_DIR > settings.recv_dir > 默认）+
/// 惰性 create_dir_all（幂等，首次读取即建——「打开目录」与引擎落盘的前置面）；
/// 创建失败不阻断路径返回（显示优先；消费侧 open_recv_dir validate/引擎落盘各自
/// 显式报错，错误面在那里收口）。
#[tauri::command]
pub fn get_recv_dir(app: tauri::AppHandle) -> String {
    let dir = crate::recv_answer::default_recv_root(&app);
    let _ = std::fs::create_dir_all(&dir);
    dir.to_string_lossy().into_owned()
}

/// set_recv_dir 壳（T4/C-5）：dialog 所选目录持久化；先校验存在且目录
///（validate_recv_dir 单源——RECV_DIR_MISSING/NOT_DIR 可辨识码，dialog 只能选存在
/// 目录，此处防御绕行面），再 load-modify-save 落档 recv_dir。
#[tauri::command]
pub fn set_recv_dir(
    app: tauri::AppHandle,
    path: String,
) -> Result<crate::settings::Settings, CmdError> {
    validate_recv_dir(Path::new(&path))?;
    crate::settings::update(&app, |s| s.recv_dir = Some(path))
        .map_err(|e| CmdError::internal(e.to_string()))
}

/// set_key_ttl 壳（T4/C-5）：TTL 分钟档持久化；钳 [1,60]（server create 校验面
/// 60–3600s 的分钟域逐字换算，keys.go:70 同域——UI 下拉只出合法档，此处防御钳制）。
#[tauri::command]
pub fn set_key_ttl(
    app: tauri::AppHandle,
    minutes: u32,
) -> Result<crate::settings::Settings, CmdError> {
    crate::settings::update(&app, |s| s.key_ttl_minutes = Some(minutes.clamp(1, 60)))
        .map_err(|e| CmdError::internal(e.to_string()))
}

// ---- U-R-03 T1（C-2）：密钥轮换三命令 ----

/// key_rotate_now 壳（FR-3.6c 手动刷新；七段起走 authed 统一层——token 死不再致命，
/// 401 重签回写就地自愈，「立即刷新」按钮复活）：fetch current → rotate immediate=true
///（旧钥即刻 revoked）/无钥 create 自举；成功即更新内存明文缓存 + emit key-rotated
///（与后台轮换同一事件面，前端密钥卡 listen 单源）。明文经事件与缓存走（G4：返回值
/// 不带明文，复制面唯一入口 key_copy_current）。
#[tauri::command]
pub async fn key_rotate_now(app: tauri::AppHandle) -> Result<crate::keyring::KeyState, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    let rest_client = RestClient::with_identity(client, &server_base(), &dir);
    let current = crate::keyring::fetch_current(&rest_client).await?;
    let rotated = match &current {
        Some(k) => crate::keyring::rotate_key(&rest_client, &k.key_id, true).await,
        None => {
            // T4 接线（F5）：自举 create 的 TTL 与后台循环同源 settings.key_ttl_minutes
            let ttl = crate::keyring::ttl_target_from_settings(
                crate::settings::load(&app).key_ttl_minutes,
            );
            crate::keyring::create_key(&rest_client, ttl).await
        }
    }?;
    if let Some(payload) = crate::keyring::cache_and_payload(&rotated) {
        use tauri::Emitter;
        let _ = app.emit("key-rotated", &payload);
    }
    Ok(rotated)
}

/// key_copy_current 壳（FR-3.3 一键复制）：明文内存缓存单源读取（G4：不落盘不入
/// 日志；无钥 None——前端按无钥态呈现）。
#[tauri::command]
pub fn key_copy_current() -> Option<String> {
    crate::keyring::current_plaintext()
}

/// keyring_set_paused 壳（FR-3.6b 暂停桥）：App.tsx 在 incomingRequest/transferring
/// 时 invoke true；AtomicBool 静态单源在 keyring（纯置位，幂等）。
#[tauri::command]
pub fn keyring_set_paused(paused: bool) {
    crate::keyring::set_paused(paused);
}

/// pending_flash_set 壳（UR-04 T1 闪烁桥）：App.tsx 在 incomingRequest 在案时
/// invoke true；AtomicBool 静态单源在 lib.rs（keyring paused 同判例，纯置位幂等）。
#[tauri::command]
pub fn pending_flash_set(active: bool) {
    use std::sync::atomic::Ordering;
    crate::TRAY_PENDING.store(active, Ordering::Relaxed);
}

// ---- 2026-09-28 hotfix（七段 B）：接收端固定密钥槽位/生成接真 ----
// 槽位卡原为静态假数据（S1-S5 假行 + 「生成新密钥」按钮无 onClick）——本段接真：
// GET 列表投影 + POST type=fixed 生成（明文一次性回显，G3 纪律）。

/// 列表单页拉取量（server 上限 200，keys.go 钳制面；fixed 槽位上限 5、量级远小，
/// 单页足够，不追 cursor 分页——keyring.rs LIST 同判例）。
const KEYS_LIST_LIMIT: u32 = 200;

/// 固定密钥槽位投影（server keys.go keyListItem 七字段子集；契约文档 §3.3 载有
/// last_used_at 但 server 实文无此字段（keys.go:104-112）——投影不含，UI「最近使用」
/// 列恒 —，禁伪造）。
#[derive(Serialize, Debug, Clone)]
pub struct KeySlotInfo {
    pub key_id: String,
    pub r#type: String,
    pub prefix: String,
    pub state: String,
    pub created_at: String,
    pub expires_at: String,
}

/// 列表响应 wire（server keyListResponse：keys/cursor；rotated_from 本面不消费，
/// serde 默认忽略未知字段）。
#[derive(Deserialize)]
struct KeySlotListWire {
    #[serde(default)]
    keys: Vec<KeySlotWire>,
}

#[derive(Deserialize)]
struct KeySlotWire {
    key_id: String,
    r#type: String,
    #[serde(default)]
    prefix: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    expires_at: String,
}

/// keys_list 内核（七段 B）：GET /api/v1/receive/keys?limit=200 列表投影；全 type
/// 原样返回（fixed 过滤留给 UI——temp 钥归临时卡，Rust 不越权裁剪信息）。401 由
/// authed 统一层自愈。
pub(crate) async fn keys_list_core(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
) -> Result<Vec<KeySlotInfo>, CmdError> {
    let rest = RestClient::with_identity(client.clone(), server, dir);
    let list: KeySlotListWire = rest
        .authed_get_json(&format!("/api/v1/receive/keys?limit={KEYS_LIST_LIMIT}"))
        .await?;
    Ok(list
        .keys
        .into_iter()
        .map(|w| KeySlotInfo {
            key_id: w.key_id,
            r#type: w.r#type,
            prefix: w.prefix,
            state: w.state,
            created_at: w.created_at,
            expires_at: w.expires_at,
        })
        .collect())
}

/// keys_list 壳：ReceiveScreen 槽位卡挂载消费。server 显式入参同 session_get 族判例。
#[tauri::command]
pub async fn keys_list(
    server: String,
    app: tauri::AppHandle,
) -> Result<Vec<KeySlotInfo>, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    keys_list_core(&client, &dir, &server).await
}

/// keys_create_fixed 响应（server keyCreateResponse 五字段逐字，keys.go:35-41）；
/// plaintext 仅此一次回显——G3：只随本响应上抛 UI 一次性展示，禁落盘禁日志不 emit
/// 不进内存缓存（与 temp 轮换的 G4 缓存面无关：fixed 明文消费完即弃）。
/// Deserialize = wire 面（authed_post_json 解析响应），Serialize = Tauri 桥出站面。
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct KeyCreateFixedInfo {
    pub key_id: String,
    pub r#type: String,
    pub prefix: String,
    pub plaintext: String,
    pub expires_at: String,
}

/// keys_create_fixed 内核（七段 B）：POST /api/v1/receive/keys body 恰 `{"type":"fixed"}`
/// 单键——fixed 不得带 ttl_seconds（server keys.go:61 400 VALIDATION_FAILED 面）；
/// 槽位满 409 KEY_SLOT_LIMIT_REACHED 信封透传（FixedKeyMaxSlots=5，codec.go:22）。
pub(crate) async fn keys_create_fixed_core(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
) -> Result<KeyCreateFixedInfo, CmdError> {
    let rest = RestClient::with_identity(client.clone(), server, dir);
    rest.authed_post_json(
        "/api/v1/receive/keys",
        &serde_json::json!({ "type": "fixed" }),
    )
    .await
}

/// keys_create_fixed 壳：ReceiveScreen「+ 生成新密钥」onClick 消费（成功后 UI 一次性
/// 展示明文+复制，关闭即弃）。server 显式入参同 keys_list 判例。
#[tauri::command]
pub async fn keys_create_fixed(
    server: String,
    app: tauri::AppHandle,
) -> Result<KeyCreateFixedInfo, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    keys_create_fixed_core(&client, &dir, &server).await
}

// ---- 2026-09-28 hotfix（十段）：白名单卡命令三件 ----
// ReceiveScreen AllowlistCardLive 原走 rest.ts 三封装 apiFetch——壳内 webview 对公网
// base 跨源确定性必挂（U-C-01 T9 判例，GUI 白名单卡「TypeError: Failed to fetch」
// 实证），整面迁壳内 authed 统一层（401 自愈同 keys_list 判例）。

/// 白名单条目（server allowlist.go allowlistEntry 四 json tag 逐字；TS
/// AllowlistEntryInfo 镜像。last_delivered_at 可空——无投递 null，禁伪造）。
#[derive(Serialize, Debug, Clone)]
pub struct AllowlistEntryInfo {
    pub sender_device_id: String,
    pub fingerprint: String,
    pub created_at: String,
    pub last_delivered_at: Option<String>,
}

/// 列表响应（server allowlistListResponse 两键逐字）。
#[derive(Serialize, Debug)]
pub struct AllowlistListResult {
    pub entries: Vec<AllowlistEntryInfo>,
    pub cursor: String,
}

/// 列表 wire 面（serde 默认忽略未知键；default 兜空列表/空游标）。
#[derive(Deserialize)]
struct AllowlistListWire {
    #[serde(default)]
    entries: Vec<AllowlistEntryWire>,
    #[serde(default)]
    cursor: String,
}

#[derive(Deserialize)]
struct AllowlistEntryWire {
    sender_device_id: String,
    #[serde(default)]
    fingerprint: String,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    last_delivered_at: Option<String>,
}

/// POST body（server allowlistAddRequest 两键逐字——fingerprint 键名是
/// public_key_fingerprint，与列表响应的 fingerprint 键名不同，禁混用）。
#[derive(Serialize)]
struct AllowlistAddRequest<'a> {
    sender_device_id: &'a str,
    public_key_fingerprint: &'a str,
}

/// allowlist_list 内核：GET /api/v1/allowlist（keyset 分页 cursor 透传，空 = 首页）。
/// cursor 字母表（RFC3339Nano + 逗号 + device_id）均为 RFC3986 query 合法字符，原样
/// 拼接免编码（rest.ts encodeURIComponent 为防御性等价面）；limit 缺省 50 服务端
/// 单源，不本地覆写。
pub(crate) async fn allowlist_list_core(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
    cursor: &str,
) -> Result<AllowlistListResult, CmdError> {
    let rest = RestClient::with_identity(client.clone(), server, dir);
    let path = if cursor.is_empty() {
        "/api/v1/allowlist".to_string()
    } else {
        format!("/api/v1/allowlist?cursor={cursor}")
    };
    let list: AllowlistListWire = rest.authed_get_json(&path).await?;
    Ok(AllowlistListResult {
        entries: list
            .entries
            .into_iter()
            .map(|w| AllowlistEntryInfo {
                sender_device_id: w.sender_device_id,
                fingerprint: w.fingerprint,
                created_at: w.created_at,
                last_delivered_at: w.last_delivered_at,
            })
            .collect(),
        cursor: list.cursor,
    })
}

/// allowlist_add 内核：POST /api/v1/allowlist → 201 {}（响应空对象即弃）。400
/// VALIDATION_FAILED（id 空/字符集坏/fingerprint 非 64 hex 小写）信封透传——前端表单
/// 先行校验文案逐字对齐 allowlist.go 400 面，此处为防绕行第二道。
pub(crate) async fn allowlist_add_core(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
    sender_device_id: &str,
    fingerprint: &str,
) -> Result<(), CmdError> {
    let rest = RestClient::with_identity(client.clone(), server, dir);
    rest.authed_post_json::<serde_json::Value>(
        "/api/v1/allowlist",
        &AllowlistAddRequest {
            sender_device_id,
            public_key_fingerprint: fingerprint,
        },
    )
    .await?;
    Ok(())
}

/// allowlist_delete 内核：DELETE /api/v1/allowlist/{sender_device_id} → 200 {}（幂等，
/// 无 404 面——server Remove 0 行亦成功）。路径段字符集由 server 400 兜底（本命令唯一
/// 消费方 AllowlistCardLive 表单已先行校验 [A-Za-z0-9_-]）。
pub(crate) async fn allowlist_delete_core(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
    sender_device_id: &str,
) -> Result<(), CmdError> {
    let rest = RestClient::with_identity(client.clone(), server, dir);
    rest.authed_delete_json::<serde_json::Value>(&format!("/api/v1/allowlist/{sender_device_id}"))
        .await?;
    Ok(())
}

/// allowlist_list 壳：AllowlistCardLive loadPage 消费。server 显式入参同 keys_list 判例。
#[tauri::command]
pub async fn allowlist_list(
    server: String,
    cursor: String,
    app: tauri::AppHandle,
) -> Result<AllowlistListResult, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    allowlist_list_core(&client, &dir, &server, &cursor).await
}

/// allowlist_add 壳：AllowlistCardLive「录入」submit 消费。
#[tauri::command]
pub async fn allowlist_add(
    server: String,
    sender_device_id: String,
    fingerprint: String,
    app: tauri::AppHandle,
) -> Result<(), CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    allowlist_add_core(&client, &dir, &server, &sender_device_id, &fingerprint).await
}

/// allowlist_delete 壳：AllowlistCardLive 行内「确认移除」消费。
#[tauri::command]
pub async fn allowlist_delete(
    server: String,
    sender_device_id: String,
    app: tauri::AppHandle,
) -> Result<(), CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    allowlist_delete_core(&client, &dir, &server, &sender_device_id).await
}

// ---- U-R-03 T3（C-4/F9）：打开接收目录 ----

/// 路径校验（F9：白名单校验=必须存在且目录，缺一即本地态码可辨识上抛——错误码族
/// 与 IDENTITY_* 同列，非契约码）。message 含路径仅供诊断，前端只消费 code（G4 面
/// 同口径：路径不入 UI 态）。
pub(crate) fn validate_recv_dir(dir: &Path) -> Result<(), CmdError> {
    if !dir.exists() {
        return Err(CmdError {
            code: "RECV_DIR_MISSING".to_string(),
            message: format!("receive dir does not exist: {}", dir.display()),
            retry_after_seconds: None,
        });
    }
    if !dir.is_dir() {
        return Err(CmdError {
            code: "RECV_DIR_NOT_DIR".to_string(),
            message: format!("receive dir is not a directory: {}", dir.display()),
            retry_after_seconds: None,
        });
    }
    Ok(())
}

/// 打开目录内核（F9）：校验通过后 explorer 拉起（#[cfg(windows)] 守卫——非
/// windows 编译面保留校验腿，spawn 臂裁剪）。explorer 以异步 spawn 不等待：
/// 资源管理器窗口生命周期与命令面解耦。
pub fn open_recv_dir_core(dir: &Path) -> Result<(), CmdError> {
    validate_recv_dir(dir)?;
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(dir)
            .spawn()
            .map_err(|e| CmdError::internal(format!("explorer spawn failed: {e}")))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Err(CmdError::internal(
            "open_recv_dir is only supported on windows",
        ))
    }
}

/// open_recv_dir 壳（C-4/F9 + T4/C-5 接线）：目录源 = recv 根优先级链（recv_answer
/// default_recv_root：env AEROFOLD_RECV_DIR > settings.recv_dir > 默认——T4 起
/// settings.recv_dir 已入链，原「T4 前临时口径」注记作废）。
#[tauri::command]
pub fn open_recv_dir(app: tauri::AppHandle) -> Result<(), CmdError> {
    let dir = crate::recv_answer::default_recv_root(&app);
    open_recv_dir_core(&dir)
}

// ---- U-C-04 T2（C-4）：WS connect.candidates 帧转发 ----

/// punch_peer_candidates 壳（C-4）：ws.ts dispatch 的 connect.candidates 帧
/// {session_id, candidates} 转发 strict_direct 候选缓冲（pending 表/mpsc 双结构，
/// 路由语义在 strict_direct 模块头）；session_id 校验/批形状解析失败 internal 上抛
/// （帧面无回执通道——ws 坏帧由调用方 console 归因，此处 Err 仅 Tauri 桥回执面）。
#[tauri::command]
pub fn punch_peer_candidates(
    session_id: String,
    candidates: serde_json::Value,
) -> Result<(), CmdError> {
    crate::strict_direct::push_peer_candidates(&session_id, candidates).map_err(CmdError::internal)
}

// ---- 2026-09-28 hotfix（十一段）：诊断文件日志命令 ----
// 弹窗链五轮热修后仍间歇不通，需要决定性观测数据：前端埋点（ws/dialog/backstop 节点）
// 统一经本命令 append 落盘，替代转瞬即逝的 webview console。G4/G3 红线：调用方责任
// 不传凭据——ws 帧的 ticket/token/nonce/signature 禁入本命令（埋点处只记类型名与
// 长度/sid 前 8），本函数零脱敏面、防线在埋点调用侧。

/// 单行上限（字符数）：诊断行只承载事件名与短标识，防误传 payload 撑爆日志。
const DIAG_LINE_MAX_CHARS: usize = 500;
/// 轮转阈值：超 512KB 清空重写（诊断日志不追史，防长驻接收端无限膨胀占盘）。
const DIAG_ROTATE_BYTES: u64 = 512 * 1024;

/// 诊断日志路径（任务钉：`%LOCALAPPDATA%/com.aerofold.app/aerofold-debug.log`）——
/// app_local_data_dir 在 Windows 恰解析为 LOCALAPPDATA + identifier（tauri.conf.json
/// `com.aerofold.app` 实文），比手读 env LOCALAPPDATA 跨平台且免空值分支。
fn diag_log_path(app: &tauri::AppHandle) -> Result<PathBuf, CmdError> {
    use tauri::Manager;
    Ok(app
        .path()
        .app_local_data_dir()
        .map_err(|e| CmdError::internal(e.to_string()))?
        .join("aerofold-debug.log"))
}

/// SystemTime → RFC3339 UTC（`2026-09-28T12:34:56Z`）：time crate 刻意只开
/// std+parsing（Cargo.toml 注记禁拉格式化面），零新依赖纪律下手算 civil 日
///（Howard Hinnant civil_from_days 反演，纯整数运算，单测 ㉗ 钉已知时刻）。
fn rfc3339_from_unix(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (h, mi, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // 1970-01-01 = day 0；z 平移到 0000-03-01 纪元后按 400 年周期取模
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

fn rfc3339_now() -> String {
    rfc3339_from_unix(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    )
}

/// diag_trace 内核（壳/核切分同族判例，纯 Path 注入可单测）：目录不存在则建 →
/// 超 512KB 轮转清空 → append 单行 `[RFC3339] msg`（超 500 字符截断）。IO 失败
/// 显式 Result 上抛——吞错误会让「日志通道自身坏了」不可观测，shell 层再降级。
pub(crate) fn diag_trace_core(dir: &Path, msg: &str) -> Result<(), CmdError> {
    std::fs::create_dir_all(dir).map_err(|e| CmdError::internal(e.to_string()))?;
    let path = dir.join("aerofold-debug.log");
    if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > DIAG_ROTATE_BYTES {
        // 轮转失败不阻断本行写入（append 打开时旧内容语义已无关紧要）
        let _ = std::fs::write(&path, b"");
    }
    // 按字符截断（非字节）：中英混排埋点文案不得劈出非法 UTF-8
    let line: String = if msg.chars().count() > DIAG_LINE_MAX_CHARS {
        msg.chars().take(DIAG_LINE_MAX_CHARS).collect()
    } else {
        msg.to_string()
    };
    use std::io::Write as _;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| CmdError::internal(e.to_string()))?;
    writeln!(f, "[{}] {}", rfc3339_now(), line).map_err(|e| CmdError::internal(e.to_string()))?;
    Ok(())
}

/// diag_trace 壳：前端埋点唯一落盘通道（fire-and-forget——诊断通道自身失败静默，
/// 禁在弹窗链排障现场制造新错误面；调用方 invoke 不 await 不 catch 亦可）。
#[tauri::command]
pub fn diag_trace(app: tauri::AppHandle, msg: String) {
    if let Ok(dir) = diag_log_path(&app) {
        let _ = diag_trace_core(&dir, &msg);
    }
}

/// 契约 §3.8 11 字段逐字镜像（serde 不改名；path_type/accepted_at/ended_at 可空）。
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct HistoryItem {
    pub session_id: String,
    pub role: String,
    pub peer_device_id: String,
    pub key_type: String,
    pub state: String,
    pub path_type: Option<String>,
    pub total_bytes: i64,
    pub transferred_bytes: i64,
    pub created_at: String,
    pub accepted_at: Option<String>,
    pub ended_at: Option<String>,
}

/// 契约 §3.8 信封：next_cursor 无更多页为 null。
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct HistoryPage {
    pub items: Vec<HistoryItem>,
    pub next_cursor: Option<String>,
}

/// 核：GET /api/v1/history（统一层 401 重签内建）；cursor 编码单点在此（D3）。
pub(crate) async fn history_list_core(
    client: reqwest::Client,
    dir: &std::path::Path,
    server: &str,
    cursor: Option<&str>,
    limit: Option<u32>,
) -> Result<HistoryPage, CmdError> {
    let rest = RestClient::with_identity(client, server, dir);
    // q 限幅于块内先 drop 再 await：Serializer 非 Send，跨 await 持有会毒化
    // tauri 命令 future 的 Send 约束（编译实证）
    let path = {
        let mut q = url::form_urlencoded::Serializer::new(String::new());
        if let Some(c) = cursor {
            q.append_pair("cursor", c);
        }
        q.append_pair("limit", &limit.unwrap_or(50).to_string());
        format!("/api/v1/history?{}", q.finish())
    };
    rest.authed_get_json::<HistoryPage>(&path).await
}

/// 壳：Tauri 命令注册面（取件三行与 keys_list 判例逐字同形）。
#[tauri::command]
pub async fn history_list(
    app: tauri::AppHandle,
    server: String,
    cursor: Option<String>,
    limit: Option<u32>,
) -> Result<HistoryPage, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    history_list_core(client, &dir, &server, cursor.as_deref(), limit).await
}

// ---- UR-03 T1（D2）：本机 device_id 只读快照 ----

/// 本机 device_id 只读快照（identity.json 缺失/损坏 → None；禁触发注册副作用——
/// 侧栏显示面专用，与 register_device 的注册语义严格分离）。
pub(crate) fn device_id_get_core(dir: &std::path::Path) -> Option<String> {
    crate::identity::load_or_none(dir)
        .ok()
        .flatten()
        .map(|id| id.device_id)
}

/// 壳：Tauri 命令注册面。
#[tauri::command]
pub async fn device_id_get(app: tauri::AppHandle) -> Result<Option<String>, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    Ok(device_id_get_core(&dir))
}

// ---- UC-04 A 档 T2（C2/C1）：待续收枚举 + resume-state 上报 ----

/// 待续收单文件投影（aerofold-recv T1 `PartFileState` 同构出站面；serde camelCase
/// 桥面——invoke.ts `PendingRecvFile` 同形镜像；bitmap_ranges 保持 (idx,crc) 数组对
/// 原样透传，禁合并）。
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PendingRecvFileState {
    pub file_id: u8,
    pub name: String,
    pub size: u64,
    pub contiguous_offset: u64,
    pub bitmap_ranges: Vec<(u32, u32)>,
    pub verified_ok: bool,
}

/// 待续收单会话投影（aerofold-recv T1 `PartSessionSummary` 同构出站面）。
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PendingRecvSession {
    pub session_id: String,
    pub files: Vec<PendingRecvFileState>,
}

/// pending_recv_list 内核（UC-04 T2/C2）：recv root 磁盘枚举（aerofold-recv
/// list_part_sessions）→ 逐会话 session_get 过滤 → 只留服务端态 paused（防御条款：
/// 「磁盘有残片 ∧ 服务端 paused」双条件，非 paused 不进列表）。单会话查询失败只跳过
/// 该会话留痕（G3：sid 截 8）——陈旧磁盘目录（服务端已清）不许拖死整表，与 T1
/// 「损坏目录跳过」同判。
pub(crate) async fn pending_recv_list_core(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
    recv_root: &Path,
) -> Result<Vec<PendingRecvSession>, CmdError> {
    let parts = aerofold_recv::list_part_sessions(recv_root)
        .map_err(|e| CmdError::internal(e.to_string()))?;
    let mut out = Vec::new();
    for p in parts {
        match session_get_core(client, dir, server, &p.session_id).await {
            Ok(info) if info.state == "paused" => out.push(PendingRecvSession {
                session_id: p.session_id,
                files: p
                    .files
                    .into_iter()
                    .map(|f| PendingRecvFileState {
                        file_id: f.file_id,
                        name: f.name,
                        size: f.size,
                        contiguous_offset: f.contiguous_offset,
                        bitmap_ranges: f.bitmap_ranges,
                        verified_ok: f.verified_ok,
                    })
                    .collect(),
            }),
            Ok(_) => {}
            Err(e) => eprintln!(
                // G3：只打 code 不打 message——Transport 臂 message 含 reqwest URL
                //（…/sessions/{sid}），原样打会把全量 sid 带进日志（review P1）
                "pending_recv_list: skip {}…: {}",
                p.session_id.chars().take(8).collect::<String>(),
                e.code
            ),
        }
    }
    Ok(out)
}

/// pending_recv_list 壳：InboxScreen 待续收表消费。server 取 server_base() 单源
///（前端零 server 入参，ws_auth_frame 判例）；recv_root 与 answer_start 同源
/// default_recv_root（plan §4-T2 钉定，禁另起派生）。
#[tauri::command]
pub async fn pending_recv_list(app: tauri::AppHandle) -> Result<Vec<PendingRecvSession>, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    let recv_root = crate::recv_answer::default_recv_root(&app);
    pending_recv_list_core(&client, &dir, &server_base(), &recv_root).await
}

/// send_session_paths 壳（RB-02 C3 读面，pending_recv_list 薄壳同形态）：跨重启取
/// 持久化 file_paths（缺档/空=None——TS 面 null，同 lastSendPaths null 判例）；
/// 恒 Ok——容错内卷 settings 域（读失败不得阻断续传入口渲染）。
#[tauri::command]
pub fn send_session_paths(
    app: tauri::AppHandle,
    session_id: String,
) -> Result<Option<Vec<String>>, CmdError> {
    Ok(crate::send_sessions::paths(&app, &session_id))
}

/// send_session_list 壳（RB-02 C3 读面）：持久化条目清单（[session_id,
/// updated_at_unix][] 二元组数组，时间倒序；SenderHistoryScreen 渲染门控消费）；
/// 恒 Ok——容错内卷同上。
#[tauri::command]
pub fn send_session_list(app: tauri::AppHandle) -> Result<Vec<(String, i64)>, CmdError> {
    Ok(crate::send_sessions::list(&app))
}

/// resume-state 入参（aerofold-recv T1 `PartFileState` 同构入站面；serde camelCase
/// 桥面——invoke.ts `resumeState` 薄层做 snake→camel 映射后直传）。name/size 随同构
/// 面透传（前端零变换回传 pendingRecvList 行），wire 四键在 core 侧摘取。
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PartFileStateIn {
    pub file_id: u8,
    #[allow(dead_code)] // 同构直传面：桥面携带、wire 不消费（防 never-read 告警）
    pub name: String,
    #[allow(dead_code)] // 同上
    pub size: u64,
    pub contiguous_offset: i64,
    pub bitmap_ranges: Vec<[u64; 2]>,
    pub verified_ok: bool,
}

/// resume_state 内核（UC-04 T2/C1）：逐文件串行 POST resume-state（§3 裁定 2——
/// 端点单文件粒度，零服务端改动）。任一失败整体 Err 带「第 N 个文件 + 错误原文」
///（code 保服务端契约码原样，CONVENTIONS 优先级 1）；已成功文件不回滚（服务端
/// transferring 态幂等可重入，sessions.go:626 状态门含 transferring）。
pub(crate) async fn resume_state_core(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
    session_id: &str,
    files: &[PartFileStateIn],
) -> Result<(), CmdError> {
    let rest = RestClient::with_identity(client.clone(), server, dir);
    for (i, f) in files.iter().enumerate() {
        // file_id 桥面 u8 → wire string（服务端 resumeStateRequest.FileID 为 string，
        // sessions.go:456-461 逐字；M1 不查表校验）
        rest.resume_state(
            session_id,
            &ResumeStateFile {
                file_id: f.file_id.to_string(),
                contiguous_offset: f.contiguous_offset,
                bitmap_ranges: f.bitmap_ranges.clone(),
                verified_ok: f.verified_ok,
            },
        )
        .await
        .map_err(|e| CmdError {
            code: e.code,
            message: format!("第 {} 个文件 resume-state 上报失败：{}", i + 1, e.message),
            retry_after_seconds: None, // C-3 逐字：字面构造点补 None（e 已部分移走，不透传）
        })?;
    }
    Ok(())
}

/// resume_state 壳：InboxScreen「继续」消费。server 取 server_base() 单源（同
/// pending_recv_list 判例）。
#[tauri::command]
pub async fn resume_state(
    app: tauri::AppHandle,
    session_id: String,
    files: Vec<PartFileStateIn>,
) -> Result<(), CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    resume_state_core(&client, &dir, &server_base(), &session_id, &files).await
}

// ---- 批 0 T1：发送页文件清单大小 stat 回填（file_stats 命令面）----

/// 单文件 stat 投影（批 0 T1/C-1 逐字：serde 字段名 = JSON 键 path/size）；
/// size=None 表 stat 失败（文件已删/不可读）——前端按 null 过滤，留 0 B 与现行为
/// 一致，禁伪造数值。
#[derive(Serialize, Debug, PartialEq)]
pub struct FileStat {
    pub path: String,
    pub size: Option<u64>,
}

/// file_stats 内核（批 0 T1/C-2）：纯同步逐路径 std::fs::metadata（Option 组合子
/// 收敛失败面，禁 unwrap——stat 失败即 None 原样透传）；顺序与输入一致（SendScreen
/// 按 abs_path 对位回填，乱序即错位），零出站。
pub(crate) fn file_stats_core(paths: &[String]) -> Vec<FileStat> {
    paths
        .iter()
        .map(|p| FileStat {
            path: p.clone(),
            size: std::fs::metadata(p).ok().map(|m| m.len()),
        })
        .collect()
}

/// file_stats 壳：SendScreen dialog/drop 双站点回填消费。恒 Ok——单路径 stat 失败
/// 已折为 size=None，无整体错误面（C-2 逐字）。
#[tauri::command]
pub async fn file_stats(paths: Vec<String>) -> Result<Vec<FileStat>, CmdError> {
    Ok(file_stats_core(&paths))
}

// ---- 批 0 T4：待命页暂停接收卡接真（GET/PATCH /me 命令面）----

/// C-7 逐字：MeInfo 五键镜像 server me.go meResponse（GET/PATCH /me 200 同形——
/// PATCH 端点 RETURNING 全形状，:140-143；serde 字段名 = JSON 键）。
#[derive(Serialize, serde::Deserialize, Debug, PartialEq)]
pub struct MeInfo {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub receiving_paused: bool,
    pub created_at: String,
}

/// get_me 内核（批 0 T4/C-8 签名逐字）：with_identity + authed_get_json——401 死
/// token 刷新链经 authed_send 既有面继承，本内核零自建刷新分支。
pub(crate) async fn get_me_core(
    client: &reqwest::Client,
    dir: &Path,
    base: &str,
) -> Result<MeInfo, CmdError> {
    let rest = RestClient::with_identity(client.clone(), base, dir);
    rest.authed_get_json("/api/v1/devices/me").await
}

/// me_set_receiving_paused 内核（批 0 T4/C-8 签名逐字）：authed PATCH——body 恒
/// `{"receiving_paused": <bool>}` 单键（me.go patchMeHandler 未知字段/全缺 400 面，
/// 禁捎带 name）；成功响应 = RETURNING 全形状 MeInfo。
pub(crate) async fn me_set_receiving_paused_core(
    client: &reqwest::Client,
    dir: &Path,
    base: &str,
    paused: bool,
) -> Result<MeInfo, CmdError> {
    let rest = RestClient::with_identity(client.clone(), base, dir);
    rest.authed_patch_json(
        "/api/v1/devices/me",
        &serde_json::json!({ "receiving_paused": paused }),
    )
    .await
}

/// get_me 壳：ReceiveScreen 暂停卡读面消费。server 取 server_base() 单源（resume_state
/// 壳判例，前端零 server 入参）。
#[tauri::command]
pub async fn get_me(app: tauri::AppHandle) -> Result<MeInfo, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    get_me_core(&client, &dir, &server_base()).await
}

/// me_set_receiving_paused 壳：ReceiveScreen 暂停卡写面消费。server 取 server_base()
/// 单源（同上判例）。
#[tauri::command]
pub async fn me_set_receiving_paused(
    app: tauri::AppHandle,
    paused: bool,
) -> Result<MeInfo, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    me_set_receiving_paused_core(&client, &dir, &server_base(), paused).await
}

#[cfg(test)]
pub(crate) mod test_http {
    //! 手卷 HTTP/1.1 应答器（T7 步骤 3：禁新 dev 依赖）：逐连接收一请求回一响应
    //! （按 responses 序，耗尽即停收）；recorded.len() = 已 accept 连接数（零出站
    //! 负向断言的计数面）。T8 presence 测试复用（challenge 腿）。

    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    #[derive(Debug, Clone)]
    pub struct Recorded {
        pub path: String,
        pub body: String,
        /// 原始请求头块（含请求行）：发起链 Idempotency-Key/Bearer 头断言面
        ///（pair 发起测试新增；既有测试只读 path/body 零涟漪）。
        pub head: String,
    }

    pub type Log = Arc<Mutex<Vec<Recorded>>>;

    pub async fn spawn_server(responses: Vec<(u16, String)>) -> (String, Log) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        tokio::spawn(serve(listener, responses, log.clone()));
        (format!("http://{addr}"), log)
    }

    async fn serve(listener: TcpListener, responses: Vec<(u16, String)>, log: Log) {
        for (status, body) in responses {
            let (mut stream, _) = match listener.accept().await {
                Ok(x) => x,
                Err(_) => return,
            };
            // accept 即计数（连接本身即「出站」证据；读失败时占位保留）
            log.lock().unwrap().push(Recorded {
                path: "<connect>".to_string(),
                body: String::new(),
                head: String::new(),
            });
            if let Some(req) = read_request(&mut stream).await {
                let mut guard = log.lock().unwrap();
                *guard.last_mut().unwrap() = req;
            }
            write_response(&mut stream, status, &body).await;
        }
    }

    async fn read_request(stream: &mut TcpStream) -> Option<Recorded> {
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 4096];
        let header_end;
        loop {
            let n = stream.read(&mut chunk).await.ok()?;
            if n == 0 {
                return None;
            }
            buf.extend_from_slice(&chunk[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = pos;
                break;
            }
        }
        let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
        let path = head.lines().next()?.split_whitespace().nth(1)?.to_string();
        let content_len: usize = head
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.eq_ignore_ascii_case("content-length")
                    .then(|| v.trim().parse().ok())?
            })
            .unwrap_or(0);
        let want = header_end + 4 + content_len;
        while buf.len() < want {
            let n = stream.read(&mut chunk).await.ok()?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        let body = String::from_utf8_lossy(&buf[header_end + 4..]).to_string();
        Some(Recorded { path, body, head })
    }

    async fn write_response(stream: &mut TcpStream, status: u16, body: &str) {
        let reason = match status {
            200 => "OK",
            400 => "Bad Request",
            401 => "Unauthorized",
            _ => "Error",
        };
        let out = format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(out.as_bytes()).await;
        let _ = stream.shutdown().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rest::http_client_test;
    use base64::engine::general_purpose::STANDARD as B64;
    use base64::Engine as _;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "aerofold-cmd-test-{tag}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// ① 注册+换票成功路径：三请求体形态逐一断言 + token 落盘 + created=true；
    /// 签名用 identity 内种子公钥可验证（字节序 prefix+nonce）。
    #[tokio::test]
    async fn register_full_chain_success() {
        let (base, log) = test_http::spawn_server(vec![
            (
                200,
                r#"{"device_id":"dev_0123456789abcdefghij","server_nonce":"srv-nonce"}"#
                    .to_string(),
            ),
            (
                200,
                r#"{"nonce":"abc-nonce","expires_at":"2026-01-01T00:00:00Z"}"#.to_string(),
            ),
            (
                200,
                r#"{"device_token":"tok-xyz","token_type":"Bearer","expires_at":"2026-01-01T00:00:00Z"}"#
                    .to_string(),
            ),
        ])
        .await;
        let dir = temp_dir("chain");
        let info = register_device_core(&http_client_test(), &dir, &base)
            .await
            .unwrap();
        assert!(info.created, "首注册 created=true");
        assert_eq!(info.device_id, "dev_0123456789abcdefghij");

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 3, "恰三请求 register/challenge/token");
        assert_eq!(rec[0].path, "/api/v1/devices/register");
        let reg: serde_json::Value = serde_json::from_str(&rec[0].body).unwrap();
        assert_eq!(
            reg["public_key"].as_str().unwrap().len(),
            44,
            "公钥 base64std 44 字符"
        );
        assert!(!reg["platform"].as_str().unwrap().is_empty());
        assert_eq!(rec[1].path, "/api/v1/devices/auth/challenge");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&rec[1].body).unwrap()["device_id"],
            "dev_0123456789abcdefghij"
        );
        assert_eq!(rec[2].path, "/api/v1/devices/auth/token");
        let tok: serde_json::Value = serde_json::from_str(&rec[2].body).unwrap();
        assert_eq!(tok["nonce"], "abc-nonce");
        assert_eq!(
            tok["signature"].as_str().unwrap().len(),
            88,
            "签名 base64std 88 字符"
        );

        // token 落盘 + 身份可回载 + 签名可验证（ed25519 面自洽）
        let id = identity::load_or_none(&dir).unwrap().unwrap();
        assert_eq!(id.token, "tok-xyz");
        assert_eq!(id.server, base);
        let sig = B64.decode(tok["signature"].as_str().unwrap()).unwrap();
        let signing = ed25519_dalek::SigningKey::from_bytes(&id.secret_key);
        let msg = format!("{}abc-nonce", crate::rest::CANONICAL_NONCE_PREFIX);
        let sig64: [u8; 64] = sig.try_into().unwrap();
        signing
            .verifying_key()
            .verify_strict(
                msg.as_bytes(),
                &ed25519_dalek::Signature::from_bytes(&sig64),
            )
            .expect("签名必须对 prefix+nonce 可验");
        fs::remove_dir_all(&dir).ok();
    }

    /// ② 已注册短路：created=false 且零出站（负向锚：应答器收到 0 连接）。
    #[tokio::test]
    async fn registered_short_circuit_zero_outbound() {
        let (base, log) = test_http::spawn_server(vec![]).await;
        let dir = temp_dir("shortcircuit");
        let mut id = identity::generate();
        id.device_id = "dev_alreadyregistered00".to_string();
        id.token = "tok-keep".to_string();
        id.server = base.clone();
        id.save(&dir).unwrap();

        let info = register_device_core(&http_client_test(), &dir, &base)
            .await
            .unwrap();
        assert!(!info.created, "已注册 created=false");
        assert_eq!(info.device_id, "dev_alreadyregistered00");
        assert_eq!(log.lock().unwrap().len(), 0, "零出站（负向锚）");
        fs::remove_dir_all(&dir).ok();
    }

    /// ③ 换票 401 → CmdError.code 映射正确（服务端信封 error 原样透传——CONVENTIONS 优先级 1）。
    #[tokio::test]
    async fn challenge_401_maps_code() {
        let (base, _log) = test_http::spawn_server(vec![
            (
                200,
                r#"{"device_id":"dev_0123456789abcdefghij","server_nonce":"srv-nonce"}"#
                    .to_string(),
            ),
            (
                401,
                r#"{"error":"DEVICE_AUTH_FAILED","message":"device not found or revoked"}"#
                    .to_string(),
            ),
        ])
        .await;
        let dir = temp_dir("e401");
        let err = register_device_core(&http_client_test(), &dir, &base)
            .await
            .unwrap_err();
        assert_eq!(err.code, "DEVICE_AUTH_FAILED");
        assert_eq!(err.message, "device not found or revoked");
        // 失败链不落盘（半态身份禁止残留——generate 态空 device_id 一旦落盘即 Corrupt 自锁）
        assert!(identity::load_or_none(&dir).unwrap().is_none());
        fs::remove_dir_all(&dir).ok();
    }

    /// ④ 基址解析（C-4①）：env 非空覆盖 / 空与缺失回退常量（常量字面逐字钉死——
    /// 漂移即全前端指向未知主机）。
    #[test]
    fn server_base_env_override() {
        assert_eq!(server_base_from(None), "https://203-0-113-10.sslip.io");
        assert_eq!(
            server_base_from(Some(String::new())),
            "https://203-0-113-10.sslip.io"
        );
        assert_eq!(
            server_base_from(Some("http://127.0.0.1:8080".to_string())),
            "http://127.0.0.1:8080"
        );
    }

    /// ⑤ token 读取面（C-4②）：identity.json 在档 → token 原样可取；缺失 →
    /// IDENTITY_MISSING（禁静默空 token，见 get_device_token 注记）。AppHandle 壳
    /// 不入单测（需 Tauri 运行时），这里只锁 identity 层与错误分支。
    #[test]
    fn device_token_reads_identity_file() {
        let dir = temp_dir("devtoken");
        let mut id = identity::generate();
        id.device_id = "dev_tokenreader0000000000".to_string();
        id.token = "tok-readable".to_string();
        id.save(&dir).unwrap();
        let loaded = identity::load_or_none(&dir).unwrap().unwrap();
        assert_eq!(
            loaded.token, "tok-readable",
            "C-4 token 面直读 identity.json"
        );
        assert!(identity_or_missing(&dir).is_ok());
        assert!(matches!(
            identity_or_missing(&temp_dir("devtoken-missing")),
            Err(CmdError { .. })
        ));
        fs::remove_dir_all(&dir).ok();
    }

    /// 批 0 T2（C-3/C-4）：无信封 429（code/message/retry_after 全 None）→ fallback_code
    /// 既有面出 RATE_LIMITED；retry_after_seconds=None（信封未携带禁伪造）。
    #[test]
    fn retry_after_none_on_status_429_without_envelope() {
        let err = to_cmd_error(RestError::Status {
            status: 429,
            code: None,
            message: None,
            retry_after_seconds: None,
        });
        assert_eq!(err.code, "RATE_LIMITED");
        assert_eq!(err.retry_after_seconds, None);
    }

    /// ⑥ WS 鉴权腿（§9-2 裁定①）：签名对 rest.rs CANONICAL_NONCE_PREFIX+nonce 可验
    /// （= server ws.go:186 验签串实文对照），base64std 88 字符（ws.go:137 StdEncoding
    /// 口径）；device_id 不匹配显式 IDENTITY_MISMATCH（归属核对）；身份缺失 →
    /// IDENTITY_MISSING。AppHandle 壳不入单测（同 ⑤ 判例）。
    #[test]
    fn sign_ws_nonce_verifiable_and_owner_checked() {
        let dir = temp_dir("wssign");
        let mut id = identity::generate();
        id.device_id = "dev_wssign0123456789ab".to_string();
        id.save(&dir).unwrap();

        let sig = sign_ws_nonce_core(&dir, "dev_wssign0123456789ab", "ws-nonce-1").unwrap();
        assert_eq!(sig.len(), 88, "签名 base64std 88 字符");
        let loaded = identity::load_or_none(&dir).unwrap().unwrap();
        let sig64: [u8; 64] = B64.decode(sig.as_bytes()).unwrap().try_into().unwrap();
        let signing = ed25519_dalek::SigningKey::from_bytes(&loaded.secret_key);
        let msg = format!("{}ws-nonce-1", crate::rest::CANONICAL_NONCE_PREFIX);
        signing
            .verifying_key()
            .verify_strict(
                msg.as_bytes(),
                &ed25519_dalek::Signature::from_bytes(&sig64),
            )
            .expect("WS 签名必须对 prefix+nonce 可验");

        let err = sign_ws_nonce_core(&dir, "dev_other0000000000000", "ws-nonce-1").unwrap_err();
        assert_eq!(err.code, "IDENTITY_MISMATCH");
        let missing = sign_ws_nonce_core(&temp_dir("wssign-none"), "dev_x", "n").unwrap_err();
        assert_eq!(missing.code, "IDENTITY_MISSING");
        fs::remove_dir_all(&dir).ok();
    }

    /// ⑦ open_recv_dir 校验腿（U-R-03 T3，F9）：缺失 → RECV_DIR_MISSING；存在但非
    /// 目录（文件）→ RECV_DIR_NOT_DIR；合法目录过校验。spawn 臂不入单测（真开
    /// explorer 窗），AppHandle 壳同 ⑤ 判例不入测。
    #[test]
    fn open_recv_dir_validates_path() {
        let dir = temp_dir("recvdir");
        assert!(validate_recv_dir(&dir).is_ok(), "存在目录过校验");

        let missing = dir.join("no-such-subdir");
        let err = validate_recv_dir(&missing).unwrap_err();
        assert_eq!(err.code, "RECV_DIR_MISSING");

        let file = dir.join("plain.txt");
        fs::write(&file, b"x").unwrap();
        let err = validate_recv_dir(&file).unwrap_err();
        assert_eq!(err.code, "RECV_DIR_NOT_DIR");
        fs::remove_dir_all(&dir).ok();
    }

    /// ⑨ pair/prepare 成功面（2026-09-28 hotfix）：请求路径/体逐字 + 响应六字段
    /// 解析（receiver 三元组/online/last_seen_at 可空/key_type/need_confirm/allowed）；
    /// 身份缺失 → IDENTITY_MISSING（轮询先于注册完成的瞬态面，无出站）。
    #[tokio::test]
    async fn pair_prepare_success_and_identity_missing() {
        let dir = temp_dir("pairprep-none");
        let missing = pair_prepare_core(&http_client_test(), &dir, "http://127.0.0.1:1", "k")
            .await
            .unwrap_err();
        assert_eq!(missing.code, "IDENTITY_MISSING");

        let (base, log) = test_http::spawn_server(vec![(
            200,
            r#"{"receiver":{"device_id":"dev_recv0000000000000000","name":"客厅接收端","platform":"windows"},"online":true,"last_seen_at":null,"key_type":"temp","need_confirm":true,"allowed":false}"#
                .to_string(),
        )])
        .await;
        let mut id = identity::generate();
        id.device_id = "dev_pairprep000000000000".to_string();
        id.token = "tok-prep".to_string();
        id.save(&dir).unwrap();
        let info = pair_prepare_core(&http_client_test(), &dir, &base, "key-plain")
            .await
            .unwrap();
        assert_eq!(info.receiver.device_id, "dev_recv0000000000000000");
        assert_eq!(info.receiver.name, "客厅接收端");
        assert_eq!(info.receiver.platform, "windows");
        assert!(info.online);
        assert!(info.need_confirm);
        assert!(!info.allowed);
        assert_eq!(info.last_seen_at, None);
        assert_eq!(info.key_type, "temp");

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 1, "恰一请求 prepare");
        assert_eq!(rec[0].path, "/api/v1/pair/prepare");
        let body: serde_json::Value = serde_json::from_str(&rec[0].body).unwrap();
        assert_eq!(body["key"], "key-plain");
        fs::remove_dir_all(&dir).ok();
    }

    /// ⑩ pair/prepare 错误透传（2026-09-28 hotfix）：403 KEY_INVALID 服务端信封
    /// 原样上抛（CONVENTIONS 优先级 1——前端据 code 出「密钥无效或已过期」面）。
    #[tokio::test]
    async fn pair_prepare_key_invalid_passthrough() {
        let (base, _log) = test_http::spawn_server(vec![(
            403,
            r#"{"error":"KEY_INVALID","message":"key invalid"}"#.to_string(),
        )])
        .await;
        let dir = temp_dir("pairprep-403");
        let mut id = identity::generate();
        id.device_id = "dev_pairprep403000000000".to_string();
        id.token = "tok-prep".to_string();
        id.save(&dir).unwrap();
        let err = pair_prepare_core(&http_client_test(), &dir, &base, "bad-key")
            .await
            .unwrap_err();
        assert_eq!(err.code, "KEY_INVALID");
        assert_eq!(err.message, "key invalid");
        fs::remove_dir_all(&dir).ok();
    }

    /// ⑪ pair 发起两态解析（2026-09-28 hotfix 二段）：pending 四字段 → Pending 臂
    /// （session_id 保留——server pairPendingResponse 实文，UI 两态同回填）；
    /// accepted 恰一键 → Session 臂；请求头含 Idempotency-Key（uuid v4 形）+ Bearer；
    /// 体三键 + abs_path 实测尺寸覆盖 TS 占位 0；身份缺失 → IDENTITY_MISSING 零出站。
    #[tokio::test]
    async fn pair_success_two_states_parsed() {
        let dir = temp_dir("pair-none");
        let missing = pair_core(&http_client_test(), &dir, "http://127.0.0.1:1", "k", &[])
            .await
            .unwrap_err();
        assert_eq!(missing.code, "IDENTITY_MISSING");

        // 待发两响应按连接序消耗：第一击 pending（temp 密钥恒 pending）、二击 accepted
        let (base, log) = test_http::spawn_server(vec![
            (
                200,
                r#"{"session_id":"sess_pending000000000000","state":"pending","expires_at":"2026-09-28T10:00:00Z","confirm_timeout_seconds":120}"#
                    .to_string(),
            ),
            (
                200,
                r#"{"session_id":"sess_accept000000000000"}"#.to_string(),
            ),
        ])
        .await;
        let mut id = identity::generate();
        id.device_id = "dev_pairsend000000000000".to_string();
        id.token = "tok-pair".to_string();
        id.save(&dir).unwrap();

        // abs_path 指向真实 7 字节文件：TS size 占位 0 → 实测覆盖（store.ts 纪律）
        let f = dir.join("payload.bin");
        fs::write(&f, [0u8; 7]).unwrap();
        let out = pair_core(
            &http_client_test(),
            &dir,
            &base,
            "key-plain",
            &[PairFileIn {
                rel_path: "payload.bin".to_string(),
                size: 0,
                abs_path: Some(f.to_string_lossy().into_owned()),
            }],
        )
        .await
        .unwrap();
        match out {
            PairStartOutcome::Pending {
                session_id,
                expires_at,
                confirm_timeout_seconds,
            } => {
                assert_eq!(session_id, "sess_pending000000000000");
                assert_eq!(expires_at, "2026-09-28T10:00:00Z");
                assert_eq!(confirm_timeout_seconds, 120);
            }
            other => panic!("expected pending, got {other:?}"),
        }

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 1, "身份缺失臂零出站，此处置恰一请求");
        assert!(rec[0].head.starts_with("POST /api/v1/pair"));
        assert!(rec[0].head.contains("Bearer tok-pair"));
        // 幂等键头在档且为 uuid v4 形（36 字符/连字定位/version-4/variant 10xx）
        let idem = rec[0]
            .head
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.eq_ignore_ascii_case("idempotency-key")
                    .then(|| v.trim().to_string())
            })
            .unwrap_or_else(|| panic!("Idempotency-Key 头缺失: {}", rec[0].head));
        {
            let k = idempotency_key();
            assert_eq!(k.len(), 36);
            let bytes: Vec<char> = k.chars().collect();
            assert_eq!(bytes[8], '-');
            assert_eq!(bytes[13], '-');
            assert_eq!(bytes[18], '-');
            assert_eq!(bytes[23], '-');
            assert_eq!(bytes[14], '4', "version nibble 恒 4");
            assert!(matches!(bytes[19], '8' | '9' | 'a' | 'b'), "variant 10xx");
        }
        assert_eq!(idem.len(), 36, "响应侧头值同为 uuid 形");
        let body: serde_json::Value = serde_json::from_str(&rec[0].body).unwrap();
        assert_eq!(body["key"], "key-plain");
        assert_eq!(body["ipv6_enabled"].as_bool(), Some(true));
        assert_eq!(body["files"][0]["rel_path"], "payload.bin");
        assert_eq!(body["files"][0]["size"], 7, "实测覆盖占位 0");

        // 二击 accepted：恰一键 → Session 臂；无 abs_path 保留 TS size
        let out2 = pair_core(
            &http_client_test(),
            &dir,
            &base,
            "key-plain",
            &[PairFileIn {
                rel_path: "a.txt".to_string(),
                size: 42,
                abs_path: None,
            }],
        )
        .await
        .unwrap();
        match out2 {
            PairStartOutcome::Session { session_id } => {
                assert_eq!(session_id, "sess_accept000000000000")
            }
            other => panic!("expected session, got {other:?}"),
        }
        fs::remove_dir_all(&dir).ok();
    }

    /// ⑫ pair 发起错误透传（2026-09-28 hotfix 二段）：403 KEY_INVALID 服务端信封
    /// 原样上抛（CONVENTIONS 优先级 1，pair_prepare ⑩ 同判例——onSend 据 code 出
    /// 可辨识失败面）。
    #[tokio::test]
    async fn pair_key_invalid_passthrough() {
        let (base, _log) = test_http::spawn_server(vec![(
            403,
            r#"{"error":"KEY_INVALID","message":"key invalid"}"#.to_string(),
        )])
        .await;
        let dir = temp_dir("pair-403");
        let mut id = identity::generate();
        id.device_id = "dev_pair403000000000000".to_string();
        id.token = "tok-pair".to_string();
        id.save(&dir).unwrap();
        let err = pair_core(
            &http_client_test(),
            &dir,
            &base,
            "bad-key",
            &[PairFileIn {
                rel_path: "a.txt".to_string(),
                size: 1,
                abs_path: None,
            }],
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "KEY_INVALID");
        assert_eq!(err.message, "key invalid");
        fs::remove_dir_all(&dir).ok();
    }

    /// ⑬ token 刷新（2026-09-28 hotfix 三段；七段起单源 rest.rs，此处仍锁行为）：
    /// challenge/token 两请求形态逐一断言 + load-modify-save 只换 token（device_id/
    /// 种子/server/registered_at 原样，签名对既有种子可验）+ 返回新 token；
    /// challenge 404 信封透传且旧 token 不动、无 token 腿出站。
    #[tokio::test]
    async fn refresh_device_token_rewrites_and_passthrough() {
        // 成功臂：challenge + token
        let (base, log) = test_http::spawn_server(vec![
            (
                200,
                r#"{"nonce":"fresh-nonce","expires_at":"2026-01-01T00:00:00Z"}"#.to_string(),
            ),
            (
                200,
                r#"{"device_token":"tok-new","token_type":"Bearer","expires_at":"2026-01-01T00:00:00Z"}"#
                    .to_string(),
            ),
        ])
        .await;
        let dir = temp_dir("refresh-ok");
        let mut id = identity::generate();
        let seed = id.secret_key;
        id.device_id = "dev_refresh000000000000".to_string();
        id.token = "tok-old".to_string();
        // server 档故意与刷新入参不同：刷新只回写 token，档内 server 不得被带改
        id.server = format!("{base}/trimmed/");
        id.save(&dir).unwrap();

        let fresh_token = rest::refresh_device_token(&http_client_test(), &dir, &base)
            .await
            .unwrap();
        assert_eq!(
            fresh_token, "tok-new",
            "刷新返回新 token（统一层重试面消费）"
        );

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 2, "恰两请求 challenge/token");
        assert_eq!(rec[0].path, "/api/v1/devices/auth/challenge");
        let ch: serde_json::Value = serde_json::from_str(&rec[0].body).unwrap();
        assert_eq!(ch["device_id"], "dev_refresh000000000000");
        assert_eq!(rec[1].path, "/api/v1/devices/auth/token");
        let tok: serde_json::Value = serde_json::from_str(&rec[1].body).unwrap();
        assert_eq!(tok["nonce"], "fresh-nonce");
        assert_eq!(
            tok["signature"].as_str().unwrap().len(),
            88,
            "签名 base64std 88 字符"
        );
        let sig64: [u8; 64] = B64
            .decode(tok["signature"].as_str().unwrap())
            .unwrap()
            .try_into()
            .unwrap();
        let signing = ed25519_dalek::SigningKey::from_bytes(&seed);
        let msg = format!("{}fresh-nonce", crate::rest::CANONICAL_NONCE_PREFIX);
        signing
            .verifying_key()
            .verify_strict(
                msg.as_bytes(),
                &ed25519_dalek::Signature::from_bytes(&sig64),
            )
            .expect("刷新签名必须对 prefix+nonce 可验");

        let fresh = identity::load_or_none(&dir).unwrap().unwrap();
        assert_eq!(fresh.token, "tok-new", "token 换新回写");
        assert_eq!(fresh.device_id, "dev_refresh000000000000");
        assert_eq!(fresh.secret_key, seed, "种子原样（load-modify-save）");
        assert_eq!(fresh.registered_at, id.registered_at);
        assert_eq!(fresh.server, format!("{base}/trimmed/"), "server 字段原样");
        fs::remove_dir_all(&dir).ok();

        // 错误臂：challenge 404 信封透传（CONVENTIONS 优先级 1），旧 token 不动、无 token 腿
        let (base, log) = test_http::spawn_server(vec![(
            404,
            r#"{"error":"SESSION_NOT_FOUND","message":"device not found"}"#.to_string(),
        )])
        .await;
        let dir = temp_dir("refresh-404");
        let mut id = identity::generate();
        let seed = id.secret_key;
        id.device_id = "dev_refresh404000000000".to_string();
        id.token = "tok-keep".to_string();
        id.save(&dir).unwrap();
        let err = rest::refresh_device_token(&http_client_test(), &dir, &base)
            .await
            .unwrap_err();
        assert_eq!(err.code, "SESSION_NOT_FOUND");
        assert_eq!(err.message, "device not found");
        assert_eq!(
            log.lock().unwrap().len(),
            1,
            "challenge 失败即止，无 token 腿"
        );
        let kept = identity::load_or_none(&dir).unwrap().unwrap();
        assert_eq!(kept.token, "tok-keep", "失败链不覆档");
        assert_eq!(kept.secret_key, seed);
        fs::remove_dir_all(&dir).ok();
    }

    /// ⑭ prepare 401 感知重试（三段）：首击 401 DEVICE_AUTH_FAILED → challenge/token
    /// 重签回写 → 重试成功；重试 Bearer=新 token（首击=旧 token），共恰四请求。
    #[tokio::test]
    async fn pair_prepare_401_refresh_retry_success() {
        let (base, log) = test_http::spawn_server(vec![
            (
                401,
                r#"{"error":"DEVICE_AUTH_FAILED","message":"token expired"}"#.to_string(),
            ),
            (200, r#"{"nonce":"n2"}"#.to_string()),
            (200, r#"{"device_token":"tok-new2"}"#.to_string()),
            (
                200,
                r#"{"receiver":{"device_id":"dev_recv0000000000000000","name":"r","platform":"windows"},"online":true,"last_seen_at":null,"key_type":"temp","need_confirm":false,"allowed":true}"#
                    .to_string(),
            ),
        ])
        .await;
        let dir = temp_dir("prep401");
        let mut id = identity::generate();
        id.device_id = "dev_prep40100000000000".to_string();
        id.token = "tok-old".to_string();
        id.save(&dir).unwrap();

        let info = pair_prepare_core(&http_client_test(), &dir, &base, "key-plain")
            .await
            .unwrap();
        assert!(info.online, "重试成功拿到 prepare 真值");
        assert_eq!(info.receiver.device_id, "dev_recv0000000000000000");

        let fresh = identity::load_or_none(&dir).unwrap().unwrap();
        assert_eq!(fresh.token, "tok-new2", "重签 token 已回写");

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 4, "prepare/挑战/换票/prepare 恰四请求");
        assert_eq!(rec[0].path, "/api/v1/pair/prepare");
        assert!(rec[0].head.contains("Bearer tok-old"), "首击旧 token");
        assert_eq!(rec[1].path, "/api/v1/devices/auth/challenge");
        assert_eq!(rec[2].path, "/api/v1/devices/auth/token");
        assert_eq!(rec[3].path, "/api/v1/pair/prepare");
        assert!(rec[3].head.contains("Bearer tok-new2"), "重试新 token");
        fs::remove_dir_all(&dir).ok();
    }

    /// ⑮ pair 401 感知重试（三段）：同 ⑭ 形态走 /pair 发起链——重试成功且幂等键
    /// 每击独立生成（两击键不同）；重试后两态解析不受影响。
    #[tokio::test]
    async fn pair_401_refresh_retry_success() {
        let (base, log) = test_http::spawn_server(vec![
            (
                401,
                r#"{"error":"DEVICE_AUTH_FAILED","message":"token expired"}"#.to_string(),
            ),
            (200, r#"{"nonce":"n3"}"#.to_string()),
            (200, r#"{"device_token":"tok-new3"}"#.to_string()),
            (
                200,
                r#"{"session_id":"sess_retry000000000000","state":"pending","expires_at":"2026-09-28T11:00:00Z","confirm_timeout_seconds":60}"#
                    .to_string(),
            ),
        ])
        .await;
        let dir = temp_dir("pair401");
        let mut id = identity::generate();
        id.device_id = "dev_pair40100000000000".to_string();
        id.token = "tok-old".to_string();
        id.save(&dir).unwrap();

        let out = pair_core(
            &http_client_test(),
            &dir,
            &base,
            "key-plain",
            &[PairFileIn {
                rel_path: "a.txt".to_string(),
                size: 3,
                abs_path: None,
            }],
        )
        .await
        .unwrap();
        match out {
            PairStartOutcome::Pending { session_id, .. } => {
                assert_eq!(session_id, "sess_retry000000000000")
            }
            other => panic!("expected pending, got {other:?}"),
        }
        assert_eq!(
            identity::load_or_none(&dir).unwrap().unwrap().token,
            "tok-new3"
        );

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 4, "pair/挑战/换票/pair 恰四请求");
        let idem = |head: &str| {
            head.lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("idempotency-key")
                        .then(|| v.trim().to_string())
                })
                .unwrap()
        };
        assert!(rec[0].head.contains("Bearer tok-old"));
        assert_eq!(rec[0].path, "/api/v1/pair");
        assert_eq!(rec[3].path, "/api/v1/pair");
        assert!(rec[3].head.contains("Bearer tok-new3"));
        assert_ne!(
            idem(&rec[0].head),
            idem(&rec[3].head),
            "重试新击新幂等键（401=未受理，按新发起出键）"
        );
        fs::remove_dir_all(&dir).ok();
    }

    /// ⑯ 仅重试一次（三段防循环锚）：刷新成功后重试仍 401 → 原样上抛 DEVICE_AUTH_FAILED，
    /// 不二次刷新（恰四请求即止）；非 401（403）零刷新零重试直接透传。
    #[tokio::test]
    async fn retry_is_single_shot_and_non_401_no_refresh() {
        // 401→刷新→再 401：恰 prepare/挑战/换票/prepare 四请求，无第二回刷新
        let (base, log) = test_http::spawn_server(vec![
            (
                401,
                r#"{"error":"DEVICE_AUTH_FAILED","message":"token expired"}"#.to_string(),
            ),
            (200, r#"{"nonce":"n4"}"#.to_string()),
            (200, r#"{"device_token":"tok-new4"}"#.to_string()),
            (
                401,
                r#"{"error":"DEVICE_AUTH_FAILED","message":"device revoked"}"#.to_string(),
            ),
        ])
        .await;
        let dir = temp_dir("retry-once");
        let mut id = identity::generate();
        id.device_id = "dev_retryonce000000000".to_string();
        id.token = "tok-old".to_string();
        id.save(&dir).unwrap();
        let err = pair_prepare_core(&http_client_test(), &dir, &base, "k")
            .await
            .unwrap_err();
        assert_eq!(err.code, "DEVICE_AUTH_FAILED");
        assert_eq!(err.message, "device revoked", "重试失败的信封如实上抛");
        assert_eq!(log.lock().unwrap().len(), 4, "恰一次刷新+一次重试，防循环");
        fs::remove_dir_all(&dir).ok();

        // 403 KEY_INVALID：不触发刷新（log 仅一请求，无 challenge/token 腿）
        let (base, log) = test_http::spawn_server(vec![(
            403,
            r#"{"error":"KEY_INVALID","message":"key invalid"}"#.to_string(),
        )])
        .await;
        let dir = temp_dir("retry-non401");
        let mut id = identity::generate();
        id.device_id = "dev_non40100000000000".to_string();
        id.token = "tok-old".to_string();
        id.save(&dir).unwrap();
        let err = pair_prepare_core(&http_client_test(), &dir, &base, "bad-key")
            .await
            .unwrap_err();
        assert_eq!(err.code, "KEY_INVALID");
        assert_eq!(log.lock().unwrap().len(), 1, "非 401 禁盲重试");
        fs::remove_dir_all(&dir).ok();
    }

    /// ⑰ relay-offer 成功面（2026-09-28 hotfix 五段）：GET 路径/Bearer 头逐字 +
    /// OfferPayload 八字段全解析；身份缺失 → IDENTITY_MISSING 零出站。
    #[tokio::test]
    async fn fetch_relay_offer_success_parses_eight_keys() {
        let dir = temp_dir("offer-none");
        let missing = fetch_relay_offer_core(&http_client_test(), &dir, "http://127.0.0.1:1", "s")
            .await
            .unwrap_err();
        assert_eq!(missing.code, "IDENTITY_MISSING");

        let (base, log) = test_http::spawn_server(vec![(
            200,
            r#"{"session_id":"sess_offer000000000000","sid":"0123456789abcdef0123456789abcdef","role":"host","ticket":"tok-host-jwt","relay_urls":["https://relay.example/m2relay"],"stun_servers":["stun:stun.example:3478"],"expires_at":"2026-09-28T12:00:00Z","rate_hint":1048576}"#
                .to_string(),
        )])
        .await;
        let mut id = identity::generate();
        id.device_id = "dev_offer00000000000000".to_string();
        id.token = "tok-offer".to_string();
        id.save(&dir).unwrap();
        let offer =
            fetch_relay_offer_core(&http_client_test(), &dir, &base, "sess_offer000000000000")
                .await
                .unwrap();
        // 八字段逐一断言（OfferPayload json tag 镜像；漏键落零值即在此显形）
        assert_eq!(offer.session_id, "sess_offer000000000000");
        assert_eq!(offer.sid, "0123456789abcdef0123456789abcdef");
        assert_eq!(offer.role, "host");
        assert_eq!(offer.ticket, "tok-host-jwt");
        assert_eq!(offer.relay_urls, vec!["https://relay.example/m2relay"]);
        assert_eq!(offer.stun_servers, vec!["stun:stun.example:3478"]);
        assert_eq!(offer.expires_at, "2026-09-28T12:00:00Z");
        assert_eq!(offer.rate_hint, 1048576);

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 1, "身份缺失臂零出站，此处置恰一请求");
        assert_eq!(
            rec[0].path,
            "/api/v1/sessions/sess_offer000000000000/relay-offer"
        );
        assert!(rec[0].head.contains("Bearer tok-offer"));
        fs::remove_dir_all(&dir).ok();
    }

    /// ⑱ relay-offer 401 感知重试（五段，⑭ 同判例）：首击 401 → challenge/token
    /// 重签回写 → 重试成功拿载荷；重试 Bearer=新 token，共恰四请求。
    #[tokio::test]
    async fn fetch_relay_offer_401_refresh_retry_success() {
        let (base, log) = test_http::spawn_server(vec![
            (
                401,
                r#"{"error":"DEVICE_AUTH_FAILED","message":"token expired"}"#.to_string(),
            ),
            (200, r#"{"nonce":"n5"}"#.to_string()),
            (200, r#"{"device_token":"tok-new5"}"#.to_string()),
            (
                200,
                r#"{"session_id":"sess_retry000000000000","sid":"fedcba9876543210fedcba9876543210","role":"host","ticket":"tok-retry","relay_urls":[],"stun_servers":[],"expires_at":"2026-09-28T13:00:00Z","rate_hint":0}"#
                    .to_string(),
            ),
        ])
        .await;
        let dir = temp_dir("offer401");
        let mut id = identity::generate();
        id.device_id = "dev_offer40100000000000".to_string();
        id.token = "tok-old".to_string();
        id.save(&dir).unwrap();

        let offer =
            fetch_relay_offer_core(&http_client_test(), &dir, &base, "sess_retry000000000000")
                .await
                .unwrap();
        assert_eq!(offer.ticket, "tok-retry", "重试成功拿到 offer 真值");
        assert_eq!(
            identity::load_or_none(&dir).unwrap().unwrap().token,
            "tok-new5",
            "重签 token 已回写"
        );

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 4, "offer/挑战/换票/offer 恰四请求");
        assert_eq!(
            rec[0].path,
            "/api/v1/sessions/sess_retry000000000000/relay-offer"
        );
        assert!(rec[0].head.contains("Bearer tok-old"), "首击旧 token");
        assert_eq!(rec[1].path, "/api/v1/devices/auth/challenge");
        assert_eq!(rec[2].path, "/api/v1/devices/auth/token");
        assert_eq!(
            rec[3].path,
            "/api/v1/sessions/sess_retry000000000000/relay-offer"
        );
        assert!(rec[3].head.contains("Bearer tok-new5"), "重试新 token");
        fs::remove_dir_all(&dir).ok();
    }

    /// ⑲ relay-offer 409 透传（五段）：pending 态 SESSION_STATE_CONFLICT 信封原样
    /// 上抛（CONVENTIONS 优先级 1——轮询调用方据 code 判「accept 未落，续试」），
    /// 不触发刷新（无 challenge/token 腿）。
    #[tokio::test]
    async fn fetch_relay_offer_409_passthrough() {
        let (base, log) = test_http::spawn_server(vec![(
            409,
            r#"{"error":"SESSION_STATE_CONFLICT","message":"session state does not allow relay offer"}"#
                .to_string(),
        )])
        .await;
        let dir = temp_dir("offer409");
        let mut id = identity::generate();
        id.device_id = "dev_offer40900000000000".to_string();
        id.token = "tok-keep".to_string();
        id.save(&dir).unwrap();
        let err =
            fetch_relay_offer_core(&http_client_test(), &dir, &base, "sess_pending000000000000")
                .await
                .unwrap_err();
        assert_eq!(err.code, "SESSION_STATE_CONFLICT");
        assert_eq!(err.message, "session state does not allow relay offer");
        assert_eq!(log.lock().unwrap().len(), 1, "非 401 零刷新零重试");
        fs::remove_dir_all(&dir).ok();
    }

    /// ⑳ keys_list 投影（2026-09-28 hotfix 七段 B）：列表七字段→投影六字段
    ///（rotated_from 不消费）、path 带 limit=200、Bearer 在档；身份缺失 →
    /// IDENTITY_MISSING 零出站；死 token 401 由统一层自愈（四请求重签重试）。
    #[tokio::test]
    async fn keys_list_projection_and_identity_missing() {
        let dir = temp_dir("keyslist-none");
        let missing = keys_list_core(&http_client_test(), &dir, "http://127.0.0.1:1")
            .await
            .unwrap_err();
        assert_eq!(missing.code, "IDENTITY_MISSING");

        let (base, log) = test_http::spawn_server(vec![(
            200,
            r#"{"keys":[
                {"key_id":"key_fixed000000000000001","type":"fixed","prefix":"AF-7","created_at":"2026-09-27T00:00:00Z","expires_at":"9999-12-31T23:59:59Z","state":"active","rotated_from":null},
                {"key_id":"key_temp0000000000000001","type":"temp","prefix":"TeMp","created_at":"2026-09-27T09:00:00Z","expires_at":"2026-09-27T09:10:00Z","state":"grace","rotated_from":"key_old"}
            ],"cursor":""}"#
                .to_string(),
        )])
        .await;
        let mut id = identity::generate();
        id.device_id = "dev_keyslist00000000000".to_string();
        id.token = "tok-list".to_string();
        id.save(&dir).unwrap();
        let slots = keys_list_core(&http_client_test(), &dir, &base)
            .await
            .unwrap();
        assert_eq!(slots.len(), 2, "全 type 投影返回（fixed 过滤在 UI）");
        assert_eq!(slots[0].key_id, "key_fixed000000000000001");
        assert_eq!(slots[0].r#type, "fixed");
        assert_eq!(slots[0].prefix, "AF-7");
        assert_eq!(slots[0].state, "active");
        assert_eq!(slots[0].expires_at, "9999-12-31T23:59:59Z");
        assert_eq!(slots[1].state, "grace");

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 1);
        assert_eq!(rec[0].path, "/api/v1/receive/keys?limit=200");
        assert!(rec[0].head.contains("Bearer tok-list"));
        fs::remove_dir_all(&dir).ok();

        // 401 自愈臂：首击死 token → 统一层重签回写 → 重试取列表
        let (base, log) = test_http::spawn_server(vec![
            (
                401,
                r#"{"error":"DEVICE_AUTH_FAILED","message":"token expired"}"#.to_string(),
            ),
            (200, r#"{"nonce":"n7"}"#.to_string()),
            (200, r#"{"device_token":"tok-new7"}"#.to_string()),
            (200, r#"{"keys":[],"cursor":""}"#.to_string()),
        ])
        .await;
        let dir = temp_dir("keyslist-401");
        let mut id = identity::generate();
        id.device_id = "dev_keyslist401000000000".to_string();
        id.token = "tok-dead".to_string();
        id.save(&dir).unwrap();
        let slots = keys_list_core(&http_client_test(), &dir, &base)
            .await
            .unwrap();
        assert!(slots.is_empty());
        assert_eq!(
            identity::load_or_none(&dir).unwrap().unwrap().token,
            "tok-new7",
            "列表腿死 token 已自愈回写"
        );
        assert_eq!(log.lock().unwrap().len(), 4, "list/挑战/换票/list 恰四请求");
        fs::remove_dir_all(&dir).ok();
    }

    /// ㉑ keys_create_fixed（2026-09-28 hotfix 七段 B）：body 恰 {"type":"fixed"} 单键
    ///（fixed 带 ttl_seconds 即 400——server keys.go:61，故禁多送）；201 五字段解析
    /// 含一次性明文（G3：仅随响应上抛，Rust 面零缓存零落盘零日志）；槽位满 409 信封
    /// 透传（FixedKeyMaxSlots=5，codec.go:22）。
    #[tokio::test]
    async fn keys_create_fixed_body_and_parse() {
        let (base, log) = test_http::spawn_server(vec![(
            201,
            r#"{"key_id":"key_newfix0000000000001","type":"fixed","prefix":"XR8N","plaintext":"AF-XR8N-2QLM-VD4P-K7TC-0000","expires_at":"9999-12-31T23:59:59Z"}"#.to_string(),
        )])
        .await;
        let dir = temp_dir("keysfix");
        let mut id = identity::generate();
        id.device_id = "dev_keysfix000000000000".to_string();
        id.token = "tok-fix".to_string();
        id.save(&dir).unwrap();
        let info = keys_create_fixed_core(&http_client_test(), &dir, &base)
            .await
            .unwrap();
        assert_eq!(info.key_id, "key_newfix0000000000001");
        assert_eq!(info.r#type, "fixed");
        assert_eq!(info.prefix, "XR8N");
        assert_eq!(info.plaintext, "AF-XR8N-2QLM-VD4P-K7TC-0000");
        assert_eq!(info.expires_at, "9999-12-31T23:59:59Z");

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 1);
        assert_eq!(rec[0].path, "/api/v1/receive/keys");
        assert!(rec[0].head.contains("Bearer tok-fix"));
        let body: serde_json::Value = serde_json::from_str(&rec[0].body).unwrap();
        assert_eq!(
            body,
            serde_json::json!({ "type": "fixed" }),
            "body 恰 type 单键（fixed 带 ttl_seconds 即 400，keys.go:61）"
        );
        fs::remove_dir_all(&dir).ok();

        // 槽位满：409 KEY_SLOT_LIMIT_REACHED 原样透传（FixedKeyMaxSlots=5，codec.go:22）
        let (base, _log) = test_http::spawn_server(vec![(
            409,
            r#"{"error":"KEY_SLOT_LIMIT_REACHED","message":"fixed key slot limit reached"}"#
                .to_string(),
        )])
        .await;
        let dir = temp_dir("keysfix-409");
        let mut id = identity::generate();
        id.device_id = "dev_keysfix409000000000".to_string();
        id.token = "tok-fix".to_string();
        id.save(&dir).unwrap();
        let err = keys_create_fixed_core(&http_client_test(), &dir, &base)
            .await
            .unwrap_err();
        assert_eq!(err.code, "KEY_SLOT_LIMIT_REACHED");
        fs::remove_dir_all(&dir).ok();
    }

    /// ㉒ ws_auth_frame（2026-09-28 hotfix 十段）：challenge 请求体形态 + 帧三键解析
    /// 与签名可验（prefix+nonce 串 = server ws.go:186 验签同源、base64std 88 字符）；
    /// 身份缺失 → IDENTITY_MISSING 零出站；challenge 404 信封透传。
    #[tokio::test]
    async fn ws_auth_frame_challenge_sign_and_identity_missing() {
        let dir = temp_dir("wsauth-none");
        let missing = ws_auth_frame_core(&http_client_test(), &dir, "http://127.0.0.1:1")
            .await
            .unwrap_err();
        assert_eq!(missing.code, "IDENTITY_MISSING");

        let (base, log) = test_http::spawn_server(vec![(
            200,
            r#"{"nonce":"ws-frame-nonce","expires_at":"2026-01-01T00:00:00Z"}"#.to_string(),
        )])
        .await;
        let dir = temp_dir("wsauth");
        let mut id = identity::generate();
        id.device_id = "dev_wsauthframe00000000".to_string();
        id.save(&dir).unwrap();
        let frame = ws_auth_frame_core(&http_client_test(), &dir, &base)
            .await
            .unwrap();
        assert_eq!(frame.device_id, "dev_wsauthframe00000000");
        assert_eq!(frame.nonce, "ws-frame-nonce");
        assert_eq!(frame.signature.len(), 88, "签名 base64std 88 字符");
        let sig64: [u8; 64] = B64
            .decode(frame.signature.as_bytes())
            .unwrap()
            .try_into()
            .unwrap();
        let signing = ed25519_dalek::SigningKey::from_bytes(&id.secret_key);
        let msg = format!("{}ws-frame-nonce", crate::rest::CANONICAL_NONCE_PREFIX);
        signing
            .verifying_key()
            .verify_strict(
                msg.as_bytes(),
                &ed25519_dalek::Signature::from_bytes(&sig64),
            )
            .expect("WS 帧签名必须对 prefix+nonce 可验");

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 1, "身份缺失臂零出站，此处置恰一请求 challenge");
        assert_eq!(rec[0].path, "/api/v1/devices/auth/challenge");
        let body: serde_json::Value = serde_json::from_str(&rec[0].body).unwrap();
        assert_eq!(body["device_id"], "dev_wsauthframe00000000");
        fs::remove_dir_all(&dir).ok();

        // 错误臂：challenge 404 信封透传（CONVENTIONS 优先级 1）
        let (base, _log) = test_http::spawn_server(vec![(
            404,
            r#"{"error":"SESSION_NOT_FOUND","message":"device not found"}"#.to_string(),
        )])
        .await;
        let dir = temp_dir("wsauth-404");
        let mut id = identity::generate();
        id.device_id = "dev_wsauth404000000000".to_string();
        id.save(&dir).unwrap();
        let err = ws_auth_frame_core(&http_client_test(), &dir, &base)
            .await
            .unwrap_err();
        assert_eq!(err.code, "SESSION_NOT_FOUND");
        fs::remove_dir_all(&dir).ok();
    }

    /// ㉓ allowlist_list（2026-09-28 hotfix 十段）：四字段投影（last_delivered_at
    /// null/Some 双形）+ cursor 追加分页路径 + Bearer 在档；身份缺失 → IDENTITY_MISSING
    /// 零出站；死 token 401 由统一层自愈（四请求重签重试）。
    #[tokio::test]
    async fn allowlist_list_projection_and_identity_missing() {
        let dir = temp_dir("allow-none");
        let missing = allowlist_list_core(&http_client_test(), &dir, "http://127.0.0.1:1", "")
            .await
            .unwrap_err();
        assert_eq!(missing.code, "IDENTITY_MISSING");

        // 两响应按连接序消耗：首页（无 cursor）→ 追加页（带 cursor 路径断言）
        let (base, log) = test_http::spawn_server(vec![
            (
                200,
                r#"{"entries":[
                    {"sender_device_id":"dev_sender000000000001","fingerprint":"aa11","created_at":"2026-09-27T00:00:00Z","last_delivered_at":null},
                    {"sender_device_id":"dev_sender000000000002","fingerprint":"bb22","created_at":"2026-09-27T01:00:00Z","last_delivered_at":"2026-09-27T09:30:00Z"}
                ],"cursor":"2026-09-27T01:00:00Z,dev_sender000000000002"}"#
                    .to_string(),
            ),
            (200, r#"{"entries":[],"cursor":""}"#.to_string()),
        ])
        .await;
        let dir = temp_dir("allowlist");
        let mut id = identity::generate();
        id.device_id = "dev_allowlist0000000000".to_string();
        id.token = "tok-allow".to_string();
        id.save(&dir).unwrap();
        let page = allowlist_list_core(&http_client_test(), &dir, &base, "")
            .await
            .unwrap();
        assert_eq!(page.entries.len(), 2);
        assert_eq!(page.entries[0].sender_device_id, "dev_sender000000000001");
        assert_eq!(page.entries[0].fingerprint, "aa11");
        assert_eq!(page.entries[0].created_at, "2026-09-27T00:00:00Z");
        assert_eq!(
            page.entries[0].last_delivered_at, None,
            "无投递 null 不伪造"
        );
        assert_eq!(
            page.entries[1].last_delivered_at,
            Some("2026-09-27T09:30:00Z".to_string())
        );
        assert_eq!(page.cursor, "2026-09-27T01:00:00Z,dev_sender000000000002");

        // 追加页：cursor 透传进查询串（字母表 RFC3986 query 合法，原样拼接）
        let page2 = allowlist_list_core(
            &http_client_test(),
            &dir,
            &base,
            "2026-09-27T01:00:00Z,dev_sender000000000002",
        )
        .await
        .unwrap();
        assert!(page2.entries.is_empty());
        assert_eq!(page2.cursor, "");

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 2, "身份缺失臂零出站，此处置恰两请求 list");
        assert_eq!(rec[0].path, "/api/v1/allowlist");
        assert_eq!(
            rec[1].path,
            "/api/v1/allowlist?cursor=2026-09-27T01:00:00Z,dev_sender000000000002"
        );
        assert!(rec[0].head.contains("Bearer tok-allow"));
        fs::remove_dir_all(&dir).ok();

        // 401 自愈臂：首击死 token → 统一层重签回写 → 重试取列表
        let (base, log) = test_http::spawn_server(vec![
            (
                401,
                r#"{"error":"DEVICE_AUTH_FAILED","message":"token expired"}"#.to_string(),
            ),
            (200, r#"{"nonce":"n8"}"#.to_string()),
            (200, r#"{"device_token":"tok-new8"}"#.to_string()),
            (200, r#"{"entries":[],"cursor":""}"#.to_string()),
        ])
        .await;
        let dir = temp_dir("allowlist-401");
        let mut id = identity::generate();
        id.device_id = "dev_allowlist40100000000".to_string();
        id.token = "tok-dead".to_string();
        id.save(&dir).unwrap();
        let page = allowlist_list_core(&http_client_test(), &dir, &base, "")
            .await
            .unwrap();
        assert!(page.entries.is_empty());
        assert_eq!(
            identity::load_or_none(&dir).unwrap().unwrap().token,
            "tok-new8",
            "列表腿死 token 已自愈回写"
        );
        assert_eq!(log.lock().unwrap().len(), 4, "list/挑战/换票/list 恰四请求");
        fs::remove_dir_all(&dir).ok();
    }

    /// ㉕ history_list（UR-02 T1）：信封解析（11 字段/next_cursor 透传）+ cursor 编码
    /// 单点断言（D3——时间逗号形 cursor 在 query 层百分号编码，杜绝 TS+Rust 双层编码）。
    #[tokio::test]
    async fn history_list_core_encodes_cursor_and_parses_envelope() {
        let (base, log) = test_http::spawn_server(vec![(
            200,
            r#"{"items":[{"session_id":"sess_it_hist_s1_x","role":"sender","peer_device_id":"dev-b","key_type":"temp","state":"pending","path_type":null,"total_bytes":1000,"transferred_bytes":500,"created_at":"2026-09-28T10:00:00Z","accepted_at":null,"ended_at":null}],"next_cursor":"2026-09-28T10:00:00Z,sess_it_hist_s1_x"}"#.to_string(),
        )])
        .await;
        let dir = temp_dir("hist");
        let mut id = identity::generate();
        // device_id 恒置非空（allowlist 判例同形）：generate() 出空 device_id，
        // save 后 authed 统一层会判 IDENTITY_CORRUPT
        id.device_id = "dev_hist000000000000000".to_string();
        id.token = "tok-h".to_string();
        id.save(&dir).unwrap();
        let out = history_list_core(
            http_client_test(),
            &dir,
            &base,
            Some("2026-09-28T10:00:00Z,sess_it_hist_s1_x"),
            Some(50),
        )
        .await
        .unwrap();
        assert_eq!(out.items.len(), 1);
        assert_eq!(out.items[0].session_id, "sess_it_hist_s1_x");
        assert_eq!(out.items[0].path_type, None);
        assert_eq!(
            out.next_cursor.as_deref(),
            Some("2026-09-28T10:00:00Z,sess_it_hist_s1_x")
        );
        let rec = log.lock().unwrap().clone();
        assert!(
            rec[0]
                .path
                .contains("cursor=2026-09-28T10%3A00%3A00Z%2Csess_it_hist_s1_x"),
            "{}",
            rec[0].path
        );
        assert!(rec[0].path.contains("limit=50"), "{}", rec[0].path);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// ㉔ allowlist_add（2026-09-28 hotfix 十段）：body 恰两键（fingerprint 键名 =
    /// public_key_fingerprint，allowlistAddRequest 实文）+ 201 空对象面；400 信封
    /// 透传（VALIDATION_FAILED——表单先行校验的防绕行第二道吃同一错误面）。
    #[tokio::test]
    async fn allowlist_add_body_and_error_passthrough() {
        let (base, log) = test_http::spawn_server(vec![(201, r#"{}"#.to_string())]).await;
        let dir = temp_dir("allowadd");
        let mut id = identity::generate();
        id.device_id = "dev_allowadd0000000000".to_string();
        id.token = "tok-add".to_string();
        id.save(&dir).unwrap();
        allowlist_add_core(
            &http_client_test(),
            &dir,
            &base,
            "dev_sender000000000009",
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )
        .await
        .unwrap();

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 1);
        assert_eq!(rec[0].path, "/api/v1/allowlist");
        assert!(rec[0].head.contains("Bearer tok-add"));
        let body: serde_json::Value = serde_json::from_str(&rec[0].body).unwrap();
        assert_eq!(body["sender_device_id"], "dev_sender000000000009");
        assert_eq!(
            body["public_key_fingerprint"],
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        );
        fs::remove_dir_all(&dir).ok();

        // 错误臂：400 VALIDATION_FAILED 信封透传
        let (base, _log) = test_http::spawn_server(vec![(
            400,
            r#"{"error":"VALIDATION_FAILED","message":"public_key_fingerprint must be 64 lowercase hex characters"}"#
                .to_string(),
        )])
        .await;
        let dir = temp_dir("allowadd-400");
        let mut id = identity::generate();
        id.device_id = "dev_allowadd4000000000".to_string();
        id.token = "tok-add".to_string();
        id.save(&dir).unwrap();
        let err = allowlist_add_core(
            &http_client_test(),
            &dir,
            &base,
            "dev_sender000000000009",
            "bad",
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "VALIDATION_FAILED");
        fs::remove_dir_all(&dir).ok();
    }

    /// ㉕ allowlist_delete（2026-09-28 hotfix 十段）：DELETE 路径段透传 + Bearer 在档 +
    /// 200 幂等面（无 404——server Remove 0 行亦成功）。
    #[tokio::test]
    async fn allowlist_delete_path_and_idempotent_ok() {
        let (base, log) = test_http::spawn_server(vec![(200, r#"{}"#.to_string())]).await;
        let dir = temp_dir("allowdel");
        let mut id = identity::generate();
        id.device_id = "dev_allowdel0000000000".to_string();
        id.token = "tok-del".to_string();
        id.save(&dir).unwrap();
        allowlist_delete_core(&http_client_test(), &dir, &base, "dev_sender000000000007")
            .await
            .unwrap();

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 1);
        assert!(
            rec[0]
                .head
                .starts_with("DELETE /api/v1/allowlist/dev_sender000000000007"),
            "请求行含方法与路径段: {}",
            rec[0].head
        );
        assert!(rec[0].head.contains("Bearer tok-del"));
        fs::remove_dir_all(&dir).ok();
    }

    /// ㉖ session_accept/reject（2026-09-28 hotfix 十段）：accept 无业务 body（空对象）/
    /// reject body {reason}，路径与 Bearer 逐字；409 SESSION_STATE_CONFLICT 信封透传
    ///（弹窗 Fix-1 闸据 code 判「已 accepted 续走 offer 链」）。
    #[tokio::test]
    async fn session_accept_reject_path_body_and_passthrough() {
        let (base, log) =
            test_http::spawn_server(vec![(200, r#"{}"#.to_string()), (200, r#"{}"#.to_string())])
                .await;
        let dir = temp_dir("sessar");
        let mut id = identity::generate();
        id.device_id = "dev_sessar00000000000".to_string();
        id.token = "tok-acc".to_string();
        id.save(&dir).unwrap();
        session_accept_core(&http_client_test(), &dir, &base, "sess_acc0000000000000")
            .await
            .unwrap();
        session_reject_core(
            &http_client_test(),
            &dir,
            &base,
            "sess_rej0000000000000",
            "declined by receiver",
        )
        .await
        .unwrap();

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 2);
        assert!(rec[0]
            .head
            .starts_with("POST /api/v1/sessions/sess_acc0000000000000/accept"));
        assert!(rec[0].head.contains("Bearer tok-acc"));
        let acc: serde_json::Value = serde_json::from_str(&rec[0].body).unwrap();
        assert_eq!(acc, serde_json::json!({}), "accept 无业务 body（空对象面）");
        assert!(rec[1]
            .head
            .starts_with("POST /api/v1/sessions/sess_rej0000000000000/reject"));
        let rej: serde_json::Value = serde_json::from_str(&rec[1].body).unwrap();
        assert_eq!(rej["reason"], "declined by receiver");
        fs::remove_dir_all(&dir).ok();

        // 错误臂：409 SESSION_STATE_CONFLICT 信封透传（非 pending / 幂等重击面）
        let (base, _log) = test_http::spawn_server(vec![(
            409,
            r#"{"error":"SESSION_STATE_CONFLICT","message":"session is not pending"}"#.to_string(),
        )])
        .await;
        let dir = temp_dir("sessar-409");
        let mut id = identity::generate();
        id.device_id = "dev_sessar40900000000".to_string();
        id.token = "tok-acc".to_string();
        id.save(&dir).unwrap();
        let err = session_accept_core(&http_client_test(), &dir, &base, "sess_old000000000000")
            .await
            .unwrap_err();
        assert_eq!(err.code, "SESSION_STATE_CONFLICT");
        fs::remove_dir_all(&dir).ok();
    }

    /// ㉗ session_complete（UR-05 T2）：路径含 /completion + body transferred_bytes
    /// 键值 + Bearer 在档（200 会话记录响应即弃）；409 SESSION_STATE_CONFLICT 信封
    /// 透传（pending/paused 等门槛外态）。
    #[tokio::test]
    async fn session_complete_path_body_and_passthrough() {
        let (base, log) = test_http::spawn_server(vec![(
            200,
            r#"{"session_id":"sess_cmp000000000000","state":"completed","key_type":"temp","total_bytes":1000,"transferred_bytes":454,"pause_reason":null,"reject_reason":null,"created_at":"2026-09-29T10:00:00Z","accepted_at":null,"ended_at":"2026-09-29T10:05:00Z"}"#.to_string(),
        )])
        .await;
        let dir = temp_dir("sesscmp");
        let mut id = identity::generate();
        id.device_id = "dev_sesscmp0000000000".to_string();
        id.token = "tok-cmp".to_string();
        id.save(&dir).unwrap();
        session_complete_core(
            &http_client_test(),
            &dir,
            &base,
            "sess_cmp000000000000",
            454,
        )
        .await
        .unwrap();

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 1);
        assert!(rec[0]
            .head
            .starts_with("POST /api/v1/sessions/sess_cmp000000000000/completion"));
        assert!(rec[0].head.contains("Bearer tok-cmp"));
        let sent: serde_json::Value = serde_json::from_str(&rec[0].body).unwrap();
        assert_eq!(sent["transferred_bytes"], 454);
        fs::remove_dir_all(&dir).ok();

        // 错误臂：409 SESSION_STATE_CONFLICT 信封透传（门槛外态面）
        let (base, _log) = test_http::spawn_server(vec![(
            409,
            r#"{"error":"SESSION_STATE_CONFLICT","message":"session state does not accept completion report"}"#.to_string(),
        )])
        .await;
        let dir = temp_dir("sesscmp-409");
        let mut id = identity::generate();
        id.device_id = "dev_sesscmp40900000000".to_string();
        id.token = "tok-cmp".to_string();
        id.save(&dir).unwrap();
        let err =
            session_complete_core(&http_client_test(), &dir, &base, "sess_old000000000000", 0)
                .await
                .unwrap_err();
        assert_eq!(err.code, "SESSION_STATE_CONFLICT");
        fs::remove_dir_all(&dir).ok();
    }

    /// ㉗ diag_trace（2026-09-28 hotfix 十一段）：行格式 `[RFC3339] msg` 逐字 + 500
    /// 字符截断（中英混排不劈 UTF-8）+ 512KB 轮转清空重写；RFC3339 已知时刻钉死
    ///（unix 0 与 1700000000 两锚——civil_from_days 手算的漂移即日志时间线全废）。
    #[test]
    fn diag_trace_line_format_truncate_and_rotate() {
        assert_eq!(rfc3339_from_unix(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339_from_unix(1_700_000_000), "2023-11-14T22:13:20Z");

        let dir = temp_dir("diag");
        diag_trace_core(&dir, "hello 埋点").unwrap();
        let content = fs::read_to_string(dir.join("aerofold-debug.log")).unwrap();
        let line = content.trim_end();
        assert!(
            line.starts_with('[') && line.ends_with("] hello 埋点"),
            "{line}"
        );
        // 时间戳段恰 `[YYYY-MM-DDTHH:MM:SSZ]`：分隔符逐位钉死（20 字符 RFC3339 秒精度）
        let ts = &line[1..21];
        assert!(line[..22].ends_with(']'), "{line}");
        for (i, expect) in [
            (4, '-'),
            (7, '-'),
            (10, 'T'),
            (13, ':'),
            (16, ':'),
            (19, 'Z'),
        ] {
            assert_eq!(ts.chars().nth(i), Some(expect), "{ts}");
        }

        // 截断：600 个中文字符 → 恰 500 字符且整行可解码（合法 UTF-8）
        let long = "埋".repeat(600);
        diag_trace_core(&dir, &long).unwrap();
        let content = fs::read_to_string(dir.join("aerofold-debug.log")).unwrap();
        let last = content.lines().last().unwrap();
        let body = last.split("] ").nth(1).unwrap();
        assert_eq!(body.chars().count(), 500);

        // 轮转：预置 >512KB 垃圾 → 下一行写入即清空重写（文件恰剩本行）
        fs::write(dir.join("aerofold-debug.log"), vec![b'x'; 513 * 1024]).unwrap();
        diag_trace_core(&dir, "after-rotate").unwrap();
        let content = fs::read_to_string(dir.join("aerofold-debug.log")).unwrap();
        assert_eq!(content.lines().count(), 1);
        assert!(content.ends_with("] after-rotate\n"), "{content}");
        fs::remove_dir_all(&dir).ok();
    }

    /// ㉘ device_id_get_core（UR-03 T1/D2）：identity.json 缺失 → None（只读零副作用
    /// ——禁触发注册）；在档 → device_id 原样返回。generate() 恒产空 device_id
    ///（identity.rs String::new()），赋值行必须保留；save 的 load 校验不查 token/server
    /// 空串，纯 core 单测不经壳（AppHandle 壳不入单测判例）。
    #[test]
    fn device_id_get_core_none_then_some() {
        let dir = temp_dir("devid");
        assert_eq!(device_id_get_core(&dir), None);
        let mut id = identity::generate();
        id.device_id = "dev_devid000000000000000".to_string();
        id.save(&dir).unwrap();
        assert_eq!(
            device_id_get_core(&dir).as_deref(),
            Some("dev_devid000000000000000")
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn flash_on_truth_table_and_pending_projection() {
        // 真值表：pending ∧ ¬focused 才闪（D1 逐字）
        assert!(!crate::flash_on(false, false));
        assert!(!crate::flash_on(false, true));
        assert!(!crate::flash_on(true, true));
        assert!(crate::flash_on(true, false));
        // 投影面：置位/复位幂等（纯置位，keyring paused 同判例）
        // pending_flash_set 定义于本文件（commands 模块）——super:: 路径（tests 有 use
        // super::*，裸调亦可）；TRAY_PENDING/flash_on 在 lib.rs 根才走 crate:: 路径
        super::pending_flash_set(true);
        use std::sync::atomic::Ordering;
        assert!(crate::TRAY_PENDING.load(Ordering::Relaxed));
        super::pending_flash_set(false);
        assert!(!crate::TRAY_PENDING.load(Ordering::Relaxed));
    }

    // ---- UC-04 A 档 T2 壳测试（沿 fetch_relay_offer_core mock server 判例）----

    /// ㉙ pending_recv_list_core paused 臂：磁盘残留 ∧ 服务端 paused 才进表；字段
    /// 同构透传（contiguous_offset = 2 片 × 1_048_576）；GET path/Bearer 逐字。
    #[tokio::test]
    async fn pending_recv_list_paused_with_disk_state() {
        let dir = temp_dir("pendlist");
        let mut id = identity::generate();
        id.device_id = "dev_pendlist00000000000".to_string();
        id.token = "tok-pend".to_string();
        id.save(&dir).unwrap();

        // recv root 种残留会话甲：两分片已收（T1 判例同款建库）
        let recv_root = temp_dir("pendroot");
        use aerofold_wire::transfer::HelloFile;
        let mut store =
            aerofold_recv::RecvStore::open(&recv_root, "sess-pend0000000000001").unwrap();
        store
            .init_files(
                &[HelloFile {
                    file_id: 0,
                    name: "a.bin".to_string(),
                    size: 4096,
                    blake3: "0".repeat(64),
                }],
                1_048_576,
            )
            .unwrap();
        store.record_chunk(0, 0, 11).unwrap();
        store.record_chunk(0, 1, 22).unwrap();
        drop(store);

        let (base, log) = test_http::spawn_server(vec![(
            200,
            r#"{"session_id":"sess-pend0000000000001","state":"paused","key_type":"temp","total_bytes":4096,"transferred_bytes":2097152,"pause_reason":"peer-offline","reject_reason":null,"created_at":"2026-09-29T00:00:00Z","accepted_at":null,"ended_at":null}"#
                .to_string(),
        )])
        .await;
        let out = pending_recv_list_core(&http_client_test(), &dir, &base, &recv_root)
            .await
            .unwrap();
        assert_eq!(out.len(), 1, "磁盘+paused 双条件命中");
        assert_eq!(out[0].session_id, "sess-pend0000000000001");
        assert_eq!(out[0].files.len(), 1);
        let f = &out[0].files[0];
        assert_eq!(f.file_id, 0);
        assert_eq!(f.name, "a.bin");
        assert_eq!(f.size, 4096);
        assert_eq!(f.contiguous_offset, 2_097_152, "2 片 × chunk_size 换算");
        assert_eq!(f.bitmap_ranges, vec![(0, 11), (1, 22)]);
        assert!(!f.verified_ok);

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 1, "恰一次 session_get");
        assert_eq!(rec[0].path, "/api/v1/sessions/sess-pend0000000000001");
        assert!(rec[0].head.contains("Bearer tok-pend"));
        fs::remove_dir_all(&dir).ok();
        fs::remove_dir_all(&recv_root).ok();
    }

    /// ㉚ pending_recv_list_core 负两臂：服务端 completed（非 paused）不进表但请求
    /// 发出；空 recv root 空表且零出站（磁盘枚举先于 REST）。
    #[tokio::test]
    async fn pending_recv_list_excludes_non_paused_and_empty_root() {
        let dir = temp_dir("pendlist-neg");
        let mut id = identity::generate();
        id.device_id = "dev_pendlistneg00000000".to_string();
        id.token = "tok-pend".to_string();
        id.save(&dir).unwrap();

        let (base, log) = test_http::spawn_server(vec![(
            200,
            r#"{"session_id":"sess-done00000000000001","state":"completed","key_type":"temp","total_bytes":4096,"transferred_bytes":4096,"pause_reason":null,"reject_reason":null,"created_at":"2026-09-29T00:00:00Z","accepted_at":"2026-09-29T00:01:00Z","ended_at":"2026-09-29T00:02:00Z"}"#
                .to_string(),
        )])
        .await;
        let recv_root = temp_dir("pendroot-neg");
        use aerofold_wire::transfer::HelloFile;
        let mut store =
            aerofold_recv::RecvStore::open(&recv_root, "sess-done00000000000001").unwrap();
        store
            .init_files(
                &[HelloFile {
                    file_id: 0,
                    name: "a.bin".to_string(),
                    size: 4096,
                    blake3: "0".repeat(64),
                }],
                1_048_576,
            )
            .unwrap();
        store.record_chunk(0, 0, 11).unwrap();
        drop(store);

        let out = pending_recv_list_core(&http_client_test(), &dir, &base, &recv_root)
            .await
            .unwrap();
        assert!(out.is_empty(), "completed 不进待续收表（防御条款 1）");
        assert_eq!(log.lock().unwrap().len(), 1, "查询仍发出（过滤在响应侧）");

        let empty_root = temp_dir("pendroot-empty");
        let out = pending_recv_list_core(&http_client_test(), &dir, &base, &empty_root)
            .await
            .unwrap();
        assert!(out.is_empty(), "空 root = 零残留");
        fs::remove_dir_all(&dir).ok();
        fs::remove_dir_all(&recv_root).ok();
        fs::remove_dir_all(&empty_root).ok();
    }

    /// ㉛ resume_state_core 逐文件串行 POST：两文件两请求、路径/体形逐字（file_id
    /// string、bitmap_ranges [[idx,crc],…]）；第二文件 409 → Err 带序号「第 2 个
    /// 文件」+ 契约码原样；首文件体不受影响。
    #[tokio::test]
    async fn resume_state_posts_per_file_and_fails_with_index() {
        let dir = temp_dir("resume-state");
        let mut id = identity::generate();
        id.device_id = "dev_resume0000000000000".to_string();
        id.token = "tok-resume".to_string();
        id.save(&dir).unwrap();

        // 成功臂：两文件两击 200 {}（响应体即空对象）
        let (base, log) =
            test_http::spawn_server(vec![(200, "{}".to_string()), (200, "{}".to_string())]).await;
        let files = vec![
            PartFileStateIn {
                file_id: 0,
                name: "a.bin".to_string(),
                size: 4096,
                contiguous_offset: 2_097_152,
                bitmap_ranges: vec![[0, 11], [1, 22]],
                verified_ok: false,
            },
            PartFileStateIn {
                file_id: 1,
                name: "b.bin".to_string(),
                size: 4096,
                contiguous_offset: 0,
                bitmap_ranges: vec![],
                verified_ok: false,
            },
        ];
        resume_state_core(
            &http_client_test(),
            &dir,
            &base,
            "sess-resume000000000001",
            &files,
        )
        .await
        .unwrap();
        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 2, "逐文件串行 POST ×N");
        assert_eq!(
            rec[0].path,
            "/api/v1/sessions/sess-resume000000000001/resume-state"
        );
        assert!(rec[0].head.contains("Bearer tok-resume"));
        // 请求体四键逐字（file_id → wire string；bitmap_ranges 数组对原样）
        let body0: serde_json::Value = serde_json::from_str(&rec[0].body).unwrap();
        assert_eq!(body0["file_id"], "0");
        assert_eq!(body0["contiguous_offset"], 2_097_152);
        assert_eq!(
            body0["bitmap_ranges"],
            serde_json::json!([[0, 11], [1, 22]])
        );
        assert_eq!(body0["verified_ok"], false);
        let body1: serde_json::Value = serde_json::from_str(&rec[1].body).unwrap();
        assert_eq!(body1["file_id"], "1");
        assert_eq!(body1["bitmap_ranges"], serde_json::json!([]));
        fs::remove_dir_all(&dir).ok();

        // 失败臂：第二文件 409 → Err 带序号 + 契约码原样（首文件已成功不回滚不重试）
        let dir = temp_dir("resume-state-409");
        let mut id = identity::generate();
        id.device_id = "dev_resume40900000000000".to_string();
        id.token = "tok-resume".to_string();
        id.save(&dir).unwrap();
        let (base, log) = test_http::spawn_server(vec![
            (200, "{}".to_string()),
            (
                409,
                r#"{"error":"SESSION_STATE_CONFLICT","message":"session state does not accept resume report"}"#
                    .to_string(),
            ),
        ])
        .await;
        let err = resume_state_core(
            &http_client_test(),
            &dir,
            &base,
            "sess-resume000000000001",
            &files,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "SESSION_STATE_CONFLICT", "契约码原样透传");
        let msg = err.message;
        assert!(msg.contains("第 2 个文件"), "带序号：{msg}");
        assert!(
            msg.contains("session state does not accept resume report"),
            "错误原文随行：{msg}"
        );
        assert_eq!(log.lock().unwrap().len(), 2, "失败即止不续发");
        fs::remove_dir_all(&dir).ok();
    }

    // ---- 批 0 T1：file_stats_core 三测试（发送页 stat 回填内核；temp 目录沿本 mod
    // temp_dir 判例 = rest.rs:345 identity_dir 同源 std::env::temp_dir().join(唯一名)）----

    /// ① 存在文件 → size=Some(实际字节数)（5 字节探针；顺序面单测③覆盖）
    #[test]
    fn file_stats_core_existing_file_reports_len() {
        let dir = temp_dir("filestats");
        let p = dir.join("five.bin");
        fs::write(&p, vec![b'x'; 5]).unwrap();
        let path_str = p.to_string_lossy().into_owned();
        // from_ref 而非 &[clone]：clippy cloned_ref_to_slice_refs 单元素切片判例
        let out = file_stats_core(std::slice::from_ref(&path_str));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].path, path_str);
        assert_eq!(out[0].size, Some(5));
        fs::remove_dir_all(&dir).ok();
    }

    /// ② 不存在路径 → size=None（stat 失败折 None，禁 panic——前端留 0 B 与现行为一致）
    #[test]
    fn file_stats_core_missing_path_size_none() {
        let dir = temp_dir("filestats");
        let missing = dir.join("no-such-file.bin");
        let out = file_stats_core(&[missing.to_string_lossy().into_owned()]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].size, None);
        fs::remove_dir_all(&dir).ok();
    }

    /// ③ 两项输入（一存在一不存在）→ 长度=2 且顺序与输入一致（SendScreen 回填按
    /// abs_path 对位，乱序即错位回填）
    #[test]
    fn file_stats_core_two_inputs_order_preserved() {
        let dir = temp_dir("filestats");
        let hit = dir.join("hit.bin");
        fs::write(&hit, b"abcde").unwrap();
        let miss = dir.join("miss.bin");
        let paths = vec![
            hit.to_string_lossy().into_owned(),
            miss.to_string_lossy().into_owned(),
        ];
        let out = file_stats_core(&paths);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].path, paths[0]);
        assert_eq!(out[0].size, Some(5));
        assert_eq!(out[1].path, paths[1]);
        assert_eq!(out[1].size, None);
        fs::remove_dir_all(&dir).ok();
    }

    // ---- 批 0 T4：me 两内核测试（GET/PATCH /api/v1/devices/me；应答器沿 ㉛
    // resume_state 本地区块判例，dir 注入沿上方 temp_dir+identity 落盘判例——
    // authed_send 前置 identity_or_missing，空目录即 IDENTITY_MISSING）----

    /// me 五键全形状响应（me.go meResponse :24-30 逐字；GET/PATCH 200 同形）
    fn me_ok_body() -> String {
        r#"{"device_id":"dev_x","name":"n","platform":"windows","receiving_paused":true,"created_at":"2026-10-01T00:00:00Z"}"#
            .to_string()
    }

    /// get_me_core：mock 200 五键 JSON → 五键全解析、receiving_paused==true；
    /// 请求 method=GET、path=/api/v1/devices/me（me.go meHandler 路由逐字）。
    #[tokio::test]
    async fn me_get_core_parses_five_keys_get_method_and_path() {
        let dir = temp_dir("me-get");
        let mut id = identity::generate();
        id.device_id = "dev_meget0000000000000".to_string();
        id.token = "tok-me".to_string();
        id.save(&dir).unwrap();
        let (base, log) = test_http::spawn_server(vec![(200, me_ok_body())]).await;
        let info = get_me_core(&http_client_test(), &dir, &base).await.unwrap();
        assert_eq!(info.device_id, "dev_x");
        assert_eq!(info.name, "n");
        assert_eq!(info.platform, "windows");
        assert!(info.receiving_paused, "五键解析 receiving_paused=true");
        assert_eq!(info.created_at, "2026-10-01T00:00:00Z");

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 1);
        assert_eq!(rec[0].path, "/api/v1/devices/me");
        let method = rec[0]
            .head
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap();
        assert_eq!(method, "GET", "读面走 GET 腿");
        assert!(rec[0].head.contains("Bearer tok-me"));
        fs::remove_dir_all(&dir).ok();
    }

    /// me_set_receiving_paused_core(true)：请求 method=PATCH、path 同 GET、body 逐字
    /// {"receiving_paused":true}——禁捎带 name（me.go patchMeHandler :96-100 未知字段
    /// 400 面，body 串全等断言即单键+无双键同时锁定）；mock 200 回全形状 → 返回
    /// receiving_paused==true。
    #[tokio::test]
    async fn me_set_receiving_paused_core_patches_body_verbatim() {
        let dir = temp_dir("me-patch");
        let mut id = identity::generate();
        id.device_id = "dev_mepatch000000000000".to_string();
        id.token = "tok-me".to_string();
        id.save(&dir).unwrap();
        let (base, log) = test_http::spawn_server(vec![(200, me_ok_body())]).await;
        let info = me_set_receiving_paused_core(&http_client_test(), &dir, &base, true)
            .await
            .unwrap();
        assert!(
            info.receiving_paused,
            "200 全形状回读 receiving_paused=true"
        );

        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 1);
        assert_eq!(rec[0].path, "/api/v1/devices/me");
        let method = rec[0]
            .head
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap();
        assert_eq!(method, "PATCH", "写面走 PATCH 腿");
        // 逐字全等：恰单键 receiving_paused=true，含 name 或多余键即断言红
        assert_eq!(rec[0].body, r#"{"receiving_paused":true}"#);
        fs::remove_dir_all(&dir).ok();
    }
}
