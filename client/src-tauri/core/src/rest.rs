//! REST 薄封装（U-C-01 T7）：reqwest Client + base_url 注入；C-1 协议常数单源。
//! 鉴权头镜像 client/src/lib/api/rest.ts:78 既有约定：`Authorization: Bearer {token}`。

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use ed25519_dalek::{Signer as _, SigningKey};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::commands::CmdError;

/// 挑战前缀——逐字镜像 server/internal/auth/nonce.go:26（CanonicalNoncePrefix），
/// 唯一出处彼处、此处禁改写：漂移 = 全部验签 401（T8 WS 鉴权同消费此常量）。
pub const CANONICAL_NONCE_PREFIX: &str = "aerofold:device-auth:";

#[derive(Debug)]
pub enum RestError {
    /// 非 2xx：status + 服务端错误信封（error/message，可解析时携带——契约码
    /// 唯一权威在服务端，本地禁自造映射覆盖之）。retry_after_seconds = 信封
    /// details 内的 429 重试间隔秒数（批 0 T2/C-4，仅信封携带时非 None）。
    Status {
        status: u16,
        code: Option<String>,
        message: Option<String>,
        retry_after_seconds: Option<u64>,
    },
    /// 传输/解码失败（连接拒、超时、响应体非契约 JSON）。
    Transport(String),
}

impl std::fmt::Display for RestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // retry_after_seconds 不入 Display（日志面无需秒数；`..` 免未用变量告警）
            RestError::Status {
                status,
                code,
                message,
                ..
            } => write!(f, "http {status} {code:?}: {message:?}"),
            RestError::Transport(m) => write!(f, "transport: {m}"),
        }
    }
}

/// C-1 签名：ed25519_sign(secret, (prefix+nonce) 的 UTF-8 字节)，输出 base64
/// **标准带填充**（服务端 base64.StdEncoding 验签——无填充必 401）。
pub fn sign_nonce(secret: &[u8; 32], nonce: &str) -> String {
    let signing = SigningKey::from_bytes(secret);
    let msg = format!("{CANONICAL_NONCE_PREFIX}{nonce}");
    B64.encode(signing.sign(msg.as_bytes()).to_bytes())
}

// ---- C-1 换票 wire 面（2026-09-28 hotfix 七段自 commands.rs 下沉）：challenge/token
// 两腿被注册链与刷新链共用，单一出处禁漂移（presence.rs 的同名结构是 WS 腿独立面）。

#[derive(Serialize)]
pub struct ChallengeRequest<'a> {
    pub device_id: &'a str,
}

#[derive(Deserialize)]
pub struct ChallengeResponse {
    pub nonce: String,
}

#[derive(Serialize)]
pub struct TokenRequest<'a> {
    pub device_id: &'a str,
    pub nonce: &'a str,
    pub signature: &'a str,
}

#[derive(Deserialize)]
pub struct TokenResponse {
    pub device_token: String,
}

/// resume-state 单文件请求体（UC-04 T2/C1；server sessions.go:456-461
/// resumeStateRequest 四键逐字，勿抄 :463 转发载荷——后者多 session_id 键）。
/// file_id 服务端为 string（M1 不查表校验）；contiguous_offset = int64 字节；
/// bitmap_ranges 序列化为 [[idx,crc],…] 数组对（[u64;2] 与服务端 [2]uint64 同形）。
#[derive(Serialize)]
pub struct ResumeStateFile {
    pub file_id: String,
    pub contiguous_offset: i64,
    pub bitmap_ranges: Vec<[u64; 2]>,
    pub verified_ok: bool,
}

pub struct RestClient {
    http: reqwest::Client,
    /// 形如 `https://host`（无尾斜杠；构造时归一）。
    base_url: String,
    /// 身份目录上下文（`with_identity` 变体）：authed_* 面 401 死 token 时重签回写的
    /// 落点；None = 无鉴权面（`new` 构造，既有调用点零涟漪）。
    identity_dir: Option<PathBuf>,
}

impl RestClient {
    /// Client 为 Arc 内核，clone 廉价——壳/核共用连接池，此处仅挂 base_url。
    pub fn new(http: reqwest::Client, base_url: &str) -> Self {
        RestClient {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            identity_dir: None,
        }
    }

