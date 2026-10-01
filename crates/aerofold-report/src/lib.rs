//! AeroFold relay-usage 控制面上报客户端（U-M2-08 T4；plan 矩阵 C-C）。
//!
//! ## HTTP/1.1 手写要点（G1 红线：禁第三方 HTTP 客户端族，本模块即全部实现面）
//!
//! - 传输：tokio `TcpStream`，**仅 `http://` 明文**——生产基址经 ssh 隧道/ECS 内网
//!   （2026-09-26 实测公网控制面不可达，/api/* 全部走隧道基址），无 TLS 面。
//! - 请求线形（头序固定，测试①逐字断言）：
//!   `POST <path> HTTP/1.1\r\nHost: <authority>\r\nContent-Type: application/json\r\n`
//!   `Authorization: Bearer <token>\r\nContent-Length: N\r\nConnection: close\r\n\r\n<body>`
//!   （GET 无 Content-Type/Content-Length/body 三件）。
//! - 响应解析仅支持 `HTTP/1.1 2xx` + `Content-Length` 定长体；`Transfer-Encoding:
//!   chunked`、重定向（3xx）、1xx informational、HTTP/1.0 一律 `ReportError::Protocol`
//!   显式失败——本客户端是单请求短连接（Connection: close），不做能力协商。
//! - 时间预算（I-1）：connect 与逐次 read 均带上界（默认 CONNECT_BUDGET/READ_BUDGET
//!   各 5s）——超时归 `ReportError::Io`；无预算的上报链路在半僵隧道下会永久挂起
//!   conn.rs 收尾（挂起比失败更糟——「失败只记日志不影响收尾」的前提是失败可达）。
//!
//! ## 端点（契约 v1.0 §3.6 / plan 矩阵 C-A、C-C）
//!
//! - `POST {base_url}/api/v1/sessions/{id}/relay-usage` 体
//!   `{"reporter":"host"|"guest","bytes":<int64>>0}` → `200 {"recorded":<bool>,"left":<int64>}`
//! - `GET {base_url}/api/v1/sessions/{id}/candidates` →
//!   `{"candidates":[{type,ip,port,priority}]}`（包络经 server/internal/httpapi/candidates.go
//!   `candidatesResponse` + internal/candidates/store.go JSON tag 实文核正，2026-09-26，非 Ruling）

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use aerofold_transport_relay::{ReportAck, ReportError, UsageReporter};

/// exchange 默认拨号预算（I-1）。通知语义预算：上报是通知面，超时=失败面（归 Io），
/// conn.rs 收尾点只记日志不影响连接收尾；取值覆盖隧道/内网基址正常 RTT，非调优参数。
const CONNECT_BUDGET: Duration = Duration::from_secs(5);
/// exchange 默认响应读取预算（I-1）：逐次 read 的上界——半僵对端的现实形态是单次
/// read 永久 Pending，须逐次限时而非全程限时；超时归 ReportError::Io。
const READ_BUDGET: Duration = Duration::from_secs(5);

#[cfg(test)]
mod tests;

/// ICE candidate（GET candidates 响应条目；C-C 字段逐字——`type` 为 Rust 关键字走 raw identifier）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub r#type: String,
    pub ip: String,
    pub port: u16,
    pub priority: i64,
}

/// 控制面 HTTP 客户端（C-C 字段逐字）。`base_url` 形如 `http://host[:port][/prefix]`
/// （隧道基址可带路径前缀）；`token` 为 Bearer 凭据，仅进 Authorization 头，禁入日志（G3）。
pub struct ReportClient {
    base_url: String,
    token: String,
}

impl ReportClient {
    pub fn new(base_url: impl Into<String>, token: impl Into<String>) -> Self {
        ReportClient {
            // 基址尾斜杠归一：拼路径时不产生 `//`（服务端路由对双斜杠不保证容忍）
            base_url: base_url.into().trim_end_matches('/').to_string(),
            token: token.into(),
        }
    }

