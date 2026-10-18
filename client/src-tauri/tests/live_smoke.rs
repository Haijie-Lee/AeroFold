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
//!
//! U-C-04 T6（plan C-7/§9-0 F12 单一期望形态）追加 `strict_direct_live`：strict
//! punch 真网剧本——双腿真连 m2relay 作 FPX 控制信道；候选发现走 REST（WS 在 TS
//! 层，Rust 集成测试无消费面）：双端 REST POST 自报 + 对端 GET /candidates 轮询
//! （server getCandidatesHandler 实文在案：对端累计表、全状态可拉、当事方即可）。

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aerofold_transport::ConnectOpts;
use aerofold_transport_quic::conn::{accept_or_open, endpoint_from_socket};
use aerofold_transport_quic::controller::{fpx_decode, fpx_encode, FPX_DEADLINE};
use aerofold_transport_quic::identity::{Identity, SERVER_NAME};
use aerofold_transport_quic::punch::{demux_tag, race, RaceOutcome, Role};
use aerofold_transport_relay::{connect_with_params, Params};
use aerofold_ui_lib::commands::{register_device_core, session_get_core};
use aerofold_ui_lib::presence::{EventSink, PresenceCore, PresenceInfo, HEARTBEAT_PROD};
use aerofold_ui_lib::rest::{http_client, RestClient};
use aerofold_ui_lib::strict_direct::{
    decide_connect, push_peer_candidates, take_rx, Cand, Decision, StrictOpts,
};
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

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
    // rustls 双 feature（ring+aws_lc_rs）下 ClientConfig::builder() 隐式默认歧义
    // panic——live 测试进程不经 lib run() 装配，须自装 PQ provider（幂等：tls_pq.rs
    // Err 分支兜底，多测试同进程并发装配安全）
    aerofold_ui_lib::tls_pq::install_pq_provider();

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
    /// U-C-04 T6 起 host 侧 decide_connect 的 STUN 探测输入（server AssembleURLs
    /// host:port 形态；非 IP 字面项由 parse_stun_addrs 静默弃——诚实降级 lan-only）。
    #[serde(default)]
    stun_servers: Vec<String>,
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
    // rustls 双 feature（ring+aws_lc_rs）下 ClientConfig::builder() 隐式默认歧义
    // panic——live 测试进程不经 lib run() 装配，须自装 PQ provider（幂等：tls_pq.rs
    // Err 分支兜底，多测试同进程并发装配安全）
    aerofold_ui_lib::tls_pq::install_pq_provider();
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

// ---- U-C-04 T6（plan C-7/§9-0 F12 单一期望形态）：strict 真网 punch 面剧本 ----

/// GET /candidates 轮询间隔/上界（对端 REST 上报可见即可停）。
const CANDS_POLL: Duration = Duration::from_millis(500);
const CANDS_POLL_MAX: Duration = Duration::from_secs(30);
/// punch 竞速窗（live 放宽至 8s：吸收真 STUN 探测 1s/server 与 REST RTT 抖动；
/// 只影响失败路径耗时——成功路径 race 首轮即确认，FPX/握手窗由壳内常量承担）。
const PUNCH_WINDOW_LIVE: Duration = Duration::from_secs(8);
/// 全任务外层保险窗（防悬挂——controller.rs GUARD 同判例）。
const GUARD: Duration = Duration::from_secs(60);
/// 字节回显探针（⑩ 双向数据面证据；不跑 run_send 全环——T4 回环已证全环，
/// live 只证真网 punch 面）。
const PROBE: &[u8; 16] = b"aerofold-strict!";

/// GET /candidates 响应（server candidatesResponse 逐字形状 {"candidates":[...]}）。
/// 条目复用壳内 strict_direct::Cand（type→kind serde 镜像同源，禁测试侧另立形状）。
#[derive(Deserialize)]
struct PeerCands {
    #[serde(default)]
    candidates: Vec<Cand>,
}