    /// 携身份上下文变体（2026-09-28 hotfix 七段）：authed_* 面遇 401 可就地
    /// challenge→sign→token 重签回写 identity.json（目录解析序与壳层同源）。
    pub fn with_identity(http: reqwest::Client, base_url: &str, dir: &Path) -> Self {
        RestClient {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            identity_dir: Some(dir.to_path_buf()),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    /// POST JSON（C-1/C-7 面）；token 携带时加 Bearer 头（rest.ts:78 镜像）。
    pub async fn post_json<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &impl Serialize,
        token: Option<&str>,
    ) -> Result<T, RestError> {
        let mut req = self.http.post(self.url(path)).json(body);
        if let Some(tok) = token {
            req = req.bearer_auth(tok);
        }
        self.send(req).await
    }

    /// POST JSON + 鉴权（authed 统一层，2026-09-28 hotfix 七段）：Bearer 现取自
    /// with_identity 目录，401 DEVICE_AUTH_FAILED 自动重签回写后重试恰一次。
    pub async fn authed_post_json<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &impl Serialize,
    ) -> Result<T, CmdError> {
        self.authed_send(|tok| self.http.post(self.url(path)).json(body).bearer_auth(tok))
            .await
    }

    /// authed POST + 附加头：头值经 `headers` 闭包**每次尝试现生成**——/pair 的
    /// Idempotency-Key 每击新生成（契约 §2.4 防重放不防双击；401=服务端未受理，
    /// 重试按「新发起」出键），静态切片会让重试复用同键，故闭包化。
    pub async fn authed_post_json_with_headers<T: DeserializeOwned, H>(
        &self,
        path: &str,
        body: &impl Serialize,
        headers: H,
    ) -> Result<T, CmdError>
    where
        H: Fn() -> Vec<(&'static str, String)>,
    {
        self.authed_send(|tok| {
            let mut req = self.http.post(self.url(path)).json(body).bearer_auth(tok);
            for (k, v) in headers() {
                req = req.header(k, v);
            }
            req
        })
        .await
    }

    /// authed GET JSON：同统一层 401 感知重试（keyring/session 面共用）。
    pub async fn authed_get_json<T: DeserializeOwned>(&self, path: &str) -> Result<T, CmdError> {
        self.authed_send(|tok| self.http.get(self.url(path)).bearer_auth(tok))
            .await
    }

    /// authed DELETE JSON：同统一层 401 感知重试（allowlist 移除面，2026-09-28
    /// hotfix 十段增补——移除幂等 200 {}，无 404 面）。
    pub async fn authed_delete_json<T: DeserializeOwned>(&self, path: &str) -> Result<T, CmdError> {
        self.authed_send(|tok| self.http.delete(self.url(path)).bearer_auth(tok))
            .await
    }

    /// authed PATCH JSON（批 0 T4/C-9 逐字签名）：/me receiving_paused 写面；401
    /// 刷新链经 authed_send 既有面继承（rest.rs:199-225 统一层，禁另建第二刷新点）。
    pub async fn authed_patch_json<B: serde::Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, CmdError> {
        self.authed_send(|token| {
            self.http
                .patch(self.url(path))
                .bearer_auth(token)
                .json(body)
        })
        .await
    }

    /// resume-state 上报（UC-04 T2/C1）：POST /api/v1/sessions/{id}/resume-state，
    /// 401 自愈走 authed 统一层（调用方以 with_identity 构造 RestClient）。
    /// 响应体即 `{}`——200 即成功；Value 承接（send() 要求 DeserializeOwned，禁 `()`）。
    pub async fn resume_state(
        &self,
        session_id: &str,
        body: &ResumeStateFile,
    ) -> Result<serde_json::Value, CmdError> {
        self.authed_post_json(&format!("/api/v1/sessions/{session_id}/resume-state"), body)
            .await
    }

    /// authed_* 共同内核（统一层唯一 401 刷新点，七段收编三包装点+keyring 链的手工
    /// 分支）：首击带 identity.json 现 token；401（信封码 DEVICE_AUTH_FAILED，无信封
    /// 亦由 fallback_code 同码收敛）= 死 token（与业务真伪无关）→ refresh_device_token
    /// 重签回写后重试恰一次；再 401 属设备真失效如实上抛（防循环）；非 401 零刷新
    /// 直接透传。
    async fn authed_send<T: DeserializeOwned, F>(&self, build: F) -> Result<T, CmdError>
    where
        // 每次调用现构造请求（重试=全新请求面：幂等键/JSON 体不跨击复用）
        F: Fn(&str) -> reqwest::RequestBuilder,
    {
        let dir = self
            .identity_dir
            .as_deref()
            .ok_or_else(|| CmdError::internal("authed_* requires RestClient::with_identity"))?;
        let token = crate::commands::identity_or_missing(dir)?.token;
        let first = self
            .send(build(&token))
            .await
            .map_err(crate::commands::to_cmd_error);
        match first {
            Ok(v) => Ok(v),
            Err(err) => {
                if err.code != "DEVICE_AUTH_FAILED" {
                    return Err(err);
                }
                let fresh = refresh_device_token(&self.http, dir, &self.base_url).await?;
                self.send(build(&fresh))
                    .await
                    .map_err(crate::commands::to_cmd_error)
            }
        }
    }

    /// GET JSON（T8 session_get 面；token 必带——端点表 Bearer 列）。
    pub async fn get_json<T: DeserializeOwned>(
        &self,
        path: &str,
        token: &str,
    ) -> Result<T, RestError> {
        self.send(self.http.get(self.url(path)).bearer_auth(token))
            .await
    }

    async fn send<T: DeserializeOwned>(
        &self,
        req: reqwest::RequestBuilder,
    ) -> Result<T, RestError> {
        let resp = req
            .send()
            .await
            .map_err(|e| RestError::Transport(e.to_string()))?;
        let status = resp.status().as_u16();
        let text = resp
            .text()
            .await
            .map_err(|e| RestError::Transport(e.to_string()))?;
        if !(200..300).contains(&status) {
            // 信封可解析则原样上抛 error/message + details.retry_after_seconds（429 面，
            // 批 0 T2/C-4），否则 None 走本地兜底
            let (code, message, retry_after_seconds) = parse_envelope(&text);
            return Err(RestError::Status {
                status,
                code,
                message,
                retry_after_seconds,
            });
        }
        serde_json::from_str(&text).map_err(|e| RestError::Transport(format!("bad json: {e}")))
    }
}

#[derive(serde::Deserialize)]
struct ErrorEnvelope {
    error: String,
    #[serde(default)]
    message: String,
    /// 信封可选扩展面（server errors.go `details,omitempty`）：429 时携
    /// retry_after_seconds（批 0 T2/C-4）；缺 details 的信封零涟漪。
    #[serde(default)]
    details: Option<EnvelopeDetails>,
}

#[derive(serde::Deserialize)]
struct EnvelopeDetails {
    #[serde(default)]
    retry_after_seconds: Option<u64>,
}

/// 三元返回（批 0 T2/C-4）：error/message 同既有面，第三元 = details.retry_after_seconds
/// （信封不可解析或无 details 时 None——调用方据 status 走本地 fallback，禁伪造秒数）。
fn parse_envelope(text: &str) -> (Option<String>, Option<String>, Option<u64>) {
    match serde_json::from_str::<ErrorEnvelope>(text) {
        Ok(env) => (
            Some(env.error),
            Some(env.message),
            env.details.and_then(|d| d.retry_after_seconds),
        ),
        Err(_) => (None, None, None),
    }
}

/// REST token 刷新（2026-09-28 hotfix 三段引入、七段自 commands.rs 下沉统一层）：
/// identity.json 的 token 是注册时一次性 JWT（契约 §2.2 十分钟时效），死后 REST 全线
/// 401 DEVICE_AUTH_FAILED——WS 面每次现签 nonce 故不受累。challenge→sign_nonce→token
/// 口径照注册链逐字（签名串 = CANONICAL_NONCE_PREFIX+nonce，本文件单源）；成功后
/// load-modify-save 只回写 token 并**返回新 token**（authed_send 重试面免二次读档；
/// Identity::save 是全量覆写，故整份 load 后改字段——禁手搓半份身份覆档抹 device_id）。
pub async fn refresh_device_token(
    client: &reqwest::Client,
    dir: &Path,
    server: &str,
) -> Result<String, CmdError> {
    let mut id = crate::commands::identity_or_missing(dir)?;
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
        .map_err(crate::commands::to_cmd_error)?;
    let signature = sign_nonce(&id.secret_key, &ch.nonce);
    let tok: TokenResponse = rest
        .post_json(
            "/api/v1/devices/auth/token",
            &TokenRequest {
                device_id: &id.device_id,
                nonce: &ch.nonce,
                signature: &signature,
            },
            None,
        )
        .await
        .map_err(crate::commands::to_cmd_error)?;
    id.token = tok.device_token.clone();
    id.save(dir)?;
    Ok(tok.device_token)
}

/// 生产客户端构造（壳层用）：15s 总超时——命令面是交互请求，挂死无益；
/// rustls-tls（C-9 default-features=false 已钉，KI-018 干扰面由 TLS1.3 承担）。
pub fn http_client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
}

