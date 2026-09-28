//! REST 薄封装（U-C-01 T7）：reqwest Client + base_url 注入；C-1 协议常数单源。
//! 鉴权头镜像 client/src/lib/api/rest.ts:78 既有约定：`Authorization: Bearer {token}`。

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use ed25519_dalek::{Signer as _, SigningKey};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::time::Duration;

/// 挑战前缀——逐字镜像 server/internal/auth/nonce.go:26（CanonicalNoncePrefix），
/// 唯一出处彼处、此处禁改写：漂移 = 全部验签 401（T8 WS 鉴权同消费此常量）。
pub const CANONICAL_NONCE_PREFIX: &str = "aerofold:device-auth:";

#[derive(Debug)]
pub enum RestError {
    /// 非 2xx：status + 服务端错误信封（error/message，可解析时携带——契约码
    /// 唯一权威在服务端，本地禁自造映射覆盖之）。
    Status {
        status: u16,
        code: Option<String>,
        message: Option<String>,
    },
    /// 传输/解码失败（连接拒、超时、响应体非契约 JSON）。
    Transport(String),
}

impl std::fmt::Display for RestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RestError::Status {
                status,
                code,
                message,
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

pub struct RestClient {
    http: reqwest::Client,
    /// 形如 `https://host`（无尾斜杠；构造时归一）。
    base_url: String,
}

impl RestClient {
    /// Client 为 Arc 内核，clone 廉价——壳/核共用连接池，此处仅挂 base_url。
    pub fn new(http: reqwest::Client, base_url: &str) -> Self {
        RestClient {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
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

    /// POST JSON + 附加头（2026-09-28 hotfix 发起链二段）：/pair 的 Idempotency-Key
    /// 契约 §2.4 强制（缺头 400 VALIDATION_FAILED）——post_json 无额外头通道，为不动
    /// 既有调用点单列本面；错误信封/2xx 解析仍走 send 单路（禁旁路自建解析）。
    pub async fn post_json_with_headers<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &impl Serialize,
        token: Option<&str>,
        headers: &[(&str, &str)],
    ) -> Result<T, RestError> {
        let mut req = self.http.post(self.url(path)).json(body);
        if let Some(tok) = token {
            req = req.bearer_auth(tok);
        }
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        self.send(req).await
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
            // 信封可解析则原样上抛 error/message（server 契约码），否则 None 走本地兜底
            let (code, message) = parse_envelope(&text);
            return Err(RestError::Status {
                status,
                code,
                message,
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
}

fn parse_envelope(text: &str) -> (Option<String>, Option<String>) {
    match serde_json::from_str::<ErrorEnvelope>(text) {
        Ok(env) => (Some(env.error), Some(env.message)),
        Err(_) => (None, None),
    }
}

/// 生产客户端构造（壳层用）：15s 总超时——命令面是交互请求，挂死无益；
/// rustls-tls（C-9 default-features=false 已钉，KI-018 干扰面由 TLS1.3 承担）。
pub fn http_client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
}

#[cfg(test)]
pub(crate) fn http_client_test() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap()
}