/// 出口 IPv4 发现（strict_direct lan_ip_via_connect 同 idiom 的测试侧重推——私有
/// 函数不可 import）：UDP connect 只做路由选路不出数据包；首选 server 域名解析
/// （真链路由面），失败回退 8.8.8.8:80。server 幽灵过滤剔 0.0.0.0/环回，故该项
/// 发现失败必须如实断（不伪报候选）。
fn egress_ipv4() -> Option<IpAddr> {
    fn probe(dst: SocketAddr) -> Option<IpAddr> {
        let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
        s.connect(dst).ok()?;
        Some(s.local_addr().ok()?.ip())
    }
    use std::net::ToSocketAddrs;
    (SERVER.trim_start_matches("https://"), 443u16)
        .to_socket_addrs()
        .ok()?
        .find(|a| a.is_ipv4())
        .and_then(probe)
        .or_else(|| probe(SocketAddr::from(([8, 8, 8, 8], 80))))
}

/// 对端候选轮询（F12 裁定的 REST 发现通道）：GET /api/v1/sessions/{id}/candidates
/// 恒 200（全状态可拉、当事方即可——server getCandidatesHandler 实文），仅取 lan/
/// ipv4_srflx 且 IPv4 可解析项（race 对端面；relay/ipv6 项照 FR-10.9 不进池）。
async fn poll_peer_cands(rest: &RestClient, token: &str, session_id: &str, leg: &str) -> Vec<Cand> {
    let path = format!("/api/v1/sessions/{session_id}/candidates");
    let deadline = Instant::now() + CANDS_POLL_MAX;
    loop {
        let resp: PeerCands = rest
            .get_json(&path, token)
            .await
            .unwrap_or_else(|e| panic!("GET candidates[{leg}] 失败: {e}"));
        let v4: Vec<Cand> = resp
            .candidates
            .into_iter()
            .filter(|c| {
                (c.kind == "lan" || c.kind == "ipv4_srflx") && c.ip.parse::<Ipv4Addr>().is_ok()
            })
            .collect();
        if !v4.is_empty() {
            return v4;
        }
        assert!(
            Instant::now() < deadline,
            "GET candidates[{leg}] 轮询超时：对端候选 {}s 未可见",
            CANDS_POLL_MAX.as_secs()
        );
        tokio::time::sleep(CANDS_POLL).await;
    }
}

