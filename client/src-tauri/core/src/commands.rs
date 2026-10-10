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

use serde::Serialize;

use crate::identity::{self, IdentityError};
use crate::rest::RestError;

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

/// 目录解析注入缝（CTR-N2 修订：惰性闭包形）——strict 臂 `?` 原错透传 / upsert 面
/// 静默吞，双失败策略逐字保真（PathBuf 直参表达不了「解析失败但继续」）；壳侧构造
/// 闭包 = `resolve_identity_dir` 逐字委托（keyring 每轮现解同缝）。
pub type DirFn = Arc<dyn Fn() -> Result<PathBuf, CmdError> + Send + Sync>;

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

/// RestError → CmdError（协议码映射唯一入口，审查 P3 修：presence.rs 复用本函数，
/// 禁他处再建 status→code 表）。批 0 T2/C-3：Status 臂透传信封 retry_after_seconds
///（429 面；None 时 serde skip——前端按缺席判定）。
pub fn to_cmd_error(e: RestError) -> CmdError {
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

pub fn identity_or_missing(dir: &Path) -> Result<crate::identity::Identity, CmdError> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
