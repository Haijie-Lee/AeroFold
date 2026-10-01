//! 客户端 ticket 解析：JWT payload base64url（unpadded）取 sid/role，不验签（R1-RA13）。
//!
//! litmus#5：JWT 标准编码 = base64url **unpadded**——标准 base64 引擎解码必失败，
//! 故必须用 `URL_SAFE_NO_PAD` 引擎。不验签的理由：payload 仅用于 E2E prologue 绑定，
//! 授权语义由中继 verify（T2 relayticket 前四步）承担，客户端不重复信任判断。
//!
//! 不引 JSON 运行时依赖的理由：claims 形态由 T2 `relayticket` 冻结（Go encoding/json
//! 紧凑序化、键序固定），sid=32hex、role∈{host,guest} 恒无转义字符——引号感知的
//! 定点提取即完备；serde_json 仅入 dev-dependencies（向量双吃），与 aerofold-wire 同宽。

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

use aerofold_transport::TransportError;

/// ticket role claim（§3.2）。EG-4 角色契约的客户端推导源：initiator=host、responder=guest。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    Host,
    Guest,
}

impl Role {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Role::Host => "host",
            Role::Guest => "guest",
        }
    }

    /// 对端角色（fake relay 作对端模拟器时推导自己的 Noise 角色；仅测试件消费）。
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn opposite(self) -> Role {
        match self {
            Role::Host => Role::Guest,
            Role::Guest => Role::Host,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct TicketInfo {
    pub sid: String,
    pub role: Role,
}

/// 解析 ticket：`header.payload.signature` 三段；只解 payload 取 sid/role。
/// 形态错误一律 `TransportError::Handshake`（E2E 材料错 = R5 硬失败语义域，无降级路径）。
pub(crate) fn parse_ticket(ticket: &str) -> Result<TicketInfo, TransportError> {
    let bad = |m: String| TransportError::Handshake(format!("ticket: {m}"));
    let mut parts = ticket.split('.');
    let payload_b64 = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(_), Some(p), Some(_), None) => p,
        _ => return Err(bad("not a 3-part JWT".into())),
    };
    // URL_SAFE_NO_PAD：JWT 标准编码（litmus#5——标准 base64 引擎在此必失败）
    let payload = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|e| bad(format!("payload base64url decode: {e}")))?;
    let sid =
        extract_string_claim(&payload, "sid").ok_or_else(|| bad("sid claim missing".into()))?;
    if sid.len() != 32 || !sid.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad("sid is not 32 hex chars".into()));
    }
    let role = match extract_string_claim(&payload, "role").as_deref() {
        Some("host") => Role::Host,
        Some("guest") => Role::Guest,
        _ => return Err(bad("role claim not host/guest".into())),
    };
    Ok(TicketInfo { sid, role })
}

/// 引号感知的顶层字符串 claim 提取。值域（hex/小写英文）无转义面，无需完整 JSON 解析。
fn extract_string_claim(json: &[u8], key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = find_sub(json, needle.as_bytes())?;
    let mut i = pos + needle.len();
    while i < json.len() && (json[i] == b' ' || json[i] == b'\t') {
        i += 1;
    }
    if json.get(i) != Some(&b':') {
        return None;
    }
    i += 1;
    while i < json.len() && (json[i] == b' ' || json[i] == b'\t') {
        i += 1;
    }
    if json.get(i) != Some(&b'"') {
        return None;
    }
    i += 1;
    let start = i;
    while i < json.len() {
        match json[i] {
            b'\\' => i += 2, // 值域无转义；防御性跳过
            b'"' => {
                return std::str::from_utf8(&json[start..i])
                    .ok()
                    .map(str::to_string);
            }
            _ => i += 1,
        }
    }
    None
}

fn find_sub(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ticket_extracts_sid_and_role() {
        // payload 与 T2 冻结 claims 形态同构（Go encoding/json 紧凑序）
        let payload = r#"{"v":1,"sid":"0123456789abcdef0123456789abcdef","role":"host","fp":"aa","iat":1,"exp":2,"jti":"x","max_attach":16}"#;
        let ticket = format!(
            "{}.{}.sig",
            URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#),
            URL_SAFE_NO_PAD.encode(payload)
        );
        let info = parse_ticket(&ticket).expect("parses");
        assert_eq!(info.sid, "0123456789abcdef0123456789abcdef");
        assert_eq!(info.role, Role::Host);
        assert_eq!(info.role.opposite(), Role::Guest);
    }

    #[test]
    fn parse_ticket_guest_role() {
        let payload = r#"{"v":1,"sid":"ffffffffffffffffffffffffffffffff","role":"guest"}"#;
        let ticket = format!("h.{}.s", URL_SAFE_NO_PAD.encode(payload));
        assert_eq!(parse_ticket(&ticket).unwrap().role, Role::Guest);
    }

    #[test]
    fn parse_ticket_rejects_bad_shapes() {
        // 非 3 段 / 非法 base64url（标准 base64 带垫） / 缺 sid / sid 非 32hex / role 越界
        assert!(parse_ticket("a.b").is_err());
        assert!(parse_ticket("a.?+bad.s").is_err()); // 标准base64字符集（+/）在 base64url 域必拒
        let no_sid = format!("h.{}.s", URL_SAFE_NO_PAD.encode(r#"{"v":1,"role":"host"}"#));
        assert!(parse_ticket(&no_sid).is_err());
        let short_sid = format!(
            "h.{}.s",
            URL_SAFE_NO_PAD.encode(r#"{"sid":"abc","role":"host"}"#)
        );
        assert!(parse_ticket(&short_sid).is_err());
        let bad_role = format!(
            "h.{}.s",
            URL_SAFE_NO_PAD.encode(r#"{"sid":"0123456789abcdef0123456789abcdef","role":"peer"}"#)
        );
        assert!(parse_ticket(&bad_role).is_err());
    }
}