// AN-05 T3 补位（E0425）：cfg(test) 对依赖 crate 恒关——壳内单测经模块再出口消费
// 本件时 core 以非 test 形态编译，门控必摘；无条件 pub = transport-quic testutil
// 判例（PC-01 单源收敛，生产路径禁用）
pub fn http_client_test() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap()
}

#[cfg(test)]
mod tests {
    //! authed 统一层直测（2026-09-28 hotfix 七段）：三包装点 ⑭⑮⑱ 测的是「经统一层
    //! 后的核行为」，此处锁统一层本身的 401 重试/透传/头再生语义（mock = commands
    //! crate::testutil::spawn_server 手卷应答器）。

    use super::*;
    use crate::testutil::spawn_server;
    use std::time::{SystemTime, UNIX_EPOCH};

    /// 隔离身份目录：落盘带指定 token 的合法身份（authed 面现取 token 的供给源）。
    fn identity_dir(tag: &str, token: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "aerofold-rest-test-{tag}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut id = crate::identity::generate();
        id.device_id = format!("dev_rest{tag}000000000000");
        id.token = token.to_string();
        id.save(&dir).unwrap();
        dir
    }

    /// 统一层 401 感知重试（GET 腿）：首击 401 → challenge/token 重签回写 → 重试
    /// 恰一次成功；重试 Bearer=新 token（首击=旧），共恰四请求；返回新 token。
    #[tokio::test]
    async fn authed_get_json_401_refreshes_and_retries_once() {
        let (base, log) = spawn_server(vec![
            (
                401,
                r#"{"error":"DEVICE_AUTH_FAILED","message":"token expired"}"#.to_string(),
            ),
            (200, r#"{"nonce":"rn1"}"#.to_string()),
            (200, r#"{"device_token":"tok-new"}"#.to_string()),
            (200, r#"{"ok":true}"#.to_string()),
        ])
        .await;
        let dir = identity_dir("retry", "tok-old");
        let rest = RestClient::with_identity(http_client_test(), &base, &dir);
        let out: serde_json::Value = rest.authed_get_json("/api/v1/receive/keys").await.unwrap();
        assert_eq!(out["ok"].as_bool(), Some(true));

        let fresh = crate::identity::load_or_none(&dir).unwrap().unwrap();
        assert_eq!(fresh.token, "tok-new", "重签 token 已回写");
        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 4, "GET/挑战/换票/GET 恰四请求");
        assert!(rec[0].head.contains("Bearer tok-old"), "首击旧 token");
        assert_eq!(rec[1].path, "/api/v1/devices/auth/challenge");
        assert_eq!(rec[2].path, "/api/v1/devices/auth/token");
        assert_eq!(rec[3].path, "/api/v1/receive/keys");
        assert!(rec[3].head.contains("Bearer tok-new"), "重试新 token");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// 非 401（403 信封 KEY_INVALID）零刷新零重试直接透传（防循环负向锚）；
    /// 身份缺失 → IDENTITY_MISSING 且零出站。
    #[tokio::test]
    async fn authed_passthrough_non_401_and_identity_missing() {
        let (base, log) = spawn_server(vec![(
            403,
            r#"{"error":"KEY_SLOT_LIMIT_REACHED","message":"fixed key slot limit reached"}"#
                .to_string(),
        )])
        .await;
        let dir = identity_dir("passthrough", "tok-keep");
        let rest = RestClient::with_identity(http_client_test(), &base, &dir);
        let err: CmdError = rest
            .authed_post_json::<serde_json::Value>(
                "/api/v1/receive/keys",
                &serde_json::json!({ "type": "fixed" }),
            )
            .await
            .unwrap_err();
        assert_eq!(err.code, "KEY_SLOT_LIMIT_REACHED");
        assert_eq!(log.lock().unwrap().len(), 1, "非 401 禁盲重试");
        assert_eq!(
            crate::identity::load_or_none(&dir).unwrap().unwrap().token,
            "tok-keep",
            "透传链不触身份档"
        );
        std::fs::remove_dir_all(&dir).ok();

        let missing_dir = std::env::temp_dir().join(format!(
            "aerofold-rest-test-missing-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let (base2, log2) = spawn_server(vec![]).await;
        let rest2 = RestClient::with_identity(http_client_test(), &base2, &missing_dir);
        let err: CmdError = rest2
            .authed_get_json::<serde_json::Value>("/api/v1/receive/keys")
            .await
            .unwrap_err();
        assert_eq!(err.code, "IDENTITY_MISSING");
        assert_eq!(log2.lock().unwrap().len(), 0, "身份缺失零出站");
    }

    /// 头再生语义：with_headers 闭包每次尝试现调——重试击的 Idempotency-Key 与首击
    /// 不同（401=未受理，重试按「新发起」出键，契约 §2.4）。
    #[tokio::test]
    async fn authed_headers_regenerated_per_attempt() {
        let (base, log) = spawn_server(vec![
            (
                401,
                r#"{"error":"DEVICE_AUTH_FAILED","message":"token expired"}"#.to_string(),
            ),
            (200, r#"{"nonce":"rn2"}"#.to_string()),
            (200, r#"{"device_token":"tok-new"}"#.to_string()),
            (200, r#"{"session_id":"sess_ok000000000000"}"#.to_string()),
        ])
        .await;
        let dir = identity_dir("headers", "tok-old");
        let rest = RestClient::with_identity(http_client_test(), &base, &dir);
        let counter = std::sync::atomic::AtomicUsize::new(0);
        let out: serde_json::Value = rest
            .authed_post_json_with_headers(
                "/api/v1/pair",
                &serde_json::json!({ "key": "k" }),
                || {
                    counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    vec![(
                        "Idempotency-Key",
                        format!(
                            "idem-{:04}",
                            counter.load(std::sync::atomic::Ordering::SeqCst)
                        ),
                    )]
                },
            )
            .await
            .unwrap();
        assert_eq!(out["session_id"], "sess_ok000000000000");

        let idem = |head: &str| {
            head.lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("idempotency-key")
                        .then(|| v.trim().to_string())
                })
                .unwrap()
        };
        let rec = log.lock().unwrap().clone();
        assert_eq!(rec.len(), 4);
        assert_ne!(
            idem(&rec[0].head),
            idem(&rec[3].head),
            "重试击必须换新幂等键（闭包每击现调）"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// 批 0 T2（C-4）：429 真实信封（fixture 逐字 = plan §3-1，形状锚 server errors.go
    /// errorEnvelope + devices.go writeRateLimited）→ 三元全解出，第三元 17 秒。
    #[test]
    fn envelope_parses_rate_limit_retry_after() {
        let (code, message, retry_after) = parse_envelope(
            r#"{"error":"RATE_LIMITED","message":"rate limit exceeded","details":{"retry_after_seconds":17},"request_id":"x"}"#,
        );
        assert_eq!(code.as_deref(), Some("RATE_LIMITED"));
        assert_eq!(message.as_deref(), Some("rate limit exceeded"));
        assert_eq!(retry_after, Some(17));
    }

    /// 批 0 T2（C-4）：无 details 信封（非 429 错误常态）→ 第三元 None（可选面零涟漪）。
    #[test]
    fn envelope_without_details_retry_after_none() {
        let (code, message, retry_after) = parse_envelope(r#"{"error":"X","message":"y"}"#);
        assert_eq!(code.as_deref(), Some("X"));
        assert_eq!(message.as_deref(), Some("y"));
        assert_eq!(retry_after, None);
    }
}
