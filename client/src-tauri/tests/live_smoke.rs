//! T10 真链冒烟（plan §5-T10 步骤 3，C-12 公网入口）：
//! register → presence 保持 60s → 假 sid 404 语义，全程**直调内核**（F-1：不经
//! tauri 壳——壳的 dir 解析/事件广播与本判据无关）。
//!
//! 门控 = 运行时 env 检查（AEROFOLD_LIVE），**禁 cfg(env)**——cargo 编译缓存会吞
//! env 变化致假跳过/假包含；未设 env 时打印 skipped 并 PASS（假跳过而非假包含）。
//! 判据三连：
//!   ① register 全链成（C-1 register→challenge→sign→token 落 identity.json）；
//!   ② presence 60s 保持：无 1001 型 close（表现为 online 后的 offline 拍）且无
//!      4401 型 fatal（表现为循环任务终止）且 online=true；
//!   ③ 假 sid `00000000-…` 查询回 404 SESSION_NOT_FOUND（Bearer 鉴权通过 + 契约
//!      错误码形态正确——KI-018 干扰面由 rustls TLS1.3 承担，C-12/R-5）。
//! 脱敏（GC1/G4/G6）：设备 id/sid 输出一律 %.8s 截断形态（trunc8）；token/signature
//! 全程不打印。
//! 执行：`AEROFOLD_LIVE=1 [AEROFOLD_IDENTITY_DIR=<dir>] $CARGO test --test live_smoke -- --nocapture`
//! R-5：rustls 握手/连接重置形态的 TLS 失败 = 如实 panic 输出，禁伪造通过。
//!
//! U-C-03 T6（plan C-7）追加 `relay_handshake_loopback`：relay 握手级双设备自环
//! 剧本（pair→pending→accept→relay-offer→connect_with_params），同一 AEROFOLD_LIVE
//! gate；失败形态 = 如实 panic 留痕（本机 KI-018b 预期 BLOCKED-ENV，GC10 处置档）。

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aerofold_transport::ConnectOpts;
use aerofold_transport_relay::{connect_with_params, Params};
use aerofold_ui_lib::commands::{register_device_core, session_get_core};
use aerofold_ui_lib::presence::{EventSink, PresenceCore, PresenceInfo, HEARTBEAT_PROD};
use aerofold_ui_lib::rest::{http_client, RestClient};
use serde::Deserialize;

/// C-12 公网入口（唯一真链判据地址）。
const SERVER: &str = "https://203-0-113-10.sslip.io";

const FAKE_SID: &str = "00000000-0000-0000-0000-000000000000";
/// presence 保持窗（plan 步骤 3 逐字 60s）。
const HOLD: Duration = Duration::from_secs(60);

/// GC1 脱敏：%.8s 截断形态。
fn trunc8(s: &str) -> String {
    s.chars().take(8).collect()
}

struct CollectSink(Arc<Mutex<Vec<PresenceInfo>>>);

impl EventSink for CollectSink {
    fn emit_status(&self, p: PresenceInfo) {
        self.0.lock().unwrap().push(p);
    }
}

