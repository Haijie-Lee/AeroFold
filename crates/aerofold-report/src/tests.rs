//! aerofold-report 单元测试（brief 步骤 3 ①-③ + 补充两件）。
//!
//! mini server 用 `std::net::TcpListener` + `std::thread`（brief 规定：同步实现，
//! 与被测 async 无关）；被测客户端跑在 tokio RT 内。
//!
//! - ① POST relay-usage 请求行/头/体逐字 == C-A，`recorded:true` 解析
//! - ② chunked 响应 → `ReportError::Protocol`
//! - ③ `UsageReporter for ReportClient` 同步桥接（block_in_place+block_on）在多线程 RT 跑通
//!     （block_in_place 仅多线程 RT 合法——current_thread 会 panic，非契约支持面）
//! - ③b 无 tokio RT 上下文 → `ReportError::Io`（C-B 桥接契约）
//! - ⑤ GET candidates 包络解析（包络经 server handler 实文核正）

use std::io::{Read as _, Write as _};
use std::sync::Arc;
use std::time::Duration;

use crate::ReportClient;
use aerofold_transport_relay::{ReportAck, ReportError, UsageReporter};

/// 假 sid（形态合规 32hex、非真值；jwt.rs 测试同款惯例）。
const SID: &str = "0123456789abcdef0123456789abcdef";
/// 测试等待上界：防 mini server 意外挂死拖垮套件。
const TIMEOUT: Duration = Duration::from_secs(5);

/// mini HTTP server：收一个完整定长请求（头部终止 + Content-Length 体）→ 回固定字节
/// → 把捕获的请求原样交还测试断言。返回 (base_url, port, 请求捕获句柄)。
fn spawn_mini_server(response: Vec<u8>) -> (String, u16, std::thread::JoinHandle<Vec<u8>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind ephemeral");
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().expect("accept one request");
        let mut buf = Vec::new();
        let mut tmp = [0u8; 2048];
        loop {
            if let Some(head_end) = buf
                .windows(4)
                .position(|w| w == b"\r\n\r\n")
                .map(|p| p + 4)
            {
                // 测试面只吃自家客户端的请求：Content-Length 头形态固定（首字母大写 + 单空格）
                let cl = buf[..head_end]
                    .split(|&b| b == b'\n')
                    .filter_map(|line| {
                        let s = std::str::from_utf8(line).ok()?.trim();
                        s.strip_prefix("Content-Length: ")?.parse::<usize>().ok()
                    })
                    .next();
                if match cl {
                    // 定长体收满即完整
                    Some(n) if buf.len() >= head_end + n => true,
                    // 无 Content-Length = 无体请求（本 crate 客户端 GET 形态）：
                    // 头部完整即请求完整——否则读循环等 EOF 与等响应的客户端互等死锁
                    // （实证：缺此分支时 GET 用例 server 线程卡死，测试进程无法退出）
                    None => true,
                    _ => false,
                } {
                    break;
                }
            }
            let n = sock.read(&mut tmp).expect("read request");
            assert!(n > 0, "client closed before request complete");
            // 读后必须累积进 buf：否则头检查永不通过（实证：缺此行时 server 丢弃已读
            // 字节等完整请求，与等响应的客户端互等——③ 的同步桥接阻塞 poll 内，
            // timeout 无法触发，测试进程挂死）
            buf.extend_from_slice(&tmp[..n]);
        }
        sock.write_all(&response).expect("write response");
        sock.flush().expect("flush response");
        buf
    });
    (format!("http://127.0.0.1:{port}"), port, handle)
}

/// 组装定长 200 响应字节（Content-Length 与体严格一致）。
fn ok_response(body: &[u8]) -> Vec<u8> {
    let mut resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )
    .into_bytes();
    resp.extend_from_slice(body);
    resp
}

/// ①：请求线形/头/体逐字 == C-A（含头序），`recorded:true` 解析为 ReportAck。
#[tokio::test]
async fn post_relay_usage_wire_shape_matches_contract_ca_verbatim() {
    let resp_body = br#"{"recorded":true,"left":1048576}"#;
    let (base, port, handle) = spawn_mini_server(ok_response(resp_body));
    let client = ReportClient::new(&base, "test-token-ca");

    let ack = tokio::time::timeout(
        TIMEOUT,
        client.post_relay_usage(SID, "host", 4096),
    )
    .await
    .expect("post resolves in time")
    .expect("ack parsed");
    assert_eq!(
        ack,
        ReportAck {
            recorded: true,
            left: 1_048_576,
        }
    );

    // 逐字断言：C-A 体形状 + brief 请求线形头序（Host→Content-Type→Authorization→
    // Content-Length→Connection）；token 与体域全程零脱敏例外（测试假值）
    let sent = String::from_utf8(handle.join().expect("server thread")).expect("utf8");
    let expected = format!(
        "POST /api/v1/sessions/{SID}/relay-usage HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Content-Type: application/json\r\n\
         Authorization: Bearer test-token-ca\r\n\
         Content-Length: 32\r\n\
         Connection: close\r\n\
         \r\n\
         {{\"reporter\":\"host\",\"bytes\":4096}}"
    );
    assert_eq!(sent, expected, "线上字节必须逐字等于 C-A/brief 形状");
}

