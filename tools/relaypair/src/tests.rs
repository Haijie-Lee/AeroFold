//! T3 具名用例（brief 步骤 3 ①-③；表驱动）。全部走 crate 内 `run`/`build_reporter`
//! 真实入口（bin crate 面不可被 integration test 导入，故为单元测试形态）。
//! 多线程 RT flavor = 生产 `#[tokio::main]` 同形（T4 硬约束：block_in_place 桥接合法性域）。

use std::time::Duration;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use clap::Parser as _;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::fake_pair_relay::FakePairRelay;
use crate::{build_reporter, json_line, run, Args};

/// 测试占位 sid（与 transport-relay tests.rs 同款非敏感假票域；G3 真值零出现）
const SID: &str = "0123456789abcdef0123456789abcdef";
/// 测试③小流量（远低于首灌 2MiB——credit 域不参与判据）
const N_BYTES: u64 = 4096;
/// 单用例整体上界（哑管回环亚秒完成；超界即失败不悬挂）
const CASE_BUDGET: Duration = Duration::from_secs(60);

/// 与 transport-relay tests 同构的最小 JWT（客户端/哑管都不验签——R1-RA13 口径）
fn fake_ticket(role: &str) -> String {
    let payload = format!(
        r#"{{"v":1,"sid":"{SID}","role":"{role}","fp":"fp","iat":1,"exp":9999999999,"jti":"j","max_attach":16}}"#
    );
    format!(
        "{}.{}.sig",
        URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#),
        URL_SAFE_NO_PAD.encode(payload)
    )
}

/// 全必填 argv 骨架（按名剔除旗标构造缺失形态）。
fn base_argv(pairs: &[(&str, &str)]) -> Vec<String> {
    let mut argv = vec!["relaypair".to_string()];
    for (k, v) in pairs {
        argv.push(k.to_string());
        argv.push(v.to_string());
    }
    argv
}

/// 测试①：必填参数缺失 → clap 退出码 2 + stderr 含缺失旗标名（表驱动具名用例）。
#[test]
fn missing_required_flag_is_clap_exit_2_with_flag_name() {
    let full = vec![
        ("--url", "ws://127.0.0.1:1/"),
        ("--session", "deadbeef00"),
        ("--host-ticket", "h.t.s"),
        ("--guest-ticket", "g.t.s"),
        ("--bytes", "64"),
    ];
    // 具名用例：逐旗标缺失（brief ①「如无 --session」的全必填域展开）
    let cases = vec![
        ("missing_session", "--session"),
        ("missing_url", "--url"),
        ("missing_host_ticket", "--host-ticket"),
        ("missing_guest_ticket", "--guest-ticket"),
        ("missing_bytes", "--bytes"),
    ];
    for (name, flag) in cases {
        let argv: Vec<String> = base_argv(
            &full.iter()
                .filter(|(k, _)| *k != flag)
                .cloned()
                .collect::<Vec<_>>(),
        );
        let err = Args::try_parse_from(&argv).expect_err(name);
        assert_eq!(err.exit_code(), 2, "{name}: clap 必填缺失应退出码 2");
        assert!(err.use_stderr(), "{name}: 用法错应走 stderr");
        assert!(
            err.render().to_string().contains(flag),
            "{name}: stderr 须含缺失旗标名 {flag}"
        );
    }
}

/// 测试②：`--url` 指向未监听端口 → 拨号失败、退出码 1、stderr 含该 URL。
/// 票用合法形态（假票不验签域）——失败必须真落在 TCP 拨号面而非票形先验。
#[tokio::test(flavor = "multi_thread")]
async fn dial_failure_exits_1_and_stderr_carries_url() {
    let url = "ws://127.0.0.1:1/"; // 端口 1 回环无监听（brief ② 逐字）
    let argv = base_argv(&[
        ("--url", url),
        ("--session", "deadbeef00"),
        ("--host-ticket", &fake_ticket("host")),
        ("--guest-ticket", &fake_ticket("guest")),
        ("--bytes", "64"),
    ]);
    let args = Args::try_parse_from(&argv).expect("valid argv");
    let res = tokio::time::timeout(CASE_BUDGET, run(&args))
        .await
        .expect("run bounded");
    assert_eq!(res.code, 1, "拨号失败应退出码 1");
    assert!(!res.outcome.host_attach, "host 腿未 attach");
    assert!(!res.outcome.guest_attach, "guest 腿未 attach");
    let line = res.err_line.expect("stderr 行在场");
    assert!(line.contains(url), "stderr 须含该 URL：{line}");
}