    /// POST relay-usage（C-A 请求/响应体逐字）。`reporter` ∈ {"host","guest"} 由
    /// 调用方按 ticket.role 映射（服务端 400 执法 reporter==调用方会话角色，
    /// relayusage.go R1-B4）；`bytes` >0 为体域约束（服务端 400 `bytes must be positive`）。
    pub async fn post_relay_usage(
        &self,
        session_id: &str,
        reporter: &str,
        bytes: u64,
    ) -> Result<ReportAck, ReportError> {
        // C-A 体形状逐字（键序 reporter→bytes）：不用 json! 宏整体构体——serde_json 默认
        // Map=BTreeMap 会把键重排为 bytes→reporter，破坏测试①的逐字节断言；值级序列化
        // （to_string）保住转义安全，对象信封按契约序手工拼装。
        let body = format!(
            "{{\"reporter\":{},\"bytes\":{}}}",
            serde_json::to_string(reporter)
                .map_err(|e| ReportError::Protocol(format!("serialize reporter: {e}")))?,
            serde_json::to_string(&bytes)
                .map_err(|e| ReportError::Protocol(format!("serialize bytes: {e}")))?,
        );
        let path = format!("/api/v1/sessions/{session_id}/relay-usage");
        let resp = self
            .exchange("POST", &path, Some(&body), CONNECT_BUDGET, READ_BUDGET)
            .await?;
        let v: serde_json::Value = serde_json::from_slice(&resp)
            .map_err(|e| ReportError::Protocol(format!("relay-usage response not json: {e}")))?;
        // C-A 响应两键恒在（幂等重放同形 recorded=false——重放不是失败面）
        let recorded = v
            .get("recorded")
            .and_then(|x| x.as_bool())
            .ok_or_else(|| ReportError::Protocol("relay-usage response missing recorded".into()))?;
        let left = v
            .get("left")
            .and_then(|x| x.as_i64())
            .ok_or_else(|| ReportError::Protocol("relay-usage response missing left".into()))?;
        Ok(ReportAck { recorded, left })
    }

    /// GET candidates（契约 §3.6 在载；对端累计列表，全状态可拉）。
    pub async fn get_candidates(&self, session_id: &str) -> Result<Vec<Candidate>, ReportError> {
        let path = format!("/api/v1/sessions/{session_id}/candidates");
        let resp = self
            .exchange("GET", &path, None, CONNECT_BUDGET, READ_BUDGET)
            .await?;
        let v: serde_json::Value = serde_json::from_slice(&resp)
            .map_err(|e| ReportError::Protocol(format!("candidates response not json: {e}")))?;
        let arr = v
            .get("candidates")
            .and_then(|x| x.as_array())
            .ok_or_else(|| {
                ReportError::Protocol("candidates response missing candidates".into())
            })?;
        arr.iter()
            .map(|c| {
                // 键名经 server/internal/httpapi/candidates.go candidatesResponse +
                // internal/candidates/store.go JSON tag 实文核正（2026-09-26，非 Ruling）
                Ok(Candidate {
                    r#type: c
                        .get("type")
                        .and_then(|x| x.as_str())
                        .ok_or_else(|| ReportError::Protocol("candidate missing type".into()))?
                        .to_string(),
                    ip: c
                        .get("ip")
                        .and_then(|x| x.as_str())
                        .ok_or_else(|| ReportError::Protocol("candidate missing ip".into()))?
                        .to_string(),
                    port: c
                        .get("port")
                        .and_then(|x| x.as_u64())
                        .and_then(|x| u16::try_from(x).ok())
                        .ok_or_else(|| ReportError::Protocol("candidate bad port".into()))?,
                    priority: c.get("priority").and_then(|x| x.as_i64()).ok_or_else(|| {
                        ReportError::Protocol("candidate missing priority".into())
                    })?,
                })
            })
            .collect()
    }