/// ②：`Transfer-Encoding: chunked` 响应 → `ReportError::Protocol`（C-C 显式失败面）。
#[tokio::test]
async fn chunked_response_is_protocol_error() {
    let response = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n10\r\n{\"a\":1}\r\n0\r\n\r\n";
    let (base, _port, handle) = spawn_mini_server(response.to_vec());
    let client = ReportClient::new(base, "tok");

    let err = tokio::time::timeout(TIMEOUT, client.post_relay_usage(SID, "host", 8))
        .await
        .expect("resolves in time")
        .err()
        .expect("chunked must fail");
    match err {
        // 契约 C-C 逐字错误文案
        ReportError::Protocol(m) => assert!(m.contains("chunked"), "unexpected message: {m}"),
        other => panic!("expected Protocol, got {other:?}"),
    }
    let _ = handle.join().expect("server thread");
}

/// ③：同步桥接在有 tokio RT 时跑通（多线程 RT——block_in_place 的合法语境），
/// `recorded:false`（幂等重放形态）同形解析。
#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn usage_reporter_sync_bridge_roundtrip_on_multi_thread_rt() {
    let resp_body = br#"{"recorded":false,"left":7}"#;
    let (base, _port, handle) = spawn_mini_server(ok_response(resp_body));
    let reporter: Arc<dyn UsageReporter> = Arc::new(ReportClient::new(base, "tok"));

    // 同步签名直调（async 测试体内）——桥接内部 block_in_place + block_on
    let ack = tokio::time::timeout(TIMEOUT, async {
        reporter.report(SID, "guest", 512)
    })
    .await
    .expect("resolves in time")
    .expect("bridge roundtrip");
    assert_eq!(
        ack,
        ReportAck {
            recorded: false,
            left: 7,
        }
    );
    let _ = handle.join().expect("server thread");
}

/// ③b：无 tokio RT 上下文（普通 #[test] 线程）→ `ReportError::Io`（C-B 桥接契约逐字）。
#[test]
fn usage_reporter_without_runtime_returns_io() {
    let reporter = ReportClient::new("http://127.0.0.1:1", "tok");
    let err = reporter
        .report(SID, "host", 1)
        .err()
        .expect("must fail without runtime");
    assert!(matches!(err, ReportError::Io(_)), "unexpected: {err:?}");
}

/// ⑤：GET candidates 包络解析（`{"candidates":[{type,ip,port,priority}]}`；
/// 键名与 server/internal/httpapi/candidates.go + internal/candidates/store.go 一致）。
#[tokio::test]
async fn get_candidates_parses_server_envelope() {
    let resp_body = br#"{"candidates":[{"type":"srflx","ip":"203.0.113.7","port":51000,"priority":1694498815},{"type":"lan","ip":"192.168.1.10","port":51002,"priority":100}]}"#;
    let (base, port, handle) = spawn_mini_server(ok_response(resp_body));
    let client = ReportClient::new(&base, "tok");

    let cands = tokio::time::timeout(TIMEOUT, client.get_candidates(SID))
        .await
        .expect("get resolves in time")
        .expect("candidates parsed");
    assert_eq!(cands.len(), 2);
    assert_eq!(
        cands[0],
        crate::Candidate {
            r#type: "srflx".into(),
            ip: "203.0.113.7".into(),
            port: 51000,
            priority: 1_694_498_815,
        }
    );
    assert_eq!(
        cands[1],
        crate::Candidate {
            r#type: "lan".into(),
            ip: "192.168.1.10".into(),
            port: 51002,
            priority: 100,
        }
    );
    // GET 线形抽查：请求行 + Authorization 在、无 Content-Length/体
    let sent = String::from_utf8(handle.join().expect("server thread")).expect("utf8");
    assert!(
        sent.starts_with(&format!("GET /api/v1/sessions/{SID}/candidates HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n")),
        "unexpected request head: {sent}"
    );
    assert!(sent.contains("Authorization: Bearer tok\r\n"));
    assert!(!sent.contains("Content-Length:"));
}