/// 剧本（F12 单一期望形态）：双设备自环延 U-C-03 判例——①host/②guest 各自注册+
/// PresenceCore 在线；③guest temp key；④pairPrepare→pair（Idempotency-Key 强制头）
/// →accept→accepted；⑤双侧 relay-offer（host 侧 stun_servers = 探测输入）。
/// ⑥ strict punch 面：guest punch socket 自绑 + REST POST 本端候选；host 侧轮询
/// GET（对端=guest 累计表）→ push_peer_candidates 经壳内 pending/通道路由面喂
/// decide_connect（生产 = WS connect.candidates 帧回灌；live 的 WS 在 TS 层，Rust
/// 集成测试无消费面 → REST GET 轮询为等价发现通道）；双腿真连 m2relay 作 FPX
/// 控制信道（guest 先 attach=responder，host 后连=initiator）。⑦ host
/// decide_connect 七步流真网执行；guest 测试自扮：GET 学 host 地址 → race →
/// FPX（先写己帧后读对帧——decide_connect 内序互镜防互等）→ QUIC client（pin
/// FPX 学得的 host 指纹）。
/// 断言：Decision::Direct + guest relay 腿终结（host Drop=WS 硬断：Ok(0)/Err 皆证
/// 腿死，挂起=腿活=败）+ QuicConn 双向字节回显。
/// 失败分类留痕：decide_connect Err 打印 code/detail/hint 三件套（punch_timeout
/// 预期形态=对端 punch 无响应；本案 guest 在场应成功）；register 阶段被 KI-018b
/// TLS 过滤截断 = 如实 panic 红（采样#4 处置档）。
/// 执行：`AEROFOLD_LIVE=1 $CARGO test --test live_smoke strict_direct_live -- --nocapture`
#[tokio::test(flavor = "multi_thread")]
async fn strict_direct_live() {
    // 运行时门控（与既有 live_smoke 同形态；禁 cfg(env)——编译缓存吞 env 变化致假跳过）
    if std::env::var("AEROFOLD_LIVE").is_err() {
        eprintln!("skipped: set AEROFOLD_LIVE=1");
        return;
    }
    // rustls 双 feature（ring+aws_lc_rs）下 ClientConfig::builder() 隐式默认歧义
    // panic——live 测试进程不经 lib run() 装配，须自装 PQ provider（幂等：tls_pq.rs
    // Err 分支兜底，多测试同进程并发装配安全）
    aerofold_ui_lib::tls_pq::install_pq_provider();
    eprintln!("[live-strict] server={SERVER}");
    let client = http_client().unwrap();
    let rest = RestClient::new(client.clone(), SERVER);

    // ① host 设备（发送端角色）：注册+presence 在线
    let (h_dir, h_dev, h_token) = boot_device("strict-host", &client).await;
    eprintln!("[live-strict] ① host ready device_id={}", trunc8(&h_dev));
    // ② guest 设备（接收端角色，同 server）
    let (g_dir, g_dev, g_token) = boot_device("strict-guest", &client).await;
    eprintln!("[live-strict] ② guest ready device_id={}", trunc8(&g_dev));

    // ③ guest 临时密钥（temp 缺省 ttl 600s；G4：只出 4 字符 prefix）
    let key: KeyCreated = rest
        .post_json(
            "/api/v1/receive/keys",
            &serde_json::json!({ "type": "temp" }),
            Some(&g_token),
        )
        .await
        .unwrap_or_else(|e| panic!("③ 创建接收密钥失败: {e}"));
    eprintln!(
        "[live-strict] ③ receive key prefix={} (temp)",
        key.plaintext.chars().take(4).collect::<String>()
    );

    // ④ pairPrepare 预检 → pair → acceptSession → accepted
    let prep: PairPrepareResp = rest
        .post_json(
            "/api/v1/pair/prepare",
            &serde_json::json!({ "key": key.plaintext }),
            Some(&h_token),
        )
        .await
        .unwrap_or_else(|e| panic!("④ pairPrepare 失败: {e}"));
    assert!(
        prep.online,
        "④ prepare 报 guest 离线（presence 腿未成）: {prep:?}"
    );
    assert!(
        prep.need_confirm,
        "④ temp key 必须 need_confirm=true: {prep:?}"
    );
    let idem = format!(
        "live-strict-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let resp = client
        .post(format!("{SERVER}/api/v1/pair"))
        .bearer_auth(&h_token)
        .header("Idempotency-Key", idem)
        .json(&serde_json::json!({
            "key": key.plaintext,
            "files": [{ "rel_path": "aerofold-live-strict.bin", "size": 1_048_576 }],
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
        "[live-strict] ④ pair pending session_id={}",
        trunc8(&session_id)
    );
    let _accepted: serde_json::Value = rest
        .post_json(
            &format!("/api/v1/sessions/{session_id}/accept"),
            &serde_json::json!({}),
            Some(&g_token),
        )
        .await
        .unwrap_or_else(|e| panic!("④ acceptSession 失败: {e}"));
    eprintln!("[live-strict] ④ acceptSession → accepted");

    // ⑤ 双方各取 relay-offer（host 侧 stun_servers 进 decide_connect 探测输入）
    let host_offer: RelayOffer = rest
        .get_json(
            &format!("/api/v1/sessions/{session_id}/relay-offer"),
            &h_token,
        )
        .await
        .unwrap_or_else(|e| panic!("⑤ host relay-offer 失败: {e}"));
    let guest_offer: RelayOffer = rest
        .get_json(
            &format!("/api/v1/sessions/{session_id}/relay-offer"),
            &g_token,
        )
        .await
        .unwrap_or_else(|e| panic!("⑤ guest relay-offer 失败: {e}"));
    assert_eq!(
        host_offer.role, "host",
        "⑤ host 票角色必 host: {}",
        host_offer.role
    );
    assert_eq!(
        guest_offer.role, "guest",
        "⑤ guest 票角色必 guest: {}",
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
        "[live-strict] ⑤ relay-offer sid={} stun_servers={:?} (ticket 不落日志，G4)",
        trunc8(&host_offer.sid),
        host_offer.stun_servers
    );

    // ⑥-a guest punch socket 自绑 + REST POST 本端候选（lan 项 = 出口 IP + 实绑
    //    port，Idempotency-Key 强制头——rest.ts pair/壳内 report_candidates 判例）
    let guest_sock = std::net::UdpSocket::bind("0.0.0.0:0").expect("guest punch bind");
    let guest_port = guest_sock.local_addr().expect("guest addr").port();
    let guest_ip =
        egress_ipv4().expect("guest 出口 IPv4 发现失败（UDP 路由面不可用——如实断不伪报）");
    let idem = format!(
        "live-strict-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let resp = client
        .post(format!("{SERVER}/api/v1/sessions/{session_id}/candidates"))
        .bearer_auth(&g_token)
        .header("Idempotency-Key", idem)
        .json(&serde_json::json!({
            "candidates": [{
                "type": "lan",
                "ip": guest_ip.to_string(),
                "port": guest_port,
                "priority": 100
            }]
        }))
        .send()
        .await
        .unwrap_or_else(|e| panic!("⑥ guest candidates 上报失败: {e}"));
    let status = resp.status();
    let body = resp.text().await.unwrap();
    assert!(
        status.is_success(),
        "⑥ guest candidates 上报 http {status}: {body}"
    );
    eprintln!("[live-strict] ⑥ guest 候选已上报 lan={guest_ip}:{guest_port}");

    // ⑥-b host 侧学 guest 候选：轮询 GET → push_peer_candidates 入壳内 pending/
    //    通道双结构路由面（rx 先取——帧走通道缓冲，decide_connect 入场即消费）
    let rx = take_rx(&session_id);
    let guest_cands = poll_peer_cands(&rest, &h_token, &session_id, "host").await;
    push_peer_candidates(
        &session_id,
        serde_json::to_value(&guest_cands).expect("guest cands serialize"),
    )
    .expect("push guest cands 入壳内路由面");
    eprintln!(
        "[live-strict] ⑥ host 学得 guest 候选 {} 项（REST GET 轮询）",
        guest_cands.len()
    );

    // ⑥-c 双腿真连 m2relay 作 FPX 控制信道：guest 先 attach（responder 等 M1），
    //    host 后连（initiator）——relay_handshake_loopback 判例同序
    let guest_relay_task = tokio::spawn(connect_with_params(
        ConnectOpts {
            url: guest_offer.relay_urls[0].clone(),
            ticket: guest_offer.ticket.clone(),
            hint_mbps: None,
            resolve: None,
        },
        Params::default(),
    ));
    tokio::time::sleep(Duration::from_secs(1)).await;
    let host_relay = connect_with_params(
        ConnectOpts {
            url: host_offer.relay_urls[0].clone(),
            ticket: host_offer.ticket.clone(),
            hint_mbps: None,
            resolve: None,
        },
        Params::default(),
    )
    .await
    .unwrap_or_else(|e| panic!("⑥ host relay 控制信道连接失败: {e:?}"));
    let mut guest_relay = guest_relay_task
        .await
        .expect("⑥ guest relay task join")
        .unwrap_or_else(|e| panic!("⑥ guest relay 控制信道连接失败: {e:?}"));
    eprintln!(
        "[live-strict] ⑥ 双腿 relay 控制信道就绪 (sid={})",
        trunc8(&host_offer.sid)
    );

    // ⑦ host 侧 decide_connect 七步流（真网执行）spawn；guest 侧测试自扮。
    //    decide_connect 入参序：relay 控制信道句柄 + rx（guest 候选已缓冲在通道）
    let sid = host_offer.sid.clone();
    let stun_servers = host_offer.stun_servers.clone();
    let (h_token_t, session_id_t, client_t) = (h_token.clone(), session_id.clone(), client.clone());
    let host_task = tokio::spawn(async move {
        let opts = StrictOpts {
            session_id: session_id_t,
            sid,
            role: Role::Host,
            base_url: SERVER.to_string(),
            device_token: h_token_t,
            stun_servers,
            probe_port: None, // 回环腿无产品应答器（C10 公告位缺席语义）
        };
        decide_connect(
            true,
            false, // Strict 档（live 真网考确立路径；Prefer 回退面在 core 单测覆盖）
            host_relay,
            opts,
            rx,
            PUNCH_WINDOW_LIVE,
            &client_t,
        )
        .await
    });

    let (g_token_t, session_id_g, sid_g) =
        (g_token.clone(), session_id.clone(), host_offer.sid.clone());
    let rest_g = RestClient::new(client.clone(), SERVER);
    let guest_task = tokio::spawn(async move {
        // ⑦-g1 学 host punch 地址（对端=host 的 GET 累计表 → race 对端面）
        let host_cands = poll_peer_cands(&rest_g, &g_token_t, &session_id_g, "guest").await;
        let peers: Vec<SocketAddr> = host_cands
            .iter()
            .filter_map(|c| Some(SocketAddr::from((c.ip.parse::<Ipv4Addr>().ok()?, c.port))))
            .collect();
        eprintln!("[live-strict] ⑦ guest 学得 host 候选 {peers:?}，开 race");
        // ⑦-g2 punch race 对发（tag 同源 demux_tag(sid)；PunchError 四变体在 C-3
        //    判据表全映射 punch_timeout——留痕即分类）
        guest_sock
            .set_nonblocking(true)
            .expect("guest sock nonblocking");
        let gsock = tokio::net::UdpSocket::from_std(guest_sock).expect("guest tokio sock");
        // tag 派生域 = relay 会话 id（sid），与 decide_connect 内 demux_tag(&opts.sid) 同源
        let tag = demux_tag(&sid_g);
        let raced = match race(gsock, tag, Role::Guest, &peers, PUNCH_WINDOW_LIVE).await {
            // T5 B 三态迁移（裁定 1）：live 冒烟只走确认路径——Partial（单向观察源
            // 在场）/Timeout 未确认即 panic，分类口径同 Err 臂（公开面同步）
            Ok(RaceOutcome::Confirmed {
                socket,
                confirmed_addr,
            }) => (socket, confirmed_addr),
            Ok(outcome) => {
                panic!("⑦ guest race 未确认: {outcome:?}（C-3 映射分类码=punch_timeout）")
            }
            Err(e) => panic!("⑦ guest race 失败: punch error={e}（C-3 映射分类码=punch_timeout）"),
        };
        let (raced_sock, confirmed_addr) = raced;
        eprintln!(
            "[live-strict] ⑦ guest race 确认 confirmed={}",
            confirmed_addr
        );
        // ⑦-g3 FPX 经 guest relay 腿（先写己帧后读对帧——decide_connect 内序互镜，
        // R3-F1 禁先读后写；帧长自 fpx_encode 产物锚定）
        let gi = Identity::generate().expect("guest identity");
        let my_frame = fpx_encode(&gi.fingerprint());
        let frame_len = my_frame.len();
        guest_relay
            .write_all(&my_frame)
            .await
            .expect("guest fpx write");
        let mut frame = vec![0u8; frame_len];
        tokio::time::timeout(FPX_DEADLINE, guest_relay.read_exact(&mut frame))
            .await
            .expect("guest fpx read guard")
            .expect("guest fpx read");
        let host_fp = fpx_decode(&frame).expect("guest fpx decode");
        // ⑦-g4 QUIC client（信任模型：客户端 pin FPX 学得的 host 指纹）
        let ep = endpoint_from_socket(raced_sock, false, host_fp, &gi).expect("guest endpoint");
        let conn = tokio::time::timeout(GUARD, async {
            ep.connect(confirmed_addr, SERVER_NAME)
                .expect("guest connect call")
                .await
                .expect("guest handshake")
        })
        .await
        .expect("guest handshake guard");
        let q = accept_or_open(conn, true).await.expect("guest stream 0");
        // ⑦-g5 回显臂已移主流程独立后台任务（见 ⑧ 后 spawn）：留本任务内 read_exact
        // 会与主流程「await guest_task 后才写探针」互等 = GUARD 超时假红
        (q, guest_relay)
    });

    // ⑧ 双侧确立断言：host 必 Decision::Direct（失败分类留痕后 panic 红）
    let decision = tokio::time::timeout(GUARD, host_task)
        .await
        .expect("host task guard")
        .expect("host task join");
    let mut qconn_host = match decision {
        Ok(Decision::Direct(q, _, _)) => q,
        Ok(Decision::Relay(_, _)) | Ok(Decision::RelayReplay(_, _)) => {
            panic!("strict=true must never yield Decision::Relay")
        }
        Err(e) => panic!(
            "⑧ decide_connect 失败（分类留痕 code={} detail={} hint={}）",
            e.code, e.detail, e.hint
        ),
    };
    eprintln!("[live-strict] ⑧ host Decision::Direct 确立");
    let (mut qconn_guest, mut guest_relay) = tokio::time::timeout(GUARD, guest_task)
        .await
        .expect("guest task guard")
        .expect("guest task join");
    eprintln!("[live-strict] ⑧ guest QUIC 确立");
    // ⑦-g5 字节回显服务面（独立后台任务）：读 host 探针原样写回（双向数据面证据）。
    //    编排对齐 strict_direct_loop.rs rx_task 判例——回显读必须与主流程探针写并发，
    //    串行编排 = guest read_exact 等 host 写、host 写等 guest_task 归还，互等死锁
    let echo_task = tokio::spawn(async move {
        let mut probe = [0u8; PROBE.len()];
        qconn_guest
            .read_exact(&mut probe)
            .await
            .expect("guest read probe");
        qconn_guest
            .write_all(&probe)
            .await
            .expect("guest echo write");
        qconn_guest.flush().await.expect("guest echo flush");
    });

    // ⑨ relay 关闭证：host 腿在 decide_connect Ok 前 drop → guest 腿读侧终结。
    //    真 relay 的 host Drop = WS 硬断（非 memory pair 的干净 EOF 形态）：Ok(0)/
    //    Err 皆证腿死；挂起不终结 = 腿仍活 = 败（FR-10.9 数据面已切直连）。
    let mut eof_probe = [0u8; 16];
    match tokio::time::timeout(GUARD, guest_relay.read(&mut eof_probe)).await {
        Ok(Ok(0)) => eprintln!("[live-strict] ⑨ guest relay leg clean EOF"),
        Ok(Err(e)) => eprintln!("[live-strict] ⑨ guest relay leg terminated: {e}"),
        Ok(Ok(n)) => panic!("⑨ guest relay leg 仍在收数据 (n={n})——中继未关闭"),
        Err(_) => panic!("⑨ guest relay leg 读挂起——中继未关闭"),
    }

    // ⑩ QuicConn 双向字节回显：host 写探针 → guest 回显任务原样写回 → host 读回对账
    //    （不跑 run_send 全环——T4 回环已证全环，live 只证真网 punch 面）
    qconn_host.write_all(PROBE).await.expect("host write probe");
    qconn_host.flush().await.expect("host flush probe");
    let mut echoed = [0u8; PROBE.len()];
    tokio::time::timeout(GUARD, qconn_host.read_exact(&mut echoed))
        .await
        .expect("host echo guard")
        .expect("host echo read");
    assert_eq!(&echoed, PROBE, "⑩ QuicConn 字节回显不匹配");
    // 回显任务收束 join：guest 侧 expect 失败不得假绿（探针回读证数据面正向，join 证回显臂自身）
    tokio::time::timeout(GUARD, echo_task)
        .await
        .expect("echo task guard")
        .expect("guest echo task join");
    eprintln!(
        "[live-strict] ⑩ QuicConn 双向字节回显 OK ({}B)",
        PROBE.len()
    );

    eprintln!("[live-strict] PASS");
    std::fs::remove_dir_all(&h_dir).ok();
    std::fs::remove_dir_all(&g_dir).ok();
}