    /// 单请求短连接交换：拨号 → 请求线形（见模块头注释）→ 收头收定长体。
    /// 返回响应体字节（2xx 已验、Content-Length 已验）。
    /// `connect_budget`/`read_budget`：拨号与逐次 read 的时间上界（I-1——半僵
    /// 隧道下无上界的 exchange 会永久 Pending 并挂死 conn.rs 收尾）。
    async fn exchange(
        &self,
        method: &str,
        path: &str,
        body: Option<&str>,
        connect_budget: Duration,
        read_budget: Duration,
    ) -> Result<Vec<u8>, ReportError> {
        // 基址解析：仅 http://（G1/契约明文边界，无 TLS 面）；authority 后余段为路径前缀
        // （隧道基址形态 http://host:port[/prefix]）
        let raw = self.base_url.as_str();
        let rest = raw
            .strip_prefix("http://")
            .ok_or_else(|| ReportError::Protocol(format!("base_url must be http://: {raw}")))?;
        let (authority, prefix) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, ""),
        };
        if authority.is_empty() {
            return Err(ReportError::Protocol("base_url missing host".into()));
        }
        // 无端口补默认 80（TcpStream::connect 吃 host:port 文本形态，解析交给系统栈）
        let dial = if authority.contains(':') {
            authority.to_string()
        } else {
            format!("{authority}:80")
        };
        // 拨号限时（I-1）：超时归 ReportError::Io（裁定映射——通知语义失败面，
        // 与 TCP 失败同型，conn.rs 收尾点只记日志不影响收尾）
        let mut stream = match tokio::time::timeout(connect_budget, TcpStream::connect(&dial)).await
        {
            Ok(inner) => inner.map_err(ReportError::Io)?,
            Err(_) => {
                return Err(ReportError::Io(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "connect budget exceeded",
                )));
            }
        };

        // 请求线形（头序固定 = brief/测试①逐字）：GET 只有三头，POST 追加体两件
        let mut req = format!("{method} {prefix}{path} HTTP/1.1\r\nHost: {authority}\r\n");
        if body.is_some() {
            req.push_str("Content-Type: application/json\r\n");
        }
        req.push_str(&format!("Authorization: Bearer {}\r\n", self.token));
        if let Some(b) = body {
            req.push_str(&format!("Content-Length: {}\r\n", b.len()));
        }
        req.push_str("Connection: close\r\n\r\n");
        stream
            .write_all(req.as_bytes())
            .await
            .map_err(ReportError::Io)?;
        if let Some(b) = body {
            stream
                .write_all(b.as_bytes())
                .await
                .map_err(ReportError::Io)?;
        }

        // 收头：读到 \r\n\r\n 终止符（短连接单响应，无管线歧义）
        let mut buf: Vec<u8> = Vec::with_capacity(1024);
        let mut tmp = [0u8; 4096];
        let head_end = loop {
            if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break p + 4;
            }
            let n = read_with_budget(&mut stream, &mut tmp, read_budget)
                .await
                .map_err(ReportError::Io)?;
            if n == 0 {
                return Err(ReportError::Protocol(
                    "connection closed before response head".into(),
                ));
            }
            buf.extend_from_slice(&tmp[..n]);
        };
        let head = std::str::from_utf8(&buf[..head_end])
            .map_err(|_| ReportError::Protocol("response head not utf8".into()))?;
        let mut lines = head.split("\r\n");
        let status_line = lines.next().unwrap_or("");
        // 仅 HTTP/1.1（契约边界；HTTP/1.0 无定长体保证语义）
        let mut parts = status_line.splitn(3, ' ');
        if parts.next() != Some("HTTP/1.1") {
            return Err(ReportError::Protocol(format!(
                "unsupported status line: {status_line}"
            )));
        }
        let code: u16 = parts
            .next()
            .unwrap_or("")
            .parse()
            .map_err(|_| ReportError::Protocol(format!("bad status code: {status_line}")))?;
        // 1xx informational（无定长体语义）与 3xx（重定向）显式不支持——单请求短连接不追跳
        if (100..200).contains(&code) {
            return Err(ReportError::Protocol(format!(
                "{code} informational unsupported"
            )));
        }
        if (300..400).contains(&code) {
            return Err(ReportError::Protocol(format!(
                "redirect unsupported ({code})"
            )));
        }
        if !(200..300).contains(&code) {
            return Err(ReportError::Http(code));
        }

        // 头遍历（名小写归一）：chunked 显式拒（契约 C-C 逐字文案）；Content-Length 必备
        let mut chunked = false;
        let mut content_length: Option<usize> = None;
        for line in lines {
            if line.is_empty() {
                continue;
            }
            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim();
            if name == "transfer-encoding" && value.eq_ignore_ascii_case("chunked") {
                chunked = true;
            }
            if name == "content-length" {
                content_length = value.parse::<usize>().ok();
            }
        }
        if chunked {
            return Err(ReportError::Protocol("chunked unsupported".into()));
        }
        let len =
            content_length.ok_or_else(|| ReportError::Protocol("missing content-length".into()))?;

        // 定长体：头部终止时可能已带入部分体字节，补读至满即止（不等 EOF）
        let mut resp_body = buf[head_end..].to_vec();
        while resp_body.len() < len {
            let n = read_with_budget(&mut stream, &mut tmp, read_budget)
                .await
                .map_err(ReportError::Io)?;
            if n == 0 {
                return Err(ReportError::Protocol("connection closed mid-body".into()));
            }
            resp_body.extend_from_slice(&tmp[..n]);
        }
        resp_body.truncate(len);
        Ok(resp_body)
    }
}

impl UsageReporter for ReportClient {
    fn report(
        &self,
        session_id: &str,
        reporter: &str,
        bytes: u64,
    ) -> Result<ReportAck, ReportError> {
        // C-B 桥接逐字（同步签名 → async 实现）：block_in_place + Handle::block_on。
        // 无 runtime 上下文 → ReportError::Io（try_current 非 panic 探测）。
        // 语境边界：block_in_place 仅多线程 RT 合法（current_thread panic——tokio 语义，
        // 非本实现裁剪面）；收尾调用点 conn.rs 的 Err 分支只记日志不影响连接收尾。
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => tokio::task::block_in_place(|| {
                handle.block_on(self.post_relay_usage(session_id, reporter, bytes))
            }),
            Err(_) => Err(ReportError::Io(std::io::Error::other(
                "no tokio runtime context for relay-usage report",
            ))),
        }
    }
}

/// 定预算单次 read（I-1）：超时折叠为 TimedOut io 错误——超时归 ReportError::Io
/// 的统一收口（exchange 两处 read 循环共用，避免超时映射面分叉）。
async fn read_with_budget(
    stream: &mut TcpStream,
    buf: &mut [u8],
    read_budget: Duration,
) -> std::io::Result<usize> {
    match tokio::time::timeout(read_budget, stream.read(buf)).await {
        Ok(n) => n,
        Err(_) => Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "read budget exceeded",
        )),
    }
}