async fn wait_for(cond: impl Fn() -> bool, max: Duration) -> bool {
    let deadline = Instant::now() + max;
    while Instant::now() < deadline {
        if cond() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    cond()
}

#[tokio::test]
async fn live_smoke_public_entry() {
    // 运行时门控（plan 逐字形态）：本地/CI 默认无此 env → 打印 skipped 即 PASS
    if std::env::var("AEROFOLD_LIVE").is_err() {
        eprintln!("skipped: set AEROFOLD_LIVE=1");
        return;
    }

    // 身份目录：AEROFOLD_IDENTITY_DIR 注入优先（人工复跑可指定）；否则临时唯一子目录
    let (dir, owns_dir) = match std::env::var("AEROFOLD_IDENTITY_DIR") {
        Ok(d) if !d.is_empty() => (PathBuf::from(d), false),
        _ => {
            let d = std::env::temp_dir().join(format!(
                "aerofold-live-{}",
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&d).unwrap();
            (d, true)
        }
    };
    eprintln!("[live-smoke] server={SERVER}");

    let client = http_client().unwrap();

    // ① 注册链：generate→register→challenge→sign→token（C-1 全链，Rust 内核）
    let info = register_device_core(&client, &dir, SERVER)
        .await
        .unwrap_or_else(|e| panic!("① register 链失败: {e:?}"));
    eprintln!(
        "[live-smoke] ① register device_id={} created={}",
        trunc8(&info.device_id),
        info.created
    );

    // ② presence 保持 60s：在线且无断连
    let sink: Arc<Mutex<Vec<PresenceInfo>>> = Arc::new(Mutex::new(Vec::new()));
    let core = PresenceCore::new(Arc::new(CollectSink(sink.clone())), HEARTBEAT_PROD);
    let (dir_t, server_t, client_t) = (dir.clone(), SERVER.to_string(), client.clone());
    let ws_task = tokio::spawn(async move { core.run(&client_t, &dir_t, &server_t).await });

    assert!(
        wait_for(
            || sink.lock().unwrap().last().is_some_and(|p| p.online),
            Duration::from_secs(30)
        )
        .await,
        "② 30s 内未观测到 online（TLS/挑战/WS 握手任一环失败）: {:?}",
        sink.lock().unwrap()
    );
    eprintln!("[live-smoke] ② presence online=true");

    // 保持窗巡检：fatal 终了 = 4401 型；offline 拍 = 1001/断连重连型——两者都判失败
    let started = Instant::now();
    while started.elapsed() < HOLD {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if ws_task.is_finished() {
            let res = ws_task.await;
            panic!("② presence 循环在保持窗内终止（fatal close，如 4401）: {res:?}");
        }
        let offline_after_online = sink
            .lock()
            .unwrap()
            .iter()
            .skip(1) // 首拍为基线 offline
            .any(|p| !p.online);
        assert!(
            !offline_after_online,
            "② 保持窗内出现 offline 拍（断连重连，如 1001 close）: {:?}",
            sink.lock().unwrap()
        );
    }
    eprintln!("[live-smoke] ② presence held 60s，无 1001/4401 close");

    // ③ 假 sid → 404 SESSION_NOT_FOUND：Bearer 鉴权通过 + 契约错误码形态正确
    let err = session_get_core(&client, &dir, SERVER, FAKE_SID)
        .await
        .expect_err("③ 假 sid 必须返回错误");
    eprintln!(
        "[live-smoke] ③ session_get fake_sid={} → code={}",
        trunc8(FAKE_SID),
        err.code
    );
    assert_eq!(
        err.code, "SESSION_NOT_FOUND",
        "③ want 404 SESSION_NOT_FOUND（got {err:?}）"
    );

    eprintln!("[live-smoke] PASS");
    if owns_dir {
        std::fs::remove_dir_all(&dir).ok();
    }
}

// ---- U-C-03 T6（plan C-7）：relay 握手级双设备自环剧本 ----

#[derive(Deserialize)]
struct KeyCreated {
    plaintext: String,
}

#[derive(Deserialize, Debug)]
struct PairPrepareResp {
    online: bool,
    need_confirm: bool,
}

#[derive(Deserialize, Debug)]
struct PairCreated {
    session_id: String,
    state: String,
}

/// relay-offer 载荷（server relayoffer OfferPayload 八字段之子；未知字段 serde 忽略，
/// ticket/relay_urls 为 connect 的直接输入，G4：ticket 不落任何日志）。
#[derive(Deserialize)]
struct RelayOffer {
    sid: String,
    role: String,
    ticket: String,
    relay_urls: Vec<String>,
}

/// 自环专用临时身份目录（与既有 live_smoke 目录命名同族，tag 区分双设备）。
fn loopback_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "aerofold-live-loop-{tag}-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// 单设备引导（剧本 ①/② 同形）：独立 temp identity dir 注册链 + PresenceCore 在线。
/// 返回 (dir, device_id, token)——token 取自 identity.json（register 落盘的换票面），
/// 与生产 rest.ts「Tauri 形态全链同 token 源」同语义。
async fn boot_device(tag: &str, client: &reqwest::Client) -> (PathBuf, String, String) {
    let dir = loopback_dir(tag);
    let info = register_device_core(client, &dir, SERVER)
        .await
        .unwrap_or_else(|e| panic!("register[{tag}] 失败: {e:?}"));
    let sink: Arc<Mutex<Vec<PresenceInfo>>> = Arc::new(Mutex::new(Vec::new()));
    let core = PresenceCore::new(Arc::new(CollectSink(sink.clone())), HEARTBEAT_PROD);
    let (dir_t, client_t, server_t) = (dir.clone(), client.clone(), SERVER.to_string());
    tokio::spawn(async move { core.run(&client_t, &dir_t, &server_t).await });
    assert!(
        wait_for(
            || sink.lock().unwrap().last().is_some_and(|p| p.online),
            Duration::from_secs(30)
        )
        .await,
        "presence[{tag}] 30s 内未观测到 online: {:?}",
        sink.lock().unwrap()
    );
    eprintln!(
        "[live-loop] {tag} online device_id={}",
        trunc8(&info.device_id)
    );
    let token = aerofold_ui_lib::identity::load_or_none(&dir)
        .unwrap()
        .expect("register 已落盘身份必须在档")
        .token;
    (dir, info.device_id, token)
}

/// 剧本（任务指令七步之 ①-⑥ 在测内落地，⑦ = 本机实跑留痕）：
/// ① 主设备（发送端角色）独立 temp dir 注册+在线；② 第二设备（接收端角色）另一
/// temp dir 注册+在线（同 server）；③ 接收端 temp 密钥（POST /api/v1/receive/keys
/// ——端点表逐字路径，keys.go createKeysHandler：temp 缺省 ttl 600，plaintext 仅此
/// 一次回显）；④ pairPrepare（预检在线）→ pair（temp+在线 → pending；withIdempotency
/// 强制 Idempotency-Key 头，缺头 400——RestClient 无头注入面故手卷 reqwest）→
/// 接收端 REST acceptSession（receiver 专属，实文不解码 body）→ accepted；
/// ⑤ 双方 GET relay-offer（role 裁剪票：relayoffer RoleMapping sender=host /
/// receiver=guest，确定性派生双方 sid 同源）；⑥ connect_with_params
/// （ConnectOpts{url, ticket, hint_mbps:None, resolve:None} + Params::default()）
/// relay 握手级连接。不跑 run_send 全环（无真接收端引擎，全环属 U-R-04 e2e）。
/// 断言策略：连上=PASS；失败=输出完整错误链后 panic 仍红——留痕归编排者收，
/// 测试不吞错（本机 KI-018b 预期 rustls ClientHello 过滤形态，GC10 处置档非 skip）。
/// 执行：`AEROFOLD_LIVE=1 $CARGO test --test live_smoke relay_handshake_loopback -- --nocapture`
#[tokio::test]
async fn relay_handshake_loopback() {
    // 运行时门控（与既有 live_smoke 同形态；禁 cfg(env)——编译缓存吞 env 变化致假跳过）
    if std::env::var("AEROFOLD_LIVE").is_err() {
        eprintln!("skipped: set AEROFOLD_LIVE=1");
        return;
    }
    eprintln!("[live-loop] server={SERVER}");
    let client = http_client().unwrap();
    let rest = RestClient::new(client.clone(), SERVER);

    // ① 主设备（发送端角色）
    let (s_dir, s_dev, s_token) = boot_device("sender", &client).await;
    eprintln!("[live-loop] ① sender ready device_id={}", trunc8(&s_dev));
    // ② 第二设备（接收端角色，同 server）
    let (r_dir, r_dev, r_token) = boot_device("receiver", &client).await;
    eprintln!("[live-loop] ② receiver ready device_id={}", trunc8(&r_dev));

    // ③ 接收端临时密钥（temp 缺省 ttl 600s；plaintext 仅此一次回显——G4 只出
    //    服务端同款 4 字符 prefix，全值不落日志）
    let key: KeyCreated = rest
        .post_json(
            "/api/v1/receive/keys",
            &serde_json::json!({ "type": "temp" }),
            Some(&r_token),
        )
        .await
        .unwrap_or_else(|e| panic!("③ 创建接收密钥失败: {e}"));
    eprintln!(
        "[live-loop] ③ receive key prefix={} (temp)",
        key.plaintext.chars().take(4).collect::<String>()
    );

    // ④ pairPrepare 预检（接收端在线）→ pair → 接收端 acceptSession → accepted
    let prep: PairPrepareResp = rest
        .post_json(
            "/api/v1/pair/prepare",
            &serde_json::json!({ "key": key.plaintext }),
            Some(&s_token),
        )
        .await
        .unwrap_or_else(|e| panic!("④ pairPrepare 失败: {e}"));
    assert!(
        prep.online,
        "④ prepare 报接收端离线（presence 腿未成）: {prep:?}"
    );
    assert!(
        prep.need_confirm,
        "④ temp key 必须 need_confirm=true: {prep:?}"
    );
    // /pair 强制 Idempotency-Key（缺头=400 VALIDATION_FAILED，idempotency.go 出口①）；
    // 头形态逐字镜像 rest.ts pair 封装（body 含 ipv6_enabled——server 忽略未知字段）
    let idem = format!(
        "live-loop-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let resp = client
        .post(format!("{SERVER}/api/v1/pair"))
        .bearer_auth(&s_token)
        .header("Idempotency-Key", idem)
        .json(&serde_json::json!({
            "key": key.plaintext,
            "files": [{ "rel_path": "aerofold-live-loopback.bin", "size": 1_048_576 }],
            "ipv6_enabled": true
        }))
        .send()
        .await
        .unwrap_or_else(|e| panic!("④ pair 传输失败: {e}"));
    let status = resp.status();
    let body = resp.text().await.unwrap();
    assert!(status.is_success(), "④ pair 失败 http {status}: {body}");
    let created: PairCreated = serde_json::from_str(&body)
        .unwrap_or_else(|e| panic!("④ pair 响应非契约 JSON: {e}: {body}"));
    assert_eq!(
        created.state, "pending",
        "④ temp+在线 → pending: {created:?}"
    );
    let session_id = created.session_id.clone();
    eprintln!(
        "[live-loop] ④ pair pending session_id={} → acceptSession(receiver token)",
        trunc8(&session_id)
    );
    let _accepted: serde_json::Value = rest
        .post_json(
            &format!("/api/v1/sessions/{session_id}/accept"),
            &serde_json::json!({}),
            Some(&r_token),
        )
        .await
        .unwrap_or_else(|e| panic!("④ acceptSession 失败: {e}"));
    eprintln!("[live-loop] ④ acceptSession → accepted");

    // ⑤ 双方各取 relay-offer（GET 幂等兜底面：重铸同 sid 新 jti/exp）
    let host_offer: RelayOffer = rest
        .get_json(
            &format!("/api/v1/sessions/{session_id}/relay-offer"),
            &s_token,
        )
        .await
        .unwrap_or_else(|e| panic!("⑤ host relay-offer 失败: {e}"));
    let guest_offer: RelayOffer = rest
        .get_json(
            &format!("/api/v1/sessions/{session_id}/relay-offer"),
            &r_token,
        )
        .await
        .unwrap_or_else(|e| panic!("⑤ guest relay-offer 失败: {e}"));
    assert_eq!(
        host_offer.role, "host",
        "⑤ sender 票角色必 host: {}",
        host_offer.role
    );
    assert_eq!(
        guest_offer.role, "guest",
        "⑤ receiver 票角色必 guest: {}",
        guest_offer.role
    );
    assert_eq!(
        host_offer.sid, guest_offer.sid,
        "⑤ 确定性派生：双方 sid 同源"
    );
    assert!(
        !host_offer.relay_urls.is_empty(),
        "⑤ relay_urls 空（部署缺 relay base）"
    );
    eprintln!(
        "[live-loop] ⑤ relay-offer sid={} url={} (ticket 不落日志，G4)",
        trunc8(&host_offer.sid),
        host_offer.relay_urls[0]
    );

    // ⑥ relay 握手级连接。前置腿：接收端以 guest 票 attach（responder）——Noise_XX
    //    initiator 的 M1 必须等 responder M2（connect.rs e2e_handshake），host-only
    //    连接恒 10s 握手超时、PASS 结构性不可达 = 换网复验资产失效，故双 attach 是
    //    「连上即 PASS」的必要形态。ConnectOpts/Params 形态 = 任务⑥逐字。
    let guest_task = tokio::spawn(connect_with_params(
        ConnectOpts {
            url: guest_offer.relay_urls[0].clone(),
            ticket: guest_offer.ticket.clone(),
            hint_mbps: None,
            resolve: None,
        },
        Params::default(),
    ));
    // responder 先挂等 M1，host 随后发起（两侧握手超时窗各 10s，1s 间隔充裕）
    tokio::time::sleep(Duration::from_secs(1)).await;
    let host_res = connect_with_params(
        ConnectOpts {
            url: host_offer.relay_urls[0].clone(),
            ticket: host_offer.ticket.clone(),
            hint_mbps: None,
            resolve: None,
        },
        Params::default(),
    )
    .await;
    let guest_res = guest_task.await.expect("⑥ guest connect task join 失败");
    // RelayConn 无 Debug 派生（conn.rs）——Ok 侧折叠为 ()（握手级即止，不读写数据面），
    // Err 侧 TransportError 有 Debug，错误链全保
    let host_res = host_res.map(|_| ());
    let guest_res = guest_res.map(|_| ());
    match (host_res, guest_res) {
        (Ok(()), Ok(())) => {
            eprintln!(
                "[live-loop] ⑥ relay 握手级连接双侧 Ok (sid={})",
                trunc8(&host_offer.sid)
            );
        }
        (host, guest) => {
            eprintln!("[live-loop] ⑥ 完整错误链 host={host:?} guest={guest:?}");
            panic!("⑥ relay 握手未通：host={host:?} guest={guest:?}");
        }
    }

    eprintln!("[live-loop] PASS");
    std::fs::remove_dir_all(&s_dir).ok();
    std::fs::remove_dir_all(&r_dir).ok();
}