/// 测试③：--report-url 缺席 → UsageReporter=None 路径，本地成功配对全链走完，
/// 末行 JSON 完整（六字段齐+值正确）、退出码 0。
#[tokio::test(flavor = "multi_thread")]
async fn report_url_absent_full_pair_json_complete_exit_0() {
    let relay = FakePairRelay::start().await;
    let url = relay.url();
    // 装配面断言（C-D 装配语义的纯函数面；HTTP 面归 T9 真链验收）：
    // report-url 缺席 → None；成对在场 → Some
    let argv = base_argv(&[
        ("--url", &url),
        ("--session", "deadbeef00"),
        ("--host-ticket", &fake_ticket("host")),
        ("--guest-ticket", &fake_ticket("guest")),
        ("--bytes", &N_BYTES.to_string()),
    ]);
    let args = Args::try_parse_from(&argv).expect("valid argv");
    assert!(build_reporter(&args).is_none(), "缺席时必须 None 路径");
    let argv_reported = base_argv(&[
        ("--url", &url),
        ("--session", "deadbeef00"),
        ("--host-ticket", &fake_ticket("host")),
        ("--guest-ticket", &fake_ticket("guest")),
        ("--bytes", &N_BYTES.to_string()),
        ("--report-url", "http://127.0.0.1:1/api/v1"),
        ("--token", "fake-jwt"),
    ]);
    let args_reported = Args::try_parse_from(&argv_reported).expect("valid argv");
    assert!(build_reporter(&args_reported).is_some(), "成对在场必须装配 Some");

    let res = tokio::time::timeout(CASE_BUDGET, run(&args))
        .await
        .expect("run bounded");
    assert_eq!(res.code, 0, "成功配对应退出码 0；err={:?}", res.err_line);
    let out = &res.outcome;
    assert!(out.host_attach, "host attach 判据");
    assert!(out.guest_attach, "guest attach 判据");
    assert_eq!(out.bytes, N_BYTES, "成功判据=字节恰等");
    assert_eq!(out.close_code, "1000", "双腿 graceful close 记 1000");

    // 末行 JSON 完整性：六字段齐 + 值逐项对（emit 与测试共用 json_line 单源）
    let line = json_line(out, &args.session);
    let v: serde_json::Value = serde_json::from_str(&line).expect("JSON 可解析");
    for key in [
        "scenario",
        "host_attach",
        "guest_attach",
        "bytes",
        "close_code",
        "session",
    ] {
        assert!(v.get(key).is_some(), "JSON 缺字段 {key}：{line}");
    }
    assert_eq!(v["scenario"], "relay-pair");
    assert_eq!(v["host_attach"], true);
    assert_eq!(v["guest_attach"], true);
    assert_eq!(v["bytes"], N_BYTES);
    assert_eq!(v["close_code"], "1000");
    // %.8s：10 字符 fixture 只出前 8 字符（G3 口径的可观察证据）
    assert_eq!(v["session"], "deadbeef", "session=%.8s 口径");
}

/// 最小 HTTP 记录哑端（测试④ C-A 上报落点）：accept 单连接 → 收齐头+体（Content-Length
/// 定长，防未读体数据触发 RST 抢在响应前）→ 回 C-A 形 JSON → 返回请求行（URL 观察面）。
async fn record_one_request(listener: TcpListener) -> String {
    let (mut sock, _) = listener.accept().await.expect("report conn accepted");
    let mut buf: Vec<u8> = Vec::new();
    let mut tmp = [0u8; 2048];
    let head_end = loop {
        let n = sock.read(&mut tmp).await.expect("read request head");
        assert!(n > 0, "client closed before request head complete");
        buf.extend_from_slice(&tmp[..n]);
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break p + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let content_length: usize = head
        .lines()
        .find_map(|l| {
            l.to_ascii_lowercase()
                .strip_prefix("content-length:")
                .map(|v| v.trim().parse().expect("content-length numeric"))
        })
        .expect("content-length header present");
    while buf.len() < head_end + content_length {
        let n = sock.read(&mut tmp).await.expect("read request body");
        assert!(n > 0, "client closed before request body complete");
        buf.extend_from_slice(&tmp[..n]);
    }
    let req_line = head.lines().next().expect("request line").to_string();
    // C-A 响应两键形态（recorded bool + left i64，lib.rs 解析面逐字）
    let body = br#"{"recorded":true,"left":0}"#;
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = sock.write_all(resp.as_bytes()).await;
    let _ = sock.write_all(body).await;
    let _ = sock.shutdown().await;
    req_line
}

/// 测试④（D-26）：--rest-session 在场 → host 腿上报 URL 含 REST 会话 id（C-A id 空间）
/// 且不含票据 sid（relay 独立 id 空间不得进上报路径——真链 404 根因）。全链真配对 +
/// poll_shutdown 同步上报点 → run 返回即请求已离站。
#[tokio::test(flavor = "multi_thread")]
async fn rest_session_present_pins_report_url_to_rest_id() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind loopback");
    let report_port = listener.local_addr().expect("local addr").port();
    let recorder = tokio::spawn(record_one_request(listener));

    let relay = FakePairRelay::start().await;
    let url = relay.url();
    // 合成 REST id（非真值；G3 线内 fixture 域）——含 sess- 形态前缀以贴生产 id 空间
    let rest_id = "sess-fixture00";
    let argv = base_argv(&[
        ("--url", &url),
        ("--session", "deadbeef00"),
        ("--host-ticket", &fake_ticket("host")),
        ("--guest-ticket", &fake_ticket("guest")),
        ("--bytes", &N_BYTES.to_string()),
        ("--report-url", &format!("http://127.0.0.1:{report_port}/api/v1")),
        ("--token", "fake-jwt"),
        ("--rest-session", rest_id),
    ]);
    let args = Args::try_parse_from(&argv).expect("valid argv");

    let res = tokio::time::timeout(CASE_BUDGET, run(&args))
        .await
        .expect("run bounded");
    assert_eq!(res.code, 0, "成功配对应退出码 0；err={:?}", res.err_line);

    let req_line = tokio::time::timeout(CASE_BUDGET, recorder)
        .await
        .expect("recorder bounded")
        .expect("recorder join");
    let want = format!("/api/v1/sessions/{rest_id}/relay-usage");
    assert!(req_line.contains(&want), "上报 URL 须含 REST id {want}：{req_line}");
    assert!(
        !req_line.contains(SID),
        "票据 sid（relay id 空间）不得进入上报路径：{req_line}"
    );
}
